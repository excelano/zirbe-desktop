// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

#![forbid(unsafe_code)]

mod actions;
mod archive;
mod attachments;
mod brands;
mod broad;
mod cache;
mod calendar;
mod compose;
mod content;
mod design;
mod email;
mod folders;
mod host;
mod imap;
mod invite;
mod junk;
mod kinds;
mod links;
mod mime;
mod model;
mod owed;
mod presets;
mod received;
mod search;
mod secrets;
mod server;
mod smtp;
mod subject;
mod trackers;
mod warnings;
mod windows_zones;
mod zone;
async fn settle_changes<S: Session>(
    connection: &mut S,
    host: &str,
    data: &mut AccountData,
) -> Result<bool, String> {
    let mut created = false;
    while let Some(change) = data.owed.changes.first().cloned() {
        let outcome = match connection.validity(host, &change.mailbox).await {
            Ok(validity) if change.uid_validity != 0 && validity != change.uid_validity => {
                data.owed.changes.remove(0);
                continue;
            }
            Ok(_) => apply(connection, host, data, &change, &mut created).await,
            Err(error) => Err(error),
        };
        match outcome {
            Ok(()) => {
                data.owed.changes.remove(0);
            }
            Err(error) => {
                data.owed.changes[0].failures += 1;
                if data.owed.changes[0].failures >= owed::GIVE_UP_AFTER {
                    data.owed.changes.remove(0);
                    return Err(format!("{error}; Zirbe stopped trying that change"));
                }
                return Err(format!("{error}; Zirbe will try again"));
            }
        }
    }
    Ok(created)
}

async fn settle_drafts<S: Session>(
    connection: &mut S,
    host: &str,
    data: &mut AccountData,
) -> Result<(), String> {
    while let Some(draft) = data.owed.drafts.first() {
        let raw = STANDARD.decode(&draft.raw).unwrap_or_default();
        let saved = match actions::role_folder(&data.folders, Role::Drafts) {
            Some(drafts) => {
                connection
                    .append_with(host, &drafts, &raw, "(\\Draft \\Seen)")
                    .await
            }
            None => Err("this account has no Drafts folder".into()),
        };
        saved.map_err(|error| {
            format!("an unsent message is still not in Drafts ({error}); Zirbe will try again")
        })?;
        data.owed.drafts.remove(0);
    }
    Ok(())
}

async fn apply<S: Session>(
    connection: &mut S,
    host: &str,
    data: &mut AccountData,
    change: &OwedChange,
    created: &mut bool,
) -> Result<(), String> {
    let (mailbox, uids) = (&change.mailbox, &change.uids);
    match &change.action {
        Action::Flag(on) => {
            connection
                .set_flag(host, mailbox, uids, "\\Flagged", *on)
                .await
        }
        Action::Read(on) => {
            connection
                .set_flag(host, mailbox, uids, "\\Seen", *on)
                .await
        }
        Action::Delete => connection.delete(host, mailbox, uids).await,
        Action::Move { to, create } => {
            let exists = data.folders.iter().any(|folder| &folder.name == to);
            let made = if *create && !exists {
                connection.create(host, to).await
            } else {
                Ok(())
            };
            match made {
                Ok(()) => {
                    if *create && !exists {
                        *created = true;
                        data.owed.changes[0].action = Action::Move {
                            to: to.clone(),
                            create: false,
                        };
                    }
                    move_messages(connection, host, mailbox, uids, to, || {
                        data.owed.changes[0].action = Action::Delete;
                    })
                    .await
                }
                Err(error) => Err(error),
            }
        }
    }
}

/// Moves messages to another folder. A server without MOVE takes a copy and
/// then deletes the originals; `copied` runs between the two, so a caller can
/// record that only the delete is left if it fails.
async fn move_messages<S: Session>(
    connection: &mut S,
    host: &str,
    mailbox: &str,
    uids: &[u32],
    to: &str,
    copied: impl FnOnce(),
) -> Result<(), String> {
    if connection.can_move(host).await? {
        return connection.move_to(host, mailbox, uids, to).await;
    }
    connection.copy_to(host, mailbox, uids, to).await?;
    copied();
    connection.delete(host, mailbox, uids).await
}

/// Whether a login failed because the server refused the password, which
/// trying again with the same one cannot change.
fn refused(error: &str) -> bool {
    error.contains("refused the address or password")
}

fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1_000_000.0)
}

async fn mark_answered<S: Session>(
    connection: &mut S,
    host: &str,
    data: &AccountData,
    target: &str,
) {
    let copies: Vec<(String, u32)> = data
        .messages()
        .into_iter()
        .filter(|message| message.uid != 0)
        .filter(|message| message.message_id.as_deref() == Some(target))
        .map(|message| (message.mailbox, message.uid))
        .collect();
    for (mailbox, uid) in copies {
        let _ = connection
            .set_flag(host, &mailbox, &[uid], "\\Answered", true)
            .await;
    }
}

#[cfg(test)]
mod tests;
mod thread;

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::path::PathBuf;
use std::sync::{Arc, Mutex, RwLock, mpsc as reply};
use std::time::Duration;

use chrono::Utc;
use tokio::sync::mpsc;

pub use attachments::{
    Group, Reason, Verdict, by_bytes, by_name, disk_name, hidden_type, misleading, real_extension,
    shown_name,
};
pub use brands::{BRANDS, Brand};
pub use broad::{
    Broad, SHARED_HOSTS, approvable_site, is_shared_host, site_matches, too_broad_sender,
    too_broad_site,
};
pub use calendar::mark as mark_cards;
pub use compose::{parse_people, reaction, recipients, reply, written_person};
pub use email::attachment_page;
pub use host::{address_domain, registrable, shown_address, shown_host};
pub use junk::{Class, Facts, Filter, filter_text, message_key, spam_facts, tokens};
pub use kinds::{Kind, is_audio, is_video};
pub use links::{
    CLICK_TRACKERS, Link, LinkWarning, Sites, brand_named, destination, is_click_tracker, judge,
    names_site,
};
pub use model::{
    Account, Alert, Arrival, Attendee, COLOURS, Card, CardState, Change, Conversation, Copy, Draft,
    FolderInfo, INBOX, Invite, Message, Method, MyAnswer, Original, Outgoing, Person, Receipt,
    Role, Scope, Status,
};
pub use presets::{Preset, for_address};
pub use search::Query;
pub use subject::normalize as subject_of;
pub use trackers::{Recipient, Tracker, by_url, declared, is_tracker_host, tracker_hosts};
pub use warnings::{Judge, Targets, Warning, home, name_warnings, visible, warnings};
pub use zone::Moment;

#[doc(hidden)]
pub mod parity {
    pub use crate::attachments::{
        ARCHIVE_EXTENSIONS, ARCHIVE_TYPES, BYTE_ORDER_MARK, COMMAND_EXTENSIONS, COMPOUND_FILE,
        CONTENT_TYPES, DESKTOP_ENTRY, DEVICE_NUMBERS, DEVICES, EMAIL_EXTENSIONS, EMAIL_TYPES,
        EMPTY_NAME, END_SEARCH, HIDDEN_EXTENSION, HIDDEN_TYPE, HTML_STARTS, LONGEST_FILE_NAME,
        LONGEST_NAME, MACRO_EXTENSIONS, MIMETYPE, MOST_ENTRIES, NUMBERED_DEVICES,
        ODF_MACRO_FOLDERS, PROGRAM_EXTENSIONS, PROGRAM_INSIDE, PROGRAM_TYPES, RESERVED, SIGNATURES,
        TRUSTED_EXTENSIONS, VBA_PROJECT, WEB_EXTENSIONS, WEB_TYPES, ZIP_STARTS,
    };
    pub use crate::broad::FREE_MAIL;
    pub use crate::design::{BUTTON_PADDING, LAYOUT_WIDTHS, QUOTE_STARTS, designed};
    pub use crate::host::{host_of, is_public_suffix};
    pub use crate::junk::{
        ENTITIES, FIRST_TRAINING, JUNK_THRESHOLD, LONG_PREFIX_CHARS, MARKUP_CAP, MIN_STRENGTH,
        MIN_TRAINED, MOST_TOKENS, SETTLED, SPAM_SCORE_HIGH, STRENGTH, TEXT_CAP,
        TRAILING_PUNCTUATION, UNKNOWN, VOID_ELEMENTS, WORD_LENGTHS,
    };
    pub use crate::links::{SAFE_LINKS, TRACKING_PARAMETERS, UNWRAPPED_LEVELS, WORDPRESS_FOLDERS};
    pub use crate::model::List;
    pub use crate::received::{SMTP_PROTOCOLS, receipt};
    pub use crate::subject::{FORWARD, REPLY, is_reply};
    pub use crate::thread::list_title;
    pub use crate::trackers::{HIDDEN_DECLARATIONS, SIZE_PROPERTIES};
    pub use crate::warnings::{
        FORMAT, Folded, SHORTEST_EDITED, brand_names, invisible, is_format, mixed_script, one_edit,
    };
}

use archive::Archive;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use cache::{AccountData, Mailbox, UnsentCopy};
use mime::{Body, Fetched};
use owed::{Action, Canceled, NotSent, OwedChange, OwedSend};
use server::{Live, Server, Session};

const SYNC_EVERY: Duration = Duration::from_secs(120);
// Short enough that a server never parks the idling connection, which on
// cPanel's Dovecot stops new-mail notices after about thirty seconds.
const WATCH_PATIENCE: Duration = Duration::from_secs(25);
#[cfg(not(test))]
const SENT_GRACE: i64 = 15;
#[cfg(test)]
const SENT_GRACE: i64 = 0;
const WATCH_RETRY_FIRST: Duration = Duration::from_secs(15);
const WATCH_RETRY_MOST: Duration = Duration::from_secs(15 * 60);
#[cfg(not(test))]
const READING_IDLE: Duration = Duration::from_secs(3 * 60);
#[cfg(test)]
const READING_IDLE: Duration = Duration::from_millis(300);
const READING_CHECK: Duration = Duration::from_secs(5);
/// How many of a folder's newest messages stay on this computer.
const KEPT: u32 = 5000;
#[cfg(not(test))]
const KEEP_EVERY: Duration = Duration::from_secs(30 * 60);
#[cfg(test)]
const KEEP_EVERY: Duration = Duration::ZERO;
const KEEP_BATCH: usize = 25;
const KEEP_SHOWN: usize = 8;
const OLDER_PAGE: usize = 300;
const MATCHES_MOST: usize = 200;
const RECALLED_MOST: usize = 2000;

pub type Reply<T = ()> = reply::Receiver<Result<T, String>>;

type Target = (String, u32);

pub fn read_eml(raw: &[u8]) -> Option<Message> {
    mime::parse(&Fetched {
        mailbox: "",
        uid: 0,
        seen: true,
        header: raw,
        body: Body::Whole,
        arrived: None,
    })
}

pub fn thread(
    messages: Vec<Message>,
    account: &Account,
    people: &HashSet<String>,
) -> Vec<Conversation> {
    thread::conversations(account, &BTreeSet::new(), people, messages)
}

