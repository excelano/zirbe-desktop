// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::cell::{OnceCell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::sync::OnceLock;

use unicode_normalization::UnicodeNormalization;
use unicode_security::{MixedScript, skeleton};

use crate::brands::{BRANDS, Brand};
use crate::broad::FREE_MAIL;
use crate::host::{
    address_domain, host_of, is_public_suffix, registrable, shown_address, shown_host,
};
use crate::model::{Account, Alert, Conversation, Message, Receipt};
use crate::subject::is_reply;

pub const SHORTEST_EDITED: usize = 5;

pub const FORMAT: &[(u32, u32)] = &[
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
    LookAlike { domain: String, like: String },
    MixedScript { from: String },
    OwnDomain { domain: String },
}

impl Warning {
    pub fn cleared_by_knowing(&self) -> bool {
        !matches!(self, Warning::OwnDomain { .. })
    }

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
            Warning::LookAlike { domain, like } => format!(
                "Writes from {}, which looks like {}.",
                shown_host(domain),
                shown_host(like)
            ),
            Warning::MixedScript { from } => format!(
                "Writes from {}, whose name mixes alphabets.",
                shown_address(from)
            ),
            Warning::OwnDomain { domain } => format!(
                "Writes from your domain, {}, but wasn't sent by anyone signed in to your mail server.",
                shown_host(domain)
            ),
        }
    }
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Targets {
    exact: HashSet<String>,
    by_suffix: HashMap<String, Vec<Target>>,
}

#[derive(Debug, PartialEq, Eq)]
struct Target {
    domain: String,
    label: String,
    long: bool,
    skeleton: String,
    free: bool,
}

impl Targets {
    pub fn new(domains: impl IntoIterator<Item = String>) -> Targets {
        let mut targets = Targets::default();
        for domain in domains {
            let domain = address_domain(&domain);
            if !targets.exact.insert(domain.clone()) {
                continue;
            }
            let shown = unicode(&domain);
            let Some((label, suffix)) = shown.split_once('.') else {
                continue;
            };
            targets
                .by_suffix
                .entry(suffix.to_string())
                .or_default()
                .push(Target {
                    label: label.to_string(),
                    long: label.chars().count() >= SHORTEST_EDITED,
                    skeleton: skeleton(&shown).collect(),
                    free: FREE_MAIL.contains(&domain.as_str()),
                    domain,
                });
        }
        targets
    }
}

impl Targets {
    pub fn look_alike(&self, domain: &str) -> Option<&str> {
        look_alike(domain, self)
    }
}

pub struct Judge<'a> {
    known: &'a dyn Fn(&str) -> bool,
    own: &'a dyn Fn(&str) -> bool,
    mine: &'a dyn Fn(&Message) -> bool,
    written_to: &'a HashSet<String>,
    targets: &'a Targets,
    homes: &'a HashMap<String, Vec<String>>,
    domains: RefCell<HashMap<String, Rc<Domain>>>,
}

struct Domain {
    registrable: String,
    look_alike: Option<String>,
    mixed_script: bool,
}

impl<'a> Judge<'a> {
    pub fn new(
        known: &'a dyn Fn(&str) -> bool,
        own: &'a dyn Fn(&str) -> bool,
        mine: &'a dyn Fn(&Message) -> bool,
        written_to: &'a HashSet<String>,
        targets: &'a Targets,
        homes: &'a HashMap<String, Vec<String>>,
    ) -> Judge<'a> {
        Judge {
            known,
            own,
            mine,
            written_to,
            targets,
            homes,
            domains: RefCell::default(),
        }
    }

    fn domain(&self, address: &str) -> Rc<Domain> {
        let host = host_of(address);
        if let Some(domain) = self.domains.borrow().get(&host) {
            return Rc::clone(domain);
        }
        let registrable = registrable(&host).unwrap_or_else(|| host.clone());
        let domain = Rc::new(Domain {
            look_alike: look_alike(&registrable, self.targets).map(str::to_string),
            mixed_script: mixed_script(&registrable),
            registrable,
        });
        self.domains.borrow_mut().insert(host, Rc::clone(&domain));
        domain
    }
}

