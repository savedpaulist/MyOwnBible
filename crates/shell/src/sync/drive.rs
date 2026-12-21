use std::{
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::Path,
    thread,
    time::{Duration, Instant},
};

#[cfg(not(target_os = "android"))]
use std::process::{Command, Stdio};

use anyhow::{Context as _, Result, bail, ensure};
use base64::{Engine as _, engine::general_purpose::URL_SAFE_NO_PAD};
use serde::{Deserialize, Serialize, de::DeserializeOwned};
use serde_json::{Value, json};
use sha2::{Digest as _, Sha256};
use url::Url;

use super::Cancellation;
use super::journal::{Batch, Upload};

const SCOPE: &str = "https://www.googleapis.com/auth/drive.appdata";
const TOKEN: &str = "https://oauth2.googleapis.com/token";
const DRIVE: &str = "https://www.googleapis.com/drive/v3/";
const UPLOAD: &str = "https://www.googleapis.com/upload/drive/v3/files";
const MARKER: &str = "bibleown-sync-v1";
// OAuth Desktop clients are public clients: distributed applications cannot
// keep these credentials confidential. Embed the original Google JSON at
// compile time so Android never depends on a file copied into app storage.
// Build-time variables remain overrides for forks and local development.
const BUNDLED_CLIENT_JSON: &str = include_str!("../../assets/google_oauth_client.json");

#[derive(Deserialize)]
struct DownloadedClient {
    installed: Client,
}

fn random_secret() -> Result<String> {
    let mut bytes = [0; 32];
    getrandom::fill(&mut bytes)
        .map_err(|error| anyhow::anyhow!("Не получены случайные данные: {error}"))?;
    Ok(URL_SAFE_NO_PAD.encode(bytes))
}

#[derive(Clone, Deserialize, Serialize)]
pub struct Client {
    client_id: String,
    #[serde(default)]
    client_secret: String,
}

impl Client {
    pub fn id(&self) -> &str {
        &self.client_id
    }

    pub fn from_google_file(path: &Path) -> Result<Self> {
        let client: DownloadedClient =
            super::files::read_json(path)?.context("Файл OAuth не найден")?;
        client.installed.validate()
    }

    pub fn bundled() -> Result<Option<Self>> {
        let downloaded: DownloadedClient = serde_json::from_str(BUNDLED_CLIENT_JSON)
            .context("Встроенный OAuth JSON Google повреждён")?;
        let mut client = downloaded.installed;
        if let Some(id) = option_env!("BIBLEOWN_GOOGLE_CLIENT_ID") {
            client.client_id = id.into();
        }
        if let Some(secret) = option_env!("BIBLEOWN_GOOGLE_CLIENT_SECRET") {
            client.client_secret = secret.into();
        }
        Ok(Some(client.validate()?))
    }

    fn validate(self) -> Result<Self> {
        ensure!(
            self.client_id.ends_with(".apps.googleusercontent.com")
                && !self.client_id.contains(char::is_whitespace),
            "Нужен OAuth-клиент Google типа Desktop app"
        );
        Ok(self)
    }

    pub fn start_login(&self) -> Result<Login> {
        let listener = TcpListener::bind(("127.0.0.1", 0))?;
        listener.set_nonblocking(true)?;
        // Google documents the Desktop loopback redirect as the IP and the
        // ephemeral port without an additional path. Keep the token request
        // byte-for-byte consistent with that authorization redirect.
        let redirect = format!("http://127.0.0.1:{}", listener.local_addr()?.port());
        let verifier = random_secret()?;
        let state = random_secret()?;
        let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
        let mut url = Url::parse("https://accounts.google.com/o/oauth2/v2/auth")?;
        url.query_pairs_mut().extend_pairs([
            ("client_id", self.id()),
            ("redirect_uri", &redirect),
            ("scope", SCOPE),
            ("response_type", "code"),
            ("state", &state),
            ("code_challenge", &challenge),
            ("code_challenge_method", "S256"),
            ("access_type", "offline"),
            ("prompt", "consent select_account"),
        ]);
        Ok(Login {
            stop: Cancellation::default(),
            foreground: None,
            client: self.clone(),
            listener,
            redirect,
            verifier,
            state,
            url,
        })
    }

