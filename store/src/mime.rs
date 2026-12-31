// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use async_imap::imap_proto::{
    BodyContentCommon, BodyContentSinglePart, BodyParams, BodyStructure, ContentEncoding,
};
use chrono::{DateTime, TimeZone, Utc};
use std::borrow::Cow;

use mail_parser::decoders::charsets::charset_decoder;
use mail_parser::{AddressList, HeaderName, MessageParser};

use crate::attachments;
use crate::content::{self, Listed};
use crate::junk;
use crate::kinds::{self, Part};
use crate::model::{Message, Person};
use crate::received;

pub(crate) struct Fetched<'a> {
    pub mailbox: &'a str,
    pub uid: u32,
    pub seen: bool,
    pub header: &'a [u8],
    pub body: Body<'a>,
    pub arrived: Option<DateTime<Utc>>,
}

pub(crate) enum Body<'a> {
    Whole,
    FirstPart {
        mime: Option<&'a [u8]>,
        data: &'a [u8],
        attachments: Vec<Listed>,
        html: bool,
        parts: Vec<Part>,
        encrypted: bool,
        notice: bool,
        calendar: Option<&'a [u8]>,
        trailing: Vec<String>,
    },
}

pub(crate) fn parse(fetched: &Fetched<'_>) -> Option<Message> {
    let parser = MessageParser::default();
    let headers = parser.parse(fetched.header)?;
    let mut invite = None;
    let (text, listed, partial, html, facts, designed, source) = match &fetched.body {
        Body::Whole => {
            let text = content::text_of(&headers);
            let facts = content::facts(&headers, &text);
            let designed = facts.html && content::designed(&headers);
            let source = content::filter_source(&headers);
            (
                text,
                content::listed_files(&headers),
                false,
                facts.html,
                facts,
                designed,
                source,
            )
        }
        Body::FirstPart {
            mime,
            data,
            attachments,
            html,
            parts,
            encrypted,
            notice,
            calendar,
            trailing,
        } => {
            let mut raw = mime.unwrap_or(b"Content-Type: text/plain\r\n\r\n").to_vec();
            raw.extend_from_slice(data);
            let leaf = parser.parse(&raw);
            let first = leaf.as_ref().map(content::text_of).unwrap_or_default();
            let source = leaf
                .as_ref()
                .map(content::filter_source)
                .unwrap_or_default();
            let text = content::joined(std::iter::once(&first).chain(trailing));
            let mut facts = content::facts(&headers, &text);
            facts.html = *html;
            facts.encrypted |= *encrypted;
            facts.notice |= *notice;
            let (reactions, others): (Vec<Part>, Vec<Part>) = parts
                .iter()
                .cloned()
                .partition(|part| part.mime == content::REACTION_MIME);
            facts.reaction |= !reactions.is_empty();
            facts.parts = others;
            invite = calendar.and_then(|ics| crate::invite::parse(&String::from_utf8_lossy(ics)));
            let readable = !text.trim().is_empty();
            let listed = attachments
                .iter()
                .filter(|file| !(readable && file.embedded))
                .cloned()
                .collect();
            (text, listed, true, *html, facts, false, source)
        }
    };
    let date = headers
        .date()
        .and_then(|date| Utc.timestamp_opt(date.to_timestamp(), 0).single())
        .or(fetched.arrived)
        .unwrap_or_else(Utc::now);
    let from = headers
        .from()
        .and_then(|list| people(list).into_iter().next());
    let reply_to = headers.reply_to().map(people).unwrap_or_default();
    let list = headers.headers().iter().any(|header| {
        matches!(
            header.name(),
            HeaderName::ListId | HeaderName::ListUnsubscribe
        )
    });
    let subject = headers.subject().unwrap_or_default().trim().to_string();
    let spam = headers
        .headers()
        .iter()
        .map(|header| {
            (
                header.name().to_string(),
                String::from_utf8_lossy(header.raw_value()).into_owned(),
            )
        })
        .collect::<Vec<_>>();
    let (spam_flag, spam_score) = junk::spam_facts(&spam);
    let mut attachment_groups: Vec<String> = listed
        .iter()
        .map(|file| {
            attachments::by_name(&file.name, &file.mime)
                .group
                .name()
                .to_string()
        })
        .collect();
    attachment_groups.sort();
    attachment_groups.dedup();
    let (source_text, source_html) = source;
    let junk_tokens = junk::tokens(&junk::Facts {
        from: from.as_ref().map(|from| from.address.clone()),
        reply_to: reply_to.first().map(|person| person.address.clone()),
        subject: subject.clone(),
        text: junk::filter_text(&source_text, source_html),
        html,
        list,
        attachment_groups,
        spam_flag,
        spam_score,
    });
    let (visible, signature) = content::split(&text);
    Some(Message {
        mailbox: fetched.mailbox.to_string(),
        uid: fetched.uid,
        message_id: headers.message_id().map(bracketed),
        in_reply_to: headers
            .in_reply_to()
            .and_then(|list| list.last().map(bracketed)),
        references: headers
            .references()
            .map(|list| list.iter().map(bracketed).collect())
            .unwrap_or_default(),
        from,
        to: headers.to().map(people).unwrap_or_default(),
        cc: headers.cc().map(people).unwrap_or_default(),
        reply_to,
        subject,
        date,
        quoted: content::folds_quote(&text),
        transcript: None,
        text: visible,
        signature,
        calendar_files: content::calendar_files(&listed),
        attachment_types: listed.iter().map(|file| file.mime.clone()).collect(),
        attachments: listed.into_iter().map(|file| file.name).collect(),
        seen: fetched.seen,
        partial,
        html,
        designed: designed || facts.newsletter,
        list,
        mailing_list: content::mailing_list(&headers),
        flagged: false,
        reaction: content::reaction(&headers),
        invite: invite.or_else(|| content::invite(&headers)),
        waiting: false,
        card: None,
        in_drafts: false,
        in_sent: false,
        warnings: Vec::new(),
        first_from: false,
        kinds: kinds::classify(&facts),
        junk_tokens,
        arrived: fetched.arrived,
        receipt: received::receipt(
            headers
                .headers()
                .all("Received")
                .map(|header| std::str::from_utf8(header.raw_value()).unwrap_or_default()),
        ),
    })
}

pub(crate) fn calendar_section(structure: &BodyStructure<'_>) -> Option<Vec<u32>> {
    calendar_leaf(structure, Vec::new()).map(|(section, ..)| section)
}

pub(crate) fn calendar_text(structure: &BodyStructure<'_>, raw: &[u8]) -> Option<Vec<u8>> {
    let (_, common, encoding) = calendar_leaf(structure, Vec::new())?;
    leaf_text("text/calendar", common, encoding, raw).map(String::into_bytes)
}

/// The top-level parts of a `multipart/mixed` message whose first part is
/// plain text that are further plain text written inline, such as the text
/// Apple Mail sends after an inline picture. A named text part is a file.
pub(crate) fn trailing_text_sections(structure: &BodyStructure<'_>) -> Vec<u32> {
    let BodyStructure::Multipart { common, bodies, .. } = structure else {
        return Vec::new();
    };
    if !common.ty.subtype.eq_ignore_ascii_case("mixed")
        || !bodies.first().is_some_and(inline_plain_text)
    {
        return Vec::new();
    }
    bodies
        .iter()
        .zip(1..)
        .skip(1)
        .filter(|(body, _)| inline_plain_text(body) && octets(body) <= TRAILING_TEXT_UP_TO)
        .map(|(_, number)| number)
        .collect()
}

fn inline_plain_text(structure: &BodyStructure<'_>) -> bool {
    let BodyStructure::Text { common, .. } = structure else {
        return false;
    };
    let named = common
        .disposition
        .as_ref()
        .is_some_and(|disposition| parameter(&disposition.params, "filename").is_some())
        || parameter(&common.ty.params, "name").is_some();
    mime_of(common) == "text/plain" && !attached(common) && !named
}

