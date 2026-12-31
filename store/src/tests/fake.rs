// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::Duration;

use chrono::{DateTime, Utc};
use tokio::sync::Notify;

use crate::archive::Flags;
use crate::cache::{Listing, Mailbox};
use crate::folders::{self, Listed};
use crate::mime::{self, Body, Fetched};
use crate::model::{Account, FolderInfo, INBOX, Role};
use crate::owed::NotSent;
use crate::server::{Server, Session};

pub(crate) const SENT: &str = "INBOX.Sent";
pub(crate) const DRAFTS: &str = "INBOX.Drafts";
pub(crate) const TRASH: &str = "INBOX.Trash";
pub(crate) const SPAM: &str = "INBOX.spam";

#[derive(Clone)]
pub(crate) struct Stored {
    pub raw: Vec<u8>,
    pub seen: bool,
    pub flagged: bool,
    pub arrived: Option<DateTime<Utc>>,
}

pub(crate) struct Folder {
    pub role: Option<Role>,
    pub validity: u32,
    pub next: u32,
    pub messages: BTreeMap<u32, Stored>,
}

impl Folder {
    pub(crate) fn new(role: Option<Role>) -> Folder {
        Folder {
            role,
            validity: 1,
            next: 1,
            messages: BTreeMap::new(),
        }
    }

    fn add(&mut self, raw: Vec<u8>, seen: bool) -> u32 {
        let uid = self.next;
        self.next += 1;
        self.messages.insert(
            uid,
            Stored {
                raw,
                seen,
                flagged: false,
                arrived: None,
            },
        );
        uid
    }
}

#[derive(Default)]
pub(crate) struct State {
    pub password: String,
    pub folders: BTreeMap<String, Folder>,
    pub log: Vec<String>,
    pub sent: Vec<Vec<u8>>,
    pub failing: BTreeSet<&'static str>,
    pub files_sent: bool,
    pub size_limit: Option<u64>,
    pub keyring: BTreeMap<String, String>,
    pub without_move: bool,
    pub logins: usize,
    pub generation: usize,
    pub window: Option<usize>,
}

impl State {
    fn attempt(&mut self, operation: &'static str, entry: String) -> Result<(), String> {
        self.log.push(entry);
        if self.failing.contains(operation) {
            return Err(format!("the fake server failed {operation}"));
        }
        Ok(())
    }

    fn folder(&mut self, name: &str) -> Result<&mut Folder, String> {
        self.folders
            .get_mut(name)
            .ok_or_else(|| format!("the fake server has no folder {name}"))
    }
}

#[derive(Clone)]
pub(crate) struct Fake {
    state: Arc<Mutex<State>>,
    news: Arc<Notify>,
    paused: Arc<(Mutex<bool>, Condvar)>,
    training_paused: Arc<Mutex<bool>>,
    sends_paused: Arc<Mutex<bool>>,
}

impl Fake {
    pub(crate) fn new(password: &str) -> Fake {
        let mut folders = BTreeMap::new();
        folders.insert(INBOX.to_string(), Folder::new(None));
        folders.insert(SENT.to_string(), Folder::new(Some(Role::Sent)));
        folders.insert(DRAFTS.to_string(), Folder::new(Some(Role::Drafts)));
        folders.insert(TRASH.to_string(), Folder::new(Some(Role::Trash)));
        folders.insert(SPAM.to_string(), Folder::new(Some(Role::Junk)));
        Fake {
            state: Arc::new(Mutex::new(State {
                password: password.to_string(),
                folders,
                ..State::default()
            })),
            news: Arc::new(Notify::new()),
            paused: Arc::default(),
            training_paused: Arc::default(),
            sends_paused: Arc::default(),
        }
    }

    pub(crate) fn pause_folders(&self, on: bool) {
        let (paused, changed) = &*self.paused;
        *paused.lock().expect("pause lock") = on;
        changed.notify_all();
    }

