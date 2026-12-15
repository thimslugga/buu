//! The `ChatGPT` subscription as a model provider: `chatgpt/NAME`.
//!
//! `rig` signs in and keeps the tokens fresh. The Responses model of `strands` talks to
//! the backend of the subscription, which is the Responses API with other credentials.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use rig_core::providers::auth::{AuthError, DeviceCodeHandler, FileTokenStore};
use rig_core::providers::chatgpt::PROVIDER_NAME;
use rig_core::providers::chatgpt::auth::{
    AuthSource, Authenticator, SignInMethod, SignInPrompt, SignedOut,
};
use serde_json::json;
use strands::models::openai::ApiKey;
use strands::models::{OpenAIClientConfig, OpenAIModel};
use strands_harness::Effort;

/// The start of a model string of this provider.
pub const PREFIX: &str = "chatgpt/";
/// The model that buu starts with after a sign-in, when no model is set.
pub const DEFAULT_MODEL: &str = "chatgpt/gpt-6.2-sol";
/// What the user runs to sign in.
pub const LOGIN: &str = "buu login chatgpt";

const BASE_URL: &str = "https://chatgpt.com/backend-api/codex";
/// The backend rejects a request with no instructions. The system prompt of the agent
/// replaces this text.
const INSTRUCTIONS: &str = "You are a helpful coding assistant.";
/// The value that `rig` gives at the sign-in, so that the backend sees one client.
const ORIGINATOR: &str = "rig";

/// The name of the model, when `model` is a model of this provider.
pub fn name(model: &str) -> Option<&str> {
    model.strip_prefix(PREFIX).filter(|name| !name.is_empty())
}

/// The `reasoning.effort` of the backend for a level of buu. `None` leaves the field out.
///
/// # Errors
///
/// Returns an error for `max`, which the backend does not have.
pub(crate) fn reasoning(effort: Option<Effort>) -> strands::Result<Option<&'static str>> {
    match effort {
        None | Some(Effort::Auto) => Ok(None),
        Some(Effort::Off) => Ok(Some("none")),
        Some(Effort::Max) => Err(strands::Error::other(
            "model_effort \"max\" is not a level of chatgpt/ models: use xhigh",
        )),
        Some(level) => Ok(Some(level.as_str())),
    }
}

/// The directory of the stored sign-in: `auth` in the config directory.
pub fn auth_dir() -> Option<PathBuf> {
    buu_config::config::config_dir().map(|dir| dir.join("auth"))
}

/// Whether `dir` has a stored sign-in. This does not check that the tokens still work.
pub fn signed_in(dir: &Path) -> bool {
    FileTokenStore::new(dir).path(PROVIDER_NAME).is_file()
}

fn dir() -> Result<PathBuf, String> {
    auth_dir().ok_or_else(|| "no home directory for the sign-in".to_owned())
}

/// The sign-in of `dir`. `device` shows a device code, and `None` never starts a sign-in.
fn authenticator(dir: &Path, device: Option<DeviceCodeHandler>) -> Authenticator {
    let allow = device.is_some();
    Authenticator::new(
        AuthSource::OAuth,
        FileTokenStore::new(dir),
        device.unwrap_or_default(),
        allow,
    )
    .with_app_name("buu")
}

/// Signs in and stores the tokens. `show` gets each line that the user must read: the
/// page to open, or the code to enter. With `device`, or with no desktop, the sign-in
/// uses a device code.
///
/// # Errors
///
/// Returns the reason when the sign-in fails or the tokens cannot be stored.
pub async fn sign_in(
    device: bool,
    show: impl Fn(String) + Send + Sync + 'static,
) -> Result<(), String> {
    let show = Arc::new(show);
    let code = {
        let show = show.clone();
        DeviceCodeHandler::new(move |prompt| {
            show(format!(
                "Open {} and enter the code {}",
                prompt.verification_uri, prompt.user_code
            ));
        })
    };
    let auth = authenticator(&dir()?, Some(code));
    let http = rig_reqwest::shared();
    auth.sign_in(&http, SignInMethod::detect(device), |prompt| match prompt {
        SignInPrompt::Browser(page) => show(format!(
            "Sign in on the page in your browser. If no page opened, open this address:\n{}",
            page.authorize_url
        )),
        SignInPrompt::BrowserUnavailable(reason) => {
            show(format!("The browser sign-in cannot start: {reason}"));
        }
    })
    .await
    .map(|_| ())
    .map_err(|e| e.to_string())
}

/// Removes the stored sign-in. The text says what happened.
///
/// # Errors
///
/// Returns the reason when the stored sign-in cannot be read or deleted.
pub async fn sign_out() -> Result<String, String> {
    let auth = authenticator(&dir()?, None);
    match auth.sign_out(&rig_reqwest::shared()).await {
        Ok(SignedOut::NotSignedIn) => Ok("not signed in".to_owned()),
        Ok(SignedOut::Forgotten { revoked: Ok(()) }) => Ok("signed out".to_owned()),
        Ok(SignedOut::Forgotten {
            revoked: Err(reason),
        }) => Ok(format!(
            "signed out here, but the provider did not revoke the tokens: {reason}"
        )),
        Err(e) => Err(e.to_string()),
    }
}

