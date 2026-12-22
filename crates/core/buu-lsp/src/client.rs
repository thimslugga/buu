//! The client: the handshake, the text of the files, and the diagnostics that come back.

use std::collections::HashMap;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use buu_config::config::LspServer;
use serde_json::{Value, json};
use tokio::io::{AsyncBufRead, AsyncWrite, BufReader};
use tokio::process::Child;
use tokio::sync::{Notify, mpsc, oneshot};

use crate::frame::{read_message, write_message};

/// How long a server has to answer `initialize`.
const INITIALIZE_WAIT: Duration = Duration::from_secs(10);
/// How long a server has to answer `shutdown` and to exit.
const SHUTDOWN_WAIT: Duration = Duration::from_secs(2);

/// How serious a diagnostic is. The order is the order of the list for the model.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Error,
    Warning,
    Information,
    Hint,
}

impl Severity {
    fn from_lsp(n: u64) -> Self {
        match n {
            1 => Self::Error,
            2 => Self::Warning,
            3 => Self::Information,
            _ => Self::Hint,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Information => "info",
            Self::Hint => "hint",
        }
    }
}

/// One finding of a server. The line and the column start at 0, as in the protocol, and
/// the column counts UTF-16 units.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    pub line: u32,
    pub column: u32,
    pub severity: Severity,
    pub code: Option<String>,
    pub message: String,
}

fn parse_diagnostic(v: &Value) -> Option<Diagnostic> {
    let start = v.get("range")?.get("start")?;
    let number = |v: Option<&Value>| {
        v.and_then(Value::as_u64)
            .and_then(|n| u32::try_from(n).ok())
    };
    Some(Diagnostic {
        line: number(start.get("line"))?,
        column: number(start.get("character"))?,
        severity: Severity::from_lsp(v.get("severity").and_then(Value::as_u64).unwrap_or(1)),
        code: v.get("code").map(|c| match c {
            Value::String(s) => s.clone(),
            other => other.to_string(),
        }),
        message: v.get("message").and_then(Value::as_str)?.to_owned(),
    })
}

