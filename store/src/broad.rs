// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use crate::host::is_public_suffix;

pub const FREE_MAIL: &[&str] = &[
    "gmail.com",
    "googlemail.com",
    "outlook.com",
    "hotmail.com",
    "live.com",
    "msn.com",
    "yahoo.com",
    "ymail.com",
    "aol.com",
    "icloud.com",
    "me.com",
    "mac.com",
    "proton.me",
    "protonmail.com",
    "pm.me",
    "gmx.com",
    "gmx.net",
    "gmx.de",
    "web.de",
    "mail.com",
    "zoho.com",
    "yandex.com",
    "yandex.ru",
    "fastmail.com",
    "hey.com",
    "tutanota.com",
    "tuta.io",
    "qq.com",
    "163.com",
    "126.com",
    "att.net",
    "comcast.net",
    "verizon.net",
    "sbcglobal.net",
    "bellsouth.net",
    "cox.net",
    "charter.net",
    "earthlink.net",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Broad {
    PublicSuffix,
    FreeMail,
}

impl Broad {
    pub fn reason(self) -> &'static str {
        match self {
            Broad::PublicSuffix => "That would trust everyone at a public suffix.",
            Broad::FreeMail => {
                "That would trust everyone with a free mail account; add the address instead."
            }
        }
    }
}

pub fn too_broad_sender(entry: &str) -> Option<Broad> {
    if entry.contains('@') {
        None
    } else if is_public_suffix(entry) {
        Some(Broad::PublicSuffix)
    } else if FREE_MAIL.contains(&entry.to_lowercase().as_str()) {
        Some(Broad::FreeMail)
    } else {
        None
    }
}

pub fn too_broad_site(host: &str) -> Option<Broad> {
    is_public_suffix(host).then_some(Broad::PublicSuffix)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_domain_entry_covering_many_unrelated_senders_is_too_broad() {
        assert_eq!(too_broad_sender("com"), Some(Broad::PublicSuffix));
        assert_eq!(too_broad_sender("co.uk"), Some(Broad::PublicSuffix));
        assert_eq!(too_broad_sender("github.io"), Some(Broad::PublicSuffix));
        assert_eq!(too_broad_sender("gmail.com"), Some(Broad::FreeMail));
    }

    #[test]
    fn a_consumer_mailbox_at_an_internet_provider_is_free_mail() {
        for provider in [
            "att.net",
            "comcast.net",
            "verizon.net",
            "sbcglobal.net",
            "bellsouth.net",
            "cox.net",
            "charter.net",
            "earthlink.net",
        ] {
            assert_eq!(
                too_broad_sender(provider),
                Some(Broad::FreeMail),
                "{provider}"
            );
        }
    }

    #[test]
    fn an_address_or_an_ordinary_domain_is_not_too_broad_as_a_sender() {
        assert_eq!(too_broad_sender("ana@gmail.com"), None);
        assert_eq!(too_broad_sender("example.com"), None);
    }

    #[test]
    fn only_a_public_suffix_is_too_broad_as_a_site() {
        assert_eq!(too_broad_site("github.io"), Some(Broad::PublicSuffix));
        assert_eq!(too_broad_site("alice.github.io"), None);
        assert_eq!(too_broad_site("gmail.com"), None);
    }
}