pub trait MailSource {
    fn status(&self) -> Status;
    fn accounts(&self) -> Vec<Account>;
    fn conversations(&self) -> Arc<Vec<Conversation>>;
    fn junk_filter(&self) -> Arc<Filter>;
    fn written_to(&self) -> Arc<HashSet<String>>;
    fn folders(&self, account: &str) -> Vec<FolderInfo>;
    fn loaded(&self, scope: &Scope) -> bool;
    fn open(&self, scope: &Scope);
    fn send(&self, draft: Draft) -> Reply;
    fn mark_read(&self, conversation: &Conversation);
    fn change(&self, conversations: &[Conversation], scope: &Scope, change: Change);
    fn empty(&self, account: &str, mailbox: &str);
    fn arrivals(&self) -> Vec<Arrival>;
    fn notices(&self) -> Vec<String>;
    fn search_server(&self, scope: &Scope, text: &str) -> Reply<usize>;
    /// Whether this computer keeps mail of the scope older than the
    /// conversations hold.
    fn has_older(&self, scope: &Scope) -> bool;
    /// Adds kept older mail to the conversations and answers how much.
    fn recall(&self, scope: &Scope, wanted: Recall) -> Reply<usize>;
    fn original(&self, account: &str, message: &Message) -> Reply<Original>;
    fn locked(&self, account: &str) -> bool;
    fn blocked(&self, account: &str) -> Vec<String>;
    fn update_account(&self, account: Account);
    fn block(&self, account: &str, address: &str, on: bool);
    fn set_people(&self, people: HashSet<String>);
    fn save_draft(&self, draft: Draft) -> Reply;
    fn refresh(&self);
    fn transcribed(&self, account: &str, message: &Message, text: String);
    fn email(&self, account: &str, message: &Message) -> Reply<String>;
    fn prefetch(&self, account: &str, message: &Message);
    fn attachment(&self, account: &str, message: &Message, index: usize) -> Reply<Vec<u8>>;
}

#[derive(Clone, Debug, PartialEq)]
pub enum Recall {
    Older,
    Matching(String),
}

struct Located {
    mailbox: String,
    uid: u32,
    message_id: Option<String>,
}

impl Located {
    fn of(message: &Message) -> Located {
        Located {
            mailbox: message.mailbox.clone(),
            uid: message.uid,
            message_id: message.message_id.clone(),
        }
    }
}

pub struct Store {
    shared: Arc<Shared>,
    commands: mpsc::UnboundedSender<Command>,
    fetches: mpsc::UnboundedSender<Command>,
}

struct Shared {
    published: RwLock<Snapshot>,
    status: RwLock<Status>,
    arrivals: Mutex<Vec<Arrival>>,
    notices: Mutex<Vec<String>>,
    leaving: Mutex<HashSet<(String, String)>>,
    /// Waiting messages canceled by a change the worker has not reached yet, by
    /// account and Message-ID, so a sync in progress does not send them.
    canceled: Mutex<HashSet<(String, String)>>,
    notify: Box<dyn Fn() + Send + Sync>,
}

impl Shared {
    fn notice(&self, text: String) {
        self.notices.lock().expect("notices lock").push(text);
        (self.notify)();
    }

    fn hide(&self, account: &str, keys: &[String]) {
        self.leaving
            .lock()
            .expect("leaving lock")
            .extend(keys.iter().map(|key| (account.to_string(), key.clone())));
        let mut published = self.published.write().expect("published lock");
        published.conversations = self.present(published.conversations.as_ref().clone());
    }

    fn unhide(&self, account: &str, keys: &[String]) {
        self.leaving
            .lock()
            .expect("leaving lock")
            .retain(|(owner, key)| owner != account || !keys.contains(key));
    }

    fn present(&self, conversations: Vec<Conversation>) -> Arc<Vec<Conversation>> {
        let leaving = self.leaving.lock().expect("leaving lock");
        Arc::new(
            conversations
                .into_iter()
                .filter(|c| !leaving.contains(&(c.account.clone(), c.key.clone())))
                .collect(),
        )
    }
}

#[derive(Default)]
struct Snapshot {
    accounts: Vec<Account>,
    conversations: Arc<Vec<Conversation>>,
    folders: HashMap<String, Vec<FolderInfo>>,
    fetched: HashMap<String, BTreeSet<String>>,
    locked: BTreeSet<String>,
    blocked: HashMap<String, Vec<String>>,
    junk_filter: Arc<Filter>,
    written_to: Arc<HashSet<String>>,
    older: HashSet<(String, String)>,
}

enum Kept {
    Folder(String),
    Done(Result<(), String>),
}

enum Learned {
    WrittenTo(BTreeSet<String>),
    Junk(Vec<Message>),
    Inbox(Vec<Message>),
    Done,
    Failed(String),
}

enum Command {
    Refresh,
    Transcribed {
        account: String,
        message_id: String,
        text: String,
    },
    UpdateAccount(Account),
    Block {
        account: String,
        address: String,
        on: bool,
    },
    SetPeople(HashSet<String>),
    SignInAgain {
        account: String,
        password: String,
        reply: reply::Sender<Result<(), String>>,
    },
    Original {
        account: String,
        at: Located,
        reply: reply::Sender<Result<Original, String>>,
    },
    SaveDraft {
        draft: Draft,
        reply: reply::Sender<Result<(), String>>,
    },
    SearchServer {
        places: Vec<(String, String)>,
        terms: Vec<String>,
        reply: reply::Sender<Result<usize, String>>,
    },
    Arrived(String),
    Open(Scope),
    SignIn {
        account: Account,
        password: String,
        reply: reply::Sender<Result<(), String>>,
    },
    SignOut {
        account: String,
    },
    Send {
        draft: Draft,
        reply: reply::Sender<Result<(), String>>,
    },
    Change {
        account: String,
        keys: Vec<String>,
        ids: Vec<String>,
        change: Change,
        targets: Vec<Target>,
        canceled: Vec<String>,
    },
    Empty {
        account: String,
        mailbox: String,
        keys: Vec<String>,
        highest: u32,
    },
    Email {
        account: String,
        at: Located,
        reply: reply::Sender<Result<String, String>>,
    },
    Prefetch {
        account: String,
        at: Located,
    },
    Attachment {
        account: String,
        at: Located,
        index: usize,
        name: String,
        reply: reply::Sender<Result<Vec<u8>, String>>,
    },
    Learned {
        account: String,
        learned: Learned,
    },
    Recall {
        scope: Scope,
        wanted: Recall,
        reply: reply::Sender<Result<usize, String>>,
    },
    Kept {
        account: String,
        kept: Kept,
    },
    #[cfg(test)]
    Settle(reply::Sender<()>),
    #[cfg(test)]
    Learning(reply::Sender<bool>),
}

impl Store {
    pub fn open(
        config_dir: PathBuf,
        cache_dir: PathBuf,
        notify: impl Fn() + Send + Sync + 'static,
    ) -> Store {
        Store::with_server(config_dir, cache_dir, Live, notify)
    }

    fn with_server(
        config_dir: PathBuf,
        cache_dir: PathBuf,
        server: impl Server,
        notify: impl Fn() + Send + Sync + 'static,
    ) -> Store {
        let shared = Arc::new(Shared {
            published: RwLock::new(Snapshot::default()),
            status: RwLock::new(Status::Syncing),
            arrivals: Mutex::new(Vec::new()),
            notices: Mutex::new(Vec::new()),
            leaving: Mutex::new(HashSet::new()),
            canceled: Mutex::new(HashSet::new()),
            notify: Box::new(notify),
        });
        let (commands, receiver) = mpsc::unbounded_channel();
        let (fetches, fetched) = mpsc::unbounded_channel();
        let server = Arc::new(server);
        let fetcher = Fetcher {
            server: Arc::clone(&server),
            shared: Arc::clone(&shared),
            kept: Arc::default(),
            turns: HashMap::new(),
            ahead: HashMap::new(),
            reading: HashMap::new(),
        };
        let worker = Worker {
            server,
            shared: Arc::clone(&shared),
            accounts_path: config_dir.join("accounts.json"),
            cache_dir,
            accounts: Vec::new(),
            data: HashMap::new(),
            open: Scope::AllInboxes,
            own: commands.clone(),
            watchers: HashMap::new(),
            locked: BTreeSet::new(),
            written: std::sync::Mutex::new(HashMap::new()),
            size_limits: HashMap::new(),
            arrived: Vec::new(),
            people: HashSet::new(),
            filter: Arc::default(),
            learning: HashMap::new(),
            learning_failed: HashSet::new(),
            archives: HashMap::new(),
            archive_trouble: HashMap::new(),
            keeping: HashMap::new(),
            kept: HashMap::new(),
        };
        std::thread::Builder::new()
            .name("mail sync".into())
            .spawn(move || {
                tokio::runtime::Builder::new_current_thread()
                    .enable_all()
                    .build()
                    .expect("a runtime for mail sync")
                    .block_on(async {
                        tokio::spawn(fetcher.run(fetched));
                        worker.run(receiver).await;
                    });
            })
            .expect("a thread for mail sync");
        Store {
            shared,
            commands,
            fetches,
        }
    }

    pub fn sign_in(&self, account: Account, password: String) -> Reply {
        let (sender, receiver) = reply::channel();
        let _ = self.commands.send(Command::SignIn {
            account,
            password,
            reply: sender,
        });
        receiver
    }

    pub fn sign_in_again(&self, account: &str, password: String) -> Reply {
        let (sender, receiver) = reply::channel();
        let _ = self.commands.send(Command::SignInAgain {
            account: account.to_string(),
            password,
            reply: sender,
        });
        receiver
    }

    pub fn sign_out(&self, account: &Account) {
        let _ = self.commands.send(Command::SignOut {
            account: account.key(),
        });
    }
}

impl MailSource for Store {
    fn status(&self) -> Status {
        self.shared.status.read().expect("status lock").clone()
    }

    fn accounts(&self) -> Vec<Account> {
        self.shared
            .published
            .read()
            .expect("published lock")
            .accounts
            .clone()
    }

    fn conversations(&self) -> Arc<Vec<Conversation>> {
        Arc::clone(
            &self
                .shared
                .published
                .read()
                .expect("published lock")
                .conversations,
        )
    }

    fn junk_filter(&self) -> Arc<Filter> {
        Arc::clone(
            &self
                .shared
                .published
                .read()
                .expect("published lock")
                .junk_filter,
        )
    }

    fn written_to(&self) -> Arc<HashSet<String>> {
        Arc::clone(
            &self
                .shared
                .published
                .read()
                .expect("published lock")
                .written_to,
        )
    }

    fn send(&self, draft: Draft) -> Reply {
        let (sender, receiver) = reply::channel();
        let _ = self.commands.send(Command::Send {
            draft,
            reply: sender,
        });
        receiver
    }

    fn folders(&self, account: &str) -> Vec<FolderInfo> {
        self.shared
            .published
            .read()
            .expect("published lock")
            .folders
            .get(account)
            .cloned()
            .unwrap_or_default()
    }

    fn loaded(&self, scope: &Scope) -> bool {
        match scope {
            Scope::AllInboxes => true,
            Scope::Mailbox { account, name } => self
                .shared
                .published
                .read()
                .expect("published lock")
                .fetched
                .get(account)
                .is_some_and(|names| names.contains(name)),
        }
    }

    fn open(&self, scope: &Scope) {
        let _ = self.commands.send(Command::Open(scope.clone()));
    }