pub fn warnings(conversation: &Conversation, judge: &Judge) -> Vec<Vec<Warning>> {
    let answered = OnceCell::new();
    conversation
        .messages
        .iter()
        .map(|message| message_warnings(conversation, message, judge, &answered))
        .collect()
}

fn message_warnings(
    conversation: &Conversation,
    message: &Message,
    judge: &Judge,
    answered: &OnceCell<bool>,
) -> Vec<Warning> {
    let Some(from) = message.from.as_ref().filter(|_| message.reaction.is_none()) else {
        return Vec::new();
    };
    if (judge.mine)(message) {
        return Vec::new();
    }
    let sender = judge.domain(&from.address);
    let domain = &sender.registrable;
    let mut found: Vec<Warning> = judge
        .homes
        .get(&conversation.account)
        .filter(|domains| {
            message.receipt == Some(Receipt::Unauthenticated) && domains.contains(domain)
        })
        .map(|_| Warning::OwnDomain {
            domain: domain.clone(),
        })
        .into_iter()
        .collect();
    if (judge.known)(&from.address) {
        return found;
    }
    let claimed = from
        .claimed
        .as_deref()
        .or(from.name.as_deref())
        .unwrap_or("");
    found.extend(name_faults(claimed, domain, invisible(&from.address)));
    if fake_reply(conversation, message, judge, answered) {
        found.push(Warning::FakeReply);
    }
    if let Some(like) = &sender.look_alike {
        found.push(Warning::LookAlike {
            domain: domain.clone(),
            like: like.clone(),
        });
    }
    if let Some(from) = mixed_script_sender(&from.address, &sender) {
        found.push(Warning::MixedScript { from });
    }
    found
}

pub fn home<'m>(
    account: &Account,
    messages: impl IntoIterator<Item = &'m Message>,
) -> Option<Vec<String>> {
    let signed_in = messages.into_iter().any(|message| {
        message.receipt == Some(Receipt::Authenticated)
            && message
                .from
                .as_ref()
                .is_some_and(|from| account.owns(&from.address))
    });
    if !signed_in {
        return None;
    }
    let mut domains: Vec<String> = std::iter::once(&account.address)
        .chain(&account.aliases)
        .map(|address| {
            let host = host_of(address);
            registrable(&host).unwrap_or(host)
        })
        .filter(|domain| {
            !domain.is_empty() && !FREE_MAIL.contains(&domain.as_str()) && !is_public_suffix(domain)
        })
        .collect();
    domains.sort();
    domains.dedup();
    Some(domains)
}

pub fn sender_warned(messages: &[Message], account: &Account) -> Vec<bool> {
    let targets = Targets::new(
        std::iter::once(&account.address)
            .chain(&account.aliases)
            .cloned()
            .chain(
                BRANDS
                    .iter()
                    .flat_map(|brand| brand.domains.iter().map(|domain| domain.to_string())),
            ),
    );
    let nobody = |_: &str| false;
    let own = |address: &str| account.owns(address);
    let not_mine = |_: &Message| false;
    let written_to = HashSet::new();
    let homes: HashMap<String, Vec<String>> = home(account, messages)
        .map(|domains| (account.key(), domains))
        .into_iter()
        .collect();
    let judge = Judge::new(&nobody, &own, &not_mine, &written_to, &targets, &homes);
    messages
        .iter()
        .map(|message| {
            let alone = Conversation {
                key: String::new(),
                account: account.key(),
                title: message.subject.clone(),
                list: None,
                members: Vec::new(),
                messages: vec![message.clone()],
                starts_with_context: false,
                unread: 0,
                in_inbox: true,
                flagged: false,
                pinned: false,
                alert: Alert::default(),
                copies: Vec::new(),
                known: false,
                likely_junk: false,
            };
            warnings(&alone, &judge)
                .remove(0)
                .iter()
                .any(|warning| *warning != Warning::FakeReply)
        })
        .collect()
}

pub fn name_warnings(name: &str, address: &str) -> Vec<Warning> {
    let host = host_of(address);
    let domain = registrable(&host).unwrap_or(host);
    name_faults(name, &domain, false)
}

