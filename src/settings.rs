// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::collections::BTreeMap;
use std::io::{ErrorKind, Write};
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};
use zirbe_store::{
    Alert, Broad, Kind, approvable_site, site_matches, too_broad_sender, too_broad_site,
};

use crate::paths;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Who {
    #[default]
    Everyone,
    Known,
    Favorites,
    Nobody,
}

impl Who {
    pub fn label(self) -> &'static str {
        match self {
            Who::Everyone => "Everyone",
            Who::Known => "Known senders",
            Who::Favorites => "Favorites",
            Who::Nobody => "Nobody",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum HtmlOpens {
    Text,
    #[default]
    Bubble,
    WebView,
}

impl HtmlOpens {
    pub const ALL: [HtmlOpens; 3] = [HtmlOpens::Text, HtmlOpens::Bubble, HtmlOpens::WebView];

    pub fn label(self) -> &'static str {
        match self {
            HtmlOpens::Text => "As a text bubble",
            HtmlOpens::Bubble => "In a web bubble",
            HtmlOpens::WebView => "In Web View",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ImagesFrom {
    Never,
    #[default]
    KnownSenders,
    Always,
}

impl ImagesFrom {
    pub const ALL: [ImagesFrom; 3] = [
        ImagesFrom::Never,
        ImagesFrom::KnownSenders,
        ImagesFrom::Always,
    ];

    pub fn label(self) -> &'static str {
        match self {
            ImagesFrom::Never => "Never",
            ImagesFrom::KnownSenders => "From Known Senders",
            ImagesFrom::Always => "Always",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct KnownSender {
    pub entry: String,
    pub name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(remote = "Self", default)]
pub struct Settings {
    #[serde(alias = "open_html", deserialize_with = "html_opens")]
    pub html_opens: HtmlOpens,
    #[serde(deserialize_with = "images_from")]
    pub images: ImagesFrom,
    pub links_as_addresses: bool,
    pub notify: bool,
    #[serde(deserialize_with = "known_kinds")]
    pub notify_kinds: BTreeMap<Kind, Who>,
    pub favorites: Vec<String>,
    pub known_senders: Vec<KnownSender>,
    pub approved_sites: Vec<String>,
    pub preview: u8,
    pub show_all_senders: bool,
    #[serde(rename = "trusted_images")]
    pub image_senders: Vec<String>,
    pub image_sites: Vec<String>,
    pub undo_seconds: u8,
    pub setup_done: bool,
    #[serde(skip)]
    pub ephemeral: bool,
}

impl Serialize for Settings {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        Settings::serialize(self, serializer)
    }
}

impl<'de> Deserialize<'de> for Settings {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Settings, D::Error> {
        #[derive(Deserialize)]
        struct Stored {
            load_images: Option<bool>,
            #[serde(flatten)]
            rest: serde_json::Map<String, serde_json::Value>,
        }
        let Stored {
            load_images,
            mut rest,
        } = Stored::deserialize(deserializer)?;
        if let Some(load) = load_images {
            rest.entry("images")
                .or_insert(serde_json::Value::Bool(load));
        }
        Settings::deserialize(serde_json::Value::Object(rest)).map_err(serde::de::Error::custom)
    }
}

impl Default for Settings {
    fn default() -> Settings {
        Settings {
            html_opens: HtmlOpens::Bubble,
            images: ImagesFrom::KnownSenders,
            links_as_addresses: false,
            notify: true,
            notify_kinds: BTreeMap::new(),
            favorites: Vec::new(),
            known_senders: Vec::new(),
            approved_sites: Vec::new(),
            preview: 2,
            show_all_senders: false,
            image_senders: Vec::new(),
            image_sites: Vec::new(),
            undo_seconds: 0,
            setup_done: false,
            ephemeral: false,
        }
    }
}

impl Settings {
    pub fn ephemeral() -> Settings {
        Settings {
            ephemeral: true,
            ..Settings::default()
        }
    }

    pub fn image_sender(&self, sender: &str) -> bool {
        matches(&narrow(&self.image_senders), sender)
    }

    pub fn add_image_sender(&mut self, entry: &str) -> Result<(), Broad> {
        let Some(entry) = readable(entry) else {
            return Ok(());
        };
        if let Some(broad) = too_broad_sender(&entry) {
            return Err(broad);
        }
        add(&mut self.image_senders, &entry);
        Ok(())
    }

    pub(crate) fn has_image_sender(&self, entry: &str) -> bool {
        self.image_senders.contains(&normalized(entry))
    }

    pub fn remove_image_sender(&mut self, entry: &str) {
        let stored = stored_form(&self.image_senders, entry);
        self.image_senders.retain(|sender| *sender != stored);
    }

    pub fn add_image_site(&mut self, entry: &str) -> Result<(), Broad> {
        let Some(host) = site_host(entry) else {
            return Ok(());
        };
        add(&mut self.image_sites, &approvable_site(&host)?);
        Ok(())
    }

    pub(crate) fn has_image_site(&self, entry: &str) -> bool {
        site_host(entry)
            .and_then(|host| approvable_site(&host).ok())
            .is_some_and(|site| self.image_sites.contains(&site))
    }

    pub fn remove_image_site(&mut self, entry: &str) {
        let stored = stored_form(&self.image_sites, entry);
        self.image_sites.retain(|site| *site != stored);
    }

    pub fn is_favorite(&self, sender: &str) -> bool {
        matches(&narrow(&self.favorites), sender)
    }

    pub fn favor(&mut self, entry: &str) -> Result<(), Broad> {
        let Some(entry) = readable(entry) else {
            return Ok(());
        };
        if let Some(broad) = too_broad_sender(&entry) {
            return Err(broad);
        }
        add(&mut self.favorites, &entry);
        Ok(())
    }

    pub fn unfavor(&mut self, entry: &str) {
        let stored = stored_form(&self.favorites, entry);
        self.favorites.retain(|favorite| *favorite != stored);
    }

    pub fn known_entries(&self) -> Vec<String> {
        narrow(
            self.known_senders
                .iter()
                .map(|known| &known.entry)
                .chain(&self.favorites),
        )
    }

    pub fn known_addresses(&self) -> impl Iterator<Item = String> {
        self.known_entries()
            .into_iter()
            .filter(|entry| {
                entry
                    .split_once('@')
                    .is_some_and(|(local, _)| !local.is_empty())
            })
            .map(|entry| entry.to_lowercase())
    }

    pub fn know(&mut self, entry: &str) -> Result<(), Broad> {
        let Some(entry) = readable(entry) else {
            return Ok(());
        };
        if let Some(broad) = too_broad_sender(&entry) {
            return Err(broad);
        }
        if !self.known_senders.iter().any(|known| known.entry == entry) {
            self.known_senders.push(KnownSender { entry, name: None });
            self.known_senders.sort_by(|a, b| a.entry.cmp(&b.entry));
        }
        Ok(())
    }

    pub(crate) fn knows(&self, entry: &str) -> bool {
        let entry = normalized(entry);
        self.known_senders.iter().any(|known| known.entry == entry)
    }

    pub(crate) fn has_favorite(&self, entry: &str) -> bool {
        self.favorites.contains(&normalized(entry))
    }

    pub(crate) fn has_approved(&self, site: &str) -> bool {
        site_host(site).is_some_and(|host| self.approved_sites.contains(&host))
    }

    pub fn forget(&mut self, entry: &str) {
        let stored = stored_form(self.known_senders.iter().map(|known| &known.entry), entry);
        self.known_senders.retain(|known| known.entry != stored);
    }

    pub fn accept_name(&mut self, address: &str, name: &str) {
        let address = normalized(address);
        if !address.contains('@') {
            return;
        }
        if self.know(&address).is_err() {
            return;
        }
        if let Some(known) = self
            .known_senders
            .iter_mut()
            .find(|known| known.entry == address)
        {
            let name = name.trim();
            known.name = (!name.is_empty()).then(|| name.to_string());
        }
    }

    pub fn approve(&mut self, site: &str) -> Result<(), Broad> {
        if let Some(host) = site_host(site) {
            approvable_site(&host)?;
            if !self.approved_sites.contains(&host) {
                self.approved_sites.push(host);
                self.approved_sites.sort();
            }
        }
        Ok(())
    }

    pub fn approved_entries(&self) -> impl Iterator<Item = &str> {
        self.approved_sites
            .iter()
            .map(String::as_str)
            .filter(|entry| too_broad_site(entry).is_none())
    }

    pub fn disapprove(&mut self, site: &str) {
        let site = site.trim().to_lowercase();
        self.approved_sites.retain(|approved| *approved != site);
    }

    pub fn who(&self, kind: Kind) -> Who {
        self.notify_kinds.get(&kind).copied().unwrap_or_default()
    }

    pub fn set_who(&mut self, kind: Kind, who: Who) {
        if who == Who::Everyone {
            self.notify_kinds.remove(&kind);
        } else {
            self.notify_kinds.insert(kind, who);
        }
    }

    pub fn notifies(
        &self,
        kinds: &[Kind],
        address: Option<&str>,
        alert: Alert,
        known: bool,
    ) -> bool {
        match alert {
            Alert::Mute => false,
            Alert::Always => true,
            Alert::Default => kinds.iter().any(|&kind| match self.who(kind) {
                Who::Everyone => true,
                Who::Known => known,
                Who::Favorites => address.is_some_and(|address| self.is_favorite(address)),
                Who::Nobody => false,
            }),
        }
    }

    pub fn undo_delay(&self) -> std::time::Duration {
        std::time::Duration::from_secs(u64::from(self.undo_seconds))
    }

    pub fn load() -> (Settings, Option<String>) {
        Settings::load_from(&paths::config_dir())
    }

    fn load_from(dir: &Path) -> (Settings, Option<String>) {
        let path = dir.join("settings.json");
        let bytes = match std::fs::read(&path) {
            Ok(bytes) => bytes,
            Err(error) if error.kind() == ErrorKind::NotFound => {
                return (Settings::default(), None);
            }
            Err(error) => return Settings::unsaved(&path, &error),
        };
        if let Ok(settings) = serde_json::from_slice(&bytes) {
            return (settings, None);
        }
        let copy = match keep_damaged(dir, &bytes) {
            Ok(copy) => copy,
            Err(error) => return Settings::unsaved(&path, &error),
        };
        let settings = readable_settings(&bytes);
        settings.save_in(dir);
        let notice = format!(
            "Some of your settings couldn't be read and are back to their defaults. The old file is kept as {}",
            copy.display()
        );
        (settings, Some(notice))
    }

    fn unsaved(path: &Path, error: &std::io::Error) -> (Settings, Option<String>) {
        let notice = format!(
            "Your settings in {} couldn't be read ({error}), so changes you make now won't be kept",
            path.display()
        );
        (Settings::ephemeral(), Some(notice))
    }

    pub fn save(&self) {
        self.save_in(&paths::config_dir());
    }

    fn save_in(&self, dir: &Path) {
        if self.ephemeral {
            return;
        }
        if std::fs::create_dir_all(dir).is_ok()
            && let Ok(text) = serde_json::to_string_pretty(self)
        {
            let _ = replace(&dir.join("settings.json"), text.as_bytes());
        }
    }
}

fn replace(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    let path = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    let partial = path.with_extension("partial");
    let mut file = std::fs::File::create(&partial)?;
    file.write_all(bytes)?;
    file.sync_all()?;
    std::fs::rename(partial, path)
}

fn keep_damaged(dir: &Path, bytes: &[u8]) -> std::io::Result<PathBuf> {
    let mut number = 1;
    loop {
        let name = match number {
            1 => "settings-damaged.json".to_string(),
            _ => format!("settings-damaged-{number}.json"),
        };
        let path = dir.join(name);
        match std::fs::File::create_new(&path) {
            Ok(mut file) => {
                file.write_all(bytes)?;
                file.sync_all()?;
                return Ok(path);
            }
            Err(error) if error.kind() == ErrorKind::AlreadyExists => number += 1,
            Err(error) => return Err(error),
        }
    }
}

fn readable_settings(bytes: &[u8]) -> Settings {
    let mut entries: serde_json::Map<String, serde_json::Value> =
        serde_json::from_slice(bytes).unwrap_or_default();
    entries.retain(|key, value| {
        let alone = serde_json::Map::from_iter([(key.clone(), value.clone())]);
        serde_json::from_value::<Settings>(alone.into()).is_ok()
    });
    serde_json::from_value(entries.into()).unwrap_or_default()
}

fn html_opens<'de, D>(deserializer: D) -> Result<HtmlOpens, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(match serde_json::Value::deserialize(deserializer)? {
        serde_json::Value::Bool(true) => HtmlOpens::WebView,
        value => serde_json::from_value(value).unwrap_or_default(),
    })
}

fn images_from<'de, D>(deserializer: D) -> Result<ImagesFrom, D::Error>
where
    D: serde::Deserializer<'de>,
{
    Ok(match serde_json::Value::deserialize(deserializer)? {
        serde_json::Value::Bool(true) => ImagesFrom::Always,
        serde_json::Value::Bool(false) => ImagesFrom::Never,
        value => serde_json::from_value(value).unwrap_or_default(),
    })
}

fn known_kinds<'de, D>(deserializer: D) -> Result<BTreeMap<Kind, Who>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let entries = BTreeMap::<String, serde_json::Value>::deserialize(deserializer)?;
    Ok(entries
        .into_iter()
        .filter_map(|(kind, who)| {
            let kind = serde_json::from_value(serde_json::Value::String(kind)).ok()?;
            Some((kind, serde_json::from_value(who).ok()?))
        })
        .collect())
}

pub fn matches(entries: &[String], sender: &str) -> bool {
    let sender = sender.trim().to_lowercase();
    let domain = sender.rsplit_once('@').map_or("", |(_, domain)| domain);
    entries.iter().any(|entry| {
        if entry.contains('@') {
            *entry == sender
        } else {
            domain == entry || domain.ends_with(&format!(".{entry}"))
        }
    })
}

pub fn site_listed(entries: &[String], host: &str) -> bool {
    entries
        .iter()
        .filter(|entry| too_broad_site(entry).is_none())
        .any(|entry| site_matches(entry, host))
}

fn narrow<'a>(entries: impl IntoIterator<Item = &'a String>) -> Vec<String> {
    entries
        .into_iter()
        .filter(|entry| too_broad_sender(entry).is_none())
        .cloned()
        .collect()
}