    fn search_server(&self, scope: &Scope, text: &str) -> Reply<usize> {
        let places = match scope {
            Scope::AllInboxes => self
                .accounts()
                .iter()
                .map(|account| (account.key(), INBOX.to_string()))
                .collect(),
            Scope::Mailbox { account, name } => vec![(account.clone(), name.clone())],
        };
        let terms = text.split_whitespace().map(str::to_string).collect();
        let (sender, receiver) = reply::channel();
        let _ = self.commands.send(Command::SearchServer {
            places,
            terms,
            reply: sender,
        });
        receiver
    }

    fn has_older(&self, scope: &Scope) -> bool {
        let published = self.shared.published.read().expect("published lock");
        match scope {
            Scope::AllInboxes => published.older.iter().any(|(_, name)| name == INBOX),
            Scope::Mailbox { account, name } => {
                published.older.contains(&(account.clone(), name.clone()))
            }
        }
    }

    fn recall(&self, scope: &Scope, wanted: Recall) -> Reply<usize> {
        let (sender, receiver) = reply::channel();
        let _ = self.commands.send(Command::Recall {
            scope: scope.clone(),
            wanted,
            reply: sender,
        });
        receiver
    }

    fn locked(&self, account: &str) -> bool {
        self.shared
            .published
            .read()
            .expect("published lock")
            .locked
            .contains(account)
    }

    fn blocked(&self, account: &str) -> Vec<String> {
        self.shared
            .published
            .read()
            .expect("published lock")
            .blocked
            .get(account)
            .cloned()
            .unwrap_or_default()
    }

    fn update_account(&self, account: Account) {
        let _ = self.commands.send(Command::UpdateAccount(account));
    }

    fn block(&self, account: &str, address: &str, on: bool) {
        let _ = self.commands.send(Command::Block {
            account: account.to_string(),
            address: address.trim().to_lowercase(),
            on,
        });
    }

    fn set_people(&self, people: HashSet<String>) {
        let _ = self.commands.send(Command::SetPeople(people));
    }

    fn original(&self, account: &str, message: &Message) -> Reply<Original> {
        let (sender, receiver) = reply::channel();
        self.download(
            message,
            Command::Original {
                account: account.to_string(),
                at: Located::of(message),
                reply: sender,
            },
        );
        receiver
    }

    fn save_draft(&self, draft: Draft) -> Reply {
        let (sender, receiver) = reply::channel();
        let _ = self.commands.send(Command::SaveDraft {
            draft,
            reply: sender,
        });
        receiver
    }

    fn arrivals(&self) -> Vec<Arrival> {
        std::mem::take(&mut *self.shared.arrivals.lock().expect("arrivals lock"))
    }

    fn notices(&self) -> Vec<String> {
        std::mem::take(&mut *self.shared.notices.lock().expect("notices lock"))
    }

    fn mark_read(&self, conversation: &Conversation) {
        self.change(
            std::slice::from_ref(conversation),
            &Scope::AllInboxes,
            Change::Read(true),
        );
    }

    fn change(&self, conversations: &[Conversation], scope: &Scope, change: Change) {
        let mut by_account: BTreeMap<&str, Vec<&Conversation>> = BTreeMap::new();
        for conversation in conversations {
            by_account
                .entry(&conversation.account)
                .or_default()
                .push(conversation);
        }
        for (account, conversations) in by_account {
            let own = self
                .accounts()
                .into_iter()
                .find(|known| known.key() == account)
                .unwrap_or_default();
            let folders = self.folders(account);
            let mut keys = Vec::new();
            let mut ids = Vec::new();
            let mut targets: Vec<Target> = Vec::new();
            let mut canceled: Vec<String> = Vec::new();
            let drafts = actions::role_folder(&folders, Role::Drafts);
            for conversation in conversations {
                let waiting: Vec<&Message> = if change.cancels() {
                    actions::waiting(conversation).collect()
                } else {
                    Vec::new()
                };
                if drafts.is_none() && waiting.iter().any(|message| message.reaction.is_none()) {
                    self.shared.notice(format!(
                        "“{}” stays: a message in it is waiting to send, and {account} has no Drafts folder to keep it in",
                        conversation.title
                    ));
                    continue;
                }
                let Some(touched) = actions::touched(conversation, scope, &change, &own, &folders)
                else {
                    if change.leaves() && actions::waiting(conversation).next().is_some() {
                        self.shared.notice(format!(
                            "“{}” stays: it is still waiting to send",
                            conversation.title
                        ));
                    }
                    continue;
                };
                keys.push(conversation.key.clone());
                ids.extend(
                    conversation
                        .copies
                        .iter()
                        .filter_map(|copy| copy.message_id.clone()),
                );
                targets.extend(touched);
                canceled.extend(
                    waiting
                        .iter()
                        .filter_map(|message| message.message_id.clone()),
                );
            }
            if keys.is_empty() {
                continue;
            }
            let moves_out = change.leaves() || (change == Change::NotJunk && !scope.shows(INBOX));
            if moves_out {
                self.shared.hide(account, &keys);
            }
            self.shared
                .canceled
                .lock()
                .expect("canceled lock")
                .extend(canceled.iter().map(|id| (account.to_string(), id.clone())));
            let _ = self.commands.send(Command::Change {
                account: account.to_string(),
                keys,
                ids,
                change: change.clone(),
                targets,
                canceled,
            });
        }
        (self.shared.notify)();
    }

    fn empty(&self, account: &str, mailbox: &str) {
        let conversations = self.conversations();
        let held: Vec<&Conversation> = conversations
            .iter()
            .filter(|c| c.account == account && c.copies.iter().any(|copy| copy.mailbox == mailbox))
            .collect();
        let Some(highest) = held
            .iter()
            .flat_map(|c| &c.copies)
            .filter(|copy| copy.mailbox == mailbox)
            .map(|copy| copy.uid)
            .max()
        else {
            return;
        };
        let keys: Vec<String> = held.iter().map(|c| c.key.clone()).collect();
        self.shared.hide(account, &keys);
        let _ = self.commands.send(Command::Empty {
            account: account.to_string(),
            mailbox: mailbox.to_string(),
            keys,
            highest,
        });
        (self.shared.notify)();
    }

    fn refresh(&self) {
        let _ = self.commands.send(Command::Refresh);
    }

    fn transcribed(&self, account: &str, message: &Message, text: String) {
        if let Some(message_id) = message.message_id.clone() {
            let _ = self.commands.send(Command::Transcribed {
                account: account.to_string(),
                message_id,
                text,
            });
        }
    }

    fn email(&self, account: &str, message: &Message) -> Reply<String> {
        let (sender, receiver) = reply::channel();
        self.download(
            message,
            Command::Email {
                account: account.to_string(),
                at: Located::of(message),
                reply: sender,
            },
        );
        receiver
    }

    fn prefetch(&self, account: &str, message: &Message) {
        if message.uid != 0 {
            let _ = self.fetches.send(Command::Prefetch {
                account: account.to_string(),
                at: Located::of(message),
            });
        }
    }

    fn attachment(&self, account: &str, message: &Message, index: usize) -> Reply<Vec<u8>> {
        let (sender, receiver) = reply::channel();
        self.download(
            message,
            Command::Attachment {
                account: account.to_string(),
                at: Located::of(message),
                index,
                name: message.attachments.get(index).cloned().unwrap_or_default(),
                reply: sender,
            },
        );
        receiver
    }
}

impl Store {
    fn download(&self, message: &Message, command: Command) {
        let _ = if message.uid == 0 {
            self.commands.send(command)
        } else {
            self.fetches.send(command)
        };
    }
}

struct Fetcher<S: Server> {
    server: Arc<S>,
    shared: Arc<Shared>,
    kept: Arc<Mutex<email::Kept>>,
    turns: HashMap<String, Arc<tokio::sync::Mutex<()>>>,
    ahead: HashMap<String, Arc<tokio::sync::Mutex<()>>>,
    reading: HashMap<String, Reading<S::Session>>,
}

type Reading<T> = Arc<Mutex<Held<T>>>;

struct Held<T> {
    session: Option<T>,
    uses: u64,
}

impl<T> Default for Held<T> {
    fn default() -> Self {
        Held {
            session: None,
            uses: 0,
        }
    }
}

async fn borrow<T: Session + 'static>(reading: &Reading<T>, host: &str) -> Option<T> {
    let mut session = reading.lock().expect("reading lock").session.take()?;
    if let Ok(Ok(())) = tokio::time::timeout(READING_CHECK, session.noop(host)).await {
        return Some(session);
    }
    tokio::spawn(session.close());
    None
}

fn give_back<T: Session + 'static>(reading: &Reading<T>, session: T) {
    let mut held = reading.lock().expect("reading lock");
    if held.session.is_some() {
        drop(held);
        tokio::spawn(session.close());
        return;
    }
    held.session = Some(session);
    held.uses += 1;
    let mark = held.uses;
    let reading = Arc::clone(reading);
    tokio::spawn(async move {
        tokio::time::sleep(READING_IDLE).await;
        let idle = {
            let mut held = reading.lock().expect("reading lock");
            if held.uses == mark {
                held.session.take()
            } else {
                None
            }
        };
        if let Some(session) = idle {
            session.close().await;
        }
    });
}

impl<S: Server> Fetcher<S> {
    async fn run(mut self, mut fetches: mpsc::UnboundedReceiver<Command>) {
        while let Some(command) = fetches.recv().await {
            self.handle(command);
        }
    }

    fn handle(&mut self, command: Command) {
        match command {
            Command::Email { account, at, reply } => {
                let turn = self.turn(&account);
                let document = self.email(account, at, turn);
                tokio::spawn(async move {
                    let _ = reply.send(document.await);
                });
            }
            Command::Prefetch { account, at } => {
                let lane = Arc::clone(self.ahead.entry(account.clone()).or_default());
                tokio::spawn(self.email(account, at, lane));
            }
            Command::Attachment {
                account,
                at,
                index,
                name,
                reply,
            } => {
                let turn = self.turn(&account);
                let raw = self.whole(&account, &at);
                tokio::spawn(async move {
                    let _turn = turn.lock().await;
                    let file = match raw.await {
                        Ok(raw) => blocking(move || content::attachment(&raw, index, &name))
                            .await
                            .ok_or_else(|| {
                                "the attachment is no longer in the message".to_string()
                            }),
                        Err(error) => Err(error),
                    };
                    let _ = reply.send(file);
                });
            }
            Command::Original { account, at, reply } => {
                let turn = self.turn(&account);
                let raw = self.whole(&account, &at);
                tokio::spawn(async move {
                    let _turn = turn.lock().await;
                    let original = match raw.await {
                        Ok(raw) => blocking(move || content::original(&raw))
                            .await
                            .ok_or_else(|| "the message could not be read".to_string()),
                        Err(error) => Err(error),
                    };
                    let _ = reply.send(original);
                });
            }
            _ => {}
        }
    }

    fn email(
        &mut self,
        account: String,
        at: Located,
        lane: Arc<tokio::sync::Mutex<()>>,
    ) -> impl Future<Output = Result<String, String>> + Send + use<S> {
        let kept = Arc::clone(&self.kept);
        let raw = self.whole(&account, &at);
        async move {
            let _turn = lane.lock().await;
            if let Some(document) = kept.lock().expect("kept lock").get(&account, &at) {
                return Ok(document);
            }
            let document = match raw.await {
                Ok(raw) => blocking(move || email::document(&raw))
                    .await
                    .ok_or_else(|| "the message could not be read".to_string()),
                Err(error) => Err(error),
            };
            if let Ok(document) = &document {
                kept.lock()
                    .expect("kept lock")
                    .keep(&account, &at, document);
            }
            document
        }
    }

