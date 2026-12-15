//! The models that `/models` lists: a built-in table, and a live lookup for Anthropic
//! and `OpenAI`. This module uses no Strands type, so a front end can call it directly.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use serde_json::Value;

/// One model in the list.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ModelEntry {
    /// The `provider/name` string that `Command::SwitchModel` takes.
    pub id: String,
    /// The provider's display name, when it gives one.
    pub label: Option<String>,
}

/// Where the models of a provider came from.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Source {
    BuiltIn,
    Live,
    /// The lookup failed. The text is a short reason for the header.
    LiveFailed(String),
}

/// The models of one provider.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderModels {
    pub provider: &'static str,
    /// What to set when the provider has no credentials.
    pub missing: Option<String>,
    pub source: Source,
    pub models: Vec<ModelEntry>,
}

/// The environment variables and the home directory, passed in for tests.
/// It has no `Debug`, because it holds the API keys.
#[derive(Clone, Default)]
pub struct Env {
    pub vars: HashMap<String, String>,
    pub home: Option<PathBuf>,
    /// The directory of the stored `ChatGPT` sign-in.
    pub auth: Option<PathBuf>,
}

const AWS_VARS: [&str; 6] = [
    "AWS_ACCESS_KEY_ID",
    "AWS_PROFILE",
    "AWS_BEARER_TOKEN_BEDROCK",
    "AWS_WEB_IDENTITY_TOKEN_FILE",
    "AWS_CONTAINER_CREDENTIALS_RELATIVE_URI",
    "AWS_CONTAINER_CREDENTIALS_FULL_URI",
];

const OTHER_VARS: [&str; 4] = [
    "ANTHROPIC_API_KEY",
    "ANTHROPIC_BASE_URL",
    "OPENAI_API_KEY",
    "OPENAI_BASE_URL",
];

impl Env {
    /// The variables that this module reads, from the process.
    pub fn from_process() -> Self {
        let vars = AWS_VARS
            .iter()
            .chain(&OTHER_VARS)
            .filter_map(|k| Some(((*k).to_owned(), std::env::var(k).ok()?)))
            .collect();
        Self {
            vars,
            home: std::env::var_os("HOME").map(PathBuf::from),
            auth: crate::chatgpt::auth_dir(),
        }
    }

    /// A variable that is set and not empty.
    fn get(&self, key: &str) -> Option<&str> {
        self.vars
            .get(key)
            .map(String::as_str)
            .filter(|v| !v.is_empty())
    }
}

/// The current models of each provider, in the order the list shows them. The ids are
/// from `model-info.json` in `strands` 0.1.0.
const BUILTIN: [(&str, &[&str]); 5] = [
    (
        "anthropic",
        &[
            "claude-fable-5-2",
            "claude-opus-5-5",
            "claude-sonnet-5-5",
            "claude-haiku-5-5",
        ],
    ),
    (
        "openai",
        &[
            "gpt-6.2-sol",
            "gpt-6.2-astra",
            "gpt-6.1-sol",
            "gpt-6.1-terra",
            "gpt-6-luna",
            "gpt-5.6",
        ],
    ),
    (
        "bedrock",
        &[
            "global.anthropic.claude-fable-5-2",
            "global.anthropic.claude-opus-5-5",
            "global.anthropic.claude-sonnet-5-5",
            "global.anthropic.claude-haiku-5-5",
        ],
    ),
    (
        "bedrock-mantle",
        &[
            "openai.gpt-6.1-sol",
            "openai.gpt-6.1-terra",
            "openai.gpt-5.6-luna",
        ],
    ),
    // The plan of the account decides which of these it can use.
    (
        "chatgpt",
        &["gpt-6.2-sol", "gpt-6.2-astra", "gpt-6.1-sol", "gpt-6-luna"],
    ),
];

