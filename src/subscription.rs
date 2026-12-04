//! Downloading and interpreting subscription payloads.

use std::time::Duration;

use anyhow::{Context, Result, anyhow, bail};
use reqwest::header::HeaderMap;

use crate::model::{Traffic, validate_profile_yaml};
use crate::profile::Profile;

/// Maximum accepted subscription size (compressed payloads are smaller, but
/// giant configs of a few thousand nodes stay well under this).
pub const MAX_BODY_BYTES: usize = 16 * 1024 * 1024;

#[derive(Debug, Clone)]
pub struct Fetch {
    pub body: String,
    pub traffic: Traffic,
    pub home: Option<String>,
    pub interval_hours: Option<u64>,
    pub suggested_name: Option<String>,
}

/// Download a subscription. `proxy` is an optional `http://host:port` used for
/// the request (the local core's inbound, when enabled).
pub async fn fetch(
    url: &str,
    user_agent: &str,
    proxy: Option<&str>,
    timeout: Duration,
) -> Result<Fetch> {
    let parsed =
        reqwest::Url::parse(url).with_context(|| format!("invalid subscription URL: {url}"))?;
    if !matches!(parsed.scheme(), "http" | "https") {
        bail!("subscription URL must use http or https");
    }
    let mut builder = reqwest::Client::builder()
        .timeout(timeout)
        .connect_timeout(Duration::from_secs(10))
        .user_agent(user_agent)
        .redirect(reqwest::redirect::Policy::limited(10));
    if let Some(proxy) = proxy {
        builder = builder
            .proxy(reqwest::Proxy::all(proxy).with_context(|| format!("invalid proxy {proxy}"))?);
    }
    let client = builder.build().context("cannot build the HTTP client")?;

    let response = client
        .get(parsed.clone())
        .header(reqwest::header::ACCEPT, "application/yaml, text/yaml, */*")
        .send()
        .await
        .with_context(|| format!("cannot reach {}", parsed.host_str().unwrap_or(url)))?;

    let status = response.status();
    if !status.is_success() {
        let detail = response
            .text()
            .await
            .map(|text| crate::api::summarize(&text))
            .unwrap_or_default();
        bail!(
            "the server returned HTTP {}{}",
            status.as_u16(),
            if detail.is_empty() {
                String::new()
            } else {
                format!(" — {detail}")
            }
        );
    }

    let headers = response.headers().clone();
    if let Some(length) = headers
        .get(reqwest::header::CONTENT_LENGTH)
        .and_then(|value| value.to_str().ok())
        .and_then(|value| value.parse::<usize>().ok())
        && length > MAX_BODY_BYTES
    {
        bail!("subscription is too large ({length} bytes)");
    }
    let bytes = response
        .bytes()
        .await
        .context("cannot read the response body")?;
    if bytes.len() > MAX_BODY_BYTES {
        bail!("subscription is too large ({} bytes)", bytes.len());
    }
    let body =
        String::from_utf8(bytes.to_vec()).map_err(|_| anyhow!("subscription is not UTF-8 text"))?;
    validate_body(&body)?;

    Ok(Fetch {
        traffic: parse_userinfo_header(&headers).unwrap_or_default(),
        home: parse_home(&headers),
        interval_hours: parse_update_interval(&headers),
        suggested_name: parse_disposition_name(&headers).or_else(|| name_from_url(&parsed)),
        body,
    })
}

/// Validate a payload and explain the common "this is not a Clash config" cases.
pub fn validate_body(body: &str) -> Result<()> {
    if body.trim().is_empty() {
        bail!("the subscription is empty");
    }
    if looks_like_base64_list(body) {
        bail!(
            "the subscription returned a base64 node list (v2rayN format); mihomo needs a Clash YAML config"
        );
    }
    if let Err(err) = validate_profile_yaml(body) {
        let text = err.to_string();
        if text.contains("HTML") {
            return Err(err);
        }
        bail!(
            "the subscription is not a Clash config: {text}. \
             Try a different user-agent in Settings"
        );
    }
    Ok(())
}

/// A single line of base64 that decodes to newline-separated proxy links.
pub fn looks_like_base64_list(body: &str) -> bool {
    let trimmed = body.trim();
    if trimmed.starts_with("proxies")
        || trimmed.starts_with("proxy-groups")
        || trimmed.contains(": ")
        || trimmed.starts_with('{')
    {
        return false;
    }
    if trimmed.contains('\n') {
        return false;
    }
    trimmed.len() > 24
        && trimmed
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || matches!(ch, '+' | '/' | '=' | '-' | '_'))
}