    fn turn(&mut self, account: &str) -> Arc<tokio::sync::Mutex<()>> {
        Arc::clone(self.turns.entry(account.to_string()).or_default())
    }

    fn whole(
        &mut self,
        account: &str,
        at: &Located,
    ) -> impl Future<Output = Result<Vec<u8>, String>> + Send + use<S> {
        let known = self
            .shared
            .published
            .read()
            .expect("published lock")
            .accounts
            .iter()
            .find(|known| known.key() == account)
            .cloned();
        let server = Arc::clone(&self.server);
        let reading = Arc::clone(self.reading.entry(account.to_string()).or_default());
        let mailbox = at.mailbox.clone();
        let uid = at.uid;
        async move {
            let known = known.ok_or("that account is no longer signed in")?;
            whole(&*server, &reading, &known, &mailbox, uid).await
        }
    }
}

async fn whole<S: Server>(
    server: &S,
    reading: &Reading<S::Session>,
    account: &Account,
    mailbox: &str,
    uid: u32,
) -> Result<Vec<u8>, String> {
    let host = account.imap_host.trim().to_string();
    let mut session = match borrow(reading, &host).await {
        Some(session) => session,
        None => {
            let password = server.password(&account.key()).await?;
            server.connect(account, &password).await?
        }
    };
    let raw = session.whole(&host, mailbox, uid).await;
    give_back(reading, session);
    raw
}

struct Worker<S: Server> {
    server: Arc<S>,
    shared: Arc<Shared>,
    accounts_path: PathBuf,
    cache_dir: PathBuf,
    accounts: Vec<Account>,
    data: HashMap<String, AccountData>,
    open: Scope,
    own: mpsc::UnboundedSender<Command>,
    watchers: HashMap<String, tokio::task::JoinHandle<()>>,
    locked: BTreeSet<String>,
    written: std::sync::Mutex<HashMap<String, u64>>,
    size_limits: HashMap<String, u64>,
    arrived: Vec<Arrival>,
    people: HashSet<String>,
    filter: Arc<Filter>,
    learning: HashMap<String, tokio::task::JoinHandle<()>>,
    learning_failed: HashSet<String>,
    archives: HashMap<String, Arc<Mutex<Archive>>>,
    archive_trouble: HashMap<String, String>,
    keeping: HashMap<String, tokio::task::JoinHandle<()>>,
    kept: HashMap<String, (std::time::Instant, Vec<String>)>,
}

/// Whether the archive keeps a folder's mail beyond what a sync holds.
fn keeps_older(data: &AccountData, name: &str) -> bool {
    !data.folders.iter().any(|folder| {
        folder.name == name && matches!(folder.role, Some(Role::Junk | Role::Trash | Role::Drafts))
    })
}

async fn keep_folder<S: Session>(
    connection: &mut S,
    host: &str,
    archive: &Mutex<Archive>,
    name: &str,
    progress: impl Fn(),
) -> Result<(), String> {
    let locked = || archive.lock().expect("archive lock");
    let failed = |error: rusqlite::Error| error.to_string();
    let (validity, listing) = connection.listing(host, name).await?;
    let before = locked().listing(name).map_err(failed)?;
    if before.is_some_and(|before| before.modseq.is_some() && before.same_mail(&listing)) {
        return Ok(());
    }
    let since = archive::now();
    let flags = connection.flags(host, name, KEPT).await?;
    let missing = locked()
        .reconcile(name, validity, &flags, since)
        .map_err(failed)?;
    progress();
    for (index, batch) in missing.chunks(KEEP_BATCH).enumerate() {
        let mut fetched = Mailbox {
            name: name.to_string(),
            ..Mailbox::default()
        };
        connection.fetch_older(host, &mut fetched, batch).await?;
        locked()
            .keep(name, validity, fetched.messages.values())
            .map_err(failed)?;
        if index % KEEP_SHOWN == KEEP_SHOWN - 1 {
            progress();
        }
    }
    locked().listed(name, listing).map_err(failed)?;
    if !missing.is_empty() {
        progress();
    }
    Ok(())
}

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
    tokio::task::spawn_blocking(work)
        .await
        .expect("a blocking task")
}

impl<S: Server> Worker<S> {
    async fn run(mut self, mut commands: mpsc::UnboundedReceiver<Command>) {
        if let Err(error) = self.server.open_keyring().await {
            self.set_status(Status::Failed(error));
        }
        let path = self.accounts_path.clone();
        self.accounts = blocking(move || cache::load_accounts(&path)).await;
        if self.colour_accounts() {
            self.save_accounts();
        }
        for account in self.accounts.clone() {
            let path = self.data_path(&account.key());
            let data = blocking(move || cache::load_data(&path)).await;
            self.data.insert(account.key(), data);
        }
        let path = self.filter_path();
        match blocking(move || cache::load_filter(&path)).await {
            Some(filter) => self.filter = Arc::new(filter),
            None => {
                for data in self.data.values_mut() {
                    data.junk_trained = false;
                }
            }
        }
        for account in self.accounts.clone() {
            self.recall_related(&account.key());
        }
        self.publish();
        for account in self.accounts.clone() {
            self.watch(account);
        }
        self.sync().await;
        let mut ticker =
            tokio::time::interval_at(tokio::time::Instant::now() + SYNC_EVERY, SYNC_EVERY);
        loop {
            tokio::select! {
                command = commands.recv() => match command {
                    None => return,
                    Some(command) => self.handle(command).await,
                },
                _ = ticker.tick() => self.sync().await,
            }
        }
    }

    fn watch(&mut self, account: Account) {
        let own = self.own.clone();
        let server = Arc::clone(&self.server);
        let key = account.key();
        let watcher = tokio::spawn(async move {
            let host = account.imap_host.trim().to_string();
            let mut retry = WATCH_RETRY_FIRST;
            loop {
                let opened = match server.password(&account.key()).await {
                    Ok(password) => server.connect(&account, &password).await,
                    Err(error) => Err(error),
                };
                let mut connection = match opened {
                    Ok(connection) => connection,
                    Err(error) if refused(&error) => return,
                    Err(_) => {
                        tokio::time::sleep(retry).await;
                        retry = (retry * 2).min(WATCH_RETRY_MOST);
                        continue;
                    }
                };
                let mut known = None;
                while let Ok((next, exists, news)) =
                    connection.watch(&host, INBOX, WATCH_PATIENCE).await
                {
                    connection = next;
                    retry = WATCH_RETRY_FIRST;
                    let changed = news || known.is_some_and(|known| known != exists);
                    known = Some(exists);
                    if changed {
                        tokio::time::sleep(Duration::from_millis(500)).await;
                        if own.send(Command::Arrived(account.key())).is_err() {
                            return;
                        }
                    }
                }
                tokio::time::sleep(retry).await;
                retry = (retry * 2).min(WATCH_RETRY_MOST);
            }
        });
        if let Some(previous) = self.watchers.insert(key, watcher) {
            previous.abort();
        }
    }

    fn colour_accounts(&mut self) -> bool {
        let mut changed = false;
        for index in 0..self.accounts.len() {
            if self.accounts[index].colour.is_some() {
                continue;
            }
            let taken: BTreeSet<u8> = self.accounts.iter().filter_map(|a| a.colour).collect();
            let free = (0..model::COLOURS)
                .find(|colour| !taken.contains(colour))
                .unwrap_or(index as u8 % model::COLOURS);
            self.accounts[index].colour = Some(free);
            changed = true;
        }
        changed
    }

    async fn sign_in_again(&mut self, account: &str, password: String) -> Result<(), String> {
        let known = self
            .account(account)
            .ok_or("that account is no longer signed in")?;
        self.server.connect(&known, &password).await?.close().await;
        self.server.check_smtp(&known, &password).await?;
        self.server.save_password(&known.key(), &password).await?;
        self.locked.remove(account);
        self.watch(known);
        self.publish();
        Ok(())
    }

    fn data_path(&self, account: &str) -> PathBuf {
        self.cache_dir.join(cache::file_name(account))
    }