fn name_faults(claimed: &str, domain: &str, hidden_address: bool) -> Vec<Warning> {
    let mut found = Vec::new();
    if let Some(brand) = claimed_brand(claimed, domain) {
        found.push(Warning::Brand {
            brand: brand.to_string(),
            domain: domain.to_string(),
        });
    }
    if invisible(claimed) || hidden_address {
        found.push(Warning::Invisible);
    }
    if let Some(other) = addresses_in(claimed)
        .map(address_domain)
        .find(|other| other != domain)
    {
        found.push(Warning::AddressInName { domain: other });
    }
    found
}

pub fn invisible(text: &str) -> bool {
    text.chars().any(is_format)
}

pub fn visible(text: &str) -> String {
    written_out(text, is_format)
}

pub(crate) fn written_out(text: &str, hidden: impl Fn(char) -> bool) -> String {
    text.chars()
        .map(|c| {
            if hidden(c) {
                code_point(c)
            } else {
                c.to_string()
            }
        })
        .collect()
}

pub(crate) fn code_point(c: char) -> String {
    format!("<U+{:04X}>", c as u32)
}

pub fn is_format(c: char) -> bool {
    let code = c as u32;
    FORMAT
        .iter()
        .any(|&(first, last)| (first..=last).contains(&code))
}

fn claimed_brand(claimed: &str, domain: &str) -> Option<&'static str> {
    let claimed = Folded::new(claimed);
    brand_names()
        .iter()
        .filter(|(brand, _, _)| !brand.owns(domain))
        .find(|(_, _, name)| claimed.names(name))
        .map(|(_, name, _)| *name)
}

pub fn brand_names() -> &'static [(&'static Brand, &'static str, Folded)] {
    static NAMES: OnceLock<Vec<(&'static Brand, &'static str, Folded)>> = OnceLock::new();
    NAMES.get_or_init(|| {
        BRANDS
            .iter()
            .flat_map(|brand| {
                brand
                    .names
                    .iter()
                    .map(move |name| (brand, *name, Folded::new(name)))
            })
            .collect()
    })
}

pub struct Folded {
    pub by_shape: String,
    pub by_letter: String,
}

impl Folded {
    pub fn new(text: &str) -> Folded {
        let text: String = text.nfkc().filter(|c| !is_format(*c)).collect();
        let fold = |each: &dyn Fn(&str) -> String| {
            text.split_whitespace()
                .map(each)
                .collect::<Vec<_>>()
                .join(" ")
        };
        Folded {
            by_shape: fold(&|word| skeleton(word).collect::<String>().to_lowercase()),
            by_letter: fold(&|word| {
                skeleton(&word.to_lowercase())
                    .collect::<String>()
                    .to_lowercase()
            }),
        }
    }

    pub fn names(&self, brand_name: &Folded) -> bool {
        holds_word(&self.by_shape, &brand_name.by_shape)
            || holds_word(&self.by_letter, &brand_name.by_letter)
    }
}

