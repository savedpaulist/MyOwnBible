//! Fixed multilingual E5 Base encoder. The pinned bundle stores signed INT8
//! rows and FP16 scales. Expand only selected tokens and one projection at a time.
use anyhow::{Result, ensure};
use half::f16;
use std::io::Read;
use tokenizers::Tokenizer;
const D: usize = 768;

fn bytes(r: &mut impl Read, n: usize) -> Result<Vec<u8>> {
    let mut v = vec![0; n];
    r.read_exact(&mut v)?;
    Ok(v)
}
fn block(r: &mut impl Read, max: usize) -> Result<Vec<u8>> {
    let mut len = [0; 4];
    r.read_exact(&mut len)?;
    let len = u32::from_le_bytes(len) as usize;
    ensure!(len <= max, "Invalid E5 block length");
    bytes(r, len)
}
fn halves(r: &mut impl Read, n: usize) -> Result<Vec<f32>> {
    Ok(bytes(r, n * 2)?
        .chunks_exact(2)
        .map(|p| f16::from_le_bytes([p[0], p[1]]).to_f32())
        .collect())
}
struct Rows {
    data: Vec<u8>,
    scales: Vec<f32>,
    width: usize,
}
impl Rows {
    fn read(r: &mut impl Read, n: usize, width: usize) -> Result<Self> {
        Ok(Self {
            data: bytes(r, n * width)?,
            scales: halves(r, n)?,
            width,
        })
    }
    fn row(&self, i: usize) -> &[u8] {
        &self.data[i * self.width..(i + 1) * self.width]
    }
    fn add(&self, i: usize, to: &mut [f32]) {
        let scale = self.scales[i];
        for (x, &w) in to.iter_mut().zip(self.row(i)) {
            *x += w as i8 as f32 * scale
        }
    }
}
struct Dense {
    w: Rows,
    b: Vec<f32>,
}
impl Dense {
    fn read(r: &mut impl Read, n: usize, k: usize) -> Result<Self> {
        Ok(Self {
            w: Rows::read(r, n, k)?,
            b: halves(r, n)?,
        })
    }
    fn apply(&self, x: &[f32]) -> Vec<f32> {
        let k = self.w.width;
        let n = self.b.len();
        let m = x.len() / k;
        let mut y = vec![0.; m * n];
        let w: Vec<f32> = self.w.data.iter().map(|&v| v as i8 as f32).collect();
        // SAFETY: contiguous m*k and n*k arrays, immutable, no aliases with
        // the m*n output. B's strides transpose its stored rows.
        unsafe {
            matrixmultiply::sgemm(
                m,
                k,
                n,
                1.,
                x.as_ptr(),
                k as isize,
                1,
                w.as_ptr(),
                1,
                k as isize,
                0.,
                y.as_mut_ptr(),
                n as isize,
                1,
            )
        }
        for row in y.chunks_exact_mut(n) {
            for j in 0..n {
                row[j] = row[j] * self.w.scales[j] + self.b[j];
            }
        }
        y
    }
}
struct Norm {
    w: Vec<f32>,
    b: Vec<f32>,
}
impl Norm {
    fn read(r: &mut impl Read) -> Result<Self> {
        Ok(Self {
            w: halves(r, D)?,
            b: halves(r, D)?,
        })
    }
    fn apply(&self, x: &mut [f32]) {
        for row in x.chunks_exact_mut(D) {
            let mean = row.iter().sum::<f32>() / D as f32;
            let var = row.iter().map(|v| (v - mean) * (v - mean)).sum::<f32>() / D as f32;
            let inv = (var + 1e-5).sqrt().recip();
            for j in 0..D {
                row[j] = (row[j] - mean) * inv * self.w[j] + self.b[j]
            }
        }
    }
}
struct Layer {
    q: Dense,
    k: Dense,
    v: Dense,
    o: Dense,
    n1: Norm,
    up: Dense,
    down: Dense,
    n2: Norm,
}
impl Layer {
    fn read(r: &mut impl Read) -> Result<Self> {
        Ok(Self {
            q: Dense::read(r, D, D)?,
            k: Dense::read(r, D, D)?,
            v: Dense::read(r, D, D)?,
            o: Dense::read(r, D, D)?,
            n1: Norm::read(r)?,
            up: Dense::read(r, 4 * D, D)?,
            down: Dense::read(r, D, 4 * D)?,
            n2: Norm::read(r)?,
        })
    }
    fn run(&self, x: &mut [f32]) {
        let n = x.len() / D;
        let (q, k, v) = (self.q.apply(x), self.k.apply(x), self.v.apply(x));
        let mut y = vec![0.; x.len()];
        let mut scores = vec![0.; n];
        for i in 0..n {
            for head in (0..D).step_by(64) {
                let a = i * D + head;
                for (j, score) in scores.iter_mut().enumerate() {
                    let b = j * D + head;
                    *score = q[a..a + 64]
                        .iter()
                        .zip(&k[b..b + 64])
                        .map(|(x, y)| x * y)
                        .sum::<f32>()
                        / 8.;
                }
                let max = scores.iter().copied().fold(f32::NEG_INFINITY, f32::max);
                for s in &mut scores {
                    *s = (*s - max).exp()
                }
                let sum = scores.iter().sum::<f32>();
                for (j, s) in scores.iter().enumerate() {
                    let b = j * D + head;
                    let p = s / sum;
                    for d in 0..64 {
                        y[a + d] += v[b + d] * p
                    }
                }
            }
        }
        for (z, r) in x.iter_mut().zip(self.o.apply(&y)) {
            *z += r
        }
        self.n1.apply(x);
        let mut hidden = self.up.apply(x);
        for z in &mut hidden {
            *z *= 0.5 * (1. + libm::erff(*z * std::f32::consts::FRAC_1_SQRT_2))
        }
        for (z, r) in x.iter_mut().zip(self.down.apply(&hidden)) {
            *z += r
        }
        self.n2.apply(x);
    }
}
pub(crate) struct Model {
    tokenizer: Tokenizer,
    words: Rows,
    pos: Rows,
    types: Rows,
    norm: Norm,
    layers: Vec<Layer>,
    passages: Rows,
    pub numbering: std::sync::Arc<super::Numbering>,
}
impl Model {
    pub fn load(mut r: impl Read) -> Result<Self> {
        ensure!(bytes(&mut r, 8)? == b"MOBE5V01", "Invalid AI bundle");
        let tokenizer = Tokenizer::from_bytes(block(&mut r, 18_000_000)?)
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        let modules: Vec<String> = serde_json::from_slice(&block(&mut r, 4096)?)?;
        ensure!(modules.len() == 14, "Unexpected AI module count");
        let words = Rows::read(&mut r, 250002, D)?;
        let pos = Rows::read(&mut r, 514, D)?;
        let types = Rows::read(&mut r, 1, D)?;
        let norm = Norm::read(&mut r)?;
        let layers = (0..12)
            .map(|_| Layer::read(&mut r))
            .collect::<Result<_>>()?;
        let passages = Rows::read(&mut r, 43802, D)?;
        let refs = bytes(&mut r, 43802 * 14 * 4)?
            .chunks_exact(4)
            .map(|b| u32::from_le_bytes(b.try_into().unwrap()))
            .collect();
        Ok(Self {
            tokenizer,
            words,
            pos,
            types,
            norm,
            layers,
            passages,
            numbering: super::Numbering::new(modules, refs)?.into(),
        })
    }
    pub fn encode(&self, text: &str) -> Result<Vec<f32>> {
        ensure!(
            !text.trim().is_empty() && text.len() <= 4096,
            "Invalid AI query length"
        );
        let tokens = self
            .tokenizer
            .encode(format!("query: {}", text.trim()), true)
            .map_err(|e| anyhow::anyhow!("{e}"))?;
        let ids = tokens.get_ids();
        ensure!(
            !ids.is_empty() && ids.len() <= 512,
            "AI query exceeds 512 tokens"
        );
        let mut x = vec![0.; ids.len() * D];
        for (i, &id) in ids.iter().enumerate() {
            ensure!(id < 250002, "Invalid token");
            let row = &mut x[i * D..(i + 1) * D];
            self.words.add(id as usize, row);
            self.pos.add(i + 2, row);
            self.types.add(0, row);
        }
        self.norm.apply(&mut x);
        for layer in &self.layers {
            layer.run(&mut x)
        }
        let mut out = vec![0.; D];
        for row in x.chunks_exact(D) {
            for (a, b) in out.iter_mut().zip(row) {
                *a += b
            }
        }
        let norm = out.iter().map(|v| v * v).sum::<f32>().sqrt();
        ensure!(norm.is_finite() && norm > 0., "E5 inference error");
        for v in &mut out {
            *v /= norm
        }
        Ok(out)
    }
    pub fn rank(&self, text: &str) -> Result<Vec<super::Hit>> {
        let q = self.encode(text)?;
        let mut ranked = Vec::new();
        for (i, &key) in self.numbering.keys.iter().enumerate() {
            let Some(key) = key else { continue };
            let score = self
                .passages
                .row(i)
                .iter()
                .zip(&q)
                .map(|(&w, v)| w as i8 as f32 * v)
                .sum::<f32>()
                * self.passages.scales[i];
            ranked.push((score, key));
        }
        ranked.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut seen = std::collections::HashSet::new();
        Ok(ranked
            .into_iter()
            .filter(|&(_, key)| seen.insert(key))
            .map(|(relevance, key)| {
                let (book, chapter, verse) = super::numbering::unpack(key);
                super::Hit {
                    book,
                    chapter,
                    verse,
                    relevance,
                }
            })
            .collect())
    }
}
