// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use crate::model::{Account, Change, Conversation, FolderInfo, INBOX, Message, Role, Scope};

/// The copies a change touches, or `None` when it has nothing to do. A
/// conversation the user started is listed in the inbox before anyone answers,
/// with no copy there: Trash and Move take its Sent copies, Archive and Junk
/// only take it off the list. One still waiting to be sent stays, unless the
/// change cancels it.
pub(crate) fn touched(
    conversation: &Conversation,
    scope: &Scope,
    change: &Change,
    account: &Account,
    folders: &[FolderInfo],
) -> Option<Vec<(String, u32)>> {
    let chosen = targets(conversation, scope, change, account);
    if !chosen.is_empty() || matches!(change, Change::Pin(_) | Change::Alert(_)) {
        return Some(chosen);
    }
    let applies = if waiting(conversation).next().is_some() {
        change.cancels()
    } else {
        change.leaves() && scope.shows(INBOX) && conversation.in_inbox
    };
    if !applies {
        return None;
    }
    if !matches!(change, Change::Trash | Change::Move(_)) {
        return Some(Vec::new());
    }
    let sent = role_folder(folders, Role::Sent);
    Some(
        conversation
            .copies
            .iter()
            .filter(|copy| copy.uid != 0 && Some(&copy.mailbox) == sent.as_ref())
            .map(|copy| (copy.mailbox.clone(), copy.uid))
            .collect(),
    )
}

pub(crate) fn waiting(conversation: &Conversation) -> impl Iterator<Item = &Message> {
    conversation
        .own_messages()
        .iter()
        .filter(|message| message.waiting)
}

fn targets(
    conversation: &Conversation,
    scope: &Scope,
    change: &Change,
    account: &Account,
) -> Vec<(String, u32)> {
    let on_server = conversation
        .copies
        .iter()
        .filter(|copy| copy.uid != 0 && !copy.mailbox.is_empty());
    let chosen: Vec<_> = match change {
        Change::Archive
        | Change::Trash
        | Change::Junk
        | Change::NotJunk
        | Change::Move(_)
        | Change::Delete => on_server
            .filter(|copy| scope.shows(&copy.mailbox))
            .collect(),
        Change::Flag(true) => {
            let all: Vec<_> = on_server.collect();
            let latest = all.iter().rev().find(|copy| scope.shows(&copy.mailbox));
            latest.or(all.last()).copied().into_iter().collect()
        }
        Change::Flag(false) => on_server.filter(|copy| copy.flagged).collect(),
        Change::Read(true) => on_server.filter(|copy| !copy.seen).collect(),
        Change::Read(false) => {
            let newest = conversation
                .own_messages()
                .iter()
                .filter(|message| message.reaction.is_none())
                .filter(|message| {
                    message
                        .from
                        .as_ref()
                        .is_some_and(|from| !account.owns(&from.address))
                })
                .max_by_key(|message| message.date);
            on_server
                .filter(|copy| {
                    newest.is_some_and(|message| match &message.message_id {
                        Some(id) => copy.message_id.as_ref() == Some(id),
                        None => copy.mailbox == message.mailbox && copy.uid == message.uid,
                    })
                })
                .collect()
        }
        Change::Pin(_) | Change::Alert(_) => Vec::new(),
    };
    chosen
        .into_iter()
        .map(|copy| (copy.mailbox.clone(), copy.uid))
        .collect()
}

pub(crate) fn role_folder(folders: &[FolderInfo], role: Role) -> Option<String> {
    folders
        .iter()
        .find(|folder| folder.role == Some(role) && folder.selectable)
        .map(|folder| folder.name.clone())
}