fn octets(structure: &BodyStructure<'_>) -> u32 {
    match structure {
        BodyStructure::Text { other, .. } | BodyStructure::Basic { other, .. } => other.octets,
        _ => u32::MAX,
    }
}

/// The largest later text part a large message's bubble reads.
pub(crate) const TRAILING_TEXT_UP_TO: u32 = 256 * 1024;

/// A top-level part's text, decoded by its own charset and transfer encoding.
pub(crate) fn section_text(
    structure: &BodyStructure<'_>,
    number: u32,
    raw: &[u8],
) -> Option<String> {
    let BodyStructure::Multipart { bodies, .. } = structure else {
        return None;
    };
    let BodyStructure::Text { common, other, .. } = bodies.get(number.checked_sub(1)? as usize)?
    else {
        return None;
    };
    leaf_text("text/plain", common, &other.transfer_encoding, raw)
}

fn leaf_text(
    mime: &str,
    common: &BodyContentCommon<'_>,
    encoding: &ContentEncoding<'_>,
    raw: &[u8],
) -> Option<String> {
    let charset = parameter(&common.ty.params, "charset").unwrap_or_else(|| "utf-8".into());
    let encoding = match encoding {
        ContentEncoding::SevenBit => "7bit",
        ContentEncoding::EightBit => "8bit",
        ContentEncoding::Binary => "binary",
        ContentEncoding::Base64 => "base64",
        ContentEncoding::QuotedPrintable => "quoted-printable",
        ContentEncoding::Other(other) => other,
    };
    let mut part =
        format!("Content-Type: {mime}; charset=\"{charset}\"\r\nContent-Transfer-Encoding: {encoding}\r\n\r\n")
            .into_bytes();
    part.extend_from_slice(raw);
    let parsed = MessageParser::default().parse(&part)?;
    Some(content::part_text(&parsed.part(0)?)?.into_owned())
}

fn calendar_leaf<'s, 'a>(
    structure: &'s BodyStructure<'a>,
    path: Vec<u32>,
) -> Option<(Vec<u32>, &'s BodyContentCommon<'a>, &'s ContentEncoding<'a>)> {
    match structure {
        BodyStructure::Multipart { bodies, .. } => {
            bodies.iter().zip(1..).find_map(|(body, number)| {
                let mut child = path.clone();
                child.push(number);
                calendar_leaf(body, child)
            })
        }
        BodyStructure::Text { common, other, .. } | BodyStructure::Basic { common, other, .. }
            if mime_of(common) == "text/calendar" =>
        {
            let section = if path.is_empty() { vec![1] } else { path };
            Some((section, common, &other.transfer_encoding))
        }
        _ => None,
    }
}

pub(crate) fn has_html(structure: &BodyStructure<'_>) -> bool {
    match structure {
        BodyStructure::Multipart { bodies, .. } => bodies.iter().any(has_html),
        BodyStructure::Text { common, .. } => {
            common.ty.subtype.eq_ignore_ascii_case("html")
                && !common
                    .disposition
                    .as_ref()
                    .is_some_and(|disposition| disposition.ty.eq_ignore_ascii_case("attachment"))
        }
        BodyStructure::Basic { .. } | BodyStructure::Message { .. } => false,
    }
}

pub(crate) fn listed_files(structure: &BodyStructure<'_>) -> Vec<Listed> {
    files_in(structure, false)
}

fn files_in(structure: &BodyStructure<'_>, beside_html: bool) -> Vec<Listed> {
    let (common, other) = match structure {
        BodyStructure::Multipart { common, bodies, .. } => {
            let related = common.ty.subtype.eq_ignore_ascii_case("related") && has_html(structure);
            return bodies
                .iter()
                .flat_map(|body| files_in(body, beside_html || related))
                .collect();
        }
        BodyStructure::Basic { common, other, .. }
        | BodyStructure::Text { common, other, .. }
        | BodyStructure::Message { common, other, .. } => (common, other),
    };
    let disposition = common.disposition.as_ref();
    let attached =
        disposition.is_some_and(|disposition| disposition.ty.eq_ignore_ascii_case("attachment"));
    let name = disposition
        .and_then(|disposition| parameter(&disposition.params, "filename"))
        .or_else(|| parameter(&common.ty.params, "name"));
    if attached || name.is_some() {
        let name = name.unwrap_or_else(|| "attachment".into());
        vec![Listed {
            calendar: content::is_calendar_file(&mime_of(common), &name),
            mime: mime_of(common),
            name,
            embedded: beside_html && other.id.is_some() && !attached,
        }]
    } else {
        Vec::new()
    }
}

fn common_of<'s, 'a>(structure: &'s BodyStructure<'a>) -> &'s BodyContentCommon<'a> {
    match structure {
        BodyStructure::Multipart { common, .. }
        | BodyStructure::Basic { common, .. }
        | BodyStructure::Text { common, .. }
        | BodyStructure::Message { common, .. } => common,
    }
}

fn mime_of(common: &BodyContentCommon<'_>) -> String {
    format!("{}/{}", common.ty.ty, common.ty.subtype).to_ascii_lowercase()
}

fn attached(common: &BodyContentCommon<'_>) -> bool {
    common
        .disposition
        .as_ref()
        .is_some_and(|disposition| disposition.ty.eq_ignore_ascii_case("attachment"))
}

fn decoded_size(part: &BodyContentSinglePart<'_>) -> usize {
    let octets = part.octets as usize;
    match part.transfer_encoding {
        ContentEncoding::Base64 => octets * 3 / 4,
        _ => octets,
    }
}

pub(crate) fn parts_of(structure: &BodyStructure<'_>) -> Vec<Part> {
    let (common, other) = match structure {
        BodyStructure::Multipart { bodies, .. } => {
            return bodies.iter().flat_map(parts_of).collect();
        }
        BodyStructure::Basic { common, other, .. }
        | BodyStructure::Text { common, other, .. }
        | BodyStructure::Message { common, other, .. } => (common, other),
    };
    let mime = mime_of(common);
    let is_body = matches!(mime.as_str(), "text/plain" | "text/html") && !attached(common);
    if is_body {
        return Vec::new();
    }
    let name = common
        .disposition
        .as_ref()
        .and_then(|disposition| parameter(&disposition.params, "filename"))
        .or_else(|| parameter(&common.ty.params, "name"));
    let method = parameter(&common.ty.params, "method").map(|method| method.to_ascii_uppercase());
    vec![Part {
        mime,
        name,
        embedded: other.id.is_some() && !attached(common),
        size: decoded_size(other),
        method,
    }]
}

pub(crate) fn is_encrypted(structure: &BodyStructure<'_>) -> bool {
    let common = common_of(structure);
    let mime = mime_of(common);
    mime == "multipart/encrypted"
        || (kinds::is_smime(&mime)
            && kinds::is_encrypted_smime(parameter(&common.ty.params, "smime-type").as_deref()))
}

pub(crate) fn is_notice(structure: &BodyStructure<'_>) -> bool {
    mime_of(common_of(structure)) == "multipart/report"
        || parts_of(structure)
            .iter()
            .any(|part| part.mime == "message/disposition-notification")
}

fn parameter(params: &BodyParams<'_>, key: &str) -> Option<String> {
    let params = params.as_deref()?;
    if let Some(extended) = extended_parameter(params, key) {
        return Some(extended);
    }
    let (_, value) = params
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case(key))?;
    let header = format!("Subject: {value}\r\n\r\n");
    MessageParser::default()
        .parse(header.as_bytes())
        .and_then(|parsed| parsed.subject().map(str::to_string))
        .or_else(|| Some(value.to_string()))
}