    async fn wait_while_paused(&self) {
        while *self.paused.0.lock().expect("pause lock") {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
    }

    pub(crate) fn pause_training(&self, on: bool) {
        *self.training_paused.lock().expect("pause lock") = on;
    }

    pub(crate) fn pause_sends(&self, on: bool) {
        *self.sends_paused.lock().expect("pause lock") = on;
    }

    pub(crate) fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().expect("fake server lock")
    }

    pub(crate) fn drop_connections(&self) {
        self.state().generation += 1;
    }

    pub(crate) fn deliver(&self, folder: &str, raw: &str) -> u32 {
        let uid = self
            .state()
            .folder(folder)
            .expect("a folder to deliver to")
            .add(raw.as_bytes().to_vec(), false);
        if folder == INBOX {
            self.news.notify_one();
        }
        uid
    }

    pub(crate) fn deliver_arrived(&self, folder: &str, raw: &str, arrived: DateTime<Utc>) -> u32 {
        let uid = self.deliver(folder, raw);
        self.state()
            .folder(folder)
            .expect("a folder to deliver to")
            .messages
            .get_mut(&uid)
            .expect("the delivered message")
            .arrived = Some(arrived);
        uid
    }

    pub(crate) fn renumber(&self, folder: &str) {
        let mut state = self.state();
        let folder = state.folder(folder).expect("a folder to renumber");
        folder.validity += 1;
        let held: Vec<Stored> = std::mem::take(&mut folder.messages).into_values().collect();
        folder.next = 1;
        for stored in held.into_iter().rev() {
            folder.messages.insert(folder.next, stored);
            folder.next += 1;
        }
    }

    pub(crate) fn subjects(&self, folder: &str) -> Vec<String> {
        self.state()
            .folders
            .get(folder)
            .map(|folder| {
                folder
                    .messages
                    .values()
                    .filter_map(|stored| {
                        String::from_utf8_lossy(&stored.raw)
                            .lines()
                            .find_map(|line| line.strip_prefix("Subject: ").map(str::to_string))
                    })
                    .collect()
            })
            .unwrap_or_default()
    }

    pub(crate) fn take_log(&self) -> Vec<String> {
        std::mem::take(&mut self.state().log)
    }

    pub(crate) fn uids(&self, folder: &str) -> Vec<u32> {
        self.state()
            .folders
            .get(folder)
            .map(|folder| folder.messages.keys().copied().collect())
            .unwrap_or_default()
    }

    pub(crate) fn offer_move(&self, offered: bool) {
        self.state().without_move = !offered;
    }

    pub(crate) fn fail(&self, operation: &'static str, on: bool) {
        let mut state = self.state();
        if on {
            state.failing.insert(operation);
        } else {
            state.failing.remove(operation);
        }
    }

    fn check(&self, account: &Account, password: &str) -> Result<(), String> {
        let state = self.state();
        if password != state.password {
            return Err(format!(
                "{} refused the address or password",
                account.imap_host
            ));
        }
        Ok(())
    }
}

impl Server for Fake {
    type Session = FakeSession;

    async fn open_keyring(&self) -> Result<(), String> {
        Ok(())
    }

    async fn password(&self, account: &str) -> Result<String, String> {
        self.state()
            .keyring
            .get(account)
            .cloned()
            .ok_or_else(|| format!("no password is saved for {account}"))
    }

    async fn save_password(&self, account: &str, password: &str) -> Result<(), String> {
        self.state()
            .keyring
            .insert(account.to_string(), password.to_string());
        Ok(())
    }

    async fn forget_password(&self, account: &str) -> Result<(), String> {
        self.state().keyring.remove(account);
        Ok(())
    }

    async fn connect(&self, account: &Account, password: &str) -> Result<FakeSession, String> {
        if self.state().failing.contains("connect") {
            return Err(format!("{} could not be reached", account.imap_host));
        }
        self.state().logins += 1;
        self.check(account, password)?;
        let generation = self.state().generation;
        Ok(FakeSession {
            fake: self.clone(),
            generation,
        })
    }