fn holds_word(text: &str, word: &str) -> bool {
    let part_of_word = char::is_alphanumeric;
    text.match_indices(word).any(|(at, _)| {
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

fn fake_reply(
    conversation: &Conversation,
    message: &Message,
    judge: &Judge,
    answered: &OnceCell<bool>,
) -> bool {
    if !is_reply(&message.subject) || message.list || message.mailing_list.is_some() {
        return false;
    }
    let to_user = message
        .to
        .iter()
        .chain(&message.cc)
        .any(|person| (judge.own)(&person.address));
    to_user && !*answered.get_or_init(|| answered_before(conversation, judge))
}

fn answered_before(conversation: &Conversation, judge: &Judge) -> bool {
    conversation.messages.iter().any(|held| (judge.mine)(held))
        || conversation.members.iter().any(|member| {
            (judge.known)(&member.address)
                || judge.written_to.contains(&member.address.to_lowercase())
        })
}

fn look_alike<'a>(domain: &str, targets: &'a Targets) -> Option<&'a str> {
    if targets.exact.contains(domain) {
        return None;
    }
    let shown = unicode(domain);
    let (label, suffix) = shown.split_once('.')?;
    let free = FREE_MAIL.contains(&domain);
    let long = label.chars().count() >= SHORTEST_EDITED;
    let shape: String = skeleton(&shown).collect();
    targets
        .by_suffix
        .get(suffix)?
        .iter()
        .filter(|target| !(free && target.free))
        .find(|target| {
            (long && target.long && one_edit(label, &target.label)) || target.skeleton == shape
        })
        .map(|target| target.domain.as_str())
}

fn mixed_script_sender(address: &str, sender: &Domain) -> Option<String> {
    let local = address.rsplit_once('@').map_or("", |(local, _)| local);
    if !local.is_single_script() {
        Some(address.to_string())
    } else if sender.mixed_script {
        Some(sender.registrable.clone())
    } else {
        None
    }
}

pub fn address_draws_warning(address: &str) -> bool {
    let host = host_of(address);
    let domain = registrable(&host).unwrap_or(host);
    let local = address.rsplit_once('@').map_or("", |(local, _)| local);
    invisible(address)
        || !local.is_single_script()
        || mixed_script(&domain)
        || brand_targets().look_alike(&domain).is_some()
}

fn brand_targets() -> &'static Targets {
    static TARGETS: OnceLock<Targets> = OnceLock::new();
    TARGETS.get_or_init(|| {
        Targets::new(
            BRANDS
                .iter()
                .flat_map(|brand| brand.domains.iter().map(|domain| domain.to_string())),
        )
    })
}

pub fn mixed_script(domain: &str) -> bool {
    unicode(domain)
        .split_once('.')
        .is_some_and(|(label, _)| !label.is_single_script())
}

fn unicode(domain: &str) -> String {
    idna::domain_to_unicode(domain).0
}