/// The model `name` of the subscription, for the stored sign-in.
///
/// # Errors
///
/// Returns an error when no sign-in is stored or its tokens cannot be refreshed.
pub(crate) async fn model(
    name: &str,
    effort: Option<&str>,
    session: &str,
) -> strands::Result<Arc<dyn strands::Model>> {
    let dir = dir().map_err(strands::Error::other)?;
    if !signed_in(&dir) {
        return Err(strands::Error::other(format!(
            "no ChatGPT sign-in: run `{LOGIN}`"
        )));
    }
    build(name, effort, session, authenticator(&dir, None), BASE_URL).await
}

/// The model over `auth`, with the backend at `base_url`.
async fn build(
    name: &str,
    effort: Option<&str>,
    session: &str,
    auth: Authenticator,
    base_url: &str,
) -> strands::Result<Arc<dyn strands::Model>> {
    let http = rig_reqwest::shared();
    // The account does not change with a refresh, so one lookup serves the model.
    let context = auth.auth_context(&http).await.map_err(|e| auth_error(&e))?;
    let mut headers = vec![
        ("originator".to_owned(), ORIGINATOR.to_owned()),
        // The backend routes its prompt cache by this header.
        ("session-id".to_owned(), session.to_owned()),
    ];
    if let Some(account) = context.account_id {
        headers.push(("ChatGPT-Account-Id".to_owned(), account));
    }
    // A token lasts a short time. rig returns the stored one and refreshes it when due.
    let key = ApiKey::setter(move || {
        let (auth, http) = (auth.clone(), http.clone());
        async move {
            let context = auth.auth_context(&http).await.map_err(|e| auth_error(&e))?;
            Ok(context.api_key.expose().to_owned())
        }
    });
    let mut params = json!({ "instructions": INSTRUCTIONS });
    if let Some(effort) = effort {
        params["reasoning"] = json!({ "effort": effort, "summary": "auto" });
    }
    let client = OpenAIClientConfig {
        base_url: Some(base_url.to_owned()),
        default_headers: headers,
        ..Default::default()
    };
    let model = OpenAIModel::builder()
        .model_id(name)
        .api_key(key)
        .client_config(client)
        .params(params)
        .build()?;
    Ok(Arc::new(model))
}

/// The error of a failed token lookup, with what the user runs to correct it.
fn auth_error(error: &AuthError) -> strands::Error {
    let text = error.to_string();
    // rig tells the user to look in the settings of an app, which buu does not have.
    let text = if text.contains("sign-in required") {
        format!("the ChatGPT sign-in is missing or expired: run `{LOGIN}`")
    } else {
        format!(
            "ChatGPT sign-in: {}. To sign in again, run `{LOGIN}`",
            text.trim_end_matches('.')
        )
    };
    strands::Error::other(text)
}

#[cfg(test)]
mod tests {
    use futures::StreamExt;
    use rig_core::providers::auth::MemoryTokenStore;
    use strands::models::ModelRequest;
    use strands::{Message, Model};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::TcpListener;

    use super::*;

    #[test]
    fn only_a_model_string_with_the_prefix_and_a_name_is_of_this_provider() {
        assert_eq!(name("chatgpt/gpt-6.2-sol"), Some("gpt-6.2-sol"));
        assert_eq!(name("chatgpt/"), None);
        assert_eq!(name("openai/gpt-6.2-sol"), None);
        assert_eq!(name("gpt-6.2-sol"), None);
    }

    #[test]
    fn the_default_model_is_the_one_that_rig_names() {
        let named = rig_core::providers::chatgpt::DEFAULT_MODEL;
        assert_eq!(name(DEFAULT_MODEL), Some(named));
    }

    #[test]
    fn a_level_of_buu_maps_to_a_level_of_the_backend() {
        assert_eq!(reasoning(None).unwrap(), None);
        assert_eq!(reasoning(Some(Effort::Auto)).unwrap(), None);
        assert_eq!(reasoning(Some(Effort::Off)).unwrap(), Some("none"));
        assert_eq!(reasoning(Some(Effort::Xhigh)).unwrap(), Some("xhigh"));
        assert!(reasoning(Some(Effort::Max)).is_err());
    }

