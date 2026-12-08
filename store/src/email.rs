// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::collections::{HashMap, VecDeque};

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use mail_parser::MessageParser;
use mail_parser::decoders::charsets::charset_decoder;

use crate::Located;

const KEPT_BYTES: usize = 32 * 1024 * 1024;

type Place = (String, String, u32);

#[derive(Default)]
pub(crate) struct Kept {
    order: VecDeque<Place>,
    documents: HashMap<Place, String>,
    bytes: usize,
}

impl Kept {
    pub(crate) fn get(&self, account: &str, at: &Located) -> Option<String> {
        self.documents
            .get(&(account.to_string(), at.mailbox.clone(), at.uid))
            .cloned()
    }

    pub(crate) fn keep(&mut self, account: &str, at: &Located, document: &str) {
        let place = (account.to_string(), at.mailbox.clone(), at.uid);
        if document.len() > KEPT_BYTES || self.documents.contains_key(&place) {
            return;
        }
        while self.bytes + document.len() > KEPT_BYTES {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(gone) = self.documents.remove(&oldest) {
                self.bytes -= gone.len();
            }
        }
        self.bytes += document.len();
        self.order.push_back(place.clone());
        self.documents.insert(place, document.to_string());
    }
}

/// An attached web page as Email View draws it: a saved web archive as a
/// message, a picture as one image, and other HTML in its declared charset.
pub fn attachment_page(name: &str, bytes: &[u8]) -> String {
    let name = name.to_ascii_lowercase();
    if name.ends_with(".mht") || name.ends_with(".mhtml") {
        if let Some(page) = document(bytes) {
            return page;
        }
    } else if name.ends_with(".svg") {
        return format!(
            "<img src=\"data:image/svg+xml;base64,{}\">",
            STANDARD.encode(bytes)
        );
    }
    match declared_charset(bytes).and_then(|charset| charset_decoder(charset.as_bytes())) {
        Some(decode) => decode(bytes),
        None => String::from_utf8_lossy(bytes).into_owned(),
    }
}

/// The charset a `<meta>` near the top of an HTML page names.
fn declared_charset(bytes: &[u8]) -> Option<String> {
    let head = String::from_utf8_lossy(&bytes[..bytes.len().min(1024)]).to_ascii_lowercase();
    head.split("<meta").skip(1).find_map(|meta| {
        let meta = &meta[..meta.find('>').unwrap_or(meta.len())];
        let value = &meta[meta.find("charset=")? + "charset=".len()..];
        let value = value.trim_start_matches(['"', '\'', ' ']);
        let end = value
            .find(['"', '\'', ';', ' ', '/'])
            .unwrap_or(value.len());
        Some(value[..end].to_string()).filter(|charset| !charset.is_empty())
    })
}

pub(crate) fn document(raw: &[u8]) -> Option<String> {
    let message = MessageParser::default().parse(raw)?;
    let html = message
        .html_body()
        .filter(|part| part.is_content_type("text", "html"))
        .filter_map(|part| crate::content::part_text(&part))
        .collect::<Vec<_>>();
    if html.is_empty() {
        let text = crate::content::body_text(&message).unwrap_or_default();
        return Some(format!(
            "<pre style=\"white-space: pre-wrap; font: 15px sans-serif\">{}</pre>",
            escape(&text)
        ));
    }
    let mut document = html.join("\n");
    for part in message.parts() {
        let declared = part
            .content_type()
            .filter(|kind| kind.ctype().eq_ignore_ascii_case("image"))
            .map(|kind| format!("image/{}", kind.subtype().unwrap_or("png")));
        let location = part.content_location().filter(|_| declared.is_some());
        let id = part.content_id();
        if id.is_none() && location.is_none() {
            continue;
        }
        let bytes = part.decoded();
        let kind = sniffed(&bytes)
            .map(str::to_string)
            .or(declared)
            .unwrap_or_else(|| "application/octet-stream".into());
        let uri = format!("data:{kind};base64,{}", STANDARD.encode(bytes));
        if let Some(id) = id {
            document = replace_cid(&document, id, &uri);
        }
        if let Some(location) = location {
            document = replace_location(&document, location.trim(), &uri);
        }
    }
    Some(document)
}

