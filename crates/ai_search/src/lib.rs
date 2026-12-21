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
const URL: &str =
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
pub fn progress(dir: &Path) -> (Download, u64) {
    let state = DOWNLOAD.lock().unwrap();
    if state.0 != dir {
        return (Download::Idle, 0);
    }
    (state.1.clone(), PROGRESS.load(Ordering::Relaxed))
}
pub fn start(dir: PathBuf) {
    let mut state = DOWNLOAD.lock().unwrap();
    if matches!(state.1, Download::Running) {
        return;
    }
    *state = (dir.clone(), Download::Running);
    PROGRESS.store(0, Ordering::Relaxed);
    if let Err(e) = std::thread::Builder::new()
        .name("ai-download".into())
        .spawn(move || {
            let result = install(&dir);
            DOWNLOAD.lock().unwrap().1 = match result {
                Ok(()) => Download::Done,
                Err(e) => Download::Failed(format!("{e:#}")),
            };
        })
    {
        state.1 = Download::Failed(e.to_string());
    }
}
fn install(dir: &Path) -> Result<()> {
    ensure!(
        dir.is_dir() && !dir.as_os_str().is_empty(),
        "Select a modules folder first"
    );
    let dest = path(dir);
    let parent = dest.parent().unwrap();
    fs::create_dir_all(parent)?;
    let mut tmp = tempfile::NamedTempFile::new_in(parent)?;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async {
        let mut response = reqwest::Client::builder()
            .https_only(true)
            .connect_timeout(Duration::from_secs(30))
            .timeout(Duration::from_secs(3600))
            .user_agent("MyOwnBible/AI-search-v1")
            .build()?
            .get(URL)
            .send()
            .await?
            .error_for_status()?;
        if let Some(len) = response.content_length() {
            ensure!(len == SIZE, "Unexpected AI bundle size: {len}")
        }
        let mut hash = Sha256::new();
        let mut n = 0;
        while let Some(chunk) = response.chunk().await? {
            n += chunk.len() as u64;
            ensure!(n <= SIZE, "Unexpected AI bundle size");
            tmp.write_all(&chunk)?;
            hash.update(&chunk);
            PROGRESS.store(n, Ordering::Relaxed);
        }
        validate(hash, n)
    })?;
    tmp.as_file().sync_all()?;
    tmp.persist(dest).context("AI-search: install")?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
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
        install(&dir).unwrap();
        assert!(installed(&dir));
        assert_eq!(PROGRESS.load(Ordering::Relaxed), SIZE);
    }
}