    async fn handle(&mut self, command: Command) {
        match command {
            Command::Refresh => self.sync().await,
            Command::Transcribed {
                account,
                message_id,
                text,
            } => {
                if let Some(data) = self.data.get_mut(&account) {
                    data.transcribed(&message_id, &text);
                }
                let transcripts = BTreeMap::from([(message_id, text)]);
                self.with_archive(&account, |archive| archive.transcribe(&transcripts));
                self.save_data(&account);
                self.publish();
            }
            Command::UpdateAccount(changed) => {
                if let Some(known) = self
                    .accounts
                    .iter_mut()
                    .find(|known| known.key() == changed.key())
                {
                    known.label = changed.label.trim().to_string();
                    known.colour = changed.colour;
                    known.aliases = changed.aliases.clone();
                }
                self.save_accounts();
                self.publish();
            }
            Command::Block {
                account,
                address,
                on,
            } => {
                let mine = self
                    .account(&account)
                    .is_some_and(|known| known.key() == address);
                if let Some(data) = self.data.get_mut(&account)
                    && !mine
                {
                    if on {
                        data.blocked.insert(address);
                    } else {
                        data.blocked.remove(&address);
                    }
                }
                self.save_data(&account);
                self.publish();
                if on && let Some(known) = self.account(&account) {
                    self.sync_accounts(vec![known]).await;
                }
            }
            Command::SetPeople(people) => {
                if people != self.people {
                    self.people = people;
                    self.publish();
                }
            }
            Command::SignInAgain {
                account,
                password,
                reply,
            } => {
                let result = self.sign_in_again(&account, password).await;
                let succeeded = result.is_ok();
                let _ = reply.send(result);
                if succeeded && let Some(known) = self.account(&account) {
                    self.sync_accounts(vec![known]).await;
                }
            }
            Command::Original { account, at, reply } => {
                let original = match self.raw(&account, &at).await {
                    Ok(raw) => blocking(move || content::original(&raw))
                        .await
                        .ok_or_else(|| "the message could not be read".to_string()),
                    Err(error) => Err(error),
                };
                let _ = reply.send(original);
            }
            Command::SaveDraft { draft, reply } => {
                let saved = self.save_draft(draft).await;
                let _ = reply.send(saved);
            }
            Command::SearchServer {
                places,
                terms,
                reply,
            } => {
                let found = self.search_server(places, terms).await;
                let _ = reply.send(found);
            }
            Command::Arrived(account) => {
                if let Some(known) = self.account(&account) {
                    self.sync_accounts(vec![known]).await;
                }
            }
            Command::Open(scope) => {
                self.open = scope;
                if let Scope::Mailbox { account, name } = &self.open
                    && let Some(known) = self.account(account)
                {
                    let name = name.clone();
                    self.set_status(Status::Syncing);
                    let result = self.sync_folder(&known, &name).await;
                    self.save_data(&known.key());
                    self.publish();
                    self.set_status(match result {
                        Ok(()) => Status::Synced(Utc::now()),
                        Err(error) => Status::Failed(format!("{}: {error}", known.address)),
                    });
                }
            }
            Command::SignIn {
                account,
                password,
                reply,
            } => {
                let added = account.clone();
                let result = self.sign_in(account, password).await;
                let succeeded = result.is_ok();
                let _ = reply.send(result);
                if succeeded {
                    self.watch(added);
                    self.sync().await;
                }
            }
            Command::SignOut { account } => {
                if let Some(watcher) = self.watchers.remove(&account) {
                    watcher.abort();
                }
                if let Some(learning) = self.learning.remove(&account) {
                    learning.abort();
                }
                self.learning_failed.remove(&account);
                if let Some(keeping) = self.keeping.remove(&account) {
                    keeping.abort();
                    let _ = keeping.await;
                }
                self.kept.remove(&account);
                self.archive_trouble.remove(&account);
                self.archives.remove(&account);
                archive::delete(&self.archive_path(&account));
                let _ = self.server.forget_password(&account).await;
                self.accounts.retain(|known| known.key() != account);
                self.data.remove(&account);
                let _ = std::fs::remove_file(self.data_path(&account));
                self.written.lock().expect("written lock").remove(&account);
                if self.accounts.is_empty() {
                    self.filter = Arc::default();
                    let _ = std::fs::remove_file(self.filter_path());
                }
                self.save_accounts();
                self.publish();
                if self.accounts.is_empty() {
                    self.set_status(Status::NoAccounts);
                }
            }
            Command::Send { draft, reply } => self.send(draft, reply).await,
            Command::Change {
                account,
                keys,
                ids,
                change,
                targets,
                canceled,
            } => {
                self.change(&account, keys, ids, change, targets, canceled)
                    .await
            }
            Command::Empty {
                account,
                mailbox,
                keys,
                highest,
            } => self.empty(&account, &mailbox, &keys, highest).await,
            Command::Prefetch { .. } => {}
            Command::Email { account, at, reply } => {
                let document = match self.raw(&account, &at).await {
                    Ok(raw) => blocking(move || email::document(&raw))
                        .await
                        .ok_or_else(|| "the message could not be read".to_string()),
                    Err(error) => Err(error),
                };
                let _ = reply.send(document);
            }
            Command::Attachment {
                account,
                at,
                index,
                name,
                reply,
            } => {
                let file = match self.raw(&account, &at).await {
                    Ok(raw) => blocking(move || content::attachment(&raw, index, &name))
                        .await
                        .ok_or_else(|| "the attachment is no longer in the message".to_string()),
                    Err(error) => Err(error),
                };
                let _ = reply.send(file);
            }
            Command::Learned { account, learned } => self.learned(&account, learned).await,
            Command::Recall {
                scope,
                wanted,
                reply,
            } => {
                let count = self.recall(&scope, &wanted);
                if count > 0 {
                    self.publish();
                }
                let _ = reply.send(Ok(count));
            }
            Command::Kept { account, kept } => self.kept(&account, kept),
            #[cfg(test)]
            Command::Settle(reply) => {
                let _ = reply.send(());
            }
            #[cfg(test)]
            Command::Learning(reply) => {
                let _ = reply.send(!self.learning.is_empty() || !self.keeping.is_empty());
            }
        }
    }

    fn set_status(&self, status: Status) {
        *self.shared.status.write().expect("status lock") = status;
        (self.shared.notify)();
    }

    fn publish(&self) {
        let mut conversations: Vec<Conversation> = self
            .accounts
            .iter()
            .filter_map(|account| {
                let data = self.data.get(&account.key())?;
                let drafts = actions::role_folder(&data.folders, Role::Drafts);
                let sent = data.sent_name();
                let mut messages = data.messages();
                let in_drafts = |message: &Message| drafts.as_ref() == Some(&message.mailbox);
                let undrafted: HashSet<String> = messages
                    .iter()
                    .filter(|message| !in_drafts(message))
                    .filter_map(|message| message.message_id.clone())
                    .collect();
                for message in &mut messages {
                    message.in_drafts = in_drafts(message)
                        && !message
                            .message_id
                            .as_ref()
                            .is_some_and(|id| undrafted.contains(id));
                    message.in_sent = sent == Some(message.mailbox.as_str());
                }
                let mut found =
                    thread::conversations(account, &data.started, &self.people, messages);
                for conversation in &mut found {
                    conversation.pinned = data.pinned.contains(&conversation.key);
                    conversation.alert = data
                        .alerts
                        .get(&conversation.key)
                        .copied()
                        .unwrap_or_default();
                }
                Some(found)
            })
            .flatten()
            .collect();
        conversations.sort_by_key(|conversation| {
            (
                !conversation.pinned,
                std::cmp::Reverse(conversation.latest()),
            )
        });
        let folders = self
            .data
            .iter()
            .map(|(account, data)| (account.clone(), data.folders.clone()))
            .collect();
        let fetched = self
            .data
            .iter()
            .map(|(account, data)| (account.clone(), data.fetched()))
            .collect();
        let blocked = self
            .data
            .iter()
            .map(|(account, data)| (account.clone(), data.blocked.iter().cloned().collect()))
            .collect();
        let written_to = self
            .data
            .values()
            .flat_map(|data| data.written_to.iter().cloned())
            .collect();
        let older = self
            .data
            .iter()
            .filter_map(|(account, data)| {
                let archive = self.archives.get(account)?.lock().expect("archive lock");
                let names: Vec<(String, String)> = data
                    .mailboxes()
                    .filter(|mailbox| archive.has_older(mailbox).unwrap_or(false))
                    .map(|mailbox| (account.clone(), mailbox.name.clone()))
                    .collect();
                Some(names)
            })
            .flatten()
            .collect();
        let mut published = self.shared.published.write().expect("published lock");
        *published = Snapshot {
            accounts: self.accounts.clone(),
            conversations: self.shared.present(conversations),
            folders,
            fetched,
            locked: self.locked.clone(),
            blocked,
            junk_filter: Arc::clone(&self.filter),
            written_to: Arc::new(written_to),
            older,
        };
        drop(published);
        (self.shared.notify)();
    }

    fn filter_path(&self) -> PathBuf {
        self.cache_dir.join("junk-filter.json")
    }

    fn save_filter(&self) {
        if let Err(error) = cache::save_filter(&self.filter_path(), &self.filter) {
            self.set_status(Status::Failed(format!(
                "The junk filter was not saved: {error}"
            )));
        }
    }

    fn save_accounts(&self) {
        let _ = cache::save_accounts(&self.accounts_path, &self.accounts);
    }

    fn save_data(&self, account: &str) {
        if let Some(data) = self.data.get(account) {
            self.write_data(account, data);
        }
    }

    fn write_data(&self, account: &str, data: &AccountData) {
        let mut written = self.written.lock().expect("written lock");
        let mut last = written.get(account).copied();
        let _ = cache::save_data(&self.data_path(account), data, &mut last);
        if let Some(last) = last {
            written.insert(account.to_string(), last);
        }
    }

    fn account(&self, key: &str) -> Option<Account> {
        self.accounts
            .iter()
            .find(|account| account.key() == key)
            .cloned()
    }

    async fn sign_in(&mut self, account: Account, password: String) -> Result<(), String> {
        if self.account(&account.key()).is_some() {
            return Err(format!("{} is already signed in", account.address.trim()));
        }
        self.server
            .connect(&account, &password)
            .await?
            .close()
            .await;
        self.server.check_smtp(&account, &password).await?;
        self.server.save_password(&account.key(), &password).await?;
        self.data.insert(account.key(), AccountData::new());
        self.accounts.push(account);
        self.colour_accounts();
        self.save_accounts();
        self.publish();
        Ok(())
    }

    async fn sync(&mut self) {
        if self.accounts.is_empty() {
            self.set_status(Status::NoAccounts);
            return;
        }
        self.sync_accounts(self.accounts.clone()).await;
    }

    async fn sync_accounts(&mut self, accounts: Vec<Account>) {
        self.set_status(Status::Syncing);
        let mut failures = Vec::new();
        for account in accounts {
            if self.locked.contains(&account.key()) {
                failures.push(format!(
                    "{}: {} refused the saved password; choose Sign In Again in Settings",
                    account.address,
                    account.imap_host.trim()
                ));
                continue;
            }
            if let Err(error) = self.sync_account(&account).await {
                if refused(&error) {
                    self.locked.insert(account.key());
                    if let Some(watcher) = self.watchers.remove(&account.key()) {
                        watcher.abort();
                    }
                }
                failures.push(format!("{}: {error}", account.address));
            }
            if let Some(trouble) = self.archive_trouble.get(&account.key()) {
                failures.push(format!(
                    "{}: older mail could not be kept on this computer ({trouble})",
                    account.address
                ));
            }
            self.save_data(&account.key());
            self.publish();
            if !self.arrived.is_empty() {
                self.shared
                    .arrivals
                    .lock()
                    .expect("arrivals lock")
                    .append(&mut self.arrived);
            }
        }
        self.set_status(if failures.is_empty() {
            Status::Synced(Utc::now())
        } else {
            Status::Failed(failures.join("\n"))
        });
    }

