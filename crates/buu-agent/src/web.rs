//! The checks before a `web_fetch` call: a denial of cloud metadata addresses, and one
//! approval for each host in a session.

use std::collections::HashSet;
use std::net::{Ipv4Addr, Ipv6Addr};
use std::sync::{Arc, Mutex, PoisonError};

use strands::hooks::BeforeToolCallEvent;
use strands::interventions::{InterventionAction, InterventionHandler, InterventionResult};
use tokio::sync::oneshot;
use url::{Host, Url};

use crate::driver::{Approval, ApprovalRequest};

/// The name of the tool that the guard watches.
pub const TOOL: &str = "web_fetch";

/// The hosts that the user approved in this session. Cloning gives the same set.
#[derive(Clone, Default)]
pub struct ApprovedHosts(Arc<Mutex<HashSet<String>>>);

impl ApprovedHosts {
    fn lock(&self) -> std::sync::MutexGuard<'_, HashSet<String>> {
        self.0.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn contains(&self, key: &str) -> bool {
        self.lock().contains(key)
    }

    fn insert(&self, key: String) {
        self.lock().insert(key);
    }

    /// Forgets each host, as a new session does.
    pub fn clear(&self) {
        self.lock().clear();
    }
}

/// The approval key of a URL: the host in lowercase, with the port if the URL has one.
/// `None` for a URL that does not parse or that is not `http` or `https`.
pub fn host_key(url: &str) -> Option<String> {
    let url = Url::parse(url.trim()).ok()?;
    if !matches!(url.scheme(), "http" | "https") {
        return None;
    }
    let host = url.host_str()?.to_lowercase();
    Some(match url.port() {
        Some(port) => format!("{host}:{port}"),
        None => host,
    })
}

const METADATA_NAMES: &[&str] = &[
    "metadata.google.internal",
    "metadata.goog",
    "instance-data",
    "instance-data.ec2.internal",
];

fn metadata_v4(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    (a == 169 && b == 254)
        || ip == Ipv4Addr::new(100, 100, 100, 200)
        || ip == Ipv4Addr::new(192, 0, 0, 192)
}

fn metadata_v6(ip: Ipv6Addr) -> bool {
    // fe80::/10, the AWS address, and an IPv4 address of the list in IPv6 form.
    ip.segments()[0] & 0xffc0 == 0xfe80
        || ip == Ipv6Addr::new(0xfd00, 0x0ec2, 0, 0, 0, 0, 0, 0x0254)
        || ip.to_ipv4_mapped().is_some_and(metadata_v4)
}

/// True for a cloud metadata address. The URL parser has turned forms such as `2852039166`
/// and `0xA9FEA9FE` into an IPv4 address by now.
pub fn is_metadata_host(url: &Url) -> bool {
    match url.host() {
        Some(Host::Ipv4(ip)) => metadata_v4(ip),
        Some(Host::Ipv6(ip)) => metadata_v6(ip),
        Some(Host::Domain(name)) => {
            let name = name.trim_end_matches('.').to_lowercase();
            METADATA_NAMES.contains(&name.as_str())
        }
        None => false,
    }
}

/// The check that runs before each `web_fetch` call.
pub struct WebFetchGuard {
    approval: Approval,
    has_policy: bool,
    approved: ApprovedHosts,
}

impl WebFetchGuard {
    pub fn new(approval: Approval, has_policy: bool, approved: ApprovedHosts) -> Self {
        Self {
            approval,
            has_policy,
            approved,
        }
    }

    /// `None` lets the call through, and `Some` is the reason to deny it.
    async fn check(&self, input: &serde_json::Value) -> Option<String> {
        let raw = input.get("url").and_then(serde_json::Value::as_str)?.trim();
        let Ok(url) = Url::parse(raw) else {
            return Some("web_fetch could not parse the URL.".to_owned());
        };
        if is_metadata_host(&url) {
            return Some("web_fetch does not fetch a cloud metadata address.".to_owned());
        }
        // Without a key there is no host to ask about, and no approval to look up.
        let Some(key) = host_key(raw) else {
            return Some("web_fetch fetches only http and https URLs.".to_owned());
        };
        if matches!(self.approval, Approval::Off) || self.approved.contains(&key) {
            return None;
        }
        match &self.approval {
            Approval::Deny if self.has_policy => None,
            Approval::Deny => {
                Some("web_fetch needs approval, and this mode cannot ask.".to_owned())
            }
            Approval::Ask(tx) => self.ask(tx, &key, input).await,
            Approval::Off => None,
        }
    }

    async fn ask(
        &self,
        tx: &tokio::sync::mpsc::UnboundedSender<ApprovalRequest>,
        key: &str,
        input: &serde_json::Value,
    ) -> Option<String> {
        let prompt = format!(
            "Approve \"{TOOL}\" for {key}? Later fetches of {key} run without a question in this session.\n  Input: {input}"
        );
        let (reply, answer) = oneshot::channel();
        let approved =
            tx.send(ApprovalRequest { prompt, reply }).is_ok() && answer.await.unwrap_or(false);
        if approved {
            self.approved.insert(key.to_owned());
            None
        } else {
            Some(format!("the user did not approve {key}."))
        }
    }
}