fn normalized(entry: &str) -> String {
    let entry = entry.trim();
    entry.trim_start_matches('@').to_lowercase()
}

fn stored_form<'a>(stored: impl IntoIterator<Item = &'a String>, entry: &str) -> String {
    let typed = entry.trim();
    if stored.into_iter().any(|row| row == typed) {
        typed.to_string()
    } else {
        normalized(entry)
    }
}

fn readable(entry: &str) -> Option<String> {
    let entry = normalized(entry);
    (!entry.is_empty() && !entry.contains(char::is_whitespace)).then_some(entry)
}

fn site_host(text: &str) -> Option<String> {
    let text = text.trim();
    if text.contains(' ') {
        return None;
    }
    let url = if text.contains("://") {
        url::Url::parse(text)
    } else {
        url::Url::parse(&format!("https://{text}"))
    }
    .ok()?;
    let host = url.host_str()?.to_lowercase();
    let host = host.strip_suffix('.').unwrap_or(&host);
    (!host.is_empty()).then(|| host.to_string())
}

fn add(entries: &mut Vec<String>, entry: &str) {
    let entry = normalized(entry);
    if !entry.is_empty() && !entries.contains(&entry) {
        entries.push(entry);
        entries.sort();
    }
}

#[cfg(test)]
mod tests {
    use zirbe_store::{Alert, Broad, Kind};

