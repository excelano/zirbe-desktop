// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::collections::{BTreeSet, HashMap};

use chrono::{DateTime, TimeDelta, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::host;
use crate::model::{Account, Message};
use crate::trackers::{hex, hides};
use crate::warnings;

pub const TEXT_CAP: usize = 32 * 1024;
pub const MARKUP_CAP: usize = 4 * 1024 * 1024;
const RAW_TEXT_ELEMENTS: &[&str] = &["script", "style"];
pub const VOID_ELEMENTS: &[&str] = &[
    "area", "base", "br", "col", "embed", "hr", "img", "input", "link", "meta", "source", "track",
    "wbr",
];
pub const WORD_LENGTHS: std::ops::RangeInclusive<usize> = 3..=24;
pub const LONG_PREFIX_CHARS: usize = 4;
pub const SPAM_SCORE_HIGH: f64 = 5.0;
pub const JUNK_THRESHOLD: f64 = 0.8;
pub const MIN_TRAINED: u32 = 20;
pub const MOST_TOKENS: usize = 150;
pub const MIN_STRENGTH: f64 = 0.1;
pub const STRENGTH: f64 = 1.0;
pub const UNKNOWN: f64 = 0.5;
pub const FIRST_TRAINING: usize = 500;
pub const SETTLED: TimeDelta = TimeDelta::days(1);
pub const TRAILING_PUNCTUATION: &[char] = &['.', ',', ';', ':', '!', '?', ')', ']', '}', '\'', '"'];

pub struct Facts {
    pub from: Option<String>,
    pub reply_to: Option<String>,
    pub subject: String,
    pub text: String,
    pub html: bool,
    pub list: bool,
    pub attachment_groups: Vec<String>,
    pub spam_flag: bool,
    pub spam_score: Option<f64>,
}

pub fn filter_text(part: &str, html: bool) -> String {
    if !html {
        return cut(part, TEXT_CAP).to_string();
    }
    let (text, addresses) = strip(&without_hidden(cut(part, MARKUP_CAP)));
    let mut text = cut(&text, TEXT_CAP).to_string();
    for address in addresses {
        text.push('\n');
        text.push_str(&address);
    }
    text
}

fn cut(text: &str, cap: usize) -> &str {
    let mut end = text.len().min(cap);
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn strip(html: &str) -> (String, Vec<String>) {
    let mut text = String::new();
    let mut addresses = Vec::new();
    let mut at = 0;
    while at < html.len() {
        if html.as_bytes()[at] != b'<' {
            let end = html[at..].find('<').map_or(html.len(), |found| at + found);
            text.push_str(&decode_entities(&html[at..end]));
            at = end;
            continue;
        }
        let (found, next) = markup(html, at);
        match found {
            Markup::Tag(tag) => {
                text.push(' ');
                if !tag.closing {
                    attribute_addresses(tag.attributes, &mut addresses);
                }
            }
            Markup::Skipped => {}
            Markup::LessThan => text.push('<'),
        }
        at = next;
    }
    (text, addresses)
}

struct Open {
    name: String,
    hidden: bool,
    start: usize,
}

pub(crate) fn without_hidden(html: &str) -> String {
    let mut open: Vec<Open> = Vec::new();
    let mut hidden: Vec<(usize, usize)> = Vec::new();
    let mut at = 0;
    while let Some(found) = html[at..].find('<') {
        let start = at + found;
        let (found, next) = markup(html, start);
        at = next;
        let Markup::Tag(tag) = found else {
            continue;
        };
        if tag.closing {
            if let Some(index) = open.iter().rposition(|element| element.name == tag.name) {
                if open[index].hidden {
                    hidden.push((open[index].start, at));
                }
                open.truncate(index);
            }
        } else if !RAW_TEXT_ELEMENTS.contains(&tag.name.as_str())
            && !VOID_ELEMENTS.contains(&tag.name.as_str())
        {
            let mut style = None;
            let mut hidden_attribute = false;
            each_attribute(tag.attributes, |attribute, value| {
                if attribute.eq_ignore_ascii_case("style") {
                    style.get_or_insert_with(|| decode_entities(value.unwrap_or_default()));
                } else if attribute.eq_ignore_ascii_case("hidden") {
                    hidden_attribute = true;
                }
            });
            open.push(Open {
                hidden: hides(style.as_deref(), hidden_attribute),
                name: tag.name,
                start,
            });
        }
    }
    hidden.sort_unstable();
    let mut kept = String::with_capacity(html.len());
    let mut from = 0;
    for (start, end) in hidden {
        if start >= from {
            kept.push_str(&html[from..start]);
        }
        from = from.max(end);
    }
    kept.push_str(&html[from..]);
    kept
}

enum Markup<'h> {
    Tag(Tag<'h>),
    Skipped,
    LessThan,
}

struct Tag<'h> {
    closing: bool,
    name: String,
    attributes: &'h str,
}

fn markup(html: &str, at: usize) -> (Markup<'_>, usize) {
    let bytes = html.as_bytes();
    let rest = &html[at..];
    if let Some(comment) = rest.strip_prefix("<!--") {
        let next = comment
            .find("-->")
            .map_or(html.len(), |found| at + 4 + found + 3);
        (Markup::Skipped, next)
    } else if rest.starts_with("<!") || rest.starts_with("<?") {
        let next = rest.find('>').map_or(html.len(), |found| at + found + 1);
        (Markup::Skipped, next)
    } else if is_tag_start(rest.as_bytes()) {
        let closing = bytes[at + 1] == b'/';
        let name_start = at + 1 + usize::from(closing);
        let name_end = bytes[name_start..]
            .iter()
            .position(|byte| !byte.is_ascii_alphanumeric())
            .map_or(html.len(), |found| name_start + found);
        let tag_end = tag_end(html, name_end);
        let name = html[name_start..name_end].to_ascii_lowercase();
        let mut next = (tag_end + 1).min(html.len());
        if !closing && RAW_TEXT_ELEMENTS.contains(&name.as_str()) {
            next = closing_tag(html, next, &name);
        }
        let tag = Tag {
            closing,
            name,
            attributes: &html[name_end..tag_end],
        };
        (Markup::Tag(tag), next)
    } else {
        (Markup::LessThan, at + 1)
    }
}

fn is_tag_start(rest: &[u8]) -> bool {
    match rest.get(1) {
        Some(byte) if byte.is_ascii_alphabetic() => true,
        Some(b'/') => rest.get(2).is_some_and(u8::is_ascii_alphabetic),
        _ => false,
    }
}

fn tag_end(html: &str, from: usize) -> usize {
    let bytes = html.as_bytes();
    let mut quote = None;
    let mut previous = b' ';
    for (offset, &byte) in bytes[from..].iter().enumerate() {
        match quote {
            Some(open) if byte == open => quote = None,
            Some(_) => {}
            None if byte == b'>' => return from + offset,
            None if matches!(byte, b'\'' | b'"') && previous == b'=' => quote = Some(byte),
            None => {}
        }
        if quote.is_none() && !byte.is_ascii_whitespace() {
            previous = byte;
        }
    }
    html.len()
}

fn closing_tag(html: &str, from: usize, name: &str) -> usize {
    let needle = format!("</{name}");
    html.as_bytes()[from..]
        .windows(needle.len())
        .position(|window| window.eq_ignore_ascii_case(needle.as_bytes()))
        .map_or(html.len(), |found| from + found)
}

fn attribute_addresses(attributes: &str, addresses: &mut Vec<String>) {
    each_attribute(attributes, |name, value| {
        if name.eq_ignore_ascii_case("href") || name.eq_ignore_ascii_case("src") {
            let value = decode_entities(value.unwrap_or_default());
            if starts_address(value.as_bytes()) {
                addresses.push(value);
            }
        }
    });
}

fn each_attribute(attributes: &str, mut each: impl FnMut(&str, Option<&str>)) {
    let bytes = attributes.as_bytes();
    let mut at = 0;
    while at < bytes.len() {
        while at < bytes.len() && (bytes[at].is_ascii_whitespace() || bytes[at] == b'/') {
            at += 1;
        }
        let name_start = at;
        while at < bytes.len()
            && !matches!(bytes[at], b'=' | b'/')
            && !bytes[at].is_ascii_whitespace()
        {
            at += 1;
        }
        let name = &attributes[name_start..at];
        while at < bytes.len() && bytes[at].is_ascii_whitespace() {
            at += 1;
        }
        if bytes.get(at) != Some(&b'=') {
            if !name.is_empty() {
                each(name, None);
            }
            continue;
        }
        at += 1;
        while at < bytes.len() && bytes[at].is_ascii_whitespace() {
            at += 1;
        }
        let (start, end) = match bytes.get(at) {
            Some(&quote @ (b'\'' | b'"')) => {
                let start = at + 1;
                let end = bytes[start..]
                    .iter()
                    .position(|&byte| byte == quote)
                    .map_or(bytes.len(), |found| start + found);
                at = (end + 1).min(bytes.len());
                (start, end)
            }
            _ => {
                let start = at;
                while at < bytes.len() && !bytes[at].is_ascii_whitespace() {
                    at += 1;
                }
                (start, at)
            }
        };
        each(name, Some(&attributes[start..end]));
    }
}

fn starts_address(bytes: &[u8]) -> bool {
    ["http://", "https://"].iter().any(|scheme| {
        bytes.len() >= scheme.len() && bytes[..scheme.len()].eq_ignore_ascii_case(scheme.as_bytes())
    })
}

fn decode_entities(text: &str) -> String {
    let mut decoded = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(ampersand) = rest.find('&') {
        decoded.push_str(&rest[..ampersand]);
        rest = &rest[ampersand + 1..];
        let body_length = rest
            .bytes()
            .position(|byte| !(byte.is_ascii_alphanumeric() || byte == b'#'))
            .unwrap_or(rest.len());
        match rest[body_length..]
            .starts_with(';')
            .then(|| entity(&rest[..body_length]))
            .flatten()
        {
            Some(character) => {
                decoded.push(character);
                rest = &rest[body_length + 1..];
            }
            None => decoded.push('&'),
        }
    }
    decoded.push_str(rest);
    decoded
}

fn entity(body: &str) -> Option<char> {
    let Some(number) = body.strip_prefix('#') else {
        return ENTITIES
            .iter()
            .find(|(name, _)| *name == body)
            .map(|&(_, character)| character);
    };
    let (digits, radix) = match number.strip_prefix(['x', 'X']) {
        Some(hex) => (hex, 16),
        None => (number, 10),
    };
    if digits.is_empty() || !digits.chars().all(|c| c.is_digit(radix)) {
        return None;
    }
    Some(
        u32::from_str_radix(digits, radix)
            .ok()
            .filter(|&code| code != 0)
            .and_then(char::from_u32)
            .unwrap_or('\u{FFFD}'),
    )
}

pub fn spam_facts(headers: &[(String, String)]) -> (bool, Option<f64>) {
    let header = |name: &str| {
        headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.trim())
    };
    let flag = header("X-Spam-Flag").is_some_and(|value| value.eq_ignore_ascii_case("yes"));
    let score = header("X-Spam-Status")
        .and_then(status_score)
        .or_else(|| header("X-Spam-Score").and_then(number))
        .or_else(|| header("X-Spam-Level").map(|value| value.matches('*').count() as f64));
    (flag, score)
}

