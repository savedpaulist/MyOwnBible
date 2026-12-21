//! Offline semantic retrieval. Only explicit installation uses the network.
mod model;
mod numbering;
use anyhow::{Context, Result, ensure};
pub use numbering::Numbering;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File},
    io::{BufReader, Seek, Write},
    path::{Path, PathBuf},
    sync::{
        Mutex,
        atomic::{AtomicU64, Ordering},
    },
    time::{Duration, Instant},
};
const NAME: &str = "e5-base-int8-v1.bin";
pub const URL: &str =
    "https://github.com/savedpaulist/MyOwnBible/releases/download/ai-search-v1/e5-base-int8-v1.bin";
pub const SIZE: u64 = 331504604;
const HASH: &str = "7ffc0db0cee9f501fbce91713dcfa15c499215c2cc91bc33b21300f3cb8beebd";
const TTL: Duration = Duration::from_secs(60);
pub struct Hit {
    pub relevance: f32,
    pub book: i64,
    pub chapter: u16,
    pub verse: u16,
}
pub fn path(dir: &Path) -> PathBuf {
    dir.join("AI-search").join(NAME)
}
pub fn installed(dir: &Path) -> bool {
    !dir.as_os_str().is_empty()
        && path(dir)
            .metadata()
            .is_ok_and(|m| m.is_file() && m.len() == SIZE)
}
fn validate(hash: Sha256, n: u64) -> Result<()> {
    ensure!(
        n == SIZE && format!("{:x}", hash.finalize()) == HASH,
        "AI: неверная контрольная сумма / Invalid download. SHA-256"
    );
    Ok(())
}
fn load(dir: &Path) -> Result<model::Model> {
    ensure!(
        installed(dir),
        "AI: скачайте модель в настройках / Download the model in Settings"
    );
    let mut file = File::open(path(dir))?;
    let mut hash = Sha256::new();
    let n = std::io::copy(&mut file, &mut hash)?;
    validate(hash, n)?;
    file.rewind()?;
    model::Model::load(BufReader::new(file))
}

struct Cached {
    dir: PathBuf,
    model: model::Model,
    last: Instant,
}
static MODEL: Mutex<Option<Cached>> = Mutex::new(None);
pub fn loaded(dir: &Path) -> bool {
    MODEL
        .try_lock()
        .is_ok_and(|c| c.as_ref().is_some_and(|x| x.dir == dir))
}
fn expire() {
    loop {
        let delay = {
            let mut slot = MODEL.lock().unwrap_or_else(|e| e.into_inner());
            let Some(entry) = slot.as_ref() else { return };
            let delay = TTL.saturating_sub(entry.last.elapsed());
            if delay.is_zero() {
                *slot = None;
                return;
            }
            delay
        };
        std::thread::sleep(delay);
    }
}
pub fn search(dir: &Path, text: &str) -> Result<Vec<Hit>> {
    with_model(dir, |model| model.rank(text))
}
pub fn numbering(dir: &Path) -> Result<std::sync::Arc<Numbering>> {
    with_model(dir, |model| Ok(model.numbering.clone()))
}
fn with_model<T>(dir: &Path, f: impl FnOnce(&model::Model) -> Result<T>) -> Result<T> {
    let mut slot = MODEL.lock().unwrap_or_else(|e| e.into_inner());
    if slot.as_ref().is_none_or(|x| x.dir != dir) {
        let first = slot.is_none();
        if !first {
            *slot = None;
        }
        let model = load(dir)?;
        if first {
            std::thread::Builder::new()
                .name("ai-unload".into())
                .spawn(expire)?;
        }
        *slot = Some(Cached {
            dir: dir.to_owned(),
            model,
            last: Instant::now(),
        });
    }
    let entry = slot.as_mut().unwrap();
    let hits = f(&entry.model);
    entry.last = Instant::now();
    hits
}

#[derive(Clone, Default)]
pub enum Download {
    #[default]
    Idle,
    Running,
    Done,
    Failed(String),
}
static DOWNLOAD: Mutex<(PathBuf, Download)> = Mutex::new((PathBuf::new(), Download::Idle));
static PROGRESS: AtomicU64 = AtomicU64::new(0);
fn partial(dir: &Path) -> PathBuf {
    path(dir).with_extension("bin.part")
}

pub fn progress(dir: &Path) -> (Download, u64) {
    let state = DOWNLOAD.lock().unwrap();
    let status = if state.0 == dir {
        state.1.clone()
    } else {
        Download::Idle
    };
    let bytes = if matches!(status, Download::Running) {
        PROGRESS.load(Ordering::Relaxed)
    } else {
        partial(dir).metadata().map_or(0, |m| m.len().min(SIZE))
    };
    (status, bytes)
}

