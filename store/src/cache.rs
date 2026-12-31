// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::fs;
use std::hash::{Hash, Hasher};
use std::io::Write;
use std::path::Path;

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

use crate::junk::Filter;
use crate::model::{Account, Alert, FolderInfo, Message};

#[derive(Clone, Default, Serialize, Deserialize)]
pub(crate) struct Mailbox {
    pub name: String,
    pub uid_validity: u32,
    pub messages: BTreeMap<u32, Message>,
    #[serde(default)]
    pub found: BTreeSet<u32>,
    #[serde(default)]
    pub listed: Option<Listing>,
    /// Messages brought back from the archive, which the saved data leaves out.
    #[serde(skip)]
    pub recalled: BTreeSet<u32>,
}

impl Mailbox {
    pub(crate) fn validate(&mut self, validity: u32) -> Earlier {
        if validity == self.uid_validity && validity != 0 {
            return Earlier::Synced;
        }
        let earlier = if self.uid_validity == 0 {
            Earlier::Never
        } else {
            Earlier::Renumbered(
                self.messages
                    .values()
                    .filter_map(|message| message.message_id.clone())
                    .collect(),
            )
        };
        self.renumbered(validity);
        earlier
    }

    pub(crate) fn renumbered(&mut self, validity: u32) {
        self.messages.clear();
        self.found.clear();
        self.recalled.clear();
        self.listed = None;
        self.uid_validity = validity;
    }

    /// Takes a message back from the archive, unless it is held already.
    pub(crate) fn recall(&mut self, message: Message) -> bool {
        if self.messages.contains_key(&message.uid) {
            return false;
        }
        self.recalled.insert(message.uid);
        self.messages.insert(message.uid, message);
        true
    }

    pub(crate) fn drop_recalled(&mut self) {
        for uid in std::mem::take(&mut self.recalled) {
            self.messages.remove(&uid);
        }
    }
}

pub(crate) enum Earlier {
    Synced,
    Never,
    Renumbered(HashSet<String>),
}

impl Earlier {
    pub(crate) fn synced(&self) -> bool {
        matches!(self, Earlier::Synced)
    }

