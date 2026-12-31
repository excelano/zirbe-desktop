// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};

use crate::host::shown_address;
use crate::kinds::Kind;
use crate::warnings::Warning;
use crate::zone::Moment;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Account {
    pub address: String,
    pub name: String,
    pub imap_host: String,
    pub imap_port: u16,
    pub smtp_host: String,
    pub smtp_port: u16,
    #[serde(default)]
    pub label: String,
    #[serde(default)]
    pub colour: Option<u8>,
    #[serde(default)]
    pub aliases: Vec<String>,
}

pub const COLOURS: u8 = 8;

impl Account {
    pub fn key(&self) -> String {
        self.address.trim().to_lowercase()
    }

    pub fn title(&self) -> &str {
        if self.label.trim().is_empty() {
            self.address.trim()
        } else {
            self.label.trim()
        }
    }

    pub fn owns(&self, address: &str) -> bool {
        let address = address.trim();
        std::iter::once(&self.address)
            .chain(&self.aliases)
            .any(|own| own.trim().eq_ignore_ascii_case(address))
    }

    pub fn me(&self) -> Person {
        Person {
            name: (!self.name.trim().is_empty()).then(|| self.name.trim().to_string()),
            address: self.address.trim().to_string(),
            claimed: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Person {
    pub name: Option<String>,
    pub address: String,
    #[serde(skip)]
    pub claimed: Option<String>,
}

impl Person {
    pub fn display(&self) -> String {
        self.name
            .clone()
            .unwrap_or_else(|| shown_address(&self.address))
    }

    pub fn short(&self) -> String {
        match &self.name {
            Some(name) => name.split_whitespace().next().unwrap_or(name).to_string(),
            None => shown_address(&self.address),
        }
    }

    pub fn is(&self, address: &str) -> bool {
        self.address.eq_ignore_ascii_case(address.trim())
    }
}

pub const INBOX: &str = "INBOX";

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Role {
    Inbox,
    Drafts,
    Sent,
    Archive,
    Junk,
    Trash,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct FolderInfo {
    pub name: String,
    pub label: String,
    pub depth: usize,
    pub role: Option<Role>,
    pub selectable: bool,
    pub unread: u32,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    AllInboxes,
    Mailbox {
        account: String,
        name: String,
    },
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Alert {
    #[default]
    Default,
    Always,
    Mute,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Change {
    Archive,
    Trash,
    Junk,
    NotJunk,
    Move(String),
    Delete,
    Flag(bool),
    Read(bool),
    Pin(bool),
    Alert(Alert),
}

impl Change {
    pub fn leaves(&self) -> bool {
        matches!(
            self,
            Change::Archive | Change::Trash | Change::Junk | Change::Move(_) | Change::Delete
        )
    }

    /// Whether it also cancels a message still waiting to be sent.
    pub(crate) fn cancels(&self) -> bool {
        matches!(self, Change::Trash | Change::Junk | Change::Delete)
    }
}

impl Scope {
    pub fn shows(&self, mailbox: &str) -> bool {
        match self {
            Scope::AllInboxes => mailbox.eq_ignore_ascii_case(INBOX),
            Scope::Mailbox { name, .. } if name.eq_ignore_ascii_case(INBOX) => {
                mailbox.eq_ignore_ascii_case(INBOX)
            }
            Scope::Mailbox { name, .. } => mailbox == name,
        }
    }

    pub fn holds(&self, conversation: &Conversation) -> bool {
        match self {
            Scope::AllInboxes => conversation.in_inbox,
            Scope::Mailbox { account, name } => {
                &conversation.account == account
                    && if name.eq_ignore_ascii_case(INBOX) {
                        conversation.in_inbox
                    } else {
                        conversation.copies.iter().any(|copy| &copy.mailbox == name)
                    }
            }
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Message {
    #[serde(default)]
    pub mailbox: String,
    pub uid: u32,
    pub message_id: Option<String>,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub from: Option<Person>,
    pub to: Vec<Person>,
    pub cc: Vec<Person>,
    #[serde(default)]
    pub reply_to: Vec<Person>,
    pub subject: String,
    pub date: DateTime<Utc>,
    pub text: String,
    #[serde(default)]
    pub quoted: bool,
    #[serde(default)]
    pub signature: Option<String>,
    #[serde(default)]
    pub transcript: Option<String>,
    pub attachments: Vec<String>,
    #[serde(default)]
    pub attachment_types: Vec<String>,
    #[serde(default)]
    pub calendar_files: Vec<usize>,
    pub seen: bool,
    pub partial: bool,
    #[serde(default)]
    pub html: bool,
    #[serde(default)]
    pub list: bool,
    #[serde(default)]
    pub designed: bool,
    #[serde(default)]
    pub mailing_list: Option<List>,
    #[serde(default)]
    pub flagged: bool,
    #[serde(default)]
    pub reaction: Option<String>,
    #[serde(default, deserialize_with = "readable_invite")]
    pub invite: Option<Invite>,
    #[serde(default)]
    pub waiting: bool,
    #[serde(default)]
    pub kinds: Vec<Kind>,
    #[serde(default)]
    pub junk_tokens: Vec<String>,
    #[serde(default)]
    pub arrived: Option<DateTime<Utc>>,
    #[serde(default)]
    pub receipt: Option<Receipt>,
    #[serde(skip)]
    pub card: Option<Card>,
    #[serde(skip)]
    pub in_drafts: bool,
    #[serde(skip)]
    pub in_sent: bool,
    #[serde(skip)]
    pub warnings: Vec<Warning>,
    #[serde(skip)]
    pub first_from: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Receipt {
    Authenticated,
    Unauthenticated,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Card {
    pub title: String,
    pub state: CardState,
    pub mine: Option<MyAnswer>,
    pub invited_as: Option<String>,
    pub updated: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CardState {
    Live,
    Replaced,
    Cancelled,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MyAnswer {
    pub answer: String,
    pub address: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Method {
    Request,
    Cancel,
    Reply,
    Counter,
    #[default]
    Publish,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attendee {
    pub address: String,
    pub name: Option<String>,
    pub answer: Option<String>,
    #[serde(skip)]
    pub claimed: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Invite {
    pub method: Method,
    pub uid: String,
    pub recurrence_id: Option<Moment>,
    pub stamp: Option<DateTime<Utc>>,
    pub summary: String,
    pub start: Option<Moment>,
    pub end: Option<Moment>,
    pub location: String,
    pub organizer: Option<Person>,
    pub attendees: Vec<Attendee>,
    pub join: Option<String>,
    pub sequence: u32,
    pub cancelled: bool,
    pub more_events: usize,
    pub ics: String,
}

fn readable_invite<'de, D: serde::Deserializer<'de>>(
    deserializer: D,
) -> Result<Option<Invite>, D::Error> {
    let value = Option::<serde_json::Value>::deserialize(deserializer)?;
    Ok(value.and_then(|value| serde_json::from_value(value).ok()))
}

impl Invite {
    pub fn is_answer(&self) -> bool {
        matches!(self.method, Method::Reply | Method::Counter)
    }

    pub fn answer(&self, from: Option<&str>) -> Option<&Attendee> {
        if !self.is_answer() {
            return None;
        }
        let answering = || {
            self.attendees
                .iter()
                .filter(|attendee| attendee.answer.is_some())
        };
        answering()
            .find(|attendee| {
                from.is_some_and(|from| attendee.address.trim().eq_ignore_ascii_case(from.trim()))
            })
            .or_else(|| answering().next())
    }
}

impl Message {
    pub fn junk_key(&self) -> String {
        crate::junk::message_key(
            self.message_id.as_deref(),
            self.from.as_ref().map(|from| from.address.as_str()),
            self.date,
            &self.subject,
        )
    }

    pub fn in_inbox(&self) -> bool {
        self.mailbox.eq_ignore_ascii_case(INBOX)
    }

    pub fn attachment_type(&self, index: usize) -> &str {
        self.attachment_types.get(index).map_or("", String::as_str)
    }

    pub fn shown_attachments(&self) -> Vec<(usize, &String)> {
        let repeated = if self.invite.is_some() {
            self.calendar_files.as_slice()
        } else {
            &[]
        };
        self.attachments
            .iter()
            .enumerate()
            .filter(|(index, _)| !repeated.contains(index))
            .collect()
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Conversation {
    pub key: String,
    pub account: String,
    pub title: String,
    pub list: Option<List>,
    pub members: Vec<Person>,
    pub messages: Vec<Message>,
    pub starts_with_context: bool,
    pub unread: usize,
    pub in_inbox: bool,
    pub flagged: bool,
    pub pinned: bool,
    pub alert: Alert,
    pub copies: Vec<Copy>,
    pub known: bool,
    pub likely_junk: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct List {
    pub id: String,
    pub name: String,
    pub post: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Copy {
    pub mailbox: String,
    pub uid: u32,
    pub message_id: Option<String>,
    pub sender: Option<String>,
    pub seen: bool,
    pub flagged: bool,
}

impl Copy {
    pub fn of(message: &Message) -> Copy {
        Copy {
            mailbox: message.mailbox.clone(),
            uid: message.uid,
            message_id: message.message_id.clone(),
            sender: message.from.as_ref().map(|from| from.address.clone()),
            seen: message.seen,
            flagged: message.flagged,
        }
    }
}

impl Conversation {
    /// Its messages without the context message a private reply shows above
    /// them, which belongs to the conversation it came from.
    pub fn own_messages(&self) -> &[Message] {
        &self.messages[usize::from(self.starts_with_context).min(self.messages.len())..]
    }

    pub fn last(&self) -> Option<&Message> {
        self.messages.last()
    }

    pub fn latest(&self) -> DateTime<Utc> {
        self.last()
            .map_or(DateTime::<Utc>::MIN_UTC, |message| message.date)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Status {
    Syncing,
    Synced(DateTime<Utc>),
    Failed(String),
    NoAccounts,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Draft {
    pub account: String,
    pub to: Vec<Person>,
    pub cc: Vec<Person>,
    pub bcc: Vec<Person>,
    pub subject: String,
    pub body: String,
    pub in_reply_to: Option<String>,
    pub references: Vec<String>,
    pub attachments: Vec<Outgoing>,
    pub replaces: Option<(String, u32)>,
    pub reaction: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Original {
    pub text: String,
    pub attachments: Vec<Outgoing>,
    pub unsubscribe: Vec<String>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Outgoing {
    pub name: String,
    pub bytes: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arrival {
    pub account: String,
    pub message_id: Option<String>,
    pub sender: String,
    pub address: Option<String>,
    pub subject: String,
    pub text: String,
    pub kinds: Vec<Kind>,
}

#[cfg(test)]
mod tests {
    use super::Person;

    #[test]
    fn short_is_the_whole_address_without_a_name() {
        let person = Person {
            name: None,
            address: "docusign@selfiexmedia.com".into(),
            claimed: None,
        };
        assert_eq!(person.short(), "docusign@selfiexmedia.com");
    }

    #[test]
    fn a_person_without_a_name_shows_its_address_encoded_and_visible() {
        let person = Person {
            name: None,
            address: "j\u{043E}\u{200B}e@\u{0430}pple.com".into(),
            claimed: Some("Apple".into()),
        };
        assert_eq!(person.display(), "j<U+043E><U+200B>e@xn--pple-43d.com");
        assert_eq!(person.short(), "j<U+043E><U+200B>e@xn--pple-43d.com");
    }
}
