// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::cell::RefCell;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::Path;

use chrono::{DateTime, Utc};
use html5ever::tendril::StrTendril;
use html5ever::tokenizer::states::RawKind;
use html5ever::tokenizer::{
    BufferQueue, CharacterTokens, StartTag, TagToken, Token, TokenSink, TokenSinkResult, Tokenizer,
    TokenizerOpts,
};
use mail_parser::MessageParser;
use url::Url;
use zirbe_store::{
    Account, BRANDS, Conversation, Judge, Link, LinkWarning, Message, Recipient, Sites, Targets,
    Warning, address_domain, by_url, declared, home, is_tracker_host, registrable, shown_host,
};

const USAGE: &str =
    "usage: signals --me <address> --inbox <dir> [--sent <dir>] [--sent-limit 300] [--spam <dir>]";
const KINDS: [&str; 7] = [
    "Brand",
    "Invisible",
    "Address in name",
    "Fake reply",
    "Look-alike",
    "Mixed script",
    "Own domain from outside",
];
const EXAMPLES: usize = 10;
const LINK_KINDS: [&str; 9] = [
    "Numeric",
    "Encoded",
    "WordPress",
    "Look-alike",
    "Outside brand",
    "Outside brand through a click tracker",
    "Unfollowed",
    "Through a click tracker (a fact, not a warning)",
    "On a shared host (a fact, not a warning)",
];
const LINK_EXAMPLES: usize = 5;
const EXAMPLE_WIDTH: usize = 160;

struct Mail {
    message: Message,
    html: Vec<String>,
}

struct Options {
    me: String,
    inbox: String,
    sent: Option<String>,
    sent_limit: usize,
    spam: Option<String>,
}

fn main() {
    let options = options().unwrap_or_else(|| {
        eprintln!("{USAGE}");
        std::process::exit(2);
    });
    let account = Account {
        address: options.me.clone(),
        ..Account::default()
    };
    let mut sent = options
        .sent
        .as_deref()
        .map(|dir| load(dir, "Sent"))
        .unwrap_or_default()
        .into_iter()
        .map(|mail| mail.message)
        .collect::<Vec<_>>();
    sent.sort_by_key(|message| std::cmp::Reverse(message.date));
    sent.truncate(options.sent_limit);
    let written_to: HashSet<String> = sent
        .iter()
        .flat_map(|message| message.to.iter().chain(&message.cc))
        .map(|person| person.address.to_lowercase())
        .collect();
    println!(
        "sent: {} messages, {} addresses written to",
        sent.len(),
        written_to.len()
    );
    let mut targets: Vec<String> = std::iter::once(options.me.as_str())
        .chain(written_to.iter().map(String::as_str))
        .filter_map(|address| registrable(address.rsplit_once('@')?.1))
        .chain(
            BRANDS
                .iter()
                .flat_map(|brand| brand.domains.iter().map(|domain| domain.to_string())),
        )
        .collect();
    targets.sort();
    targets.dedup();
    println!("targets: {} domains", targets.len());
    let targets = Targets::new(targets);
    let nobody = |_: &str| false;
    let own = |address: &str| account.owns(address);
    let mine = |message: &Message| {
        message.mailbox == "Sent"
            && message
                .from
                .as_ref()
                .is_some_and(|from| account.owns(&from.address))
    };
    let folders = [
        ("inbox", Some(options.inbox.as_str()), "INBOX"),
        ("spam", options.spam.as_deref(), "Junk"),
    ];
    let loaded: Vec<(&str, Vec<Mail>)> = folders
        .into_iter()
        .filter_map(|(label, dir, mailbox)| Some((label, load(dir?, mailbox))))
        .collect();
    let held = loaded
        .iter()
        .flat_map(|(_, mail)| mail.iter().map(|mail| &mail.message));
    let homes: HashMap<String, Vec<String>> = home(&account, held)
        .map(|domains| (account.key(), domains))
        .into_iter()
        .collect();
    let judge = Judge::new(&nobody, &own, &mine, &written_to, &targets, &homes);
    let mut candidates = Vec::new();
    for (label, mail) in &loaded {
        let messages = mail.iter().map(|mail| mail.message.clone()).collect();
        measure(label, messages, &sent, &account, &judge);
        measure_links(label, mail, &sent, &written_to, &targets);
        candidates.push((*label, tracker_candidates(mail, &options.me)));
    }
    report_candidates(&candidates);
}