    async fn sync_account(&mut self, account: &Account) -> Result<(), String> {
        let password = self.server.password(&account.key()).await?;
        let host = account.imap_host.trim().to_string();
        let mut connection = self.server.connect(account, &password).await?;
        let mut data = self.data.remove(&account.key()).unwrap_or_default();
        let open = match &self.open {
            Scope::Mailbox { account: key, name } if *key == account.key() => Some(name.clone()),
            _ => None,
        };
        let opened = open.clone();
        let owed_changes = settle_changes(&mut connection, &host, &mut data)
            .await
            .err();
        let owed_sends = self
            .settle_sends(account, &password, &mut connection, &mut data)
            .await;
        let owed_drafts = settle_drafts(&mut connection, &host, &mut data).await.err();
        let result = async {
            if data.inbox.name.is_empty() {
                data.inbox.name = INBOX.into();
            }
            let folders = connection.folders(&host).await?;
            if data
                .sent
                .as_ref()
                .is_some_and(|sent| !folders.iter().any(|folder| folder.name == sent.name))
            {
                data.sent = None;
            }
            if data.sent.is_none()
                && let Some(sent) = folders
                    .iter()
                    .find(|folder| folder.role == Some(Role::Sent))
            {
                data.sent = Some(Mailbox {
                    name: sent.name.clone(),
                    ..Mailbox::default()
                });
            }
            data.others
                .retain(|name, _| folders.iter().any(|folder| &folder.name == name));
            data.folders = folders;
            let arrived = connection.sync(&host, &mut data.inbox).await?;
            owed::apply_locally(&mut data);
            if !data.blocked.is_empty()
                && let Some(junk) = actions::role_folder(&data.folders, Role::Junk)
            {
                let unwanted: Vec<u32> =
                    data.inbox
                        .messages
                        .iter()
                        .filter(|(_, message)| {
                            message.from.as_ref().is_some_and(|from| {
                                data.blocked.contains(&from.address.to_lowercase())
                            })
                        })
                        .map(|(uid, _)| *uid)
                        .collect();
                if !unwanted.is_empty() {
                    data.owed.changes.push(OwedChange {
                        mailbox: INBOX.into(),
                        uid_validity: data.inbox.uid_validity,
                        uids: unwanted,
                        action: Action::Move {
                            to: junk,
                            create: false,
                        },
                        failures: 0,
                    });
                    owed::apply_locally(&mut data);
                    data.inbox.listed = None;
                    if owed_changes.is_none() {
                        settle_changes(&mut connection, &host, &mut data).await?;
                    }
                }
            }
            let mut fresh: Vec<Arrival> = arrived
                .iter()
                .filter_map(|uid| data.inbox.messages.get(uid))
                .filter(|message| !message.seen && message.reaction.as_deref() != Some(""))
                .filter(|message| {
                    message.reaction.is_none()
                        || message
                            .in_reply_to
                            .as_deref()
                            .is_some_and(|id| data.holds(id))
                })
                .filter(|message| {
                    message
                        .from
                        .as_ref()
                        .is_none_or(|from| !account.owns(&from.address))
                })
                .map(|message| Arrival {
                    account: account.key(),
                    message_id: message.message_id.clone(),
                    sender: message
                        .from
                        .as_ref()
                        .map_or("Someone".into(), Person::display),
                    address: message
                        .from
                        .as_ref()
                        .map(|from| from.address.to_lowercase()),
                    subject: message.subject.clone(),
                    text: message.text.chars().take(200).collect(),
                    kinds: message.kinds.clone(),
                })
                .collect();
            self.arrived.append(&mut fresh);
            if let Some(sent) = data.sent.as_mut() {
                connection.sync(&host, sent).await?;
                let written_to = sent
                    .messages
                    .values()
                    .filter(|message| {
                        message
                            .from
                            .as_ref()
                            .is_some_and(|from| account.owns(&from.address))
                    })
                    .flat_map(|message| message.to.iter().chain(&message.cc))
                    .map(|person| person.address.to_lowercase());
                data.written_to.extend(written_to);
            }
            if let Some(mailbox) = open.and_then(|name| data.other_mut(&name)) {
                connection.sync(&host, mailbox).await?;
            }
            Ok(())
        }
        .await;
        owed::apply_locally(&mut data);
        data.restore_transcripts();
        let filed: HashSet<String> = data
            .messages()
            .into_iter()
            .filter(|message| message.uid != 0)
            .filter_map(|message| message.message_id)
            .collect();
        data.unfiled.retain(|message| {
            message
                .message_id
                .as_ref()
                .is_none_or(|id| !filed.contains(id))
        });
        let in_sent: HashSet<String> = data
            .sent
            .iter()
            .flat_map(|sent| sent.messages.values())
            .filter_map(|message| message.message_id.clone())
            .collect();
        data.unsent
            .retain(|copy| !in_sent.contains(&copy.message_id));
        let sent_name = data.sent_name().map(str::to_string);
        let now = Utc::now().timestamp();
        let due = |copy: &UnsentCopy| !copy.saved && now - copy.sent_at >= SENT_GRACE;
        let mut unsaved = None;
        if result.is_ok() && data.unsent.iter().any(due) {
            match data.sent_name().map(str::to_string) {
                None => unsaved = Some("this account has no Sent folder".to_string()),
                Some(sent) => {
                    for copy in data.unsent.iter_mut().filter(|copy| due(copy)) {
                        let raw = STANDARD.decode(&copy.raw).unwrap_or_default();
                        match connection.append(&host, &sent, &raw).await {
                            Ok(()) => copy.saved = true,
                            Err(error) => unsaved = Some(error),
                        }
                    }
                }
            }
        }
        self.data.insert(account.key(), data);
        if result.is_ok() {
            let synced: Vec<String> = [Some(INBOX.to_string()), sent_name, opened]
                .into_iter()
                .flatten()
                .collect();
            self.follow(&account.key(), &synced);
            self.learn(account);
            self.keep_older(account);
        }
        connection.close().await;
        result.and(match (owed_changes, owed_sends.or(owed_drafts), unsaved) {
            (Some(error), _, _) => Err(error),
            (None, Some(error), _) => Err(error),
            (None, None, Some(error)) => Err(format!(
                "a sent message's copy for the Sent folder is still not saved ({error}); Zirbe will try again"
            )),
            (None, None, None) => Ok(()),
        })
    }

    fn learn(&mut self, account: &Account) {
        let key = account.key();
        if self.learning_failed.contains(&key) || self.learning.contains_key(&key) {
            return;
        }
        let Some(data) = self.data.get(&key) else {
            return;
        };
        let seed = !data.written_to_seeded;
        let sent = data.sent_name().map(str::to_string);
        let junk = actions::role_folder(&data.folders, Role::Junk);
        let train = !data.junk_trained;
        if !seed && !train {
            return;
        }
        let server = Arc::clone(&self.server);
        let own = self.own.clone();
        let account = account.clone();
        let learning = tokio::spawn(async move {
            let tell = |learned| {
                let _ = own.send(Command::Learned {
                    account: account.key(),
                    learned,
                });
            };
            let host = account.imap_host.trim().to_string();
            let opened = match server.password(&account.key()).await {
                Ok(password) => server.connect(&account, &password).await,
                Err(error) => Err(error),
            };
            let mut connection = match opened {
                Ok(connection) => connection,
                Err(error) => return tell(Learned::Failed(error)),
            };
            let result = async {
                if seed {
                    let written_to = match &sent {
                        Some(sent) => connection.written_to(&host, sent, &account).await?,
                        None => BTreeSet::new(),
                    };
                    tell(Learned::WrittenTo(written_to));
                }
                if train {
                    for (name, inbox) in junk
                        .into_iter()
                        .map(|name| (name, false))
                        .chain([(INBOX.to_string(), true)])
                    {
                        let mut scratch = Mailbox {
                            name,
                            ..Mailbox::default()
                        };
                        connection
                            .fetch_newest(&host, &mut scratch, junk::FIRST_TRAINING)
                            .await?;
                        let messages = scratch.messages.into_values().collect();
                        tell(if inbox {
                            Learned::Inbox(messages)
                        } else {
                            Learned::Junk(messages)
                        });
                    }
                }
                Ok::<(), String>(())
            }
            .await;
            connection.close().await;
            tell(match result {
                Ok(()) => Learned::Done,
                Err(error) => Learned::Failed(error),
            });
        });
        self.learning.insert(key, learning);
    }

    async fn learned(&mut self, key: &str, learned: Learned) {
        let Some(account) = self.account(key) else {
            return;
        };
        let Some(data) = self.data.get_mut(key) else {
            return;
        };
        let (junk, inbox, finished) = match learned {
            Learned::WrittenTo(written_to) => {
                data.written_to.extend(written_to);
                data.written_to_seeded = true;
                self.save_data(key);
                self.publish();
                return;
            }
            Learned::Done => {
                self.learning.remove(key);
                self.keep_older(&account);
                return;
            }
            Learned::Failed(error) => {
                self.learning.remove(key);
                self.learning_failed.insert(key.to_string());
                self.set_status(Status::Failed(format!(
                    "{}: the junk filter could not learn from this account's mail ({error}); Zirbe will try again when it next starts",
                    account.address
                )));
                return;
            }
            Learned::Junk(junk) => (junk, Vec::new(), false),
            Learned::Inbox(inbox) => (Vec::new(), inbox, true),
        };
        let blocked = data.blocked.clone();
        let mut filter = (*self.filter).clone();
        self.filter = Arc::new(
            blocking(move || {
                filter.train_first(&account, &blocked, &junk, &inbox, Utc::now());
                filter
            })
            .await,
        );
        self.save_filter();
        if finished && let Some(data) = self.data.get_mut(key) {
            data.junk_trained = true;
        }
        self.save_data(key);
        self.publish();
    }

    async fn sync_folder(&mut self, account: &Account, name: &str) -> Result<(), String> {
        let password = self.server.password(&account.key()).await?;
        let host = account.imap_host.trim().to_string();
        let mut connection = self.server.connect(account, &password).await?;
        let mut data = self.data.remove(&account.key()).unwrap_or_default();
        let result = match data.other_mut(name) {
            Some(mailbox) => connection.sync(&host, mailbox).await.map(|_| ()),
            None => Ok(()),
        };
        owed::apply_locally(&mut data);
        data.restore_transcripts();
        self.data.insert(account.key(), data);
        connection.close().await;
        if result.is_ok() {
            self.follow(&account.key(), &[name.to_string()]);
            self.keep_older(account);
        }
        result
    }

    fn archive_path(&self, account: &str) -> PathBuf {
        archive::path_of(&self.data_path(account))
    }

    fn archive(&mut self, account: &str) -> Result<Arc<Mutex<Archive>>, String> {
        if let Some(archive) = self.archives.get(account) {
            return Ok(Arc::clone(archive));
        }
        let archive = Arc::new(Mutex::new(Archive::open(&self.archive_path(account))?));
        self.archives
            .insert(account.to_string(), Arc::clone(&archive));
        Ok(archive)
    }

    /// Runs work on an account's archive. Trouble is kept for the next sync to
    /// report, and a damaged archive is deleted, so that sync starts a new one.
    fn with_archive<T>(
        &mut self,
        account: &str,
        work: impl FnOnce(&mut Archive) -> rusqlite::Result<T>,
    ) -> Option<T> {
        let trouble = match self.archive(account) {
            Ok(archive) => {
                let done = work(&mut archive.lock().expect("archive lock"));
                match done {
                    Ok(done) => {
                        self.archive_trouble.remove(account);
                        return Some(done);
                    }
                    Err(error) => {
                        if archive::unreadable(&error) {
                            drop(archive);
                            self.archives.remove(account);
                            if let Some(keeping) = self.keeping.remove(account) {
                                keeping.abort();
                            }
                            self.kept.remove(account);
                            archive::delete(&self.archive_path(account));
                        }
                        error.to_string()
                    }
                }
            }
            Err(error) => error,
        };
        self.archive_trouble.insert(account.to_string(), trouble);
        None
    }

    /// Brings the archive up to date with mailboxes just synced, and brings
    /// back the older parts of the conversations they hold.
    fn follow(&mut self, account: &str, synced: &[String]) {
        let Some(data) = self.data.remove(account) else {
            return;
        };
        self.with_archive(account, |archive| {
            archive.keep_only_folders(
                &data
                    .folders
                    .iter()
                    .map(|folder| folder.name.as_str())
                    .chain([INBOX])
                    .collect(),
            )?;
            for mailbox in data.mailboxes() {
                if synced.contains(&mailbox.name)
                    || archive.validity(&mailbox.name)? != Some(mailbox.uid_validity)
                {
                    archive.mirror(mailbox, keeps_older(&data, &mailbox.name))?;
                }
            }
            Ok(())
        });
        self.data.insert(account.to_string(), data);
        self.recall_related(account);
    }

    fn recall_related(&mut self, account: &str) {
        self.recall_from(account, |archive, data| {
            archive.related(
                data.mailboxes()
                    .flat_map(|mailbox| mailbox.messages.values())
                    .chain(&data.unfiled),
            )
        });
    }

