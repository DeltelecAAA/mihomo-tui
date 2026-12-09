//! Profile (subscription) storage: an index file plus one payload file each.

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::model::{Traffic, unix_now, validate_profile_yaml};
use crate::paths::{Paths, read_optional, write_atomic_private};

pub const INDEX_HEADER: &str = "\
# mihomo-tui subscriptions
# `selected` names the profile whose config is written to runtime/config.yaml.
";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ProfileKind {
    #[default]
    Remote,
    Local,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub uid: String,
    pub name: String,
    pub kind: ProfileKind,
    pub url: Option<String>,
    /// For a local profile: the file it was imported from, re-read on update.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// Payload file name inside `<root>/profiles`, always `<uid>.yaml`.
    pub file: String,
    pub updated_at: Option<i64>,
    /// `profile-update-interval` header, in hours.
    pub interval_hours: Option<u64>,
    /// `profile-web-page-url` header.
    pub home: Option<String>,
    pub traffic: Traffic,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            uid: String::new(),
            name: String::new(),
            kind: ProfileKind::Remote,
            url: None,
            source: None,
            file: String::new(),
            updated_at: None,
            interval_hours: None,
            home: None,
            traffic: Traffic::default(),
        }
    }
}

impl Profile {
    pub fn host(&self) -> String {
        if self.kind == ProfileKind::Local {
            // Nothing is downloaded, so there is no server to name.
            return "local".to_string();
        }
        self.url
            .as_deref()
            .and_then(|url| reqwest::Url::parse(url).ok())
            .and_then(|url| url.host_str().map(str::to_string))
            .unwrap_or_else(|| "-".to_string())
    }

    /// Where an update should read its next payload from.
    pub fn refresh_source(&self) -> Option<&str> {
        match self.kind {
            ProfileKind::Local => self.source.as_deref(),
            ProfileKind::Remote => self.url.as_deref(),
        }
    }

    /// When this profile is next due for an automatic update, in unix seconds.
    ///
    /// Only remote profiles qualify: a local one has no provider to ask, and
    /// re-reading it on a timer would fight whoever is editing the file.
    pub fn due_at(&self) -> Option<i64> {
        if self.kind != ProfileKind::Remote {
            return None;
        }
        let hours = self.interval_hours.filter(|hours| *hours > 0)?;
        let updated_at = self.updated_at?;
        Some(updated_at.saturating_add((hours as i64).saturating_mul(3600)))
    }

    /// Whether the interval the subscription declared has elapsed.
    pub fn is_due(&self, now: i64) -> bool {
        self.due_at().is_some_and(|due_at| now >= due_at)
    }

