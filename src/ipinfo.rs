//! Egress IP lookup for the home page.
//!
//! The request is routed through the local core's mixed port, so the result is
//! the address the *current node* presents to the internet — that is the number
//! worth showing next to a proxy. The service is configurable; the parser
//! accepts both the `ipinfo.io` and `ipapi.co` shapes.

use std::time::Duration;

use anyhow::{Context, Result, bail};
use serde_json::Value;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct IpInfo {
    pub ip: String,
    pub country_code: String,
    pub country: String,
    pub region: String,
    pub city: String,
    /// Network operator or organisation, without the ASN prefix.
    pub org: String,
    /// `AS4134` style identifier when the service reports one.
    pub asn: String,
    pub timezone: String,
}

impl IpInfo {
    /// `Xianyang, Shaanxi`, skipping the parts the service did not return.
    pub fn location(&self) -> String {
        let parts: Vec<&str> = [self.city.as_str(), self.region.as_str()]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect();
        if parts.is_empty() {
            "-".to_string()
        } else {
            parts.join(", ")
        }
    }

    /// `CN China` when both are known, otherwise whichever exists.
    pub fn country_label(&self) -> String {
        match (self.country_code.is_empty(), self.country.is_empty()) {
            (false, false) if !self.country.eq_ignore_ascii_case(&self.country_code) => {
                format!("{} {}", self.country_code, self.country)
            }
            (false, _) => self.country_code.clone(),
            (true, false) => self.country.clone(),
            (true, true) => "-".to_string(),
        }
    }

    /// `AS4134 Chinanet`.
    pub fn network_label(&self) -> String {
        match (self.asn.is_empty(), self.org.is_empty()) {
            (false, false) => format!("{} {}", self.asn, self.org),
            (false, true) => self.asn.clone(),
            (true, false) => self.org.clone(),
            (true, true) => "-".to_string(),
        }
    }

    /// One line for the home card: the whole thing is usually too wide.
    pub fn summary(&self) -> String {
        format!(
            "{} · {} · {}",
            self.ip,
            self.country_label(),
            self.network_label()
        )
    }
}

/// Parse a service response. Unknown or missing optional fields are fine; a
/// response without an address is not.
pub fn parse(value: &Value) -> Result<IpInfo> {
    let text = |key: &str| {
        value
            .get(key)
            .and_then(Value::as_str)
            .map(str::trim)
            .unwrap_or("")
            .to_string()
    };
    let ip = text("ip");
    if ip.is_empty() {
        let message = text("message");
        bail!(if message.is_empty() {
            "the service returned no ip address".to_string()
        } else {
            format!("the service said: {message}")
        });
    }
    let mut info = IpInfo {
        ip,
        country_code: text("country_code"),
        country: text("country_name"),
        region: text("region"),
        city: text("city"),
        org: text("org"),
        asn: text("asn"),
        timezone: text("timezone"),
    };
    // ipinfo.io reports the country as a two letter code and nothing else.
    if info.country_code.is_empty() {
        info.country_code = text("country");
    }
    if info.country.is_empty() {
        info.country = info.country_code.clone();
    }
    // ipinfo.io packs the ASN into `org`: "AS4134 Chinanet".
    if info.asn.is_empty() && info.org.starts_with("AS") {
        if let Some((head, rest)) = info.org.clone().split_once(' ') {
            let digits = head.trim_start_matches("AS");
            if !digits.is_empty() && digits.chars().all(|ch| ch.is_ascii_digit()) {
                info.asn = head.to_string();
                info.org = rest.trim().to_string();
            }
        }
    }
    Ok(info)
}

