// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use chrono::{DateTime, Utc};
use zirbe_store::{
    Account, Arrival, BRANDS, Conversation, Filter, Judge, Message, Person, Recipient, Sites,
    Targets, Warning, address_domain, home, shown_address, warnings,
};

use crate::page::ImagePolicy;
use crate::settings::{ImagesFrom, Settings, matches};

pub struct Trust {
    known: Vec<String>,
    accepted: HashMap<String, String>,
    book: HashMap<String, Option<String>>,
    approved: Vec<String>,
    warned: HashMap<String, Vec<Warning>>,
    targets: Arc<Targets>,
    recipients: HashMap<String, Arc<Recipient>>,
}

impl Trust {
    pub fn new(settings: &Settings, book: &[Person]) -> Trust {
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
            known: settings.known_entries(),
            accepted,
            book: names,
            approved: settings.approved_entries().map(str::to_string).collect(),
            warned: HashMap::new(),
            targets: Arc::default(),
            recipients: HashMap::new(),
        }
    }

    pub fn warnings_for(&self, entry: &str) -> &[Warning] {
        self.warned.get(&key(entry)).map_or(&[], Vec::as_slice)
    }

    pub fn name(&self, address: &str) -> Option<String> {
        let address = key(address);
        self.accepted
            .get(&address)
            .or_else(|| self.book.get(&address)?.as_ref())
            .cloned()
    }

    pub fn knows(&self, address: &str) -> bool {
        matches(&self.known, address) || self.book.contains_key(&key(address))
    }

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

    pub fn targets(&self) -> &Arc<Targets> {
        &self.targets
    }

    fn recipient(&self, account: &str) -> Arc<Recipient> {
        self.recipients
            .get(&key(account))
            .cloned()
            .unwrap_or_default()
    }

    fn build_targets(&self, accounts: &[Account]) -> Targets {
        let own = accounts
            .iter()
            .flat_map(|account| std::iter::once(&account.address).chain(&account.aliases));
        let brands = BRANDS
            .iter()
            .flat_map(|brand| brand.domains.iter().map(|domain| domain.to_string()));
        Targets::new(
            self.known
                .iter()
                .chain(self.book.keys())
                .chain(own)
                .chain(&self.approved)
                .cloned()
                .chain(brands),
        )
    }

    fn shown(&self, address: &str, accounts: &[Account]) -> Option<String> {
        match accounts.iter().find(|account| account.owns(address)) {
            Some(account) => account.me().name,
            None => self.name(address),
        }
    }
}

pub(crate) fn key(address: &str) -> String {
    address.trim().to_lowercase()
}

pub fn vouched(message: &Message, trust: &Trust) -> Option<String> {
    let from = message.from.as_ref()?;
    (trust.knows(&from.address) && message.warnings.is_empty())
        .then(|| address_domain(&from.address))
}

pub fn sites(settings: &Settings, message: Option<&Message>, trust: &Trust) -> Sites {
    Sites {
        approved: settings.approved_entries().map(str::to_string).collect(),
        vouched: message.and_then(|message| vouched(message, trust)),
    }
}

pub fn known_for_images(settings: &Settings, message: &Message, trust: &Trust) -> bool {
    let image_sender = message.warnings.is_empty()
        && message
            .from
            .as_ref()
            .is_some_and(|from| settings.image_sender(&from.address));
    match settings.images {
        ImagesFrom::Never => image_sender,
        ImagesFrom::Always => true,
        ImagesFrom::KnownSenders => image_sender || vouched(message, trust).is_some(),
    }
}

pub fn image_policy(
    settings: &Settings,
    message: &Message,
    trust: &Trust,
    account: &str,
    shown: bool,
) -> ImagePolicy {
    ImagePolicy {
        all: shown || known_for_images(settings, message, trust),
        sites: settings.image_sites.clone(),
        recipient: trust.recipient(account),
    }
}

pub fn by_user(message: &Message, own: impl Fn(&str) -> bool) -> bool {
    message.in_sent && message.from.as_ref().is_some_and(|from| own(&from.address))
}