/// Limit of one lookup request.
const LIMIT: Duration = Duration::from_secs(5);
/// A reply is untrusted text: these bound what the list keeps of it.
const MAX_BODY: usize = 4 * 1024 * 1024;
const MAX_ENTRIES: usize = 200;
const MAX_ID: usize = 128;
/// The API version that `strands` 0.1.0 sends.
const ANTHROPIC_VERSION: &str = "2026-10-21";

/// Words in an `OpenAI` model id that mark a model the agent cannot chat with.
const OPENAI_SKIP: [&str; 8] = [
    "embedding",
    "audio",
    "realtime",
    "tts",
    "transcribe",
    "image",
    "search",
    "instruct",
];

/// The built-in list. It needs no network.
pub fn builtin(env: &Env) -> Vec<ProviderModels> {
    BUILTIN
        .iter()
        .map(|(provider, names)| ProviderModels {
            provider,
            missing: missing(provider, env),
            source: Source::BuiltIn,
            models: names
                .iter()
                .map(|name| ModelEntry {
                    id: format!("{provider}/{name}"),
                    label: None,
                })
                .collect(),
        })
        .collect()
}

/// What to set for `provider`, when the environment has no credentials for it.
fn missing(provider: &str, env: &Env) -> Option<String> {
    let key = match provider {
        "anthropic" => "ANTHROPIC_API_KEY",
        "openai" => "OPENAI_API_KEY",
        "chatgpt" => {
            let signed_in = env.auth.as_deref().is_some_and(crate::chatgpt::signed_in);
            return (!signed_in).then(|| format!("run `{}`", crate::chatgpt::LOGIN));
        }
        // A guess: an instance role gives credentials with none of these.
        _ => {
            return (!has_aws(env)).then(|| "set AWS_PROFILE or AWS_ACCESS_KEY_ID".to_owned());
        }
    };
    env.get(key).is_none().then(|| format!("set {key}"))
}

fn has_aws(env: &Env) -> bool {
    AWS_VARS.iter().any(|k| env.get(k).is_some())
        || env.home.as_ref().is_some_and(|home| {
            ["credentials", "config"]
                .iter()
                .any(|f| home.join(".aws").join(f).is_file())
        })
}

/// The built-in list, with the live models of Anthropic and `OpenAI` where the provider
/// has a key and answers. A failed lookup keeps the built-in entries.
pub async fn list(env: &Env) -> Vec<ProviderModels> {
    let mut all = builtin(env);
    // No redirects: a redirect to another host must not get the key.
    let Ok(client) = reqwest::Client::builder()
        .timeout(LIMIT)
        .redirect(reqwest::redirect::Policy::none())
        .build()
    else {
        return all;
    };
    let (anthropic, openai) = tokio::join!(
        lookup(&client, env, "anthropic"),
        lookup(&client, env, "openai")
    );
    for (provider, result) in [("anthropic", anthropic), ("openai", openai)] {
        let slot = all.iter_mut().find(|p| p.provider == provider);
        match (slot, result) {
            (Some(p), Some(Ok(models))) => {
                p.source = Source::Live;
                p.models = models;
            }
            (Some(p), Some(Err(why))) => p.source = Source::LiveFailed(why),
            _ => {}
        }
    }
    all
}

/// Asks one provider for its models. `None` when the provider has no key.
async fn lookup(
    client: &reqwest::Client,
    env: &Env,
    provider: &str,
) -> Option<Result<Vec<ModelEntry>, String>> {
    let anthropic = provider == "anthropic";
    let (key, base, default, path) = if anthropic {
        (
            "ANTHROPIC_API_KEY",
            "ANTHROPIC_BASE_URL",
            "https://api.anthropic.com",
            "/v1/models?limit=1000",
        )
    } else {
        (
            "OPENAI_API_KEY",
            "OPENAI_BASE_URL",
            "https://api.openai.com/v1",
            "/models",
        )
    };
    let key = env.get(key)?;
    let base = env.get(base).unwrap_or(default).trim_end_matches('/');
    let request = client.get(format!("{base}{path}"));
    let request = if anthropic {
        request
            .header("x-api-key", key)
            .header("anthropic-version", ANTHROPIC_VERSION)
    } else {
        request.bearer_auth(key)
    };
    let models = fetch(request).await.map(|reply| {
        if anthropic {
            parse_anthropic(&reply)
        } else {
            parse_openai(&reply)
        }
    });
    Some(match models {
        Ok(m) if m.is_empty() => Err("empty reply".to_owned()),
        other => other,
    })
}