    pub(crate) fn arrivals(&self, mailbox: &Mailbox, fresh: Vec<u32>) -> Vec<u32> {
        match self {
            Earlier::Synced => fresh,
            Earlier::Never => Vec::new(),
            Earlier::Renumbered(held) => fresh
                .into_iter()
                .filter(|uid| {
                    mailbox
                        .messages
                        .get(uid)
                        .and_then(|message| message.message_id.as_ref())
                        .is_some_and(|id| !held.contains(id))
                })
                .collect(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Listing {
    pub exists: u32,
    pub uid_next: u32,
    pub modseq: Option<u64>,
    pub at: i64,
}

impl Listing {
    pub(crate) fn same_mail(&self, now: &Listing) -> bool {
        self.exists == now.exists && self.uid_next == now.uid_next && self.modseq == now.modseq
    }
}

pub(crate) const FORMAT: u32 = 11;

#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub(crate) struct AccountData {
    pub format: u32,
    pub inbox: Mailbox,
    pub sent: Option<Mailbox>,
    pub others: BTreeMap<String, Mailbox>,
    pub folders: Vec<FolderInfo>,
    pub unfiled: Vec<Message>,
    pub started: BTreeSet<String>,
    pub pinned: BTreeSet<String>,
    pub alerts: BTreeMap<String, Alert>,
    pub unsent: Vec<UnsentCopy>,
    pub blocked: BTreeSet<String>,
    pub junk_trained: bool,
    pub written_to: BTreeSet<String>,
    pub written_to_seeded: bool,
    pub transcripts: BTreeMap<String, String>,
    pub owed: crate::owed::Owed,
}

#[derive(Clone, Serialize, Deserialize)]
pub(crate) struct UnsentCopy {
    pub message_id: String,
    pub raw: String,
    #[serde(default)]
    pub saved: bool,
    #[serde(default)]
    pub sent_at: i64,
}

impl AccountData {
    pub fn new() -> AccountData {
        AccountData {
            format: FORMAT,
            ..AccountData::default()
        }
    }

    pub fn mailboxes(&self) -> impl Iterator<Item = &Mailbox> {
        std::iter::once(&self.inbox)
            .chain(self.sent.as_ref())
            .chain(self.others.values())
    }

    pub fn mailboxes_mut(&mut self) -> impl Iterator<Item = &mut Mailbox> {
        std::iter::once(&mut self.inbox)
            .chain(self.sent.as_mut())
            .chain(self.others.values_mut())
    }

    pub fn mailbox_mut(&mut self, name: &str) -> Option<&mut Mailbox> {
        self.mailboxes_mut().find(|mailbox| mailbox.name == name)
    }

    pub fn other_mut(&mut self, name: &str) -> Option<&mut Mailbox> {
        if !self.others.contains_key(name)
            && self.inbox.name != name
            && self.sent_name() != Some(name)
            && self
                .folders
                .iter()
                .any(|folder| folder.name == name && folder.selectable)
        {
            self.others.insert(
                name.to_string(),
                Mailbox {
                    name: name.to_string(),
                    ..Mailbox::default()
                },
            );
        }
        self.others.get_mut(name)
    }

    pub fn fetched(&self) -> BTreeSet<String> {
        self.mailboxes()
            .filter(|mailbox| mailbox.uid_validity != 0)
            .map(|mailbox| mailbox.name.clone())
            .collect()
    }

    pub fn transcribed(&mut self, message_id: &str, text: &str) {
        self.transcripts
            .insert(message_id.to_string(), text.to_string());
        self.restore_transcripts();
    }

    pub fn restore_transcripts(&mut self) {
        if self.transcripts.is_empty() {
            return;
        }
        let transcripts = &self.transcripts;
        let filed = std::iter::once(&mut self.inbox)
            .chain(self.sent.as_mut())
            .chain(self.others.values_mut())
            .flat_map(|mailbox| mailbox.messages.values_mut());
        for message in filed.chain(self.unfiled.iter_mut()) {
            if message.transcript.is_none()
                && let Some(text) = message
                    .message_id
                    .as_ref()
                    .and_then(|id| transcripts.get(id))
            {
                message.transcript = Some(text.clone());
            }
        }
    }

    pub fn holds(&self, message_id: &str) -> bool {
        self.mailboxes()
            .flat_map(|mailbox| mailbox.messages.values())
            .chain(&self.unfiled)
            .any(|message| message.message_id.as_deref() == Some(message_id))
    }

    pub fn sent_name(&self) -> Option<&str> {
        self.sent.as_ref().map(|sent| sent.name.as_str())
    }

    pub fn messages(&self) -> Vec<Message> {
        self.mailboxes()
            .flat_map(|mailbox| mailbox.messages.values())
            .chain(&self.unfiled)
            .cloned()
            .collect()
    }
}

pub(crate) fn file_name(account: &str) -> String {
    let safe: String = account
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '.' || c == '-' {
                c
            } else {
                '_'
            }
        })
        .collect();
    format!("{safe}.json")
}

pub(crate) fn load_accounts(path: &Path) -> Vec<Account> {
    read(path).unwrap_or_default()
}

pub(crate) fn save_accounts(path: &Path, accounts: &[Account]) -> Result<(), String> {
    write(path, accounts)
}

pub(crate) fn load_data(path: &Path) -> AccountData {
    let mut data: AccountData = read(path).unwrap_or_default();
    if data.format < FORMAT {
        let kept: Vec<(String, String)> = data
            .messages()
            .into_iter()
            .filter_map(|message| Some((message.message_id?, message.transcript?)))
            .collect();
        data.transcripts.extend(kept);
        for mailbox in data.mailboxes_mut() {
            mailbox.messages.clear();
            mailbox.uid_validity = 0;
        }
        data.format = FORMAT;
    }
    let sent = data.sent_name().unwrap_or_default().to_string();
    for message in &mut data.unfiled {
        if message.mailbox.is_empty() {
            message.mailbox = sent.clone();
        }
    }
    data
}

pub(crate) fn save_data(
    path: &Path,
    data: &AccountData,
    written: &mut Option<u64>,
) -> Result<(), String> {
    let text = if data.mailboxes().all(|mailbox| mailbox.recalled.is_empty()) {
        serde_json::to_string(data)
    } else {
        let mut kept = data.clone();
        kept.mailboxes_mut().for_each(Mailbox::drop_recalled);
        serde_json::to_string(&kept)
    }
    .map_err(|error| error.to_string())?;
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    text.hash(&mut hasher);
    let fingerprint = hasher.finish();
    if *written == Some(fingerprint) {
        return Ok(());
    }
    write_text(path, &text)?;
    *written = Some(fingerprint);
    Ok(())
}

pub(crate) fn load_filter(path: &Path) -> Option<Filter> {
    read(path)
}

pub(crate) fn save_filter(path: &Path, filter: &Filter) -> Result<(), String> {
    write(path, filter)
}

fn read<T: DeserializeOwned>(path: &Path) -> Option<T> {
    serde_json::from_str(&fs::read_to_string(path).ok()?).ok()
}

fn write<T: Serialize + ?Sized>(path: &Path, value: &T) -> Result<(), String> {
    let text = serde_json::to_string(value).map_err(|error| error.to_string())?;
    write_text(path, &text)
}

fn write_text(path: &Path, text: &str) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        fs::create_dir_all(dir).map_err(|error| error.to_string())?;
    }
    let partial = path.with_extension("partial");
    let mut options = fs::OpenOptions::new();
    options.write(true).create(true).truncate(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
    let mut file = options.open(&partial).map_err(|error| error.to_string())?;
    file.write_all(text.as_bytes())
        .map_err(|error| error.to_string())?;
    file.sync_all().map_err(|error| error.to_string())?;
    fs::rename(&partial, path).map_err(|error| error.to_string())
}