/// Fetch the egress IP information.
///
/// `proxy` is the local core's mixed inbound (`http://127.0.0.1:7890`); passing
/// it makes the answer describe the current node instead of the local machine.
pub async fn lookup(url: &str, proxy: Option<&str>, timeout: Duration) -> Result<IpInfo> {
    let mut builder = reqwest::Client::builder()
        .timeout(timeout)
        .connect_timeout(Duration::from_secs(8))
        .user_agent(concat!("mihomo-tui/", env!("CARGO_PKG_VERSION")))
        .redirect(reqwest::redirect::Policy::limited(3));
    if let Some(proxy) = proxy {
        builder = builder
            .proxy(reqwest::Proxy::all(proxy).with_context(|| format!("invalid proxy {proxy}"))?);
    }
    let client = builder.build().context("cannot build the HTTP client")?;
    let response = client
        .get(url)
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .await
        .with_context(|| format!("cannot reach {url}"))?;
    let status = response.status();
    let body = response.text().await.unwrap_or_default();
    if !status.is_success() {
        bail!(
            "HTTP {} from {url}: {}",
            status.as_u16(),
            crate::api::summarize(&body)
        );
    }
    let value: Value =
        serde_json::from_str(&body).with_context(|| format!("{url} did not answer with JSON"))?;
    parse(&value)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const IPINFO: &str = r#"{
      "ip": "108.70.34.33",
      "city": "Xianyang",
      "region": "Shaanxi",
      "country": "CN",
      "loc": "34.3420,108.7090",
      "org": "AS4134 Chinanet",
      "postal": "712000",
      "timezone": "Asia/Shanghai",
      "readme": "https://ipinfo.io/missingauth"
    }"#;

    const IPAPI: &str = r#"{
      "ip": "203.0.113.7",
      "city": "Tokyo",
      "region": "Tokyo",
      "country_code": "JP",
      "country_name": "Japan",
      "org": "Example Networks",
      "asn": "AS64500",
      "timezone": "Asia/Tokyo"
    }"#;

    #[test]
    fn ipinfo_shape_is_understood() {
        let info = parse(&json!(serde_json::from_str::<Value>(IPINFO).unwrap())).unwrap();
        assert_eq!(info.ip, "108.70.34.33");
        assert_eq!(info.country_code, "CN");
        assert_eq!(info.location(), "Xianyang, Shaanxi");
        assert_eq!(info.asn, "AS4134");
        assert_eq!(info.org, "Chinanet");
        assert_eq!(info.network_label(), "AS4134 Chinanet");
        assert_eq!(info.country_label(), "CN");
        assert_eq!(info.timezone, "Asia/Shanghai");
    }

    #[test]
    fn ipapi_shape_is_understood() {
        let info = parse(&json!(serde_json::from_str::<Value>(IPAPI).unwrap())).unwrap();
        assert_eq!(info.country_code, "JP");
        assert_eq!(info.country, "Japan");
        assert_eq!(info.country_label(), "JP Japan");
        assert_eq!(info.location(), "Tokyo, Tokyo");
        assert_eq!(info.network_label(), "AS64500 Example Networks");
    }

    #[test]
    fn summary_is_one_line() {
        let info = parse(&json!(serde_json::from_str::<Value>(IPINFO).unwrap())).unwrap();
        assert_eq!(info.summary(), "108.70.34.33 · CN · AS4134 Chinanet");
    }

    #[test]
    fn missing_fields_do_not_break_the_card() {
        let info = parse(&json!({"ip": "1.2.3.4"})).unwrap();
        assert_eq!(info.ip, "1.2.3.4");
        assert_eq!(info.location(), "-");
        assert_eq!(info.country_label(), "-");
        assert_eq!(info.network_label(), "-");
        assert_eq!(info.timezone, "");
    }

    #[test]
    fn a_response_without_an_ip_is_an_error() {
        let err = parse(&json!({"message": "rate limited"}))
            .unwrap_err()
            .to_string();
        assert!(err.contains("rate limited"), "{err}");
        assert!(parse(&json!({})).is_err());
    }

    #[test]
    fn asn_is_only_split_when_it_looks_like_one() {
        let info = parse(&json!({"ip": "1.2.3.4", "org": "AS   weird"})).unwrap();
        assert_eq!(info.asn, "");
        assert_eq!(info.org, "AS   weird");
        let info = parse(&json!({"ip": "1.2.3.4", "org": "ASN Corp"})).unwrap();
        assert_eq!(info.asn, "");
        assert_eq!(info.org, "ASN Corp");
    }
}
