// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::collections::HashSet;

use crate::brands::BRANDS;
use crate::host::{registrable, shown_host};
use crate::model::{Conversation, Message};
use crate::subject::is_reply;

const FORMAT: &[(u32, u32)] = &[
    (0x00AD, 0x00AD),
    (0x0600, 0x0605),
    (0x061C, 0x061C),
    (0x06DD, 0x06DD),
    (0x070F, 0x070F),
    (0x180E, 0x180E),
    (0x200B, 0x200F),
    (0x202A, 0x202E),
    (0x2060, 0x2064),
    (0x2066, 0x206F),
    (0xFEFF, 0xFEFF),
    (0xFFF9, 0xFFFB),
    (0x110BD, 0x110BD),
    (0x110CD, 0x110CD),
    (0x1BCA0, 0x1BCA3),
    (0x1D173, 0x1D17A),
    (0xE0001, 0xE0001),
    (0xE0020, 0xE007F),
];

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Warning {
    Brand { brand: String, domain: String },
    Invisible,
    AddressInName { domain: String },
    FakeReply,
}

impl Warning {
    pub fn text(&self) -> String {
        match self {
            Warning::Brand { brand, domain } => format!(
                "Calls itself {brand}, but writes from {}, which is not {brand}'s.",
                shown_host(domain)
            ),
            Warning::Invisible => "Its name or address hides invisible characters.".into(),
            Warning::AddressInName { domain } => format!(
                "Its name holds an address at {}, not the address it writes from.",
                shown_host(domain)
            ),
            Warning::FakeReply => {
                "Looks like a reply, but you never wrote in this conversation.".into()
            }
        }
    }
}

pub struct Judge<'a> {
    pub known: &'a dyn Fn(&str) -> bool,
    pub own: &'a dyn Fn(&str) -> bool,
    pub written_to: &'a HashSet<String>,
}

pub fn warnings(conversation: &Conversation, message: &Message, judge: &Judge) -> Vec<Warning> {
    let Some(from) = &message.from else {
        return Vec::new();
    };
    if (judge.known)(&from.address) || (judge.own)(&from.address) {
        return Vec::new();
    }
    let claimed = from
        .claimed
        .as_deref()
        .or(from.name.as_deref())
        .unwrap_or("");
    let domain = domain_of(&from.address);
    let mut found = Vec::new();
    if let Some(brand) = claimed_brand(claimed, &domain) {
        found.push(Warning::Brand {
            brand: brand.to_string(),
            domain: domain.clone(),
        });
    }
    if invisible(claimed) || invisible(&from.address) {
        found.push(Warning::Invisible);
    }
    if let Some(other) = addresses_in(claimed)
        .map(domain_of)
        .find(|other| *other != domain)
    {
        found.push(Warning::AddressInName { domain: other });
    }
    if fake_reply(conversation, message, judge) {
        found.push(Warning::FakeReply);
    }
    found
}

pub fn invisible(text: &str) -> bool {
    text.chars().any(is_format)
}

pub fn visible(text: &str) -> String {
    text.chars()
        .map(|c| {
            if is_format(c) {
                format!("<U+{:04X}>", c as u32)
            } else {
                c.to_string()
            }
        })
        .collect()
}

fn is_format(c: char) -> bool {
    let code = c as u32;
    FORMAT
        .iter()
        .any(|&(first, last)| (first..=last).contains(&code))
}

fn domain_of(address: &str) -> String {
    let host = address
        .rsplit_once('@')
        .map_or(address, |(_, host)| host)
        .trim()
        .trim_end_matches('.')
        .to_lowercase();
    registrable(&host).unwrap_or(host)
}

fn claimed_brand(claimed: &str, domain: &str) -> Option<&'static str> {
    BRANDS
        .iter()
        .filter(|brand| {
            !brand
                .domains
                .iter()
                .any(|own| domain == *own || domain.ends_with(&format!(".{own}")))
        })
        .flat_map(|brand| brand.names.iter().copied())
        .find(|name| holds_word(claimed, name))
}

fn holds_word(text: &str, word: &str) -> bool {
    let text = text.to_lowercase();
    let word = word.to_lowercase();
    let part_of_word = char::is_alphanumeric;
    text.match_indices(&word).any(|(at, _)| {
        !text[..at].chars().next_back().is_some_and(part_of_word)
            && !text[at + word.len()..]
                .chars()
                .next()
                .is_some_and(part_of_word)
    })
}

fn addresses_in(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| c.is_whitespace() || "<>()[]\"',;:".contains(c))
        .map(|token| token.trim_end_matches(|c: char| !c.is_alphanumeric()))
        .filter(|token| {
            token
                .rsplit_once('@')
                .is_some_and(|(local, host)| !local.is_empty() && host.contains('.'))
        })
}