    fn recall_from(
        &mut self,
        account: &str,
        find: impl FnOnce(&Archive, &AccountData) -> rusqlite::Result<Vec<Message>>,
    ) -> usize {
        let Some(mut data) = self.data.remove(account) else {
            return 0;
        };
        let found = self.with_archive(account, |archive| {
            let mut current = HashSet::new();
            for mailbox in data.mailboxes() {
                if archive.validity(&mailbox.name)? == Some(mailbox.uid_validity) {
                    current.insert(mailbox.name.clone());
                }
            }
            let mut found = find(archive, &data)?;
            found.retain(|message| current.contains(&message.mailbox));
            Ok(found)
        });
        let mut count = 0;
        for message in found.into_iter().flatten() {
            if let Some(mailbox) = data.mailbox_mut(&message.mailbox.clone())
                && mailbox.recall(message)
            {
                count += 1;
            }
        }
        if count > 0 {
            owed::apply_locally(&mut data);
            data.restore_transcripts();
        }
        self.data.insert(account.to_string(), data);
        count
    }

    fn recall(&mut self, scope: &Scope, wanted: &Recall) -> usize {
        let places: Vec<(String, String)> = match scope {
            Scope::AllInboxes => self
                .accounts
                .iter()
                .map(|account| (account.key(), INBOX.to_string()))
                .collect(),
            Scope::Mailbox { account, name } => vec![(account.clone(), name.clone())],
        };
        let mut total = 0;
        for (account, name) in places {
            total += match wanted {
                Recall::Older => self.recall_from(&account, |archive, data| {
                    match data.mailboxes().find(|mailbox| mailbox.name == name) {
                        Some(mailbox) => archive.older(mailbox, OLDER_PAGE),
                        None => Ok(Vec::new()),
                    }
                }),
                Recall::Matching(text) => {
                    self.forget_earlier_searches(&account);
                    let query = Query::new(text);
                    self.recall_from(&account, |archive, data| {
                        let mut found = Vec::new();
                        for mailbox in data.mailboxes().filter(|mailbox| {
                            mailbox.name == name || data.sent_name() == Some(&mailbox.name)
                        }) {
                            found.extend(archive.matching(mailbox, &query, MATCHES_MOST)?);
                        }
                        Ok(found)
                    })
                }
            };
            self.recall_related(&account);
        }
        total
    }

    fn forget_earlier_searches(&mut self, account: &str) {
        if let Some(data) = self.data.get_mut(account)
            && data
                .mailboxes()
                .map(|mailbox| mailbox.recalled.len())
                .sum::<usize>()
                > RECALLED_MOST
        {
            data.mailboxes_mut().for_each(Mailbox::drop_recalled);
        }
    }

    /// Fills the archive with each folder's older mail and follows what became
    /// of it on the server, on a connection of its own.
    fn keep_older(&mut self, account: &Account) {
        let key = account.key();
        let Some(data) = self.data.get(&key) else {
            return;
        };
        if self.keeping.contains_key(&key) || self.learning.contains_key(&key) {
            return;
        }
        let names: Vec<String> = data
            .mailboxes()
            .filter(|mailbox| mailbox.uid_validity != 0 && keeps_older(data, &mailbox.name))
            .map(|mailbox| mailbox.name.clone())
            .collect();
        if self
            .kept
            .get(&key)
            .is_some_and(|(at, kept)| at.elapsed() < KEEP_EVERY && *kept == names)
        {
            return;
        }
        let Ok(archive) = self.archive(&key) else {
            return;
        };
        self.kept
            .insert(key.clone(), (std::time::Instant::now(), names.clone()));
        let server = Arc::clone(&self.server);
        let own = self.own.clone();
        let account = account.clone();
        let keeping = tokio::spawn(async move {
            let tell = |kept| {
                let _ = own.send(Command::Kept {
                    account: account.key(),
                    kept,
                });
            };
            let opened = match server.password(&account.key()).await {
                Ok(password) => server.connect(&account, &password).await,
                Err(error) => Err(error),
            };
            let mut connection = match opened {
                Ok(connection) => connection,
                Err(error) => return tell(Kept::Done(Err(error))),
            };
            let host = account.imap_host.trim().to_string();
            let mut result = Ok(());
            for name in names {
                let folder = || tell(Kept::Folder(name.clone()));
                result = keep_folder(&mut connection, &host, &archive, &name, folder).await;
                if result.is_err() {
                    break;
                }
            }
            connection.close().await;
            tell(Kept::Done(result));
        });
        self.keeping.insert(key, keeping);
    }

    fn kept(&mut self, account: &str, kept: Kept) {
        let Some(known) = self.account(account) else {
            return;
        };
        let name = match kept {
            Kept::Folder(name) => name,
            Kept::Done(result) => {
                self.keeping.remove(account);
                if let Err(error) = result {
                    self.kept.remove(account);
                    self.set_status(Status::Failed(format!(
                        "{}: older mail could not be fetched ({error}); Zirbe will try again",
                        known.address
                    )));
                }
                return;
            }
        };
        let Some(mut data) = self.data.remove(account) else {
            return;
        };
        let transcripts = &data.transcripts;
        let outside: BTreeSet<u32> = data
            .mailboxes()
            .filter(|mailbox| mailbox.name == name)
            .flat_map(|mailbox| mailbox.found.union(&mailbox.recalled))
            .copied()
            .collect();
        let flags = self.with_archive(account, |archive| {
            archive.transcribe(transcripts)?;
            archive.flags(&name, &outside)
        });
        if let Some(flags) = flags
            && let Some(mailbox) = data.mailbox_mut(&name)
        {
            let mut vanished = std::mem::take(&mut mailbox.recalled);
            for (uid, seen, flagged) in flags {
                if vanished.remove(&uid) {
                    mailbox.recalled.insert(uid);
                }
                if let Some(message) = mailbox.messages.get_mut(&uid) {
                    message.seen = seen;
                    message.flagged = flagged;
                }
            }
            for uid in vanished {
                mailbox.messages.remove(&uid);
            }
            owed::apply_locally(&mut data);
        }
        self.data.insert(account.to_string(), data);
        self.recall_related(account);
        self.publish();
    }

    async fn send(&mut self, draft: Draft, reply: reply::Sender<Result<(), String>>) {
        let Some(account) = self.account(&draft.account) else {
            let _ = reply.send(Err("that account is no longer signed in".into()));
            return;
        };
        let (message, id) = match compose::build(&draft, &account) {
            Ok(built) => built,
            Err(error) => {
                let _ = reply.send(Err(error));
                return;
            }
        };
        let password = match self.server.password(&account.key()).await {
            Ok(password) => password,
            Err(error) => {
                let _ = reply.send(Err(error));
                return;
            }
        };
        let raw = message.formatted();
        let limit = match self.size_limits.get(&account.key()) {
            Some(limit) => Some(*limit),
            None => {
                let limit = self.server.size_limit(&account).await;
                if let Some(limit) = limit {
                    self.size_limits.insert(account.key(), limit);
                }
                limit
            }
        };
        if let Some(limit) = limit
            && raw.len() as u64 > limit
        {
            let _ = reply.send(Err(format!(
                "the message is {} and {} accepts up to {}",
                megabytes(raw.len() as u64),
                account.smtp_host.trim(),
                megabytes(limit)
            )));
            return;
        }
        let envelope = message.envelope();
        let from = envelope.from().map(ToString::to_string);
        let to: Vec<String> = envelope.to().iter().map(ToString::to_string).collect();
        let answers = draft
            .in_reply_to
            .clone()
            .filter(|_| draft.reaction.is_none());
        let waiting = match self
            .server
            .send(&account, &password, from.as_deref(), &to, &raw)
            .await
        {
            Ok(()) => None,
            Err(NotSent::Never(error)) => {
                let _ = reply.send(Err(error));
                return;
            }
            Err(NotSent::Later(error)) => Some(error),
        };
        let sent_name = self
            .data
            .get(&account.key())
            .and_then(|data| data.sent_name())
            .map(str::to_string);
        let local = mime::parse(&Fetched {
            mailbox: sent_name.as_deref().unwrap_or_default(),
            uid: 0,
            seen: true,
            header: &raw,
            body: Body::Whole,
            arrived: Some(Utc::now()),
        })
        .map(|mut local| {
            local.waiting = waiting.is_some();
            local
        });
        if let Some(data) = self.data.get_mut(&account.key()) {
            if draft.in_reply_to.is_none() {
                data.started.insert(id.clone());
            }
            let written_to = draft.to.iter().chain(&draft.cc).chain(&draft.bcc);
            data.written_to
                .extend(written_to.map(|person| person.address.trim().to_lowercase()));
            data.unfiled.extend(local);
            if waiting.is_some() {
                data.owed.sends.push(OwedSend {
                    message_id: id.clone(),
                    raw: STANDARD.encode(&raw),
                    from,
                    to,
                    answers: answers.clone(),
                });
            } else {
                data.unsent.push(UnsentCopy {
                    message_id: id.clone(),
                    raw: STANDARD.encode(&raw),
                    saved: false,
                    sent_at: Utc::now().timestamp(),
                });
            }
        }
        self.save_data(&account.key());
        self.publish();
        let _ = reply.send(Ok(()));
        if let Some(error) = &waiting {
            self.set_status(Status::Failed(format!(
                "{}: the message is waiting to send ({error}); Zirbe will try again",
                account.address
            )));
            self.publish();
        } else {
            let own = self.own.clone();
            let key = account.key();
            tokio::spawn(async move {
                tokio::time::sleep(Duration::from_secs(SENT_GRACE as u64 + 1)).await;
                let _ = own.send(Command::Arrived(key));
            });
            if let Some(target) = &answers
                && let Ok(mut connection) = self.server.connect(&account, &password).await
            {
                if let Some(data) = self.data.get(&account.key()) {
                    mark_answered(&mut connection, account.imap_host.trim(), data, target).await;
                }
                connection.close().await;
            }
        }
        if let Some((mailbox, uid)) = draft.replaces
            && let Ok(mut connection) = self.server.connect(&account, &password).await
        {
            let _ = connection
                .delete(account.imap_host.trim(), &mailbox, &[uid])
                .await;
            connection.close().await;
            if let Some(data) = self.data.get_mut(&account.key())
                && let Some(cached) = data.mailbox_mut(&mailbox)
            {
                cached.messages.remove(&uid);
                cached.listed = None;
            }
            self.save_data(&account.key());
            self.publish();
        }
    }