pub fn judge(
    conversations: &[Conversation],
    trust: &mut Trust,
    accounts: &[Account],
    filter: &Filter,
    written_to_ever: &HashSet<String>,
) -> Vec<Conversation> {
    let own = |address: &str| accounts.iter().any(|account| account.owns(address));
    let mine = |message: &Message| by_user(message, own);
    let drafted = |message: &Message| {
        message.in_drafts && message.from.as_ref().is_some_and(|from| own(&from.address))
    };
    trust.targets = Arc::new(trust.build_targets(accounts));
    trust.recipients = accounts
        .iter()
        .map(|account| {
            let addresses = std::iter::once(&account.address).chain(&account.aliases);
            (
                account.key(),
                Arc::new(Recipient::new(addresses.map(String::as_str))),
            )
        })
        .collect();
    let known = |address: &str| trust.knows(address);
    let written_to = written_to(conversations, &mine);
    let homes: HashMap<String, Vec<String>> = accounts
        .iter()
        .filter_map(|account| {
            let key = account.key();
            let held = conversations
                .iter()
                .filter(|conversation| conversation.account == key)
                .flat_map(|conversation| &conversation.messages);
            home(account, held).map(|domains| (key, domains))
        })
        .collect();
    let judge = Judge::new(&known, &own, &mine, &written_to, trust.targets(), &homes);
    let written = |message: &Message| mine(message) || drafted(message);
    let firsts = firsts(conversations, &written);
    let rename = |person: &mut Person| {
        person.claimed = person.name.take();
        person.name = trust.shown(&person.address, accounts);
    };
    let mut judged = conversations.to_vec();
    for (conversation, raw) in judged.iter_mut().zip(conversations) {
        conversation.members.iter_mut().for_each(rename);
        let warned = warnings(raw, &judge);
        for (message, warnings) in conversation.messages.iter_mut().zip(warned) {
            message.first_from = !written(message)
                && message
                    .from
                    .as_ref()
                    .is_some_and(|from| firsts.get(&key(&from.address)) == Some(&message.date));
            message.warnings = warnings;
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
        let starts = |draft: &Message| {
            raw.own_messages().iter().all(|other| {
                other.date >= draft.date
                    || other.from.as_ref().is_some_and(|from| own(&from.address))
            })
        };
        let vouched = raw.own_messages().iter().any(|message| {
            mine(message)
                || (drafted(message) && starts(message))
                || message
                    .from
                    .as_ref()
                    .is_some_and(|from| known(&from.address))
        });
        conversation.known = vouched
            && conversation
                .own_messages()
                .iter()
                .all(|message| message.warnings.is_empty());
        conversation.likely_junk = !conversation.known
            && !conversation.own_messages().iter().any(&mine)
            && conversation
                .own_messages()
                .iter()
                .rev()
                .find(|message| message.in_inbox())
                .is_some_and(|message| {
                    let acquainted = message
                        .from
                        .as_ref()
                        .map(|from| key(&from.address))
                        .is_some_and(|from| {
                            written_to.contains(&from) || written_to_ever.contains(&from)
                        });
                    !(acquainted && message.warnings.is_empty())
                        && filter.judges_junk(&message.junk_key(), &message.junk_tokens)
                });
    }
    trust.warned = warned_senders(&judged);
    judged
}

fn warned_senders(judged: &[Conversation]) -> HashMap<String, Vec<Warning>> {
    let mut warned: HashMap<String, Vec<Warning>> = HashMap::new();
    for message in judged
        .iter()
        .flat_map(|conversation| &conversation.messages)
        .filter(|message| !message.warnings.is_empty())
    {
        let Some(from) = &message.from else {
            continue;
        };
        for entry in [key(&from.address), address_domain(&from.address)] {
            let union = warned.entry(entry).or_default();
            for warning in &message.warnings {
                if !union.contains(warning) {
                    union.push(warning.clone());
                }
            }
        }
    }
    warned
}

fn written_to(conversations: &[Conversation], mine: &dyn Fn(&Message) -> bool) -> HashSet<String> {
    conversations
        .iter()
        .flat_map(|conversation| &conversation.messages)
        .filter(|message| mine(message))
        .flat_map(|message| message.to.iter().chain(&message.cc))
        .map(|person| key(&person.address))
        .collect()
}

fn firsts(
    conversations: &[Conversation],
    written: &dyn Fn(&Message) -> bool,
) -> HashMap<String, DateTime<Utc>> {
    let mut earliest: HashMap<String, DateTime<Utc>> = HashMap::new();
    for message in conversations
        .iter()
        .flat_map(|conversation| &conversation.messages)
        .filter(|message| !written(message))
    {
        if let Some(from) = &message.from {
            let first = earliest.entry(key(&from.address)).or_insert(message.date);
            *first = (*first).min(message.date);
        }
    }
    earliest
}

pub fn sender_of(arrival: &Arrival, trust: &Trust) -> String {
    match &arrival.address {
        Some(address) => trust
            .name(address)
            .unwrap_or_else(|| shown_address(address)),
        None => arrival.sender.clone(),
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use chrono::{Duration, Utc};
    use zirbe_store::{
        Account, Alert, Arrival, Attendee, Class, Conversation, Invite, Message, Person, Receipt,
        Warning,
    };

    use super::{Filter, Trust, image_policy, judge, sender_of, sites, vouched};
    use crate::settings::{ImagesFrom, Settings};

    fn person(name: Option<&str>, address: &str) -> Person {
        Person {
            name: name.map(str::to_string),
            address: address.into(),
            claimed: None,
        }
    }

    fn message(from: Person, to: Vec<Person>) -> Message {
        Message {
            junk_tokens: Vec::new(),
            receipt: None,
            arrived: None,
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
            signature: None,
            transcript: None,
            attachments: Vec::new(),
            attachment_types: Vec::new(),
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
            in_sent: false,
            warnings: Vec::new(),
            first_from: false,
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
            known: false,
            likely_junk: false,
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
        let mut trust = Trust::new(&Settings::default(), &[]);
        let judged = judge(
            &conversations,
            &mut trust,
            &accounts(),
            &Filter::default(),
            &HashSet::new(),
        );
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
        let mut trust = Trust::new(&settings, &book);
        let judged = judge(
            &[conversation(post)],
            &mut trust,
            &accounts(),
            &Filter::default(),
            &HashSet::new(),
        );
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
        let mut trust = Trust::new(&Settings::default(), &[]);
        let judged = judge(
            &[conversation(post)],
            &mut trust,
            &accounts(),
            &Filter::default(),
            &HashSet::new(),
        );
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
        let mut trust = Trust::new(&Settings::default(), &book);
        let judged = judge(
            &[conversation(post)],
            &mut trust,
            &accounts(),
            &Filter::default(),
            &HashSet::new(),
        );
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
    fn a_notification_shows_an_unknown_address_encoded_and_visible() {
        let trust = Trust::new(&Settings::default(), &[]);
        assert_eq!(
            sender_of(
                &arrival("Apple", "j\u{043E}\u{200B}e@\u{0430}pple.com"),
                &trust
            ),
            "j<U+043E><U+200B>e@xn--pple-43d.com"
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
        settings.favor("example.org").unwrap();
        settings.favorites.push("gmail.com".into());
        let book = [person(None, "ben@example.net")];
        let trust = Trust::new(&settings, &book);
        assert!(trust.knows("Ana@example.com"));
        assert!(trust.knows("cy@example.org"));
        assert!(trust.knows("BEN@example.net"));
        assert!(!trust.knows("anyone@gmail.com"));
        assert!(!trust.knows("dee@example.com"));
    }

    fn reply_from(address: &str, subject: &str, days_ago: i64) -> Message {
        let mut post = message(
            person(Some("Billing"), address),
            vec![person(None, "me@example.com")],
        );
        post.subject = subject.into();
        post.date = Utc::now() - Duration::days(days_ago);
        post
    }

    fn sent(to: &str, subject: &str, days_ago: i64) -> Message {
        let mut post = message(person(None, "me@example.com"), vec![person(None, to)]);
        post.mailbox = "Sent".into();
        post.in_sent = true;
        post.subject = subject.into();
        post.date = Utc::now() - Duration::days(days_ago);
        post
    }

    fn keyed(mut conversation: Conversation, key: &str) -> Conversation {
        conversation.key = key.into();
        conversation
    }

    #[test]
    fn a_fake_reply_is_warned_until_its_sender_is_known() {
        let conversations = [conversation(reply_from(
            "billing@vendor.example",
            "Re: Invoice",
            1,
        ))];
        let mut trust = Trust::new(&Settings::default(), &[]);
        let judged = judge(
            &conversations,
            &mut trust,
            &accounts(),
            &Filter::default(),
            &HashSet::new(),
        );
        assert_eq!(judged[0].messages[0].warnings, vec![Warning::FakeReply]);
        assert!(!judged[0].known);

        let mut settings = Settings::default();
        settings.know("billing@vendor.example").unwrap();
        let mut trust = Trust::new(&settings, &[]);
        let judged = judge(
            &conversations,
            &mut trust,
            &accounts(),
            &Filter::default(),
            &HashSet::new(),
        );
        assert!(judged[0].messages[0].warnings.is_empty());
        assert!(judged[0].known);
    }

    #[test]
    fn a_conversation_the_user_wrote_in_is_known_and_the_sender_is_not() {
        let mut answered = conversation(reply_from("ana@vendor.example", "Re: Quote", 3));
        answered
            .messages
            .push(sent("ana@vendor.example", "Re: Quote", 2));
        let mut next = message(
            person(None, "ana@vendor.example"),
            vec![person(None, "me@example.com")],
        );
        next.subject = "New quote".into();
        let conversations = [answered, keyed(conversation(next), "<b@x>")];
        let mut trust = Trust::new(&Settings::default(), &[]);
        let judged = judge(
            &conversations,
            &mut trust,
            &accounts(),
            &Filter::default(),
            &HashSet::new(),
        );
        assert!(judged[0].known);
        assert!(judged[1].messages[0].warnings.is_empty());
        assert!(!judged[1].known);
    }

    #[test]
    fn someone_the_user_wrote_to_keeps_the_fake_reply_warning_away_and_is_not_known() {
        let conversations = [
            keyed(
                conversation(sent("Ana@Vendor.example", "Hello", 3)),
                "<b@x>",
            ),
            conversation(reply_from("ana@vendor.example", "Re: Invoice", 1)),
        ];
        let mut trust = Trust::new(&Settings::default(), &[]);
        let judged = judge(
            &conversations,
            &mut trust,
            &accounts(),
            &Filter::default(),
            &HashSet::new(),
        );
        assert!(judged[1].messages[0].warnings.is_empty());
        assert!(!judged[1].known);
    }

    #[test]
    fn a_domain_like_one_in_the_address_book_is_warned() {
        let book = [person(Some("Ana Lopez"), "ana@contoso.example")];
        let mut post = reply_from("ana@comtoso.example", "Invoice", 1);
        post.from = Some(person(Some("Ana Lopez"), "ana@comtoso.example"));
        let mut trust = Trust::new(&Settings::default(), &book);
        let judged = judge(
            &[conversation(post)],
            &mut trust,
            &accounts(),
            &Filter::default(),
            &HashSet::new(),
        );
        assert_eq!(
            judged[0].messages[0].warnings,
            vec![Warning::LookAlike {
                domain: "comtoso.example".into(),
                like: "contoso.example".into(),
            }]
        );
    }

    #[test]
    fn mail_from_the_own_domain_received_from_outside_is_warned_though_the_domain_is_known() {
        let mut settings = Settings::default();
        settings.know("example.com").unwrap();
        let mut note = message(person(None, "me@example.com"), vec![person(None, "me@example.com")]);
        note.receipt = Some(Receipt::Authenticated);
        let mut spoof = reply_from("it@example.com", "Verify your password", 0);
        spoof.receipt = Some(Receipt::Unauthenticated);
        let mut elsewhere = keyed(conversation(spoof.clone()), "<elsewhere>");
        elsewhere.account = "other@example.net".into();
        let mut trust = Trust::new(&settings, &[]);
        let judged = judge(
            &[
                keyed(conversation(note), "<note>"),
                keyed(conversation(spoof), "<spoof>"),
                elsewhere,
            ],
            &mut trust,
            &accounts(),
            &Filter::default(),
            &HashSet::new(),
        );
        assert!(judged[0].messages[0].warnings.is_empty());
        assert_eq!(
            judged[1].messages[0].warnings,
            vec![Warning::OwnDomain {
                domain: "example.com".into()
            }]
        );
        assert!(!judged[1].known);
        assert!(judged[2].messages[0].warnings.is_empty());
    }

    #[test]
    fn a_domain_like_an_approved_site_is_warned() {
        let mut settings = Settings::default();
        settings.approve("northwind.example").unwrap();
        let post = reply_from("billing@northwlnd.example", "Invoice", 1);
        let mut trust = Trust::new(&settings, &[]);
        let judged = judge(
            &[conversation(post)],
            &mut trust,
            &accounts(),
            &Filter::default(),
            &HashSet::new(),
        );
        assert_eq!(
            judged[0].messages[0].warnings,
            vec![Warning::LookAlike {
                domain: "northwlnd.example".into(),
                like: "northwind.example".into(),
            }]
        );
        assert_eq!(
            trust.targets().look_alike("northwlnd.example"),
            Some("northwind.example")
        );
    }

    #[test]
    fn a_warning_judges_the_name_the_sender_claims() {
        let mut post = reply_from("docs.signing@gmail.com", "Sign this", 1);
        post.from = Some(person(Some("DocuSign"), "docs.signing@gmail.com"));
        let mut trust = Trust::new(&Settings::default(), &[]);
        let judged = judge(
            &[conversation(post)],
            &mut trust,
            &accounts(),
            &Filter::default(),
            &HashSet::new(),
        );
        assert_eq!(
            judged[0].messages[0].warnings,
            vec![Warning::Brand {
                brand: "DocuSign".into(),
                domain: "gmail.com".into(),
            }]
        );
    }

    #[test]
    fn only_the_earliest_message_from_an_address_is_its_first() {
        let conversations = [
            conversation(reply_from("ana@vendor.example", "Later", 1)),
            keyed(
                conversation(reply_from("ANA@vendor.example", "Earlier", 5)),
                "<b@x>",
            ),
        ];
        let mut trust = Trust::new(&Settings::default(), &[]);
        let judged = judge(
            &conversations,
            &mut trust,
            &accounts(),
            &Filter::default(),
            &HashSet::new(),
        );
        assert!(!judged[0].messages[0].first_from);
        assert!(judged[1].messages[0].first_from);
    }

    #[test]
    fn messages_sharing_the_earliest_date_are_all_first() {
        let earlier = reply_from("ana@vendor.example", "One", 5);
        let mut same = reply_from("ana@vendor.example", "Two", 1);
        same.date = earlier.date;
        let conversations = [conversation(earlier), keyed(conversation(same), "<b@x>")];
        let mut trust = Trust::new(&Settings::default(), &[]);
        let judged = judge(
            &conversations,
            &mut trust,
            &accounts(),
            &Filter::default(),
            &HashSet::new(),
        );
        assert!(judged[0].messages[0].first_from);
        assert!(judged[1].messages[0].first_from);
    }

    #[test]
    fn a_private_reply_to_the_users_post_is_neither_known_nor_a_fake_reply() {
        let mut post = sent("hiking@lists.example", "Trail day", 3);
        post.list = true;
        let mut private = conversation(reply_from("cy@stranger.example", "Re: Trail day", 1));
        private.messages.insert(0, post);
        private.starts_with_context = true;
        let mut trust = Trust::new(&Settings::default(), &[]);
        let judged = judge(
            &[private],
            &mut trust,
            &accounts(),
            &Filter::default(),
            &HashSet::new(),
        );
        assert!(judged[0].messages[1].warnings.is_empty());
        assert!(!judged[0].known);
    }

    #[test]
    fn a_context_message_from_a_known_sender_does_not_vouch() {
        let mut settings = Settings::default();
        settings.know("ana@friends.example").unwrap();
        let mut post = reply_from("ana@friends.example", "Trail day", 3);
        post.list = true;
        let mut private = conversation(reply_from("cy@stranger.example", "Trail day", 1));
        private.messages.insert(0, post);
        private.starts_with_context = true;
        let mut trust = Trust::new(&settings, &[]);
        let judged = judge(
            &[private],
            &mut trust,
            &accounts(),
            &Filter::default(),
            &HashSet::new(),
        );
        assert!(!judged[0].known);
    }

    #[test]
    fn a_conversation_the_user_wrote_in_is_unknown_while_a_message_has_a_warning() {
        let book = [person(Some("Ana Lopez"), "ana@contoso.example")];
        let mut answered = conversation(reply_from("ana@comtoso.example", "Invoice", 3));
        answered
            .messages
            .push(sent("ana@comtoso.example", "Re: Invoice", 2));
        let mut trust = Trust::new(&Settings::default(), &book);
        let judged = judge(
            &[answered],
            &mut trust,
            &accounts(),
            &Filter::default(),
            &HashSet::new(),
        );
        assert!(!judged[0].messages[0].warnings.is_empty());
        assert!(!judged[0].known);
    }

    fn forged_then_replied(in_sent: bool) -> Vec<Conversation> {
        let mut forged = message(
            person(Some("DocuSign"), "me@example.com"),
            vec![person(None, "cy@stranger.example")],
        );
        forged.subject = "Please sign".into();
        forged.in_sent = in_sent;
        vec![
            conversation(forged),
            keyed(
                conversation(reply_from("cy@stranger.example", "Re: Invoice", 1)),
                "<b@x>",
            ),
        ]
    }

    #[test]
    fn mail_from_the_users_address_held_only_in_the_inbox_is_not_the_users() {
        let mut trust = Trust::new(&Settings::default(), &[]);
        let judged = judge(
            &forged_then_replied(false),
            &mut trust,
            &accounts(),
            &Filter::default(),
            &HashSet::new(),
        );
        assert!(!judged[0].known);
        assert_eq!(
            judged[0].messages[0].warnings,
            vec![Warning::Brand {
                brand: "DocuSign".into(),
                domain: "example.com".into(),
            }]
        );
        assert_eq!(judged[1].messages[0].warnings, vec![Warning::FakeReply]);
    }

    #[test]
    fn mail_from_the_users_address_with_a_copy_in_sent_is_the_users() {
        let mut trust = Trust::new(&Settings::default(), &[]);
        let judged = judge(
            &forged_then_replied(true),
            &mut trust,
            &accounts(),
            &Filter::default(),
            &HashSet::new(),
        );
        assert!(judged[0].known);
        assert!(judged[0].messages[0].warnings.is_empty());
        assert!(judged[1].messages[0].warnings.is_empty());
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

    fn signing_and_greeting() -> Vec<Conversation> {
        let mut signing = reply_from("ana@vendor.example", "Sign this", 2);
        signing.from = Some(person(Some("DocuSign"), "ana@vendor.example"));
        let mut greeting = reply_from("ANA@vendor.example", "Hello", 1);
        greeting.from = Some(person(Some("Ana"), "ANA@vendor.example"));
        vec![
            conversation(signing),
            keyed(conversation(greeting), "<b@x>"),
        ]
    }

    #[test]
    fn a_sender_s_warnings_anywhere_are_kept_for_its_address_and_its_domain() {
        let brand = Warning::Brand {
            brand: "DocuSign".into(),
            domain: "vendor.example".into(),
        };
        let mut trust = Trust::new(&Settings::default(), &[]);
        let judged = judge(
            &signing_and_greeting(),
            &mut trust,
            &accounts(),
            &Filter::default(),
            &HashSet::new(),
        );
        assert!(judged[1].messages[0].warnings.is_empty());
        assert_eq!(
            trust.warnings_for("Ana@Vendor.example"),
            std::slice::from_ref(&brand)
        );
        assert_eq!(trust.warnings_for("vendor.example"), [brand]);
        assert!(trust.warnings_for("ben@vendor.example").is_empty());
        assert!(trust.warnings_for("other.example").is_empty());
    }

    #[test]
    fn a_known_sender_has_no_warnings_anywhere() {
        let mut settings = Settings::default();
        settings.know("ana@vendor.example").unwrap();
        let mut trust = Trust::new(&settings, &[]);
        judge(
            &signing_and_greeting(),
            &mut trust,
            &accounts(),
            &Filter::default(),
            &HashSet::new(),
        );
        assert!(trust.warnings_for("ana@vendor.example").is_empty());
        assert!(trust.warnings_for("vendor.example").is_empty());
    }

    #[test]
    fn a_conversation_the_user_only_drafted_is_known_and_its_draft_is_not_the_users() {
        let mut draft = message(
            person(Some("Sam"), "me@example.com"),
            vec![person(None, "ana@vendor.example")],
        );
        draft.mailbox = "Drafts".into();
        draft.in_drafts = true;
        draft.subject = "Lunch".into();
        let conversations = [
            conversation(draft),
            keyed(
                conversation(reply_from("ana@vendor.example", "Re: Invoice", 1)),
                "<b@x>",
            ),
        ];
        let mut trust = Trust::new(&Settings::default(), &[]);
        let judged = judge(
            &conversations,
            &mut trust,
            &accounts(),
            &Filter::default(),
            &HashSet::new(),
        );
        assert!(judged[0].known);
        assert_eq!(judged[1].messages[0].warnings, vec![Warning::FakeReply]);
    }

    #[test]
    fn an_unsent_reply_in_a_stranger_s_conversation_does_not_make_it_known() {
        let mut stranger = conversation(reply_from("cy@stranger.example", "Offer", 2));
        let mut draft = message(
            person(Some("Sam"), "me@example.com"),
            vec![person(None, "cy@stranger.example")],
        );
        draft.mailbox = "Drafts".into();
        draft.in_drafts = true;
        draft.subject = "Re: Offer".into();
        draft.date = Utc::now() - Duration::days(1);
        stranger.messages.push(draft);
        let mut trust = Trust::new(&Settings::default(), &[]);
        let judged = judge(
            &[stranger],
            &mut trust,
            &accounts(),
            &Filter::default(),
            &HashSet::new(),
        );
        assert!(!judged[0].known);
    }

    #[test]
    fn a_draft_is_never_noted_as_a_first_message() {
        let mut draft = message(
            person(Some("Sam"), "me@example.com"),
            vec![person(None, "ana@vendor.example")],
        );
        draft.in_drafts = true;
        let mut trust = Trust::new(&Settings::default(), &[]);
        let judged = judge(
            &[conversation(draft)],
            &mut trust,
            &accounts(),
            &Filter::default(),
            &HashSet::new(),
        );
        assert!(!judged[0].messages[0].first_from);
    }

    #[test]
    fn a_known_senders_own_site_is_vouched_for_while_its_mail_is_clean() {
        let mut settings = Settings::default();
        settings
            .know("orders@shop.example")
            .expect("a narrow entry");
        settings.know("friend@gmail.com").expect("a narrow entry");
        let trust = Trust::new(&settings, &[]);
        let known = message(person(None, "orders@shop.example"), Vec::new());
        assert_eq!(vouched(&known, &trust).as_deref(), Some("shop.example"));
        let warned = Message {
            warnings: vec![Warning::Invisible],
            ..known.clone()
        };
        assert_eq!(vouched(&warned, &trust), None);
        let stranger = message(person(None, "orders@other.example"), Vec::new());
        assert_eq!(vouched(&stranger, &trust), None);
        let free = message(person(None, "friend@gmail.com"), Vec::new());
        assert!(!sites(&settings, Some(&free), &trust).approves("gmail.com"));
        assert!(sites(&settings, Some(&known), &trust).approves("www.shop.example"));
        assert!(!sites(&settings, None, &trust).approves("www.shop.example"));
    }

    fn images(images: ImagesFrom) -> Settings {
        Settings {
            images,
            ..Settings::default()
        }
    }

    fn shows_all(settings: &Settings, conversations: &[Conversation], shown: bool) -> bool {
        let mut trust = Trust::new(settings, &[]);
        let judged = judge(
            conversations,
            &mut trust,
            &accounts(),
            &Filter::default(),
            &HashSet::new(),
        );
        let message = judged[0].messages.first().expect("a message");
        image_policy(settings, message, &trust, "me@example.com", shown).all
    }

    fn from(address: &str) -> Vec<Conversation> {
        vec![conversation(message(
            person(None, address),
            vec![person(None, "me@example.com")],
        ))]
    }

    #[test]
    fn always_loads_every_image_and_never_loads_none() {
        let mail = from("news@shop.example");
        assert!(shows_all(&images(ImagesFrom::Always), &mail, false));
        assert!(!shows_all(&images(ImagesFrom::Never), &mail, false));
    }

    #[test]
    fn show_images_loads_every_image_under_never() {
        assert!(shows_all(
            &images(ImagesFrom::Never),
            &from("news@shop.example"),
            true
        ));
    }

    #[test]
    fn a_known_sender_whose_message_is_warned_is_not_known_for_images() {
        let mut settings = images(ImagesFrom::KnownSenders);
        settings.know("billing@vendor.example").unwrap();
        let clean = from("billing@vendor.example");
        assert!(shows_all(&settings, &clean, false));
        let mut trust = Trust::new(&settings, &[]);
        let judged = judge(
            &clean,
            &mut trust,
            &accounts(),
            &Filter::default(),
            &HashSet::new(),
        );
        let warned = Message {
            warnings: vec![Warning::Invisible],
            ..judged[0].messages[0].clone()
        };
        assert!(!image_policy(&settings, &warned, &trust, "me@example.com", false).all);
    }

    #[test]
    fn an_image_sender_without_a_warning_is_known_for_images() {
        let mut settings = images(ImagesFrom::KnownSenders);
        settings.add_image_sender("shop.example").unwrap();
        assert!(shows_all(&settings, &from("news@shop.example"), false));
        assert!(!shows_all(&settings, &from("news@other.example"), false));
    }

    #[test]
    fn an_image_sender_without_a_warning_is_known_for_images_under_never() {
        let mut settings = images(ImagesFrom::Never);
        settings.add_image_sender("shop.example").unwrap();
        assert!(shows_all(&settings, &from("news@shop.example"), false));
        assert!(!shows_all(&settings, &from("news@other.example"), false));
        let mut trust = Trust::new(&settings, &[]);
        let judged = judge(
            &from("news@shop.example"),
            &mut trust,
            &accounts(),
            &Filter::default(),
            &HashSet::new(),
        );
        let warned = Message {
            warnings: vec![Warning::Invisible],
            ..judged[0].messages[0].clone()
        };
        assert!(!image_policy(&settings, &warned, &trust, "me@example.com", false).all);
    }

    #[test]
    fn a_known_sender_is_not_known_for_images_under_never() {
        let mut settings = images(ImagesFrom::Never);
        settings.know("billing@vendor.example").unwrap();
        assert!(!shows_all(
            &settings,
            &from("billing@vendor.example"),
            false
        ));
    }

    #[test]
    fn an_image_sender_whose_message_is_warned_is_not_known_for_images() {
        let mut settings = images(ImagesFrom::KnownSenders);
        settings.add_image_sender("shop.example").unwrap();
        let mut trust = Trust::new(&settings, &[]);
        let judged = judge(
            &from("news@shop.example"),
            &mut trust,
            &accounts(),
            &Filter::default(),
            &HashSet::new(),
        );
        let warned = Message {
            warnings: vec![Warning::Invisible],
            ..judged[0].messages[0].clone()
        };
        assert!(!image_policy(&settings, &warned, &trust, "me@example.com", false).all);
    }

    #[test]
    fn a_sender_the_user_only_replied_to_is_not_known_for_images() {
        let mut answered = conversation(reply_from("ana@vendor.example", "Re: Quote", 3));
        answered
            .messages
            .push(sent("ana@vendor.example", "Re: Quote", 2));
        let settings = images(ImagesFrom::KnownSenders);
        let mut trust = Trust::new(&settings, &[]);
        let judged = judge(
            &[answered],
            &mut trust,
            &accounts(),
            &Filter::default(),
            &HashSet::new(),
        );
        assert!(judged[0].known);
        let theirs = &judged[0].messages[0];
        assert!(!image_policy(&settings, theirs, &trust, "me@example.com", false).all);
    }

    #[test]
    fn the_policy_names_the_account_s_addresses_and_the_image_sites() {
        let mut settings = images(ImagesFrom::Never);
        settings.add_image_site("cdn.shop.example").unwrap();
        let mut trust = Trust::new(&settings, &[]);
        let judged = judge(
            &from("news@shop.example"),
            &mut trust,
            &accounts(),
            &Filter::default(),
            &HashSet::new(),
        );
        let policy = image_policy(
            &settings,
            &judged[0].messages[0],
            &trust,
            "Me@Example.com",
            false,
        );
        assert_eq!(policy.sites, vec!["shop.example".to_string()]);
        for address in ["me@example.com", "sam@example.net"] {
            let url = format!("https://img.shop.example/open.gif?to={address}");
            assert!(zirbe_store::by_url(&url, &policy.recipient).is_some());
        }
        assert!(
            zirbe_store::by_url(
                "https://img.shop.example/open.gif?to=ana@example.com",
                &policy.recipient
            )
            .is_none()
        );
    }

    fn junk_words() -> Vec<String> {
        vec!["viagra".into(), "cheap".into()]
    }

    fn junk_filter() -> Filter {
        let mut filter = Filter::default();
        for i in 0..20 {
            filter.train(&format!("j{i}"), &junk_words(), Class::Junk);
            filter.train(
                &format!("g{i}"),
                &["meeting".to_string(), "agenda".to_string()],
                Class::Good,
            );
        }
        filter
    }

    fn junky(address: &str, days_ago: i64) -> Message {
        let mut post = reply_from(address, "Cheap offers", days_ago);
        post.junk_tokens = junk_words();
        post
    }

    fn likely_junk(conversations: &[Conversation], settings: &Settings) -> Vec<bool> {
        let mut trust = Trust::new(settings, &[]);
        judge(
            conversations,
            &mut trust,
            &accounts(),
            &junk_filter(),
            &HashSet::new(),
        )
        .iter()
        .map(|conversation| conversation.likely_junk)
        .collect()
    }

    #[test]
    fn a_strangers_junk_scoring_conversation_is_likely_junk() {
        let conversations = [conversation(junky("promo@shop.example", 1))];
        assert_eq!(likely_junk(&conversations, &Settings::default()), [true]);
    }

    #[test]
    fn a_conversation_without_a_ready_filter_is_not_likely_junk() {
        let conversations = [conversation(junky("promo@shop.example", 1))];
        let mut trust = Trust::new(&Settings::default(), &[]);
        let judged = judge(
            &conversations,
            &mut trust,
            &accounts(),
            &Filter::default(),
            &HashSet::new(),
        );
        assert!(!judged[0].likely_junk);
    }

    #[test]
    fn a_known_conversation_is_never_likely_junk() {
        let mut settings = Settings::default();
        settings.know("promo@shop.example").unwrap();
        let conversations = [conversation(junky("promo@shop.example", 1))];
        assert_eq!(likely_junk(&conversations, &settings), [false]);
    }

    #[test]
    fn a_conversation_the_user_wrote_in_is_never_likely_junk() {
        let mut answered = conversation(junky("promo@shop.example", 2));
        answered
            .messages
            .push(sent("someone@else.example", "Re: Cheap offers", 1));
        assert_eq!(likely_junk(&[answered], &Settings::default()), [false]);
    }

    #[test]
    fn a_sender_the_user_wrote_to_is_not_marked_unless_the_message_is_warned() {
        let outgoing = keyed(
            conversation(sent("promo@shop.example", "Question", 5)),
            "<b@x>",
        );
        let plain = conversation(junky("promo@shop.example", 1));
        assert_eq!(
            likely_junk(&[plain, outgoing.clone()], &Settings::default()),
            [false, false]
        );

        let mut warned = junky("promo@shop.example", 1);
        warned.from.as_mut().unwrap().name = Some("DocuSign".into());
        assert_eq!(
            likely_junk(&[conversation(warned), outgoing], &Settings::default()),
            [true, false]
        );
    }

    #[test]
    fn a_sender_written_to_before_the_synced_sent_mail_is_not_marked() {
        let plain = conversation(junky("promo@shop.example", 1));
        let mut trust = Trust::new(&Settings::default(), &[]);
        let ever = HashSet::from(["promo@shop.example".to_string()]);
        let judged = judge(&[plain], &mut trust, &accounts(), &junk_filter(), &ever);
        assert!(!judged[0].likely_junk);
    }

    #[test]
    fn a_forged_known_address_with_a_warning_can_be_marked() {
        let mut settings = Settings::default();
        settings.know("promo@shop.example").unwrap();
        let mut forged = junky("promo@forged.example", 1);
        forged.from.as_mut().unwrap().name = Some("DocuSign".into());
        let mut mixed = conversation(reply_from("promo@shop.example", "Cheap offers", 2));
        mixed.messages.push(forged);
        let mut trust = Trust::new(&settings, &[]);
        let judged = judge(
            &[mixed],
            &mut trust,
            &accounts(),
            &junk_filter(),
            &HashSet::new(),
        );
        assert!(!judged[0].messages[1].warnings.is_empty());
        assert!(!judged[0].known);
        assert!(judged[0].likely_junk);
    }

    #[test]
    fn only_the_newest_inbox_message_from_others_is_judged() {
        let mut clean_later = conversation(junky("promo@shop.example", 3));
        clean_later
            .messages
            .push(reply_from("promo@shop.example", "Cheap offers", 1));
        let mut junk_later = conversation(reply_from("promo@shop.example", "Cheap offers", 3));
        junk_later.messages.push(junky("promo@shop.example", 1));
        let mut archived_later = conversation(junky("promo@shop.example", 3));
        let mut archived = reply_from("promo@shop.example", "Cheap offers", 1);
        archived.mailbox = "Archive".into();
        archived_later.messages.push(archived);
        assert_eq!(
            likely_junk(
                &[
                    clean_later,
                    keyed(junk_later, "<b@x>"),
                    keyed(archived_later, "<c@x>"),
                ],
                &Settings::default()
            ),
            [false, true, true]
        );
    }
}