/// An RFC 2231 parameter, `key*` or the continuations `key*0`, `key*1*` and
/// so on, joined in order and decoded with the charset its first encoded
/// piece names.
fn extended_parameter(params: &[(Cow<'_, str>, Cow<'_, str>)], key: &str) -> Option<String> {
    let prefix = format!("{}*", key.to_ascii_lowercase());
    let mut pieces: Vec<(u32, bool, &str)> = params
        .iter()
        .filter_map(|(name, value)| {
            let rest = name.to_ascii_lowercase().strip_prefix(&prefix)?.to_string();
            if rest.is_empty() {
                return Some((0, true, value.as_ref()));
            }
            let (number, encoded) = match rest.strip_suffix('*') {
                Some(number) => (number.to_string(), true),
                None => (rest, false),
            };
            Some((number.parse().ok()?, encoded, value.as_ref()))
        })
        .collect();
    if pieces.is_empty() {
        return None;
    }
    pieces.sort_by_key(|(index, ..)| *index);
    let mut charset = None;
    let mut bytes = Vec::new();
    for (_, encoded, value) in pieces {
        if !encoded {
            bytes.extend_from_slice(value.as_bytes());
            continue;
        }
        let parts: Vec<&str> = value.splitn(3, '\'').collect();
        let value = match parts[..] {
            [named, _, text] if charset.is_none() => {
                charset = Some(named);
                text
            }
            _ => value,
        };
        bytes.extend(percent_decoded(value));
    }
    let decoder = charset.and_then(|named| charset_decoder(named.as_bytes()));
    Some(match decoder {
        Some(decode) => decode(&bytes),
        None => String::from_utf8_lossy(&bytes).into_owned(),
    })
}

fn percent_decoded(text: &str) -> Vec<u8> {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        let hex = (bytes[index] == b'%')
            .then(|| text.get(index + 1..index + 3))
            .flatten()
            .and_then(|digits| u8::from_str_radix(digits, 16).ok());
        match hex {
            Some(byte) => {
                out.push(byte);
                index += 3;
            }
            None => {
                out.push(bytes[index]);
                index += 1;
            }
        }
    }
    out
}

fn bracketed(id: &str) -> String {
    format!(
        "<{}>",
        id.trim().trim_start_matches('<').trim_end_matches('>')
    )
}

pub(crate) fn written_to(header: &[u8], owns: impl Fn(&str) -> bool) -> Vec<String> {
    let Some(headers) = MessageParser::default().parse_headers(header) else {
        return Vec::new();
    };
    let from = headers
        .from()
        .and_then(|list| people(list).into_iter().next());
    if !from.is_some_and(|from| owns(&from.address)) {
        return Vec::new();
    }
    [headers.to(), headers.cc(), headers.bcc()]
        .into_iter()
        .flatten()
        .flat_map(people)
        .map(|person| person.address.to_lowercase())
        .collect()
}