    async fn check_smtp(&self, account: &Account, password: &str) -> Result<(), String> {
        self.check(account, password)
    }

    async fn size_limit(&self, _account: &Account) -> Option<u64> {
        self.state().size_limit
    }

    async fn send(
        &self,
        _account: &Account,
        _password: &str,
        _from: Option<&str>,
        _to: &[String],
        raw: &[u8],
    ) -> Result<(), NotSent> {
        self.state().log.push("send".into());
        while *self.sends_paused.lock().expect("pause lock") {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let mut state = self.state();
        if state.failing.contains("refuse") {
            return Err(NotSent::Never("the fake server refused the message".into()));
        }
        if state.failing.contains("send") {
            return Err(NotSent::Later(
                "the fake server could not be reached".into(),
            ));
        }
        state.sent.push(raw.to_vec());
        if state.files_sent {
            state
                .folder(SENT)
                .map_err(NotSent::Never)?
                .add(raw.to_vec(), true);
        }
        Ok(())
    }
}

pub(crate) struct FakeSession {
    fake: Fake,
    generation: usize,
}

impl FakeSession {
    fn state(&self) -> MutexGuard<'_, State> {
        self.fake.state()
    }

    fn alive(&self) -> Result<(), String> {
        if self.generation < self.state().generation {
            return Err("the fake server dropped the connection".into());
        }
        Ok(())
    }
}

fn parse(name: &str, uid: u32, stored: &Stored) -> Option<crate::model::Message> {
    let mut message = mime::parse(&Fetched {
        mailbox: name,
        uid,
        seen: stored.seen,
        header: &stored.raw,
        body: Body::Whole,
        arrived: Some(stored.arrived.unwrap_or_else(Utc::now)),
    })?;
    message.flagged = stored.flagged;
    Some(message)
}

impl Session for FakeSession {
    async fn close(self) {}

    async fn noop(&mut self, _host: &str) -> Result<(), String> {
        self.state().attempt("noop", "noop".into())?;
        self.alive()
    }

    async fn folders(&mut self, _host: &str) -> Result<Vec<FolderInfo>, String> {
        self.fake.wait_while_paused().await;
        let mut state = self.state();
        state.attempt("folders", "folders".into())?;
        let listed = state
            .folders
            .iter()
            .map(|(name, folder)| Listed {
                name: name.clone(),
                delimiter: Some(".".into()),
                selectable: true,
                role: folder.role,
            })
            .collect();
        let mut arranged = folders::arrange(listed);
        for info in &mut arranged {
            if let Some(folder) = state.folders.get(&info.name) {
                info.unread = folder.messages.values().filter(|m| !m.seen).count() as u32;
            }
        }
        Ok(arranged)
    }

    async fn sync(&mut self, _host: &str, mailbox: &mut Mailbox) -> Result<Vec<u32>, String> {
        let mut state = self.state();
        state.attempt("sync", format!("sync {}", mailbox.name))?;
        let window = state.window.unwrap_or(usize::MAX);
        let folder = state.folder(&mailbox.name)?;
        let earlier = mailbox.validate(folder.validity);
        let skipped = folder.messages.len().saturating_sub(window);
        let shown: BTreeMap<u32, &Stored> = folder
            .messages
            .iter()
            .skip(skipped)
            .map(|(uid, stored)| (*uid, stored))
            .collect();
        mailbox
            .found
            .retain(|uid| folder.messages.contains_key(uid));
        let (found, recalled) = (&mailbox.found, &mailbox.recalled);
        mailbox.messages.retain(|uid, _| {
            shown.contains_key(uid) || found.contains(uid) || recalled.contains(uid)
        });
        let mut fresh = Vec::new();
        for (uid, stored) in &shown {
            mailbox.recalled.remove(uid);
            match mailbox.messages.get_mut(uid) {
                Some(message) => {
                    message.seen = stored.seen;
                    message.flagged = stored.flagged;
                }
                None => {
                    if let Some(message) = parse(&mailbox.name, *uid, stored) {
                        mailbox.messages.insert(*uid, message);
                        fresh.push(*uid);
                    }
                }
            }
        }
        Ok(earlier.arrivals(mailbox, fresh))
    }