pub fn start(dir: PathBuf, source: Option<PathBuf>) -> bool {
    let mut state = DOWNLOAD.lock().unwrap();
    if matches!(state.1, Download::Running) {
        return false;
    }
    *state = (dir.clone(), Download::Running);
    PROGRESS.store(0, Ordering::Relaxed);
    if let Err(e) = std::thread::Builder::new()
        .name("ai-download".into())
        .spawn(move || {
            let result = install(&dir, source.as_deref());
            DOWNLOAD.lock().unwrap().1 = match result {
                Ok(()) => Download::Done,
                Err(e) => Download::Failed(format!("{e:#}")),
            };
        })
    {
        state.1 = Download::Failed(e.to_string());
    }
    true
}

fn install(dir: &Path, source: Option<&Path>) -> Result<()> {
    ensure!(!dir.as_os_str().is_empty(), "Select a modules folder first");
    let dest = path(dir);
    let parent = dest.parent().unwrap();
    fs::create_dir_all(parent)?;
    let part = partial(dir);
    if let Some(source) = source {
        let mut input = File::open(source)?;
        ensure!(
            input.metadata()?.len() == SIZE,
            "Неверный размер файла модели"
        );
        let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
        std::io::copy(&mut input, &mut tmp)?;
        verify(tmp.path())?;
        tmp.as_file().sync_all()?;
        tmp.persist(dest).context("AI-search: install")?;
        let _ = fs::remove_file(part);
        return Ok(());
    }

    ensure!(!part.is_symlink(), "Invalid AI download path");
    let mut file = File::options().create(true).append(true).open(&part)?;
    let offset = file.metadata()?.len();
    PROGRESS.store(offset.min(SIZE), Ordering::Relaxed);
    if offset < SIZE {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?;
        runtime.block_on(async {
            let client = reqwest::Client::builder()
                .https_only(true)
                .connect_timeout(Duration::from_secs(30))
                .read_timeout(Duration::from_secs(60))
                .user_agent("MyOwnBible/AI-search-v1")
                .build()?;
            download(&client, URL, &mut file, offset, SIZE).await
        })?;
    }
    file.sync_all()?;
    drop(file);
    if let Err(error) = verify(&part) {
        // Keep interrupted transfers, but never retry a corrupt complete file.
        if error.downcast_ref::<std::io::Error>().is_none() {
            fs::remove_file(&part)?;
        }
        return Err(error);
    }
    fs::rename(part, dest).context("AI-search: install")?;
    Ok(())
}

fn verify(path: &Path) -> Result<()> {
    let mut hash = Sha256::new();
    let n = std::io::copy(&mut File::open(path)?, &mut hash)?;
    validate(hash, n)
}