/// Sends the request and reads a JSON reply. An error is a short reason, and it never
/// has the key or the body of the reply.
async fn fetch(request: reqwest::RequestBuilder) -> Result<Value, String> {
    fn reason(e: &reqwest::Error) -> String {
        let why = if e.is_timeout() {
            "timeout"
        } else if e.is_builder() {
            "bad base URL"
        } else {
            "no network"
        };
        why.to_owned()
    }
    let mut reply = request.send().await.map_err(|e| reason(&e))?;
    if !reply.status().is_success() {
        return Err(format!("HTTP {}", reply.status().as_u16()));
    }
    let mut body = Vec::new();
    while let Some(chunk) = reply.chunk().await.map_err(|e| reason(&e))? {
        if body.len() + chunk.len() > MAX_BODY {
            return Err("reply too large".to_owned());
        }
        body.extend_from_slice(&chunk);
    }
    serde_json::from_slice(&body).map_err(|_| "bad reply".to_owned())
}

/// The objects in the `data` list of a reply.
fn data(reply: &Value) -> impl Iterator<Item = &Value> {
    reply
        .get("data")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
}

/// The models of an Anthropic reply, in its order.
fn parse_anthropic(reply: &Value) -> Vec<ModelEntry> {
    data(reply)
        .filter_map(|m| {
            let label = m.get("display_name").and_then(Value::as_str);
            entry("anthropic", m.get("id")?.as_str()?, label)
        })
        .take(MAX_ENTRIES)
        .collect()
}

/// The chat models of an `OpenAI` reply, newest first.
fn parse_openai(reply: &Value) -> Vec<ModelEntry> {
    let mut models: Vec<(i64, &str)> = data(reply)
        .filter_map(|m| {
            let id = m.get("id")?.as_str()?;
            let created = m.get("created").and_then(Value::as_i64).unwrap_or(0);
            chat_model(id).then_some((created, id))
        })
        .collect();
    models.sort_by_key(|(created, _)| std::cmp::Reverse(*created));
    models
        .into_iter()
        .filter_map(|(_, id)| entry("openai", id, None))
        .take(MAX_ENTRIES)
        .collect()
}

/// The `OpenAI` list has every kind of model. The names tell the chat models apart.
fn chat_model(id: &str) -> bool {
    let id = id.to_ascii_lowercase();
    let named = id.starts_with("gpt-")
        || id
            .strip_prefix('o')
            .is_some_and(|rest| rest.starts_with(|c: char| c.is_ascii_digit()));
    named && !OPENAI_SKIP.iter().any(|word| id.contains(word))
}