fn options() -> Option<Options> {
    let mut arguments = std::env::args().skip(1);
    let (mut me, mut inbox, mut sent, mut sent_limit, mut spam) = (None, None, None, 300, None);
    while let Some(flag) = arguments.next() {
        let value = arguments.next()?;
        match flag.as_str() {
            "--me" => me = Some(value),
            "--inbox" => inbox = Some(value),
            "--sent" => sent = Some(value),
            "--sent-limit" => sent_limit = value.parse().ok()?,
            "--spam" => spam = Some(value),
            _ => return None,
        }
    }
    Some(Options {
        me: me?,
        inbox: inbox?,
        sent,
        sent_limit,
        spam,
    })
}

fn load(dir: &str, mailbox: &str) -> Vec<Mail> {
    let mut paths: Vec<_> = std::fs::read_dir(Path::new(dir))
        .unwrap_or_else(|error| panic!("{dir}: {error}"))
        .filter_map(|entry| Some(entry.ok()?.path()))
        .filter(|path| path.extension().is_some_and(|extension| extension == "eml"))
        .collect();
    paths.sort();
    paths
        .iter()
        .filter_map(|path| {
            let raw = std::fs::read(path).ok()?;
            Some(Mail {
                message: zirbe_store::read_eml(&raw)?,
                html: html_of(&raw),
            })
        })
        .zip(1..)
        .map(|(mut mail, uid)| {
            mail.message.mailbox = mailbox.to_string();
            mail.message.uid = uid;
            mail
        })
        .collect()
}

fn html_of(raw: &[u8]) -> Vec<String> {
    MessageParser::default()
        .parse(raw)
        .map(|message| {
            message
                .html_body()
                .filter(|part| part.is_content_type("text", "html"))
                .filter_map(|part| Some(part.text()?.into_owned()))
                .collect()
        })
        .unwrap_or_default()
}

fn measure(
    label: &str,
    messages: Vec<Message>,
    sent: &[Message],
    account: &Account,
    judge: &Judge,
) {
    let mailbox = messages.first().map(|message| message.mailbox.clone());
    let total = messages.len();
    let window = sent.iter().map(|message| message.date).min();
    let held = window.map(|start| {
        messages
            .iter()
            .filter(|message| message.date >= start)
            .count()
    });
    let mut all = messages;
    all.extend(sent.iter().cloned());
    let mut judged: HashSet<u32> = HashSet::new();
    let mut found: Vec<Vec<&Message>> = vec![Vec::new(); KINDS.len()];
    let conversations = zirbe_store::thread(all, account, &HashSet::new());
    for conversation in &conversations {
        let warned = zirbe_store::warnings(conversation, judge);
        for (message, warnings) in conversation.messages.iter().zip(warned) {
            if Some(&message.mailbox) != mailbox.as_ref() || !judged.insert(message.uid) {
                continue;
            }
            for warning in warnings {
                found[kind(&warning)].push(message);
            }
        }
    }
    println!("\n{label}: {total} messages");
    for (name, messages) in KINDS.iter().zip(&mut found) {
        let rate = 100.0 * messages.len() as f64 / total.max(1) as f64;
        println!("  {name}: {} ({rate:.2}%)", messages.len());
        if let (Some(start), Some(held)) = (window, held) {
            let within = messages
                .iter()
                .filter(|message| message.date >= start)
                .count();
            let rate = 100.0 * within as f64 / held.max(1) as f64;
            println!("    within the sent window: {within} of {held} ({rate:.2}%)");
        }
        messages.sort_by_key(|message| std::cmp::Reverse(message.date));
        for message in messages.iter().take(EXAMPLES) {
            let from = message.from.as_ref().map_or(String::new(), |from| {
                zirbe_store::visible(&match &from.name {
                    Some(name) => format!("{name} <{}>", from.address),
                    None => from.address.clone(),
                })
            });
            println!(
                "    {}  {from}  {}",
                message.date.format("%Y-%m-%d"),
                zirbe_store::visible(&message.subject)
            );
        }
    }
    measure_lists(&conversations, mailbox.as_deref(), window);
}