pub(crate) fn new_folder_name(folders: &[FolderInfo], leaf: &str) -> String {
    let nested = folders.iter().any(|folder| {
        folder.name.len() > INBOX.len() + 1
            && folder
                .name
                .get(..INBOX.len())
                .is_some_and(|start| start.eq_ignore_ascii_case(INBOX))
            && folder.name[INBOX.len()..].starts_with('.')
    });
    if nested {
        format!("{INBOX}.{leaf}")
    } else {
        leaf.to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Account, Person};
    use crate::thread::tests::message;

    fn conversation(messages: Vec<crate::model::Message>) -> Conversation {
        Conversation {
            key: "k".into(),
            account: "me@example.org".into(),
            title: "Lunch".into(),
            list: None,
            members: Vec::new(),
            unread: 0,
            in_inbox: true,
            flagged: false,
            pinned: false,
            alert: crate::model::Alert::Default,
            known: false,
            likely_junk: false,
            copies: messages.iter().map(crate::model::Copy::of).collect(),
            messages,
            starts_with_context: false,
        }
    }

    #[test]
    fn moves_only_the_messages_in_the_folder_being_viewed() {
        let inbox = message("a", &[], "ana@example.com", 1);
        let mut sent = message("b", &["a"], "me@example.org", 2);
        sent.mailbox = "INBOX.Sent".into();
        let thread = conversation(vec![inbox, sent]);
        assert_eq!(
            targets(&thread, &Scope::AllInboxes, &Change::Archive, &me()),
            [("INBOX".to_string(), 1)]
        );
        let sent_view = Scope::Mailbox {
            account: "me@example.org".into(),
            name: "INBOX.Sent".into(),
        };
        assert_eq!(
            targets(&thread, &sent_view, &Change::Trash, &me()),
            [("INBOX.Sent".to_string(), 2)]
        );
    }

    fn me() -> Account {
        Account {
            address: "me@example.org".into(),
            aliases: vec!["hello@example.org".into()],
            ..Account::default()
        }
    }

    #[test]
    fn marks_unread_the_latest_message_someone_else_sent() {
        let first = message("a", &[], "ana@example.com", 1);
        let second = message("b", &["a"], "ben@example.com", 2);
        let mut mine = message("c", &["a", "b"], "me@example.org", 3);
        mine.from = Some(Person {
            name: None,
            address: "Me@Example.org".into(),
            claimed: None,
        });
        let thread = conversation(vec![first, second, mine]);
        assert_eq!(
            targets(&thread, &Scope::AllInboxes, &Change::Read(false), &me()),
            [("INBOX".to_string(), 2)]
        );
    }

    #[test]
    fn marks_unread_by_date_not_by_folder() {
        let mut archived = message("a", &[], "ana@example.com", 1);
        archived.mailbox = "Archive".into();
        archived.uid = 7;
        let newer = message("b", &["a"], "ben@example.com", 2);
        let thread = conversation(vec![newer, archived]);
        assert_eq!(
            targets(&thread, &Scope::AllInboxes, &Change::Read(false), &me()),
            [("INBOX".to_string(), 2)]
        );
    }

    #[test]
    fn marks_unread_past_the_users_alias() {
        let theirs = message("a", &[], "ana@example.com", 1);
        let mut alias = message("b", &["a"], "hello@example.org", 2);
        alias.mailbox = "INBOX.Sent".into();
        let thread = conversation(vec![theirs, alias]);
        assert_eq!(
            targets(&thread, &Scope::AllInboxes, &Change::Read(false), &me()),
            [("INBOX".to_string(), 1)]
        );
    }

    #[test]
    fn a_folder_named_in_a_wide_alphabet_does_not_stop_choosing_the_archive_name() {
        let folder = |name: &str| FolderInfo {
            name: name.into(),
            label: name.into(),
            depth: 0,
            role: None,
            selectable: true,
            unread: 0,
        };
        assert_eq!(
            new_folder_name(&[folder("INBOX"), folder("Входящие")], "Archive"),
            "Archive"
        );
        assert_eq!(
            new_folder_name(&[folder("INBOé.x"), folder("inbox.Входящие")], "Archive"),
            "INBOX.Archive"
        );
    }

    #[test]
    fn creates_archive_beside_the_other_folders() {
        let folder = |name: &str| FolderInfo {
            name: name.into(),
            label: name.into(),
            depth: 0,
            role: None,
            selectable: true,
            unread: 0,
        };
        assert_eq!(
            new_folder_name(&[folder("INBOX"), folder("INBOX.Sent")], "Archive"),
            "INBOX.Archive"
        );
        assert_eq!(
            new_folder_name(&[folder("INBOX"), folder("Sent")], "Archive"),
            "Archive"
        );
    }
}
