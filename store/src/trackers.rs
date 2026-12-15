// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::sync::OnceLock;

use base64::Engine;
use base64::engine::general_purpose::STANDARD_NO_PAD;
use md5::Md5;
use percent_encoding::percent_decode_str;
use sha2::{Digest, Sha256};
use url::{Position, Url};

use crate::broad::listed;

pub const SIZE_PROPERTIES: [&str; 4] = ["width", "height", "max-width", "max-height"];
pub const HIDDEN_DECLARATIONS: [(&str, &str); 3] = [
    ("display", "none"),
    ("visibility", "hidden"),
    ("opacity", "0"),
];

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tracker {
    Size,
    Hidden,
    Host,
    Recipient,
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Recipient {
    addresses: Vec<String>,
    lowercase: Vec<String>,
    as_written: Vec<String>,
}

impl Recipient {
    pub fn new<'a>(addresses: impl IntoIterator<Item = &'a str>) -> Recipient {
        let mut recipient = Recipient::default();
        for address in addresses {
            let address = address.trim().to_ascii_lowercase();
            if address.is_empty() {
                continue;
            }
            recipient.lowercase.push(percent_encoded(&address));
            recipient.lowercase.push(hex(&Md5::digest(&address)));
            recipient.lowercase.push(hex(&Sha256::digest(&address)));
            for prefix in 0..3 {
                let standard = base64_inner(&address, prefix);
                recipient
                    .as_written
                    .push(standard.replace('+', "-").replace('/', "_"));
                recipient.as_written.push(standard);
            }
            recipient.addresses.push(address.clone());
            recipient.lowercase.push(address);
        }
        recipient.lowercase.sort();
        recipient.lowercase.dedup();
        recipient.as_written.sort();
        recipient.as_written.dedup();
        recipient
    }

    pub fn is(&self, address: &str) -> bool {
        let address = address.trim().to_ascii_lowercase();
        self.addresses.contains(&address)
    }

    pub fn named_in(&self, url: &str) -> bool {
        Url::parse(url.trim()).is_ok_and(|url| web(&url) && self.names(&url))
    }

    fn names(&self, url: &Url) -> bool {
        let after_host = &url[Position::BeforePath..];
        let decoded = percent_decode_str(after_host).decode_utf8_lossy();
        [after_host, &decoded].into_iter().any(|text| {
            let lowercase = text.to_ascii_lowercase();
            self.lowercase
                .iter()
                .any(|needle| lowercase.contains(needle.as_str()))
                || self
                    .as_written
                    .iter()
                    .any(|needle| text.contains(needle.as_str()))
        })
    }
}

fn percent_encoded(address: &str) -> String {
    address
        .bytes()
        .map(|byte| match byte {
            b'a'..=b'z' | b'0'..=b'9' | b'-' | b'.' | b'_' | b'~' => (byte as char).to_string(),
            _ => format!("%{byte:02x}"),
        })
        .collect()
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn base64_inner(address: &str, prefix: usize) -> String {
    let mut bytes = vec![0; prefix];
    bytes.extend_from_slice(address.as_bytes());
    let encoded = STANDARD_NO_PAD.encode(&bytes);
    let first = (prefix * 8).div_ceil(6);
    let last = bytes.len() * 8 / 6;
    encoded[first..last].to_string()
}

pub fn declared(
    width: Option<&str>,
    height: Option<&str>,
    style: Option<&str>,
    hidden: bool,
) -> Option<Tracker> {
    let declarations = declarations(style);
    let tiny = [width, height].into_iter().flatten().any(at_most_one_pixel)
        || declarations.iter().any(|(property, value)| {
            SIZE_PROPERTIES.contains(&property.as_str()) && at_most_one_pixel(value)
        });
    if tiny {
        return Some(Tracker::Size);
    }
    (hidden || invisible(&declarations)).then_some(Tracker::Hidden)
}

pub fn hides(style: Option<&str>, hidden: bool) -> bool {
    let declarations = declarations(style);
    hidden
        || invisible(&declarations)
        || declarations
            .iter()
            .any(|(property, value)| property == "font-size" && zero_length(value))
}

fn declarations(style: Option<&str>) -> Vec<(String, String)> {
    style
        .unwrap_or_default()
        .split(';')
        .filter_map(|declaration| declaration.split_once(':'))
        .map(|(property, value)| {
            let value = value.to_ascii_lowercase();
            let value = value.trim();
            let value = value
                .strip_suffix("important")
                .and_then(|rest| rest.trim_end().strip_suffix('!'))
                .unwrap_or(value)
                .trim();
            (property.trim().to_ascii_lowercase(), value.to_string())
        })
        .collect()
}

fn invisible(declarations: &[(String, String)]) -> bool {
    declarations.iter().any(|(property, value)| {
        HIDDEN_DECLARATIONS
            .iter()
            .any(|(hidden, shown_as)| property == hidden && same_value(value, shown_as))
    })
}

fn zero_length(value: &str) -> bool {
    value
        .trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '%')
        .trim()
        .parse::<f32>()
        .is_ok_and(|length| length == 0.0)
}