    fn token(&self, stop: &Cancellation, fields: &[(&str, &str)]) -> Result<Token> {
        let mut form = url::form_urlencoded::Serializer::new(String::new());
        form.append_pair("client_id", self.id());
        if !self.client_secret.is_empty() {
            form.append_pair("client_secret", &self.client_secret);
        }
        form.extend_pairs(fields.iter().copied());
        let body = form.finish();
        let response = request(
            stop,
            "POST",
            &Url::parse(TOKEN)?,
            None,
            Some(("application/x-www-form-urlencoded", body.as_bytes())),
        )?;
        if response.status == 400
            && serde_json::from_slice::<Value>(&response.body)
                .ok()
                .and_then(|body| body["error"].as_str().map(str::to_owned))
                .as_deref()
                == Some("invalid_grant")
        {
            bail!("Срок доступа истёк. Подключите Google Drive заново");
        }
        response.json()
    }

    pub fn refresh(&self, refresh_token: &str, stop: Cancellation) -> Result<Drive> {
        let token = self.token(
            &stop,
            &[
                ("grant_type", "refresh_token"),
                ("refresh_token", refresh_token),
            ],
        )?;
        Drive::new(&token, stop)
    }
}

pub struct Login {
    stop: Cancellation,
    foreground: Option<fn() -> bool>,
    client: Client,
    listener: TcpListener,
    redirect: String,
    verifier: String,
    state: String,
    url: Url,
}

impl Login {
    pub fn with_cancel(mut self, stop: Cancellation) -> Self {
        self.stop = stop;
        self
    }
    #[cfg(target_os = "android")]
    pub fn with_foreground_check(mut self, check: fn() -> bool) -> Self {
        self.foreground = Some(check);
        self
    }

    pub fn url(&self) -> &str {
        self.url.as_str()
    }

    pub fn client_id(&self) -> &str {
        self.client.id()
    }

    pub fn wait(self) -> Result<(Drive, String)> {
        let code = self.wait_for_code()?;
        // The browser receives the loopback response before the activity resumes.
        if let Some(active) = self.foreground {
            let deadline = Instant::now() + Duration::from_secs(60);
            while !active() {
                self.stop.check()?;
                ensure!(
                    Instant::now() < deadline,
                    "Время входа истекло. Повторите вход и вернитесь в MyOwnBible после разрешения доступа."
                );
                thread::sleep(Duration::from_millis(150));
            }
        }
        let token = self.client.token(
            &self.stop,
            &[
                ("code", &code),
                ("code_verifier", &self.verifier),
                ("grant_type", "authorization_code"),
                ("redirect_uri", &self.redirect),
            ],
        )?;
        let drive = Drive::new(&token, self.stop)?;
        Ok((
            drive,
            token
                .refresh_token
                .context("Google не выдал токен для фоновой синхронизации")?,
        ))
    }

    fn wait_for_code(&self) -> Result<String> {
        let deadline = Instant::now() + Duration::from_secs(120);
        while Instant::now() < deadline {
            self.stop.check()?;
            let (mut stream, _) = match self.listener.accept() {
                Ok(result) => result,
                Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                    thread::sleep(Duration::from_millis(100));
                    continue;
                }
                Err(error) => return Err(error.into()),
            };
            stream.set_read_timeout(Some(Duration::from_secs(2)))?;
            stream.set_write_timeout(Some(Duration::from_secs(2)))?;
            let mut line = String::new();
            let mut reader = BufReader::new((&stream).take(8192));
            if reader.read_line(&mut line).is_err() {
                continue;
            }
            let mut fields = line.split_ascii_whitespace();
            let path = if fields.next() == Some("GET") {
                fields.next()
            } else {
                None
            };
            let mut code = None;
            let mut state = None;
            if let Some(path) =
                path.filter(|path| path.starts_with("/?") || path.starts_with("/oauth2/callback?"))
                && let Ok(url) = Url::parse(&format!("http://127.0.0.1{path}"))
            {
                for (key, value) in url.query_pairs() {
                    match key.as_ref() {
                        "code" => code = Some(value.into_owned()),
                        "state" => state = Some(value.into_owned()),
                        _ => {}
                    }
                }
            }
            let valid = state.as_deref() == Some(&self.state);
            let (status, message) = if valid && code.is_some() {
                (
                    "200 OK",
                    "Ответ Google получен. Вернитесь в MyOwnBible для завершения входа.",
                )
            } else {
                ("400 Bad Request", "Запрос авторизации отклонён.")
            };
            let _ = write!(
                stream,
                "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{message}",
                message.len()
            );
            if valid {
                return code.context("Вход в Google отменён");
            }
        }
        bail!("Время подключения Google Drive истекло")
    }
}