#[strands::async_trait]
impl InterventionHandler for WebFetchGuard {
    fn name(&self) -> &'static str {
        "buu:web-fetch"
    }

    async fn before_tool_call(
        &self,
        event: &mut BeforeToolCallEvent,
    ) -> InterventionResult<BeforeToolCallEvent> {
        if event.tool_use().name != TOOL {
            return Ok(InterventionAction::proceed());
        }
        let input = event.tool_use().input.clone();
        Ok(match self.check(&input).await {
            Some(reason) => InterventionAction::deny(reason),
            None => InterventionAction::proceed(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metadata(url: &str) -> bool {
        is_metadata_host(&Url::parse(url).unwrap())
    }

    #[test]
    fn a_host_key_is_the_host_in_lowercase_with_the_port() {
        assert_eq!(
            host_key("https://Docs.RS/tokio").as_deref(),
            Some("docs.rs")
        );
        assert_eq!(
            host_key("http://localhost:8080/x").as_deref(),
            Some("localhost:8080")
        );
        assert_eq!(
            host_key(" https://docs.rs:443/ ").as_deref(),
            Some("docs.rs")
        );
        assert_eq!(host_key("ftp://example.com"), None);
        assert_eq!(host_key("not a url"), None);
    }

    #[test]
    fn the_metadata_addresses_are_found_in_each_form() {
        for url in [
            "http://169.254.169.254/latest/meta-data/",
            "http://169.254.0.1/",
            "http://2852039166/",
            "http://0xA9FEA9FE/",
            "http://0251.0376.0251.0376/",
            "http://[::ffff:169.254.169.254]/",
            "http://[fd00:ec2::254]/",
            "http://[fe80::1]/",
            "http://100.100.100.200/",
            "http://192.0.0.192/",
            "http://metadata.google.internal./",
            "http://METADATA.GOOG/",
            "http://instance-data/",
            "http://instance-data.ec2.internal/",
        ] {
            assert!(metadata(url), "{url}");
        }
    }

    #[test]
    fn other_hosts_are_not_metadata_addresses() {
        for url in [
            "http://localhost:8080/",
            "http://10.0.0.5/",
            "https://example.com/",
            "http://169.253.1.1/",
            "http://[fec0::1]/",
            "http://100.100.100.201/",
            "http://metadata.example.com/",
        ] {
            assert!(!metadata(url), "{url}");
        }
    }

    async fn verdict(guard: &WebFetchGuard, url: &str) -> Option<String> {
        guard.check(&serde_json::json!({"url": url})).await
    }

    #[tokio::test]
    async fn off_lets_a_host_through_and_denies_metadata() {
        let guard = WebFetchGuard::new(Approval::Off, false, ApprovedHosts::default());
        assert_eq!(verdict(&guard, "https://docs.rs/").await, None);
        assert!(verdict(&guard, "http://169.254.169.254/").await.is_some());
        assert!(verdict(&guard, "nope").await.is_some());
    }

    #[tokio::test]
    async fn a_url_that_is_not_http_is_denied_in_each_mode() {
        let (tx, _rx) = tokio::sync::mpsc::unbounded_channel();
        for approval in [Approval::Off, Approval::Deny, Approval::Ask(tx)] {
            let guard = WebFetchGuard::new(approval, true, ApprovedHosts::default());
            for url in [
                "file:///etc/passwd",
                "ftp://example.com/a",
                "data:text/plain,hi",
            ] {
                let reason = verdict(&guard, url).await;
                assert!(
                    reason.as_deref().is_some_and(|r| r.contains("http")),
                    "{url}: {reason:?}"
                );
            }
        }
    }

    #[tokio::test]
    async fn deny_denies_unless_a_policy_decides() {
        let alone = WebFetchGuard::new(Approval::Deny, false, ApprovedHosts::default());
        assert!(verdict(&alone, "https://docs.rs/").await.is_some());
        let policy = WebFetchGuard::new(Approval::Deny, true, ApprovedHosts::default());
        assert_eq!(verdict(&policy, "https://docs.rs/").await, None);
        assert!(verdict(&policy, "http://169.254.169.254/").await.is_some());
    }

    #[tokio::test]
    async fn ask_asks_one_time_for_each_host_and_a_refusal_is_not_remembered() {
        let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel();
        let approved = ApprovedHosts::default();
        let guard = WebFetchGuard::new(Approval::Ask(tx), false, approved.clone());
        let answers = tokio::spawn(async move {
            let mut prompts = Vec::new();
            // Refuse the first question, approve the next two.
            for yes in [false, true, true] {
                let request = rx.recv().await.unwrap();
                prompts.push(request.prompt);
                request.reply.send(yes).unwrap();
            }
            prompts
        });
        assert!(verdict(&guard, "https://docs.rs/a").await.is_some());
        assert_eq!(verdict(&guard, "https://docs.rs/a").await, None);
        // The host is approved now, so this does not ask.
        assert_eq!(verdict(&guard, "https://DOCS.rs/b").await, None);
        // Another port is another host.
        assert_eq!(verdict(&guard, "https://docs.rs:8443/").await, None);
        let prompts = answers.await.unwrap();
        assert!(prompts[0].contains("docs.rs?") && prompts[2].contains("docs.rs:8443"));
        approved.clear();
        assert!(!approved.contains("docs.rs"));
    }
}