/// Parse `subscription-userinfo: upload=1; download=2; total=3; expire=4`.
pub fn parse_userinfo(raw: &str) -> Traffic {
    let mut traffic = Traffic::default();
    for part in raw.split(';') {
        let mut fields = part.splitn(2, '=');
        let key = fields.next().unwrap_or("").trim().to_ascii_lowercase();
        let value = fields.next().unwrap_or("").trim();
        if value.is_empty() {
            continue;
        }
        let number = value
            .parse::<u64>()
            .or_else(|_| value.parse::<f64>().map(|float| float as u64))
            .unwrap_or(0);
        match key.as_str() {
            "upload" => traffic.upload = number,
            "download" => traffic.download = number,
            "total" => traffic.total = number,
            "expire" => traffic.expire = number,
            _ => {}
        }
    }
    traffic
}

fn header_text<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

/// Look up a header by exact name, then by suffix (CDNs prepend prefixes).
fn header_text_suffix<'a>(headers: &'a HeaderMap, suffix: &str) -> Option<&'a str> {
    if let Some(value) = header_text(headers, suffix) {
        return Some(value);
    }
    headers.iter().find_map(|(name, value)| {
        let name = name.as_str();
        (name.len() > suffix.len() && name.ends_with(suffix))
            .then(|| value.to_str().ok())
            .flatten()
    })
}

pub fn parse_userinfo_header(headers: &HeaderMap) -> Option<Traffic> {
    header_text_suffix(headers, "subscription-userinfo").map(parse_userinfo)
}

pub fn parse_update_interval(headers: &HeaderMap) -> Option<u64> {
    header_text_suffix(headers, "profile-update-interval")
        .and_then(|value| value.trim().parse::<u64>().ok())
        .filter(|hours| *hours > 0)
}

pub fn parse_home(headers: &HeaderMap) -> Option<String> {
    header_text_suffix(headers, "profile-web-page-url")
        .map(str::trim)
        .filter(|value| value.starts_with("http://") || value.starts_with("https://"))
        .map(str::to_string)
}

/// Extract a display name from `Content-Disposition`.
pub fn parse_disposition_name(headers: &HeaderMap) -> Option<String> {
    let value = header_text(headers, "content-disposition")?;
    if value.trim().is_empty() {
        return None;
    }
    let mut name = None;
    for part in value.split(';') {
        let part = part.trim();
        if let Some(rest) = part.strip_prefix("filename*=") {
            // `UTF-8''name.yaml`
            let encoded = rest.rsplit_once("''").map(|(_, tail)| tail).unwrap_or(rest);
            name = Some(percent_decode(encoded));
        } else if let Some(rest) = part.strip_prefix("filename=") {
            name = Some(rest.trim_matches('"').to_string());
        }
    }
    let name = name?;
    let cleaned = sanitize_name(&name)?;
    Some(cleaned)
}

fn sanitize_name(raw: &str) -> Option<String> {
    let trimmed = raw.trim().trim_matches('"');
    if trimmed.is_empty() {
        return None;
    }
    let stem = trimmed
        .rsplit('/')
        .next()
        .unwrap_or(trimmed)
        .rsplit_once('.')
        .map(|(stem, _)| stem)
        .unwrap_or(trimmed);
    let stem = stem.trim();
    (!stem.is_empty()).then(|| stem.to_string())
}

fn name_from_url(url: &reqwest::Url) -> Option<String> {
    url.host_str().map(|host| {
        let host = host.trim_start_matches("www.");
        host.to_string()
    })
}

