//! Minimal client for the mihomo (Clash) REST API.
//!
//! Only the endpoints this app needs are implemented. Every path segment and
//! query value goes through `reqwest::Url`, which percent-encodes group and
//! node names (they routinely contain spaces, `/`, and CJK characters).

use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use reqwest::{Method, StatusCode, Url};
use serde_json::{Value, json};

use crate::model::{Catalog, Connections, Mode, RuleEntry, RulesResponse, VersionInfo};

pub struct Api {
    base: Url,
    secret: String,
    client: reqwest::Client,
}

impl Api {
    pub fn new(host: &str, port: u16, secret: &str, timeout: Duration) -> Result<Self> {
        let base = Url::parse(&format!("http://{host}:{port}"))
            .with_context(|| format!("invalid API address {host}:{port}"))?;
        let client = reqwest::Client::builder()
            .timeout(timeout)
            .user_agent(concat!("mihomo-tui/", env!("CARGO_PKG_VERSION")))
            .build()
            .context("cannot build the HTTP client")?;
        Ok(Self {
            base,
            secret: secret.to_string(),
            client,
        })
    }

    pub fn address(&self) -> String {
        let host = self.base.host_str().unwrap_or("127.0.0.1");
        let port = self.base.port().unwrap_or(9090);
        format!("{host}:{port}")
    }

    fn url(&self, segments: &[&str]) -> Result<Url> {
        let mut url = self.base.clone();
        url.path_segments_mut()
            .map_err(|_| anyhow!("API address cannot hold a path"))?
            .extend(segments);
        Ok(url)
    }

    async fn request(&self, method: Method, url: Url, body: Option<Value>) -> Result<Value> {
        self.request_with_timeout(method, url, body, None).await
    }

    async fn request_with_timeout(
        &self,
        method: Method,
        url: Url,
        body: Option<Value>,
        timeout: Option<Duration>,
    ) -> Result<Value> {
        if std::env::var_os("MIHOMO_TUI_TRACE_HTTP").is_some() {
            // Never to stderr: the TUI owns the alternate screen, and a stray
            // line there corrupts the frame until the next full redraw. The
            // app log is the only diagnostic stream that is safe to write to.
            tracing::debug!(%method, %url, "http");
        }
        let mut request = self
            .client
            .request(method.clone(), url.clone())
            .header("Authorization", format!("Bearer {}", self.secret));
        if let Some(body) = body {
            request = request.json(&body);
        }
        if let Some(timeout) = timeout {
            request = request.timeout(timeout);
        }
        let response = request
            .send()
            .await
            .map_err(|err| anyhow!("{method} {} failed: {err}", url.path()))?;
        let status = response.status();
        let text = response.text().await.unwrap_or_default();
        if !status.is_success() {
            let detail = summarize(&text);
            bail!(
                "{} {}: HTTP {}{}",
                method,
                url.path(),
                status.as_u16(),
                if detail.is_empty() {
                    String::new()
                } else {
                    format!(" — {detail}")
                }
            );
        }
        if text.trim().is_empty() {
            return Ok(Value::Null);
        }
        serde_json::from_str::<Value>(&text).with_context(|| {
            format!(
                "{} {} returned non-JSON data: {}",
                method,
                url.path(),
                summarize(&text)
            )
        })
    }

    async fn get(&self, segments: &[&str]) -> Result<Value> {
        let url = self.url(segments)?;
        self.request(Method::GET, url, None).await
    }

    pub async fn version(&self) -> Result<VersionInfo> {
        let value = self.get(&["version"]).await?;
        serde_json::from_value(value).context("cannot parse /version")
    }

    /// `GET /proxies` plus `GET /providers/proxies` (best effort).
    pub async fn catalog(&self) -> Result<Catalog> {
        let proxies = self.get(&["proxies"]).await?;
        let providers = match self.get(&["providers", "proxies"]).await {
            Ok(value) => Some(value),
            Err(err) => {
                tracing::debug!(error = %err, "providers endpoint unavailable");
                None
            }
        };
        Catalog::parse(&proxies, providers.as_ref())
    }