fn same_value(value: &str, expected: &str) -> bool {
    let number = |text: &str| {
        text.strip_suffix('%')
            .unwrap_or(text)
            .trim()
            .parse::<f32>()
            .ok()
    };
    match (number(value), number(expected)) {
        (Some(value), Some(expected)) => value == expected,
        _ => value == expected,
    }
}

fn at_most_one_pixel(length: &str) -> bool {
    let length = length.trim().to_ascii_lowercase();
    let number = length.strip_suffix("px").unwrap_or(&length).trim();
    number.parse::<f32>().is_ok_and(|pixels| pixels <= 1.0)
}

pub fn by_url(url: &str, recipient: &Recipient) -> Option<Tracker> {
    let parsed = Url::parse(url.trim()).ok()?;
    if !web(&parsed) {
        return None;
    }
    if parsed.host_str().is_some_and(is_tracker_host) {
        return Some(Tracker::Host);
    }
    recipient.names(&parsed).then_some(Tracker::Recipient)
}

fn web(url: &Url) -> bool {
    matches!(url.scheme(), "https" | "http")
}

pub fn is_tracker_host(host: &str) -> bool {
    listed(tracker_hosts(), host)
}

pub fn tracker_hosts() -> &'static [&'static str] {
    static HOSTS: OnceLock<Vec<&'static str>> = OnceLock::new();
    HOSTS.get_or_init(|| {
        include_str!("../data/trackers.txt")
            .lines()
            .map(|line| line.split('#').next().unwrap_or_default().trim())
            .filter(|line| !line.is_empty())
            .collect()
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
    use md5::Md5;
    use sha2::{Digest, Sha256};

    const ADDRESS: &str = "someone@example.com";

    fn recipient() -> Recipient {
        Recipient::new([ADDRESS])
    }

    #[test]
    fn an_image_one_pixel_in_either_dimension_is_a_tracker_by_size() {
        assert_eq!(
            declared(Some("1"), Some("1"), None, false),
            Some(Tracker::Size)
        );
        assert_eq!(
            declared(Some("600"), Some("1"), None, false),
            Some(Tracker::Size)
        );
        assert_eq!(
            declared(Some("0px"), None, None, false),
            Some(Tracker::Size)
        );
        assert_eq!(
            declared(None, None, Some("width: 1px; height:1px"), false),
            Some(Tracker::Size)
        );
        assert_eq!(
            declared(None, None, Some("MAX-HEIGHT: 0 !important"), false),
            Some(Tracker::Size)
        );
        assert_eq!(
            declared(None, None, Some("height: 1px ! important"), false),
            Some(Tracker::Size)
        );
        assert_eq!(
            declared(None, None, Some("display:none !  IMPORTANT"), false),
            Some(Tracker::Hidden)
        );
    }

    #[test]
    fn an_image_larger_than_one_pixel_is_not_a_tracker_by_size() {
        assert_eq!(declared(Some("600"), Some("2"), None, false), None);
        assert_eq!(declared(Some("100%"), Some("auto"), None, false), None);
        assert_eq!(
            declared(None, None, Some("width: 10px; line-height: 1px"), false),
            None
        );
        assert_eq!(declared(None, None, None, false), None);
    }

    #[test]
    fn a_hidden_image_is_a_tracker() {
        assert_eq!(
            declared(None, None, Some("opacity:0"), false),
            Some(Tracker::Hidden)
        );
        assert_eq!(
            declared(None, None, Some("display: NONE"), false),
            Some(Tracker::Hidden)
        );
        assert_eq!(
            declared(None, None, Some("visibility:hidden"), false),
            Some(Tracker::Hidden)
        );
        assert_eq!(declared(None, None, None, true), Some(Tracker::Hidden));
        assert_eq!(declared(None, None, Some("opacity: 0.5"), false), None);
    }

    #[test]
    fn an_image_from_a_listed_host_or_beneath_it_is_a_tracker() {
        assert!(tracker_hosts().contains(&"list-manage.com"));
        assert_eq!(
            by_url(
                "https://mcusercontent.list-manage.com/open.gif",
                &recipient()
            ),
            Some(Tracker::Host)
        );
        assert!(is_tracker_host("List-Manage.com."));
        assert!(!is_tracker_host("notlist-manage.com"));
        assert_eq!(by_url("https://example.com/logo.png", &recipient()), None);
    }

    #[test]
    fn only_web_addresses_are_judged_by_url() {
        assert_eq!(by_url("cid:open@list-manage.com", &recipient()), None);
        assert_eq!(by_url("not a url", &recipient()), None);
        assert_eq!(by_url("ftp://list-manage.com/open.gif", &recipient()), None);
    }

    #[test]
    fn an_image_naming_the_recipient_plainly_or_percent_encoded_is_a_tracker() {
        let r = recipient();
        assert_eq!(
            by_url("https://example.com/o?e=Someone@Example.com", &r),
            Some(Tracker::Recipient)
        );
        assert_eq!(
            by_url("https://example.com/o?e=someone%40example.com", &r),
            Some(Tracker::Recipient)
        );
        assert_eq!(
            by_url("https://example.com/o#SOMEONE%40EXAMPLE.COM", &r),
            Some(Tracker::Recipient)
        );
    }

    #[test]
    fn an_image_naming_the_recipient_partly_percent_encoded_is_a_tracker() {
        let r = Recipient::new(["someone+news@example.com"]);
        assert_eq!(
            by_url("https://example.com/o?e=someone+news%40example.com", &r),
            Some(Tracker::Recipient)
        );
    }

    #[test]
    fn an_image_naming_the_recipient_in_percent_encoded_base64_is_a_tracker() {
        let address = "some~one@example.com";
        let r = Recipient::new([address]);
        let encoded = STANDARD.encode(format!("x{address}"));
        assert!(encoded.contains('+'));
        let escaped = encoded
            .replace('+', "%2B")
            .replace('/', "%2F")
            .replace('=', "%3D");
        let url = format!("https://example.com/t?d={escaped}");
        assert_eq!(by_url(&url, &r), Some(Tracker::Recipient), "{url}");
    }

    #[test]
    fn an_image_naming_the_recipient_in_base64_at_any_alignment_is_a_tracker() {
        let r = recipient();
        for prefix in ["", "u", "id"] {
            let bytes = format!("{prefix}{ADDRESS}|campaign=42");
            for engine in [STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD] {
                let encoded = engine.encode(&bytes);
                let url = format!("https://example.com/t/{encoded}.gif");
                assert_eq!(by_url(&url, &r), Some(Tracker::Recipient), "{url}");
            }
            for engine in [STANDARD, URL_SAFE_NO_PAD] {
                let encoded = engine.encode(format!("{prefix}{ADDRESS}"));
                let url = format!("https://example.com/t?d={encoded}");
                assert_eq!(by_url(&url, &r), Some(Tracker::Recipient), "{url}");
            }
        }
    }

    #[test]
    fn an_image_naming_the_recipient_by_digest_is_a_tracker() {
        let r = recipient();
        let md5: String = Md5::digest(ADDRESS)
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        let sha: String = Sha256::digest(ADDRESS)
            .iter()
            .map(|b| format!("{b:02X}"))
            .collect();
        assert_eq!(
            by_url(&format!("https://example.com/md5/{md5}"), &r),
            Some(Tracker::Recipient)
        );
        assert_eq!(
            by_url(&format!("https://example.com/{sha}"), &r),
            Some(Tracker::Recipient)
        );
    }

    #[test]
    fn the_recipient_is_looked_for_only_after_the_host() {
        let r = Recipient::new(["someone@example.com", "someone.example.com"]);
        assert_eq!(
            by_url("https://someone.example.com/x.png", &recipient()),
            None
        );
        assert_eq!(by_url("https://someone.example.com/x.png", &r), None);
        assert!(!recipient().named_in("https://example.com/hello.png"));
        assert!(!Recipient::new([" ", ""]).named_in("https://example.com/"));
    }

    #[test]
    fn only_web_addresses_can_name_the_recipient() {
        assert!(recipient().named_in("https://example.com/o?e=someone@example.com"));
        assert!(!recipient().named_in("ftp://example.com/o?e=someone@example.com"));
        assert!(!recipient().named_in("mailto:someone@example.com"));
    }

    #[test]
    fn the_host_test_comes_before_the_recipient_test() {
        assert_eq!(
            by_url(
                "https://list-manage.com/o?e=someone@example.com",
                &recipient()
            ),
            Some(Tracker::Host)
        );
    }

    #[test]
    fn the_tracker_list_holds_only_bare_lowercase_hosts() {
        assert!(!tracker_hosts().is_empty());
        for host in tracker_hosts() {
            assert!(!host.is_empty() && !host.contains('#'), "{host:?}");
            assert!(!host.contains(char::is_whitespace), "{host:?}");
            assert_eq!(*host, host.to_lowercase());
            assert!(host.contains('.'), "{host:?}");
        }
    }
}