fn people(list: AddressList<'_>) -> Vec<Person> {
    list.mailboxes()
        .filter_map(|mailbox| {
            let address = mailbox.address()?.trim().to_string();
            Some(Person {
                name: mailbox
                    .name()
                    .map(|name| name.trim().trim_matches('"').trim().to_string())
                    .filter(|name| !name.is_empty() && !name.eq_ignore_ascii_case(&address)),
                address,
                claimed: None,
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::kinds::Kind;
    use async_imap::imap_proto::{ContentDisposition, ContentType};

    const REPLY: &[u8] = b"Message-ID: <b@example.com>\r\n\
In-Reply-To: <a@example.com>\r\n\
References: <root@example.com> <a@example.com>\r\n\
From: \"Ana Lopez\" <ana@example.com>\r\n\
To: me@example.org, Ben <ben@example.net>\r\n\
Subject: Re: Lunch\r\n\
Date: Mon, 09 Nov 2026 10:00:00 -0600\r\n\
Content-Type: multipart/alternative; boundary=\"b\"\r\n\
\r\n\
--b\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
\r\n\
Noon works.\r\n\
\r\n\
On Mon, Nov 9, 2026, Ben wrote:\r\n\
> Lunch?\r\n\
--b\r\n\
Content-Type: text/html; charset=utf-8\r\n\
\r\n\
<p>Noon works.</p>\r\n\
--b--\r\n";

    fn whole(raw: &[u8]) -> Message {
        parse(&Fetched {
            mailbox: "INBOX",
            uid: 7,
            seen: false,
            header: raw,
            body: Body::Whole,
            arrived: None,
        })
        .expect("a message")
    }

    #[test]
    fn reads_threading_headers_people_and_the_reply_text() {
        let message = whole(REPLY);
        assert_eq!(message.message_id.as_deref(), Some("<b@example.com>"));
        assert_eq!(message.in_reply_to.as_deref(), Some("<a@example.com>"));
        assert_eq!(
            message.references,
            ["<root@example.com>", "<a@example.com>"]
        );
        let from = message.from.expect("a sender");
        assert_eq!(from.name.as_deref(), Some("Ana Lopez"));
        assert_eq!(message.to.len(), 2);
        assert_eq!(message.to[0].name, None);
        assert_eq!(message.text, "Noon works.");
        assert_eq!(message.date.to_rfc3339(), "2026-11-09T16:00:00+00:00");
    }

    #[test]
    fn reads_reply_to() {
        let raw = b"From: forms@site.example\r\nReply-To: Visitor <visitor@example.com>\r\n\
            Subject: New submission\r\n\r\nHello";
        let reply_to = whole(raw).reply_to;
        assert_eq!(reply_to.len(), 1);
        assert_eq!(reply_to[0].address, "visitor@example.com");
    }

    #[test]
    fn falls_back_to_html_when_there_is_no_plain_part() {
        let raw = b"From: a@example.com\r\nSubject: Hi\r\nContent-Type: text/html\r\n\r\n<p>Hello <b>there</b></p>";
        assert_eq!(whole(raw).text, "Hello there");
    }

    const INLINE_PICTURE: &[u8] = b"From: a@example.com\r\n\
Subject: Garden\r\n\
Content-Type: multipart/mixed; boundary=\"m\"\r\n\
\r\n\
--m\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
\r\n\
The roses came up.\r\n\
--m\r\n\
Content-Type: image/jpeg; name=\"roses.jpg\"\r\n\
Content-Disposition: inline; filename=\"roses.jpg\"\r\n\
Content-Transfer-Encoding: base64\r\n\
\r\n\
/9j/4AAQ\r\n\
--m\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
\r\n\
The tulips did not.\r\n\
--m--\r\n";

    #[test]
    fn reads_the_text_after_an_inline_picture() {
        let message = whole(INLINE_PICTURE);
        assert_eq!(message.text, "The roses came up.\n\nThe tulips did not.");
        assert_eq!(message.attachments, ["roses.jpg"]);
    }

    #[test]
    fn keeps_each_attachments_type() {
        assert_eq!(whole(INLINE_PICTURE).attachment_types, ["image/jpeg"]);
    }

    #[test]
    fn keeps_the_type_of_an_attached_message() {
        let raw = b"From: a@example.com\r\nSubject: Fwd\r\nContent-Type: multipart/mixed; boundary=\"m\"\r\n\r\n--m\r\nContent-Type: text/plain\r\n\r\nSee attached.\r\n--m\r\nContent-Type: message/rfc822\r\nContent-Disposition: attachment; filename=\"original.eml\"\r\n\r\nFrom: b@example.com\r\nSubject: Old\r\n\r\nOld text.\r\n--m--\r\n";
        assert_eq!(whole(raw).attachment_types, ["message/rfc822"]);
    }

    #[test]
    fn leaves_a_trailing_text_part_too_large_to_read_out() {
        let long = "x".repeat(TRAILING_TEXT_UP_TO as usize + 1);
        let raw = format!(
            "From: a@example.com\r\nSubject: Garden\r\nContent-Type: multipart/mixed; boundary=\"m\"\r\n\r\n\
--m\r\nContent-Type: text/plain\r\n\r\nThe roses came up.\r\n\
--m\r\nContent-Type: image/jpeg; name=\"roses.jpg\"\r\nContent-Disposition: inline\r\n\r\nxx\r\n\
--m\r\nContent-Type: text/plain\r\n\r\n{long}\r\n--m--\r\n"
        );
        assert_eq!(whole(raw.as_bytes()).text, "The roses came up.");
    }

    #[test]
    fn leaves_a_list_footer_after_an_alternative_body_out() {
        let raw = b"From: list@example.com\r\nSubject: Digest\r\n\
Content-Type: multipart/mixed; boundary=\"m\"\r\n\r\n\
--m\r\nContent-Type: multipart/alternative; boundary=\"a\"\r\n\r\n\
--a\r\nContent-Type: text/plain\r\n\r\nToday's posts.\r\n\
--a\r\nContent-Type: text/html\r\n\r\n<p>Today's posts.</p>\r\n--a--\r\n\
--m\r\nContent-Type: text/plain\r\n\r\nTo leave this list, write to leave@example.com.\r\n--m--\r\n";
        assert_eq!(whole(raw).text, "Today's posts.");
    }

    #[test]
    fn reads_plain_text_then_html_in_a_mixed_message_once() {
        let raw = b"From: a@example.com\r\nSubject: Hi\r\n\
Content-Type: multipart/mixed; boundary=\"m\"\r\n\r\n\
--m\r\nContent-Type: text/plain\r\n\r\nHello there.\r\n\
--m\r\nContent-Type: text/html\r\n\r\n<p>Hello there.</p>\r\n--m--\r\n";
        assert_eq!(whole(raw).text, "Hello there.");
    }

    #[test]
    fn reads_the_first_part_of_a_large_message() {
        let header = b"From: a@example.com\r\nSubject: Photos\r\nContent-Type: multipart/mixed; boundary=x\r\n\r\n";
        let message = parse(&Fetched {
            mailbox: "INBOX",
            uid: 1,
            seen: true,
            header,
            body: Body::FirstPart {
                mime: Some(b"Content-Type: text/plain; charset=utf-8\r\n\r\n"),
                data: b"Here they are.",
                attachments: vec![Listed {
                    name: "beach.jpg".into(),
                    mime: "image/jpeg".into(),
                    calendar: false,
                    embedded: false,
                }],
                html: false,
                parts: Vec::new(),
                encrypted: false,
                notice: false,
                calendar: None,
                trailing: Vec::new(),
            },
            arrived: None,
        })
        .expect("a message");
        assert_eq!(message.text, "Here they are.");
        assert_eq!(message.attachments, ["beach.jpg"]);
        assert!(message.partial);
        assert!(!message.html);
    }

    #[test]
    fn a_large_message_is_tokenized_from_its_first_part() {
        let header = b"From: a@example.com\r\nSubject: Photos\r\nContent-Type: multipart/mixed; boundary=x\r\n\r\n";
        let tokenized = |mime: &'static [u8], data: &'static [u8]| {
            parse(&Fetched {
                mailbox: "INBOX",
                uid: 1,
                seen: true,
                header,
                body: Body::FirstPart {
                    mime: Some(mime),
                    data,
                    attachments: Vec::new(),
                    html: false,
                    parts: Vec::new(),
                    encrypted: false,
                    notice: false,
                    calendar: None,
                    trailing: Vec::new(),
                },
                arrived: None,
            })
            .expect("a message")
            .junk_tokens
        };
        let plain = tokenized(
            b"Content-Type: text/plain; charset=utf-8\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n",
            b"Pineapple =E2=80=94 pizza.",
        );
        assert!(plain.contains(&"pineapple".to_string()));
        let html = tokenized(
            b"Content-Type: text/html; charset=utf-8\r\n\r\n",
            b"<p>Visit <a href=\"https://shop.example.net/x\">sale</a></p>",
        );
        assert!(html.iter().any(|token| token.starts_with("url:")));
        let picture = tokenized(b"Content-Type: image/jpeg\r\n\r\n", b"pineapple");
        assert!(!picture.contains(&"pineapple".to_string()));
    }

    #[test]
    fn marks_mailing_list_mail() {
        let listed = b"From: news@example.com\r\nList-Unsubscribe: <mailto:leave@example.com>\r\nSubject: News\r\n\r\nHello";
        let personal = b"From: a@example.com\r\nSubject: Hi\r\n\r\nHello";
        assert!(whole(listed).list);
        assert!(!whole(personal).list);
    }

    #[test]
    fn decodes_attachment_names_from_the_body_structure() {
        use std::borrow::Cow;
        let encoded: BodyParams<'_> = Some(vec![(
            Cow::Borrowed("name"),
            Cow::Borrowed("=?UTF-8?Q?Gr=C3=BC=C3=9Fe.pdf?="),
        )]);
        assert_eq!(parameter(&encoded, "name").as_deref(), Some("Grüße.pdf"));
        let extended: BodyParams<'_> = Some(vec![(
            Cow::Borrowed("FILENAME*"),
            Cow::Borrowed("utf-8''Gr%C3%BC%C3%9Fe.pdf"),
        )]);
        assert_eq!(
            parameter(&extended, "filename").as_deref(),
            Some("Grüße.pdf")
        );
    }

    #[test]
    fn decodes_rfc_2231_names_with_their_charset_and_continuations() {
        use std::borrow::Cow;
        let params = |pairs: &[(&'static str, &'static str)]| -> BodyParams<'static> {
            Some(
                pairs
                    .iter()
                    .map(|(name, value)| (Cow::Borrowed(*name), Cow::Borrowed(*value)))
                    .collect(),
            )
        };
        let latin = params(&[("filename*", "iso-8859-1''Gr%FC%DFe.pdf")]);
        assert_eq!(parameter(&latin, "filename").as_deref(), Some("Grüße.pdf"));
        let continued = params(&[
            ("filename*1*", "%C3%9Fe.pdf"),
            ("filename*0*", "utf-8'de'Gr%C3%BC"),
        ]);
        assert_eq!(
            parameter(&continued, "filename").as_deref(),
            Some("Grüße.pdf")
        );
        let plain = params(&[("name*0", "quarterly report "), ("name*1", "2026.pdf")]);
        assert_eq!(
            parameter(&plain, "name").as_deref(),
            Some("quarterly report 2026.pdf")
        );
    }

    #[test]
    fn decodes_a_japanese_encoded_subject() {
        let raw = b"From: a@example.com\r\nSubject: =?ISO-2022-JP?B?WmlyYmUgGyRCIT0bKEIgRW1haWwgYXMgQ2hhdA==?=\r\n\r\nHi";
        assert_eq!(whole(raw).subject, "Zirbe \u{2015} Email as Chat");
    }

    const GMAIL_REPLY: &[u8] = b"From: a@example.com\r\n\
Subject: Re: Lunch\r\n\
Content-Type: multipart/related; boundary=\"r\"\r\n\
\r\n\
--r\r\n\
Content-Type: multipart/alternative; boundary=\"a\"\r\n\
\r\n\
--a\r\n\
Content-Type: text/plain; charset=utf-8\r\n\
\r\n\
Noon works.\r\n\
--a\r\n\
Content-Type: text/html; charset=utf-8\r\n\
\r\n\
<p>Noon works.</p>\r\n\
--a--\r\n\
--r\r\n\
Content-Type: image/png; name=logo.png\r\n\
Content-Transfer-Encoding: base64\r\n\
Content-ID: <logo@example.com>\r\n\
\r\n\
@PNG@\r\n\
--r--\r\n";

    fn gmail_reply() -> Vec<u8> {
        let png = "QUJDREVG".repeat(1_100);
        String::from_utf8_lossy(GMAIL_REPLY)
            .replace("@PNG@", &png)
            .into_bytes()
    }

    #[test]
    fn gmail_reply_with_a_signature_logo_is_formatted_text() {
        assert_eq!(whole(&gmail_reply()).kinds, [Kind::FormattedText]);
    }

    #[test]
    fn inline_photo_is_a_picture() {
        let photo = "QUJDREVG".repeat(20_000);
        let raw = format!(
            "From: a@example.com\r\nSubject: Photo\r\nContent-Type: multipart/mixed; boundary=\"m\"\r\n\r\n\
--m\r\nContent-Type: text/plain\r\n\r\nLook.\r\n\
--m\r\nContent-Type: image/jpeg; name=IMG_0001.jpg\r\nContent-Disposition: inline\r\n\
Content-Transfer-Encoding: base64\r\nContent-ID: <photo@example.com>\r\n\r\n{photo}\r\n--m--\r\n"
        );
        assert!(whole(raw.as_bytes()).kinds.contains(&Kind::Pictures));
    }

    #[test]
    fn out_of_office_is_a_notice() {
        let raw = b"From: a@example.com\r\nSubject: Away\r\nAuto-Submitted: auto-replied\r\n\r\nBack Monday.";
        assert_eq!(whole(raw).kinds, [Kind::Notices]);
    }

    #[test]
    fn precedence_bulk_is_a_newsletter() {
        let raw = b"From: a@example.com\r\nSubject: Deals\r\nPrecedence: bulk\r\n\r\nBuy.";
        assert_eq!(whole(raw).kinds, [Kind::Newsletters]);
    }

    #[test]
    fn designed_html_and_list_mail_are_marked_designed() {
        let layout = b"From: shop@example.com\r\nSubject: Sale\r\nContent-Type: text/html\r\n\r\n<img src=\"https://cdn.example.com/a.jpg\">";
        assert!(whole(layout).designed);
        let list = b"From: list@example.com\r\nSubject: Digest\r\nList-Id: <d.example.com>\r\nContent-Type: text/html\r\n\r\n<p>Hi.</p>";
        assert!(whole(list).designed);
        let note = b"From: ana@example.com\r\nSubject: Lunch\r\nContent-Type: text/html\r\n\r\n<div dir=\"ltr\">Noon?</div>";
        assert!(!whole(note).designed);
    }

    fn params(pairs: &[(&'static str, &'static str)]) -> BodyParams<'static> {
        use std::borrow::Cow;
        Some(
            pairs
                .iter()
                .map(|(key, value)| (Cow::Borrowed(*key), Cow::Borrowed(*value)))
                .collect(),
        )
    }

    fn common(
        ty: &'static str,
        subtype: &'static str,
        pairs: &[(&'static str, &'static str)],
        disposition: Option<&'static str>,
    ) -> BodyContentCommon<'static> {
        use std::borrow::Cow;
        BodyContentCommon {
            ty: ContentType {
                ty: Cow::Borrowed(ty),
                subtype: Cow::Borrowed(subtype),
                params: params(pairs),
            },
            disposition: disposition.map(|ty| ContentDisposition {
                ty: Cow::Borrowed(ty),
                params: None,
            }),
            language: None,
            location: None,
        }
    }

    fn single(
        id: Option<&'static str>,
        encoding: ContentEncoding<'static>,
        octets: u32,
    ) -> BodyContentSinglePart<'static> {
        use std::borrow::Cow;
        BodyContentSinglePart {
            id: id.map(Cow::Borrowed),
            md5: None,
            description: None,
            transfer_encoding: encoding,
            octets,
        }
    }

    fn leaf(
        ty: &'static str,
        subtype: &'static str,
        pairs: &[(&'static str, &'static str)],
        disposition: Option<&'static str>,
        id: Option<&'static str>,
        encoding: ContentEncoding<'static>,
        octets: u32,
    ) -> BodyStructure<'static> {
        let common = common(ty, subtype, pairs, disposition);
        let other = single(id, encoding, octets);
        if ty == "TEXT" {
            BodyStructure::Text {
                common,
                other,
                lines: 1,
                extension: None,
            }
        } else {
            BodyStructure::Basic {
                common,
                other,
                extension: None,
            }
        }
    }

    fn multipart(
        subtype: &'static str,
        pairs: &[(&'static str, &'static str)],
        bodies: Vec<BodyStructure<'static>>,
    ) -> BodyStructure<'static> {
        BodyStructure::Multipart {
            common: common("MULTIPART", subtype, pairs, None),
            bodies,
            extension: None,
        }
    }

    fn body_text() -> BodyStructure<'static> {
        leaf(
            "TEXT",
            "PLAIN",
            &[],
            None,
            None,
            ContentEncoding::SevenBit,
            20,
        )
    }

    fn first_part(structure: &BodyStructure<'static>) -> Message {
        first_part_reading(structure, b"Hello there.")
    }

    fn first_part_reading(structure: &BodyStructure<'static>, data: &'static [u8]) -> Message {
        let header = b"From: a@example.com\r\nSubject: Big\r\nContent-Type: multipart/mixed; boundary=x\r\n\r\n";
        parse(&Fetched {
            mailbox: "INBOX",
            uid: 1,
            seen: true,
            header,
            body: Body::FirstPart {
                mime: Some(b"Content-Type: text/plain; charset=utf-8\r\n\r\n"),
                data,
                attachments: listed_files(structure),
                html: has_html(structure),
                parts: parts_of(structure),
                encrypted: is_encrypted(structure),
                notice: is_notice(structure),
                calendar: None,
                trailing: Vec::new(),
            },
            arrived: None,
        })
        .expect("a message")
    }

    fn apple_inline_picture() -> BodyStructure<'static> {
        multipart(
            "MIXED",
            &[],
            vec![
                body_text(),
                leaf(
                    "IMAGE",
                    "JPEG",
                    &[("name", "roses.jpg")],
                    Some("inline"),
                    None,
                    ContentEncoding::Base64,
                    3_000_000,
                ),
                leaf(
                    "TEXT",
                    "PLAIN",
                    &[("charset", "iso-8859-1")],
                    None,
                    None,
                    ContentEncoding::QuotedPrintable,
                    20,
                ),
                leaf(
                    "TEXT",
                    "PLAIN",
                    &[("name", "notes.txt")],
                    Some("inline"),
                    None,
                    ContentEncoding::SevenBit,
                    20,
                ),
            ],
        )
    }

    #[test]
    fn finds_the_text_parts_after_an_inline_picture() {
        assert_eq!(trailing_text_sections(&apple_inline_picture()), [3]);
        let mut oversized = apple_inline_picture();
        if let BodyStructure::Multipart { bodies, .. } = &mut oversized
            && let BodyStructure::Text { other, .. } = &mut bodies[2]
        {
            other.octets = TRAILING_TEXT_UP_TO + 1;
        }
        assert!(trailing_text_sections(&oversized).is_empty());
        assert!(trailing_text_sections(&embedded_image(10)).is_empty());
        assert!(trailing_text_sections(&body_text()).is_empty());
    }

    #[test]
    fn decodes_a_trailing_text_part_by_its_own_charset_and_encoding() {
        assert_eq!(
            section_text(&apple_inline_picture(), 3, b"The tulips did=20not=E9.").as_deref(),
            Some("The tulips did not\u{e9}.")
        );
    }

    #[test]
    fn reads_the_text_after_an_inline_picture_in_a_large_message() {
        let structure = apple_inline_picture();
        let header = b"From: a@example.com\r\nSubject: Garden\r\nContent-Type: multipart/mixed; boundary=x\r\n\r\n";
        let message = parse(&Fetched {
            mailbox: "INBOX",
            uid: 1,
            seen: true,
            header,
            body: Body::FirstPart {
                mime: Some(b"Content-Type: text/plain; charset=utf-8\r\n\r\n"),
                data: b"The roses came up.\r\n",
                attachments: listed_files(&structure),
                html: false,
                parts: parts_of(&structure),
                encrypted: false,
                notice: false,
                calendar: None,
                trailing: vec!["The tulips did not.\r\n".into()],
            },
            arrived: None,
        })
        .expect("a message");
        assert_eq!(message.text, "The roses came up.\n\nThe tulips did not.");
        assert_eq!(message.attachments, ["roses.jpg", "notes.txt"]);
    }

    fn embedded_image(octets: u32) -> BodyStructure<'static> {
        multipart(
            "MIXED",
            &[],
            vec![
                body_text(),
                leaf(
                    "IMAGE",
                    "PNG",
                    &[("name", "logo.png")],
                    Some("inline"),
                    Some("<logo@example.com>"),
                    ContentEncoding::Base64,
                    octets,
                ),
            ],
        )
    }

    fn outlook_with_a_large_file() -> BodyStructure<'static> {
        let html = leaf(
            "TEXT",
            "HTML",
            &[],
            None,
            None,
            ContentEncoding::SevenBit,
            40,
        );
        let logo = leaf(
            "IMAGE",
            "PNG",
            &[("name", "image001.png")],
            Some("inline"),
            Some("<image001.png@01DB>"),
            ContentEncoding::Base64,
            4000,
        );
        let report = leaf(
            "APPLICATION",
            "PDF",
            &[("name", "report.pdf")],
            Some("attachment"),
            None,
            ContentEncoding::Base64,
            3_000_000,
        );
        let alternative = multipart("ALTERNATIVE", &[], vec![body_text(), html]);
        let related = multipart("RELATED", &[], vec![alternative, logo]);
        multipart("MIXED", &[], vec![related, report])
    }

    #[test]
    fn a_large_message_leaves_its_signature_logo_out_of_the_files() {
        let message = first_part(&outlook_with_a_large_file());
        assert_eq!(message.attachments, ["report.pdf"]);
    }

    #[test]
    fn a_large_message_keeps_its_files_types() {
        let message = first_part(&outlook_with_a_large_file());
        assert_eq!(message.attachment_types, ["application/pdf"]);
        let message = first_part_reading(&outlook_with_a_large_file(), b"");
        assert_eq!(message.attachment_types, ["image/png", "application/pdf"]);
    }

    #[test]
    fn a_large_message_with_no_text_still_lists_its_picture() {
        let message = first_part_reading(&outlook_with_a_large_file(), b"");
        assert_eq!(message.attachments, ["image001.png", "report.pdf"]);
    }

    #[test]
    fn large_voice_message_is_audio() {
        let structure = multipart(
            "MIXED",
            &[],
            vec![
                body_text(),
                leaf(
                    "AUDIO",
                    "MP4",
                    &[("name", "voice.m4a")],
                    Some("attachment"),
                    None,
                    ContentEncoding::Base64,
                    4_000_000,
                ),
            ],
        );
        let parts = parts_of(&structure);
        assert_eq!(parts.len(), 1);
        assert_eq!(parts[0].mime, "audio/mp4");
        assert_eq!(parts[0].name.as_deref(), Some("voice.m4a"));
        assert_eq!(parts[0].size, 3_000_000);
        assert!(!parts[0].embedded);
        assert_eq!(first_part(&structure).kinds, [Kind::PlainText, Kind::Audio]);
    }

    #[test]
    fn small_embedded_logo_on_the_first_part_path_is_formatted_text() {
        let structure = embedded_image(8_000);
        assert!(parts_of(&structure)[0].embedded);
        let message = first_part(&embedded_image(8_000));
        assert_eq!(message.kinds, [Kind::PlainText]);
    }

    #[test]
    fn base64_octets_count_as_decoded_size_at_the_picture_edge() {
        assert_eq!(parts_of(&embedded_image(120_000))[0].size, 90_000);
        assert_eq!(
            first_part(&embedded_image(120_000)).kinds,
            [Kind::PlainText]
        );
        assert_eq!(
            first_part(&embedded_image(140_000)).kinds,
            [Kind::PlainText, Kind::Pictures]
        );
    }

    #[test]
    fn attached_image_with_a_content_id_is_not_embedded() {
        let structure = multipart(
            "MIXED",
            &[],
            vec![
                body_text(),
                leaf(
                    "IMAGE",
                    "JPEG",
                    &[],
                    Some("attachment"),
                    Some("<photo@example.com>"),
                    ContentEncoding::SevenBit,
                    5_000,
                ),
            ],
        );
        assert!(!parts_of(&structure)[0].embedded);
        assert!(first_part(&structure).kinds.contains(&Kind::Pictures));
    }

    #[test]
    fn report_structure_is_a_notice() {
        let structure = multipart(
            "REPORT",
            &[("report-type", "delivery-status")],
            vec![
                body_text(),
                leaf(
                    "MESSAGE",
                    "DELIVERY-STATUS",
                    &[],
                    None,
                    None,
                    ContentEncoding::SevenBit,
                    300,
                ),
                leaf(
                    "MESSAGE",
                    "RFC822",
                    &[],
                    None,
                    None,
                    ContentEncoding::SevenBit,
                    2_000_000,
                ),
            ],
        );
        assert!(is_notice(&structure));
        assert_eq!(first_part(&structure).kinds, [Kind::Notices]);
    }

    #[test]
    fn disposition_notification_structure_is_a_notice() {
        let structure = multipart(
            "MIXED",
            &[],
            vec![
                body_text(),
                leaf(
                    "MESSAGE",
                    "DISPOSITION-NOTIFICATION",
                    &[],
                    None,
                    None,
                    ContentEncoding::SevenBit,
                    200,
                ),
            ],
        );
        assert!(is_notice(&structure));
        assert!(!is_notice(&embedded_image(8_000)));
    }

    #[test]
    fn encrypted_structure_is_anything_else() {
        let pgp = multipart(
            "ENCRYPTED",
            &[("protocol", "application/pgp-encrypted")],
            vec![
                leaf(
                    "APPLICATION",
                    "PGP-ENCRYPTED",
                    &[],
                    None,
                    None,
                    ContentEncoding::SevenBit,
                    11,
                ),
                leaf(
                    "APPLICATION",
                    "OCTET-STREAM",
                    &[],
                    None,
                    None,
                    ContentEncoding::SevenBit,
                    5_000,
                ),
            ],
        );
        assert!(is_encrypted(&pgp));
        assert_eq!(first_part(&pgp).kinds, [Kind::AnythingElse]);
        let enveloped = leaf(
            "APPLICATION",
            "PKCS7-MIME",
            &[("smime-type", "enveloped-data")],
            None,
            None,
            ContentEncoding::Base64,
            9_000,
        );
        assert!(is_encrypted(&enveloped));
        let signed_only = leaf(
            "APPLICATION",
            "PKCS7-MIME",
            &[("smime-type", "signed-data")],
            None,
            None,
            ContentEncoding::Base64,
            9_000,
        );
        assert!(!is_encrypted(&signed_only));
        assert!(!is_encrypted(&embedded_image(8_000)));
    }

    #[test]
    fn calendar_method_comes_from_the_structure() {
        let invitation = |method| {
            multipart(
                "ALTERNATIVE",
                &[],
                vec![
                    body_text(),
                    leaf(
                        "TEXT",
                        "CALENDAR",
                        &[("method", method)],
                        None,
                        None,
                        ContentEncoding::SevenBit,
                        900,
                    ),
                ],
            )
        };
        let reply = invitation("reply");
        assert_eq!(parts_of(&reply)[0].method.as_deref(), Some("REPLY"));
        assert_eq!(first_part(&reply).kinds, [Kind::InvitationReplies]);
        assert_eq!(
            first_part(&invitation("REQUEST")).kinds,
            [Kind::Invitations]
        );
    }

    #[test]
    fn signature_parts_add_no_kind_on_the_first_part_path() {
        let structure = multipart(
            "SIGNED",
            &[],
            vec![
                body_text(),
                leaf(
                    "APPLICATION",
                    "PGP-SIGNATURE",
                    &[],
                    None,
                    None,
                    ContentEncoding::SevenBit,
                    800,
                ),
            ],
        );
        assert_eq!(first_part(&structure).kinds, [Kind::PlainText]);
    }

    #[test]
    fn gmail_reaction_structure_is_only_a_reaction() {
        let structure = multipart(
            "ALTERNATIVE",
            &[],
            vec![
                body_text(),
                leaf(
                    "TEXT",
                    "VND.GOOGLE.EMAIL-REACTION+JSON",
                    &[],
                    None,
                    None,
                    ContentEncoding::SevenBit,
                    40,
                ),
                leaf(
                    "TEXT",
                    "HTML",
                    &[],
                    None,
                    None,
                    ContentEncoding::SevenBit,
                    200,
                ),
            ],
        );
        assert_eq!(first_part(&structure).kinds, [Kind::Reactions]);
    }

    fn mixed(parts: &str) -> Vec<u8> {
        format!(
            "From: a@example.com\r\nSubject: S\r\nContent-Type: multipart/mixed; boundary=\"m\"\r\n\r\n\
--m\r\nContent-Type: text/plain\r\n\r\nHello.\r\n{parts}--m--\r\n"
        )
        .into_bytes()
    }

    #[test]
    fn gmail_reaction_message_is_only_a_reaction() {
        let raw = b"From: a@example.com\r\nSubject: Re: Lunch\r\nContent-Type: multipart/alternative; boundary=\"a\"\r\n\r\n\
--a\r\nContent-Type: text/plain\r\n\r\nReacted.\r\n\
--a\r\nContent-Type: text/vnd.google.email-reaction+json\r\n\r\n{\"emoji\":\"\xf0\x9f\x91\x8d\",\"version\":1}\r\n\
--a\r\nContent-Type: text/html\r\n\r\n<p>Reacted.</p>\r\n--a--\r\n";
        assert_eq!(whole(raw).kinds, [Kind::Reactions]);
    }

    #[test]
    fn delivery_report_is_a_notice_whatever_it_carries() {
        let raw = b"From: a@example.com\r\nSubject: Undelivered\r\nContent-Type: multipart/report; report-type=delivery-status; boundary=\"r\"\r\n\r\n\
--r\r\nContent-Type: text/plain\r\n\r\nCould not deliver.\r\n\
--r\r\nContent-Type: message/delivery-status\r\n\r\nReporting-MTA: dns; example.com\r\n\r\n\
--r\r\nContent-Type: application/pdf; name=a.pdf\r\nContent-Disposition: attachment\r\n\r\nxx\r\n--r--\r\n";
        assert_eq!(whole(raw).kinds, [Kind::Notices]);
    }

    #[test]
    fn disposition_notification_part_is_a_notice() {
        let raw = mixed(
            "--m\r\nContent-Type: message/disposition-notification\r\n\r\nFinal-Recipient: rfc822; me@example.org\r\n\r\n",
        );
        assert_eq!(whole(&raw).kinds, [Kind::Notices]);
    }

    #[test]
    fn encrypted_message_is_anything_else() {
        let raw = b"From: a@example.com\r\nSubject: Secret\r\nContent-Type: multipart/encrypted; protocol=\"application/pgp-encrypted\"; boundary=\"e\"\r\n\r\n\
--e\r\nContent-Type: application/pgp-encrypted\r\n\r\nVersion: 1\r\n\
--e\r\nContent-Type: application/octet-stream\r\n\r\nxxxx\r\n--e--\r\n";
        assert_eq!(whole(raw).kinds, [Kind::AnythingElse]);
        let smime = b"From: a@example.com\r\nSubject: Secret\r\nContent-Type: application/pkcs7-mime; smime-type=enveloped-data; name=smime.p7m\r\nContent-Transfer-Encoding: base64\r\n\r\nQUJDREVG\r\n";
        assert_eq!(whole(smime).kinds, [Kind::AnythingElse]);
    }

    #[test]
    fn calendar_method_decides_invitation_or_reply() {
        let calendar = |method: &str| {
            mixed(&format!(
                "--m\r\nContent-Type: text/calendar; method={method}\r\n\r\nBEGIN:VCALENDAR\r\nMETHOD:{method}\r\nEND:VCALENDAR\r\n"
            ))
        };
        assert_eq!(whole(&calendar("REQUEST")).kinds, [Kind::Invitations]);
        assert_eq!(whole(&calendar("REPLY")).kinds, [Kind::InvitationReplies]);
    }

    #[test]
    fn signature_part_adds_no_kind() {
        let raw = mixed(
            "--m\r\nContent-Type: application/pgp-signature; name=signature.asc\r\n\r\n-----BEGIN PGP SIGNATURE-----\r\n",
        );
        assert_eq!(whole(&raw).kinds, [Kind::PlainText]);
    }

    #[test]
    fn notice_and_newsletter_headers_suppress_other_kinds() {
        let raw = b"From: a@example.com\r\nSubject: Away\r\nAuto-Submitted: auto-generated\r\nList-Id: <l.example.com>\r\nContent-Type: multipart/mixed; boundary=\"m\"\r\n\r\n\
--m\r\nContent-Type: text/plain\r\n\r\nBack soon.\r\n\
--m\r\nContent-Type: audio/mp4; name=a.m4a\r\nContent-Disposition: attachment\r\n\r\nxx\r\n--m--\r\n";
        assert_eq!(whole(raw).kinds, [Kind::Notices]);
        let no = b"From: a@example.com\r\nSubject: Hi\r\nAuto-Submitted: no\r\n\r\nHello.";
        assert_eq!(whole(no).kinds, [Kind::PlainText]);
    }

    fn gmail_invitation(method: &str) -> Vec<u8> {
        format!(
            "From: a@example.com\r\nSubject: Invitation\r\nContent-Type: multipart/mixed; boundary=\"m\"\r\n\r\n\
--m\r\nContent-Type: multipart/alternative; boundary=\"a\"\r\n\r\n\
--a\r\nContent-Type: text/plain\r\n\r\nLunch on Friday.\r\n\
--a\r\nContent-Type: text/html\r\n\r\n<p>Lunch on Friday.</p>\r\n\
--a\r\nContent-Type: text/calendar; charset=UTF-8; method={method}\r\n\r\nBEGIN:VCALENDAR\r\nMETHOD:{method}\r\nEND:VCALENDAR\r\n--a--\r\n\
--m\r\nContent-Type: application/ics; name=\"invite.ics\"\r\nContent-Disposition: attachment; filename=\"invite.ics\"\r\n\r\nBEGIN:VCALENDAR\r\nMETHOD:{method}\r\nEND:VCALENDAR\r\n--m--\r\n"
        )
        .into_bytes()
    }

    #[test]
    fn gmail_invite_ics_copy_adds_no_kind() {
        assert_eq!(
            whole(&gmail_invitation("REPLY")).kinds,
            [Kind::InvitationReplies]
        );
        assert_eq!(
            whole(&gmail_invitation("REQUEST")).kinds,
            [Kind::Invitations]
        );
    }

    #[test]
    fn an_invitation_shows_no_chip_for_its_calendar_data() {
        let raw = String::from_utf8(gmail_invitation("REQUEST"))
            .expect("text")
            .replace(
                "METHOD:REQUEST\r\nEND",
                "METHOD:REQUEST\r\nBEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Lunch\r\nDTSTART:20261116T170000Z\r\nEND:VEVENT\r\nEND",
            );
        let message = whole(raw.as_bytes());
        assert!(message.invite.is_some());
        assert!(!message.attachments.is_empty());
        assert!(message.shown_attachments().is_empty());
    }

    #[test]
    fn a_second_ics_file_keeps_every_calendar_chip() {
        let raw = mixed(
            "--m\r\nContent-Type: text/calendar; method=REQUEST\r\n\r\nBEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Lunch\r\nDTSTART:20261116T170000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n\
--m\r\nContent-Type: application/ics; name=\"invite.ics\"\r\nContent-Disposition: attachment\r\n\r\nBEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n\
--m\r\nContent-Type: application/ics; name=\"other.ics\"\r\nContent-Disposition: attachment\r\n\r\nBEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n\
--m\r\nContent-Type: application/pdf; name=\"agenda.pdf\"\r\nContent-Disposition: attachment\r\n\r\nPDF\r\n",
        );
        let message = whole(&raw);
        assert!(message.invite.is_some());
        assert_eq!(message.shown_attachments().len(), message.attachments.len());
    }

    #[test]
    fn other_attachments_stay_beside_an_invitation() {
        let raw = mixed(
            "--m\r\nContent-Type: text/calendar; method=REQUEST\r\n\r\nBEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\nUID:a\r\nSUMMARY:Lunch\r\nDTSTART:20261116T170000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n\
--m\r\nContent-Type: application/ics; name=\"invite.ics\"\r\nContent-Disposition: attachment\r\n\r\nBEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n\
--m\r\nContent-Type: application/pdf; name=\"agenda.pdf\"\r\nContent-Disposition: attachment\r\n\r\nPDF\r\n",
        );
        let message = whole(&raw);
        assert!(message.invite.is_some());
        let shown: Vec<&str> = message
            .shown_attachments()
            .into_iter()
            .map(|(_, name)| name.as_str())
            .collect();
        assert_eq!(shown, ["agenda.pdf"]);
    }

    #[test]
    fn lone_ics_attachment_is_an_invitation() {
        let raw = mixed(
            "--m\r\nContent-Type: application/ics; name=\"invite.ics\"\r\nContent-Disposition: attachment\r\n\r\nBEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n",
        );
        assert_eq!(whole(&raw).kinds, [Kind::Invitations]);
        let named = mixed(
            "--m\r\nContent-Type: application/octet-stream; name=\"meeting.ICS\"\r\nContent-Disposition: attachment\r\n\r\nBEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n",
        );
        assert_eq!(whole(&named).kinds, [Kind::Invitations]);
    }

    #[test]
    fn gmail_invite_ics_copy_adds_no_kind_on_the_first_part_path() {
        let invitation = |method| {
            multipart(
                "MIXED",
                &[],
                vec![
                    multipart(
                        "ALTERNATIVE",
                        &[],
                        vec![
                            body_text(),
                            leaf(
                                "TEXT",
                                "CALENDAR",
                                &[("method", method)],
                                None,
                                None,
                                ContentEncoding::SevenBit,
                                900,
                            ),
                        ],
                    ),
                    leaf(
                        "APPLICATION",
                        "ICS",
                        &[("name", "invite.ics")],
                        Some("attachment"),
                        None,
                        ContentEncoding::Base64,
                        1_200,
                    ),
                ],
            )
        };
        assert_eq!(
            first_part(&invitation("REPLY")).kinds,
            [Kind::InvitationReplies]
        );
        assert_eq!(
            first_part(&invitation("REQUEST")).kinds,
            [Kind::Invitations]
        );
        let lone = multipart(
            "MIXED",
            &[],
            vec![
                body_text(),
                leaf(
                    "APPLICATION",
                    "ICS",
                    &[("name", "invite.ics")],
                    Some("attachment"),
                    None,
                    ContentEncoding::Base64,
                    1_200,
                ),
            ],
        );
        assert_eq!(first_part(&lone).kinds, [Kind::Invitations]);
    }

    #[test]
    fn every_smime_type_but_signatures_is_encrypted() {
        let smime = |subtype, smime_type| {
            leaf(
                "APPLICATION",
                subtype,
                &[("smime-type", smime_type)],
                None,
                None,
                ContentEncoding::Base64,
                9_000,
            )
        };
        assert!(is_encrypted(&smime("X-PKCS7-MIME", "enveloped-data")));
        assert!(is_encrypted(&smime("PKCS7-MIME", "authEnveloped-data")));
        assert!(!is_encrypted(&smime("X-PKCS7-MIME", "signed-data")));
        assert!(!is_encrypted(&smime("PKCS7-MIME", "certs-only")));
        let legacy = b"From: a@example.com\r\nSubject: Secret\r\nContent-Type: application/x-pkcs7-mime; smime-type=enveloped-data; name=smime.p7m\r\nContent-Transfer-Encoding: base64\r\n\r\nQUJDREVG\r\n";
        assert_eq!(whole(legacy).kinds, [Kind::AnythingElse]);
        let authenticated = b"From: a@example.com\r\nSubject: Secret\r\nContent-Type: application/pkcs7-mime; smime-type=authEnveloped-data; name=smime.p7m\r\nContent-Transfer-Encoding: base64\r\n\r\nQUJDREVG\r\n";
        assert_eq!(whole(authenticated).kinds, [Kind::AnythingElse]);
    }

    const ICS: &str = "BEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\nBEGIN:VEVENT\r\nUID:big-1\r\nSUMMARY:Review\r\nDTSTART:20261115T190000Z\r\nDTEND:20261115T200000Z\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    fn invitation_with_pdf(encoding: ContentEncoding<'static>) -> BodyStructure<'static> {
        multipart(
            "MIXED",
            &[],
            vec![
                multipart(
                    "ALTERNATIVE",
                    &[],
                    vec![
                        body_text(),
                        leaf(
                            "TEXT",
                            "HTML",
                            &[],
                            None,
                            None,
                            ContentEncoding::SevenBit,
                            40,
                        ),
                        leaf("TEXT", "CALENDAR", &[], None, None, encoding, 400),
                    ],
                ),
                leaf(
                    "APPLICATION",
                    "PDF",
                    &[("name", "deck.pdf")],
                    Some("attachment"),
                    None,
                    ContentEncoding::Base64,
                    4_000_000,
                ),
            ],
        )
    }

    #[test]
    fn calendar_section_finds_the_calendar_leaf() {
        let structure = invitation_with_pdf(ContentEncoding::SevenBit);
        assert_eq!(calendar_section(&structure), Some(vec![1, 3]));
    }

    #[test]
    fn calendar_section_is_none_without_one() {
        assert_eq!(calendar_section(&embedded_image(1000)), None);
    }

    #[test]
    fn calendar_text_decodes_the_transfer_encoding() {
        use base64::Engine;
        let encoded = base64::engine::general_purpose::STANDARD.encode(ICS);
        let structure = invitation_with_pdf(ContentEncoding::Base64);
        let text = calendar_text(&structure, encoded.as_bytes()).expect("text");
        assert_eq!(String::from_utf8(text).expect("utf8"), ICS);

        let structure = invitation_with_pdf(ContentEncoding::QuotedPrintable);
        let quoted = "BEGIN:VCALENDAR\r\nSUMMARY:Caf=C3=A9\r\nEND:VCALENDAR\r\n";
        let text = calendar_text(&structure, quoted.as_bytes()).expect("text");
        assert!(String::from_utf8(text).expect("utf8").contains("Caf\u{e9}"));
    }

    #[test]
    fn calendar_text_honours_its_charset() {
        let structure = leaf(
            "TEXT",
            "CALENDAR",
            &[("charset", "iso-8859-1")],
            None,
            None,
            ContentEncoding::QuotedPrintable,
            40,
        );
        let quoted = "BEGIN:VCALENDAR\r\nSUMMARY:Caf=E9 Pl=E4ne\r\nEND:VCALENDAR\r\n";
        let text = calendar_text(&structure, quoted.as_bytes()).expect("text");
        assert!(
            String::from_utf8(text)
                .expect("utf8")
                .contains("Caf\u{e9} Pl\u{e4}ne")
        );
    }

    #[test]
    fn a_large_invitation_still_has_its_invite() {
        let structure = invitation_with_pdf(ContentEncoding::SevenBit);
        let header = b"From: a@example.com\r\nSubject: Review\r\nContent-Type: multipart/mixed; boundary=x\r\n\r\n";
        let message = parse(&Fetched {
            mailbox: "INBOX",
            uid: 1,
            seen: true,
            header,
            body: Body::FirstPart {
                mime: Some(b"Content-Type: text/plain; charset=utf-8\r\n\r\n"),
                data: b"Hello there.",
                attachments: listed_files(&structure),
                html: has_html(&structure),
                parts: parts_of(&structure),
                encrypted: false,
                notice: false,
                calendar: Some(ICS.as_bytes()),
                trailing: Vec::new(),
            },
            arrived: None,
        })
        .expect("a message");
        assert!(message.invite.is_some());
        assert!(first_part(&structure).invite.is_none());
    }
}
