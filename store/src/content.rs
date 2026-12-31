// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::borrow::Cow;

use mail_parser::decoders::html::{html_to_text, text_to_html};
use mail_parser::{MessagePart, PartKind, PartRole};

use crate::kinds::{self, Facts, Part};
use crate::model::{Invite, List, Original, Outgoing};

/// Labels that UTF-8 is sent under by mistake. Text in these charsets almost
/// never happens to form valid UTF-8 with anything beyond ASCII in it.
const MISTAKEN_FOR_UTF8: &[&str] = &[
    "us-ascii",
    "ascii",
    "iso-8859-1",
    "latin1",
    "iso-8859-15",
    "windows-1252",
    "cp1252",
];

/// A text part's text, read as UTF-8 when its label is ASCII or Latin-1 but
/// its bytes are valid UTF-8 beyond ASCII.
pub(crate) fn part_text<'m>(part: &MessagePart<'m>) -> Option<Cow<'m, str>> {
    let text = part.text()?;
    let label = part
        .content_type()
        .and_then(|kind| kind.attribute("charset"))
        .unwrap_or("us-ascii")
        .trim()
        .to_ascii_lowercase();
    if !MISTAKEN_FOR_UTF8.contains(&label.as_str()) {
        return Some(text);
    }
    let bytes = part.decoded();
    if bytes.is_ascii() {
        return Some(text);
    }
    Some(String::from_utf8(bytes.into_owned()).map_or(text, Cow::Owned))
}

/// The first part of the text body as text, as `Message::body_text` gives it,
/// then the text written after an inline picture: the later unnamed, inline
/// plain text parts of a `multipart/mixed` message whose first part is one.
pub(crate) fn body_text(message: &mail_parser::Message<'_>) -> Option<String> {
    let part = message.text_body().next()?;
    let first = match part.kind() {
        PartKind::Text => part_text(&part).map(Cow::into_owned),
        PartKind::Html => part_text(&part).map(|html| html_to_text(&html)),
        _ => None,
    }?;
    Some(joined(
        std::iter::once(first).chain(trailing_texts(message)),
    ))
}

fn trailing_texts(message: &mail_parser::Message<'_>) -> Vec<String> {
    let root = message.root_part();
    let mut children = root.children();
    if !root.is_content_type("multipart", "mixed")
        || !children.next().is_some_and(|part| inline_plain_text(&part))
    {
        return Vec::new();
    }
    children
        .filter(|part| {
            inline_plain_text(part)
                && part.raw_body().len() <= crate::mime::TRAILING_TEXT_UP_TO as usize
        })
        .filter_map(|part| part_text(&part).map(Cow::into_owned))
        .collect()
}

fn inline_plain_text(part: &MessagePart<'_>) -> bool {
    part.is_content_type("text", "plain")
        && part.attachment_name().is_none()
        && !part
            .content_disposition()
            .is_some_and(|disposition| disposition.ctype().eq_ignore_ascii_case("attachment"))
}

/// The text the junk filter reads: the first plain text part in MIME order,
/// else the first HTML part, and whether it is HTML.
pub(crate) fn filter_source(message: &mail_parser::Message<'_>) -> (String, bool) {
    let found = |kind: &str| {
        message
            .parts()
            .filter(|part| part.is_content_type("text", kind))
            .filter(|part| {
                part.attachment_name().is_none()
                    && !part.content_disposition().is_some_and(|disposition| {
                        disposition.ctype().eq_ignore_ascii_case("attachment")
                    })
            })
            .find_map(|part| part_text(&part).map(Cow::into_owned))
    };
    match found("plain") {
        Some(text) => (text, false),
        None => (found("html").unwrap_or_default(), true),
    }
}