    #[test]
    fn a_directory_is_signed_in_when_it_has_the_record() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!signed_in(dir.path()));
        std::fs::write(dir.path().join("chatgpt.json"), "{}").unwrap();
        assert!(signed_in(dir.path()));
    }

    /// A backend on `127.0.0.1` that answers one request with a short text. It returns
    /// the request that it got.
    async fn backend() -> (String, tokio::task::JoinHandle<String>) {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let base = format!(
            "http://{}/backend-api/codex",
            listener.local_addr().unwrap()
        );
        let got = tokio::spawn(async move {
            let (mut socket, _) = listener.accept().await.unwrap();
            let mut request = Vec::new();
            let mut buf = [0u8; 4096];
            // The head, then the body that `content-length` names.
            loop {
                let n = socket.read(&mut buf).await.unwrap();
                request.extend_from_slice(&buf[..n]);
                let text = String::from_utf8_lossy(&request);
                let Some(head) = text.find("\r\n\r\n") else {
                    continue;
                };
                let length: usize = text[..head]
                    .lines()
                    .find_map(|l| {
                        l.to_ascii_lowercase()
                            .strip_prefix("content-length:")?
                            .trim()
                            .parse()
                            .ok()
                    })
                    .unwrap_or(0);
                if request.len() >= head + 4 + length {
                    break;
                }
            }
            let events = [
                json!({"type": "response.output_text.delta", "delta": "hello"}),
                json!({"type": "response.completed", "response": {}}),
            ];
            let lines: Vec<String> = events.iter().map(|e| format!("data: {e}\n\n")).collect();
            let body = lines.concat();
            // The backend names no content type on its event stream.
            let reply = format!(
                "HTTP/1.1 200 OK\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{body}",
                body.len()
            );
            socket.write_all(reply.as_bytes()).await.unwrap();
            String::from_utf8_lossy(&request).into_owned()
        });
        (base, got)
    }

    fn token(account: Option<&str>) -> Authenticator {
        let source = AuthSource::AccessToken {
            access_token: "tok-123".to_owned(),
            account_id: account.map(str::to_owned),
        };
        Authenticator::new(
            source,
            MemoryTokenStore::default(),
            DeviceCodeHandler::default(),
            false,
        )
    }

    async fn ask(model: &Arc<dyn Model>) -> String {
        let request = ModelRequest::builder()
            .messages(vec![Message::user("hi")])
            .system_prompt("Be brief.")
            .build();
        let mut stream = model.stream_aggregated(request);
        let mut seen = Vec::new();
        while let Some(event) = stream.next().await {
            seen.push(format!("{:?}", event.unwrap()));
        }
        seen.concat()
    }

    #[tokio::test]
    async fn a_request_goes_to_the_backend_with_the_token_the_account_and_the_effort() {
        let (base, got) = backend().await;
        let model = build(
            "gpt-6.2-sol",
            Some("high"),
            "s1",
            token(Some("acct-9")),
            &base,
        )
        .await
        .unwrap();
        let seen = ask(&model).await;
        assert!(seen.contains("hello"), "{seen}");

        let request = got.await.unwrap();
        let (head, body) = request.split_once("\r\n\r\n").unwrap();
        let head = head.to_ascii_lowercase();
        assert!(
            head.starts_with("post /backend-api/codex/responses "),
            "{head}"
        );
        for line in [
            "authorization: bearer tok-123",
            "chatgpt-account-id: acct-9",
            "session-id: s1",
            "originator: rig",
        ] {
            assert!(head.contains(line), "{line}: {head}");
        }
        let body: serde_json::Value = serde_json::from_str(body).unwrap();
        assert_eq!(body["model"], "gpt-6.2-sol");
        assert_eq!(body["store"], false);
        assert_eq!(body["stream"], true);
        assert_eq!(
            body["reasoning"],
            json!({"effort": "high", "summary": "auto"})
        );
        // The backend rejects a request with no instructions and one with an output cap.
        assert!(
            body["instructions"].as_str().is_some_and(|s| !s.is_empty()),
            "{body}"
        );
        assert!(body.get("max_output_tokens").is_none(), "{body}");
        assert!(body.get("temperature").is_none(), "{body}");
    }

    #[tokio::test]
    async fn no_effort_and_no_account_send_neither_field() {
        let (base, got) = backend().await;
        let model = build("gpt-6.2-sol", None, "s1", token(None), &base)
            .await
            .unwrap();
        ask(&model).await;
        let request = got.await.unwrap();
        let (head, body) = request.split_once("\r\n\r\n").unwrap();
        assert!(
            !head.to_ascii_lowercase().contains("chatgpt-account-id"),
            "{head}"
        );
        let body: serde_json::Value = serde_json::from_str(body).unwrap();
        assert!(body.get("reasoning").is_none(), "{body}");
    }

    #[tokio::test]
    async fn a_model_with_no_stored_sign_in_names_the_command() {
        let dir = tempfile::tempdir().unwrap();
        let auth = authenticator(dir.path(), None);
        let error = build("gpt-6.2-sol", None, "s1", auth, "http://127.0.0.1:9")
            .await
            .err()
            .unwrap()
            .to_string();
        assert!(error.contains(LOGIN), "{error}");
        assert!(
            error.contains("missing or expired") && !error.contains("Settings"),
            "{error}"
        );
    }
}
