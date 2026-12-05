// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::collections::HashMap;

use zirbe_store::{Account, Arrival, Conversation, Person};

use crate::settings::Settings;

pub struct Trust {
    lists: Settings,
    accepted: HashMap<String, String>,
    book: HashMap<String, Option<String>>,
}

impl Trust {
    pub fn new(settings: &Settings, book: &[Person]) -> Trust {
        let lists = Settings {
            known_senders: settings.known_senders.clone(),
            favorites: settings.favorites.clone(),
            ..Settings::default()
        };
        let accepted = settings
            .known_senders
            .iter()
            .filter_map(|known| Some((key(&known.entry), known.name.clone()?)))
            .collect();
        let mut names: HashMap<String, Option<String>> = HashMap::new();
        for person in book {
            let name = names.entry(key(&person.address)).or_default();
            if name.is_none() {
                name.clone_from(&person.name);
            }
        }
        Trust {
            lists,
            accepted,
            book: names,
        }
    }

    pub fn name(&self, address: &str) -> Option<String> {
        let address = key(address);
        self.accepted
            .get(&address)
            .or_else(|| self.book.get(&address)?.as_ref())
            .cloned()
    }

    #[allow(dead_code)]
    pub fn knows(&self, address: &str) -> bool {
        self.lists.is_known_entry(address) || self.book.contains_key(&key(address))
    }

    #[allow(dead_code)]
    pub fn named_elsewhere(&self, name: &str, address: &str) -> Vec<String> {
        let wanted = name.trim().to_lowercase();
        let address = key(address);
        let mut others: Vec<String> = self
            .accepted
            .keys()
            .chain(self.book.keys())
            .filter(|other| **other != address)
            .filter(|other| {
                self.name(other)
                    .is_some_and(|shown| shown.trim().to_lowercase() == wanted)
            })
            .cloned()
            .collect();
        others.sort();
        others.dedup();
        others
    }

    fn shown(&self, address: &str, accounts: &[Account]) -> Option<String> {
        match accounts.iter().find(|account| account.owns(address)) {
            Some(account) => account.me().name,
            None => self.name(address),
        }
    }
}

fn key(address: &str) -> String {
    address.trim().to_lowercase()
}

pub fn judge(
    conversations: &[Conversation],
    trust: &Trust,
    accounts: &[Account],
) -> Vec<Conversation> {
    let rename = |person: &mut Person| {
        person.claimed = person.name.take();
        person.name = trust.shown(&person.address, accounts);
    };
    let mut judged = conversations.to_vec();
    for conversation in &mut judged {
        conversation.members.iter_mut().for_each(rename);
        for message in &mut conversation.messages {
            message
                .from
                .iter_mut()
                .chain(&mut message.to)
                .chain(&mut message.cc)
                .chain(&mut message.reply_to)
                .for_each(rename);
            if let Some(invite) = &mut message.invite {
                invite.organizer.iter_mut().for_each(rename);
                for attendee in &mut invite.attendees {
                    attendee.claimed = attendee.name.take();
                    attendee.name = trust.shown(&attendee.address, accounts);
                }
            }
        }
    }
    judged
}

