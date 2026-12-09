// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::collections::{HashMap, HashSet, VecDeque};
use std::rc::Rc;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use mail_parser::MessageParser;
use mail_parser::decoders::charsets::charset_decoder;

use crate::Located;

const KEPT_BYTES: usize = 32 * 1024 * 1024;
const PAGE_BYTES: usize = 8 * 1024 * 1024;
const LONGEST_REFERENCE: usize = 1024;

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

/// An attached web page as Web View draws it: a saved web archive as a
/// message, a picture as one image, and other HTML in its declared charset.
pub fn attachment_page(name: &str, bytes: &[u8]) -> String {
    match crate::real_extension(name).as_deref() {
        Some("mht" | "mhtml") => {
            if let Some(page) = document(bytes) {
                return page;
            }
        }
        Some("svg" | "svgz") => {
            return format!(
                "<img src=\"data:image/svg+xml;base64,{}\">",
                STANDARD.encode(bytes)
            );
        }
        _ => {}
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
        Some(value[..end].to_string()).filter(|charset| !charset.is_empty() && !wide(charset))
    })
}

/// Whether a charset label names UTF-16 or UTF-32, which a page that could be
/// read far enough to find its `<meta>` cannot be in.
fn wide(label: &str) -> bool {
    [
        "utf-16", "utf16", "utf-32", "utf32", "ucs-2", "ucs-4", "ucs2", "ucs4",
    ]
    .iter()
    .any(|wide| label.starts_with(wide))
        || matches!(
            label,
            "unicode" | "csunicode" | "iso-10646-ucs-2" | "unicodefeff" | "unicodefffe"
        )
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
    let mut cids = HashMap::new();
    let mut locations = HashMap::new();
    for part in message.parts() {
        let declared = part
            .content_type()
            .filter(|kind| kind.ctype().eq_ignore_ascii_case("image"))
            .map(|kind| format!("image/{}", kind.subtype().unwrap_or("png")));
        let location = part
            .content_location()
            .map(str::trim)
            .filter(|location| declared.is_some() && !location.is_empty());
        let id = part.content_id();
        if id.is_none() && location.is_none() {
            continue;
        }
        let bytes = part.decoded();
        let kind = sniffed(&bytes)
            .map(str::to_string)
            .or(declared)
            .unwrap_or_else(|| "application/octet-stream".into());
        let uri: Rc<str> = format!("data:{kind};base64,{}", STANDARD.encode(bytes)).into();
        if let Some(location) = location.filter(|location| location.len() <= LONGEST_REFERENCE) {
            locations.insert(location.to_string(), uri.clone());
        }
        if let Some(id) = id.map(bare_cid).filter(|id| id.len() <= LONGEST_REFERENCE) {
            cids.insert(id, uri);
        }
    }
    Some(inlined(&html.join("\n"), &cids, &locations))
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

fn bare_cid(id: &str) -> String {
    id.trim()
        .trim_start_matches('<')
        .trim_end_matches('>')
        .to_ascii_lowercase()
}

fn ends_cid(next: u8) -> bool {
    matches!(
        next,
        b'"' | b'\'' | b')' | b'>' | b' ' | b'\t' | b'\r' | b'\n'
    )
}

/// Where the HTML says `cid:` and the Content-ID `id`, ignoring case: each
/// match's byte range, and whether it ends there rather than running on into
/// a longer ID.
fn cid_matches(html: &str, id: &str) -> Vec<(usize, usize, bool)> {
    let lower = html.to_ascii_lowercase();
    let wanted = format!("cid:{}", bare_cid(id));
    let mut matches = Vec::new();
    let mut rest = 0;
    while let Some(found) = lower[rest..].find(&wanted) {
        let start = rest + found;
        let end = start + wanted.len();
        let whole = html.as_bytes().get(end).is_none_or(|&next| ends_cid(next));
        matches.push((start, end, whole));
        rest = end;
    }
    matches
}

/// Whether the HTML shows the part with Content-ID `id` inline.
pub(crate) fn references_cid(html: &str, id: &str) -> bool {
    cid_matches(html, id).iter().any(|&(.., whole)| whole)
}

/// The HTML with each `cid:` reference to a Content-ID in `cids`, and each
/// quoted or `url()` reference to a Content-Location in `locations`, pointing
/// at that part's data URI, in one pass that reads each character a bounded
/// number of times. A part's first reference is always inlined; a reference
/// that repeats a part stays as it is once the repeats would pass
/// `PAGE_BYTES`.
fn inlined(
    html: &str,
    cids: &HashMap<String, Rc<str>>,
    locations: &HashMap<String, Rc<str>>,
) -> String {
    let bytes = html.as_bytes();
    let mut out = String::with_capacity(html.len());
    let mut at = 0;
    let mut shown = HashSet::new();
    let mut repeated = 0;
    let mut fits = |uri: &Rc<str>| {
        if shown.insert(Rc::as_ptr(uri)) {
            true
        } else if repeated + uri.len() <= PAGE_BYTES {
            repeated += uri.len();
            true
        } else {
            false
        }
    };
    while at < bytes.len() {
        let plain = at;
        while at < bytes.len() && !matches!(bytes[at], b'c' | b'C' | b'"' | b'\'' | b'(') {
            at += 1;
        }
        out.push_str(&html[plain..at]);
        let Some(&next) = bytes.get(at) else {
            break;
        };
        if bytes.len() - at >= 4 && bytes[at..at + 4].eq_ignore_ascii_case(b"cid:") {
            let id = reference(&html[at + 4..], |found| ends_cid(found) || found == b'(');
            let end = at + 4 + id.len();
            match cids.get(&id.to_ascii_lowercase()).filter(|uri| fits(uri)) {
                Some(uri) => out.push_str(uri),
                None => out.push_str(&html[at..end]),
            }
            at = end;
            continue;
        }
        out.push(char::from(next));
        at += 1;
        let closer = match next {
            b'(' => b')',
            b'"' | b'\'' => next,
            _ => continue,
        };
        if locations.is_empty() {
            continue;
        }
        let value = reference(&html[at..], |found| {
            found == closer || (closer == b')' && found == b'(')
        });
        if !value.is_empty()
            && bytes.get(at + value.len()) == Some(&closer)
            && let Some(uri) = locations.get(value).filter(|uri| fits(uri))
        {
            out.push_str(uri);
            at += value.len();
        }
    }
    out
}

/// The start of `text` up to the first byte `ends` accepts, read no further
/// than a kept reference can be long. Every byte `ends` accepts is ASCII, so
/// it always ends between characters.
fn reference(text: &str, ends: impl Fn(u8) -> bool) -> &str {
    let bytes = text.as_bytes();
    let limit = bytes.len().min(LONGEST_REFERENCE + 1);
    let mut end = 0;
    while end < limit && !ends(bytes[end]) {
        end += 1;
    }
    while !text.is_char_boundary(end) {
        end -= 1;
    }
    &text[..end]
}

fn escape(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;
    use std::rc::Rc;

    use super::{KEPT_BYTES, Kept, PAGE_BYTES, STANDARD, attachment_page, document, inlined};
    use crate::Located;
    use base64::Engine;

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
        let cids = [("a".to_string(), Rc::from("data:x"))].into();
        assert_eq!(
            inlined(
                "<img src=\"CID:a\"><img src=\"cid:ab\">",
                &cids,
                &HashMap::new()
            ),
            "<img src=\"data:x\"><img src=\"cid:ab\">"
        );
    }

    #[test]
    fn references_are_found_in_linear_time() {
        let long = format!("https://example.com/{}", "a".repeat(1000));
        let cids = [("logo@host".to_string(), Rc::from("data:x"))].into();
        let locations = [(long.clone(), Rc::from("data:y"))].into();
        let size = 4 * 1024 * 1024;
        for html in [
            "cid:".repeat(size / 4),
            "\"".repeat(size),
            "(".repeat(size),
            "'".repeat(size),
            format!("({}", "(a".repeat(size / 2)),
        ] {
            let started = std::time::Instant::now();
            inlined(&html, &cids, &locations);
            let took = started.elapsed();
            assert!(
                took < std::time::Duration::from_secs(2),
                "{:?} took {took:?}",
                &html[..8]
            );
        }
        assert_eq!(
            inlined(
                &format!("<img src=\"{long}\"><b style=\"background:url({long})\">"),
                &cids,
                &locations
            ),
            "<img src=\"data:y\"><b style=\"background:url(data:y)\">"
        );
    }

    #[test]
    fn a_reference_longer_than_any_kept_is_left_alone() {
        let id = format!("{}@host", "a".repeat(2000));
        let raw = format!(
            "From: a@example.com\r\nContent-Type: multipart/related; boundary=x\r\n\r\n--x\r\nContent-Type: text/html\r\n\r\n<img src=\"cid:{id}\">\r\n--x\r\nContent-Type: image/png\r\nContent-ID: <{id}>\r\nContent-Transfer-Encoding: base64\r\n\r\naGk=\r\n--x--\r\n"
        );
        let page = document(raw.as_bytes()).expect("a document");
        assert!(page.contains(&format!("src=\"cid:{id}\"")), "{page}");
    }

    #[test]
    fn an_image_referenced_over_and_over_stays_within_the_budget() {
        let image = STANDARD.encode(vec![0u8; 100 * 1024]);
        let html = "<img src=\"cid:logo@host\">".repeat(10_000);
        let raw = format!(
            "From: a@example.com\r\nContent-Type: multipart/related; boundary=x\r\n\r\n--x\r\nContent-Type: text/html\r\n\r\n{html}\r\n--x\r\nContent-Type: image/png\r\nContent-ID: <logo@host>\r\nContent-Transfer-Encoding: base64\r\n\r\n{image}\r\n--x--\r\n"
        );
        let uri = format!("data:image/png;base64,{image}");
        for page in [
            document(raw.as_bytes()).expect("a document"),
            attachment_page("logo.mht", raw.as_bytes()),
        ] {
            assert!(
                page.len() <= html.len() + uri.len() + PAGE_BYTES,
                "{}",
                page.len()
            );
            assert!(page.contains(&format!("src=\"{uri}\"")));
            assert!(page.contains("src=\"cid:logo@host\""));
        }
    }

    #[test]
    fn every_inline_picture_is_shown_once_whatever_its_size() {
        let photos: Vec<String> = (1..=3u8)
            .map(|photo| STANDARD.encode(vec![photo; 4 * 1024 * 1024]))
            .collect();
        let parts: String = photos
            .iter()
            .enumerate()
            .map(|(index, photo)| {
                format!(
                    "--x\r\nContent-Type: image/jpeg\r\nContent-ID: <photo{index}@host>\r\nContent-Transfer-Encoding: base64\r\n\r\n{photo}\r\n"
                )
            })
            .collect();
        let raw = format!(
            "From: a@example.com\r\nContent-Type: multipart/related; boundary=x\r\n\r\n--x\r\nContent-Type: text/html\r\n\r\n<img src=\"cid:photo0@host\"><img src=\"cid:photo1@host\"><img src=\"cid:photo2@host\">\r\n{parts}--x--\r\n"
        );
        let page = document(raw.as_bytes()).expect("a document");
        assert!(!page.contains("cid:"), "a picture was left out");
        for photo in &photos {
            assert!(page.contains(&format!("src=\"data:image/jpeg;base64,{photo}\"")));
        }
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
        for label in ["utf-16", "UTF-16LE", "utf-16be", "unicode", "utf-32"] {
            let page = attachment_page(
                "a.html",
                format!("<meta charset=\"{label}\"><p>Caf\u{e9}</p>").as_bytes(),
            );
            assert!(page.contains("<p>Caf\u{e9}</p>"), "{label}: {page}");
        }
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
        for name in ["logo.svg", "logo.SVG. ", "logo.svg\u{A0}"] {
            let page = attachment_page(name, svg);
            assert_eq!(
                page,
                format!(
                    "<img src=\"data:image/svg+xml;base64,{}\">",
                    base64::Engine::encode(&super::STANDARD, svg)
                )
            );
        }
    }

    #[test]
    fn a_saved_web_archive_paints_its_inline_images() {
        let raw = b"From: <Saved by Blink>\r\nSubject: Statement\r\nMIME-Version: 1.0\r\nContent-Type: multipart/related; type=\"text/html\"; boundary=x\r\n\r\n--x\r\nContent-Type: text/html\r\nContent-Location: https://bank.example/statement\r\n\r\n<p><img src=\"cid:logo@host\"><img src=\"https://bank.example/seal.png\"><a href=\"https://bank.example/statement\">Here</a></p>\r\n--x\r\nContent-Type: image/png\r\nContent-ID: <logo@host>\r\nContent-Transfer-Encoding: base64\r\n\r\naGk=\r\n--x\r\nContent-Type: image/gif\r\nContent-Location: https://bank.example/seal.png\r\nContent-Transfer-Encoding: base64\r\n\r\nR0lGODlh\r\n--x--\r\n";
        for name in [
            "statement.mht",
            "Statement.MHTML",
            "statement.mht\t",
            "statement\u{202E}thm.mht",
        ] {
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