fn measure_lists(
    conversations: &[Conversation],
    mailbox: Option<&str>,
    window: Option<DateTime<Utc>>,
) {
    let mut lists = 0;
    let mut lists_within = 0;
    let mut retitled: Vec<(DateTime<Utc>, &Conversation)> = Vec::new();
    let mut retitled_within = 0;
    let (mut posts, mut discussion) = (0, 0);
    let (mut retitled_posts, mut retitled_discussion) = (0, 0);
    for conversation in conversations {
        let Some(list) = &conversation.list else {
            continue;
        };
        let here: Vec<&Message> = conversation
            .messages
            .iter()
            .filter(|message| Some(message.mailbox.as_str()) == mailbox)
            .collect();
        let Some(newest) = here.iter().map(|message| message.date).max() else {
            continue;
        };
        let within = window.is_some_and(|start| newest >= start);
        let list_domain = registrable(&list.id).unwrap_or_else(|| list.id.clone());
        let shapes: Vec<bool> = here
            .iter()
            .filter(|message| message.mailing_list.is_some())
            .map(|message| address_domain(&sender_domain(message)) != list_domain)
            .collect();
        let others = shapes.iter().filter(|other| **other).count();
        lists += 1;
        lists_within += usize::from(within);
        posts += shapes.len();
        discussion += others;
        if list.name == list.id || conversation.title == list.name {
            continue;
        }
        retitled.push((newest, conversation));
        retitled_within += usize::from(within);
        retitled_posts += shapes.len();
        retitled_discussion += others;
    }
    println!("  List conversations: {lists}");
    if window.is_some() {
        println!("    within the sent window: {lists_within}");
    }
    println!(
        "    their list messages from a domain other than the list id's: {discussion} of {posts}"
    );
    println!("  Titled by the sender's domain: {}", retitled.len());
    if window.is_some() {
        println!("    within the sent window: {retitled_within} of {lists_within}");
    }
    println!(
        "    their list messages from a domain other than the list id's: {retitled_discussion} of {retitled_posts}"
    );
    retitled.sort_by_key(|(newest, _)| std::cmp::Reverse(*newest));
    for (newest, conversation) in retitled.iter().take(EXAMPLES) {
        let name = conversation
            .list
            .as_ref()
            .map_or("", |list| list.name.as_str());
        println!(
            "    {}  {} -> {}",
            newest.format("%Y-%m-%d"),
            zirbe_store::visible(name),
            conversation.title
        );
    }
}

fn kind(warning: &Warning) -> usize {
    match warning {
        Warning::Brand { .. } => 0,
        Warning::Invisible => 1,
        Warning::AddressInName { .. } => 2,
        Warning::FakeReply => 3,
        Warning::LookAlike { .. } => 4,
        Warning::MixedScript { .. } => 5,
        Warning::OwnDomain { .. } => 6,
    }
}

fn measure_links(
    label: &str,
    mail: &[Mail],
    sent: &[Message],
    written_to: &HashSet<String>,
    targets: &Targets,
) {
    let window = sent.iter().map(|message| message.date).min();
    let html: Vec<&Mail> = mail.iter().filter(|mail| !mail.html.is_empty()).collect();
    let held = window.map(|start| {
        html.iter()
            .filter(|mail| mail.message.date >= start)
            .count()
    });
    let mut linked = 0;
    let mut found: Vec<Vec<(&Message, String)>> = vec![Vec::new(); LINK_KINDS.len()];
    for mail in &html {
        let links = links_in(mail, written_to, targets);
        if !links.is_empty() {
            linked += 1;
        }
        let mut fired: Vec<Option<&str>> = vec![None; LINK_KINDS.len()];
        for link in &links {
            let kinds = link
                .warnings
                .iter()
                .map(link_kind)
                .chain(link.tracking.then_some(LINK_KINDS.len() - 2))
                .chain(link.shared.then_some(LINK_KINDS.len() - 1));
            for kind in kinds {
                fired[kind].get_or_insert(&link.host);
            }
        }
        for (kind, host) in fired.into_iter().enumerate() {
            if let Some(host) = host {
                found[kind].push((&mail.message, host.to_string()));
            }
        }
    }
    println!(
        "\n{label} links: {} messages with HTML, {linked} of them with links",
        html.len()
    );
    for (name, hits) in LINK_KINDS.iter().zip(&mut found) {
        let rate = 100.0 * hits.len() as f64 / html.len().max(1) as f64;
        println!("  {name}: {} ({rate:.2}%)", hits.len());
        if let (Some(start), Some(held)) = (window, held) {
            let within = hits
                .iter()
                .filter(|(message, _)| message.date >= start)
                .count();
            let rate = 100.0 * within as f64 / held.max(1) as f64;
            println!("    within the sent window: {within} of {held} ({rate:.2}%)");
        }
        hits.sort_by_key(|(message, _)| std::cmp::Reverse(message.date));
        let mut shown = HashSet::new();
        for (message, host) in hits
            .iter()
            .filter(|(message, host)| shown.insert((sender_domain(message), host.clone())))
            .take(LINK_EXAMPLES)
        {
            println!(
                "    {}  {}  {}",
                message.date.format("%Y-%m-%d"),
                shown_host(&sender_domain(message)),
                shown_host(host)
            );
        }
    }
}