pub fn percent_decode(raw: &str) -> String {
    let bytes = raw.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && index + 2 < bytes.len()
            && let Ok(byte) = u8::from_str_radix(&raw[index + 1..index + 3], 16)
        {
            out.push(byte);
            index += 3;
            continue;
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8_lossy(&out).to_string()
}

/// Suggested profile name for a URL, used when the server sends no filename.
pub fn fallback_name(url: &str) -> String {
    reqwest::Url::parse(url)
        .ok()
        .and_then(|parsed| name_from_url(&parsed))
        .unwrap_or_else(|| "subscription".to_string())
}

/// Optional proxy URL used for downloads when "download via core" is on.
pub fn core_proxy_url(settings: &crate::settings::Settings) -> Option<String> {
    if settings.download_via_core {
        Some(format!("http://127.0.0.1:{}", settings.mixed_port))
    } else {
        None
    }
}

/// The URL a profile should be refreshed from.
pub fn refresh_url(profile: &Profile) -> Option<&str> {
    profile.url.as_deref().filter(|url| !url.trim().is_empty())
}

/// Whether a value typed into the "add subscription" dialog is a URL to download
/// rather than a file to import.
pub fn is_url(value: &str) -> bool {
    let value = value.trim().to_ascii_lowercase();
    value.starts_with("http://") || value.starts_with("https://")
}

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::{HeaderMap, HeaderValue};

    fn headers(pairs: &[(&'static str, &str)]) -> HeaderMap {
        let mut map = HeaderMap::new();
        for (name, value) in pairs {
            map.insert(*name, HeaderValue::from_str(value).unwrap());
        }
        map
    }

    #[test]
    fn userinfo_is_parsed() {
        let traffic =
            parse_userinfo("upload=1024; download=2048; total=1048576; expire=1900000000");
        assert_eq!(traffic.upload, 1024);
        assert_eq!(traffic.download, 2048);
        assert_eq!(traffic.total, 1_048_576);
        assert_eq!(traffic.expire, 1_900_000_000);
        assert_eq!(traffic.percent(), Some(0));
    }

    #[test]
    fn userinfo_tolerates_spaces_and_junk() {
        let traffic = parse_userinfo(" upload = 10 ; download=abc; total=100; foo=2; expire= ");
        assert_eq!(traffic.upload, 10);
        assert_eq!(traffic.download, 0);
        assert_eq!(traffic.total, 100);
        assert_eq!(traffic.expire, 0);
        assert_eq!(traffic.percent(), Some(10));
    }

    #[test]
    fn headers_are_read_case_insensitively_and_by_suffix() {
        let map = headers(&[
            ("x-subscription-userinfo", "upload=1; total=2"),
            ("profile-update-interval", "12"),
            ("profile-web-page-url", "https://example.com/user"),
        ]);
        assert_eq!(parse_userinfo_header(&map).unwrap().total, 2);
        assert_eq!(parse_update_interval(&map), Some(12));
        assert_eq!(
            parse_home(&map).as_deref(),
            Some("https://example.com/user")
        );
    }

    #[test]
    fn disposition_names_are_extracted() {
        let plain = headers(&[(
            "content-disposition",
            "attachment; filename=\"My Sub.yaml\"",
        )]);
        assert_eq!(parse_disposition_name(&plain).as_deref(), Some("My Sub"));

        let encoded = headers(&[(
            "content-disposition",
            "attachment; filename*=UTF-8''%E6%9C%BA%E5%9C%BA.yaml",
        )]);
        assert_eq!(parse_disposition_name(&encoded).as_deref(), Some("机场"));

        let plain_unquoted = headers(&[("content-disposition", "attachment; filename=a.yml")]);
        assert_eq!(
            parse_disposition_name(&plain_unquoted).as_deref(),
            Some("a")
        );
    }

    #[test]
    fn base64_payloads_are_detected() {
        let list = "dmxlc3M6Ly9leGFtcGxlLmNvbTo0NDM=dmxlc3M6Ly9example";
        assert!(looks_like_base64_list(list));
        assert!(!looks_like_base64_list("proxies: []"));
        assert!(!looks_like_base64_list("mixed-port: 7890"));
        assert!(!looks_like_base64_list("{json}"));
    }

    #[test]
    fn invalid_bodies_are_explained() {
        let err = validate_body("<html>").unwrap_err().to_string();
        assert!(err.contains("HTML"), "{err}");
        let err = validate_body("dmxlc3M6Ly9leGFtcGxlLmNvbTo0NDM=")
            .unwrap_err()
            .to_string();
        assert!(err.contains("base64"), "{err}");
        let err = validate_body("proxies: [a").unwrap_err().to_string();
        assert!(err.contains("Clash"), "{err}");
        assert!(validate_body("proxies: []\nproxy-groups: []\n").is_ok());
        assert!(validate_body("").is_err());
    }

    #[test]
    fn percent_decoding_handles_utf8() {
        assert_eq!(percent_decode("%E4%B8%AD%E6%96%87"), "中文");
        assert_eq!(percent_decode("plain"), "plain");
        assert_eq!(percent_decode("%ZZ"), "%ZZ");
    }
}
