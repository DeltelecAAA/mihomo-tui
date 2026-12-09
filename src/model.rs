//! Domain model shared by the UI and the backend.
//!
//! The shapes here mirror the mihomo (Clash) REST API closely enough that the
//! rest of the app never touches raw JSON.

use std::collections::BTreeMap;
use std::fmt;
use std::time::{SystemTime, UNIX_EPOCH};

use anyhow::{Result, anyhow, bail};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Mode {
    Rule,
    Global,
    Direct,
}

impl Mode {
    pub const ALL: [Self; 3] = [Self::Rule, Self::Global, Self::Direct];

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "rule" => Some(Self::Rule),
            "global" => Some(Self::Global),
            "direct" => Some(Self::Direct),
            _ => None,
        }
    }

    /// The value mihomo expects in `PATCH /configs`, and the value stored in
    /// `settings.yaml`. Never translated.
    pub fn id(self) -> &'static str {
        match self {
            Self::Rule => "rule",
            Self::Global => "global",
            Self::Direct => "direct",
        }
    }

    pub fn api_value(self) -> &'static str {
        self.id()
    }

    /// Catalog key for the name shown to the user.
    pub fn label_key(self) -> &'static str {
        match self {
            Self::Rule => "mode.rule",
            Self::Global => "mode.global",
            Self::Direct => "mode.direct",
        }
    }

    /// The name shown to the user, in the active interface language.
    pub fn label(self) -> &'static str {
        crate::i18n::t(self.label_key())
    }

    pub fn next(self) -> Self {
        match self {
            Self::Rule => Self::Global,
            Self::Global => Self::Direct,
            Self::Direct => Self::Rule,
        }
    }

    /// Position in [`Mode::ALL`], for cursors that point at the list rather
    /// than at the current value.
    pub fn index(self) -> usize {
        Self::ALL.iter().position(|mode| *mode == self).unwrap_or(0)
    }
}

impl fmt::Display for Mode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.label())
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum GroupKind {
    Selector,
    UrlTest,
    Fallback,
    LoadBalance,
    Relay,
}

impl GroupKind {
    pub fn parse(raw: &str) -> Option<Self> {
        match raw {
            "Selector" => Some(Self::Selector),
            "URLTest" => Some(Self::UrlTest),
            "Fallback" => Some(Self::Fallback),
            "LoadBalance" => Some(Self::LoadBalance),
            "Relay" => Some(Self::Relay),
            _ => None,
        }
    }

    /// Short tag shown in the group list.
    pub fn short(self) -> &'static str {
        match self {
            Self::Selector => "select",
            Self::UrlTest => "url-test",
            Self::Fallback => "fallback",
            Self::LoadBalance => "balance",
            Self::Relay => "relay",
        }
    }
}

/// One latency sample from `history`.
#[derive(Debug, Clone, Deserialize)]
pub struct DelayRecord {
    #[serde(default, deserialize_with = "de_u64_lenient")]
    pub delay: u64,
}