fn links_in(mail: &Mail, written_to: &HashSet<String>, targets: &Targets) -> Vec<Link> {
    let from = mail.message.from.as_ref();
    let sites = Sites {
        vouched: from
            .filter(|from| written_to.contains(&from.address.to_lowercase()))
            .and_then(|from| registrable(from.address.rsplit_once('@')?.1)),
        ..Sites::default()
    };
    let claimed = from.and_then(|from| from.name.as_deref());
    mail.html
        .iter()
        .flat_map(|html| anchors(html))
        .filter_map(|(href, text)| zirbe_store::judge(&href, &text, &sites, claimed, targets))
        .collect()
}

fn sender_domain(message: &Message) -> String {
    message
        .from
        .as_ref()
        .and_then(|from| Some(from.address.rsplit_once('@')?.1.to_lowercase()))
        .unwrap_or_default()
}

fn link_kind(warning: &LinkWarning) -> usize {
    match warning {
        LinkWarning::Numeric => 0,
        LinkWarning::Encoded { .. } => 1,
        LinkWarning::WordPress => 2,
        LinkWarning::LookAlike { .. } => 3,
        LinkWarning::OutsideBrand {
            tracking: false, ..
        } => 4,
        LinkWarning::OutsideBrand { tracking: true, .. } => 5,
        LinkWarning::Unfollowed => 6,
    }
}

#[derive(Default)]
struct Anchors {
    open: RefCell<Option<(String, String)>>,
    found: RefCell<Vec<(String, String)>>,
    images: RefCell<Vec<Image>>,
}

struct Image {
    src: String,
    width: Option<String>,
    height: Option<String>,
    style: Option<String>,
    hidden: bool,
}

impl TokenSink for Anchors {
    type Handle = ();