/// Pieces of body text in order, each trimmed at its end, blank ones left
/// out, a blank line between them.
pub(crate) fn joined(pieces: impl IntoIterator<Item = impl AsRef<str>>) -> String {
    pieces
        .into_iter()
        .map(|piece| piece.as_ref().trim_end().to_string())
        .filter(|piece| !piece.trim().is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The first part of the HTML body as HTML, as `Message::body_html` gives it.
pub(crate) fn body_html(message: &mail_parser::Message<'_>) -> Option<String> {
    let part = message.html_body().next()?;
    match part.kind() {
        PartKind::Html => part_text(&part).map(Cow::into_owned),
        PartKind::Text => part_text(&part).map(|text| text_to_html(&text)),
        _ => None,
    }
}

pub(crate) fn text_of(message: &mail_parser::Message<'_>) -> String {
    if let Some(text) = body_text(message)
        && !text.trim().is_empty()
        && !message
            .text_body()
            .next()
            .is_some_and(|part| part.is_content_type("text", "html"))
    {
        if !markup(&text) {
            return text;
        }
        if !has_html(message) {
            return from_html(&text);
        }
    }
    if let Some(html) = body_html(message) {
        return from_html(&html);
    }
    String::new()
}

/// Whether a plain part is an HTML document sent as text: it opens with a
/// doctype, or with an `html`, `head` or `body` tag.
fn markup(text: &str) -> bool {
    let start: String = text
        .trim_start()
        .chars()
        .take(16)
        .collect::<String>()
        .to_lowercase();
    ["<!doctype html", "<html", "<head", "<body"]
        .iter()
        .any(|opening| start.starts_with(opening))
}

pub(crate) const REACTION_MIME: &str = "text/vnd.google.email-reaction+json";

pub(crate) fn reaction(message: &mail_parser::Message<'_>) -> Option<String> {
    if let Some(value) = message.headers().value("X-Zirbe-Reaction")
        && let Some(text) = value.as_text()
    {
        let text = text.trim();
        let decoded = if text.starts_with("=?") {
            let header = format!("Subject: {text}\r\n\r\n");
            mail_parser::MessageParser::default()
                .parse(header.as_bytes())
                .and_then(|parsed| parsed.subject().map(str::to_string))
                .unwrap_or_else(|| text.to_string())
        } else {
            text.to_string()
        };
        if !decoded.is_empty() {
            return Some(decoded);
        }
    }
    if message.in_reply_to().is_some()
        && let Some(emoji) = standard_reaction(message)
    {
        return Some(emoji);
    }
    message
        .parts()
        .find(|part| part.is_content_type("text", "vnd.google.email-reaction+json"))
        .and_then(|part| part.text().map(|text| text.into_owned()))
        .and_then(|json| serde_json::from_str::<serde_json::Value>(&json).ok())
        .and_then(|value| value.get("emoji")?.as_str().map(str::to_string))
}

fn header_text(message: &mail_parser::Message<'_>, name: &str) -> Option<String> {
    message.headers().get(name).map(|header| {
        String::from_utf8_lossy(header.raw_value())
            .trim()
            .to_ascii_lowercase()
    })
}

fn mime_of(part: &MessagePart<'_>) -> String {
    part.content_type().map_or_else(
        || "text/plain".to_string(),
        |content_type| {
            format!(
                "{}/{}",
                content_type.ctype(),
                content_type.subtype().unwrap_or_default()
            )
            .to_ascii_lowercase()
        },
    )
}

fn attached(part: &MessagePart<'_>) -> bool {
    part.content_disposition()
        .is_some_and(|disposition| disposition.ctype().eq_ignore_ascii_case("attachment"))
}

fn part_of(part: &MessagePart<'_>) -> Option<Part> {
    let mime = mime_of(part);
    let is_body = matches!(mime.as_str(), "text/plain" | "text/html") && !attached(part);
    if part.is_multipart() || is_body || mime == REACTION_MIME {
        return None;
    }
    Some(Part {
        name: part.attachment_name().map(str::to_string),
        embedded: part.content_id().is_some() && !attached(part),
        size: part.decoded_len(),
        method: part
            .content_type()
            .and_then(|content_type| content_type.attribute("method"))
            .map(str::to_ascii_uppercase),
        mime,
    })
}

pub(crate) fn facts(message: &mail_parser::Message<'_>, text: &str) -> Facts {
    let parts: Vec<Part> = message.parts().filter_map(|part| part_of(&part)).collect();
    let root = message.root_part();
    let root_mime = mime_of(&root);
    let smime_type = root
        .content_type()
        .and_then(|content_type| content_type.attribute("smime-type"));
    let precedence = header_text(message, "Precedence");
    let auto_submitted = header_text(message, "Auto-Submitted");
    Facts {
        text: !text.trim().is_empty(),
        html: has_html(message),
        newsletter: message.list_id().is_some()
            || message.headers().get("List-Unsubscribe").is_some()
            || matches!(precedence.as_deref(), Some("bulk" | "list")),
        notice: root_mime == "multipart/report"
            || parts
                .iter()
                .any(|part| part.mime == "message/disposition-notification")
            || auto_submitted.is_some_and(|value| value != "no"),
        encrypted: root_mime == "multipart/encrypted"
            || (kinds::is_smime(&root_mime) && kinds::is_encrypted_smime(smime_type)),
        reaction: reaction(message).is_some(),
        parts,
    }
}

pub(crate) fn invite(message: &mail_parser::Message<'_>) -> Option<Invite> {
    message
        .parts()
        .filter(|part| part.is_content_type("text", "calendar"))
        .find_map(|part| crate::invite::parse(&part_text(&part)?))
}

pub(crate) fn designed(message: &mail_parser::Message<'_>) -> bool {
    let html: String = message
        .html_body()
        .filter(|part| part.is_content_type("text", "html"))
        .filter_map(|part| part_text(&part))
        .collect();
    crate::design::designed(&html)
}

pub(crate) fn has_html(message: &mail_parser::Message<'_>) -> bool {
    message
        .html_body()
        .any(|part| part.is_content_type("text", "html"))
}

fn listed(part: &MessagePart<'_>) -> bool {
    !part.is_inline() || part.attachment_name().is_some()
}

fn name_of(part: &MessagePart<'_>) -> String {
    part.attachment_name().unwrap_or("attachment").to_string()
}

/// The parts a message lists as files. A picture the HTML shows inline by its
/// Content-ID is left out while the message has text to read beside it; with
/// none, the picture is what was sent, so it stays.
fn files<'m>(message: &'m mail_parser::Message<'_>) -> Vec<MessagePart<'m>> {
    let media = message
        .text_body()
        .chain(message.html_body())
        .filter(|part| part.role() == PartRole::MediaBody);
    let mut parts: Vec<MessagePart<'m>> =
        message.attachments().chain(media).filter(listed).collect();
    parts.sort_by_key(MessagePart::id);
    parts.dedup_by_key(|part| part.id());
    let html = body_html(message).unwrap_or_default();
    let inline = |part: &MessagePart<'_>| {
        part.is_inline()
            && part
                .content_id()
                .is_some_and(|id| crate::email::references_cid(&html, id))
    };
    if parts.iter().any(inline) && !text_of(message).trim().is_empty() {
        parts.retain(|part| !inline(part));
    }
    parts
}

#[derive(Clone)]
pub(crate) struct Listed {
    pub name: String,
    pub mime: String,
    pub calendar: bool,
    pub embedded: bool,
}

pub(crate) fn is_calendar_file(mime: &str, name: &str) -> bool {
    matches!(mime, "text/calendar" | "application/ics") || is_ics_name(name)
}

fn is_ics_name(name: &str) -> bool {
    name.to_ascii_lowercase().ends_with(".ics")
}

pub(crate) fn listed_files(message: &mail_parser::Message<'_>) -> Vec<Listed> {
    files(message)
        .iter()
        .map(|part| {
            let name = name_of(part);
            let mime = part.content_type().map_or_else(String::new, |ctype| {
                format!("{}/{}", ctype.ctype(), ctype.subtype().unwrap_or_default())
                    .to_ascii_lowercase()
            });
            Listed {
                calendar: is_calendar_file(&mime, &name),
                name,
                mime,
                embedded: false,
            }
        })
        .collect()
}

/// The listed files that only repeat an invitation's calendar data. A message
/// carrying more than one named .ics file keeps them all, as a second file is
/// not a copy of the first.
pub(crate) fn calendar_files(listed: &[Listed]) -> Vec<usize> {
    let named = listed
        .iter()
        .filter(|file| file.calendar && is_ics_name(&file.name))
        .count();
    if named > 1 {
        return Vec::new();
    }
    (0..listed.len())
        .filter(|&index| listed[index].calendar)
        .collect()
}

pub(crate) fn attachment(raw: &[u8], index: usize, name: &str) -> Option<Vec<u8>> {
    let message = mail_parser::MessageParser::default().parse(raw)?;
    let parts = files(&message);
    let part = parts
        .get(index)
        .filter(|part| name_of(part) == name)
        .or_else(|| parts.iter().find(|part| name_of(part) == name))?;
    Some(part.decoded().into_owned())
}

pub(crate) fn mailing_list(message: &mail_parser::Message<'_>) -> Option<List> {
    let listed = message.list_id()?;
    let first = listed.first()?;
    let id = first
        .address()
        .map(str::trim)
        .filter(|id| !id.is_empty())?
        .trim_matches(['<', '>'])
        .to_ascii_lowercase();
    let name = first
        .name()
        .map(|name| name.trim().trim_matches('"').trim().to_string())
        .filter(|name| !name.is_empty())
        .unwrap_or_else(|| id.clone());
    let post = message
        .headers()
        .get("List-Post")
        .map(|header| String::from_utf8_lossy(header.raw_value()).into_owned())
        .and_then(|value| {
            bracketed(&value)
                .into_iter()
                .find_map(|link| link.strip_prefix("mailto:").map(str::to_string))
        })
        .map(|address| {
            address
                .split('?')
                .next()
                .unwrap_or_default()
                .to_ascii_lowercase()
        })
        .filter(|address| address.contains('@'));
    Some(List { id, name, post })
}

fn standard_reaction(message: &mail_parser::Message<'_>) -> Option<String> {
    let root = message.root_part();
    let part = if root.is_multipart() {
        root.children().next()?
    } else {
        root
    };
    let marked = part
        .content_disposition()
        .is_some_and(|disposition| disposition.ctype().eq_ignore_ascii_case("reaction"));
    (marked && part.is_content_type("text", "plain")).then(|| {
        part.text()
            .unwrap_or_default()
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ")
    })
}

pub(crate) fn original(raw: &[u8]) -> Option<Original> {
    let message = mail_parser::MessageParser::default().parse(raw)?;
    Some(Original {
        text: text_of(&message),
        attachments: files(&message)
            .iter()
            .map(|part| Outgoing {
                name: name_of(part),
                bytes: part.decoded().into_owned(),
            })
            .collect(),
        unsubscribe: message
            .headers()
            .get("List-Unsubscribe")
            .map(|header| bracketed(&String::from_utf8_lossy(header.raw_value())))
            .unwrap_or_default(),
    })
}

fn bracketed(value: &str) -> Vec<String> {
    value
        .split('<')
        .skip(1)
        .filter_map(|rest| rest.split_once('>'))
        .map(|(link, _)| link.split_whitespace().collect::<String>())
        .filter(|link| !link.is_empty())
        .collect()
}

fn from_html(html: &str) -> String {
    let text = html2text::config::plain_no_decorate()
        .raw_mode(true)
        .string_from_read(crate::junk::without_hidden(html).as_bytes(), 10_000)
        .unwrap_or_default();
    let mut kept: Vec<&str> = Vec::new();
    for line in text.lines().map(str::trim_end) {
        let rule = !line.is_empty()
            && line
                .chars()
                .all(|c| matches!(c, '─' | '━' | '═' | '-' | '_' | ' '));
        let blank = line.is_empty() || rule;
        if blank && kept.last().is_none_or(|last| last.is_empty()) {
            continue;
        }
        kept.push(if blank { "" } else { line });
    }
    kept.join("\n").trim().to_string()
}

/// A message's new text without the history quoted under it, and the signature
/// cut from its end. A message with nothing else stays whole.
pub(crate) fn split(text: &str) -> (String, Option<String>) {
    let lines: Vec<&str> = text.lines().collect();
    let quote = (0..lines.len())
        .find(|&index| starts_quote(&lines, index))
        .unwrap_or(lines.len());
    let written = &lines[..quote];
    let mark = written
        .iter()
        .position(|line| is_delimiter(line) || is_footer(line));
    let kept = written[..mark.unwrap_or(quote)].join("\n");
    let kept = kept.trim();
    if kept.is_empty() {
        return (text.trim().to_string(), None);
    }
    let signature = mark
        .map(|mark| {
            let start = mark + usize::from(is_delimiter(written[mark]));
            written[start..].join("\n").trim().to_string()
        })
        .filter(|signature| !signature.is_empty());
    (kept.to_string(), signature)
}

fn is_delimiter(line: &str) -> bool {
    line.trim() == "--"
}

/// Whether a line is one a mail program adds by itself, by the same patterns
/// as Klartext, which reads mail for the iPhone app.
fn is_footer(line: &str) -> bool {
    let line = line.trim().to_lowercase();
    line.starts_with("sent from outlook")
        || line.starts_with("get outlook for")
        || line.starts_with("sent via ")
        || line
            .strip_prefix("sent from my ")
            .is_some_and(|device| device.chars().count() <= 30)
}

pub(crate) fn folds_quote(text: &str) -> bool {
    let lines: Vec<&str> = text.lines().collect();
    split(text).0 != text.trim() && (0..lines.len()).any(|index| starts_quote(&lines, index))
}

fn starts_quote(lines: &[&str], index: usize) -> bool {
    let trimmed = lines[index].trim();
    let next = lines.get(index + 1).map_or("", |next| next.trim());
    trimmed.starts_with("-----Original Message-----")
        || trimmed.starts_with("________________________________")
        || (trimmed.starts_with("On ") && trimmed.ends_with("wrote:"))
        || (trimmed.starts_with("On ") && next.ends_with("wrote:") && !next.starts_with('>'))
        || (trimmed.starts_with("Am ") && trimmed.ends_with("schrieb:"))
        || (trimmed.starts_with("From:") && next.starts_with("Sent:"))
        || (trimmed.starts_with('>')
            && lines[index..].iter().all(|rest| {
                let rest = rest.trim();
                rest.is_empty() || rest.starts_with('>')
            }))
}

#[cfg(test)]
mod tests {
    use super::{attachment, folds_quote, listed_files, split, text_of};

    const WITH_FILES: &[u8] = b"From: a@example.com\r\nSubject: Files\r\nContent-Type: multipart/mixed; boundary=x\r\n\r\n--x\r\nContent-Type: text/plain\r\n\r\nTwo files.\r\n--x\r\nContent-Type: text/plain; name=notes.txt\r\nContent-Disposition: attachment; filename=notes.txt\r\n\r\nfirst\r\n--x\r\nContent-Type: application/octet-stream\r\nContent-Disposition: attachment; filename=data.bin\r\nContent-Transfer-Encoding: base64\r\n\r\nAAEC\r\n--x--\r\n";

    fn names(message: &mail_parser::Message<'_>) -> Vec<String> {
        listed_files(message)
            .into_iter()
            .map(|file| file.name)
            .collect()
    }

    #[test]
    fn plain_text_that_mentions_a_body_tag_stays_plain() {
        let raw = b"From: a@example.com\r\nSubject: Page\r\nContent-Type: text/plain\r\n\r\nHi team,\r\n\r\nThe <body> tag is missing.\r\nLine <b>two</b>.\r\n";
        let message = mail_parser::MessageParser::default()
            .parse(raw)
            .expect("a message");
        assert_eq!(
            text_of(&message).trim(),
            "Hi team,\r\n\r\nThe <body> tag is missing.\r\nLine <b>two</b>."
        );
        let raw = b"From: a@example.com\r\nSubject: Page\r\nContent-Type: text/plain\r\n\r\n<head><title>x</title></head><body><p>Hello</p></body>\r\n";
        let message = mail_parser::MessageParser::default()
            .parse(raw)
            .expect("a message");
        assert_eq!(text_of(&message).trim(), "Hello");
    }

    #[test]
    fn utf8_labelled_as_windows_1252_reads_as_utf8() {
        let mislabelled = b"From: a@example.com\r\nSubject: Statement\r\nContent-Type: text/html; charset=windows-1252\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n<p>That=E2=80=99s the difference</p>\r\n";
        let message = mail_parser::MessageParser::default()
            .parse(mislabelled)
            .expect("a message");
        assert_eq!(text_of(&message).trim(), "That\u{2019}s the difference");
        let genuine = b"From: a@example.com\r\nSubject: Statement\r\nContent-Type: text/plain; charset=windows-1252\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\nThat=92s the difference\r\n";
        let message = mail_parser::MessageParser::default()
            .parse(genuine)
            .expect("a message");
        assert_eq!(text_of(&message).trim(), "That\u{2019}s the difference");
    }

    #[test]
    fn reads_a_plain_part_that_holds_html_as_html() {
        let raw = b"From: a@example.com\r\nSubject: News\r\nContent-Type: text/plain\r\n\r\n<html><head><meta charset=utf-8></head><body><p>Week <b>ahead</b></p></body></html>";
        let message = mail_parser::MessageParser::default()
            .parse(raw)
            .expect("a message");
        assert_eq!(super::text_of(&message), "Week ahead");
    }

    #[test]
    fn reads_html_tables_and_rules_as_plain_lines() {
        let html = "<table><tr><td>Form</td><td>Due</td></tr></table><hr><p>Done.</p>";
        assert_eq!(super::from_html(html), "Form\nDue\n\nDone.");
    }

    #[test]
    fn leaves_hidden_text_out() {
        let html = "<p>W<font style=\"font-size: 0px;\">M.anderson&#8204;</font>eb\
                    <span style=\"display:none\">M.anderson</span>mail</p><div hidden>away</div>";
        assert_eq!(super::from_html(html), "Webmail");
    }

    #[test]
    fn lists_a_picture_sent_between_text_parts() {
        let raw = b"From: a@example.com\r\nSubject: Photo\r\nContent-Type: multipart/mixed; boundary=x\r\n\r\n--x\r\nContent-Type: text/plain\r\n\r\nHere it is\r\n--x\r\nContent-Type: image/jpeg\r\nContent-Disposition: inline; filename=IMG_0001.jpeg\r\nContent-Transfer-Encoding: base64\r\n\r\nAAEC\r\n--x\r\nContent-Type: image/png; name=drawing.png\r\nContent-Transfer-Encoding: base64\r\n\r\nAwQF\r\n--x\r\nContent-Type: text/plain\r\n\r\nSent from my iPhone\r\n--x--\r\n";
        let message = mail_parser::MessageParser::default()
            .parse(raw)
            .expect("a message");
        assert_eq!(names(&message), ["IMG_0001.jpeg", "drawing.png"]);
        assert_eq!(attachment(raw, 1, "drawing.png"), Some(vec![3, 4, 5]));
    }

    #[test]
    fn leaves_a_picture_the_text_shows_inline_out_of_the_files() {
        let signed = b"From: a@example.com\r\nSubject: Report\r\nContent-Type: multipart/mixed; boundary=m\r\n\r\n--m\r\nContent-Type: multipart/related; boundary=r\r\n\r\n--r\r\nContent-Type: text/html\r\n\r\n<p>Report attached.</p><img src=\"cid:image001.png@01DA\">\r\n--r\r\nContent-Type: image/png; name=image001.png\r\nContent-Disposition: inline; filename=image001.png\r\nContent-ID: <image001.png@01DA>\r\nContent-Transfer-Encoding: base64\r\n\r\nAAEC\r\n--r--\r\n--m\r\nContent-Type: application/pdf; name=report.pdf\r\nContent-Disposition: attachment; filename=report.pdf\r\nContent-Transfer-Encoding: base64\r\n\r\nAwQF\r\n--m--\r\n";
        let message = mail_parser::MessageParser::default()
            .parse(signed)
            .expect("a message");
        assert_eq!(names(&message), ["report.pdf"]);
        assert_eq!(attachment(signed, 0, "report.pdf"), Some(vec![3, 4, 5]));

        let screenshot = b"From: a@example.com\r\nSubject: Look\r\nContent-Type: multipart/related; boundary=r\r\n\r\n--r\r\nContent-Type: text/html\r\n\r\n<img src=\"cid:shot@host\">\r\n--r\r\nContent-Type: image/png; name=Screenshot.png\r\nContent-Disposition: inline; filename=Screenshot.png\r\nContent-ID: <shot@host>\r\nContent-Transfer-Encoding: base64\r\n\r\nAAEC\r\n--r--\r\n";
        let message = mail_parser::MessageParser::default()
            .parse(screenshot)
            .expect("a message");
        assert_eq!(names(&message), ["Screenshot.png"]);
    }

    #[test]
    fn pulls_an_attachment_out_by_position_and_name() {
        let message = mail_parser::MessageParser::default()
            .parse(WITH_FILES)
            .expect("a message");
        assert_eq!(names(&message), ["notes.txt", "data.bin"]);
        assert_eq!(attachment(WITH_FILES, 1, "data.bin"), Some(vec![0, 1, 2]));
        assert_eq!(attachment(WITH_FILES, 0, "data.bin"), Some(vec![0, 1, 2]));
        assert_eq!(attachment(WITH_FILES, 0, "missing.pdf"), None);
    }

    #[test]
    fn cuts_an_attribution_and_the_quote_below_it() {
        let text =
            "Sounds good.\n\nOn Mon, 9 Nov 2026 at 10:00, Ana <ana@example.com> wrote:\n> Lunch?\n";
        assert_eq!(reply_part(text), "Sounds good.");
    }

    #[test]
    fn cuts_an_attribution_wrapped_over_two_lines() {
        let text =
            "Yes.\n\nOn Mon, 9 Nov 2026 at 10:00, Ana Lopez\n<ana@example.com> wrote:\n> Lunch?";
        assert_eq!(reply_part(text), "Yes.");
    }

    #[test]
    fn cuts_an_outlook_header_block_and_a_signature() {
        assert_eq!(
            reply_part("Done.\n\nFrom: Ana\nSent: Monday\nTo: me"),
            "Done."
        );
        assert_eq!(reply_part("Done.\n-- \nAna Lopez\nExcelano"), "Done.");
    }

    fn reply_part(text: &str) -> String {
        split(text).0
    }

    fn signature(text: &str) -> Option<String> {
        split(text).1
    }

    #[test]
    fn keeps_the_signature_it_cuts() {
        assert_eq!(
            signature("Done.\n-- \nAna Lopez\nExcelano\n").as_deref(),
            Some("Ana Lopez\nExcelano")
        );
        assert_eq!(
            signature("Yes.\n-- \nDavid\n\nOn Monday, Ana wrote:\n> Lunch?").as_deref(),
            Some("David")
        );
        assert_eq!(signature("Done."), None);
        assert_eq!(signature("Done.\n-- \n"), None);
    }

    #[test]
    fn a_footer_a_mail_program_adds_is_a_signature() {
        for footer in [
            "Sent from my iPhone",
            "sent from Outlook for Android",
            "Get Outlook for iOS",
            "Sent via the Samsung Galaxy S24",
        ] {
            let text = format!("On my way.\n\n{footer}\n\nOn Monday, Ana wrote:\n> Lunch?");
            assert_eq!(reply_part(&text), "On my way.", "{footer}");
            assert_eq!(signature(&text).as_deref(), Some(footer));
        }
        let long = "It was sent from my old address, sorry.\nSent from my old address before I moved the account over.";
        assert_eq!(reply_part(long), long);
    }

    #[test]
    fn a_message_that_is_only_a_signature_or_a_quote_stays_whole() {
        assert_eq!(
            split("Sent from my iPhone"),
            ("Sent from my iPhone".into(), None)
        );
        assert_eq!(split("On Monday, Ana wrote:\n> Lunch?\n-- \nAna").1, None);
    }

    #[test]
    fn tells_a_folded_quote_from_a_cut_signature() {
        assert!(folds_quote("Yes.\n\nOn Monday, Ana wrote:\n> Lunch?"));
        assert!(folds_quote(
            "Yes.\n-- \nDavid\n\nOn Monday, Ana wrote:\n> Lunch?"
        ));
        assert!(!folds_quote("Done.\n-- \nAna Lopez\nExcelano"));
        assert!(!folds_quote("> only a quote"));
        assert!(!folds_quote("> Lunch?\nYes, noon.\n> Where?\nThe usual."));
    }

    fn parsed(raw: &str) -> Option<String> {
        let message = mail_parser::MessageParser::default()
            .parse(raw.as_bytes())
            .expect("a message");
        super::reaction(&message)
    }

    #[test]
    fn reads_a_standard_reaction_from_another_client() {
        let single = "From: a@example.org\r\nIn-Reply-To: <t@example.org>\r\n\
            Content-Type: text/plain; charset=utf-8\r\nContent-Disposition: reaction\r\n\r\n\u{1F44D}\r\n";
        assert_eq!(parsed(single).as_deref(), Some("\u{1F44D}"));
        let withdrawn = "From: a@example.org\r\nIn-Reply-To: <t@example.org>\r\n\
            Content-Type: text/plain; charset=utf-8\r\nContent-Disposition: reaction\r\n\r\n\r\n";
        assert_eq!(parsed(withdrawn).as_deref(), Some(""));
        let first_part = "From: a@example.org\r\nIn-Reply-To: <t@example.org>\r\n\
            Content-Type: multipart/mixed; boundary=b\r\n\r\n--b\r\n\
            Content-Type: text/plain; charset=utf-8\r\nContent-Disposition: reaction\r\n\r\n\u{2764}\r\n\
            --b\r\nContent-Type: text/plain\r\n\r\nNice.\r\n--b--\r\n";
        assert_eq!(parsed(first_part).as_deref(), Some("\u{2764}"));
        let unanswered = "From: a@example.org\r\nContent-Type: text/plain; charset=utf-8\r\n\
            Content-Disposition: reaction\r\n\r\n\u{1F44D}\r\n";
        assert_eq!(parsed(unanswered), None);
    }

    #[test]
    fn reads_a_lists_name_id_and_posting_address() {
        let raw =
            b"From: ana@example.com\r\nList-Id: \"Hiking Club\" <hiking.lists.example.org>\r\n\
            List-Post: <mailto:Hiking@lists.example.org>\r\nSubject: Saturday\r\n\r\nWho is in?";
        let message = mail_parser::MessageParser::default()
            .parse(&raw[..])
            .expect("a message");
        assert_eq!(
            super::mailing_list(&message),
            Some(crate::model::List {
                id: "hiking.lists.example.org".into(),
                name: "Hiking Club".into(),
                post: Some("hiking@lists.example.org".into()),
            })
        );
        let bare =
            b"From: news@example.com\r\nList-Id: <news.example.com>\r\nList-Post: NO\r\n\r\nHi";
        let message = mail_parser::MessageParser::default()
            .parse(&bare[..])
            .expect("a message");
        let list = super::mailing_list(&message).expect("a list");
        assert_eq!((list.name.as_str(), list.post), ("news.example.com", None));
    }

    #[test]
    fn reads_a_lists_unsubscribe_addresses() {
        let raw = b"From: news@example.com\r\nList-Unsubscribe: <mailto:leave@example.com?subject=stop>,\r\n <https://example.com/u/\r\n 42>\r\nSubject: News\r\n\r\nHello";
        let original = super::original(raw).expect("a message");
        assert_eq!(
            original.unsubscribe,
            [
                "mailto:leave@example.com?subject=stop",
                "https://example.com/u/42"
            ]
        );
    }

    #[test]
    fn keeps_quotes_answered_inline() {
        let text = "> Lunch?\nYes, noon.\n> Where?\nThe usual.";
        assert_eq!(reply_part(text), text);
    }

    #[test]
    fn keeps_everything_when_the_whole_message_is_a_quote() {
        assert_eq!(reply_part("> only a quote"), "> only a quote");
    }
}