#[cfg(test)]
mod tests {
    use super::{AccountData, FolderInfo, Mailbox, load_data};

    #[test]
    fn a_transcript_reaches_every_copy_of_its_message() {
        let mut data: AccountData = serde_json::from_str(
            r#"{"inbox":{"name":"INBOX","uid_validity":1,"messages":{"7":{"uid":7,"message_id":"<v@x>","in_reply_to":null,"references":[],"from":null,"to":[],"cc":[],"subject":"Hi","date":"2026-11-09T12:00:00Z","text":"","attachments":["a.m4a"],"seen":true,"partial":false}}},"others":{"Archive":{"name":"Archive","uid_validity":1,"messages":{"3":{"uid":3,"message_id":"<v@x>","in_reply_to":null,"references":[],"from":null,"to":[],"cc":[],"subject":"Hi","date":"2026-11-09T12:00:00Z","text":"","attachments":["a.m4a"],"seen":true,"partial":false}}}}}"#,
        )
        .expect("account data");
        data.transcribed("<v@x>", "See you at noon");
        let transcripts: Vec<_> = data.messages().into_iter().map(|m| m.transcript).collect();
        assert_eq!(transcripts, vec![Some("See you at noon".to_string()); 2]);
    }

    #[test]
    fn a_message_cached_without_types_has_none() {
        let mailbox: Mailbox = serde_json::from_str(
            r#"{"name":"INBOX","uid_validity":1,"messages":{"7":{"uid":7,"message_id":"<v@x>","in_reply_to":null,"references":[],"from":null,"to":[],"cc":[],"subject":"Hi","date":"2026-11-09T12:00:00Z","text":"","attachments":["a.m4a"],"seen":true,"partial":false}}}"#,
        )
        .expect("a mailbox");
        assert_eq!(mailbox.messages[&7].attachment_type(0), "");
    }