pub fn sender_of(arrival: &Arrival, trust: &Trust) -> String {
    match &arrival.address {
        Some(address) => trust.name(address).unwrap_or_else(|| address.clone()),
        None => arrival.sender.clone(),
    }
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use zirbe_store::{Account, Alert, Arrival, Attendee, Conversation, Invite, Message, Person};

    use super::{Trust, judge, sender_of};
    use crate::settings::Settings;

    fn person(name: Option<&str>, address: &str) -> Person {
        Person {
            name: name.map(str::to_string),
            address: address.into(),
            claimed: None,
        }
    }

    fn message(from: Person, to: Vec<Person>) -> Message {
        Message {
            mailbox: "INBOX".into(),
            uid: 1,
            message_id: None,
            in_reply_to: None,
            references: Vec::new(),
            from: Some(from),
            to,
            cc: Vec::new(),
            reply_to: Vec::new(),
            subject: "Sign this".into(),
            date: Utc::now(),
            text: String::new(),
            quoted: false,
            transcript: None,
            attachments: Vec::new(),
            calendar_files: Vec::new(),
            seen: false,
            partial: false,
            html: false,
            designed: false,
            list: false,
            mailing_list: None,
            flagged: false,
            reaction: None,
            invite: None,
            waiting: false,
            card: None,
            in_drafts: false,
            kinds: Vec::new(),
        }
    }

    fn conversation(message: Message) -> Conversation {
        let mut members = message.to.clone();
        members.extend(message.from.clone());
        Conversation {
            key: "<a@x>".into(),
            account: "me@example.com".into(),
            title: message.subject.clone(),
            list: None,
            members,
            messages: vec![message],
            starts_with_context: false,
            unread: 1,
            in_inbox: true,
            flagged: false,
            pinned: false,
            alert: Alert::Default,
            copies: Vec::new(),
        }
    }

    fn accounts() -> Vec<Account> {
        vec![Account {
            address: "me@example.com".into(),
            name: "Sam Rivera".into(),
            aliases: vec!["sam@example.net".into()],
            ..Account::default()
        }]
    }

    fn arrival(sender: &str, address: &str) -> Arrival {
        Arrival {
            account: "me@example.com".into(),
            message_id: None,
            sender: sender.into(),
            address: Some(address.into()),
            subject: "Sign this".into(),
            text: String::new(),
            kinds: Vec::new(),
        }
    }

    fn accepting(address: &str, name: &str) -> Settings {
        let mut settings = Settings::default();
        settings.accept_name(address, name);
        settings
    }

    #[test]
    fn an_accepted_name_comes_before_the_address_book() {
        let settings = accepting("ana@example.com", "Ana Lopez");
        let book = [person(Some("Ana L."), "ana@example.com")];
        let trust = Trust::new(&settings, &book);
        assert_eq!(trust.name("Ana@Example.com").as_deref(), Some("Ana Lopez"));
    }

    #[test]
    fn an_address_only_in_the_book_has_the_book_name() {
        let book = [person(Some("Ben Okafor"), "ben@example.com")];
        let trust = Trust::new(&Settings::default(), &book);
        assert_eq!(trust.name("ben@example.com").as_deref(), Some("Ben Okafor"));
    }

    #[test]
    fn an_address_in_neither_has_no_name() {
        let mut settings = Settings::default();
        settings.know("cy@example.com").unwrap();
        let book = [person(None, "dee@example.com")];
        let trust = Trust::new(&settings, &book);
        assert_eq!(trust.name("cy@example.com"), None);
        assert_eq!(trust.name("dee@example.com"), None);
        assert_eq!(trust.name("docs.signing@gmail.com"), None);
    }

    #[test]
    fn judging_drops_the_name_a_sender_claims() {
        let docusign = person(Some("DocuSign"), "docs.signing@gmail.com");
        let conversations = [conversation(message(
            docusign,
            vec![person(Some("Sam"), "me@example.com")],
        ))];
        let trust = Trust::new(&Settings::default(), &[]);
        let judged = judge(&conversations, &trust, &accounts());
        let from = judged[0].messages[0].from.as_ref().unwrap();
        assert_eq!(from.name, None);
        assert_eq!(from.claimed.as_deref(), Some("DocuSign"));
        assert_eq!(from.display(), "docs.signing@gmail.com");
        let member = judged[0]
            .members
            .iter()
            .find(|member| member.is("docs.signing@gmail.com"))
            .unwrap();
        assert_eq!(member.display(), "docs.signing@gmail.com");
    }

    #[test]
    fn judging_names_people_from_the_accepted_name_and_the_book() {
        let settings = accepting("ana@example.com", "Ana Lopez");
        let book = [person(Some("Ben Okafor"), "ben@example.com")];
        let mut post = message(
            person(Some("Ana from Accounts"), "ana@example.com"),
            vec![person(Some("Benny"), "ben@example.com")],
        );
        post.cc = vec![person(Some("Cy"), "cy@example.com")];
        post.reply_to = vec![person(Some("Ana Desk"), "ana@example.com")];
        let trust = Trust::new(&settings, &book);
        let judged = judge(&[conversation(post)], &trust, &accounts());
        let message = &judged[0].messages[0];
        assert_eq!(message.from.as_ref().unwrap().display(), "Ana Lopez");
        assert_eq!(message.to[0].display(), "Ben Okafor");
        assert_eq!(message.to[0].claimed.as_deref(), Some("Benny"));
        assert_eq!(message.cc[0].display(), "cy@example.com");
        assert_eq!(message.reply_to[0].display(), "Ana Lopez");
    }

    #[test]
    fn the_account_keeps_its_own_name() {
        let post = message(
            person(Some("Sammy"), "me@example.com"),
            vec![person(Some("Old Name"), "SAM@example.net")],
        );
        let trust = Trust::new(&Settings::default(), &[]);
        let judged = judge(&[conversation(post)], &trust, &accounts());
        let message = &judged[0].messages[0];
        assert_eq!(message.from.as_ref().unwrap().display(), "Sam Rivera");
        assert_eq!(message.to[0].display(), "Sam Rivera");
    }

    #[test]
    fn judging_renames_an_invitation_organizer_and_attendees() {
        let mut post = message(person(None, "ana@example.com"), Vec::new());
        post.invite = Some(Invite {
            organizer: Some(person(Some("IT Department"), "it@example.org")),
            attendees: vec![
                Attendee {
                    address: "ben@example.com".into(),
                    name: Some("Ben".into()),
                    answer: Some("ACCEPTED".into()),
                    claimed: None,
                },
                Attendee {
                    address: "dee@example.com".into(),
                    name: Some("Dee".into()),
                    answer: None,
                    claimed: None,
                },
            ],
            ..Invite::default()
        });
        let book = [person(Some("Ben Okafor"), "ben@example.com")];
        let trust = Trust::new(&Settings::default(), &book);
        let judged = judge(&[conversation(post)], &trust, &accounts());
        let invite = judged[0].messages[0].invite.as_ref().unwrap();
        let organizer = invite.organizer.as_ref().unwrap();
        assert_eq!(organizer.display(), "it@example.org");
        assert_eq!(organizer.claimed.as_deref(), Some("IT Department"));
        assert_eq!(invite.attendees[0].name.as_deref(), Some("Ben Okafor"));
        assert_eq!(invite.attendees[0].claimed.as_deref(), Some("Ben"));
        assert_eq!(invite.attendees[1].name, None);
        assert_eq!(invite.attendees[1].claimed.as_deref(), Some("Dee"));
    }

    #[test]
    fn a_notification_names_an_unknown_sender_by_its_address() {
        let trust = Trust::new(&Settings::default(), &[]);
        assert_eq!(
            sender_of(&arrival("DocuSign", "docs.signing@gmail.com"), &trust),
            "docs.signing@gmail.com"
        );
    }

    #[test]
    fn a_notification_names_a_known_sender_by_the_accepted_name() {
        let settings = accepting("ana@example.com", "Ana Lopez");
        let trust = Trust::new(&settings, &[]);
        assert_eq!(
            sender_of(&arrival("Ana from Accounts", "ana@example.com"), &trust),
            "Ana Lopez"
        );
    }

    #[test]
    fn a_notification_without_an_address_keeps_the_arrival_sender() {
        let trust = Trust::new(&Settings::default(), &[]);
        let mut nobody = arrival("Someone", "x@example.com");
        nobody.address = None;
        assert_eq!(sender_of(&nobody, &trust), "Someone");
    }

    #[test]
    fn known_senders_favorites_and_the_book_are_known() {
        let mut settings = Settings::default();
        settings.know("ana@example.com").unwrap();
        settings.favor("example.org");
        settings.favor("gmail.com");
        let book = [person(None, "ben@example.net")];
        let trust = Trust::new(&settings, &book);
        assert!(trust.knows("Ana@example.com"));
        assert!(trust.knows("cy@example.org"));
        assert!(trust.knows("BEN@example.net"));
        assert!(!trust.knows("anyone@gmail.com"));
        assert!(!trust.knows("dee@example.com"));
    }

    #[test]
    fn a_name_known_at_other_addresses_lists_them() {
        let mut settings = accepting("prasad@work.example", "Prasad Kondhare");
        settings.accept_name("ana@example.com", "Ana Lopez");
        let book = [
            person(Some("prasad kondhare "), "prasad@home.example"),
            person(Some("Prasad Kondhare"), "PRASAD@work.example"),
        ];
        let trust = Trust::new(&settings, &book);
        assert_eq!(
            trust.named_elsewhere(" Prasad Kondhare", "prasad@new.example"),
            vec!["prasad@home.example", "prasad@work.example"]
        );
        assert_eq!(
            trust.named_elsewhere("Prasad Kondhare", "Prasad@Work.example"),
            vec!["prasad@home.example"]
        );
        assert!(trust.named_elsewhere("Nobody", "x@example.com").is_empty());
    }
}
