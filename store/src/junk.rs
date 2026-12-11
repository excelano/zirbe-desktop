// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::cell::{Cell, RefCell};

use html5ever::tendril::StrTendril;
use html5ever::tokenizer::states::RawKind;
use html5ever::tokenizer::{
    BufferQueue, CharacterTokens, StartTag, TagToken, Token, TokenSink, TokenSinkResult, Tokenizer,
    TokenizerOpts,
};

use crate::host;

pub(crate) const TEXT_CAP: usize = 32 * 1024;
pub(crate) const WORD_LENGTHS: std::ops::RangeInclusive<usize> = 3..=24;
pub(crate) const LONG_PREFIX_CHARS: usize = 4;
pub(crate) const SPAM_SCORE_HIGH: f64 = 5.0;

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

#[derive(Default)]
struct Reader {
    text: RefCell<String>,
    addresses: RefCell<Vec<String>>,
    hidden: Cell<bool>,
}

impl TokenSink for Reader {
    type Handle = ();

    fn process_token(&self, token: Token, _line: u64) -> TokenSinkResult<()> {
        match token {
            CharacterTokens(characters) if !self.hidden.get() => {
                self.text.borrow_mut().push_str(&characters);
            }
            TagToken(tag) => {
                self.text.borrow_mut().push(' ');
                self.hidden.set(false);
                if tag.kind == StartTag {
                    for attribute in &tag.attrs {
                        if matches!(&*attribute.name.local, "href" | "src") {
                            self.addresses
                                .borrow_mut()
                                .push(attribute.value.to_string());
                        }
                    }
                    return match &*tag.name {
                        "script" => {
                            self.hidden.set(true);
                            TokenSinkResult::RawData(RawKind::ScriptData)
                        }
                        "style" | "xmp" | "iframe" | "noembed" | "noframes" => {
                            self.hidden.set(true);
                            TokenSinkResult::RawData(RawKind::Rawtext)
                        }
                        "title" | "textarea" => TokenSinkResult::RawData(RawKind::Rcdata),
                        "plaintext" => TokenSinkResult::Plaintext,
                        _ => TokenSinkResult::Continue,
                    };
                }
            }
            _ => {}
        }
        TokenSinkResult::Continue
    }
}

pub fn filter_text(part: &str, html: bool) -> String {
    if !html {
        return cut(part.to_string());
    }
    let queue = BufferQueue::default();
    queue.push_back(StrTendril::from_slice(part));
    let tokenizer = Tokenizer::new(Reader::default(), TokenizerOpts::default());
    let _ = tokenizer.feed(&queue);
    tokenizer.end();
    let Reader {
        text, addresses, ..
    } = tokenizer.sink;
    let mut text = text.into_inner();
    for address in addresses.into_inner() {
        text.push('\n');
        text.push_str(&address);
    }
    cut(text)
}

fn cut(mut text: String) -> String {
    if text.len() > TEXT_CAP {
        let mut end = TEXT_CAP;
        while !text.is_char_boundary(end) {
            end -= 1;
        }
        text.truncate(end);
    }
    text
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
        .or_else(|| header("X-Spam-Score").and_then(|value| value.parse().ok()))
        .or_else(|| header("X-Spam-Level").map(|value| value.matches('*').count() as f64));
    (flag, score)
}

fn status_score(status: &str) -> Option<f64> {
    let (_, rest) = status.split_once("score=")?;
    let end = rest
        .find(|c: char| !(c.is_ascii_digit() || matches!(c, '-' | '+' | '.')))
        .unwrap_or(rest.len());
    rest[..end].parse().ok()
}

pub fn tokens(facts: &Facts) -> Vec<String> {
    let mut tokens = Vec::new();
    let from_domain = facts.from.as_deref().map(host::address_domain);
    if let Some(from) = &facts.from {
        tokens.push(format!("from:{}", from.trim().to_lowercase()));
    }
    if let Some(domain) = &from_domain {
        tokens.push(format!("from-domain:{domain}"));
    }
    if let Some(reply_to) = &facts.reply_to {
        let domain = host::address_domain(reply_to);
        if from_domain.as_ref() != Some(&domain) {
            tokens.push(format!("reply-to-domain:{domain}"));
        }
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
        tokens.push(format!("url:{}", address_domain(&address[..end])));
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
    ["http://", "https://"]
        .iter()
        .filter_map(|scheme| text.find(scheme))
        .min()
}

fn address_domain(address: &str) -> String {
    url::Url::parse(address)
        .ok()
        .and_then(|url| url.host_str().map(str::to_lowercase))
        .map(|host| host::registrable(&host).unwrap_or(host))
        .unwrap_or_default()
}

fn words(text: &str, mut each: impl FnMut(String)) {
    for run in text
        .split(|c: char| !c.is_alphanumeric())
        .filter(|run| !run.is_empty())
    {
        let lowered = run.to_lowercase();
        let length = lowered.chars().count();
        if WORD_LENGTHS.contains(&length) {
            each(lowered);
        } else if length > *WORD_LENGTHS.end() {
            let first: String = lowered.chars().take(LONG_PREFIX_CHARS).collect();
            each(format!("long:{first}"));
        }
    }
}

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
    fn text_is_cut_at_the_cap_on_a_character_boundary() {
        let cut = filter_text(&"é".repeat(20 * 1024), false);
        assert!(cut.len() <= TEXT_CAP && cut.chars().all(|c| c == 'é'));
        let cut = filter_text(&format!("<p>{}</p>", "é".repeat(20 * 1024)), true);
        assert!(cut.len() <= TEXT_CAP && cut.len() > TEXT_CAP - 2);
    }
}