    async fn change(
        &mut self,
        account: &str,
        keys: Vec<String>,
        ids: Vec<String>,
        change: Change,
        targets: Vec<Target>,
        canceled: Vec<String>,
    ) {
        self.shared
            .canceled
            .lock()
            .expect("canceled lock")
            .retain(|(owner, id)| owner != account || !canceled.contains(id));
        if change.leaves() || change == Change::NotJunk {
            self.shared.unhide(account, &keys);
        }
        let Some(known) = self.account(account) else {
            return;
        };
        let Some(data) = self.data.get_mut(account) else {
            return;
        };
        let destination = match &change {
            Change::Archive => Some(
                actions::role_folder(&data.folders, Role::Archive)
                    .ok_or_else(|| actions::new_folder_name(&data.folders, "Archive")),
            ),
            Change::Trash | Change::Junk => {
                let role = if change == Change::Trash {
                    Role::Trash
                } else {
                    Role::Junk
                };
                match actions::role_folder(&data.folders, role) {
                    Some(name) => Some(Ok(name)),
                    None => {
                        let what = if role == Role::Trash { "Trash" } else { "Junk" };
                        self.set_status(Status::Failed(format!(
                            "{}: this account has no {what} folder",
                            known.address
                        )));
                        self.publish();
                        return;
                    }
                }
            }
            Change::NotJunk => actions::role_folder(&data.folders, Role::Junk)
                .filter(|junk| targets.iter().any(|(name, _)| name == junk))
                .map(|_| Ok(INBOX.to_string())),
            Change::Move(name) => Some(Ok(name.clone())),
            _ => None,
        };
        for id in &canceled {
            match owed::cancel(data, id) {
                Canceled::Kept => self
                    .shared
                    .notice("Your waiting message was not sent and is kept in Drafts".into()),
                Canceled::AlreadySent => self.shared.notice(
                    "Your waiting message had already been sent; its copy is in Sent".into(),
                ),
                Canceled::Dropped => {}
            }
        }
        let class = match &change {
            Change::Junk => Some(Class::Junk),
            Change::NotJunk => Some(Class::Good),
            _ => None,
        };
        let mut trained = false;
        let mut by_mailbox: BTreeMap<String, Vec<u32>> = BTreeMap::new();
        for (name, uid) in &targets {
            let Some(mailbox) = data.mailbox_mut(name) else {
                continue;
            };
            mailbox.listed = None;
            let Some(message) = mailbox.messages.get_mut(uid) else {
                continue;
            };
            let was_unread = !message.seen;
            if let Some(class) = class
                && !message
                    .from
                    .as_ref()
                    .is_some_and(|from| known.owns(&from.address))
            {
                trained |= Arc::make_mut(&mut self.filter).train(
                    &message.junk_key(),
                    &message.junk_tokens,
                    class,
                );
            }
            match &change {
                Change::Flag(on) => message.flagged = *on,
                Change::Read(on) => message.seen = *on,
                Change::NotJunk if destination.is_none() => {}
                _ => {
                    mailbox.messages.remove(uid);
                }
            }
            by_mailbox.entry(name.clone()).or_default().push(*uid);
            let unread_change: i64 = match &change {
                Change::Read(true) if was_unread => -1,
                Change::Read(false) if !was_unread => 1,
                Change::Flag(_) | Change::Read(_) | Change::Pin(_) | Change::Alert(_) => 0,
                Change::NotJunk if destination.is_none() => 0,
                _ if was_unread => -1,
                _ => 0,
            };
            if let Some(folder) = data.folders.iter_mut().find(|folder| &folder.name == name) {
                folder.unread = (folder.unread as i64 + unread_change).max(0) as u32;
            }
        }
        if change.leaves() || (change == Change::NotJunk && destination.is_some()) {
            for id in &ids {
                data.started.remove(id);
            }
        }
        if let Change::Pin(on) = &change {
            for key in keys.clone() {
                if *on {
                    data.pinned.insert(key);
                } else {
                    data.pinned.remove(&key);
                }
            }
        }
        if let Change::Alert(alert) = &change {
            for key in keys {
                if *alert == Alert::Default {
                    data.alerts.remove(&key);
                } else {
                    data.alerts.insert(key, *alert);
                }
            }
        }
        let moved = destination.is_some();
        let action = match (&change, destination) {
            (Change::Flag(on), _) => Some(Action::Flag(*on)),
            (Change::Read(on), _) => Some(Action::Read(*on)),
            (Change::Delete, _) => Some(Action::Delete),
            (_, Some(Ok(to))) => Some(Action::Move { to, create: false }),
            (_, Some(Err(to))) => Some(Action::Move { to, create: true }),
            _ => None,
        };
        let archived = by_mailbox.clone();
        let owed = !data.owed.drafts.is_empty() || (action.is_some() && !by_mailbox.is_empty());
        if let Some(action) = action {
            for (mailbox, uids) in by_mailbox {
                let uid_validity = data
                    .mailbox_mut(&mailbox)
                    .map_or(0, |mailbox| mailbox.uid_validity);
                data.owed.changes.push(OwedChange {
                    mailbox,
                    uid_validity,
                    uids,
                    action: action.clone(),
                    failures: 0,
                });
            }
        }
        self.save_data(account);
        self.with_archive(account, |archive| {
            for (mailbox, uids) in &archived {
                match &change {
                    Change::Flag(on) => archive.flag(mailbox, uids, None, Some(*on))?,
                    Change::Read(on) => archive.flag(mailbox, uids, Some(*on), None)?,
                    Change::Archive
                    | Change::Trash
                    | Change::Junk
                    | Change::Delete
                    | Change::Move(_) => archive.remove(mailbox, uids)?,
                    Change::NotJunk if moved => archive.remove(mailbox, uids)?,
                    Change::NotJunk | Change::Pin(_) | Change::Alert(_) => {}
                }
            }
            Ok(())
        });
        if trained {
            self.save_filter();
        }
        self.publish();
        if !owed {
            return;
        }
        match self.settle_changes(&known).await {
            Ok(true) => self.sync_accounts(vec![known]).await,
            Ok(false) => {}
            Err(error) => {
                self.set_status(Status::Failed(format!("{}: {error}", known.address)));
                self.publish();
            }
        }
    }

    async fn settle_changes(&mut self, account: &Account) -> Result<bool, String> {
        let password = self.server.password(&account.key()).await?;
        let mut connection = self.server.connect(account, &password).await?;
        let mut data = self.data.remove(&account.key()).unwrap_or_default();
        let host = account.imap_host.trim();
        let settled = settle_changes(&mut connection, host, &mut data).await;
        let drafted = settle_drafts(&mut connection, host, &mut data).await;
        connection.close().await;
        self.data.insert(account.key(), data);
        self.save_data(&account.key());
        settled.and_then(|created| drafted.map(|()| created))
    }

    async fn settle_sends(
        &self,
        account: &Account,
        password: &str,
        connection: &mut S::Session,
        data: &mut AccountData,
    ) -> Option<String> {
        let host = account.imap_host.trim();
        let mut trouble = None;
        let mut index = 0;
        while index < data.owed.sends.len() {
            let owed = data.owed.sends[index].clone();
            if self
                .shared
                .canceled
                .lock()
                .expect("canceled lock")
                .contains(&(account.key(), owed.message_id.clone()))
            {
                index += 1;
                continue;
            }
            let raw = STANDARD.decode(&owed.raw).unwrap_or_default();
            match self
                .server
                .send(account, password, owed.from.as_deref(), &owed.to, &raw)
                .await
            {
                Ok(()) => {
                    data.owed.sends.remove(index);
                    for message in &mut data.unfiled {
                        if message.message_id.as_deref() == Some(owed.message_id.as_str()) {
                            message.waiting = false;
                        }
                    }
                    data.unsent.push(UnsentCopy {
                        message_id: owed.message_id.clone(),
                        raw: owed.raw.clone(),
                        saved: false,
                        sent_at: Utc::now().timestamp(),
                    });
                    self.write_data(&account.key(), data);
                    if let Some(target) = &owed.answers {
                        mark_answered(connection, host, data, target).await;
                    }
                }
                Err(NotSent::Later(error)) => {
                    trouble = Some(format!(
                        "a message is still waiting to send ({error}); Zirbe will try again"
                    ));
                    index += 1;
                }
                Err(NotSent::Never(error)) => {
                    trouble = Some(match owed::cancel(data, &owed.message_id) {
                        Canceled::Kept => {
                            format!("a waiting message was refused ({error}) and is kept in Drafts")
                        }
                        _ => format!("a waiting message was refused ({error})"),
                    });
                    self.write_data(&account.key(), data);
                }
            }
        }
        trouble
    }

    async fn empty(&mut self, account: &str, name: &str, keys: &[String], highest: u32) {
        self.shared.unhide(account, keys);
        let (Some(known), Some(data)) = (self.account(account), self.data.get_mut(account)) else {
            self.publish();
            return;
        };
        let unread = data.mailbox_mut(name).map(|mailbox| {
            mailbox.messages.retain(|uid, _| *uid > highest);
            mailbox.found.retain(|uid| *uid > highest);
            mailbox.listed = None;
            mailbox
                .messages
                .values()
                .filter(|message| !message.seen)
                .count() as u32
        });
        if let Some(folder) = data.folders.iter_mut().find(|folder| folder.name == name) {
            folder.unread = unread.unwrap_or(0);
        }
        self.save_data(account);
        self.with_archive(account, |archive| archive.remove_up_to(name, highest));
        self.publish();
        let host = known.imap_host.trim().to_string();
        let result = async {
            let password = self.server.password(account).await?;
            let mut connection = self.server.connect(&known, &password).await?;
            let emptied = connection.empty(&host, name, highest).await;
            connection.close().await;
            emptied
        }
        .await;
        if let Err(error) = result {
            self.set_status(Status::Failed(format!("{}: {error}", known.address)));
            self.sync_accounts(vec![known]).await;
        }
    }

    async fn save_draft(&mut self, draft: Draft) -> Result<(), String> {
        let replaces = draft.replaces.clone();
        let known = self
            .account(&draft.account)
            .ok_or("that account is no longer signed in")?;
        let drafts = self
            .data
            .get(&known.key())
            .and_then(|data| actions::role_folder(&data.folders, Role::Drafts))
            .ok_or("this account has no Drafts folder")?;
        let raw = compose::unsent(&draft, &known)?;
        let password = self.server.password(&known.key()).await?;
        let host = known.imap_host.trim().to_string();
        let mut connection = self.server.connect(&known, &password).await?;
        let saved = async {
            connection
                .append_with(&host, &drafts, &raw, "(\\Draft \\Seen)")
                .await?;
            if let Some((mailbox, uid)) = &replaces {
                connection.delete(&host, mailbox, &[*uid]).await?;
            }
            Ok::<(), String>(())
        }
        .await;
        connection.close().await;
        saved?;
        if let Some((mailbox, uid)) = replaces
            && let Some(data) = self.data.get_mut(&known.key())
            && let Some(cached) = data.mailbox_mut(&mailbox)
        {
            cached.messages.remove(&uid);
            cached.listed = None;
        }
        self.sync_accounts(vec![known]).await;
        Ok(())
    }

    async fn search_server(
        &mut self,
        places: Vec<(String, String)>,
        terms: Vec<String>,
    ) -> Result<usize, String> {
        let mut total = 0;
        for (account, name) in places {
            let Some(known) = self.account(&account) else {
                continue;
            };
            let password = self.server.password(&account).await?;
            let host = known.imap_host.trim().to_string();
            let mut connection = self.server.connect(&known, &password).await?;
            let Some(data) = self.data.get_mut(&account) else {
                connection.close().await;
                continue;
            };
            if data.mailbox_mut(&name).is_none() {
                data.others.insert(
                    name.clone(),
                    Mailbox {
                        name: name.clone(),
                        ..Mailbox::default()
                    },
                );
            }
            let found = match data.mailbox_mut(&name) {
                Some(mailbox) => connection.search_into(&host, mailbox, &terms).await,
                None => Ok(0),
            };
            connection.close().await;
            total += found?;
            self.save_data(&account);
        }
        self.publish();
        Ok(total)
    }

    async fn raw(&self, account: &str, at: &Located) -> Result<Vec<u8>, String> {
        let known = self
            .account(account)
            .ok_or("that account is no longer signed in")?;
        self.data
            .get(&known.key())
            .and_then(|data| {
                data.unsent
                    .iter()
                    .find(|copy| Some(&copy.message_id) == at.message_id.as_ref())
            })
            .and_then(|copy| STANDARD.decode(&copy.raw).ok())
            .ok_or_else(|| "this message is not on the server yet".into())
    }
}