    pub fn updated_age(&self) -> String {
        match self.updated_at {
            Some(seconds) => crate::model::humanize_age(seconds),
            None => "never".to_string(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct ProfileIndex {
    pub selected: Option<String>,
    pub profiles: Vec<Profile>,
}

#[derive(Debug, Clone)]
pub struct ProfileStore {
    paths: Paths,
    index: ProfileIndex,
}

impl ProfileStore {
    pub fn load(paths: &Paths) -> Result<Self> {
        let Some(text) = read_optional(&paths.index_file)? else {
            return Ok(Self {
                paths: (*paths).clone(),
                index: ProfileIndex::default(),
            });
        };
        let index: ProfileIndex = serde_yaml_ng::from_str(&text)
            .with_context(|| format!("cannot parse {}", paths.index_file.display()))?;
        // Drop entries whose payload vanished, so the UI never shows a broken row.
        let profiles = index
            .profiles
            .into_iter()
            .filter(|profile| {
                is_safe_payload_filename(&profile.file)
                    && paths.profiles.join(&profile.file).is_file()
            })
            .collect();
        let mut index = ProfileIndex {
            selected: index.selected,
            profiles,
        };
        if let Some(selected) = &index.selected
            && !index
                .profiles
                .iter()
                .any(|profile| &profile.uid == selected)
        {
            index.selected = index.profiles.first().map(|profile| profile.uid.clone());
        }
        Ok(Self {
            paths: (*paths).clone(),
            index,
        })
    }

    pub fn save(&self) -> Result<()> {
        let body = serde_yaml_ng::to_string(&self.index).context("cannot serialize profiles")?;
        write_atomic_private(&self.paths.index_file, &format!("{INDEX_HEADER}\n{body}"))
    }

    pub fn items(&self) -> &[Profile] {
        &self.index.profiles
    }

    pub fn is_empty(&self) -> bool {
        self.index.profiles.is_empty()
    }

    pub fn len(&self) -> usize {
        self.index.profiles.len()
    }

    pub fn selected_uid(&self) -> Option<&str> {
        self.index.selected.as_deref()
    }

    pub fn selected(&self) -> Option<&Profile> {
        let uid = self.index.selected.as_deref()?;
        self.get(uid)
    }

    pub fn get(&self, uid: &str) -> Option<&Profile> {
        self.index
            .profiles
            .iter()
            .find(|profile| profile.uid == uid)
    }

    pub fn index_of(&self, uid: &str) -> Option<usize> {
        self.index
            .profiles
            .iter()
            .position(|profile| profile.uid == uid)
    }

    fn payload_path(&self, file: &str) -> Result<std::path::PathBuf> {
        if !is_safe_payload_filename(file) {
            bail!("unsafe profile payload filename: {file}");
        }
        Ok(self.paths.profiles.join(file))
    }

    pub fn body_of(&self, profile: &Profile) -> Result<String> {
        let path = self.payload_path(&profile.file)?;
        std::fs::read_to_string(&path).with_context(|| format!("cannot read {}", path.display()))
    }

    /// Create a remote profile from an already validated payload.
    pub fn create_remote(
        &mut self,
        name: String,
        url: String,
        body: &str,
        traffic: Traffic,
        home: Option<String>,
        interval_hours: Option<u64>,
    ) -> Result<Profile> {
        validate_profile_yaml(body)?;
        let uid = new_uid();
        let file = format!("{uid}.yaml");
        let path = self.paths.profiles.join(&file);
        std::fs::create_dir_all(&self.paths.profiles)?;
        write_atomic_private(&path, body)?;
        let profile = Profile {
            uid: uid.clone(),
            name: self.unique_name(&name),
            kind: ProfileKind::Remote,
            url: Some(url),
            source: None,
            file,
            updated_at: Some(unix_now()),
            interval_hours,
            home,
            traffic,
        };
        if self.index.selected.is_none() {
            self.index.selected = Some(uid);
        }
        self.index.profiles.push(profile.clone());
        self.save()?;
        Ok(profile)
    }

    /// Register a profile from a YAML file that already exists on disk.
    ///
    /// The body is copied into `<root>/profiles` exactly like a download, so the
    /// index stays the single source of truth and editing the original file
    /// later cannot change a config the core is already running.
    pub fn create_local(&mut self, name: String, source: String, body: &str) -> Result<Profile> {
        validate_profile_yaml(body)?;
        let uid = new_uid();
        let file = format!("{uid}.yaml");
        let path = self.paths.profiles.join(&file);
        std::fs::create_dir_all(&self.paths.profiles)?;
        write_atomic_private(&path, body)?;
        let profile = Profile {
            uid: uid.clone(),
            name: self.unique_name(&name),
            kind: ProfileKind::Local,
            url: None,
            source: Some(source),
            file,
            updated_at: Some(unix_now()),
            interval_hours: None,
            home: None,
            traffic: Traffic::default(),
        };
        if self.index.selected.is_none() {
            self.index.selected = Some(uid);
        }
        self.index.profiles.push(profile.clone());
        self.save()?;
        Ok(profile)
    }

    /// Replace the payload of a local profile from its source file.
    pub fn update_local(&mut self, uid: &str, body: &str) -> Result<()> {
        validate_profile_yaml(body)?;
        let Some(index) = self.index_of(uid) else {
            bail!("profile not found");
        };
        let file = self.index.profiles[index].file.clone();
        let path = self.payload_path(&file)?;
        write_atomic_private(&path, body)?;
        self.index.profiles[index].updated_at = Some(unix_now());
        self.save()
    }

    /// Replace the payload and metadata of a remote profile.
    pub fn update_remote(
        &mut self,
        uid: &str,
        body: &str,
        traffic: Traffic,
        home: Option<String>,
        interval_hours: Option<u64>,
    ) -> Result<()> {
        validate_profile_yaml(body)?;
        let Some(index) = self.index_of(uid) else {
            bail!("profile not found");
        };
        let file = self.index.profiles[index].file.clone();
        let path = self.payload_path(&file)?;
        write_atomic_private(&path, body)?;
        let profile = &mut self.index.profiles[index];
        profile.updated_at = Some(unix_now());
        profile.traffic = traffic;
        if home.is_some() {
            profile.home = home;
        }
        if interval_hours.is_some() {
            profile.interval_hours = interval_hours;
        }
        self.save()
    }

    /// Rename a profile; blank names are rejected.
    pub fn rename(&mut self, uid: &str, name: &str) -> Result<()> {
        let name = name.trim();
        if name.is_empty() {
            bail!("name cannot be empty");
        }
        let unique = self.unique_name(name);
        let Some(index) = self.index_of(uid) else {
            bail!("profile not found");
        };
        self.index.profiles[index].name = unique;
        self.save()
    }

    pub fn remove(&mut self, uid: &str) -> Result<()> {
        let Some(index) = self.index_of(uid) else {
            bail!("profile not found");
        };
        let profile = self.index.profiles.remove(index);
        if let Ok(path) = self.payload_path(&profile.file) {
            let _ = std::fs::remove_file(path);
        }
        if self.index.selected.as_deref() == Some(uid) {
            self.index.selected = self.index.profiles.first().map(|item| item.uid.clone());
        }
        self.save()
    }

    pub fn select(&mut self, uid: &str) -> Result<()> {
        if self.index_of(uid).is_none() {
            bail!("profile not found");
        }
        self.index.selected = Some(uid.to_string());
        self.save()
    }

    fn unique_name(&self, candidate: &str) -> String {
        let base = candidate.trim();
        if base.is_empty() {
            return "subscription".to_string();
        }
        if !self
            .index
            .profiles
            .iter()
            .any(|profile| profile.name == base)
        {
            return base.to_string();
        }
        for suffix in 2..1000 {
            let candidate = format!("{base} ({suffix})");
            if !self
                .index
                .profiles
                .iter()
                .any(|profile| profile.name == candidate)
            {
                return candidate;
            }
        }
        format!("{base} ({})", fastrand::u32(1000..9999))
    }
}

fn is_safe_payload_filename(file: &str) -> bool {
    if file.is_empty() || file.contains('/') || file.contains('\\') {
        return false;
    }
    let mut components = std::path::Path::new(file).components();
    matches!(
        (components.next(), components.next()),
        (Some(std::path::Component::Normal(_)), None)
    )
}

fn new_uid() -> String {
    let millis = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|duration| duration.as_millis())
        .unwrap_or(0);
    format!("R{millis:x}{:04x}", fastrand::u32(0..0xffff))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store() -> (tempfile::TempDir, ProfileStore) {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::with_root(dir.path());
        paths.ensure_dirs().unwrap();
        let store = ProfileStore::load(&paths).unwrap();
        (dir, store)
    }

    const BODY: &str = "proxies: []\nproxy-groups: []\n";

    #[test]
    fn create_and_load_round_trip() {
        let (dir, mut store) = store();
        let profile = store
            .create_remote(
                "My Sub".into(),
                "https://example.com/sub".into(),
                BODY,
                Traffic {
                    download: 5,
                    total: 10,
                    ..Traffic::default()
                },
                Some("https://example.com".into()),
                Some(24),
            )
            .unwrap();
        assert_eq!(store.len(), 1);
        assert_eq!(store.selected_uid(), Some(profile.uid.as_str()));
        assert!(store.body_of(&profile).unwrap().contains("proxies"));

        // A fresh store sees the same data.
        let paths = Paths::with_root(dir.path());
        let reloaded = ProfileStore::load(&paths).unwrap();
        assert_eq!(reloaded.len(), 1);
        assert_eq!(reloaded.items()[0].name, "My Sub");
        assert_eq!(reloaded.items()[0].traffic.total, 10);
        assert!(reloaded.index_file_exists_for_test());
    }

    #[test]
    fn duplicate_names_are_made_unique() {
        let (_dir, mut store) = store();
        let first = store
            .create_remote(
                "same".into(),
                "https://a".into(),
                BODY,
                Traffic::default(),
                None,
                None,
            )
            .unwrap();
        let second = store
            .create_remote(
                "same".into(),
                "https://b".into(),
                BODY,
                Traffic::default(),
                None,
                None,
            )
            .unwrap();
        assert_eq!(first.name, "same");
        assert_eq!(second.name, "same (2)");
        store.rename(&second.uid, "renamed").unwrap();
        store.rename(&first.uid, "renamed").unwrap();
        assert_eq!(store.get(&first.uid).unwrap().name, "renamed (2)");
    }

    #[test]
    fn removing_selected_moves_selection() {
        let (_dir, mut store) = store();
        let a = store
            .create_remote(
                "a".into(),
                "https://a".into(),
                BODY,
                Traffic::default(),
                None,
                None,
            )
            .unwrap();
        let b = store
            .create_remote(
                "b".into(),
                "https://b".into(),
                BODY,
                Traffic::default(),
                None,
                None,
            )
            .unwrap();
        assert_eq!(store.selected_uid(), Some(a.uid.as_str()));
        store.remove(&a.uid).unwrap();
        assert_eq!(store.selected_uid(), Some(b.uid.as_str()));
        store.remove(&b.uid).unwrap();
        assert_eq!(store.selected_uid(), None);
        assert!(store.is_empty());
    }

    #[test]
    fn invalid_payload_is_rejected() {
        let (_dir, mut store) = store();
        assert!(
            store
                .create_remote(
                    "x".into(),
                    "https://x".into(),
                    "<html>",
                    Traffic::default(),
                    None,
                    None
                )
                .is_err()
        );
        assert!(store.is_empty());
    }

    #[test]
    fn update_replaces_body_and_metadata() {
        let (_dir, mut store) = store();
        let profile = store
            .create_remote(
                "x".into(),
                "https://x".into(),
                BODY,
                Traffic::default(),
                None,
                None,
            )
            .unwrap();
        store
            .update_remote(
                &profile.uid,
                "proxies: [{}]\nproxy-groups: []\n",
                Traffic {
                    total: 99,
                    ..Traffic::default()
                },
                Some("https://home".into()),
                Some(6),
            )
            .unwrap();
        let updated = store.get(&profile.uid).unwrap();
        assert_eq!(updated.traffic.total, 99);
        assert_eq!(updated.home.as_deref(), Some("https://home"));
        assert_eq!(updated.interval_hours, Some(6));
        assert!(
            store
                .body_of(store.get(&profile.uid).unwrap())
                .unwrap()
                .contains("[{}]")
        );
    }

    #[test]
    fn a_local_profile_copies_the_file_and_re_reads_its_source() {
        let (_dir, mut store) = store();
        let profile = store
            .create_local("imported".into(), "/tmp/mine.yaml".into(), BODY)
            .unwrap();
        assert_eq!(profile.kind, ProfileKind::Local);
        assert_eq!(profile.url, None);
        assert_eq!(profile.source.as_deref(), Some("/tmp/mine.yaml"));
        assert_eq!(profile.host(), "local");
        assert_eq!(profile.refresh_source(), Some("/tmp/mine.yaml"));
        // The body is copied in, so the original can be edited or moved without
        // breaking the running core.
        assert!(store.body_of(&profile).unwrap().contains("proxies"));
        let first = profile.updated_at;

        store
            .update_local(&profile.uid, "proxies: [{}]\nproxy-groups: []\n")
            .unwrap();
        assert!(
            store
                .body_of(store.get(&profile.uid).unwrap())
                .unwrap()
                .contains("[{}]")
        );
        assert!(store.get(&profile.uid).unwrap().updated_at >= first);
        // Re-importing an invalid file is rejected instead of breaking the store.
        assert!(store.update_local(&profile.uid, "<html>").is_err());
    }

    #[test]
    fn a_local_import_is_still_validated() {
        let (_dir, mut store) = store();
        assert!(
            store
                .create_local("bad".into(), "/tmp/bad.yaml".into(), "not yaml: [")
                .is_err()
        );
        assert!(store.is_empty());
    }

    #[test]
    fn the_source_is_not_written_for_remote_profiles() {
        let (_dir, mut store) = store();
        store
            .create_remote(
                "x".into(),
                "https://x".into(),
                BODY,
                Traffic::default(),
                None,
                None,
            )
            .unwrap();
        let index = std::fs::read_to_string(&store.paths.index_file).unwrap_or_default();
        assert!(!index.contains("source"), "{index}");
        assert_eq!(
            store.selected().unwrap().refresh_source(),
            Some("https://x"),
            "a remote profile refreshes from its URL"
        );
    }

    #[test]
    fn only_remote_profiles_with_an_interval_become_due() {
        let (_dir, mut store) = store();
        let remote = store
            .create_remote(
                "remote".into(),
                "https://x".into(),
                BODY,
                Traffic::default(),
                None,
                Some(6),
            )
            .unwrap();
        let updated_at = remote.updated_at.expect("a download stamps the time");
        assert_eq!(remote.due_at(), Some(updated_at + 6 * 3600));
        assert!(!remote.is_due(updated_at + 6 * 3600 - 1));
        assert!(remote.is_due(updated_at + 6 * 3600));

        // No interval: the provider never asked to be polled.
        let manual = store
            .create_remote(
                "manual".into(),
                "https://y".into(),
                BODY,
                Traffic::default(),
                None,
                None,
            )
            .unwrap();
        assert_eq!(manual.due_at(), None);
        assert!(!manual.is_due(i64::MAX));

        // A local profile has no provider to ask, even if the file claims one.
        let mut local = store
            .create_local("local".into(), "/tmp/x.yaml".into(), BODY)
            .unwrap();
        local.interval_hours = Some(6);
        local.updated_at = Some(unix_now());
        assert_eq!(local.due_at(), None);
        assert!(!local.is_due(i64::MAX));
    }

    #[test]
    fn missing_payload_files_are_hidden() {
        let dir = tempfile::tempdir().unwrap();
        let paths = Paths::with_root(dir.path());
        paths.ensure_dirs().unwrap();
        let mut store = ProfileStore::load(&paths).unwrap();
        let profile = store
            .create_remote(
                "x".into(),
                "https://x".into(),
                BODY,
                Traffic::default(),
                None,
                None,
            )
            .unwrap();
        std::fs::remove_file(paths.profiles.join(&profile.file)).unwrap();
        let reloaded = ProfileStore::load(&paths).unwrap();
        assert!(reloaded.is_empty());
    }

    impl ProfileStore {
        fn index_file_exists_for_test(&self) -> bool {
            self.paths.index_file.is_file()
        }
    }
}