/// `file://` and the path, with the bytes that a URI cannot hold written as `%XX`.
fn uri_of(path: &Path) -> String {
    let mut out = String::from("file://");
    for b in path.to_string_lossy().bytes() {
        if b.is_ascii_alphanumeric() || b"/-_.~".contains(&b) {
            out.push(char::from(b));
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

fn path_of(uri: &str) -> Option<PathBuf> {
    let raw = uri.strip_prefix("file://")?.as_bytes();
    let mut bytes = Vec::with_capacity(raw.len());
    let mut i = 0;
    while i < raw.len() {
        if raw[i] == b'%'
            && let Some(hex) = raw.get(i + 1..i + 3)
            && let Ok(byte) = u8::from_str_radix(&String::from_utf8_lossy(hex), 16)
        {
            bytes.push(byte);
            i += 3;
        } else {
            bytes.push(raw[i]);
            i += 1;
        }
    }
    Some(PathBuf::from(String::from_utf8_lossy(&bytes).into_owned()))
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(PoisonError::into_inner)
}

type Pending = Mutex<HashMap<u64, oneshot::Sender<Value>>>;

/// The latest list of a file.
struct Listed {
    /// How many lists the file has had.
    count: u64,
    /// The version of the text that the list is for, when the server names it.
    version: Option<i64>,
    list: Vec<Diagnostic>,
}

/// A function that puts a command line in the sandbox.
pub type WrapFn<'a> = &'a (dyn Fn(&str) -> String + Sync);

/// What the reader task and the client share.
#[derive(Default)]
struct Shared {
    /// The latest list for each file, and how many lists the file has had.
    diagnostics: Mutex<HashMap<PathBuf, Listed>>,
    changed: Notify,
    pending: Pending,
    /// The server closed its output, or the client is gone.
    closed: AtomicBool,
}

/// A connection to one language server.
pub struct Client {
    out: mpsc::UnboundedSender<Value>,
    shared: Arc<Shared>,
    language: String,
    versions: Mutex<HashMap<PathBuf, i32>>,
    next_id: AtomicU64,
    child: tokio::sync::Mutex<Option<Child>>,
}

impl Drop for Client {
    fn drop(&mut self) {
        self.shared.closed.store(true, Ordering::SeqCst);
    }
}

impl Client {
    /// Connects over a pair of streams and finishes the handshake.
    ///
    /// # Errors
    ///
    /// Returns a message when the server does not answer `initialize` in time, or when
    /// the stream ends first.
    pub async fn connect<R, W>(
        reader: R,
        writer: W,
        root: &Path,
        language: &str,
    ) -> Result<Self, String>
    where
        R: AsyncBufRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        Self::connect_with(reader, writer, root, language, INITIALIZE_WAIT).await
    }

    async fn connect_with<R, W>(
        reader: R,
        writer: W,
        root: &Path,
        language: &str,
        init_wait: Duration,
    ) -> Result<Self, String>
    where
        R: AsyncBufRead + Unpin + Send + 'static,
        W: AsyncWrite + Unpin + Send + 'static,
    {
        let (out, mut rx) = mpsc::unbounded_channel::<Value>();
        let shared = Arc::new(Shared::default());
        tokio::spawn(async move {
            let mut writer = writer;
            while let Some(message) = rx.recv().await {
                if write_message(&mut writer, &message).await.is_err() {
                    break;
                }
            }
        });
        tokio::spawn(read_loop(reader, shared.clone(), out.clone()));
        let client = Self {
            out,
            shared,
            language: language.to_owned(),
            versions: Mutex::new(HashMap::new()),
            next_id: AtomicU64::new(1),
            child: tokio::sync::Mutex::new(None),
        };
        let init = json!({
            "processId": std::process::id(),
            "rootUri": uri_of(root),
            "capabilities": {
                "textDocument": {
                    "synchronization": {"didSave": true},
                    "publishDiagnostics": {"versionSupport": true}
                }
            },
            "workspaceFolders": [{"uri": uri_of(root), "name": "root"}],
        });
        let answer = client.request("initialize", init, init_wait).await?;
        if let Some(error) = answer.get("error") {
            return Err(format!("initialize failed: {error}"));
        }
        client.notify("initialized", json!({}));
        Ok(client)
    }

    /// Starts `config.command` and connects to its pipes. With `wrap`, the command line
    /// goes through that function and runs in a shell, as the sandbox needs.
    ///
    /// # Errors
    ///
    /// Returns a message when the program does not start or the handshake fails.
    pub async fn spawn(
        config: &LspServer,
        wrap: Option<WrapFn<'_>>,
        root: &Path,
    ) -> Result<Self, String> {
        let mut command = if let Some(wrap) = wrap {
            let line = std::iter::once(config.command.as_str())
                .chain(config.args.iter().map(String::as_str))
                .map(shell_quote)
                .collect::<Vec<_>>()
                .join(" ");
            let mut c = tokio::process::Command::new("sh");
            c.arg("-c").arg(wrap(&line));
            c
        } else {
            let mut c = tokio::process::Command::new(&config.command);
            c.args(&config.args);
            c
        };
        let mut child = command
            .current_dir(root)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .kill_on_drop(true)
            .spawn()
            .map_err(|e| format!("cannot start {}: {e}", config.command))?;
        let (Some(stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(format!("{} has no pipes", config.command));
        };
        let client = Self::connect(BufReader::new(stdout), stdin, root, &config.language).await?;
        *client.child.lock().await = Some(child);
        Ok(client)
    }

    fn notify(&self, method: &str, params: Value) {
        let mut message = json!({"jsonrpc": "2.0", "method": method});
        message["params"] = params;
        let _ = self.out.send(message);
    }

    /// Sends a request and waits for the answer: the whole reply object.
    async fn request(&self, method: &str, params: Value, wait: Duration) -> Result<Value, String> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        let (tx, rx) = oneshot::channel();
        lock(&self.shared.pending).insert(id, tx);
        let _ = self
            .out
            .send(json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params}));
        match tokio::time::timeout(wait, rx).await {
            Ok(Ok(reply)) => Ok(reply),
            Ok(Err(_)) => Err(format!("the server closed the connection during {method}")),
            Err(_) => {
                lock(&self.shared.pending).remove(&id);
                Err(format!("the server did not answer {method}"))
            }
        }
    }

    /// True when the server has closed its connection.
    pub fn is_closed(&self) -> bool {
        self.shared.closed.load(Ordering::SeqCst)
    }

    /// Sends the text of a file and waits for the diagnostics of that file, up to `wait`.
    /// `None` when the wait ends first.
    pub async fn update(&self, path: &Path, text: &str, wait: Duration) -> Option<Vec<Diagnostic>> {
        let seen = lock(&self.shared.diagnostics)
            .get(path)
            .map_or(0, |listed| listed.count);
        let uri = uri_of(path);
        let version = {
            let mut versions = lock(&self.versions);
            let v = versions.entry(path.to_path_buf()).or_insert(0);
            *v += 1;
            *v
        };
        if version == 1 {
            self.notify(
                "textDocument/didOpen",
                json!({"textDocument": {
                    "uri": uri, "languageId": self.language, "version": version, "text": text
                }}),
            );
        } else {
            self.notify(
                "textDocument/didChange",
                json!({
                    "textDocument": {"uri": uri, "version": version},
                    "contentChanges": [{"text": text}]
                }),
            );
        }
        self.notify(
            "textDocument/didSave",
            json!({"textDocument": {"uri": uri}, "text": text}),
        );
        let wait_for_new = async {
            loop {
                let notified = self.shared.changed.notified();
                tokio::pin!(notified);
                // Enabled before the check, so that a list that arrives in between counts.
                notified.as_mut().enable();
                // A list that names an older version is for a text that is gone: the
                // server was late with it. A server that names no version gets the
                // benefit of the doubt.
                if let Some(listed) = lock(&self.shared.diagnostics).get(path)
                    && listed.count > seen
                    && listed.version.is_none_or(|v| v >= i64::from(version))
                {
                    return Some(listed.list.clone());
                }
                if self.is_closed() {
                    return None;
                }
                notified.await;
            }
        };
        tokio::time::timeout(wait, wait_for_new)
            .await
            .ok()
            .flatten()
    }

    /// The latest diagnostics of one file, or of each file that the server reported.
    pub fn latest(&self, path: Option<&Path>) -> Vec<(PathBuf, Vec<Diagnostic>)> {
        let mut found: Vec<_> = lock(&self.shared.diagnostics)
            .iter()
            .filter(|(p, _)| path.is_none_or(|want| p.as_path() == want))
            .map(|(p, listed)| (p.clone(), listed.list.clone()))
            .collect();
        found.sort_by(|a, b| a.0.cmp(&b.0));
        found
    }

    /// Sends `shutdown` and `exit`. A server that is still there after two seconds is killed.
    pub async fn shutdown(&self) {
        let _ = self.request("shutdown", Value::Null, SHUTDOWN_WAIT).await;
        self.notify("exit", Value::Null);
        if let Some(mut child) = self.child.lock().await.take()
            && tokio::time::timeout(SHUTDOWN_WAIT, child.wait())
                .await
                .is_err()
        {
            let _ = child.kill().await;
        }
    }
}