#[derive(Deserialize)]
struct Token {
    access_token: String,
    expires_in: u64,
    refresh_token: Option<String>,
}

#[derive(Clone)]
pub struct Drive {
    stop: Cancellation,
    token: String,
    expires: Instant,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct DriveFile {
    id: String,
    #[serde(default)]
    app_properties: std::collections::BTreeMap<String, String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct FileList {
    files: Vec<DriveFile>,
    next_page_token: Option<String>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct ChangeList {
    changes: Vec<Change>,
    next_page_token: Option<String>,
    new_start_page_token: Option<String>,
}

#[derive(Deserialize)]
struct Change {
    file: Option<DriveFile>,
    #[serde(default)]
    removed: bool,
}

impl Drive {
    pub fn with_cancel(mut self, stop: Cancellation) -> Self {
        self.stop = stop;
        self
    }

    fn new(token: &Token, stop: Cancellation) -> Result<Self> {
        ensure!(
            !token.access_token.is_empty()
                && token
                    .access_token
                    .bytes()
                    .all(|byte| byte.is_ascii_alphanumeric() || b"-._~+/=".contains(&byte)),
            "Google вернул неверный токен"
        );
        Ok(Self {
            stop,
            token: token.access_token.clone(),
            expires: Instant::now()
                + Duration::from_secs(token.expires_in.saturating_sub(60).min(3600)),
        })
    }

    pub fn is_fresh(&self) -> bool {
        Instant::now() < self.expires
    }

    pub fn account_id(&self) -> Result<String> {
        let value: Value = self.get("about", &[("fields", "user(permissionId)")])?;
        Ok(value["user"]["permissionId"]
            .as_str()
            .context("Не удалось определить Google Drive")?
            .to_owned())
    }

    fn get<T: DeserializeOwned>(&self, path: &str, query: &[(&str, &str)]) -> Result<T> {
        let mut url = Url::parse(DRIVE)?.join(path)?;
        url.query_pairs_mut().extend_pairs(query.iter().copied());
        request(&self.stop, "GET", &url, Some(&self.token), None)?.json()
    }

    fn file(&self, id: &str) -> Result<Batch> {
        ensure!(
            id.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'),
            "Неверный ID файла Google Drive"
        );
        self.get(&format!("files/{id}"), &[("alt", "media")])
    }

    pub fn download(&self, cursor: Option<&str>) -> Result<(String, Vec<Batch>)> {
        let mut files = std::collections::BTreeSet::new();
        let cursor = if let Some(cursor) = cursor {
            cursor.to_owned()
        } else {
            let result: Value = self.get("changes/startPageToken", &[])?;
            let cursor = result["startPageToken"]
                .as_str()
                .context("Google Drive не вернул позицию журнала")?
                .to_owned();
            let mut page = String::new();
            loop {
                let mut query = vec![
                    ("spaces", "appDataFolder"),
                    ("fields", "nextPageToken,files(id,appProperties)"),
                    ("pageSize", "1000"),
                    (
                        "q",
                        "trashed = false and appProperties has { key='format' and value='bibleown-sync-v1' }",
                    ),
                ];
                if !page.is_empty() {
                    query.push(("pageToken", &page));
                }
                let result: FileList = self.get("files", &query)?;
                for file in result.files {
                    files.insert(file.id);
                }
                match result.next_page_token {
                    Some(next) => page = next,
                    None => break,
                }
            }
            cursor
        };

        let mut page = cursor;
        loop {
            let result: ChangeList = self.get(
                "changes",
                &[
                    ("spaces", "appDataFolder"),
                    (
                        "fields",
                        "nextPageToken,newStartPageToken,changes(removed,file(id,appProperties))",
                    ),
                    ("pageToken", &page),
                    ("pageSize", "1000"),
                ],
            )?;
            for change in result.changes {
                if !change.removed
                    && let Some(file) = change.file
                    && file
                        .app_properties
                        .get("format")
                        .is_some_and(|tag| tag == MARKER)
                {
                    files.insert(file.id);
                }
            }
            match result.next_page_token {
                Some(next) => page = next,
                None => {
                    let cursor = result
                        .new_start_page_token
                        .context("Google Drive не вернул позицию журнала")?;
                    let batches = files
                        .iter()
                        .map(|id| self.file(id))
                        .collect::<Result<Vec<_>>>()?;
                    return Ok((cursor, batches));
                }
            }
        }
    }

    pub fn new_id(&self) -> Result<String> {
        let result: Value = self.get(
            "files/generateIds",
            &[("space", "appDataFolder"), ("count", "1")],
        )?;
        Ok(result["ids"][0]
            .as_str()
            .context("Google Drive не выдал ID файла")?
            .to_owned())
    }

    pub fn upload(&self, upload: &Upload) -> Result<()> {
        let boundary = random_secret()?;
        let meta = json!({
            "id": upload.drive_id,
            "name": format!("{MARKER}-{}.json", upload.drive_id),
            "parents": ["appDataFolder"],
            "mimeType": "application/json",
            "appProperties": { "format": MARKER }
        });
        let mut body = Vec::new();
        write!(
            body,
            "--{boundary}\r\nContent-Type: application/json; charset=UTF-8\r\n\r\n{meta}\r\n--{boundary}\r\nContent-Type: application/json\r\n\r\n"
        )?;
        serde_json::to_writer(&mut body, &upload.batch)?;
        write!(body, "\r\n--{boundary}--\r\n")?;
        let mut url = Url::parse(UPLOAD)?;
        url.query_pairs_mut()
            .append_pair("uploadType", "multipart")
            .append_pair("fields", "id");
        let content_type = format!("multipart/related; boundary={boundary}");
        let response = request(
            &self.stop,
            "POST",
            &url,
            Some(&self.token),
            Some((&content_type, &body)),
        )?;
        if response.status == 409 {
            let existing = self.file(&upload.drive_id)?;
            ensure!(
                existing.version == upload.batch.version
                    && existing.revisions == upload.batch.revisions,
                "Существующий пакет Google Drive отличается от отправленного"
            );
            return Ok(());
        }
        response.check()
    }
}

struct Response {
    status: u16,
    body: Vec<u8>,
}

impl Response {
    fn check(&self) -> Result<()> {
        if !(200..300).contains(&self.status) {
            bail!(
                "Google Drive вернул HTTP {}: {}",
                self.status,
                self.error_message()
            );
        }
        Ok(())
    }

    fn error_message(&self) -> String {
        if let Ok(value) = serde_json::from_slice::<Value>(&self.body) {
            let error = value.get("error");
            let code = error.and_then(Value::as_str).or_else(|| {
                error
                    .and_then(|error| error.get("status"))
                    .and_then(Value::as_str)
            });
            let description = value
                .get("error_description")
                .and_then(Value::as_str)
                .or_else(|| {
                    error
                        .and_then(|error| error.get("message"))
                        .and_then(Value::as_str)
                });
            match (code, description) {
                (Some(code), Some(description)) if code != description => {
                    return format!("{code}: {description}");
                }
                (Some(code), _) => return code.to_owned(),
                (_, Some(description)) => return description.to_owned(),
                _ => {}
            }
        }

        let text = String::from_utf8_lossy(&self.body);
        let text = text.trim();
        if text.is_empty() {
            "Google не сообщил причину".into()
        } else {
            text.chars().take(300).collect()
        }
    }

    fn json<T: DeserializeOwned>(&self) -> Result<T> {
        self.check()?;
        Ok(serde_json::from_slice(&self.body).context("Не удалось прочитать ответ Google")?)
    }
}

#[cfg(not(target_os = "android"))]
fn request(
    stop: &Cancellation,
    method: &str,
    url: &Url,
    token: Option<&str>,
    body: Option<(&str, &[u8])>,
) -> Result<Response> {
    stop.check()?;
    // curl is provided by the supported macOS and Windows installations.
    // On Linux it is a runtime dependency. Disable user curlrc and pass the
    // authorization header through stdin, never as a process argument.
    #[cfg(target_os = "macos")]
    let mut command = Command::new("/usr/bin/curl");
    #[cfg(target_os = "linux")]
    let mut command = Command::new("curl");
    #[cfg(target_os = "windows")]
    let mut command = {
        let root = std::env::var_os("SystemRoot").context("Не найдена папка Windows")?;
        let mut command = Command::new(std::path::PathBuf::from(root).join("System32/curl.exe"));
        use std::os::windows::process::CommandExt as _;
        command.creation_flags(0x0800_0000);
        command
    };
    command
        .args([
            "-q",
            "--silent",
            "--show-error",
            "--globoff",
            "--proto",
            "=https",
            "--connect-timeout",
            "10",
            "--max-time",
            "60",
            "--max-filesize",
            "134217728",
            "--request",
            method,
            "--write-out",
            "%{http_code}",
            "--url",
            url.as_str(),
            "--config",
            "-",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null());
    let mut data = None;
    let mut form = None;
    if let Some((content_type, bytes)) = body {
        command
            .arg("--header")
            .arg(format!("Content-Type: {content_type}"));
        if content_type == "application/x-www-form-urlencoded" {
            form = Some(std::str::from_utf8(bytes)?);
        } else {
            let mut temp = tempfile::NamedTempFile::new()?;
            temp.write_all(bytes)?;
            temp.flush()?;
            let mut path = std::ffi::OsString::from("@");
            path.push(temp.path());
            command.arg("--data-binary").arg(path);
            data = Some(temp);
        }
    }
    let mut child = command.spawn().context("Не удалось запустить curl")?;
    let config_result = (|| -> Result<()> {
        if let Some(mut stdin) = child.stdin.take() {
            if let Some(token) = token {
                writeln!(stdin, "header = \"Authorization: Bearer {token}\"")?;
            }
            if let Some(form) = form {
                // All values have been URL-encoded. Keeping the token form on
                // stdin also keeps refresh tokens out of temporary files.
                writeln!(stdin, "data = \"{form}\"")?;
            }
        }
        Ok(())
    })();
    // Drain stdout concurrently so a large response cannot fill the pipe.
    let mut pipe = child.stdout.take().context("curl stdout")?;
    let (status, mut body) = thread::scope(|scope| -> Result<_> {
        let reader = scope.spawn(move || {
            let mut bytes = Vec::new();
            pipe.read_to_end(&mut bytes).map(|_| bytes)
        });
        let status = loop {
            if stop.cancelled() {
                let _ = child.kill();
                let _ = child.wait();
                bail!("Синхронизация прервана");
            }
            if let Some(status) = child.try_wait()? {
                break status;
            }
            thread::sleep(Duration::from_millis(40));
        };
        Ok((
            status,
            reader
                .join()
                .map_err(|_| anyhow::anyhow!("curl stdout"))??,
        ))
    })?;
    drop(data);
    config_result?;
    ensure!(
        status.success(),
        "Нет связи с Google Drive (curl {})",
        status
    );
    let end = body.len().checked_sub(3).context("Нет ответа от Google")?;
    let status = std::str::from_utf8(&body[end..])?.parse()?;
    body.truncate(end);
    Ok(Response { status, body })
}

#[cfg(any(target_os = "android", test))]
fn retry_dns<T>(mut send: impl FnMut() -> Result<T>, sleep: impl Fn(Duration)) -> Result<T> {
    // Only DNS failures precede transmission. Never replay a code on an
    // ambiguous timeout, a broken connection or an OAuth rejection.
    for delay_ms in [500, 1500, 3000, 5000, 0] {
        match send() {
            Err(error)
                if error.chain().any(|cause| {
                    let message = cause.to_string();
                    message.contains("dns error:")
                        || message.contains("failed to lookup address information")
                }) =>
            {
                if delay_ms == 0 {
                    bail!(
                        "Не удалось определить адрес сервера Google (DNS). Проверьте доступ MyOwnBible к сети и настройки VPN или частного DNS."
                    );
                }
                sleep(Duration::from_millis(delay_ms));
            }
            result => return result,
        }
    }
    unreachable!()
}

#[cfg(target_os = "android")]
fn request(
    stop: &Cancellation,
    method: &str,
    url: &Url,
    token: Option<&str>,
    body: Option<(&str, &[u8])>,
) -> Result<Response> {
    stop.check()?;
    const MAX_RESPONSE_SIZE: usize = 128 * 1024 * 1024;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let client = reqwest::Client::builder()
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(60))
        .https_only(true)
        .build()
        .context("Не удалось подготовить HTTPS для Google Drive")?;
    let method = reqwest::Method::from_bytes(method.as_bytes())?;
    let mut request = client.request(method, url.as_str());
    if let Some(token) = token {
        request = request.bearer_auth(token);
    }
    if let Some((content_type, bytes)) = body {
        request = request
            .header(reqwest::header::CONTENT_TYPE, content_type)
            .body(bytes.to_vec());
    }

    // Dropping the in-flight future closes the connection, including during
    // body reads. Do not leave a blocking upload running after cancellation.
    let result = retry_dns(
        || {
            runtime.block_on(async {
                stop.check()?;
                let request = request
                    .try_clone()
                    .context("Не удалось подготовить запрос Google Drive")?;
                let mut work = std::pin::pin!(async {
                    let mut response = request.send().await.context("Нет связи с Google Drive")?;
                    let status = response.status().as_u16();
                    let mut body = Vec::new();
                    while let Some(chunk) = response
                        .chunk()
                        .await
                        .context("Не удалось прочитать ответ Google Drive")?
                    {
                        ensure!(
                            body.len() + chunk.len() <= MAX_RESPONSE_SIZE,
                            "Ответ Google Drive слишком большой"
                        );
                        body.extend_from_slice(&chunk);
                    }
                    Ok(Response { status, body })
                });
                loop {
                    stop.check()?;
                    if let Ok(result) =
                        tokio::time::timeout(Duration::from_millis(50), work.as_mut()).await
                    {
                        return result;
                    }
                }
            })
        },
        |delay| {
            let deadline = Instant::now() + delay;
            while !stop.cancelled() && Instant::now() < deadline {
                thread::sleep(Duration::from_millis(50));
            }
        },
    );
    runtime.shutdown_background();
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cancellation_interrupts_login_without_waiting_for_timeout() {
        let client = Client {
            client_id: "test".into(),
            client_secret: String::new(),
        };
        let stop = Cancellation::default();
        let login = client.start_login().unwrap().with_cancel(stop.clone());
        let waiting = thread::spawn(move || login.wait_for_code());
        thread::sleep(Duration::from_millis(30));
        stop.cancel();
        assert_eq!(
            waiting.join().unwrap().unwrap_err().to_string(),
            "Синхронизация прервана"
        );
        assert!(!Cancellation::default().cancelled());
    }

    #[cfg(not(target_os = "android"))]
    #[test]
    fn cancellation_stops_a_stalled_local_request() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = Url::parse(&format!("https://{}/", listener.local_addr().unwrap())).unwrap();
        let stop = Cancellation::default();
        let worker = stop.clone();
        let waiting = thread::spawn(move || request(&worker, "GET", &url, None, None));
        listener.set_nonblocking(true).unwrap();
        let start = Instant::now();
        let _socket = loop {
            if let Ok((socket, _)) = listener.accept() {
                break socket;
            }
            assert!(start.elapsed() < Duration::from_secs(5));
            thread::sleep(Duration::from_millis(10));
        };
        stop.cancel();
        let err = waiting.join().unwrap().err().unwrap();
        assert_eq!(err.to_string(), "Синхронизация прервана");
        assert!(start.elapsed() < Duration::from_secs(6));
    }

    #[test]
    fn dns_failure_is_retried_before_sending() {
        let mut attempts = 0;
        let result = retry_dns(
            || {
                attempts += 1;
                if attempts < 3 {
                    return Err(
                        anyhow::anyhow!("dns error: failed to lookup address information")
                            .context("connect"),
                    );
                }
                Ok(42)
            },
            |_| {},
        );
        assert_eq!(result.unwrap(), 42);
        assert_eq!(attempts, 3);
    }

    #[test]
    fn persistent_dns_failure_stops_and_other_errors_are_not_replayed() {
        let mut attempts = 0;
        let result = retry_dns::<()>(
            || {
                attempts += 1;
                bail!("dns error: no address")
            },
            |_| {},
        );
        assert!(result.unwrap_err().to_string().contains("DNS"));
        assert_eq!(attempts, 5);
        for reason in ["invalid_grant", "timeout", "connection reset"] {
            let err =
                retry_dns::<()>(|| bail!(reason), |_| panic!("unexpected retry")).unwrap_err();
            assert_eq!(err.to_string(), reason);
        }
    }

    #[test]
    fn bundled_desktop_client_is_available_without_json_file() {
        let client = Client::bundled().unwrap().unwrap();
        assert!(client.id().ends_with(".apps.googleusercontent.com"));
        assert!(!client.id().contains(char::is_whitespace));
        assert!(!client.client_secret.is_empty());
    }

    #[test]
    fn oauth_error_includes_code_and_description() {
        let response = Response {
            status: 400,
            body: br#"{"error":"invalid_client","error_description":"Unauthorized"}"#.to_vec(),
        };

        let error = response.check().unwrap_err().to_string();
        assert!(error.contains("HTTP 400"));
        assert!(error.contains("invalid_client: Unauthorized"));
    }

    #[test]
    fn drive_error_includes_api_message() {
        let response = Response {
            status: 400,
            body: br#"{"error":{"code":400,"message":"Bad request","status":"INVALID_ARGUMENT"}}"#
                .to_vec(),
        };

        assert_eq!(response.error_message(), "INVALID_ARGUMENT: Bad request");
    }
}