fn status_score(status: &str) -> Option<f64> {
    let (_, rest) = status.split_once("score=")?;
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '-' | '+' | '.')))
        .unwrap_or(rest.len());
    number(&rest[..end])
}

fn number(text: &str) -> Option<f64> {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    let valid = digits.chars().all(|c| c.is_ascii_digit() || c == '.')
        && digits.matches('.').count() <= 1
        && digits.chars().any(|c| c.is_ascii_digit());
    valid.then(|| text.parse().ok()).flatten()
}

fn lower(text: &str) -> String {
    text.chars().flat_map(char::to_lowercase).collect()
}

fn sender_domain(address: &str) -> Option<String> {
    let address = address.trim();
    address
        .contains('@')
        .then(|| host::address_domain(address))
        .filter(|domain| !domain.is_empty())
}

pub fn tokens(facts: &Facts) -> Vec<String> {
    let mut tokens = Vec::new();
    let from = facts
        .from
        .as_deref()
        .map(str::trim)
        .filter(|from| !from.is_empty());
    let from_domain = from.and_then(sender_domain);
    if let Some(from) = from {
        tokens.push(format!("from:{}", lower(from)));
    }
    if let Some(domain) = &from_domain {
        tokens.push(format!("from-domain:{domain}"));
    }
    if let Some(domain) = facts.reply_to.as_deref().and_then(sender_domain)
        && from_domain.as_ref() != Some(&domain)
    {
        tokens.push(format!("reply-to-domain:{domain}"));
    }
    words(&facts.subject, |word| {
        tokens.push(format!("subject:{word}"))
    });
    let mut rest = facts.text.as_str();
    let mut plain = String::new();
    while let Some(start) = next_address(rest) {
        plain.push_str(&rest[..start]);
        plain.push(' ');
        let address = &rest[start..];
        let end = address
            .find(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"'))
            .unwrap_or(address.len());
        let domain = url_domain(address[..end].trim_end_matches(TRAILING_PUNCTUATION));
        if !domain.is_empty() {
            tokens.push(format!("url:{domain}"));
        }
        rest = &address[end..];
    }
    plain.push_str(rest);
    words(&plain, |word| tokens.push(word));
    if facts.list {
        tokens.push("list:yes".to_string());
    }
    if facts.html {
        tokens.push("html:yes".to_string());
    }
    for group in &facts.attachment_groups {
        tokens.push(format!("attachment:{group}"));
    }
    if facts.spam_flag {
        tokens.push("spam-flag:yes".to_string());
    }
    if facts
        .spam_score
        .is_some_and(|score| score >= SPAM_SCORE_HIGH)
    {
        tokens.push("spam-score:high".to_string());
    }
    tokens.sort();
    tokens.dedup();
    tokens
}

fn next_address(text: &str) -> Option<usize> {
    text.as_bytes()
        .iter()
        .enumerate()
        .filter(|(_, byte)| byte.eq_ignore_ascii_case(&b'h'))
        .map(|(at, _)| at)
        .find(|&at| starts_address(&text.as_bytes()[at..]))
}

fn url_domain(address: &str) -> String {
    url::Url::parse(address)
        .ok()
        .and_then(|url| url.host_str().map(lower))
        .map(|host| host::registrable(&host).unwrap_or(host))
        .unwrap_or_default()
}

fn words(text: &str, mut each: impl FnMut(String)) {
    for run in text.split(|c: char| !c.is_alphanumeric() && !warnings::is_format(c)) {
        let run: String = run.chars().filter(|&c| !warnings::is_format(c)).collect();
        if run.is_empty() {
            continue;
        }
        let lowered = lower(&run);
        let length = lowered.chars().count();
        if WORD_LENGTHS.contains(&length) {
            each(lowered);
        } else if length > *WORD_LENGTHS.end() {
            let first: String = lowered.chars().take(LONG_PREFIX_CHARS).collect();
            each(format!("long:{first}"));
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Class {
    Junk,
    Good,
}

#[derive(Clone, Default, Serialize, Deserialize)]
pub struct Filter {
    junk: u32,
    good: u32,
    counts: HashMap<String, (u32, u32)>,
    trained: HashMap<String, Class>,
}

impl Filter {
    pub fn train(&mut self, key: &str, tokens: &[String], class: Class) -> bool {
        if tokens.is_empty() {
            return false;
        }
        match self.trained.get(key).copied() {
            Some(current) if current == class => return false,
            Some(current) => self.adjust(tokens, current, false),
            None => {}
        }
        self.adjust(tokens, class, true);
        self.trained.insert(key.to_string(), class);
        true
    }

    pub fn trained(&self, key: &str) -> Option<Class> {
        self.trained.get(key).copied()
    }

    pub(crate) fn train_first(
        &mut self,
        account: &Account,
        blocked: &BTreeSet<String>,
        junk: &[Message],
        inbox: &[Message],
        now: DateTime<Utc>,
    ) {
        let theirs = |message: &Message| {
            !message
                .from
                .as_ref()
                .is_some_and(|from| account.owns(&from.address))
        };
        for message in junk.iter().filter(|message| theirs(message)) {
            self.train_new(message, Class::Junk);
        }
        let warned = warnings::sender_warned(inbox, account);
        for (message, warned) in inbox.iter().zip(warned) {
            let blocked = message
                .from
                .as_ref()
                .is_some_and(|from| blocked.contains(&from.address.to_lowercase()));
            let settled = message.arrived.is_some_and(|at| now - at >= SETTLED);
            if theirs(message) && !warned && !blocked && settled {
                self.train_new(message, Class::Good);
            }
        }
    }

    fn train_new(&mut self, message: &Message, class: Class) {
        let key = message.junk_key();
        if !self.trained.contains_key(&key) {
            self.train(&key, &message.junk_tokens, class);
        }
    }

    #[cfg(test)]
    pub(crate) fn count(&self, class: Class) -> u32 {
        match class {
            Class::Junk => self.junk,
            Class::Good => self.good,
        }
    }

    pub fn ready(&self) -> bool {
        self.junk >= MIN_TRAINED && self.good >= MIN_TRAINED
    }

    pub fn score(&self, tokens: &[String]) -> f64 {
        let mut strengths: Vec<(&str, f64)> = Vec::new();
        for token in tokens {
            let Some(&(junk, good)) = self.counts.get(token) else {
                continue;
            };
            let seen = junk + good;
            let in_junk = f64::from(junk) / f64::from(self.junk.max(1));
            let in_good = f64::from(good) / f64::from(self.good.max(1));
            if seen == 0 || in_junk + in_good == 0.0 {
                continue;
            }
            let probability = in_junk / (in_junk + in_good);
            let seen = f64::from(seen);
            let adjusted = (STRENGTH * UNKNOWN + seen * probability) / (STRENGTH + seen);
            if (adjusted - 0.5).abs() >= MIN_STRENGTH {
                strengths.push((token, adjusted));
            }
        }
        strengths.sort_by(|a, b| {
            (b.1 - 0.5)
                .abs()
                .total_cmp(&(a.1 - 0.5).abs())
                .then_with(|| a.0.cmp(b.0))
        });
        strengths.truncate(MOST_TOKENS);
        if strengths.is_empty() {
            return 0.5;
        }
        let degrees = 2 * strengths.len();
        let log_good: f64 = strengths.iter().map(|&(_, f)| (1.0 - f).ln()).sum();
        let log_junk: f64 = strengths.iter().map(|&(_, f)| f.ln()).sum();
        let junk_evidence = 1.0 - chi_square_tail(-2.0 * log_good, degrees);
        let good_evidence = 1.0 - chi_square_tail(-2.0 * log_junk, degrees);
        (junk_evidence - good_evidence + 1.0) / 2.0
    }

    pub fn judges_junk(&self, key: &str, tokens: &[String]) -> bool {
        self.ready()
            && self.trained(key) != Some(Class::Good)
            && self.score(tokens) >= JUNK_THRESHOLD
    }

    fn adjust(&mut self, tokens: &[String], class: Class, add: bool) {
        let total = match class {
            Class::Junk => &mut self.junk,
            Class::Good => &mut self.good,
        };
        *total = if add {
            *total + 1
        } else {
            total.saturating_sub(1)
        };
        for token in tokens {
            let counts = self.counts.entry(token.clone()).or_default();
            let count = match class {
                Class::Junk => &mut counts.0,
                Class::Good => &mut counts.1,
            };
            *count = if add {
                *count + 1
            } else {
                count.saturating_sub(1)
            };
            if *counts == (0, 0) {
                self.counts.remove(token);
            }
        }
    }
}

fn chi_square_tail(x2: f64, degrees: usize) -> f64 {
    let half = x2 / 2.0;
    let mut term = (-half).exp();
    let mut sum = term;
    for i in 1..degrees / 2 {
        term *= half / i as f64;
        sum += term;
    }
    sum.min(1.0)
}

pub fn message_key(
    message_id: Option<&str>,
    from: Option<&str>,
    date: DateTime<Utc>,
    subject: &str,
) -> String {
    if let Some(id) = message_id {
        return format!("id:{id}");
    }
    let identity = format!(
        "{}\n{}\n{subject}",
        from.unwrap_or_default().to_lowercase(),
        date.timestamp()
    );
    format!("sha256:{}", hex(&Sha256::digest(identity.as_bytes())))
}

pub const ENTITIES: &[(&str, char)] = &[
    ("AElig", '\u{c6}'),
    ("Aacute", '\u{c1}'),
    ("Acirc", '\u{c2}'),
    ("Agrave", '\u{c0}'),
    ("Alpha", '\u{391}'),
    ("Aring", '\u{c5}'),
    ("Atilde", '\u{c3}'),
    ("Auml", '\u{c4}'),
    ("Beta", '\u{392}'),
    ("Ccedil", '\u{c7}'),
    ("Chi", '\u{3a7}'),
    ("Dagger", '\u{2021}'),
    ("Delta", '\u{394}'),
    ("ETH", '\u{d0}'),
    ("Eacute", '\u{c9}'),
    ("Ecirc", '\u{ca}'),
    ("Egrave", '\u{c8}'),
    ("Epsilon", '\u{395}'),
    ("Eta", '\u{397}'),
    ("Euml", '\u{cb}'),
    ("Gamma", '\u{393}'),
    ("Iacute", '\u{cd}'),
    ("Icirc", '\u{ce}'),
    ("Igrave", '\u{cc}'),
    ("Iota", '\u{399}'),
    ("Iuml", '\u{cf}'),
    ("Kappa", '\u{39a}'),
    ("Lambda", '\u{39b}'),
    ("Mu", '\u{39c}'),
    ("Ntilde", '\u{d1}'),
    ("Nu", '\u{39d}'),
    ("OElig", '\u{152}'),
    ("Oacute", '\u{d3}'),
    ("Ocirc", '\u{d4}'),
    ("Ograve", '\u{d2}'),
    ("Omega", '\u{3a9}'),
    ("Omicron", '\u{39f}'),
    ("Oslash", '\u{d8}'),
    ("Otilde", '\u{d5}'),
    ("Ouml", '\u{d6}'),
    ("Phi", '\u{3a6}'),
    ("Pi", '\u{3a0}'),
    ("Prime", '\u{2033}'),
    ("Psi", '\u{3a8}'),
    ("Rho", '\u{3a1}'),
    ("Scaron", '\u{160}'),
    ("Sigma", '\u{3a3}'),
    ("THORN", '\u{de}'),
    ("Tau", '\u{3a4}'),
    ("Theta", '\u{398}'),
    ("Uacute", '\u{da}'),
    ("Ucirc", '\u{db}'),
    ("Ugrave", '\u{d9}'),
    ("Upsilon", '\u{3a5}'),
    ("Uuml", '\u{dc}'),
    ("Xi", '\u{39e}'),
    ("Yacute", '\u{dd}'),
    ("Yuml", '\u{178}'),
    ("Zeta", '\u{396}'),
    ("aacute", '\u{e1}'),
    ("acirc", '\u{e2}'),
    ("acute", '\u{b4}'),
    ("aelig", '\u{e6}'),
    ("agrave", '\u{e0}'),
    ("alefsym", '\u{2135}'),
    ("alpha", '\u{3b1}'),
    ("amp", '&'),
    ("and", '\u{2227}'),
    ("ang", '\u{2220}'),
    ("apos", '\''),
    ("aring", '\u{e5}'),
    ("asymp", '\u{2248}'),
    ("atilde", '\u{e3}'),
    ("auml", '\u{e4}'),
    ("bdquo", '\u{201e}'),
    ("beta", '\u{3b2}'),
    ("brvbar", '\u{a6}'),
    ("bull", '\u{2022}'),
    ("cap", '\u{2229}'),
    ("ccedil", '\u{e7}'),
    ("cedil", '\u{b8}'),
    ("cent", '\u{a2}'),
    ("chi", '\u{3c7}'),
    ("circ", '\u{2c6}'),
    ("clubs", '\u{2663}'),
    ("cong", '\u{2245}'),
    ("copy", '\u{a9}'),
    ("crarr", '\u{21b5}'),
    ("cup", '\u{222a}'),
    ("curren", '\u{a4}'),
    ("dArr", '\u{21d3}'),
    ("dagger", '\u{2020}'),
    ("darr", '\u{2193}'),
    ("deg", '\u{b0}'),
    ("delta", '\u{3b4}'),
    ("diams", '\u{2666}'),
    ("divide", '\u{f7}'),
    ("eacute", '\u{e9}'),
    ("ecirc", '\u{ea}'),
    ("egrave", '\u{e8}'),
    ("empty", '\u{2205}'),
    ("emsp", '\u{2003}'),
    ("ensp", '\u{2002}'),
    ("epsilon", '\u{3b5}'),
    ("equiv", '\u{2261}'),
    ("eta", '\u{3b7}'),
    ("eth", '\u{f0}'),
    ("euml", '\u{eb}'),
    ("euro", '\u{20ac}'),
    ("exist", '\u{2203}'),
    ("fnof", '\u{192}'),
    ("forall", '\u{2200}'),
    ("frac12", '\u{bd}'),
    ("frac14", '\u{bc}'),
    ("frac34", '\u{be}'),
    ("frasl", '\u{2044}'),
    ("gamma", '\u{3b3}'),
    ("ge", '\u{2265}'),
    ("gt", '>'),
    ("hArr", '\u{21d4}'),
    ("harr", '\u{2194}'),
    ("hearts", '\u{2665}'),
    ("hellip", '\u{2026}'),
    ("iacute", '\u{ed}'),
    ("icirc", '\u{ee}'),
    ("iexcl", '\u{a1}'),
    ("igrave", '\u{ec}'),
    ("image", '\u{2111}'),
    ("infin", '\u{221e}'),
    ("int", '\u{222b}'),
    ("iota", '\u{3b9}'),
    ("iquest", '\u{bf}'),
    ("isin", '\u{2208}'),
    ("iuml", '\u{ef}'),
    ("kappa", '\u{3ba}'),
    ("lArr", '\u{21d0}'),
    ("lambda", '\u{3bb}'),
    ("lang", '\u{2329}'),
    ("laquo", '\u{ab}'),
    ("larr", '\u{2190}'),
    ("lceil", '\u{2308}'),
    ("ldquo", '\u{201c}'),
    ("le", '\u{2264}'),
    ("lfloor", '\u{230a}'),
    ("lowast", '\u{2217}'),
    ("loz", '\u{25ca}'),
    ("lrm", '\u{200e}'),
    ("lsaquo", '\u{2039}'),
    ("lsquo", '\u{2018}'),
    ("lt", '<'),
    ("macr", '\u{af}'),
    ("mdash", '\u{2014}'),
    ("micro", '\u{b5}'),
    ("middot", '\u{b7}'),
    ("minus", '\u{2212}'),
    ("mu", '\u{3bc}'),
    ("nabla", '\u{2207}'),
    ("nbsp", '\u{a0}'),
    ("ndash", '\u{2013}'),
    ("ne", '\u{2260}'),
    ("ni", '\u{220b}'),
    ("not", '\u{ac}'),
    ("notin", '\u{2209}'),
    ("nsub", '\u{2284}'),
    ("ntilde", '\u{f1}'),
    ("nu", '\u{3bd}'),
    ("oacute", '\u{f3}'),
    ("ocirc", '\u{f4}'),
    ("oelig", '\u{153}'),
    ("ograve", '\u{f2}'),
    ("oline", '\u{203e}'),
    ("omega", '\u{3c9}'),
    ("omicron", '\u{3bf}'),
    ("oplus", '\u{2295}'),
    ("or", '\u{2228}'),
    ("ordf", '\u{aa}'),
    ("ordm", '\u{ba}'),
    ("oslash", '\u{f8}'),
    ("otilde", '\u{f5}'),
    ("otimes", '\u{2297}'),
    ("ouml", '\u{f6}'),
    ("para", '\u{b6}'),
    ("part", '\u{2202}'),
    ("permil", '\u{2030}'),
    ("perp", '\u{22a5}'),
    ("phi", '\u{3c6}'),
    ("pi", '\u{3c0}'),
    ("piv", '\u{3d6}'),
    ("plusmn", '\u{b1}'),
    ("pound", '\u{a3}'),
    ("prime", '\u{2032}'),
    ("prod", '\u{220f}'),
    ("prop", '\u{221d}'),
    ("psi", '\u{3c8}'),
    ("quot", '"'),
    ("rArr", '\u{21d2}'),
    ("radic", '\u{221a}'),
    ("rang", '\u{232a}'),
    ("raquo", '\u{bb}'),
    ("rarr", '\u{2192}'),
    ("rceil", '\u{2309}'),
    ("rdquo", '\u{201d}'),
    ("real", '\u{211c}'),
    ("reg", '\u{ae}'),
    ("rfloor", '\u{230b}'),
    ("rho", '\u{3c1}'),
    ("rlm", '\u{200f}'),
    ("rsaquo", '\u{203a}'),
    ("rsquo", '\u{2019}'),
    ("sbquo", '\u{201a}'),
    ("scaron", '\u{161}'),
    ("sdot", '\u{22c5}'),
    ("sect", '\u{a7}'),
    ("shy", '\u{ad}'),
    ("sigma", '\u{3c3}'),
    ("sigmaf", '\u{3c2}'),
    ("sim", '\u{223c}'),
    ("spades", '\u{2660}'),
    ("sub", '\u{2282}'),
    ("sube", '\u{2286}'),
    ("sum", '\u{2211}'),
    ("sup", '\u{2283}'),
    ("sup1", '\u{b9}'),
    ("sup2", '\u{b2}'),
    ("sup3", '\u{b3}'),
    ("supe", '\u{2287}'),
    ("szlig", '\u{df}'),
    ("tau", '\u{3c4}'),
    ("there4", '\u{2234}'),
    ("theta", '\u{3b8}'),
    ("thetasym", '\u{3d1}'),
    ("thinsp", '\u{2009}'),
    ("thorn", '\u{fe}'),
    ("tilde", '\u{2dc}'),
    ("times", '\u{d7}'),
    ("trade", '\u{2122}'),
    ("uArr", '\u{21d1}'),
    ("uacute", '\u{fa}'),
    ("uarr", '\u{2191}'),
    ("ucirc", '\u{fb}'),
    ("ugrave", '\u{f9}'),
    ("uml", '\u{a8}'),
    ("upsih", '\u{3d2}'),
    ("upsilon", '\u{3c5}'),
    ("uuml", '\u{fc}'),
    ("weierp", '\u{2118}'),
    ("xi", '\u{3be}'),
    ("yacute", '\u{fd}'),
    ("yen", '\u{a5}'),
    ("yuml", '\u{ff}'),
    ("zeta", '\u{3b6}'),
    ("zwj", '\u{200d}'),
    ("zwnj", '\u{200c}'),
];

#[cfg(test)]
mod tests {
    use super::*;

    fn facts(text: &str) -> Facts {
        Facts {
            from: None,
            reply_to: None,
            subject: String::new(),
            text: text.to_string(),
            html: false,
            list: false,
            attachment_groups: Vec::new(),
            spam_flag: false,
            spam_score: None,
        }
    }

    fn has(tokens: &[String], token: &str) -> bool {
        tokens.iter().any(|candidate| candidate == token)
    }

    fn header(name: &str, value: &str) -> Vec<(String, String)> {
        vec![(name.to_string(), value.to_string())]
    }

    fn strings(words: &[&str]) -> Vec<String> {
        words.iter().map(|word| word.to_string()).collect()
    }

    fn trained_filter(junk: usize, good: usize) -> Filter {
        let mut filter = Filter::default();
        for i in 0..junk {
            filter.train(
                &format!("j{i}"),
                &strings(&["viagra", "cheap"]),
                Class::Junk,
            );
        }
        for i in 0..good {
            filter.train(
                &format!("g{i}"),
                &strings(&["meeting", "agenda"]),
                Class::Good,
            );
        }
        filter
    }

    #[test]
    fn an_unready_filter_judges_nothing() {
        let filter = trained_filter(19, 50);
        assert!(!filter.ready());
        assert!(!filter.judges_junk("new", &strings(&["viagra", "cheap"])));
    }

    #[test]
    fn a_trained_filter_scores_junk_words_high_and_good_words_low() {
        let filter = trained_filter(20, 20);
        assert!(filter.ready());
        assert!(filter.score(&strings(&["viagra", "cheap"])) > 0.99);
        assert!(filter.score(&strings(&["meeting", "agenda"])) < 0.01);
        assert_eq!(filter.score(&[]), 0.5);
        assert!(filter.judges_junk("new", &strings(&["viagra", "cheap"])));
    }

    #[test]
    fn scoring_matches_the_reference_value() {
        let mut filter = Filter {
            junk: 2,
            good: 2,
            ..Filter::default()
        };
        filter.counts.insert("a".to_string(), (2, 0));
        filter.counts.insert("b".to_string(), (1, 1));
        filter.counts.insert("c".to_string(), (0, 1));
        let score = filter.score(&strings(&["a", "b", "c"]));
        assert!((score - 0.5750990617610359).abs() < 1e-12, "{score}");
    }

    #[test]
    fn training_twice_changes_nothing() {
        let mut filter = trained_filter(1, 1);
        let before = serde_json::to_value(&filter).unwrap();
        assert!(!filter.train("j0", &strings(&["viagra", "cheap"]), Class::Junk));
        assert_eq!(serde_json::to_value(&filter).unwrap(), before);
    }

    #[test]
    fn a_message_without_tokens_is_not_trained() {
        let mut filter = trained_filter(1, 1);
        let before = serde_json::to_value(&filter).unwrap();
        assert!(!filter.train("k", &[], Class::Junk));
        assert!(!filter.train("g0", &[], Class::Junk));
        assert_eq!(filter.trained("k"), None);
        assert_eq!(filter.trained("g0"), Some(Class::Good));
        assert_eq!(serde_json::to_value(&filter).unwrap(), before);
    }

    #[test]
    fn retraining_moves_a_message_between_classes() {
        let mut filter = trained_filter(20, 20);
        let tokens = strings(&["viagra", "newword"]);
        let mut expected = filter.clone();
        assert!(expected.train("k", &tokens, Class::Good));
        assert!(filter.train("k", &tokens, Class::Junk));
        assert!(filter.train("k", &tokens, Class::Good));
        assert_eq!(filter.trained("k"), Some(Class::Good));
        assert_eq!(filter.junk, expected.junk);
        assert_eq!(filter.good, expected.good);
        assert_eq!(filter.counts, expected.counts);
        assert_eq!(filter.counts["viagra"], (20, 1));
    }

    #[test]
    fn a_message_trained_good_is_never_judged_junk() {
        let mut filter = trained_filter(20, 20);
        let tokens = strings(&["viagra", "cheap"]);
        assert!(filter.judges_junk("k", &tokens));
        filter.train("k", &tokens, Class::Good);
        assert!(!filter.judges_junk("k", &tokens));
    }

    #[test]
    fn a_message_without_an_id_is_keyed_by_sender_date_and_subject() {
        let date = DateTime::from_timestamp(1_700_000_000, 0).unwrap();
        assert_eq!(message_key(Some("<a@b>"), None, date, "Hi"), "id:<a@b>");
        let key = message_key(None, Some("Ann@Example.com"), date, "Hi");
        assert_eq!(key, message_key(None, Some("ann@example.com"), date, "Hi"));
        assert_ne!(key, message_key(None, Some("ann@example.com"), date, "Ho"));
        assert!(key.starts_with("sha256:"));
        assert_eq!(key.len(), "sha256:".len() + 64);
    }

    #[test]
    fn the_filter_round_trips_through_json() {
        let filter = trained_filter(20, 20);
        let json = serde_json::to_string(&filter).unwrap();
        let back: Filter = serde_json::from_str(&json).unwrap();
        assert_eq!(back.junk, filter.junk);
        assert_eq!(back.counts, filter.counts);
        assert_eq!(back.trained, filter.trained);
        assert_eq!(
            back.score(&strings(&["viagra"])),
            filter.score(&strings(&["viagra"]))
        );
    }

    #[test]
    fn words_are_lowercased_runs_of_letters_and_digits_three_to_twenty_four_long() {
        let found = tokens(&facts("Hi Größe 2024 ab x"));
        assert_eq!(found, vec!["2024", "größe"]);
    }

    #[test]
    fn a_run_over_twenty_four_becomes_long_and_its_first_four() {
        let found = tokens(&facts(&"a".repeat(30)));
        assert_eq!(found, vec!["long:aaaa"]);
        let found = tokens(&facts(&"a".repeat(24)));
        assert_eq!(found, vec!["a".repeat(24)]);
    }

    #[test]
    fn a_web_address_becomes_its_registrable_domain_and_its_words_are_dropped() {
        let found = tokens(&facts("see https://track.mail.example.co.uk/x/abcdef now"));
        assert_eq!(found, vec!["now", "see", "url:example.co.uk"]);
    }

    #[test]
    fn header_tokens() {
        let found = tokens(&Facts {
            from: Some("Ann@Shop.Example.com".to_string()),
            reply_to: Some("x@other.net".to_string()),
            subject: "Big Sale today".to_string(),
            html: true,
            list: true,
            attachment_groups: vec!["program".to_string()],
            ..facts("")
        });
        let expected = [
            "attachment:program",
            "from-domain:example.com",
            "from:ann@shop.example.com",
            "html:yes",
            "list:yes",
            "reply-to-domain:other.net",
            "subject:big",
            "subject:sale",
            "subject:today",
        ];
        assert_eq!(found, expected);
    }

    #[test]
    fn an_empty_or_bare_address_gives_no_domain_token() {
        let empty = tokens(&Facts {
            from: Some("  ".to_string()),
            reply_to: Some(String::new()),
            ..facts("")
        });
        assert!(empty.is_empty());
        let bare = tokens(&Facts {
            from: Some("Bare".to_string()),
            reply_to: Some("other".to_string()),
            ..facts("")
        });
        assert_eq!(bare, vec!["from:bare"]);
    }

    #[test]
    fn reply_to_in_the_same_domain_gives_no_token() {
        let found = tokens(&Facts {
            from: Some("ann@news.example.com".to_string()),
            reply_to: Some("help@example.com".to_string()),
            ..facts("")
        });
        assert!(
            !found
                .iter()
                .any(|token| token.starts_with("reply-to-domain:"))
        );
    }

    #[test]
    fn spam_flag_and_high_score_are_tokens() {
        let found = tokens(&Facts {
            spam_flag: true,
            spam_score: Some(5.0),
            ..facts("")
        });
        assert!(has(&found, "spam-flag:yes") && has(&found, "spam-score:high"));
        let found = tokens(&Facts {
            spam_score: Some(4.9),
            ..facts("")
        });
        assert!(found.is_empty());
    }

    #[test]
    fn spam_facts_read_status_score_and_level() {
        let status = header("X-Spam-Status", "Yes, score=7.2 required=5.0");
        assert_eq!(spam_facts(&status), (false, Some(7.2)));
        let negative = header("x-spam-status", "No, score=-1.5 required=5.0");
        assert_eq!(spam_facts(&negative), (false, Some(-1.5)));
        assert_eq!(
            spam_facts(&header("X-Spam-Score", "6.1")),
            (false, Some(6.1))
        );
        assert_eq!(
            spam_facts(&header("X-Spam-Level", "******")),
            (false, Some(6.0))
        );
        assert_eq!(spam_facts(&header("X-Spam-Flag", "yes")), (true, None));
        let both = [status, header("X-Spam-Score", "1.0")].concat();
        assert_eq!(spam_facts(&both), (false, Some(7.2)));
        assert_eq!(spam_facts(&[]), (false, None));
    }

    #[test]
    fn html_drops_script_style_and_comments_and_decodes_entities() {
        let text = filter_text(
            "<style>.zz{}</style><script>evilword()</script><!-- hidden --><p>caf&eacute; &amp; more</p>",
            true,
        );
        assert!(text.contains("café & more"));
        for dropped in ["evilword", "hidden", "zz"] {
            assert!(!text.contains(dropped));
        }
        let found = tokens(&facts(&text));
        assert!(has(&found, "café") && has(&found, "more"));
    }

    #[test]
    fn html_keeps_link_and_image_addresses() {
        let text = filter_text(
            r#"<a href="https://a.example.com/q?x=1&amp;y=2">go</a><img src="https://img.other.net/p.png">"#,
            true,
        );
        assert!(text.contains("https://a.example.com/q?x=1&y=2"));
        let found = tokens(&facts(&text));
        assert!(has(&found, "url:example.com") && has(&found, "url:other.net"));
    }

    #[test]
    fn html_appends_only_web_addresses_in_order_of_appearance() {
        let text = filter_text(
            "<a href='mailto:x@y.com'>m</a><A HREF=HTTP://First.example.com/a class=x>1</A><img alt=\"a>b\" src='https://second.example.net/p'>",
            true,
        );
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(
            lines[1..],
            ["HTTP://First.example.com/a", "https://second.example.net/p"]
        );
        assert!(!text.contains("mailto"));
    }

    #[test]
    fn a_link_inside_the_first_cap_survives_a_long_body() {
        let body = format!(
            "<a href=\"https://a.example.com/q\">x</a><p>{}</p>",
            "word ".repeat(10_000)
        );
        let text = filter_text(&body, true);
        assert!(has(&tokens(&facts(&text)), "url:example.com"));
    }

    #[test]
    fn markup_is_cut_at_its_own_cap_before_it_is_stripped() {
        let body = format!(
            "{}<a href=\"https://late.example.com/\">x</a>",
            "<b>".repeat(MARKUP_CAP / 3)
        );
        assert!(!filter_text(&body, true).contains("late.example"));
    }

    #[test]
    fn text_after_a_long_comment_is_read() {
        let body = format!(
            "<!-- {} --><p>Verify your password</p>",
            "padding ".repeat(20_000)
        );
        let found = tokens(&facts(&filter_text(&body, true)));
        assert!(has(&found, "password") && !has(&found, "padding"));
    }

    #[test]
    fn stripped_text_is_cut_at_the_text_cap() {
        let body = format!("<p>{}</p>", "é".repeat(40 * 1024));
        let text = filter_text(&body, true);
        assert!(text.len() <= TEXT_CAP && text.len() > TEXT_CAP - 4);
    }

    #[test]
    fn hidden_content_is_dropped() {
        let text = filter_text(
            "<p>keep<span style=\"font-size: 0px\">gone</span>here</p>\
             <div hidden>away</div><font style=\"display: NONE !important\">nope</font>\
             <b style=\"visibility:hidden\">unseen</b><i style=\"opacity:0\">faded</i>\
             <u style=\"font-size:0pt\">tiny</u><u style=\"font-size:0.5px\">small</u>",
            true,
        );
        for kept in ["keep", "here", "small"] {
            assert!(text.contains(kept), "{kept}");
        }
        for dropped in ["gone", "away", "nope", "unseen", "faded", "tiny"] {
            assert!(!text.contains(dropped), "{dropped}");
        }
    }

    #[test]
    fn a_hidden_element_ends_at_its_matching_end_tag() {
        let text = filter_text(
            "<div style=\"display:none\"><div>inner</div>still</div>after",
            true,
        );
        assert!(text.contains("after"));
        assert!(!text.contains("inner") && !text.contains("still"));
    }

    #[test]
    fn a_hidden_element_never_closed_hides_nothing() {
        let text = filter_text("<p style=\"display:none\">shown<p>more</p>", true);
        assert!(text.contains("shown") && text.contains("more"));
        let text = filter_text("<div><span hidden>kept</div>too</span>", true);
        assert!(text.contains("kept") && text.contains("too"));
    }

    #[test]
    fn a_hidden_element_drops_its_addresses_but_a_hidden_void_element_keeps_its_own() {
        let text = filter_text(
            "<div hidden><a href=\"https://inside.example.com/\">x</a></div>\
             <a hidden href=\"https://own.example.org/\">y</a>\
             <img hidden src=\"https://pixel.example.net/p.gif\">",
            true,
        );
        assert!(!text.contains("inside.example") && !text.contains("own.example"));
        assert!(text.contains("pixel.example.net"));
    }

    #[test]
    fn letters_split_by_hidden_text_and_format_characters_form_one_word() {
        let html = "W<font style=\"font-size: 0px;\">M.anderson&#8204;</font>e\
                    <font style=\"font-size: 0px;\">M.anderson&#8204;</font>bmail";
        let found = tokens(&facts(&filter_text(html, true)));
        assert_eq!(found, vec!["webmail"]);
        let found = tokens(&facts("W\u{200C}e\u{200B}b\u{00AD}mail pass\u{2060}word"));
        assert_eq!(found, vec!["password", "webmail"]);
    }

    #[test]
    fn a_tag_splits_words_and_short_pieces_are_dropped() {
        let text = filter_text("Sa<b>le</b> Sale<br>Big", true);
        let found = tokens(&facts(&text));
        assert_eq!(found, vec!["big", "sale"]);
    }

    #[test]
    fn an_unclosed_comment_drops_the_rest_and_other_markup_is_dropped() {
        assert_eq!(filter_text("keep<!-- gone <p>more", true).trim(), "keep");
        assert_eq!(filter_text("a<!doctype html>b<?xml x?>c", true), "abc");
        assert_eq!(filter_text("1 < 2 and <3", true), "1 < 2 and <3");
    }

    #[test]
    fn script_and_style_end_at_their_closing_tag_in_any_case() {
        let text = filter_text("<SCRIPT>a<b>zzzzz</Script>shown<style>qqqqq", true);
        assert!(text.contains("shown") && !text.contains("zzzzz") && !text.contains("qqqqq"));
    }

    #[test]
    fn entities_decode_by_name_and_number_and_others_stay_literal() {
        let text = filter_text(
            "&eacute; &#233; &#xE9; &#0; &#x110000; &bogus; &amp &Eacute; &apos;",
            true,
        );
        assert_eq!(
            text,
            "\u{e9} \u{e9} \u{e9} \u{fffd} \u{fffd} &bogus; &amp \u{c9} '"
        );
    }

    #[test]
    fn the_entity_table_is_the_html_401_set_and_apos() {
        assert_eq!(ENTITIES.len(), 253);
    }

    #[test]
    fn lowercasing_is_per_character() {
        let found = tokens(&facts("ΟΔΥΣΣΕΑΣ"));
        assert_eq!(found, vec!["οδυσσεασ"]);
        let found = tokens(&facts("ABΣ"));
        assert_eq!(found, vec!["abσ"]);
    }

    #[test]
    fn a_web_address_is_found_in_any_case_and_trailing_punctuation_is_dropped() {
        let found = tokens(&facts("HTTPS://Example.COM/x"));
        assert_eq!(found, vec!["url:example.com"]);
        let found = tokens(&facts("(see https://example.com)."));
        assert_eq!(found, vec!["see", "url:example.com"]);
    }

    #[test]
    fn an_address_without_a_domain_gives_no_token_and_its_words_go() {
        let found = tokens(&facts("go https://[bad/words now"));
        assert_eq!(found, vec!["now"]);
        let found = tokens(&facts("go http:// stuff"));
        assert_eq!(found, vec!["stuff"]);
    }

    #[test]
    fn spam_score_header_takes_only_a_plain_number() {
        assert_eq!(
            spam_facts(&header("X-Spam-Score", "-2.5")),
            (false, Some(-2.5))
        );
        assert_eq!(spam_facts(&header("X-Spam-Score", "1e3")), (false, None));
        assert_eq!(spam_facts(&header("X-Spam-Score", "1.2.3")), (false, None));
        assert_eq!(spam_facts(&header("X-Spam-Score", "NaN")), (false, None));
    }

    #[test]
    fn text_is_cut_at_the_cap_on_a_character_boundary() {
        let cut = filter_text(&"é".repeat(20 * 1024), false);
        assert!(cut.len() <= TEXT_CAP && cut.len() > TEXT_CAP - 2 && cut.chars().all(|c| c == 'é'));
        let cut = filter_text(&format!("<p>{}</p>", "é".repeat(20 * 1024)), true);
        assert!(cut.len() <= TEXT_CAP);
    }
}