/// The image type a part's bytes begin with, since some mailers send an
/// inline picture as `application/octet-stream`.
fn sniffed(bytes: &[u8]) -> Option<&'static str> {
    let starts = |magic: &[u8]| bytes.starts_with(magic);
    if starts(b"\x89PNG\r\n\x1a\n") {
        Some("image/png")
    } else if starts(b"\xff\xd8\xff") {
        Some("image/jpeg")
    } else if starts(b"GIF87a") || starts(b"GIF89a") {
        Some("image/gif")
    } else if starts(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("image/webp")
    } else if starts(b"BM") {
        Some("image/bmp")
    } else {
        let head = String::from_utf8_lossy(&bytes[..bytes.len().min(512)]).to_ascii_lowercase();
        head.contains("<svg").then_some("image/svg+xml")
    }
}

/// Where the HTML says `cid:` and the Content-ID `id`, ignoring case: each
/// match's byte range, and whether it ends there rather than running on into
/// a longer ID.
fn cid_matches(html: &str, id: &str) -> Vec<(usize, usize, bool)> {
    let lower = html.to_ascii_lowercase();
    let id = id.trim().trim_start_matches('<').trim_end_matches('>');
    let wanted = format!("cid:{}", id.to_ascii_lowercase());
    let mut matches = Vec::new();
    let mut rest = 0;
    while let Some(found) = lower[rest..].find(&wanted) {
        let start = rest + found;
        let end = start + wanted.len();
        let whole = html[end..]
            .chars()
            .next()
            .is_none_or(|next| matches!(next, '"' | '\'' | ')' | '>' | ' ' | '\t' | '\r' | '\n'));
        matches.push((start, end, whole));
        rest = end;
    }
    matches
}

/// Whether the HTML shows the part with Content-ID `id` inline.
pub(crate) fn references_cid(html: &str, id: &str) -> bool {
    cid_matches(html, id).iter().any(|&(.., whole)| whole)
}

fn replace_cid(html: &str, id: &str, uri: &str) -> String {
    let mut out = String::with_capacity(html.len());
    let mut rest = 0;
    for (start, end, whole) in cid_matches(html, id) {
        out.push_str(&html[rest..start]);
        out.push_str(if whole { uri } else { &html[start..end] });
        rest = end;
    }
    out.push_str(&html[rest..]);
    out
}