    #[test]
    fn a_transcript_outlives_its_cached_message() {
        let raw = r#"{"inbox":{"name":"INBOX","uid_validity":1,"messages":{"7":{"uid":7,"message_id":"<v@x>","in_reply_to":null,"references":[],"from":null,"to":[],"cc":[],"subject":"Hi","date":"2026-11-09T12:00:00Z","text":"","attachments":["a.m4a"],"seen":true,"partial":false,"transcript":"See you at noon"}}}}"#;
        let path =
            std::env::temp_dir().join(format!("zirbe-transcript-test-{}.json", std::process::id()));
        std::fs::write(&path, raw).expect("a written cache");
        let mut data = load_data(&path);
        let _ = std::fs::remove_file(&path);
        assert!(data.inbox.messages.is_empty());
        let mut refetched: Mailbox = serde_json::from_str(
            r#"{"name":"INBOX","uid_validity":2,"messages":{"9":{"uid":9,"message_id":"<v@x>","in_reply_to":null,"references":[],"from":null,"to":[],"cc":[],"subject":"Hi","date":"2026-11-09T12:00:00Z","text":"","attachments":["a.m4a"],"seen":true,"partial":false}}}"#,
        )
        .expect("a mailbox");
        std::mem::swap(&mut data.inbox, &mut refetched);
        data.restore_transcripts();
        assert_eq!(
            data.inbox.messages[&9].transcript.as_deref(),
            Some("See you at noon")
        );
    }

    #[test]
    fn refetches_the_messages_of_an_older_cache_and_files_its_unsent_copies() {
        let message = |uid: u32| {
            format!(
                r#"{{"folder":"Inbox","uid":{uid},"message_id":"<{uid}@x>","in_reply_to":null,"references":[],"from":null,"to":[],"cc":[],"subject":"Hi","date":"2026-11-09T12:00:00Z","text":"","attachments":[],"seen":true,"partial":false}}"#
            )
        };
        let json = format!(
            r#"{{"inbox":{{"name":"INBOX","uid_validity":1,"messages":{{"1":{}}}}},"sent":{{"name":"INBOX.Sent","uid_validity":1,"messages":{{"2":{}}}}},"unfiled":[{}],"started":[]}}"#,
            message(1),
            message(2),
            message(0)
        );
        let path =
            std::env::temp_dir().join(format!("zirbe-cache-test-{}.json", std::process::id()));
        std::fs::write(&path, json).expect("a written cache");
        let data = load_data(&path);
        let _ = std::fs::remove_file(&path);
        assert!(data.inbox.messages.is_empty());
        assert_eq!(data.inbox.uid_validity, 0);
        let sent = data.sent.as_ref().expect("a sent mailbox");
        assert_eq!(sent.name, "INBOX.Sent");
        assert!(sent.messages.is_empty());
        assert_eq!(data.unfiled[0].mailbox, "INBOX.Sent");
        assert_eq!(data.format, super::FORMAT);
    }

    fn old_message(uid: u32) -> String {
        format!(
            r#"{{"folder":"Inbox","uid":{uid},"message_id":"<{uid}@x>","in_reply_to":null,"references":[],"from":null,"to":[],"cc":[],"subject":"Hi","date":"2026-11-09T12:00:00Z","text":"","attachments":[],"seen":true,"partial":false,"invite":{{"method":"REQUEST","summary":"Lunch","start":{{"value":"20261116T170000Z","zone":null}},"end":null,"location":"","organizer":"Ana","join":null,"sequence":0,"cancelled":false,"answer":null,"ics":""}}}}"#
        )
    }

    #[test]
    fn messages_cached_before_they_were_judged_designed_are_fetched_again() {
        let json = format!(
            r#"{{"format":7,"inbox":{{"name":"INBOX","uid_validity":1,"messages":{{"1":{}}}}}}}"#,
            old_message(1)
        );
        let path = std::env::temp_dir().join(format!(
            "zirbe-designed-format-test-{}.json",
            std::process::id()
        ));
        std::fs::write(&path, json).expect("a written cache");
        let data = load_data(&path);
        let _ = std::fs::remove_file(&path);
        assert!(data.inbox.messages.is_empty());
    }

