// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::net::IpAddr;

use unicode_security::MixedScript;
use unicode_security::mixed_script::AugmentedScriptSet;

use crate::warnings::{invisible, is_format, visible, written_out};

pub fn shown_host(host: &str) -> String {
    if invisible(host) {
        return visible(&host.to_lowercase());
    }
    let (unicode, decoded) = idna::domain_to_unicode(host);
    if decoded.is_err() || !unicode.split('.').all(MixedScript::is_single_script) {
        return idna::domain_to_ascii(host).unwrap_or_else(|_| host.to_string());
    }
    unicode
}

pub fn shown_address(address: &str) -> String {
    match address.rsplit_once('@') {
        Some((local, domain)) => format!("{}@{}", shown_local(local), visible(&shown_host(domain))),
        None => visible(&shown_host(address)),
    }
}

fn shown_local(local: &str) -> String {
    if local.is_single_script() {
        return visible(local);
    }
    let main = main_scripts(local);
    written_out(local, |c| {
        is_format(c) || scripts_of(c).is_some_and(|scripts| !shared(scripts, main))
    })
}

fn main_scripts(text: &str) -> AugmentedScriptSet {
    let letters: Vec<AugmentedScriptSet> = text.chars().filter_map(scripts_of).collect();
    let mut ranked: Vec<(usize, AugmentedScriptSet)> = letters
        .iter()
        .map(|scripts| {
            let sharing = letters
                .iter()
                .filter(|other| shared(*scripts, **other))
                .count();
            (sharing, *scripts)
        })
        .collect();
    ranked.sort_by_key(|(sharing, _)| std::cmp::Reverse(*sharing));
    let mut main = AugmentedScriptSet::default();
    for (_, scripts) in ranked {
        let mut narrowed = main;
        narrowed.intersect_with(scripts);
        if !narrowed.is_empty() {
            main = narrowed;
        }
    }
    main
}

fn scripts_of(c: char) -> Option<AugmentedScriptSet> {
    Some(AugmentedScriptSet::for_char(c)).filter(|scripts| !scripts.is_all())
}

fn shared(mut scripts: AugmentedScriptSet, other: AugmentedScriptSet) -> bool {
    scripts.intersect_with(other);
    !scripts.is_empty()
}

pub fn registrable(host: &str) -> Option<String> {
    let bare = host.trim_end_matches('.');
    let bare = bare
        .strip_prefix('[')
        .and_then(|inner| inner.strip_suffix(']'))
        .unwrap_or(bare);
    if bare.parse::<IpAddr>().is_ok() {
        return None;
    }
    let ascii = ascii_host(host)?;
    let domain = psl::domain(ascii.as_bytes())?;
    Some(String::from_utf8_lossy(domain.as_bytes()).into_owned())
}

pub fn address_domain(address: &str) -> String {
    let host = host_of(address);
    registrable(&host).unwrap_or(host)
}

pub fn host_of(address: &str) -> String {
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
    let host = host.trim_end_matches('.');
    let ascii = if invisible(host) {
        host.to_lowercase()
    } else {
        idna::domain_to_ascii(host).ok()?
    };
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
    fn a_local_part_mixing_alphabets_writes_out_the_letters_outside_its_main_one() {
        assert_eq!(
            shown_address("j\u{043E}e@example.com"),
            "j<U+043E>e@example.com"
        );
        assert_eq!(
            shown_address("\u{0438}v\u{0430}\u{043D}@example.com"),
            "\u{0438}<U+0076>\u{0430}\u{043D}@example.com"
        );
        assert_eq!(
            shown_address("\u{0438}\u{0432}\u{0430}\u{043D}.2@example.com"),
            "\u{0438}\u{0432}\u{0430}\u{043D}.2@example.com"
        );
        assert_eq!(
            shown_address("joe.smith@example.com"),
            "joe.smith@example.com"
        );
        assert_eq!(
            shown_address("\u{5C71}\u{7530}\u{305F}\u{308D}\u{3046}jo@example.com"),
            "\u{5C71}\u{7530}\u{305F}\u{308D}\u{3046}<U+006A><U+006F>@example.com"
        );
        assert_eq!(
            shown_address("\u{5C71}\u{305F}\u{D55C}@example.com"),
            "\u{5C71}\u{305F}<U+D55C>@example.com"
        );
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
    fn an_address_made_of_numbers_has_no_registrable_domain() {
        for host in ["192.0.2.7", "192.0.2.7.", "[2001:db8::1]", "2001:db8::1"] {
            assert_eq!(registrable(host), None, "{host}");
        }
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

    #[test]
    fn a_hidden_character_in_a_domain_is_shown_and_kept() {
        for hidden in ['\u{00AD}', '\u{200B}', '\u{2060}', '\u{FEFF}', '\u{200E}'] {
            let host = format!("Pay{hidden}Pal.com");
            let written = format!("pay<U+{:04X}>pal.com", hidden as u32);
            assert_eq!(shown_address(&format!("x@{host}")), format!("x@{written}"));
            let judged = registrable(&host).unwrap();
            assert_ne!(judged, "paypal.com");
            assert_eq!(judged, host.to_lowercase());
            assert_eq!(
                address_domain(&format!("x@mail.{host}")),
                host.to_lowercase()
            );
        }
    }
}