async fn download(
    client: &reqwest::Client,
    url: &str,
    file: &mut File,
    offset: u64,
    size: u64,
) -> Result<()> {
    use reqwest::{StatusCode, header};
    let mut request = client.get(url);
    if offset > 0 {
        request = request.header(header::RANGE, format!("bytes={offset}-"));
    }
    let mut response = request.send().await?.error_for_status()?;
    let mut n = match response.status() {
        StatusCode::PARTIAL_CONTENT => {
            let expected = format!("bytes {offset}-{}/{}", size - 1, size);
            ensure!(
                response
                    .headers()
                    .get(header::CONTENT_RANGE)
                    .is_some_and(|v| v == expected.as_str()),
                "Unexpected AI download range"
            );
            offset
        }
        StatusCode::OK => 0,
        other => anyhow::bail!("Unexpected AI download status: {other}"),
    };
    if let Some(len) = response.content_length() {
        ensure!(len == size - n, "Unexpected AI bundle size: {len}");
    }
    // A server ignoring Range sends the full body. Never append it to the prefix.
    if n == 0 && offset > 0 {
        file.set_len(0)?;
    }
    while let Some(chunk) = response.chunk().await? {
        n += chunk.len() as u64;
        ensure!(n <= size, "Unexpected AI bundle size");
        file.write_all(&chunk)?;
        PROGRESS.store(n, Ordering::Relaxed);
    }
    ensure!(n == size, "Incomplete AI download");
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    fn transfer(file: &mut File, response: &'static str) -> Result<()> {
        use std::{io::Read, net::TcpListener};
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let url = format!("http://{}/bundle", listener.local_addr()?);
        let offset = file.metadata()?.len();
        let server = std::thread::spawn(move || {
            let (mut socket, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            while !request.ends_with(b"\r\n\r\n") {
                let mut byte = [0];
                socket.read_exact(&mut byte).unwrap();
                request.push(byte[0]);
            }
            let request = String::from_utf8(request).unwrap().to_lowercase();
            if offset > 0 {
                assert!(request.contains(&format!("range: bytes={offset}-\r\n")));
            }
            socket.write_all(response.as_bytes()).unwrap();
        });
        let result = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()?
            .block_on(async {
                let client = reqwest::Client::builder()
                    .no_proxy()
                    .timeout(Duration::from_secs(5))
                    .build()?;
                download(&client, &url, file, offset, 6).await
            });
        server.join().unwrap();
        result
    }

    #[test]
    fn resumes_after_disconnect_and_reopen() {
        let root = tempfile::tempdir().unwrap();
        let part = partial(root.path());
        fs::create_dir_all(part.parent().unwrap()).unwrap();
        let mut file = File::options()
            .create(true)
            .append(true)
            .open(&part)
            .unwrap();
        assert!(transfer(&mut file, "HTTP/1.1 200 OK\r\nConnection: close\r\n\r\nabc").is_err());
        drop(file);
        assert_eq!(progress(root.path()).1, 3);
        let mut file = File::options().append(true).open(&part).unwrap();
        transfer(&mut file, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 3-5/6\r\nContent-Length: 3\r\n\r\ndef").unwrap();
        assert_eq!(fs::read(part).unwrap(), b"abcdef");
    }

    #[test]
    fn rejects_wrong_range_and_handles_full_response() {
        let mut file = tempfile::NamedTempFile::new().unwrap();
        file.write_all(b"abc").unwrap();
        let mut output = File::options().append(true).open(file.path()).unwrap();
        assert!(transfer(&mut output, "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-2/6\r\nContent-Length: 3\r\n\r\nabc").is_err());
        assert_eq!(fs::read(file.path()).unwrap(), b"abc");
        transfer(
            &mut output,
            "HTTP/1.1 200 OK\r\nContent-Length: 6\r\n\r\nABCDEF",
        )
        .unwrap();
        assert_eq!(fs::read(file.path()).unwrap(), b"ABCDEF");
    }

    #[test]
    fn invalid_manual_file_preserves_installed_and_partial_files() {
        let root = tempfile::tempdir().unwrap();
        let dir = root.path();
        fs::create_dir_all(path(dir).parent().unwrap()).unwrap();
        fs::write(path(dir), b"existing").unwrap();
        fs::write(partial(dir), b"progress").unwrap();
        let source = dir.join("wrong.bin");
        fs::write(&source, b"wrong").unwrap();
        assert!(install(dir, Some(&source)).is_err());
        assert_eq!(fs::read(path(dir)).unwrap(), b"existing");
        assert_eq!(fs::read(partial(dir)).unwrap(), b"progress");
    }

    #[test]
    fn invalid_bundle_rejected() {
        let d = tempfile::tempdir().unwrap();
        fs::create_dir(d.path().join("AI-search")).unwrap();
        fs::write(path(d.path()), b"bad").unwrap();
        assert!(!installed(d.path()));
        assert!(load(d.path()).is_err());
        assert!(validate(Sha256::new(), SIZE).is_err());
    }
    #[test]
    #[ignore = "requires local v1 bundle"]
    fn real_model() {
        let dir = PathBuf::from(std::env::var("MOB_AI_MODULES").unwrap());
        let start = Instant::now();
        for (text, book, ch, v) in [
            ("Не беспокойся о завтрашнем дне", 470, 6, 34),
            ("Даже демоны верят в Бога", 660, 2, 19),
            ("Jesus made breakfast on the shore", 500, 21, 4),
        ] {
            let hits = search(&dir, text).unwrap();
            let rank = hits
                .iter()
                .position(|h| (h.book, h.chapter, h.verse) == (book, ch, v))
                .unwrap();
            println!("{text}: rank {} elapsed {:?}", rank + 1, start.elapsed());
            assert!(rank < 10);
        }
        assert!(loaded(&dir));
        if std::env::var_os("MOB_AI_TEST_TTL").is_some() {
            std::thread::sleep(TTL + Duration::from_secs(2));
            assert!(!loaded(&dir));
        }
    }
    #[test]
    #[ignore = "requires a network connection and public release"]
    fn download_release() {
        let dir = PathBuf::from(std::env::var("MOB_AI_MODULES").unwrap());
        install(&dir, None).unwrap();
        assert!(installed(&dir));
        assert_eq!(PROGRESS.load(Ordering::Relaxed), SIZE);
    }
}