/// The HTML with each quoted or `url()` reference to an image's
/// Content-Location, as a saved web archive makes them, pointing at `uri`.
fn replace_location(html: &str, location: &str, uri: &str) -> String {
    if location.is_empty() {
        return html.to_string();
    }
    let mut out = String::with_capacity(html.len());
    let mut rest = 0;
    for (start, _) in html.match_indices(location) {
        let end = start + location.len();
        let before = html[..start].chars().next_back();
        let after = html[end..].chars().next();
        let quoted = matches!(
            (before, after),
            (Some('"'), Some('"')) | (Some('\''), Some('\'')) | (Some('('), Some(')'))
        );
        if quoted && start >= rest {
            out.push_str(&html[rest..start]);
            out.push_str(uri);
            rest = end;
        }
    }
    out.push_str(&html[rest..]);
    out
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use super::{KEPT_BYTES, Kept, attachment_page, document, replace_cid};
    use crate::Located;

    fn at(uid: u32) -> Located {
        Located {
            mailbox: "INBOX".into(),
            uid,
            message_id: None,
        }
    }

    #[test]
    fn kept_emails_give_way_to_newer_ones_past_the_limit() {
        let mut kept = Kept::default();
        let third = "x".repeat(KEPT_BYTES / 3 + 1);
        for uid in 1..=3 {
            kept.keep("a", &at(uid), &third);
        }
        assert!(kept.get("a", &at(1)).is_none());
        assert!(kept.get("a", &at(2)).is_some());
        assert!(kept.get("a", &at(3)).is_some());
        assert!(kept.get("b", &at(3)).is_none());
    }

    #[test]
    fn paints_inline_images_from_the_message() {
        let raw = b"From: a@example.com\r\nSubject: Logo\r\nContent-Type: multipart/related; boundary=x\r\n\r\n--x\r\nContent-Type: text/html\r\n\r\n<p><img src=\"cid:logo@host\"></p>\r\n--x\r\nContent-Type: image/png\r\nContent-ID: <logo@host>\r\nContent-Transfer-Encoding: base64\r\n\r\naGk=\r\n--x--\r\n";
        let html = document(raw).expect("a document");
        assert!(
            html.contains("src=\"data:image/png;base64,aGk=\""),
            "{html}"
        );
    }

    #[test]
    fn paints_an_inline_image_whatever_type_it_was_sent_as() {
        let raw = b"From: a@example.com\r\nSubject: Logo\r\nContent-Type: multipart/related; boundary=x\r\n\r\n--x\r\nContent-Type: text/html\r\n\r\n<p><img src=\"cid:logo@host\"></p>\r\n--x\r\nContent-Type: application/octet-stream\r\nContent-ID: <logo@host>\r\nContent-Transfer-Encoding: base64\r\n\r\n/9j/4AAQ\r\n--x--\r\n";
        let html = document(raw).expect("a document");
        assert!(
            html.contains("src=\"data:image/jpeg;base64,/9j/4AAQ\""),
            "{html}"
        );
    }

    #[test]
    fn reads_utf8_labelled_as_windows_1252_as_utf8() {
        let raw = b"From: a@example.com\r\nSubject: Statement\r\nContent-Type: text/html; charset=windows-1252\r\nContent-Transfer-Encoding: quoted-printable\r\n\r\n<p>That=E2=80=99s the difference</p>\r\n";
        let html = document(raw).expect("a document");
        assert!(html.contains("That\u{2019}s"), "{html}");
    }

    #[test]
    fn leaves_a_longer_cid_alone() {
        assert_eq!(
            replace_cid("<img src=\"CID:a\"><img src=\"cid:ab\">", "a", "data:x"),
            "<img src=\"data:x\"><img src=\"cid:ab\">"
        );
    }

    #[test]
    fn shows_a_plain_message_as_escaped_text() {
        let raw = b"From: a@example.com\r\nSubject: Hi\r\n\r\n1 < 2 & so on";
        let html = document(raw).expect("a document");
        assert!(html.contains("1 &lt; 2 &amp; so on"), "{html}");
    }

    #[test]
    fn a_web_page_attachment_is_its_own_html() {
        let page = attachment_page("a.html", b"<p>Hi</p>");
        assert!(page.contains("<p>Hi</p>"), "{page}");
    }

    #[test]
    fn a_web_page_is_read_in_the_charset_it_declares() {
        let page = attachment_page(
            "menu.htm",
            b"<html><head><meta http-equiv=\"Content-Type\" content=\"text/html; charset=windows-1252\"></head><p>Caf\xe9</p>",
        );
        assert!(page.contains("Caf\u{e9}"), "{page}");
        let page = attachment_page("menu.HTML", b"<meta charset='iso-8859-1'><p>Caf\xe9</p>");
        assert!(page.contains("Caf\u{e9}"), "{page}");
    }

    #[test]
    fn a_web_page_without_a_charset_is_read_as_utf8() {
        let page = attachment_page("a.html", "<p>Caf\u{e9}</p>\u{ff}".as_bytes());
        assert!(page.contains("Caf\u{e9}"), "{page}");
        let page = attachment_page("a.html", b"<p>Caf\xe9</p>");
        assert!(page.contains("Caf\u{fffd}"), "{page}");
    }

    #[test]
    fn an_svg_attachment_is_one_picture() {
        let svg = b"<svg xmlns=\"http://www.w3.org/2000/svg\"><script>alert(1)</script><rect width=\"9\" height=\"9\"/></svg>";
        let page = attachment_page("logo.svg", svg);
        assert_eq!(
            page,
            format!(
                "<img src=\"data:image/svg+xml;base64,{}\">",
                base64::Engine::encode(&super::STANDARD, svg)
            )
        );
    }

    #[test]
    fn a_saved_web_archive_paints_its_inline_images() {
        let raw = b"From: <Saved by Blink>\r\nSubject: Statement\r\nMIME-Version: 1.0\r\nContent-Type: multipart/related; type=\"text/html\"; boundary=x\r\n\r\n--x\r\nContent-Type: text/html\r\nContent-Location: https://bank.example/statement\r\n\r\n<p><img src=\"cid:logo@host\"><img src=\"https://bank.example/seal.png\"><a href=\"https://bank.example/statement\">Here</a></p>\r\n--x\r\nContent-Type: image/png\r\nContent-ID: <logo@host>\r\nContent-Transfer-Encoding: base64\r\n\r\naGk=\r\n--x\r\nContent-Type: image/gif\r\nContent-Location: https://bank.example/seal.png\r\nContent-Transfer-Encoding: base64\r\n\r\nR0lGODlh\r\n--x--\r\n";
        for name in ["statement.mht", "Statement.MHTML"] {
            let page = attachment_page(name, raw);
            assert!(
                page.contains("src=\"data:image/png;base64,aGk=\""),
                "{page}"
            );
            assert!(
                page.contains("src=\"data:image/gif;base64,R0lGODlh\""),
                "{page}"
            );
            assert!(
                page.contains("href=\"https://bank.example/statement\""),
                "{page}"
            );
        }
    }
}
