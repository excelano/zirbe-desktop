// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use unicode_security::MixedScript;

use crate::warnings::visible;

pub fn shown_host(host: &str) -> String {
    let (unicode, decoded) = idna::domain_to_unicode(host);
    if decoded.is_err() || !unicode.split('.').all(MixedScript::is_single_script) {
        return idna::domain_to_ascii(host).unwrap_or_else(|_| host.to_string());
    }
    unicode
}

pub fn shown_address(address: &str) -> String {
    visible(&match address.rsplit_once('@') {
        Some((local, domain)) => format!("{local}@{}", shown_host(domain)),
        None => shown_host(address),
    })
}

pub fn registrable(host: &str) -> Option<String> {
    let ascii = ascii_host(host)?;
    let domain = psl::domain(ascii.as_bytes())?;
    Some(String::from_utf8_lossy(domain.as_bytes()).into_owned())
}

pub fn address_domain(address: &str) -> String {
    let host = host_of(address);
    registrable(&host).unwrap_or(host)
}

pub(crate) fn host_of(address: &str) -> String {
    address
        .rsplit_once('@')
        .map_or(address, |(_, host)| host)
        .trim()
        .trim_end_matches('.')
        .to_lowercase()
}

pub fn is_public_suffix(host: &str) -> bool {
    let Some(ascii) = ascii_host(host) else {
        return false;
    };
    psl::suffix(ascii.as_bytes()).is_some_and(|suffix| suffix.as_bytes() == ascii.as_bytes())
}

fn ascii_host(host: &str) -> Option<String> {
    let ascii = idna::domain_to_ascii(host.trim_end_matches('.')).ok()?;
    (!ascii.is_empty()).then_some(ascii)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_address_s_domain_is_its_registrable_domain_or_else_its_host() {
        assert_eq!(address_domain("Ana@Mail.Example.COM"), "example.com");
        assert_eq!(address_domain("desk@xn--bcher-kva.de"), "xn--bcher-kva.de");
        assert_eq!(address_domain("root@localhost."), "localhost");
    }

    #[test]
    fn a_host_in_one_script_is_shown_readable() {
        assert_eq!(shown_host("xn--bcher-kva.de"), "bücher.de");
        assert_eq!(shown_host("example.com"), "example.com");
        assert_eq!(shown_host("xn--e1afmkfd.xn--p1ai"), "пример.рф");
    }

    #[test]
    fn a_host_that_mixes_scripts_is_shown_encoded() {
        assert_eq!(shown_host("xn--pple-43d.com"), "xn--pple-43d.com");
        assert_eq!(
            shown_address("billing@xn--pple-43d.com"),
            "billing@xn--pple-43d.com"
        );
        assert_eq!(shown_address("anna@xn--bcher-kva.de"), "anna@bücher.de");
    }

    #[test]
    fn the_registrable_domain_respects_private_suffixes() {
        assert_eq!(
            registrable("mail.example.co.uk").as_deref(),
            Some("example.co.uk")
        );
        assert_eq!(
            registrable("alice.github.io").as_deref(),
            Some("alice.github.io")
        );
        assert_eq!(registrable("github.io"), None);
        assert!(is_public_suffix("com"));
        assert!(is_public_suffix("github.io"));
        assert!(!is_public_suffix("example.com"));
    }

    #[test]
    fn a_look_alike_in_unicode_is_shown_encoded() {
        assert_eq!(shown_host("\u{0430}pple.com"), "xn--pple-43d.com");
        assert_eq!(
            shown_host("b\u{00fc}cher.\u{0430}pple.de"),
            "xn--bcher-kva.xn--pple-43d.de"
        );
        assert_eq!(shown_address("x@\u{0430}pple.com"), "x@xn--pple-43d.com");
    }

    #[test]
    fn an_address_shows_its_hidden_characters() {
        assert_eq!(
            shown_address("d\u{200B}esk@xn--bcher-kva.example"),
            "d<U+200B>esk@bücher.example"
        );
        assert_eq!(shown_address("news.example"), "news.example");
        assert_eq!(shown_address("xn--bcher-kva.de"), "bücher.de");
    }
}