fn de_u64_lenient<'de, D>(deserializer: D) -> std::result::Result<u64, D::Error>
where
    D: serde::Deserializer<'de>,
{
    use serde::de::Error;
    let value = serde_json::Value::deserialize(deserializer)?;
    match value {
        serde_json::Value::Number(number) => Ok(number.as_u64().unwrap_or(0)),
        serde_json::Value::String(text) => Ok(text.parse().unwrap_or(0)),
        serde_json::Value::Null => Ok(0),
        _ => Err(D::Error::custom("delay must be a number")),
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(rename_all = "kebab-case", default)]
pub struct RawProxy {
    pub name: String,
    pub id: Option<String>,
    #[serde(rename = "type")]
    pub kind: String,
    pub now: Option<String>,
    pub all: Option<Vec<String>>,
    pub history: Vec<DelayRecord>,
    pub provider_name: Option<String>,
    pub hidden: bool,
    pub udp: bool,
    pub alive: bool,
}

impl RawProxy {
    pub fn is_group(&self) -> bool {
        self.all.is_some() || GroupKind::parse(&self.kind).is_some()
    }

    /// Latency of the most recent sample; `None` when never tested, `Some(0)`
    /// when the last test failed.
    pub fn delay(&self) -> Option<u64> {
        self.history.last().map(|record| record.delay)
    }
}

#[derive(Debug, Clone)]
pub struct NodeInfo {
    pub kind: String,
    pub delay: Option<u64>,
    pub history: Vec<u64>,
    pub provider: Option<String>,
    pub is_group: bool,
}

#[derive(Debug, Clone)]
pub struct Group {
    pub name: String,
    pub kind: GroupKind,
    pub now: Option<String>,
    pub members: Vec<String>,
    pub delay: Option<u64>,
}

/// Everything the proxies tab needs, built once per `/proxies` refresh.
#[derive(Debug, Clone, Default)]
pub struct Catalog {
    pub groups: Vec<Group>,
    entries: BTreeMap<String, NodeInfo>,
}

impl Catalog {
    /// Parse `GET /proxies` (and optionally `GET /providers/proxies`).
    pub fn parse(
        proxies: &serde_json::Value,
        providers: Option<&serde_json::Value>,
    ) -> Result<Self> {
        let map = proxies
            .get("proxies")
            .and_then(|value| value.as_object())
            .ok_or_else(|| anyhow!("response has no `proxies` object"))?;

        let mut catalog = Self::default();

        // Provider nodes first: group members may only exist there.
        if let Some(providers) = providers
            .and_then(|value| value.get("providers"))
            .and_then(|value| value.as_object())
        {
            for (provider_name, provider) in providers {
                // `Compatible` providers alias a group's members: their entries
                // are already present in the primary map.
                if provider.get("vehicleType").and_then(|value| value.as_str())
                    == Some("Compatible")
                {
                    continue;
                }
                let Some(list) = provider.get("proxies").and_then(|value| value.as_array()) else {
                    continue;
                };
                for raw in list {
                    let Ok(proxy) = serde_json::from_value::<RawProxy>(raw.clone()) else {
                        continue;
                    };
                    catalog.insert_entry(&proxy, Some(provider_name.clone()));
                }
            }
        }

        for raw in map.values() {
            let proxy: RawProxy = serde_json::from_value(raw.clone())
                .map_err(|err| anyhow!("cannot parse proxy: {err}"))?;
            if proxy.is_group() {
                if proxy.hidden {
                    continue;
                }
                let kind = GroupKind::parse(&proxy.kind).unwrap_or(GroupKind::Selector);
                catalog.groups.push(Group {
                    name: proxy.name.clone(),
                    kind,
                    now: proxy.now.clone(),
                    members: proxy.all.clone().unwrap_or_default(),
                    delay: proxy.delay(),
                });
                catalog.entries.insert(
                    proxy.name.clone(),
                    NodeInfo {
                        kind: proxy.kind.clone(),
                        delay: proxy.delay(),
                        provider: proxy.provider_name.clone(),
                        is_group: true,
                        history: Vec::new(),
                    },
                );
            } else {
                catalog.insert_entry(&proxy, proxy.provider_name.clone());
            }
        }

        // GLOBAL is a synthetic group; keep it reachable but out of the way.
        if let Some(index) = catalog
            .groups
            .iter()
            .position(|group| group.name == "GLOBAL")
        {
            let global = catalog.groups.remove(index);
            catalog.groups.push(global);
        }
        if catalog.groups.is_empty() {
            return Err(anyhow!("the running config defines no proxy groups"));
        }
        Ok(catalog)
    }

    fn insert_entry(&mut self, proxy: &RawProxy, provider: Option<String>) {
        if proxy.name.is_empty() || self.entries.contains_key(&proxy.name) {
            return;
        }
        self.entries.insert(
            proxy.name.clone(),
            NodeInfo {
                kind: proxy.kind.clone(),
                delay: proxy.delay(),
                history: proxy
                    .history
                    .iter()
                    .rev()
                    .take(6)
                    .map(|r| r.delay)
                    .collect::<Vec<_>>()
                    .into_iter()
                    .rev()
                    .collect(),
                provider,
                is_group: proxy.is_group(),
            },
        );
    }

    pub fn node(&self, name: &str) -> Option<&NodeInfo> {
        self.entries.get(name)
    }

    pub fn group_index(&self, name: &str) -> Option<usize> {
        self.groups.iter().position(|group| group.name == name)
    }

    /// Human readable type for a member that may be a group or a leaf node.
    pub fn kind_of(&self, name: &str) -> &str {
        self.entries
            .get(name)
            .map(|node| node.kind.as_str())
            .unwrap_or("?")
    }

    pub fn delay_of(&self, name: &str) -> Option<u64> {
        self.entries.get(name).and_then(|node| node.delay)
    }

    pub fn provider_of(&self, name: &str) -> Option<&str> {
        self.entries
            .get(name)
            .and_then(|node| node.provider.as_deref())
    }

    /// Return a copy with one node's latency replaced.
    pub fn with_delay(&self, name: &str, delay: u64) -> Self {
        let mut next = self.clone();
        if let Some(node) = next.entries.get_mut(name) {
            node.delay = Some(delay);
        }
        if let Some(group) = next.groups.iter_mut().find(|group| group.name == name) {
            group.delay = Some(delay);
        }
        next
    }

    /// Return a copy with every member of `group` updated from a group delay test.
    pub fn with_group_delays(&self, group: &str, delays: &[(String, u64)]) -> Self {
        let mut next = self.clone();
        let members: Vec<String> = next
            .groups
            .iter()
            .find(|candidate| candidate.name == group)
            .map(|candidate| candidate.members.clone())
            .unwrap_or_default();
        for (name, delay) in delays {
            if !members.iter().any(|member| member == name) {
                continue;
            }
            if let Some(node) = next.entries.get_mut(name) {
                node.delay = Some(*delay);
            }
        }
        next
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct VersionInfo {
    #[serde(default)]
    pub version: String,
    #[serde(default)]
    pub meta: bool,
}

impl VersionInfo {
    pub fn display(&self) -> String {
        if self.meta {
            format!("mihomo {}", self.version)
        } else if self.version.is_empty() {
            "unknown core".to_string()
        } else {
            format!("clash {}", self.version)
        }
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Connections {
    #[serde(rename = "downloadTotal")]
    pub download_total: u64,
    #[serde(rename = "uploadTotal")]
    pub upload_total: u64,
    /// mihomo sends `null` instead of `[]` when nothing is connected.
    #[serde(deserialize_with = "null_as_default")]
    pub connections: Vec<Connection>,
    pub memory: u64,
}

/// mihomo uses JSON `null` for empty lists in several responses.
fn null_as_default<'de, D, T>(deserializer: D) -> std::result::Result<T, D::Error>
where
    D: serde::Deserializer<'de>,
    T: Default + Deserialize<'de>,
{
    Ok(Option::<T>::deserialize(deserializer)?.unwrap_or_default())
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Connection {
    pub id: String,
    pub metadata: Metadata,
    pub upload: u64,
    pub download: u64,
    pub start: String,
    #[serde(deserialize_with = "null_as_default")]
    pub chains: Vec<String>,
    pub rule: String,
    #[serde(rename = "rulePayload")]
    pub rule_payload: String,
}

impl Connection {
    /// `host:port`, falling back to the destination IP.
    pub fn target(&self) -> String {
        let host = if self.metadata.host.is_empty() {
            self.metadata.destination_ip.as_str()
        } else {
            self.metadata.host.as_str()
        };
        if self.metadata.destination_port.is_empty() {
            host.to_string()
        } else {
            format!("{host}:{}", self.metadata.destination_port)
        }
    }

    /// The innermost proxy of the chain (the node actually used).
    pub fn node(&self) -> &str {
        self.chains.first().map(String::as_str).unwrap_or("-")
    }

    pub fn chain(&self) -> String {
        if self.chains.is_empty() {
            "-".to_string()
        } else {
            self.chains
                .iter()
                .rev()
                .cloned()
                .collect::<Vec<_>>()
                .join(" → ")
        }
    }

    pub fn process(&self) -> &str {
        self.metadata
            .process
            .as_deref()
            .or(self.metadata.process_path.as_deref())
            .unwrap_or("")
    }

    /// Seconds since the connection started, when the timestamp parses.
    pub fn age_seconds(&self) -> Option<i64> {
        let start = chrono::DateTime::parse_from_rfc3339(&self.start).ok()?;
        Some((chrono::Utc::now() - start.with_timezone(&chrono::Utc)).num_seconds())
    }
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Metadata {
    pub network: String,
    #[serde(rename = "type")]
    pub kind: String,
    pub host: String,
    #[serde(rename = "destinationIP")]
    pub destination_ip: String,
    #[serde(rename = "destinationPort")]
    pub destination_port: String,
    #[serde(rename = "sourceIP")]
    pub source_ip: String,
    #[serde(rename = "sourcePort")]
    pub source_port: String,
    pub process: Option<String>,
    #[serde(rename = "processPath")]
    pub process_path: Option<String>,
    #[serde(rename = "specialProxy")]
    pub special_proxy: Option<String>,
    #[serde(rename = "dscp")]
    pub dscp: u32,
}

/// Subscription traffic counters, as reported by `subscription-userinfo`.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Traffic {
    pub upload: u64,
    pub download: u64,
    pub total: u64,
    pub expire: u64,
}

impl Traffic {
    pub fn used(&self) -> u64 {
        self.upload.saturating_add(self.download)
    }

    /// 0..=100 when a quota is known.
    pub fn percent(&self) -> Option<u8> {
        if self.total == 0 {
            return None;
        }
        let used = self.used().min(self.total);
        Some(
            ((used as f64 / self.total as f64) * 100.0)
                .round()
                .clamp(0.0, 100.0) as u8,
        )
    }

    pub fn expired(&self) -> bool {
        self.expire > 0 && self.expire <= unix_now() as u64
    }
}

/// Compact byte-size text: `1.4 GB`, `820 KB`, ...
pub fn humanize_bytes(bytes: u64) -> String {
    const UNITS: [&str; 5] = ["B", "KB", "MB", "GB", "TB"];
    let mut value = bytes as f64;
    let mut unit = 0;
    while value >= 1024.0 && unit + 1 < UNITS.len() {
        value /= 1024.0;
        unit += 1;
    }
    if unit == 0 {
        format!("{bytes} B")
    } else {
        format!("{value:.1} {}", UNITS[unit])
    }
}

/// `1.4 GB/s` style text for the traffic indicators.
pub fn humanize_rate(bytes_per_second: u64) -> String {
    format!("{}/s", humanize_bytes(bytes_per_second))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum LogLevel {
    Debug,
    Info,
    Warning,
    Error,
}

impl LogLevel {
    pub fn tag(self) -> &'static str {
        match self {
            Self::Debug => "DBG",
            Self::Info => "INF",
            Self::Warning => "WRN",
            Self::Error => "ERR",
        }
    }

    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "debug" | "trace" => Some(Self::Debug),
            "info" => Some(Self::Info),
            "warning" | "warn" => Some(Self::Warning),
            "error" | "fatal" | "panic" => Some(Self::Error),
            _ => None,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Debug => "debug",
            Self::Info => "info",
            Self::Warning => "warning",
            Self::Error => "error",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogSource {
    Core,
    App,
}

impl LogSource {
    pub fn tag(self) -> &'static str {
        match self {
            Self::Core => "core",
            Self::App => "app",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct LogLine {
    pub ts: String,
    pub level: LogLevel,
    pub source: LogSource,
    pub text: String,
}

impl LogLine {
    pub fn app(level: LogLevel, text: impl Into<String>) -> Self {
        Self {
            ts: clock_now(),
            level,
            source: LogSource::App,
            text: text.into(),
        }
    }

    /// Parse one line of mihomo output. mihomo logs with logrus' text format:
    /// `time="..." level=info msg="..."`. Unstructured output (a panic trace,
    /// for example) is kept verbatim at info level.
    pub fn core(line: &str) -> Self {
        let mut level = LogLevel::Info;
        let mut message = line.trim().to_string();
        if let Some(index) = line.find("msg=\"") {
            let mut out = String::new();
            let mut chars = line[index + 5..].chars();
            while let Some(ch) = chars.next() {
                match ch {
                    '\\' => {
                        if let Some(escaped) = chars.next() {
                            out.push(escaped);
                        }
                    }
                    '"' => break,
                    other => out.push(other),
                }
            }
            message = out;
        }
        if let Some(index) = line.find("level=") {
            let rest = &line[index + 6..];
            let end = rest.find([' ', '"']).unwrap_or(rest.len());
            if let Some(parsed) = LogLevel::parse(&rest[..end]) {
                level = parsed;
            }
        }
        Self {
            ts: clock_now(),
            level,
            source: LogSource::Core,
            text: message,
        }
    }

    pub fn matches(&self, needle: &str) -> bool {
        if needle.is_empty() {
            return true;
        }
        let needle = needle.to_lowercase();
        self.text.to_lowercase().contains(&needle)
            || self.level.label().contains(&needle)
            || self.source.tag().contains(&needle)
    }
}

fn clock_now() -> String {
    chrono::Local::now().format("%H:%M:%S").to_string()
}

pub fn unix_now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs() as i64)
        .unwrap_or(0)
}

/// Compact "how long ago" text for profile timestamps.
pub fn humanize_age(seconds: i64) -> String {
    let ago = |key: &str, n: i64| crate::i18n::t_args(key, &[("n", &n.to_string())]);
    if seconds <= 0 {
        return crate::i18n::t("age.never").to_string();
    }
    let delta = unix_now() - seconds;
    if delta < 0 {
        return "just now".to_string();
    }
    match delta {
        0..=59 => "just now".to_string(),
        60..=3599 => ago("age.minutes", delta / 60),
        3600..=86_399 => ago("age.hours", delta / 3600),
        86_400..=2_591_999 => ago("age.days", delta / 86_400),
        _ => ago("age.months", delta / 2_592_000),
    }
}

/// Format a unix timestamp as a UTC date.
///
/// UTC on purpose: a provider's `expire` is one absolute instant, so rendering
/// it in local time showed a different date on different machines — and made the
/// frame tests depend on the runner's timezone.
pub fn format_date(seconds: i64) -> String {
    if seconds <= 0 {
        return "-".to_string();
    }
    chrono::DateTime::from_timestamp(seconds, 0)
        .map(|utc| utc.format("%Y-%m-%d").to_string())
        .unwrap_or_else(|| "-".to_string())
}

/// Parse a Clash YAML payload just enough to know it is a config we can run.
pub fn validate_profile_yaml(text: &str) -> Result<()> {
    if text.trim_start().starts_with('<') {
        bail!("the server returned HTML instead of a config (wrong user-agent?)");
    }
    let value: serde_yaml_ng::Value =
        serde_yaml_ng::from_str(text).map_err(|err| anyhow!("not valid YAML: {err}"))?;
    let mapping = value
        .as_mapping()
        .ok_or_else(|| anyhow!("the config root must be a mapping"))?;
    if !mapping.contains_key("proxies")
        && !mapping.contains_key("proxy-providers")
        && !mapping.contains_key("proxy-groups")
    {
        bail!("the config has no `proxies`, `proxy-providers` or `proxy-groups`");
    }
    Ok(())
}

/// Compact trend indicator for recent latency samples (oldest to newest).
pub fn delay_sparkline(history: &[u64], unicode: bool) -> String {
    if history.len() < 2 {
        return String::new();
    }
    let blocks_u = ['▁', '▂', '▃', '▄', '▅', '▆', '▇', '█'];
    let blocks_a = ['.', ':', '-', '=', '+', '*', '#', '@'];
    let max = history.iter().copied().max().unwrap_or(1).max(1);
    history
        .iter()
        .map(|&d| {
            if d == 0 {
                if unicode { '×' } else { 'x' }
            } else {
                let idx = ((d.saturating_mul(7)) / max).min(7) as usize;
                if unicode {
                    blocks_u[idx]
                } else {
                    blocks_a[idx]
                }
            }
        })
        .collect()
}

/// One routing rule returned by `GET /rules`.
#[derive(Debug, Clone, PartialEq, Eq, Deserialize)]
pub struct RuleEntry {
    #[serde(rename = "type", default)]
    pub rule_type: String,
    #[serde(default)]
    pub payload: String,
    #[serde(default)]
    pub proxy: String,
    #[serde(default)]
    pub size: i64,
}

#[derive(Debug, Clone, Default, Deserialize)]
pub struct RulesResponse {
    #[serde(default)]
    pub rules: Vec<RuleEntry>,
}

/// Simulate which rule matches a target domain or IP address.
///
/// Supports `DOMAIN`, `DOMAIN-SUFFIX`, `DOMAIN-KEYWORD`, `IP-CIDR`/`IP-CIDR6`,
/// and `MATCH` fallback without requiring external crates.
pub fn match_rule<'a>(rules: &'a [RuleEntry], raw_query: &str) -> Option<(usize, &'a RuleEntry)> {
    let query = raw_query
        .trim()
        .trim_start_matches("http://")
        .trim_start_matches("https://")
        .split('/')
        .next()
        .unwrap_or("")
        .split(':')
        .next()
        .unwrap_or("")
        .to_ascii_lowercase();
    if query.is_empty() {
        return None;
    }
    let query_ip: Option<std::net::IpAddr> = query.parse().ok();

    for (index, rule) in rules.iter().enumerate() {
        let kind = rule.rule_type.to_ascii_uppercase();
        let payload = rule.payload.trim().to_ascii_lowercase();
        let matched = match kind.as_str() {
            "DOMAIN" => query == payload,
            "DOMAIN-SUFFIX" => {
                query == payload
                    || (query.len() > payload.len()
                        && query.ends_with(&payload)
                        && query.as_bytes()[query.len() - payload.len() - 1] == b'.')
            }
            "DOMAIN-KEYWORD" => !payload.is_empty() && query.contains(&payload),
            "IP-CIDR" | "IP-CIDR6" => query_ip.is_some_and(|ip| ip_in_cidr(ip, &payload)),
            "MATCH" => true,
            _ => false,
        };
        if matched {
            return Some((index, rule));
        }
    }
    None
}

fn ip_in_cidr(ip: std::net::IpAddr, cidr: &str) -> bool {
    let Some((net_str, prefix_str)) = cidr.split_once('/') else {
        return cidr
            .parse::<std::net::IpAddr>()
            .map(|other| other == ip)
            .unwrap_or(false);
    };
    let Ok(prefix) = prefix_str.parse::<u32>() else {
        return false;
    };
    match (ip, net_str.parse::<std::net::IpAddr>()) {
        (std::net::IpAddr::V4(ip4), Ok(std::net::IpAddr::V4(net4))) => {
            if prefix == 0 {
                true
            } else if prefix > 32 {
                false
            } else {
                let mask = u32::MAX << (32 - prefix);
                (u32::from(ip4) & mask) == (u32::from(net4) & mask)
            }
        }
        (std::net::IpAddr::V6(ip6), Ok(std::net::IpAddr::V6(net6))) => {
            if prefix == 0 {
                true
            } else if prefix > 128 {
                false
            } else {
                let mask = u128::MAX << (128 - prefix);
                (u128::from(ip6) & mask) == (u128::from(net6) & mask)
            }
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const GROUPS: &str = r#"{
      "proxies": {
        "auto": {"name":"auto","type":"URLTest","all":["hk","jp"],"now":"hk","history":[{"delay":120}]},
        "hk": {"name":"hk","type":"Vmess","history":[{"delay":40}]},
        "jp": {"name":"jp","type":"Trojan","history":[]},
        "GLOBAL": {"name":"GLOBAL","type":"Selector","all":["auto","DIRECT"],"now":"auto"},
        "DIRECT": {"name":"DIRECT","type":"Direct"}
      }
    }"#;

    fn catalog() -> Catalog {
        let value: serde_json::Value = serde_json::from_str(GROUPS).unwrap();
        Catalog::parse(&value, None).unwrap()
    }

    #[test]
    fn groups_are_extracted_and_global_moves_last() {
        let catalog = catalog();
        assert_eq!(catalog.groups.len(), 2);
        assert_eq!(catalog.groups[0].name, "auto");
        assert_eq!(catalog.groups[1].name, "GLOBAL");
        assert_eq!(catalog.groups[0].kind, GroupKind::UrlTest);
        assert_eq!(catalog.groups[0].now.as_deref(), Some("hk"));
        assert_eq!(catalog.groups[0].members, vec!["hk", "jp"]);
    }

    #[test]
    fn leaves_are_not_groups_but_are_described() {
        let catalog = catalog();
        assert!(catalog.groups.iter().all(|group| group.name != "hk"));
        assert_eq!(catalog.kind_of("hk"), "Vmess");
        assert_eq!(catalog.delay_of("hk"), Some(40));
        assert_eq!(catalog.delay_of("jp"), None);
        assert_eq!(catalog.kind_of("missing"), "?");
    }

    #[test]
    fn group_delays_apply_to_members_only() {
        let catalog = catalog();
        let next = catalog.with_group_delays(
            "auto",
            &[
                ("hk".to_string(), 99),
                ("jp".to_string(), 0),
                ("other".to_string(), 5),
            ],
        );
        assert_eq!(next.delay_of("hk"), Some(99));
        assert_eq!(next.delay_of("jp"), Some(0));
        assert!(next.node("other").is_none());
    }

    #[test]
    fn node_delay_update_also_updates_group_row() {
        let catalog = catalog();
        let next = catalog.with_delay("auto", 77);
        assert_eq!(next.delay_of("auto"), Some(77));
        assert_eq!(
            next.groups
                .iter()
                .find(|group| group.name == "auto")
                .unwrap()
                .delay,
            Some(77)
        );
    }

    #[test]
    fn provider_nodes_become_entries() {
        let proxies: serde_json::Value = serde_json::from_str(GROUPS).unwrap();
        let providers: serde_json::Value = serde_json::from_str(
            r#"{"providers":{"sub":{"proxies":[{"name":"us","type":"Vless","history":[{"delay":210}]}]}}}"#,
        )
        .unwrap();
        let catalog = Catalog::parse(&proxies, Some(&providers)).unwrap();
        assert_eq!(catalog.kind_of("us"), "Vless");
        assert_eq!(catalog.delay_of("us"), Some(210));
        assert_eq!(catalog.provider_of("us"), Some("sub"));
    }

    #[test]
    fn empty_config_is_an_error() {
        let value: serde_json::Value = serde_json::from_str(r#"{"proxies":{}}"#).unwrap();
        assert!(Catalog::parse(&value, None).is_err());
    }

    #[test]
    fn mode_round_trips() {
        for mode in Mode::ALL {
            assert_eq!(Mode::parse(mode.label()), Some(mode));
            assert_eq!(mode.next().next().next(), mode);
        }
        assert_eq!(Mode::parse("GLOBAL"), Some(Mode::Global));
        assert_eq!(Mode::parse("nope"), None);
    }

    #[test]
    fn logrus_lines_are_parsed() {
        let line = LogLine::core(
            "time=\"2024-05-01T10:00:00+08:00\" level=warning msg=\"[TCP] dial timeout\"",
        );
        assert_eq!(line.level, LogLevel::Warning);
        assert_eq!(line.text, "[TCP] dial timeout");
        let plain = LogLine::core("panic: something broke");
        assert_eq!(plain.level, LogLevel::Info);
        assert_eq!(plain.text, "panic: something broke");
    }

    #[test]
    fn escaped_quotes_survive_log_parsing() {
        let line = LogLine::core(r#"level=error msg="failed: \"quoted\"" "#);
        assert_eq!(line.level, LogLevel::Error);
        assert_eq!(line.text, "failed: \"quoted\"");
    }

    #[test]
    fn log_filter_is_case_insensitive() {
        let line = LogLine::app(LogLevel::Error, "Subscription update FAILED");
        assert!(line.matches(""));
        assert!(line.matches("failed"));
        assert!(line.matches("err"));
        assert!(!line.matches("zzz"));
    }

    #[test]
    fn profile_validation_rejects_junk() {
        assert!(validate_profile_yaml("<html>nope</html>").is_err());
        assert!(validate_profile_yaml("proxies: {}").is_ok());
        assert!(validate_profile_yaml("port: 7890").is_err());
        assert!(validate_profile_yaml("proxies: [oops").is_err());
        assert!(validate_profile_yaml("proxy-groups: []").is_ok());
    }

    #[test]
    fn ages_are_humanized() {
        let now = unix_now();
        assert_eq!(humanize_age(now - 10), "just now");
        assert_eq!(humanize_age(now - 120), "2m ago");
        assert_eq!(humanize_age(now - 7200), "2h ago");
        assert_eq!(humanize_age(0), "never");
    }

    #[test]
    fn connections_parse_and_render() {
        let json = r#"{"downloadTotal":10,"uploadTotal":20,"connections":[
          {"id":"a","metadata":{"network":"tcp","type":"HTTP","host":"example.com","destinationIP":"1.2.3.4","destinationPort":"443"},
           "upload":1,"download":2,"start":"2024-01-01T00:00:00Z","chains":["hk","auto"],"rule":"RuleSet","rulePayload":"x"}]}"#;
        let parsed: Connections = serde_json::from_str(json).unwrap();
        assert_eq!(parsed.download_total, 10);
        assert_eq!(parsed.connections.len(), 1);
        let connection = &parsed.connections[0];
        assert_eq!(connection.target(), "example.com:443");
        assert_eq!(connection.chain(), "auto → hk");
        assert_eq!(connection.node(), "hk");
    }
}
