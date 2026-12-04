//! GeoIP and GeoSite database prefetch.
//!
//! mihomo downloads its geo databases from GitHub the first time a config needs
//! them. On networks where GitHub is unreachable that turns into a fatal start
//! error (`can't initial GeoIP: can't download MMDB`), even though the profile
//! itself is fine. Before spawning the core this module makes sure the files the
//! config actually references are on disk, trying CDN mirrors first and GitHub
//! last.
//!
//! Nothing is downloaded when the profile does not use the databases, so a plain
//! rule set costs no network at all.

use std::path::Path;
use std::time::Duration;

use anyhow::{Context, Result, bail};

pub const GEOIP_MMDB: &str = "geoip.metadb";
pub const GEOIP_DAT: &str = "geoip.dat";
pub const GEOSITE_DAT: &str = "geosite.dat";
pub const ASN_MMDB: &str = "GeoLite2-ASN.mmdb";

/// CDN mirrors of the `meta-rules-dat` release branch, then the release itself.
const MIRRORS: &[&str] = &[
    "https://fastly.jsdelivr.net/gh/MetaCubeX/meta-rules-dat@release/",
    "https://gcore.jsdelivr.net/gh/MetaCubeX/meta-rules-dat@release/",
    "https://cdn.jsdelivr.net/gh/MetaCubeX/meta-rules-dat@release/",
    "https://github.com/MetaCubeX/meta-rules-dat/releases/download/latest/",
];

/// Smallest plausible database size; anything smaller is an error page.
const MIN_SIZE: usize = 64 * 1024;

/// Which databases a config needs.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Needed {
    pub geoip: bool,
    pub geosite: bool,
    pub asn: bool,
    /// `geodata-mode: true` makes mihomo read `geoip.dat` instead of the MMDB.
    pub geodata_mode: bool,
}

impl Needed {
    pub fn is_empty(&self) -> bool {
        !self.geoip && !self.geosite && !self.asn
    }

    /// File names the config depends on, in download order.
    pub fn files(&self) -> Vec<&'static str> {
        let mut files = Vec::new();
        if self.geoip {
            files.push(if self.geodata_mode {
                GEOIP_DAT
            } else {
                GEOIP_MMDB
            });
        }
        if self.geosite {
            files.push(GEOSITE_DAT);
        }
        if self.asn {
            files.push(ASN_MMDB);
        }
        files
    }
}

/// Inspect a config and report the databases it references.
///
/// Rules are matched case-sensitively by their leading keyword, anywhere in the
/// document, so `sub-rules` and logical (`and:`/`or:`) rules are covered too.
pub fn analyze(config_yaml: &str) -> Result<Needed> {
    let value: serde_yaml_ng::Value =
        serde_yaml_ng::from_str(config_yaml).context("the runtime config is not valid YAML")?;
    if !value.is_mapping() {
        bail!("the runtime config root must be a mapping");
    }
    let mut needed = Needed {
        geodata_mode: value
            .get("geodata-mode")
            .and_then(serde_yaml_ng::Value::as_bool)
            .unwrap_or(false),
        ..Needed::default()
    };
    scan(&value, &mut needed);
    Ok(needed)
}

fn scan(value: &serde_yaml_ng::Value, needed: &mut Needed) {
    match value {
        serde_yaml_ng::Value::String(text) => {
            let keyword = text.trim_start().to_ascii_uppercase();
            if keyword.starts_with("GEOIP,") {
                needed.geoip = true;
            } else if keyword.starts_with("GEOSITE,") {
                needed.geosite = true;
            } else if keyword.starts_with("IP-ASN,") || keyword.starts_with("ASN,") {
                needed.asn = true;
            }
        }
        serde_yaml_ng::Value::Sequence(items) => {
            for item in items {
                scan(item, needed);
            }
        }
        serde_yaml_ng::Value::Mapping(mapping) => {
            for (key, item) in mapping {
                scan(key, needed);
                scan(item, needed);
            }
        }
        _ => {}
    }
}

/// Files from `needed` that are missing from `runtime_dir`.
pub fn missing(runtime_dir: &Path, needed: &Needed) -> Vec<&'static str> {
    needed
        .files()
        .into_iter()
        .filter(|file| !runtime_dir.join(file).is_file())
        .collect()
}

/// One download attempt result.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Outcome {
    pub file: &'static str,
    pub result: Result<u64, String>,
}