    async fn search_into(
        &mut self,
        _host: &str,
        mailbox: &mut Mailbox,
        terms: &[String],
    ) -> Result<usize, String> {
        let mut state = self.state();
        state.attempt("search", format!("search {}", mailbox.name))?;
        let folder = state.folder(&mailbox.name)?;
        let mut found = 0;
        for (uid, stored) in &folder.messages {
            let text = String::from_utf8_lossy(&stored.raw).to_lowercase();
            if terms.iter().all(|term| text.contains(&term.to_lowercase()))
                && let Some(message) = parse(&mailbox.name, *uid, stored)
            {
                mailbox.messages.insert(*uid, message);
                mailbox.found.insert(*uid);
                found += 1;
            }
        }
        Ok(found)
    }

    async fn fetch_newest(
        &mut self,
        _host: &str,
        mailbox: &mut Mailbox,
        newest: usize,
    ) -> Result<(), String> {
        while *self.fake.training_paused.lock().expect("pause lock") {
            tokio::time::sleep(Duration::from_millis(10)).await;
        }
        let mut state = self.state();
        state.attempt("train", format!("train {}", mailbox.name))?;
        let folder = state.folder(&mailbox.name)?;
        for (uid, stored) in folder.messages.iter().rev().take(newest) {
            if let Some(message) = parse(&mailbox.name, *uid, stored) {
                mailbox.messages.insert(*uid, message);
            }
        }
        Ok(())
    }

    async fn listing(&mut self, _host: &str, mailbox: &str) -> Result<(u32, Listing), String> {
        let mut state = self.state();
        let folder = state.folder(mailbox)?;
        Ok((
            folder.validity,
            Listing {
                exists: folder.messages.len() as u32,
                uid_next: folder.next,
                modseq: None,
                at: 0,
            },
        ))
    }

    async fn flags(
        &mut self,
        _host: &str,
        mailbox: &str,
        newest: u32,
    ) -> Result<Vec<Flags>, String> {
        Ok(self
            .state()
            .folder(mailbox)?
            .messages
            .iter()
            .rev()
            .take(newest as usize)
            .map(|(uid, stored)| (*uid, stored.seen, stored.flagged))
            .collect())
    }

    async fn fetch_older(
        &mut self,
        _host: &str,
        mailbox: &mut Mailbox,
        uids: &[u32],
    ) -> Result<(), String> {
        let mut state = self.state();
        state.attempt("older", format!("older {} {}", mailbox.name, uids.len()))?;
        let folder = state.folder(&mailbox.name)?;
        for uid in uids {
            if let Some(stored) = folder.messages.get(uid)
                && let Some(message) = parse(&mailbox.name, *uid, stored)
            {
                mailbox.messages.insert(*uid, message);
            }
        }
        Ok(())
    }

    async fn written_to(
        &mut self,
        _host: &str,
        mailbox: &str,
        account: &Account,
    ) -> Result<BTreeSet<String>, String> {
        let mut state = self.state();
        state.attempt("written_to", format!("written_to {mailbox}"))?;
        Ok(state
            .folder(mailbox)?
            .messages
            .values()
            .flat_map(|stored| mime::written_to(&stored.raw, |address| account.owns(address)))
            .collect())
    }

    async fn watch(
        self,
        _host: &str,
        mailbox: &str,
        patience: Duration,
    ) -> Result<(FakeSession, u32, bool), String> {
        let news = Arc::clone(&self.fake.news);
        let woke = tokio::time::timeout(patience, news.notified())
            .await
            .is_ok();
        let exists = self
            .state()
            .folders
            .get(mailbox)
            .map_or(0, |folder| folder.messages.len() as u32);
        Ok((self, exists, woke))
    }