pub fn one_edit(a: &str, b: &str) -> bool {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    let common = a.iter().zip(&b).take_while(|(x, y)| x == y).count();
    let (a, b) = (&a[common..], &b[common..]);
    let ending = a
        .iter()
        .rev()
        .zip(b.iter().rev())
        .take_while(|(x, y)| x == y)
        .count()
        .min(a.len().min(b.len()));
    let (a, b) = (&a[..a.len() - ending], &b[..b.len() - ending]);
    match (a.len(), b.len()) {
        (1, 1) | (0, 1) | (1, 0) => true,
        (2, 2) => a[0] == b[1] && a[1] == b[0],
        _ => false,
    }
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
        let held = messages.clone();
        let conversation = conversations(&account(), &BTreeSet::new(), &HashSet::new(), messages)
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
        let targets = Targets::new(
            BRANDS
                .iter()
                .flat_map(|brand| brand.domains.iter().map(|domain| domain.to_string()))
                .chain(["example.org", "gmail.com", "mel.org", "bücher.de"].map(String::from)),
        );
        let mine = |message: &Message| message.in_sent;
        let homes: HashMap<String, Vec<String>> = home(&account(), &held)
            .map(|domains| (account().key(), domains))
            .into_iter()
            .collect();
        let judge = Judge::new(&known, &own, &mine, &written_to, &targets, &homes);
        let at = conversation
            .messages
            .iter()
            .position(|held| held.message_id == newest.message_id)
            .unwrap();
        warnings(&conversation, &judge).swap_remove(at)
    }

    fn judge_one(message: Message) -> Vec<Warning> {
        judged(vec![message], &[], &[])
    }

    fn received(mut message: Message, receipt: Receipt) -> Message {
        message.receipt = Some(receipt);
        message
    }

    fn submitted_by_me() -> Message {
        received(message("own", &[], ME, 0), Receipt::Authenticated)
    }

    fn own_domain(domain: &str) -> Warning {
        Warning::OwnDomain {
            domain: domain.into(),
        }
    }

    #[test]
    fn mail_from_the_account_s_domain_received_from_outside_is_warned() {
        let spoof = received(from("Excelano", "it@example.org"), Receipt::Unauthenticated);
        assert_eq!(
            judged(vec![submitted_by_me(), spoof.clone()], &[], &[]),
            [own_domain("example.org")]
        );
        let sub = received(from("IT", "it@mail.example.org"), Receipt::Unauthenticated);
        assert_eq!(
            judged(vec![submitted_by_me(), sub], &[], &[]),
            [own_domain("example.org")]
        );
        let me = received(from("Me", ME), Receipt::Unauthenticated);
        assert_eq!(
            judged(vec![submitted_by_me(), me], &[], &[]),
            [own_domain("example.org")]
        );
    }

    #[test]
    fn the_own_domain_warning_waits_for_the_server_to_show_it_records_sign_ins() {
        let spoof = received(from("Excelano", "it@example.org"), Receipt::Unauthenticated);
        assert!(judge_one(spoof.clone()).is_empty());
        let mut unsigned = submitted_by_me();
        unsigned.receipt = Some(Receipt::Unauthenticated);
        assert!(judged(vec![unsigned, spoof.clone()], &[], &[]).is_empty());
        let other = received(
            message("own", &[], "ana@example.org", 0),
            Receipt::Authenticated,
        );
        assert!(judged(vec![other, spoof], &[], &[]).is_empty());
    }

    #[test]
    fn signed_in_or_unrecorded_mail_from_the_account_s_domain_is_not_warned() {
        let signed_in = received(from("Ana", "ana@example.org"), Receipt::Authenticated);
        assert!(judged(vec![submitted_by_me(), signed_in], &[], &[]).is_empty());
        let unrecorded = from("Ana", "ana@example.org");
        assert!(judged(vec![submitted_by_me(), unrecorded], &[], &[]).is_empty());
        let elsewhere = received(from("Ana", "ana@example.com"), Receipt::Unauthenticated);
        assert!(judged(vec![submitted_by_me(), elsewhere], &[], &[]).is_empty());
    }

    #[test]
    fn knowing_the_sender_does_not_overrule_the_own_domain_warning() {
        let spoof = received(from("DocuSign", "it@example.org"), Receipt::Unauthenticated);
        assert_eq!(
            judged(
                vec![submitted_by_me(), spoof.clone()],
                &["it@example.org"],
                &[]
            ),
            [own_domain("example.org")]
        );
        assert_eq!(
            judged(vec![submitted_by_me(), spoof], &[], &[]),
            [own_domain("example.org"), brand("DocuSign", "example.org")]
        );
    }

    #[test]
    fn knowing_a_sender_clears_every_warning_but_the_own_domain_one() {
        assert!(!own_domain("example.org").cleared_by_knowing());
        assert!(brand("PayPal", "example.org").cleared_by_knowing());
        assert!(Warning::FakeReply.cleared_by_knowing());
    }

    #[test]
    fn the_user_s_own_sent_copy_is_not_warned() {
        let mut sent = received(from("Me", ME), Receipt::Unauthenticated);
        sent.in_sent = true;
        assert!(judged(vec![submitted_by_me(), sent], &[], &[]).is_empty());
    }

    #[test]
    fn a_free_mail_or_public_suffix_domain_is_no_one_s_own() {
        let gmail = Account {
            address: "me@gmail.com".into(),
            aliases: vec!["me@github.io".into(), "me@Mail.Example.org".into()],
            ..Account::default()
        };
        let own = received(
            message("own", &[], "me@gmail.com", 0),
            Receipt::Authenticated,
        );
        assert_eq!(home(&gmail, [&own]), Some(vec!["example.org".to_string()]));
        assert_eq!(
            home(&gmail, [&message("own", &[], "me@gmail.com", 0)]),
            None
        );
    }

    fn brand(brand: &str, domain: &str) -> Warning {
        Warning::Brand {
            brand: brand.into(),
            domain: domain.into(),
        }
    }

    #[test]
    fn a_hidden_character_in_the_domain_does_not_make_it_the_brand_s() {
        let found = judge_one(from("PayPal", "x@pay\u{200B}pal.com"));
        assert!(
            found.contains(&brand("PayPal", "pay\u{200B}pal.com")),
            "{found:?}"
        );
        assert!(found.contains(&Warning::Invisible), "{found:?}");
    }

    #[test]
    fn a_name_is_judged_on_its_own_whoever_sends_it() {
        assert_eq!(
            name_warnings("DocuSign", "docs.signing@gmail.com"),
            [brand("DocuSign", "gmail.com")]
        );
        assert_eq!(
            name_warnings("Ana\u{200B} Lopez", "ana@example.com"),
            [Warning::Invisible]
        );
        assert_eq!(
            name_warnings("notices@glenmoor-pay.example", "mail@quillmoor.example"),
            [Warning::AddressInName {
                domain: "glenmoor-pay.example".into()
            }]
        );
        assert!(name_warnings("Ana Lopez", "a\u{200B}na@example.com").is_empty());
        assert!(name_warnings("Chase Lee", "chase@chase.com").is_empty());
        assert!(name_warnings("Ana Lopez", "ana@example.com").is_empty());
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
    fn a_brand_name_in_look_alike_letters_is_still_the_brand() {
        for name in [
            "P\u{0430}yPal",
            "\u{FF30}\u{FF41}\u{FF59}\u{FF30}\u{FF41}\u{FF4C}",
            "Pay\u{200D}Pal",
            "PAYPAI",
            "PayPaI",
        ] {
            let found = judge_one(from(name, "billing@evil.example"));
            assert!(
                found.contains(&brand("PayPal", "evil.example")),
                "{name}: {found:?}"
            );
        }
        assert!(judge_one(from("Paypal Holdings", "news@paypal.com")).is_empty());
    }

    #[test]
    fn a_brand_name_matches_in_any_case() {
        for (name, named) in [
            ("NETFLIX", "Netflix"),
            ("COINBASE", "Coinbase"),
            ("irs", "IRS"),
            ("PAYPAI", "PayPal"),
            ("AMAZON", "Amazon"),
        ] {
            assert_eq!(
                judge_one(from(name, "billing@evil.example")),
                [brand(named, "evil.example")],
                "{name}"
            );
        }
        assert!(judge_one(from("Paypal Holdings", "news@paypal.com")).is_empty());
        assert!(judge_one(from("Modern Times", "news@evil.example")).is_empty());
    }

    #[test]
    fn a_local_part_in_mixed_alphabets_is_warned() {
        assert_eq!(
            judge_one(from("Joe", "j\u{043E}e@example.com")),
            [mixed_script("j\u{043E}e@example.com")]
        );
        assert!(judge_one(from("Joe", "joe@example.com")).is_empty());
        assert!(judge_one(from("Иван", "\u{0438}\u{0432}\u{0430}\u{043D}@example.com")).is_empty());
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
    fn a_reaction_is_never_warned() {
        let post = from("Sam", "sam@example.com");
        let mut reaction = message("b", &["a"], "sam@example.com", 2);
        reaction.from.as_mut().unwrap().name = Some("DocuSign".into());
        reaction.reaction = Some("👍".into());
        assert!(judged(vec![post, reaction], &[], &[]).is_empty());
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
        mine.in_sent = true;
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
        mine.in_sent = true;
        assert!(judge_one(mine).is_empty());
    }

    #[test]
    fn mail_from_the_users_address_without_a_copy_in_sent_is_judged() {
        assert_eq!(
            judge_one(from("DocuSign", ME)),
            [brand("DocuSign", "example.org")]
        );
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

    fn look_alike(domain: &str, like: &str) -> Warning {
        Warning::LookAlike {
            domain: domain.into(),
            like: like.into(),
        }
    }

    #[test]
    fn a_domain_one_edit_from_a_target_looks_like_it() {
        assert_eq!(
            judge_one(from("Billing", "service@paypa1.com")),
            [look_alike("paypa1.com", "paypal.com")]
        );
        assert_eq!(
            judge_one(from("Billing", "service@mail.paypai.com")),
            [look_alike("paypai.com", "paypal.com")]
        );
        assert_eq!(
            judge_one(from("Billing", "service@papyal.com")),
            [look_alike("papyal.com", "paypal.com")]
        );
        assert_eq!(
            judge_one(from("Billing", "service@paypall.com")),
            [look_alike("paypall.com", "paypal.com")]
        );
        assert_eq!(
            judge_one(from("Ana", "ana@exampl.org")),
            [look_alike("exampl.org", "example.org")]
        );
    }

    #[test]
    fn a_confusable_or_mixed_script_domain_looks_like_its_target() {
        assert_eq!(
            judge_one(from("Billing", "billing@xn--pple-43d.com")),
            [
                look_alike("xn--pple-43d.com", "apple.com"),
                mixed_script("xn--pple-43d.com")
            ]
        );
        assert_eq!(
            judge_one(from("Billing", "billing@rnicrosoft.com")),
            [look_alike("rnicrosoft.com", "microsoft.com")]
        );
    }

    fn mixed_script(domain: &str) -> Warning {
        Warning::MixedScript {
            from: domain.into(),
        }
    }

    #[test]
    fn a_domain_that_mixes_alphabets_unlike_any_target_is_only_mixed_script() {
        assert_eq!(
            judge_one(from("Ana", "ana@xn--ktzen-4ve.com")),
            [mixed_script("xn--ktzen-4ve.com")]
        );
        assert_eq!(
            judge_one(from("Ana", "ana@k\u{0430}tzen.com")),
            [mixed_script("xn--ktzen-4ve.com")]
        );
        assert!(judge_one(from("Anna", "anna@xn--caf-dma.de")).is_empty());
    }

    #[test]
    fn a_confusable_domain_looks_alike_however_short_its_name() {
        assert_eq!(
            judge_one(from("Mel", "mel@rnel.org")),
            [look_alike("rnel.org", "mel.org")]
        );
    }

    #[test]
    fn a_target_written_in_unicode_is_matched_in_either_form() {
        assert!(judge_one(from("Anna", "anna@xn--bcher-kva.de")).is_empty());
        assert!(judge_one(from("Anna", "anna@bücher.de")).is_empty());
        assert_eq!(
            judge_one(from("Anna", "anna@bucher.de")),
            [look_alike("bucher.de", "xn--bcher-kva.de")]
        );
    }

    #[test]
    fn short_names_other_suffixes_and_targets_never_look_alike() {
        assert!(judge_one(from("Shipping", "track@aps.com")).is_empty());
        assert!(judge_one(from("Shipping", "track@ups.com")).is_empty());
        assert!(judge_one(from("Billing", "service@paypal.com")).is_empty());
        assert!(judge_one(from("Billing", "service@paypa1.org")).is_empty());
        assert!(judge_one(from("Ana", "ana@example.org")).is_empty());
    }

    #[test]
    fn a_free_mail_domain_never_looks_like_another() {
        assert!(judge_one(from("Ana", "ana@ymail.com")).is_empty());
        assert_eq!(
            judge_one(from("Ana", "ana@gmai1.com")),
            [look_alike("gmai1.com", "gmail.com")]
        );
    }

    #[test]
    fn targets_name_the_domain_another_looks_like() {
        let targets = Targets::new(["paypal.com".to_string(), "ana@example.org".to_string()]);
        assert_eq!(targets.look_alike("paypa1.com"), Some("paypal.com"));
        assert_eq!(targets.look_alike("exampl.org"), Some("example.org"));
        assert_eq!(targets.look_alike("paypal.com"), None);
        assert_eq!(targets.look_alike("unrelated.com"), None);
    }

    #[test]
    fn a_look_alike_reads_as_a_sentence() {
        assert_eq!(
            look_alike("xn--pple-43d.com", "apple.com").text(),
            "Writes from xn--pple-43d.com, which looks like apple.com."
        );
        assert_eq!(
            mixed_script("xn--ktzen-4ve.com").text(),
            "Writes from xn--ktzen-4ve.com, whose name mixes alphabets."
        );
        assert_eq!(
            mixed_script("j\u{043E}e@example.com").text(),
            "Writes from j<U+043E>e@example.com, whose name mixes alphabets."
        );
    }

    #[test]
    fn visible_spells_out_each_format_character() {
        assert_eq!(visible("A\u{200B}B"), "A<U+200B>B");
        assert_eq!(visible("\u{FEFF}x\u{E0041}"), "<U+FEFF>x<U+E0041>");
    }
}