    #[test]
    fn messages_cached_before_their_filter_tokens_are_fetched_again() {
        let json = format!(
            r#"{{"format":8,"junk_trained":true,"inbox":{{"name":"INBOX","uid_validity":1,"messages":{{"1":{}}}}}}}"#,
            old_message(1)
        );
        let path = std::env::temp_dir().join(format!(
            "zirbe-tokens-format-test-{}.json",
            std::process::id()
        ));
        std::fs::write(&path, json).expect("a written cache");
        let data = load_data(&path);
        let _ = std::fs::remove_file(&path);
        assert!(data.inbox.messages.is_empty());
        assert_eq!(data.inbox.uid_validity, 0);
        assert!(data.junk_trained);
        assert!(data.written_to.is_empty());
        assert!(!data.written_to_seeded);
    }

    #[test]
    fn an_older_cache_format_keeps_all_but_its_messages() {
        let json = format!(
            r#"{{"format":5,"inbox":{{"name":"INBOX","uid_validity":1,"messages":{{"1":{}}}}},"unfiled":[{}],"pinned":["hike"],"unsent":[{{"message_id":"<u@x>","raw":"Subject: Hi"}}],"transcripts":{{"<t@x>":"noon"}}}}"#,
            old_message(1),
            old_message(0)
        );
        let path =
            std::env::temp_dir().join(format!("zirbe-format-test-{}.json", std::process::id()));
        std::fs::write(&path, json).expect("a written cache");
        let data = load_data(&path);
        let _ = std::fs::remove_file(&path);
        assert!(data.inbox.messages.is_empty());
        assert_eq!(data.inbox.uid_validity, 0);
        assert_eq!(data.format, super::FORMAT);
        assert!(data.pinned.contains("hike"));
        assert_eq!(data.unsent.len(), 1);
        assert_eq!(
            data.transcripts.get("<t@x>").map(String::as_str),
            Some("noon")
        );
        assert_eq!(data.unfiled.len(), 1);
        assert!(data.unfiled[0].invite.is_none());
    }

    #[test]
    fn an_invitation_survives_saving_and_loading() {
        use crate::zone::Moment;
        use chrono::{NaiveDate, TimeZone, Utc};
        let day = NaiveDate::from_ymd_opt(2026, 11, 16).unwrap();
        let invite = crate::model::Invite {
            uid: "a".into(),
            recurrence_id: Some(Moment::Day(day)),
            start: Some(Moment::At(
                Utc.with_ymd_and_hms(2026, 11, 16, 1, 0, 0).unwrap(),
            )),
            end: Some(Moment::Floating(day.and_hms_opt(19, 0, 0).unwrap())),
            more_events: 2,
            ..Default::default()
        };
        let mut message: crate::model::Message =
            serde_json::from_str(&old_message(0)).expect("a message");
        message.invite = Some(invite.clone());
        let data = AccountData {
            format: super::FORMAT,
            unfiled: vec![message],
            ..Default::default()
        };
        let path =
            std::env::temp_dir().join(format!("zirbe-invite-test-{}.json", std::process::id()));
        super::save_data(&path, &data, &mut None).expect("a saved cache");
        let loaded = load_data(&path);
        let _ = std::fs::remove_file(&path);
        assert_eq!(loaded.unfiled[0].invite, Some(invite));
    }

    #[test]
    fn opens_a_listed_folder_and_counts_it_fetched_once_selected() {
        let folder = |name: &str, selectable: bool| FolderInfo {
            name: name.into(),
            label: name.into(),
            depth: 0,
            role: None,
            selectable,
            unread: 0,
        };
        let mut data = AccountData {
            inbox: Mailbox {
                name: "INBOX".into(),
                uid_validity: 7,
                ..Mailbox::default()
            },
            folders: vec![
                folder("INBOX", true),
                folder("INBOX.spam", true),
                folder("Shared", false),
            ],
            ..AccountData::default()
        };
        assert!(data.other_mut("INBOX").is_none());
        assert!(data.other_mut("Shared").is_none());
        assert!(data.other_mut("Unlisted").is_none());
        assert!(!data.fetched().contains("INBOX.spam"));
        data.other_mut("INBOX.spam")
            .expect("the spam folder")
            .uid_validity = 3;
        assert_eq!(
            data.fetched().into_iter().collect::<Vec<_>>(),
            ["INBOX", "INBOX.spam"]
        );
    }
}