    /// Select a node in a group.
    ///
    /// mihomo may run a health check for url-test and fallback groups before it
    /// answers, so this gets a generous timeout instead of the client default.
    pub async fn select(&self, group: &str, node: &str) -> Result<()> {
        let url = self.url(&["proxies", group])?;
        self.request_with_timeout(
            Method::PUT,
            url,
            Some(json!({ "name": node })),
            Some(Duration::from_secs(20)),
        )
        .await
        .map(|_| ())
    }

    /// Latency test for one node. Provider nodes are tested through their
    /// provider endpoint when the generic endpoint is unavailable.
    pub async fn test_node(
        &self,
        name: &str,
        provider: Option<&str>,
        test_url: &str,
        timeout_ms: u64,
    ) -> Result<u64> {
        let timeout = Duration::from_millis(timeout_ms + 3000);
        let url = self.url(&["proxies", name, "delay"])?;
        let mut url = url;
        url.query_pairs_mut()
            .append_pair("url", test_url)
            .append_pair("timeout", &timeout_ms.to_string());
        match self
            .request_with_timeout(Method::GET, url, None, Some(timeout))
            .await
        {
            Ok(value) => Ok(delay_from(&value)),
            Err(err) => {
                let Some(provider) = provider else {
                    return Err(err);
                };
                tracing::debug!(%err, provider, "falling back to provider healthcheck");
                let url = self.url(&["providers", "proxies", provider, name, "healthcheck"])?;
                let mut url = url;
                url.query_pairs_mut()
                    .append_pair("url", test_url)
                    .append_pair("timeout", &timeout_ms.to_string());
                let value = self
                    .request_with_timeout(Method::GET, url, None, Some(timeout))
                    .await
                    .with_context(|| format!("provider healthcheck for {name} failed"))?;
                Ok(delay_from(&value))
            }
        }
    }

    /// Latency test for every member of a group, in one request.
    pub async fn test_group(
        &self,
        group: &str,
        test_url: &str,
        timeout_ms: u64,
    ) -> Result<Vec<(String, u64)>> {
        let url = self.url(&["group", group, "delay"])?;
        let mut url = url;
        url.query_pairs_mut()
            .append_pair("url", test_url)
            .append_pair("timeout", &timeout_ms.to_string());
        let timeout = Duration::from_millis(timeout_ms + 3000);
        let value = self
            .request_with_timeout(Method::GET, url, None, Some(timeout))
            .await?;
        let Some(map) = value.as_object() else {
            bail!("group delay test returned no results");
        };
        Ok(map
            .iter()
            .map(|(name, delay)| (name.clone(), delay_from(delay)))
            .collect())
    }

    /// The core's live `/configs` document (mode, tun, ports, log level …).
    pub async fn configs(&self) -> Result<Value> {
        self.get(&["configs"]).await
    }

    pub async fn mode(&self) -> Result<Mode> {
        let value = self.get(&["configs"]).await?;
        let raw = value.get("mode").and_then(Value::as_str).unwrap_or("rule");
        Mode::parse(raw).ok_or_else(|| anyhow!("core reported unknown mode `{raw}`"))
    }

    pub async fn set_mode(&self, mode: Mode) -> Result<()> {
        let url = self.url(&["configs"])?;
        self.request(
            Method::PATCH,
            url,
            Some(json!({ "mode": mode.api_value() })),
        )
        .await
        .map(|_| ())
    }

    /// Hot-reload the running config from a file on disk.
    pub async fn reload(&self, path: &Path) -> Result<()> {
        let mut url = self.url(&["configs"])?;
        url.query_pairs_mut().append_pair("force", "true");
        let body = json!({ "path": path.display().to_string() });
        self.request_with_timeout(Method::PUT, url, Some(body), Some(Duration::from_secs(20)))
            .await
            .map(|_| ())
    }

    /// Enable or disable TUN mode on the running core.
    pub async fn set_tun(&self, enabled: bool) -> Result<()> {
        let mut tun = json!({ "enable": enabled });
        if enabled {
            // mihomo needs these to make a usable interface; harmless when the
            // config already carries its own values.
            tun["stack"] = json!("mixed");
            tun["auto-route"] = json!(true);
            tun["auto-detect-interface"] = json!(true);
            tun["dns-hijack"] = json!(["any:53"]);
        }
        let url = self.url(&["configs"])?;
        self.request_with_timeout(
            Method::PATCH,
            url,
            Some(json!({ "tun": tun })),
            Some(Duration::from_secs(15)),
        )
        .await
        .map(|_| ())
    }