    use super::{HtmlOpens, ImagesFrom, KnownSender, Settings, Who, matches, site_listed};

    fn scratch(name: &str) -> std::path::PathBuf {
        let dir =
            std::env::temp_dir().join(format!("zirbe-settings-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn a_first_start_has_default_settings_and_no_notice() {
        let dir = scratch("first");
        assert_eq!(Settings::load_from(&dir), (Settings::default(), None));
        assert!(std::fs::read_dir(&dir).unwrap().next().is_none());
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn a_damaged_settings_file_is_kept_before_anything_is_saved_over_it() {
        let dir = scratch("damaged");
        let damaged = r#"{"favorites":["family.example"],"known_sen"#;
        for copy in ["settings-damaged.json", "settings-damaged-2.json"] {
            std::fs::write(dir.join("settings.json"), damaged).unwrap();
            let (settings, notice) = Settings::load_from(&dir);
            assert_eq!(settings, Settings::default());
            assert!(notice.unwrap().contains(copy));
            assert_eq!(std::fs::read_to_string(dir.join(copy)).unwrap(), damaged);
            assert_eq!(Settings::load_from(&dir), (Settings::default(), None));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn one_setting_that_cannot_be_read_leaves_the_others() {
        let dir = scratch("partial");
        let text =
            r#"{"preview":"many","favorites":["family.example"],"approved_sites":["example.org"]}"#;
        std::fs::write(dir.join("settings.json"), text).unwrap();
        let (settings, notice) = Settings::load_from(&dir);
        assert_eq!(settings.favorites, ["family.example"]);
        assert_eq!(settings.approved_sites, ["example.org"]);
        assert_eq!(settings.preview, Settings::default().preview);
        assert!(notice.is_some());
        assert_eq!(
            std::fs::read_to_string(dir.join("settings-damaged.json")).unwrap(),
            text
        );
        assert_eq!(Settings::load_from(&dir), (settings, None));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_linked_settings_file_stays_a_link() {
        let dir = scratch("linked");
        std::fs::write(dir.join("elsewhere.json"), "{}").unwrap();
        std::os::unix::fs::symlink("elsewhere.json", dir.join("settings.json")).unwrap();
        let mut settings = Settings::default();
        settings.favor("family.example").unwrap();
        settings.save_in(&dir);
        assert!(dir.join("settings.json").is_symlink());
        assert_eq!(Settings::load_from(&dir), (settings, None));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn settings_that_cannot_be_copied_are_never_written_over() {
        let dir = scratch("unreadable");
        let path = dir.join("settings.json");
        std::fs::create_dir(&path).unwrap();
        let (mut settings, notice) = Settings::load_from(&dir);
        assert!(notice.unwrap().contains("won't be kept"));
        settings.favor("family.example").unwrap();
        settings.save_in(&dir);
        assert!(path.is_dir());
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 1);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn an_ephemeral_settings_writes_nothing() {
        let dir = std::env::temp_dir().join(format!("zirbe-ephemeral-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        Settings::ephemeral().save_in(&dir);
        assert!(!dir.exists());
        Settings::default().save_in(&dir);
        assert!(dir.join("settings.json").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn settings_saved_with_web_view_on_open_in_web_view() {
        let settings: Settings = serde_json::from_str(r#"{"open_html":true}"#).unwrap();
        assert_eq!(settings.html_opens, HtmlOpens::WebView);
    }

    #[test]
    fn settings_saved_without_it_open_in_a_web_bubble() {
        let settings: Settings = serde_json::from_str(r#"{"open_html":false}"#).unwrap();
        assert_eq!(settings.html_opens, HtmlOpens::Bubble);
        let settings: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(settings.html_opens, HtmlOpens::Bubble);
        assert_eq!(Settings::default().html_opens, HtmlOpens::Bubble);
    }

    #[test]
    fn links_show_as_the_sender_wrote_them_until_chosen_otherwise() {
        let settings: Settings = serde_json::from_str(r#"{"load_images":true}"#).unwrap();
        assert!(!settings.links_as_addresses);
        let chosen = Settings {
            links_as_addresses: true,
            ..Settings::default()
        };
        let json = serde_json::to_string(&chosen).unwrap();
        assert!(
            serde_json::from_str::<Settings>(&json)
                .unwrap()
                .links_as_addresses
        );
    }

    #[test]
    fn a_text_bubble_chosen_in_settings_stays_chosen() {
        let settings: Settings = serde_json::from_str(r#"{"html_opens":"Text"}"#).unwrap();
        assert_eq!(settings.html_opens, HtmlOpens::Text);
    }

    #[test]
    fn the_choice_is_saved_under_its_own_name() {
        let settings = Settings {
            html_opens: HtmlOpens::Bubble,
            ..Settings::default()
        };
        let json = serde_json::to_string(&settings).unwrap();
        assert!(!json.contains("open_html"), "{json}");
        let back: Settings = serde_json::from_str(&json).unwrap();
        assert_eq!(back.html_opens, HtmlOpens::Bubble);
    }

    #[test]
    fn an_image_sender_is_an_address_or_a_domain_and_its_subdomains() {
        let mut settings = Settings::default();
        settings.add_image_sender("News@Example.com").unwrap();
        settings.add_image_sender("shop.example.org").unwrap();
        assert!(settings.image_sender("news@example.com"));
        assert!(!settings.image_sender("other@example.com"));
        assert!(settings.image_sender("deals@shop.example.org"));
        assert!(settings.image_sender("a@mail.shop.example.org"));
        assert!(!settings.image_sender("a@example.org"));
    }

    #[test]
    fn the_old_image_switch_becomes_always_or_never() {
        let on: Settings = serde_json::from_str(r#"{"load_images":true}"#).unwrap();
        assert_eq!(on.images, ImagesFrom::Always);
        let off: Settings = serde_json::from_str(r#"{"load_images":false}"#).unwrap();
        assert_eq!(off.images, ImagesFrom::Never);
        let new: Settings = serde_json::from_str("{}").unwrap();
        assert_eq!(new.images, ImagesFrom::KnownSenders);
        assert_eq!(Settings::default().images, ImagesFrom::KnownSenders);
    }

    #[test]
    fn a_file_with_both_image_keys_keeps_its_lists_and_uses_images() {
        let settings: Settings = serde_json::from_str(
            r#"{"load_images":true,"images":"Never","trusted_images":["shop.example.org"],"image_sites":["example.com"]}"#,
        )
        .unwrap();
        assert_eq!(settings.images, ImagesFrom::Never);
        assert_eq!(settings.image_senders, ["shop.example.org"]);
        assert_eq!(settings.image_sites, ["example.com"]);
        let json = serde_json::to_string(&settings).unwrap();
        assert!(!json.contains("load_images"), "{json}");
    }

    #[test]
    fn the_images_choice_has_its_labels() {
        assert_eq!(
            ImagesFrom::ALL.map(ImagesFrom::label),
            ["Never", "From Known Senders", "Always"]
        );
    }

    #[test]
    fn the_images_choice_is_saved_under_its_own_name() {
        let settings = Settings {
            images: ImagesFrom::Never,
            ..Settings::default()
        };
        let json = serde_json::to_string(&settings).unwrap();
        assert!(json.contains(r#""images":"Never""#), "{json}");
        assert!(!json.contains("load_images"), "{json}");
        assert_eq!(serde_json::from_str::<Settings>(&json).unwrap(), settings);
    }

    #[test]
    fn a_stored_image_sender_too_broad_to_trust_is_kept_and_ignored() {
        let settings: Settings = serde_json::from_str(
            r#"{"load_images":false,"trusted_images":["gmail.com","shop.example.org"]}"#,
        )
        .unwrap();
        assert_eq!(settings.image_senders, ["gmail.com", "shop.example.org"]);
        assert!(!settings.image_sender("a@gmail.com"));
        assert!(settings.image_sender("a@shop.example.org"));
        let json = serde_json::to_string(&settings).unwrap();
        assert!(
            json.contains(r#""trusted_images":["gmail.com","shop.example.org"]"#),
            "{json}"
        );
    }

    #[test]
    fn an_image_sender_too_broad_to_trust_is_refused() {
        let mut settings = Settings::default();
        assert_eq!(
            settings.add_image_sender("@gmail.com"),
            Err(Broad::FreeMail)
        );
        assert_eq!(settings.add_image_sender("co.uk"), Err(Broad::PublicSuffix));
        assert!(settings.image_senders.is_empty());
        assert_eq!(settings.add_image_sender("ana@gmail.com"), Ok(()));
        assert_eq!(settings.image_senders, ["ana@gmail.com"]);
        settings.remove_image_sender("ana@gmail.com");
        assert!(settings.image_senders.is_empty());
    }

    #[test]
    fn an_image_site_covers_its_registrable_domain() {
        let mut settings = Settings::default();
        assert_eq!(settings.add_image_site("example.com"), Ok(()));
        assert!(site_listed(&settings.image_sites, "img.news.example.com"));
        assert!(site_listed(&settings.image_sites, "example.com"));
        assert!(!site_listed(&settings.image_sites, "example.org"));
        assert!(!site_listed(&settings.image_sites, "notexample.com"));
        assert_eq!(
            settings.add_image_site("https://cdn.Shop.example.org/a.png"),
            Ok(())
        );
        assert_eq!(settings.image_sites, ["example.com", "example.org"]);
        settings.remove_image_site("example.org");
        assert_eq!(settings.image_sites, ["example.com"]);
    }

    #[test]
    fn an_image_site_anyone_can_publish_at_is_refused() {
        let mut settings = Settings::default();
        assert_eq!(
            settings.add_image_site("amazonaws.com"),
            Err(Broad::SharedPart)
        );
        assert_eq!(settings.add_image_site("co.uk"), Err(Broad::PublicSuffix));
        assert_eq!(
            settings.add_image_site("docs.google.com"),
            Err(Broad::SharedHost)
        );
        assert_eq!(
            settings.add_image_site("google.com"),
            Err(Broad::SharedPart)
        );
        assert!(settings.image_sites.is_empty());
        assert_eq!(
            settings.add_image_site("https://www.google.com/logo.png"),
            Ok(())
        );
        assert_eq!(settings.image_sites, ["www.google.com"]);
        assert!(site_listed(&settings.image_sites, "www.google.com"));
        assert!(!site_listed(&settings.image_sites, "docs.google.com"));
        let stored: Settings =
            serde_json::from_str(r#"{"image_sites":["amazonaws.com","example.com"]}"#).unwrap();
        assert!(!site_listed(&stored.image_sites, "bucket.s3.amazonaws.com"));
        assert!(site_listed(&stored.image_sites, "img.example.com"));
    }

    #[test]
    fn a_hand_edited_image_site_is_removed_by_its_stored_text() {
        let mut settings: Settings =
            serde_json::from_str(r#"{"image_sites":["Example.COM","example.org"]}"#).unwrap();
        settings.remove_image_site("Example.COM");
        assert_eq!(settings.image_sites, ["example.org"]);
    }

    #[test]
    fn a_stored_approved_site_with_a_shared_part_approves_nothing() {
        let mut settings: Settings =
            serde_json::from_str(r#"{"approved_sites":["google.com","example.org"]}"#).unwrap();
        assert_eq!(
            settings.approved_entries().collect::<Vec<_>>(),
            ["example.org"]
        );
        assert_eq!(settings.approve("amazonaws.com"), Err(Broad::SharedPart));
        assert_eq!(settings.approve("https://www.google.com/maps"), Ok(()));
        assert_eq!(
            settings.approved_sites,
            ["example.org", "google.com", "www.google.com"]
        );
    }

    #[test]
    fn defaults_notify_for_everything() {
        let settings = Settings::default();
        for kind in Kind::ALL {
            assert!(settings.notifies(&[kind], None, Alert::Default, false));
        }
    }

    #[test]
    fn text_from_favorites_and_all_audio() {
        let mut settings = Settings::default();
        settings
            .notify_kinds
            .insert(Kind::PlainText, Who::Favorites);
        settings
            .notify_kinds
            .insert(Kind::FormattedText, Who::Favorites);
        settings.favor("family.example").unwrap();
        let text = [Kind::PlainText];
        assert!(settings.notifies(&text, Some("mom@family.example"), Alert::Default, false));
        assert!(!settings.notifies(&text, Some("boss@work.example"), Alert::Default, false));
        let with_audio = [Kind::PlainText, Kind::Audio];
        assert!(settings.notifies(
            &with_audio,
            Some("boss@work.example"),
            Alert::Default,
            false
        ));
    }

    #[test]
    fn a_stored_entry_with_a_leading_at_can_be_removed() {
        let mut settings = Settings::ephemeral();
        settings.favorites = vec!["@family.example".into(), "family.example".into()];
        settings.unfavor("@family.example");
        assert_eq!(settings.favorites, vec!["family.example".to_string()]);
    }

    #[test]
    fn a_known_sender_with_a_leading_at_can_be_removed() {
        let mut settings = Settings::ephemeral();
        settings.known_senders = vec![
            KnownSender {
                entry: "@vendor.example".into(),
                name: None,
            },
            KnownSender {
                entry: "vendor.example".into(),
                name: None,
            },
        ];
        settings.forget("@vendor.example");
        let left: Vec<_> = settings
            .known_senders
            .iter()
            .map(|k| k.entry.as_str())
            .collect();
        assert_eq!(left, vec!["vendor.example"]);
    }

    #[test]
    fn known_senders_notify_for_known_addresses_only() {
        let mut settings = Settings::default();
        settings.set_who(Kind::PlainText, Who::Known);
        assert!(settings.notifies(
            &[Kind::PlainText],
            Some("a@x.example"),
            Alert::Default,
            true
        ));
        assert!(!settings.notifies(
            &[Kind::PlainText],
            Some("b@x.example"),
            Alert::Default,
            false
        ));
    }

    #[test]
    fn an_old_file_naming_favorites_still_reads_as_favorites() {
        let settings: Settings =
            serde_json::from_str(r#"{"notify_kinds":{"PlainText":"Favorites","Audio":"Nobody"}}"#)
                .unwrap();
        assert_eq!(settings.who(Kind::PlainText), Who::Favorites);
        assert_eq!(settings.who(Kind::Audio), Who::Nobody);
    }

    #[test]
    fn mute_beats_a_favorite() {
        let mut settings = Settings::default();
        settings.favor("mom@family.example").unwrap();
        assert!(!settings.notifies(
            &[Kind::PlainText],
            Some("mom@family.example"),
            Alert::Mute,
            false
        ));
    }

    #[test]
    fn always_beats_nobody() {
        let mut settings = Settings::default();
        for kind in Kind::ALL {
            settings.notify_kinds.insert(kind, Who::Nobody);
        }
        assert!(!settings.notifies(&[Kind::PlainText], None, Alert::Default, false));
        assert!(settings.notifies(&[Kind::PlainText], None, Alert::Always, false));
    }

    #[test]
    fn missing_address_is_not_a_favorite() {
        let mut settings = Settings::default();
        settings
            .notify_kinds
            .insert(Kind::PlainText, Who::Favorites);
        settings.favor("family.example").unwrap();
        assert!(!settings.notifies(&[Kind::PlainText], None, Alert::Default, false));
    }

    #[test]
    fn choosing_a_who_round_trips_and_everyone_is_the_absence() {
        let mut settings = Settings::default();
        assert_eq!(settings.who(Kind::Audio), Who::Everyone);
        settings.set_who(Kind::Audio, Who::Nobody);
        settings.set_who(Kind::Pictures, Who::Favorites);
        settings.favor("Mom@Family.example").unwrap();
        let text = serde_json::to_string(&settings).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&text).unwrap(), settings);
        settings.set_who(Kind::Audio, Who::Everyone);
        assert!(!settings.notify_kinds.contains_key(&Kind::Audio));
        settings.unfavor("mom@family.example");
        assert!(!settings.is_favorite("mom@family.example"));
    }

    #[test]
    fn a_leading_at_sign_names_a_domain() {
        let mut settings = Settings::default();
        settings.favor(" @Family.example").unwrap();
        settings.add_image_sender("@shop.example.org").unwrap();
        assert_eq!(settings.favorites, ["family.example"]);
        assert!(settings.is_favorite("mom@family.example"));
        assert!(settings.image_sender("deals@shop.example.org"));
        settings.unfavor("@family.example");
        assert!(settings.favorites.is_empty());
    }

    #[test]
    fn an_unknown_kind_or_who_is_dropped_and_the_rest_loads() {
        let text = r#"{
            "notify": false,
            "notify_kinds": {"Audio": "Nobody", "Holograms": "Favorites", "Video": "Sometimes"},
            "favorites": ["family.example"],
            "undo_seconds": 5
        }"#;
        let settings: Settings = serde_json::from_str(text).unwrap();
        assert!(!settings.notify);
        assert_eq!(settings.who(Kind::Audio), Who::Nobody);
        assert_eq!(settings.who(Kind::Video), Who::Everyone);
        assert_eq!(settings.notify_kinds.len(), 1);
        assert_eq!(settings.favorites, ["family.example"]);
        assert_eq!(settings.undo_seconds, 5);
    }

    #[test]
    fn old_settings_file_loads_with_defaults() {
        let settings: Settings = serde_json::from_str(r#"{"notify": true}"#).unwrap();
        assert!(settings.notify_kinds.is_empty());
        assert!(settings.favorites.is_empty());
        assert!(!settings.show_all_senders);
    }

    #[test]
    fn a_known_sender_is_kept_once_however_it_is_typed() {
        let mut settings = Settings::default();
        assert_eq!(settings.know("@Amazon.com"), Ok(()));
        assert_eq!(settings.know(" amazon.com "), Ok(()));
        assert_eq!(settings.know("Laura@Example.com"), Ok(()));
        assert_eq!(settings.know("not a sender"), Ok(()));
        settings
            .know(" laura@example.com\tbob@example.com ")
            .unwrap();
        assert_eq!(
            settings.known_senders,
            [
                KnownSender {
                    entry: "amazon.com".into(),
                    name: None
                },
                KnownSender {
                    entry: "laura@example.com".into(),
                    name: None
                },
            ]
        );
        settings.forget("@AMAZON.COM");
        assert_eq!(settings.known_senders.len(), 1);
    }

    #[test]
    fn a_name_is_accepted_for_an_address_and_never_for_a_domain() {
        let mut settings = Settings::default();
        settings.accept_name("Laura@Example.com", "  Laura Anderson ");
        settings.accept_name("laura@example.com", "Laura A.");
        assert_eq!(settings.know("amazon.com"), Ok(()));
        settings.accept_name("amazon.com", "Amazon");
        assert_eq!(
            settings.known_senders,
            [
                KnownSender {
                    entry: "amazon.com".into(),
                    name: None
                },
                KnownSender {
                    entry: "laura@example.com".into(),
                    name: Some("Laura A.".into())
                },
            ]
        );
        settings.accept_name("laura@example.com", "   ");
        assert_eq!(settings.known_senders[1].name, None);
    }

    #[test]
    fn a_site_is_kept_as_its_host() {
        let mut settings = Settings::default();
        settings
            .approve("https://www.Amazon.com/gp/orders?x=1")
            .unwrap();
        assert_eq!(settings.approve("Example.org/path"), Ok(()));
        assert_eq!(settings.approve("example.org."), Ok(()));
        assert_eq!(settings.approve("not a site"), Ok(()));
        assert_eq!(settings.approve(""), Ok(()));
        assert_eq!(settings.approve("https://"), Ok(()));
        assert_eq!(settings.approved_sites, ["example.org", "www.amazon.com"]);
        settings.disapprove("WWW.amazon.com");
        assert_eq!(settings.approved_sites, ["example.org"]);
    }

    #[test]
    fn a_site_typed_without_a_scheme_is_kept_as_its_plain_host() {
        let mut settings = Settings::default();
        assert_eq!(settings.approve("example.com:8080"), Ok(()));
        assert_eq!(settings.approve("example.com?x=1"), Ok(()));
        assert_eq!(settings.approve("Example.com#top"), Ok(()));
        assert_eq!(settings.approve("amazon.com@evil.com"), Ok(()));
        assert_eq!(settings.approve("bücher.de"), Ok(()));
        assert_eq!(
            settings.approved_sites,
            ["evil.com", "example.com", "xn--bcher-kva.de"]
        );
        settings.disapprove("xn--bcher-kva.de");
        assert_eq!(settings.approved_sites, ["evil.com", "example.com"]);
    }

    #[test]
    fn an_approved_site_is_removed_by_its_stored_text() {
        let mut settings: Settings =
            serde_json::from_str(r#"{"approved_sites": ["odd entry", "example.org"]}"#).unwrap();
        settings.disapprove("odd entry");
        assert_eq!(settings.approved_sites, ["example.org"]);
    }

    #[test]
    fn an_entry_that_would_trust_everyone_is_refused() {
        let mut settings = Settings::default();
        assert_eq!(settings.know("@gmail.com"), Err(Broad::FreeMail));
        assert_eq!(settings.know("com"), Err(Broad::PublicSuffix));
        assert!(settings.known_senders.is_empty());
        assert_eq!(settings.approve("github.io"), Err(Broad::PublicSuffix));
        assert!(settings.approved_sites.is_empty());
        settings.accept_name("gmail.com", "Gmail");
        assert!(settings.known_senders.is_empty());
        assert_eq!(settings.know("ana@gmail.com"), Ok(()));
        assert_eq!(settings.approve("alice.github.io"), Ok(()));
    }

    #[test]
    fn a_stored_entry_that_is_too_broad_is_ignored() {
        let settings: Settings = serde_json::from_str(
            r#"{"known_senders":[{"entry":"com"},{"entry":"gmail.com"},{"entry":"ana@gmail.com"}],"favorites":["co.uk"]}"#,
        )
        .unwrap();
        let known = settings.known_entries();
        assert!(!matches(&known, "x@example.com"));
        assert!(!matches(&known, "x@example.co.uk"));
        assert!(!matches(&known, "bob@gmail.com"));
        assert!(matches(&known, "Ana@gmail.com"));
    }

    #[test]
    fn only_address_entries_of_known_senders_and_favorites_name_people() {
        let settings: Settings = serde_json::from_str(
            r#"{"known_senders":[{"entry":"Ana@Gmail.com"},{"entry":"example.org"},{"entry":"@example.net"}],"favorites":["bob@example.org","@"]}"#,
        )
        .unwrap();
        let mut people: Vec<String> = settings.known_addresses().collect();
        people.sort();
        assert_eq!(people, ["ana@gmail.com", "bob@example.org"]);
    }

    #[test]
    fn a_favorite_too_broad_to_trust_is_refused_with_its_reason() {
        let mut settings = Settings::default();
        assert_eq!(settings.favor("gmail.com"), Err(Broad::FreeMail));
        assert_eq!(settings.favor("@co.uk"), Err(Broad::PublicSuffix));
        assert_eq!(settings.favor("@@gmail.com"), Err(Broad::FreeMail));
        assert_eq!(settings.know("@@gmail.com"), Err(Broad::FreeMail));
        assert!(settings.favorites.is_empty());
        assert!(settings.known_senders.is_empty());
        assert_eq!(settings.favor("ana@gmail.com"), Ok(()));
        assert_eq!(settings.favorites, ["ana@gmail.com"]);
    }

    #[test]
    fn a_stored_favorite_that_is_too_broad_is_not_a_favorite() {
        let mut settings: Settings =
            serde_json::from_str(r#"{"favorites":["gmail.com","com","family.example"]}"#).unwrap();
        settings.set_who(Kind::PlainText, Who::Favorites);
        assert!(!settings.is_favorite("bob@gmail.com"));
        assert!(!settings.is_favorite("x@example.com"));
        assert!(settings.is_favorite("mom@family.example"));
        let text = [Kind::PlainText];
        assert!(!settings.notifies(&text, Some("bob@gmail.com"), Alert::Default, false));
        assert!(settings.notifies(&text, Some("mom@family.example"), Alert::Default, false));
    }

    #[test]
    fn the_trust_lists_round_trip_and_old_files_load_without_them() {
        let mut settings = Settings::default();
        settings.accept_name("laura@example.com", "Laura Anderson");
        assert_eq!(settings.approve("example.org"), Ok(()));
        let text = serde_json::to_string(&settings).unwrap();
        assert_eq!(serde_json::from_str::<Settings>(&text).unwrap(), settings);
        let old: Settings = serde_json::from_str(r#"{"favorites": ["family.example"]}"#).unwrap();
        assert!(old.known_senders.is_empty());
        assert!(old.approved_sites.is_empty());
    }

    #[test]
    fn a_stored_shared_host_approves_nothing() {
        let settings: Settings = serde_json::from_str(
            r#"{"approved_sites": ["docs.google.com", "example.org", "github.io", "mailchi.mp"]}"#,
        )
        .unwrap();
        assert_eq!(
            settings.approved_entries().collect::<Vec<_>>(),
            ["example.org"]
        );
    }

    #[test]
    fn a_shared_host_is_refused_when_approved() {
        let mut settings = Settings::default();
        assert_eq!(
            settings.approve("https://docs.google.com/forms/x"),
            Err(Broad::SharedHost)
        );
        assert!(settings.approved_sites.is_empty());
    }
}