/// An entry from untrusted text: no control characters, and no overlong id.
fn entry(provider: &str, id: &str, label: Option<&str>) -> Option<ModelEntry> {
    let clean = |s: &str| -> String { s.chars().filter(|c| !c.is_control()).collect() };
    let id = clean(id);
    if id.is_empty() || id.chars().count() > MAX_ID {
        return None;
    }
    Some(ModelEntry {
        id: format!("{provider}/{id}"),
        label: label
            .map(|l| clean(l).chars().take(MAX_ID).collect::<String>())
            .filter(|l| !l.is_empty()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    fn env(vars: &[(&str, &str)]) -> Env {
        Env {
            vars: vars
                .iter()
                .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
                .collect(),
            home: None,
            auth: None,
        }
    }

    fn ids(models: &[ModelEntry]) -> Vec<&str> {
        models.iter().map(|m| m.id.as_str()).collect()
    }

    /// Plays a provider for one request. Returns its base URL and the request it got.
    async fn serve(status: &str, body: &str) -> (String, tokio::task::JoinHandle<String>) {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        let reply = format!(
            "HTTP/1.1 {status}\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
            body.len()
        );
        let task = tokio::spawn(async move {
            let (mut sock, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            let mut buf = [0u8; 1024];
            while !request.windows(4).any(|w| w == b"\r\n\r\n") {
                let n = sock.read(&mut buf).await.unwrap();
                if n == 0 {
                    break;
                }
                request.extend_from_slice(&buf[..n]);
            }
            sock.write_all(reply.as_bytes()).await.unwrap();
            String::from_utf8_lossy(&request).to_lowercase()
        });
        (url, task)
    }

    #[test]
    fn builtin_ids_name_their_provider_and_do_not_repeat() {
        let all = builtin(&Env::default());
        let names: Vec<&str> = all.iter().map(|p| p.provider).collect();
        assert_eq!(
            names,
            [
                "anthropic",
                "openai",
                "bedrock",
                "bedrock-mantle",
                "chatgpt"
            ]
        );
        let mut seen = std::collections::HashSet::new();
        for p in &all {
            assert!(
                !p.models.is_empty() && p.models.len() <= 6,
                "{}",
                p.provider
            );
            for m in &p.models {
                assert!(m.id.starts_with(&format!("{}/", p.provider)), "{}", m.id);
                assert!(seen.insert(m.id.clone()), "repeated: {}", m.id);
            }
        }
    }

    #[test]
    fn a_provider_without_credentials_says_what_to_set() {
        let all = builtin(&Env::default());
        assert!(all.iter().all(|p| p.missing.is_some()));
        assert_eq!(all[1].missing.as_deref(), Some("set OPENAI_API_KEY"));

        let all = builtin(&env(&[("ANTHROPIC_API_KEY", "k"), ("OPENAI_API_KEY", "")]));
        let ready: Vec<&str> = all
            .iter()
            .filter(|p| p.missing.is_none())
            .map(|p| p.provider)
            .collect();
        assert_eq!(ready, ["anthropic"]);

        let all = builtin(&env(&[("AWS_PROFILE", "dev")]));
        assert!(all[2].missing.is_none() && all[3].missing.is_none());
    }

    #[test]
    fn a_stored_sign_in_counts_as_the_credentials_of_chatgpt() {
        let dir = tempfile::tempdir().unwrap();
        let with_auth = Env {
            auth: Some(dir.path().to_owned()),
            ..Env::default()
        };
        assert_eq!(
            builtin(&with_auth)[4].missing.as_deref(),
            Some("run `buu login chatgpt`")
        );
        std::fs::write(dir.path().join("chatgpt.json"), "{}").unwrap();
        assert!(builtin(&with_auth)[4].missing.is_none());
    }

    #[test]
    fn an_aws_file_in_the_home_directory_counts_as_credentials() {
        let home = tempfile::tempdir().unwrap();
        std::fs::create_dir(home.path().join(".aws")).unwrap();
        let with_home = Env {
            home: Some(home.path().to_owned()),
            ..Env::default()
        };
        assert!(builtin(&with_home)[2].missing.is_some());
        std::fs::write(home.path().join(".aws/config"), "[default]\n").unwrap();
        assert!(builtin(&with_home)[2].missing.is_none());
    }

    #[test]
    fn an_anthropic_reply_parses_in_its_order() {
        let reply = json!({
            "data": [
                {"type": "model", "id": "claude-opus-5-5", "display_name": "Claude Opus 5.5", "created_at": "2026-09-01T00:00:00Z"},
                {"type": "model", "id": "claude-haiku-5-5", "display_name": "Claude Haiku 5.5"},
                {"type": "model", "display_name": "no id"}
            ],
            "has_more": false
        });
        let models = parse_anthropic(&reply);
        assert_eq!(
            ids(&models),
            ["anthropic/claude-opus-5-5", "anthropic/claude-haiku-5-5"]
        );
        assert_eq!(models[0].label.as_deref(), Some("Claude Opus 5.5"));
    }

    #[test]
    fn an_openai_reply_keeps_the_chat_models_newest_first() {
        let reply = json!({
            "object": "list",
            "data": [
                {"id": "gpt-5.4", "object": "model", "created": 100},
                {"id": "text-embedding-3-small", "object": "model", "created": 400},
                {"id": "o4-mini", "object": "model", "created": 300},
                {"id": "gpt-5-search-api", "object": "model", "created": 500},
                {"id": "omni-moderation-latest", "object": "model", "created": 600},
                {"id": "gpt-6.2-sol", "object": "model", "created": 200}
            ]
        });
        assert_eq!(
            ids(&parse_openai(&reply)),
            ["openai/o4-mini", "openai/gpt-6.2-sol", "openai/gpt-5.4"]
        );
    }

    #[test]
    fn a_reply_is_untrusted_text() {
        let long = "x".repeat(MAX_ID + 1);
        let reply = json!({"data": [
            {"id": "claude-\u{1b}[31mopus", "display_name": "Red\u{7} Opus"},
            {"id": long},
            {"id": "\u{1b}"}
        ]});
        let models = parse_anthropic(&reply);
        assert_eq!(ids(&models), ["anthropic/claude-[31mopus"]);
        assert_eq!(models[0].label.as_deref(), Some("Red Opus"));

        let many: Vec<Value> = (0..300).map(|i| json!({"id": format!("m{i}")})).collect();
        assert_eq!(parse_anthropic(&json!({"data": many})).len(), MAX_ENTRIES);
        assert_eq!(parse_anthropic(&json!({"data": "nope"})), []);
    }

    #[tokio::test]
    async fn a_good_reply_gives_the_live_models() {
        let body = r#"{"data":[{"id":"claude-new-9","display_name":"Claude New 9"}]}"#;
        let (url, server) = serve("200 OK", body).await;
        let all = list(&env(&[
            ("ANTHROPIC_API_KEY", "secret-key"),
            ("ANTHROPIC_BASE_URL", &format!("{url}/")),
        ]))
        .await;
        assert_eq!(all[0].source, Source::Live);
        assert_eq!(ids(&all[0].models), ["anthropic/claude-new-9"]);
        // A provider without a key gets no request and keeps its built-in entries.
        assert_eq!(all[1].source, Source::BuiltIn);
        let request = server.await.unwrap();
        assert!(
            request.starts_with("get /v1/models?limit=1000 "),
            "{request}"
        );
        assert!(request.contains("x-api-key: secret-key"), "{request}");
        assert!(
            request.contains("anthropic-version: 2026-10-21"),
            "{request}"
        );
    }

    #[tokio::test]
    async fn a_failed_lookup_keeps_the_built_in_models() {
        let (url, server) = serve("500 Internal Server Error", r#"{"error":"secret-key"}"#).await;
        let vars = env(&[("OPENAI_API_KEY", "secret-key"), ("OPENAI_BASE_URL", &url)]);
        let all = list(&vars).await;
        assert_eq!(all[1].source, Source::LiveFailed("HTTP 500".into()));
        assert_eq!(all[1].models, builtin(&vars)[1].models);
        let request = server.await.unwrap();
        assert!(request.starts_with("get /models "), "{request}");
        assert!(
            request.contains("authorization: bearer secret-key"),
            "{request}"
        );
    }

    #[tokio::test]
    async fn a_reply_without_models_and_a_dead_host_are_failures() {
        let (url, _server) = serve("200 OK", r#"{"data":[]}"#).await;
        let all = list(&env(&[("OPENAI_API_KEY", "k"), ("OPENAI_BASE_URL", &url)])).await;
        assert_eq!(all[1].source, Source::LiveFailed("empty reply".into()));

        // A port that nothing listens on.
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let url = format!("http://{}", listener.local_addr().unwrap());
        drop(listener);
        let all = list(&env(&[("OPENAI_API_KEY", "k"), ("OPENAI_BASE_URL", &url)])).await;
        assert_eq!(all[1].source, Source::LiveFailed("no network".into()));
    }
}