fn fake_reply(conversation: &Conversation, message: &Message, judge: &Judge) -> bool {
    let to_user = message
        .to
        .iter()
        .chain(&message.cc)
        .any(|person| (judge.own)(&person.address));
    let user_wrote = conversation
        .messages
        .iter()
        .filter_map(|held| held.from.as_ref())
        .any(|from| (judge.own)(&from.address));
    let vouched = conversation.members.iter().any(|member| {
        (judge.known)(&member.address) || judge.written_to.contains(&member.address.to_lowercase())
    });
    let listed = message.list || message.mailing_list.is_some();
    is_reply(&message.subject) && to_user && !user_wrote && !vouched && !listed
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeSet, HashSet};

    use super::*;
    use crate::model::{List, Person};
    use crate::thread::conversations;
    use crate::thread::tests::{ME, account, message};

    fn from(name: &str, address: &str) -> Message {
        let mut message = message("a", &[], address, 1);
        message.from.as_mut().unwrap().name = Some(name.to_string());
        message
    }

    fn judged(messages: Vec<Message>, known: &[&str], written_to: &[&str]) -> Vec<Warning> {
        let newest = messages.last().unwrap().clone();
        let conversation = conversations(&account(), &BTreeSet::new(), messages)
            .into_iter()
            .find(|conversation| {
                conversation
                    .messages
                    .iter()
                    .any(|held| held.message_id == newest.message_id)
            })
            .unwrap();
        let written_to: HashSet<String> = written_to.iter().map(|a| a.to_string()).collect();
        let known = |address: &str| known.contains(&address);
        let own = |address: &str| address == ME;
        let judge = Judge {
            known: &known,
            own: &own,
            written_to: &written_to,
        };
        warnings(&conversation, &newest, &judge)
    }

    fn judge_one(message: Message) -> Vec<Warning> {
        judged(vec![message], &[], &[])
    }

    fn brand(brand: &str, domain: &str) -> Warning {
        Warning::Brand {
            brand: brand.into(),
            domain: domain.into(),
        }
    }

    #[test]
    fn a_brand_writing_from_its_own_domain_raises_nothing() {
        assert!(judge_one(from("Chase", "alerts@alerts.chase.com")).is_empty());
        assert!(judge_one(from("Chase Lee", "chase@chase.com")).is_empty());
    }

    #[test]
    fn a_brand_writing_from_another_domain_is_a_brand_warning() {
        assert_eq!(
            judge_one(from("Chase Lee", "chase@example.com")),
            [brand("Chase", "example.com")]
        );
        assert_eq!(
            judge_one(from("DocuSign", "docs.signing@gmail.com")),
            [brand("DocuSign", "gmail.com")]
        );
        assert_eq!(
            judge_one(from("Office 365 Admin", "admin@example.com")),
            [brand("Office 365", "example.com")]
        );
        assert_eq!(
            judge_one(from("AT&T Billing", "billing@example.com")),
            [brand("AT&T", "example.com")]
        );
    }

    #[test]
    fn a_brand_counts_only_as_a_whole_word() {
        assert!(judge_one(from("Purchase Desk", "desk@example.com")).is_empty());
        assert!(judge_one(from("Upstairs", "up@example.com")).is_empty());
        assert!(judge_one(from("Chat&Talk", "talk@example.com")).is_empty());
        assert_eq!(
            judge_one(from("PayPal&Co", "co@example.com")),
            [brand("PayPal", "example.com")]
        );
    }

    #[test]
    fn the_claimed_name_is_judged_when_the_view_has_replaced_the_name() {
        let mut message = from("chase@example.com", "chase@example.com");
        message.from.as_mut().unwrap().claimed = Some("Chase Bank".into());
        assert_eq!(judge_one(message), [brand("Chase", "example.com")]);
    }

    #[test]
    fn format_characters_in_the_name_or_address_are_invisible() {
        assert_eq!(
            judge_one(from("Ana\u{200B} Lopez", "ana@example.com")),
            [Warning::Invisible]
        );
        assert_eq!(
            judge_one(from("Ana Lopez", "ana\u{202E}@example.com")),
            [Warning::Invisible]
        );
        assert!(invisible("x\u{E0041}"));
        assert!(!invisible("Ana López"));
    }

    #[test]
    fn an_address_at_another_domain_in_the_name_is_flagged() {
        assert_eq!(
            judge_one(from("support@billing.example.net", "x@example.com")),
            [Warning::AddressInName {
                domain: "example.net".into()
            }]
        );
        assert!(judge_one(from("ana@example.com", "ana@example.com")).is_empty());
        assert!(judge_one(from("Ana (ana@mail.example.com)", "ana@example.com")).is_empty());
    }

    fn stranger_reply() -> Message {
        let mut reply = message("b", &["a"], "sam@example.com", 2);
        reply.from.as_mut().unwrap().name = Some("Sam".into());
        reply
    }

    #[test]
    fn a_reply_in_a_conversation_the_user_never_wrote_in_is_a_fake_reply() {
        assert_eq!(judge_one(stranger_reply()), [Warning::FakeReply]);
        let mut subject_only = from("Sam", "sam@example.com");
        subject_only.subject = "RE: Invoice".into();
        assert_eq!(judge_one(subject_only), [Warning::FakeReply]);
    }

    #[test]
    fn a_reply_to_the_senders_own_earlier_message_sent_to_the_user_is_a_fake_reply() {
        let first = message("a", &[], "sam@example.com", 1);
        assert_eq!(
            judged(vec![first, stranger_reply()], &[], &[]),
            [Warning::FakeReply]
        );
    }

    #[test]
    fn a_group_reply_that_does_not_name_the_user_is_not_a_fake_reply() {
        let mut group = stranger_reply();
        group.to = vec![Person {
            name: None,
            address: "parents@example.net".into(),
            claimed: None,
        }];
        assert!(judge_one(group).is_empty());
    }

    #[test]
    fn threading_headers_without_a_reply_subject_are_not_a_fake_reply() {
        let mut forward = stranger_reply();
        forward.subject = "Fwd: Lunch".into();
        assert!(judge_one(forward).is_empty());
        let mut fresh = stranger_reply();
        fresh.subject = "Lunch".into();
        assert!(judge_one(fresh).is_empty());
    }

    #[test]
    fn a_reply_is_not_fake_when_the_user_wrote_in_the_conversation() {
        let mut mine = message("a", &[], ME, 1);
        mine.to = vec![Person {
            name: None,
            address: "sam@example.com".into(),
            claimed: None,
        }];
        assert!(judged(vec![mine, stranger_reply()], &[], &[]).is_empty());
    }

    #[test]
    fn a_reply_is_not_fake_when_a_member_was_written_to_or_is_known() {
        assert!(judged(vec![stranger_reply()], &[], &["sam@example.com"]).is_empty());
        assert!(judged(vec![stranger_reply()], &["sam@example.com"], &[]).is_empty());
    }

    #[test]
    fn list_mail_is_never_a_fake_reply() {
        let mut listed = stranger_reply();
        listed.list = true;
        assert!(judge_one(listed).is_empty());
        let mut posted = stranger_reply();
        posted.mailing_list = Some(List {
            id: "dev.example.com".into(),
            name: "dev".into(),
            post: None,
        });
        assert!(judge_one(posted).is_empty());
    }

    #[test]
    fn punctuation_after_an_address_in_the_name_is_not_part_of_its_domain() {
        assert!(judge_one(from("write service@paypal.com!", "x@paypal.com")).is_empty());
        assert!(judge_one(from("(ana@example.com).", "ana@example.com")).is_empty());
    }

    #[test]
    fn the_users_own_mail_raises_no_warning() {
        let mut mine = from("DocuSign\u{200B} ana@example.net", ME);
        mine.subject = "Re: Lunch".into();
        assert!(judge_one(mine).is_empty());
    }

    #[test]
    fn a_known_sender_raises_no_warning() {
        let message = from("DocuSign", "docs.signing@gmail.com");
        assert!(judged(vec![message], &["docs.signing@gmail.com"], &[]).is_empty());
    }

    #[test]
    fn each_warning_reads_as_a_sentence() {
        assert_eq!(
            brand("DocuSign", "selfiexmedia.com").text(),
            "Calls itself DocuSign, but writes from selfiexmedia.com, which is not DocuSign's."
        );
        assert_eq!(
            Warning::Invisible.text(),
            "Its name or address hides invisible characters."
        );
        assert_eq!(
            Warning::AddressInName {
                domain: "example.net".into()
            }
            .text(),
            "Its name holds an address at example.net, not the address it writes from."
        );
        assert_eq!(
            Warning::FakeReply.text(),
            "Looks like a reply, but you never wrote in this conversation."
        );
    }

    #[test]
    fn visible_spells_out_each_format_character() {
        assert_eq!(visible("A\u{200B}B"), "A<U+200B>B");
        assert_eq!(visible("\u{FEFF}x\u{E0041}"), "<U+FEFF>x<U+E0041>");
    }
}