/// Download every missing file into `runtime_dir`.
///
/// Errors are returned per file instead of aborting: one missing database should
/// not stop the core from starting when another one succeeded.
pub async fn ensure(runtime_dir: &Path, files: &[&'static str], timeout: Duration) -> Vec<Outcome> {
    let mut outcomes = Vec::new();
    for file in files {
        outcomes.push(Outcome {
            file,
            result: download(runtime_dir, file, timeout).await,
        });
    }
    outcomes
}

async fn download(runtime_dir: &Path, file: &str, timeout: Duration) -> Result<u64, String> {
    let client = reqwest::Client::builder()
        .timeout(timeout)
        .connect_timeout(Duration::from_secs(15))
        .user_agent(concat!("mihomo-tui/", env!("CARGO_PKG_VERSION")))
        .build()
        .map_err(|err| format!("cannot build the HTTP client: {err}"))?;

    let target = runtime_dir.join(file);
    let temp = runtime_dir.join(format!("{file}.part"));
    let mut last_error = String::new();
    for base in MIRRORS {
        let url = format!("{base}{file}");
        match client.get(&url).send().await {
            Ok(response) => {
                let status = response.status();
                if !status.is_success() {
                    last_error = format!("{url}: HTTP {}", status.as_u16());
                    continue;
                }
                let bytes = match response.bytes().await {
                    Ok(bytes) => bytes,
                    Err(err) => {
                        last_error = format!("{url}: {err}");
                        continue;
                    }
                };
                if bytes.len() < MIN_SIZE {
                    last_error = format!("{url}: only {} bytes, not a database", bytes.len());
                    continue;
                }
                if let Err(err) = std::fs::write(&temp, &bytes) {
                    last_error = format!("cannot write {}: {err}", temp.display());
                    continue;
                }
                if let Err(err) = std::fs::rename(&temp, &target) {
                    let _ = std::fs::remove_file(&temp);
                    last_error = format!("cannot move {} into place: {err}", file);
                    continue;
                }
                return Ok(bytes.len() as u64);
            }
            Err(err) => last_error = format!("{url}: {err}"),
        }
    }
    if last_error.is_empty() {
        last_error = "no mirror is configured".to_string();
    }
    Err(last_error)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CONFIG: &str = r#"
mixed-port: 7890
geodata-mode: false
rules:
  - DOMAIN-SUFFIX,cn,DIRECT
  - GEOIP,CN,DIRECT
  - MATCH,PROXY
"#;

    #[test]
    fn detects_geoip_rules() {
        let needed = analyze(CONFIG).unwrap();
        assert!(needed.geoip);
        assert!(!needed.geosite);
        assert!(!needed.asn);
        assert!(!needed.geodata_mode);
        assert_eq!(needed.files(), vec![GEOIP_MMDB]);
    }

    #[test]
    fn detects_geosite_and_asn_rules() {
        let config = r#"
rules:
  - GEOSITE,category-ads-all,REJECT
  - IP-ASN,13335,DIRECT
"#;
        let needed = analyze(config).unwrap();
        assert!(needed.geosite);
        assert!(needed.asn);
        assert_eq!(needed.files(), vec![GEOSITE_DAT, ASN_MMDB]);
    }

    #[test]
    fn geodata_mode_switches_to_the_dat_file() {
        let config = r#"
geodata-mode: true
rules:
  - GEOIP,CN,DIRECT
"#;
        let needed = analyze(config).unwrap();
        assert!(needed.geodata_mode);
        assert_eq!(needed.files(), vec![GEOIP_DAT]);
    }

    #[test]
    fn nested_rules_are_found() {
        let config = r#"
sub-rules:
  cn: "GEOIP,CN"
rules:
  - AND,((SUB-RULE,(NETWORK,tcp)),(SUB-RULE,cn)),DIRECT
  - MATCH,DIRECT
"#;
        assert!(analyze(config).unwrap().geoip);
    }

    #[test]
    fn keyword_matching_ignores_case_and_spacing() {
        let config = r#"
rules:
  - " geoip,CN,DIRECT"
  - GeoSite,cn,DIRECT
  - match,DIRECT
"#;
        let needed = analyze(config).unwrap();
        assert!(needed.geoip);
        assert!(needed.geosite);
    }

    #[test]
    fn a_plain_config_needs_nothing() {
        let needed = analyze("rules:\n  - MATCH,DIRECT\n").unwrap();
        assert!(needed.is_empty());
        assert!(needed.files().is_empty());
    }

    #[test]
    fn invalid_yaml_is_rejected() {
        assert!(analyze("- just\n- a list\n").is_err());
        assert!(analyze("rules: [unclosed").is_err());
    }

    #[test]
    fn missing_only_reports_absent_files() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join(GEOIP_MMDB), b"x").unwrap();
        let needed = Needed {
            geoip: true,
            geosite: true,
            asn: false,
            geodata_mode: false,
        };
        assert_eq!(missing(dir.path(), &needed), vec![GEOSITE_DAT]);
    }

    #[test]
    fn mirror_list_is_ordered_and_complete() {
        assert!(MIRRORS.len() >= 2);
        assert!(MIRRORS.last().unwrap().starts_with("https://github.com/"));
        for base in MIRRORS {
            assert!(base.ends_with('/'));
        }
    }
}