    fn process_token(&self, token: Token, _line: u64) -> TokenSinkResult<()> {
        match token {
            TagToken(tag) if &*tag.name == "a" => {
                if let Some(anchor) = self.open.take() {
                    self.found.borrow_mut().push(anchor);
                }
                if tag.kind == StartTag
                    && let Some(href) = tag.attrs.iter().find(|attr| &*attr.name.local == "href")
                {
                    self.open
                        .replace(Some((href.value.to_string(), String::new())));
                }
            }
            TagToken(tag) if tag.kind == StartTag && &*tag.name == "img" => {
                let attribute = |name: &str| {
                    tag.attrs
                        .iter()
                        .find(|attr| &*attr.name.local == name)
                        .map(|attr| attr.value.to_string())
                };
                if let Some(src) = attribute("src") {
                    self.images.borrow_mut().push(Image {
                        src,
                        width: attribute("width"),
                        height: attribute("height"),
                        style: attribute("style"),
                        hidden: attribute("hidden").is_some(),
                    });
                }
            }
            TagToken(tag) if tag.kind == StartTag => {
                return match &*tag.name {
                    "script" => TokenSinkResult::RawData(RawKind::ScriptData),
                    "style" | "xmp" | "iframe" | "noembed" | "noframes" => {
                        TokenSinkResult::RawData(RawKind::Rawtext)
                    }
                    "title" | "textarea" => TokenSinkResult::RawData(RawKind::Rcdata),
                    "plaintext" => TokenSinkResult::Plaintext,
                    _ => TokenSinkResult::Continue,
                };
            }
            CharacterTokens(text) => {
                if let Some((_, written)) = self.open.borrow_mut().as_mut() {
                    written.push_str(&text);
                }
            }
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

fn read(html: &str) -> Anchors {
    let input = BufferQueue::default();
    input.push_back(StrTendril::from_slice(html));
    let tokenizer = Tokenizer::new(Anchors::default(), TokenizerOpts::default());
    let _ = tokenizer.feed(&input);
    tokenizer.end();
    tokenizer.sink
}

fn anchors(html: &str) -> Vec<(String, String)> {
    let Anchors { open, found, .. } = read(html);
    found
        .into_inner()
        .into_iter()
        .chain(open.into_inner())
        .collect()
}

fn images(html: &str) -> Vec<Image> {
    read(html).images.into_inner()
}

#[derive(Default)]
struct Candidate {
    messages: usize,
    sized: usize,
    named: usize,
    example: String,
}

type Candidates = BTreeMap<String, Candidate>;

fn tracker_candidates(mail: &[Mail], me: &str) -> Candidates {
    let recipient = Recipient::new([me]);
    let mut found = Candidates::new();
    for mail in mail {
        let mut hosts: HashSet<String> = HashSet::new();
        for image in mail.html.iter().flat_map(|html| images(html)) {
            let Ok(url) = Url::parse(image.src.trim()) else {
                continue;
            };
            let Some(host) = url.host_str().map(str::to_lowercase) else {
                continue;
            };
            if !matches!(url.scheme(), "http" | "https") || is_tracker_host(&host) {
                continue;
            }
            let sized = declared(
                image.width.as_deref(),
                image.height.as_deref(),
                image.style.as_deref(),
                image.hidden,
            )
            .is_some();
            let named = by_url(&image.src, &recipient).is_some();
            if !sized && !named {
                continue;
            }
            let candidate = found.entry(host.clone()).or_default();
            if candidate.example.is_empty() {
                candidate.example = hide_recipient(image.src.trim(), &recipient)
                    .chars()
                    .take(EXAMPLE_WIDTH)
                    .collect();
            }
            if hosts.insert(host) {
                candidate.messages += 1;
                candidate.sized += usize::from(sized);
                candidate.named += usize::from(named);
            }
        }
    }
    found
}

fn hide_recipient(url: &str, recipient: &Recipient) -> String {
    let mut shown = String::new();
    let mut token = String::new();
    let flush = |token: &mut String, shown: &mut String| {
        let named = recipient.named_in(&format!("https://x.invalid/?{token}"));
        shown.push_str(if named { "<you>" } else { token });
        token.clear();
    };
    for c in url.chars() {
        if matches!(c, '/' | '?' | '&' | '#' | '=' | ';') {
            flush(&mut token, &mut shown);
            shown.push(c);
        } else {
            token.push(c);
        }
    }
    flush(&mut token, &mut shown);
    if recipient.named_in(&shown) {
        let start = url.find("://").map_or(0, |at| at + 3);
        let end = url[start..]
            .find(['/', '?', '#'])
            .map_or(url.len(), |at| start + at);
        return format!("{}/<you>", &url[..end]);
    }
    shown
}

fn report_candidates(folders: &[(&str, Candidates)]) {
    let mut merged: BTreeMap<&str, [usize; 4]> = BTreeMap::new();
    let mut examples: BTreeMap<&str, &str> = BTreeMap::new();
    for (label, found) in folders {
        for (host, candidate) in found {
            let counts = merged.entry(host).or_default();
            counts[usize::from(*label == "spam")] += candidate.messages;
            counts[2] += candidate.sized;
            counts[3] += candidate.named;
            examples.entry(host).or_insert(&candidate.example);
        }
    }
    let mut ranked: Vec<_> = merged.into_iter().collect();
    ranked.sort_by_key(|(host, counts)| (std::cmp::Reverse(counts[0] + counts[1]), *host));
    println!(
        "\nTracker candidates: {} hosts not on the list",
        ranked.len()
    );
    for (host, [inbox, spam, sized, named]) in ranked {
        println!(
            "  {}: inbox {inbox}, spam {spam}, by size or hiding {sized}, by recipient {named}\n    {}",
            shown_host(host),
            examples[host]
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{anchors, hide_recipient};
    use base64::Engine;
    use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
    use md5::{Digest, Md5};
    use sha2::Sha256;
    use zirbe_store::Recipient;

    const ADDRESS: &str = "someone@example.com";

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn shifted(prefix: usize) -> String {
        let mut bytes = vec![0; prefix];
        bytes.extend_from_slice(ADDRESS.as_bytes());
        let encoded = STANDARD_NO_PAD.encode(&bytes);
        encoded[(prefix * 8).div_ceil(6)..bytes.len() * 8 / 6].to_string()
    }

    #[test]
    fn the_address_is_hidden_in_every_form_a_tracker_writes_it() {
        let recipient = Recipient::new([ADDRESS]);
        let md5 = hex(&Md5::digest(ADDRESS));
        let sha = hex(&Sha256::digest(ADDRESS));
        let mut forms: Vec<String> = vec![
            ADDRESS.into(),
            "SomeOne@Example.COM".into(),
            "someone%40example.com".into(),
            "someone%40EXAMPLE.com".into(),
            "someone%2540example.com".into(),
            "someone@example%2Ecom".into(),
            md5.to_uppercase(),
            md5,
            sha.to_uppercase(),
            sha,
        ];
        for encoded in [
            STANDARD.encode(ADDRESS),
            STANDARD_NO_PAD.encode(ADDRESS),
            URL_SAFE.encode(ADDRESS),
            URL_SAFE_NO_PAD.encode(ADDRESS),
        ] {
            forms.push(format!("xx{encoded}yy"));
            forms.push(encoded.replace('=', "%3D"));
            forms.push(encoded);
        }
        for prefix in 1..3 {
            let inner = shifted(prefix);
            forms.push(inner.replace('+', "-").replace('/', "_"));
            forms.push(inner.replace('+', "%2B").replace('/', "%2F"));
            forms.push(format!("QUJD{inner}REVG"));
            forms.push(inner);
        }
        let mut symbols: Vec<(Recipient, String)> = Vec::new();
        for address in ["someone?x@example.com", "someone>x@example.com"] {
            let inner = shifted_for(address, 1);
            assert!(inner.contains(['/', '+']), "{inner}");
            let recipient = Recipient::new([address]);
            for form in [
                inner.clone(),
                inner.replace('/', "%2F").replace('+', "%2B"),
                inner.replace('/', "_").replace('+', "-"),
            ] {
                symbols.push((recipient.clone(), form));
            }
        }
        for (recipient, form) in forms
            .iter()
            .map(|form| (recipient.clone(), form.clone()))
            .chain(symbols)
        {
            let recipient = &recipient;
            for url in [
                format!("https://t.example.net/o?e={form}&x=1"),
                format!("https://t.example.net/o/{form}/p.gif"),
                format!("https://t.example.net/o?e={form}"),
                format!("https://t.example.net/o?a=1;e={form}#{form}"),
                format!("https://t.example.net/o?{form}"),
            ] {
                assert!(recipient.named_in(&url), "{url}");
                let shown = hide_recipient(&url, recipient);
                assert!(shown.contains("<you>"), "{url} -> {shown}");
                assert!(!shown.contains(&form), "{url} -> {shown}");
                assert!(!recipient.named_in(&shown), "{url} -> {shown}");
            }
        }
    }

    fn shifted_for(address: &str, prefix: usize) -> String {
        let mut bytes = vec![0; prefix];
        bytes.extend_from_slice(address.as_bytes());
        let encoded = STANDARD_NO_PAD.encode(&bytes);
        encoded[(prefix * 8).div_ceil(6)..bytes.len() * 8 / 6].to_string()
    }

    #[test]
    fn a_url_that_does_not_name_the_address_is_shown_whole() {
        let recipient = Recipient::new([ADDRESS]);
        let url = "https://t.example.net/o/a.gif?x=1&y=2#top";
        assert_eq!(hide_recipient(url, &recipient), url);
    }

    fn pair(href: &str, text: &str) -> (String, String) {
        (href.to_string(), text.to_string())
    }

    #[test]
    fn anchors_read_each_link_and_its_text() {
        let html = "<style>a { color: red }</style><p><a href=\"https://one.example/a?x=1&amp;y=2\">One <b>bold</b></a> \
            <a name=\"top\">none</a><a href='https://two.example'>Two</p>";
        assert_eq!(
            anchors(html),
            vec![
                pair("https://one.example/a?x=1&y=2", "One bold"),
                pair("https://two.example", "Two"),
            ]
        );
    }

    #[test]
    fn a_link_written_inside_a_script_is_not_read() {
        let html = "<script>var s = '<a href=\"https://fake.example\">x</a>';</script><a href=\"https://real.example\">Real</a>";
        assert_eq!(anchors(html), vec![pair("https://real.example", "Real")]);
    }
}
