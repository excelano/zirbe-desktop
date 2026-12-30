// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Serialize};

use crate::cache::AccountData;
use crate::model::Message;

pub(crate) const GIVE_UP_AFTER: u32 = 5;

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub(crate) struct Owed {
    pub changes: Vec<OwedChange>,
    pub sends: Vec<OwedSend>,
    #[serde(default)]
    pub drafts: Vec<OwedDraft>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct OwedChange {
    pub mailbox: String,
    pub uid_validity: u32,
    pub uids: Vec<u32>,
    pub action: Action,
    #[serde(default)]
    pub failures: u32,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) enum Action {
    Flag(bool),
    Read(bool),
    Delete,
    Move { to: String, create: bool },
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct OwedSend {
    pub message_id: String,
    pub raw: String,
    pub from: Option<String>,
    pub to: Vec<String>,
    pub answers: Option<String>,
}

/// A canceled or refused message the Drafts folder has not taken yet.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct OwedDraft {
    pub message_id: String,
    pub raw: String,
}

pub(crate) enum Canceled {
    Kept,
    Dropped,
    AlreadySent,
}

pub(crate) enum NotSent {
    Later(String),
    Never(String),
}

/// Takes a waiting message off the queue and owes it to Drafts; a reaction is
/// dropped.
pub(crate) fn cancel(data: &mut AccountData, message_id: &str) -> Canceled {
    let Some(at) = data
        .owed
        .sends
        .iter()
        .position(|send| send.message_id == message_id)
    else {
        return if data.holds(message_id) {
            Canceled::AlreadySent
        } else {
            Canceled::Dropped
        };
    };
    let send = data.owed.sends.remove(at);
    let local = data
        .unfiled
        .iter()
        .position(|message| message.message_id.as_deref() == Some(message_id))
        .map(|at| data.unfiled.remove(at));
    if local
        .as_ref()
        .is_some_and(|message| message.reaction.is_some())
    {
        return Canceled::Dropped;
    }
    let raw = STANDARD.decode(&send.raw).unwrap_or_default();
    let raw = match &local {
        Some(message) => with_bcc(message, &send.to, raw),
        None => raw,
    };
    data.owed.drafts.push(OwedDraft {
        message_id: send.message_id,
        raw: STANDARD.encode(raw),
    });
    Canceled::Kept
}

/// The Bcc header a message loses when it is built to be sent, put back from
/// the recipients its To and Cc do not name.
fn with_bcc(message: &Message, recipients: &[String], raw: Vec<u8>) -> Vec<u8> {
    let blind: Vec<&str> = recipients
        .iter()
        .filter(|address| {
            !message
                .to
                .iter()
                .chain(&message.cc)
                .any(|person| person.address.eq_ignore_ascii_case(address))
        })
        .map(String::as_str)
        .collect();
    if blind.is_empty() {
        return raw;
    }
    let mut whole = format!("Bcc: {}\r\n", blind.join(",\r\n ")).into_bytes();
    whole.extend(raw);
    whole
}

pub(crate) fn apply_locally(data: &mut AccountData) {
    let changes = data.owed.changes.clone();
    for change in changes {
        let Some(mailbox) = data.mailbox_mut(&change.mailbox) else {
            continue;
        };
        if mailbox.uid_validity != change.uid_validity {
            continue;
        }
        for uid in &change.uids {
            match &change.action {
                Action::Flag(on) => {
                    if let Some(message) = mailbox.messages.get_mut(uid) {
                        message.flagged = *on;
                    }
                }
                Action::Read(on) => {
                    if let Some(message) = mailbox.messages.get_mut(uid) {
                        message.seen = *on;
                    }
                }
                Action::Delete | Action::Move { .. } => {
                    mailbox.messages.remove(uid);
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{Action, OwedChange, apply_locally};
    use crate::cache::AccountData;

    #[test]
    fn an_owed_move_keeps_its_messages_out_of_a_fresh_listing() {
        let mut data: AccountData = serde_json::from_str(
            r#"{"inbox":{"name":"INBOX","uid_validity":3,"messages":{"7":{"uid":7,"message_id":"<a@x>","in_reply_to":null,"references":[],"from":null,"to":[],"cc":[],"subject":"Hi","date":"2026-11-09T12:00:00Z","text":"","attachments":[],"seen":false,"partial":false},"8":{"uid":8,"message_id":"<b@x>","in_reply_to":null,"references":[],"from":null,"to":[],"cc":[],"subject":"Hi","date":"2026-11-09T12:00:00Z","text":"","attachments":[],"seen":false,"partial":false}}}}"#,
        )
        .expect("account data");
        let owe = |uid_validity, action| OwedChange {
            mailbox: "INBOX".into(),
            uid_validity,
            uids: vec![7],
            action,
            failures: 0,
        };
        data.owed.changes.push(owe(
            3,
            Action::Move {
                to: "Trash".into(),
                create: false,
            },
        ));
        data.owed.changes.push(owe(2, Action::Read(true)));
        apply_locally(&mut data);
        assert!(!data.inbox.messages.contains_key(&7));
        assert!(!data.inbox.messages[&8].seen);
    }
}