    /// Whether the core reports TUN as enabled.
    pub async fn tun_enabled(&self) -> Result<bool> {
        let value = self.get(&["configs"]).await?;
        Ok(value
            .get("tun")
            .and_then(|tun| tun.get("enable"))
            .and_then(Value::as_bool)
            .unwrap_or(false))
    }

    pub async fn connections(&self) -> Result<Connections> {
        let value = self.get(&["connections"]).await?;
        serde_json::from_value(value).context("cannot parse /connections")
    }

    pub async fn rules(&self) -> Result<Vec<RuleEntry>> {
        let value = self.get(&["rules"]).await?;
        let resp: RulesResponse = serde_json::from_value(value).context("cannot parse /rules")?;
        Ok(resp.rules)
    }

    pub async fn close_connection(&self, id: &str) -> Result<()> {
        let url = self.url(&["connections", id])?;
        self.request(Method::DELETE, url, None).await.map(|_| ())
    }

    pub async fn close_all_connections(&self) -> Result<()> {
        let url = self.url(&["connections"])?;
        self.request(Method::DELETE, url, None).await.map(|_| ())
    }

    /// Liveness probe used while waiting for the core to come up. Only a
    /// successful `/version` counts: a `401` means something is listening but
    /// it is not a core that accepts our secret.
    pub async fn probe(&self) -> bool {
        matches!(self.probe_status().await, Ok(status) if status.is_success())
    }

    /// `true` when an API answers on the address but rejects our secret.
    pub async fn rejected_secret(&self) -> bool {
        matches!(self.probe_status().await, Ok(status) if status == StatusCode::UNAUTHORIZED)
    }

    async fn probe_status(&self) -> Result<StatusCode> {
        let url = self.url(&["version"])?;
        let response = self
            .client
            .get(url)
            .header("Authorization", format!("Bearer {}", self.secret))
            .timeout(Duration::from_millis(600))
            .send()
            .await?;
        Ok(response.status())
    }
}

/// Extract a delay value.
///
/// `/proxies/{name}/delay` answers `{"delay": 42}` while
/// `/group/{name}/delay` answers `{"node": 42}`, so both shapes are accepted,
/// along with string-encoded numbers.
pub fn delay_from(value: &Value) -> u64 {
    match value {
        Value::Number(number) => number.as_u64().unwrap_or(0),
        Value::String(text) => text.parse().unwrap_or(0),
        Value::Object(_) => value.get("delay").map(delay_from).unwrap_or(0),
        _ => 0,
    }
}

/// Keep error text short enough for one status line.
pub fn summarize(text: &str) -> String {
    let compact = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if compact.chars().count() <= 140 {
        compact
    } else {
        compact.chars().take(137).collect::<String>() + "..."
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn urls_encode_names() {
        let api = Api::new("127.0.0.1", 9090, "s", Duration::from_secs(1)).unwrap();
        let url = api.url(&["proxies", "香港 01/a"]).unwrap();
        assert_eq!(url.path(), "/proxies/%E9%A6%99%E6%B8%AF%2001%2Fa");
        assert_eq!(api.address(), "127.0.0.1:9090");
    }

    #[test]
    fn delay_parsing_accepts_both_shapes() {
        // /proxies/{name}/delay
        assert_eq!(delay_from(&serde_json::json!({"delay": 42})), 42);
        assert_eq!(delay_from(&serde_json::json!({"delay": "42"})), 42);
        // /group/{name}/delay maps node names straight to numbers
        assert_eq!(delay_from(&serde_json::json!(42)), 42);
        assert_eq!(delay_from(&serde_json::json!("42")), 42);
        assert_eq!(delay_from(&serde_json::json!({})), 0);
        assert_eq!(delay_from(&serde_json::json!(null)), 0);
    }

    #[test]
    fn long_errors_are_truncated() {
        let long = "x".repeat(500);
        let summary = summarize(&long);
        assert!(summary.chars().count() <= 140);
        assert!(summary.ends_with("..."));
        assert_eq!(summarize("a  b\n c"), "a b c");
    }
}