    async fn whole(&mut self, _host: &str, mailbox: &str, uid: u32) -> Result<Vec<u8>, String> {
        self.alive()?;
        let mut state = self.state();
        state.attempt("whole", format!("whole {mailbox} {uid}"))?;
        state
            .folder(mailbox)?
            .messages
            .get(&uid)
            .map(|stored| stored.raw.clone())
            .ok_or_else(|| "the message is no longer on the server".into())
    }

    async fn validity(&mut self, _host: &str, mailbox: &str) -> Result<u32, String> {
        Ok(self.state().folder(mailbox)?.validity)
    }

    async fn set_flag(
        &mut self,
        _host: &str,
        mailbox: &str,
        uids: &[u32],
        flag: &str,
        on: bool,
    ) -> Result<(), String> {
        let mut state = self.state();
        state.attempt("flag", format!("flag {mailbox} {uids:?} {flag} {on}"))?;
        for uid in uids {
            if let Some(stored) = state.folder(mailbox)?.messages.get_mut(uid) {
                match flag {
                    "\\Seen" => stored.seen = on,
                    "\\Flagged" => stored.flagged = on,
                    _ => {}
                }
            }
        }
        Ok(())
    }

    async fn move_to(
        &mut self,
        _host: &str,
        mailbox: &str,
        uids: &[u32],
        destination: &str,
    ) -> Result<(), String> {
        let mut state = self.state();
        state.attempt("move", format!("move {mailbox} {uids:?} -> {destination}"))?;
        state.folder(destination)?;
        for uid in uids {
            if let Some(stored) = state.folder(mailbox)?.messages.remove(uid) {
                let target = state.folder(destination)?;
                let moved = target.add(stored.raw, stored.seen);
                if let Some(copy) = target.messages.get_mut(&moved) {
                    copy.flagged = stored.flagged;
                }
            }
        }
        Ok(())
    }

    async fn can_move(&mut self, _host: &str) -> Result<bool, String> {
        Ok(!self.state().without_move)
    }

    async fn copy_to(
        &mut self,
        _host: &str,
        mailbox: &str,
        uids: &[u32],
        destination: &str,
    ) -> Result<(), String> {
        let mut state = self.state();
        state.attempt("copy", format!("copy {mailbox} {uids:?} -> {destination}"))?;
        state.folder(destination)?;
        for uid in uids {
            if let Some(stored) = state.folder(mailbox)?.messages.get(uid).cloned() {
                state.folder(destination)?.add(stored.raw, stored.seen);
            }
        }
        Ok(())
    }

    async fn delete(&mut self, _host: &str, mailbox: &str, uids: &[u32]) -> Result<(), String> {
        let mut state = self.state();
        state.attempt("delete", format!("delete {mailbox} {uids:?}"))?;
        let folder = state.folder(mailbox)?;
        for uid in uids {
            folder.messages.remove(uid);
        }
        Ok(())
    }

    async fn empty(&mut self, _host: &str, mailbox: &str, highest: u32) -> Result<(), String> {
        let mut state = self.state();
        state.attempt("empty", format!("empty {mailbox} {highest}"))?;
        state
            .folder(mailbox)?
            .messages
            .retain(|uid, _| *uid > highest);
        Ok(())
    }

    async fn create(&mut self, _host: &str, mailbox: &str) -> Result<(), String> {
        let mut state = self.state();
        state.attempt("create", format!("create {mailbox}"))?;
        state
            .folders
            .entry(mailbox.to_string())
            .or_insert_with(|| Folder::new(None));
        Ok(())
    }

    async fn append(&mut self, host: &str, mailbox: &str, raw: &[u8]) -> Result<(), String> {
        self.append_with(host, mailbox, raw, "(\\Seen)").await
    }

    async fn append_with(
        &mut self,
        _host: &str,
        mailbox: &str,
        raw: &[u8],
        flags: &str,
    ) -> Result<(), String> {
        let mut state = self.state();
        state.attempt("append", format!("append {mailbox}"))?;
        state
            .folder(mailbox)?
            .add(raw.to_vec(), flags.contains("\\Seen"));
        Ok(())
    }
}