fn shell_quote(word: &str) -> String {
    format!("'{}'", word.replace('\'', "'\\''"))
}

/// Reads the messages of the server until the stream ends.
async fn read_loop<R: AsyncBufRead + Unpin>(
    mut reader: R,
    shared: Arc<Shared>,
    out: mpsc::UnboundedSender<Value>,
) {
    while let Ok(Some(message)) = read_message(&mut reader).await {
        let id = message.get("id").cloned();
        match (message.get("method").and_then(Value::as_str), id) {
            // A request of the server gets an empty answer, so that it does not wait.
            (Some(_), Some(id)) => {
                let _ = out.send(json!({"jsonrpc": "2.0", "id": id, "result": Value::Null}));
            }
            (Some("textDocument/publishDiagnostics"), None) => store(&shared, &message),
            (None, Some(id)) => {
                if let Some(tx) = id.as_u64().and_then(|n| lock(&shared.pending).remove(&n)) {
                    let _ = tx.send(message);
                }
            }
            _ => {}
        }
    }
    // The stream ended: a request that waits gets an error at once.
    shared.closed.store(true, Ordering::SeqCst);
    lock(&shared.pending).clear();
    shared.changed.notify_waiters();
}

fn store(shared: &Shared, message: &Value) {
    let Some(params) = message.get("params") else {
        return;
    };
    let Some(path) = params.get("uri").and_then(Value::as_str).and_then(path_of) else {
        return;
    };
    let list: Vec<Diagnostic> = params
        .get("diagnostics")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(parse_diagnostic).collect())
        .unwrap_or_default();
    let version = params.get("version").and_then(Value::as_i64);
    {
        let mut all = lock(&shared.diagnostics);
        let count = all.get(&path).map_or(0, |listed| listed.count) + 1;
        all.insert(
            path,
            Listed {
                count,
                version,
                list,
            },
        );
    }
    shared.changed.notify_waiters();
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::{DuplexStream, ReadHalf, WriteHalf};

    type End = (BufReader<ReadHalf<DuplexStream>>, WriteHalf<DuplexStream>);

    /// The two ends: one for the client, one for the server that the test plays.
    fn pipes() -> (End, End) {
        let (a, b) = tokio::io::duplex(64 * 1024);
        let (ar, aw) = tokio::io::split(a);
        let (br, bw) = tokio::io::split(b);
        ((BufReader::new(ar), aw), (BufReader::new(br), bw))
    }

    /// A server that answers `initialize` and `shutdown`, publishes `publish` for each
    /// `didOpen` and `didChange`, and records the methods that it gets.
    fn fake_server(
        end: End,
        publish: Vec<Value>,
        methods: Arc<Mutex<Vec<String>>>,
        extra_request: bool,
    ) {
        tokio::spawn(async move {
            let (mut reader, mut writer) = end;
            while let Ok(Some(m)) = read_message(&mut reader).await {
                let method = m
                    .get("method")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                lock(&methods).push(method.clone());
                match method.as_str() {
                    "initialize" | "shutdown" => {
                        let reply = json!({"jsonrpc": "2.0", "id": m["id"], "result": {}});
                        write_message(&mut writer, &reply).await.unwrap();
                        if method == "initialize" && extra_request {
                            let ask = json!({"jsonrpc": "2.0", "id": 77, "method": "workspace/configuration", "params": {}});
                            write_message(&mut writer, &ask).await.unwrap();
                        }
                    }
                    "textDocument/didOpen" | "textDocument/didChange" => {
                        let uri = m["params"]["textDocument"]["uri"].clone();
                        let note = json!({
                            "jsonrpc": "2.0", "method": "textDocument/publishDiagnostics",
                            "params": {"uri": uri, "diagnostics": publish}
                        });
                        write_message(&mut writer, &note).await.unwrap();
                    }
                    "exit" => break,
                    "" => {
                        // The answer to a request of the server: record its id.
                        lock(&methods).push(format!("answer {}", m["id"]));
                    }
                    _ => {}
                }
            }
        });
    }

    fn undefined_name() -> Value {
        json!({
            "range": {"start": {"line": 11, "character": 4}, "end": {"line": 11, "character": 7}},
            "severity": 1, "code": "F821", "message": "Undefined name `foo`"
        })
    }

    async fn client(publish: Vec<Value>, extra: bool) -> (Client, Arc<Mutex<Vec<String>>>) {
        let (c, s) = pipes();
        let methods = Arc::new(Mutex::new(Vec::new()));
        fake_server(s, publish, methods.clone(), extra);
        let client = Client::connect(c.0, c.1, Path::new("/proj"), "python")
            .await
            .unwrap();
        (client, methods)
    }

    #[tokio::test]
    async fn the_handshake_sends_initialize_then_initialized() {
        let (client, methods) = client(vec![], false).await;
        client
            .update(Path::new("/proj/a.py"), "x", Duration::from_millis(50))
            .await;
        let seen = lock(&methods).clone();
        assert_eq!(seen[..2], ["initialize", "initialized"]);
    }

    #[tokio::test]
    async fn update_returns_the_diagnostics_that_the_server_publishes() {
        let (client, methods) = client(vec![undefined_name()], false).await;
        let path = Path::new("/proj/a b.py");
        let found = client
            .update(path, "foo", Duration::from_secs(2))
            .await
            .unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].severity, Severity::Error);
        assert_eq!((found[0].line, found[0].column), (11, 4));
        assert_eq!(found[0].code.as_deref(), Some("F821"));
        // A second change is a `didChange`, and the list comes again.
        let again = client
            .update(path, "bar", Duration::from_secs(2))
            .await
            .unwrap();
        assert_eq!(again.len(), 1);
        let seen = lock(&methods).clone();
        assert!(seen.contains(&"textDocument/didOpen".to_owned()));
        assert!(seen.contains(&"textDocument/didChange".to_owned()));
        assert!(seen.contains(&"textDocument/didSave".to_owned()));
        assert_eq!(client.latest(Some(path))[0].0, path);
    }

    #[tokio::test]
    async fn a_list_for_an_older_version_is_not_the_answer_to_a_newer_one() {
        let (c, s) = pipes();
        let (mut reader, mut writer) = s;
        let server = tokio::spawn(async move {
            while let Ok(Some(m)) = read_message(&mut reader).await {
                match m.get("method").and_then(Value::as_str) {
                    Some("initialize") => {
                        let r = json!({"jsonrpc": "2.0", "id": m["id"], "result": {}});
                        write_message(&mut writer, &r).await.unwrap();
                    }
                    // The list for the first text comes late: after the second text.
                    Some("textDocument/didChange") => {
                        let uri = &m["params"]["textDocument"]["uri"];
                        for (version, list) in [(1, json!([undefined_name()])), (2, json!([]))] {
                            let note = json!({
                                "jsonrpc": "2.0", "method": "textDocument/publishDiagnostics",
                                "params": {"uri": uri, "version": version, "diagnostics": list}
                            });
                            write_message(&mut writer, &note).await.unwrap();
                            tokio::time::sleep(Duration::from_millis(150)).await;
                        }
                    }
                    _ => {}
                }
            }
        });
        let client = Client::connect(c.0, c.1, Path::new("/proj"), "python")
            .await
            .unwrap();
        let path = Path::new("/proj/a.py");
        assert_eq!(
            client.update(path, "foo", Duration::from_millis(30)).await,
            None
        );
        let fixed = client.update(path, "x = 1", Duration::from_secs(2)).await;
        assert_eq!(fixed, Some(vec![]), "the list of the first text came back");
        server.abort();
    }

    #[tokio::test]
    async fn a_slow_server_gives_none_and_latest_has_the_list_after_it_comes() {
        let (c, s) = pipes();
        let (mut reader, mut writer) = s;
        let late = tokio::spawn(async move {
            while let Ok(Some(m)) = read_message(&mut reader).await {
                match m.get("method").and_then(Value::as_str) {
                    Some("initialize") => {
                        let r = json!({"jsonrpc": "2.0", "id": m["id"], "result": {}});
                        write_message(&mut writer, &r).await.unwrap();
                    }
                    Some("textDocument/didOpen") => {
                        tokio::time::sleep(Duration::from_millis(300)).await;
                        let note = json!({
                            "jsonrpc": "2.0", "method": "textDocument/publishDiagnostics",
                            "params": {"uri": m["params"]["textDocument"]["uri"], "diagnostics": [undefined_name()]}
                        });
                        write_message(&mut writer, &note).await.unwrap();
                    }
                    _ => {}
                }
            }
        });
        let client = Client::connect(c.0, c.1, Path::new("/proj"), "python")
            .await
            .unwrap();
        let path = Path::new("/proj/a.py");
        assert_eq!(
            client.update(path, "x", Duration::from_millis(30)).await,
            None
        );
        assert_eq!(client.latest(None), vec![]);
        tokio::time::sleep(Duration::from_millis(500)).await;
        assert_eq!(client.latest(Some(path))[0].1.len(), 1);
        late.abort();
    }

    #[tokio::test]
    async fn a_request_of_the_server_gets_an_answer_with_its_id() {
        let (client, methods) = client(vec![], true).await;
        client
            .update(Path::new("/proj/a.py"), "x", Duration::from_millis(100))
            .await;
        assert!(lock(&methods).contains(&"answer 77".to_owned()));
    }

    #[tokio::test]
    async fn shutdown_sends_shutdown_then_exit() {
        let (client, methods) = client(vec![], false).await;
        client.shutdown().await;
        tokio::time::sleep(Duration::from_millis(50)).await;
        let seen = lock(&methods).clone();
        let tail: Vec<&str> = seen.iter().rev().take(2).map(String::as_str).collect();
        assert_eq!(tail, ["exit", "shutdown"]);
    }

    #[tokio::test]
    async fn a_server_that_never_answers_initialize_is_an_error() {
        let (c, s) = pipes();
        // The server end stays open and silent.
        let _keep = s;
        let result = Client::connect_with(
            c.0,
            c.1,
            Path::new("/proj"),
            "python",
            Duration::from_millis(100),
        )
        .await;
        assert!(result.is_err());
    }

    #[test]
    fn a_path_survives_the_trip_through_a_uri() {
        let p = Path::new("/proj/a b/é#.py");
        let uri = uri_of(p);
        assert_eq!(uri, "file:///proj/a%20b/%C3%A9%23.py");
        assert_eq!(path_of(&uri).as_deref(), Some(p));
        assert_eq!(path_of("http://x"), None);
    }

    #[test]
    fn the_extension_of_a_file_picks_the_server() {
        let s = LspServer {
            command: "ruff".into(),
            args: vec![],
            language: "python".into(),
            extensions: vec!["py".into(), "pyi".into()],
        };
        assert!(s.handles(Path::new("a/b.py")) && s.handles(Path::new("x.pyi")));
        assert!(!s.handles(Path::new("a.pyc")) && !s.handles(Path::new("py")));
    }
}
