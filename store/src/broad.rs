// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use crate::host::{is_public_suffix, registrable};
use crate::links::is_click_tracker;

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

pub const SHARED_HOSTS: &[&str] = &[
    "docs.google.com",
    "drive.google.com",
    "sites.google.com",
    "forms.gle",
    "storage.googleapis.com",
    "firebasestorage.googleapis.com",
    "objectstorage.*.oraclecloud.com",
    "customer-oci.com",
    "forms.office.com",
    "onedrive.live.com",
    "1drv.ms",
    "sharepoint.com",
    "s3.amazonaws.com",
    "dropbox.com",
    "dl.dropboxusercontent.com",
    "box.com",
    "wetransfer.com",
    "we.tl",
    "canva.com",
    "notion.site",
    "ipfs.io",
    "raw.githubusercontent.com",
    "gist.github.com",
    "bit.ly",
    "t.co",
    "tinyurl.com",
    "ow.ly",
    "is.gd",
    "buff.ly",
    "rebrand.ly",
    "lnkd.in",
    "cutt.ly",
    "shorturl.at",
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Broad {
    PublicSuffix,
    FreeMail,
    SharedHost,
    SharedPart,
    Forwarder,
}

impl Broad {
    pub fn reason(self) -> &'static str {
        match self {
            Broad::PublicSuffix => "That would trust everyone at a public suffix.",
            Broad::FreeMail => {
                "That would trust everyone with a free mail account; add the address instead."
            }
            Broad::SharedHost => "Anyone can publish there, so it can't be approved.",
            Broad::SharedPart => {
                "Anyone can publish on part of this site; add the part you mean instead."
            }
            Broad::Forwarder => {
                "It forwards to other sites, so approving it would approve them all."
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
    if is_shared_host(host) {
        Some(Broad::SharedHost)
    } else if is_click_tracker(host) {
        Some(Broad::Forwarder)
    } else if is_public_suffix(host) {
        Some(Broad::PublicSuffix)
    } else if SHARED_HOSTS.iter().any(|shared| covers(host, shared)) {
        Some(Broad::SharedPart)
    } else {
        None
    }
}

pub fn approvable_site(host: &str) -> Result<String, Broad> {
    if let Some(broad) = too_broad_site(host) {
        return Err(broad);
    }
    let host = host.trim_end_matches('.').to_lowercase();
    let site = registrable(&host).unwrap_or_else(|| host.clone());
    match too_broad_site(&site) {
        None => Ok(site),
        Some(Broad::SharedPart) => Ok(host),
        Some(broad) => Err(broad),
    }
}

pub fn is_shared_host(host: &str) -> bool {
    listed(SHARED_HOSTS, host)
}

pub(crate) fn listed(table: &[&str], host: &str) -> bool {
    table.iter().any(|entry| covers(entry, host))
}

fn covers(outer: &str, inner: &str) -> bool {
    let outer = outer.trim_end_matches('.').to_lowercase();
    let inner = inner.trim_end_matches('.').to_lowercase();
    let outer: Vec<&str> = outer.rsplit('.').collect();
    let inner: Vec<&str> = inner.rsplit('.').collect();
    outer.len() <= inner.len()
        && outer
            .iter()
            .zip(&inner)
            .all(|(a, b)| a == b || *a == "*" || *b == "*")
}

pub fn site_matches(entry: &str, host: &str) -> bool {
    let entry = entry.trim_end_matches('.').to_lowercase();
    let host = host.trim_end_matches('.').to_lowercase();
    host == entry || host.ends_with(&format!(".{entry}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_site_with_a_shared_host_under_it_is_too_broad() {
        assert_eq!(too_broad_site("amazonaws.com"), Some(Broad::SharedPart));
        assert_eq!(too_broad_site("AmazonAWS.com."), Some(Broad::SharedPart));
        assert_eq!(too_broad_site("google.com"), Some(Broad::SharedPart));
        assert_eq!(too_broad_site("github.com"), Some(Broad::SharedPart));
        assert_eq!(too_broad_site("s3.amazonaws.com"), Some(Broad::SharedHost));
        assert_eq!(
            too_broad_site("bucket.s3.amazonaws.com"),
            Some(Broad::SharedHost)
        );
        assert_eq!(too_broad_site("docs.google.com"), Some(Broad::SharedHost));
        assert_eq!(too_broad_site("example.com"), None);
        assert_eq!(too_broad_site("www.google.com"), None);
        assert_eq!(too_broad_site("notamazonaws.com"), None);
    }

    #[test]
    fn an_approvable_site_is_the_domain_or_the_host_when_part_of_the_domain_is_shared() {
        assert_eq!(
            approvable_site("mail.example.com"),
            Ok("example.com".into())
        );
        assert_eq!(
            approvable_site("www.google.com"),
            Ok("www.google.com".into())
        );
        assert_eq!(
            approvable_site("Maps.Google.com."),
            Ok("maps.google.com".into())
        );
        assert_eq!(approvable_site("google.com"), Err(Broad::SharedPart));
        assert_eq!(approvable_site("sites.google.com"), Err(Broad::SharedHost));
        assert_eq!(
            approvable_site("bucket.s3.amazonaws.com"),
            Err(Broad::SharedHost)
        );
        assert_eq!(approvable_site("co.uk"), Err(Broad::PublicSuffix));
    }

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

    #[test]
    fn a_host_where_anyone_can_publish_is_shared() {
        for host in [
            "docs.google.com",
            "drive.google.com",
            "forms.office.com",
            "s3.amazonaws.com",
            "bit.ly",
            "t.co",
            "tinyurl.com",
            "dl.dropboxusercontent.com",
        ] {
            assert!(is_shared_host(host), "{host}");
            assert_eq!(too_broad_site(host), Some(Broad::SharedHost), "{host}");
        }
        assert!(is_shared_host("Docs.Google.com"));
        assert!(is_shared_host("bucket.s3.amazonaws.com"));
        assert!(is_shared_host("docs.google.com."));
        assert!(!is_shared_host("www.google.com"));
        assert!(!is_shared_host("example.com"));
    }

    #[test]
    fn a_star_label_in_a_shared_host_matches_any_one_label() {
        assert!(is_shared_host("objectstorage.us-ashburn-1.oraclecloud.com"));
        assert!(is_shared_host(
            "ObjectStorage.eu-frankfurt-1.OracleCloud.com."
        ));
        assert!(is_shared_host(
            "ns.objectstorage.us-ashburn-1.oci.customer-oci.com"
        ));
        assert!(!is_shared_host("objectstorage.oraclecloud.com"));
        assert!(!is_shared_host("console.us-ashburn-1.oraclecloud.com"));
        assert_eq!(too_broad_site("oraclecloud.com"), Some(Broad::SharedPart));
        assert_eq!(
            too_broad_site("us-ashburn-1.oraclecloud.com"),
            Some(Broad::SharedPart)
        );
        assert_eq!(
            approvable_site("console.us-ashburn-1.oraclecloud.com"),
            Ok("console.us-ashburn-1.oraclecloud.com".into())
        );
        assert_eq!(
            approvable_site("objectstorage.us-ashburn-1.oraclecloud.com"),
            Err(Broad::SharedHost)
        );
    }

    #[test]
    fn a_shared_host_that_is_also_a_public_suffix_is_refused_as_shared() {
        assert_eq!(too_broad_site("s3.amazonaws.com"), Some(Broad::SharedHost));
    }

    #[test]
    fn a_click_tracker_is_refused_as_a_forwarder() {
        assert_eq!(too_broad_site("sendgrid.net"), Some(Broad::Forwarder));
        assert_eq!(too_broad_site("links.iterable.com"), Some(Broad::Forwarder));
        assert_eq!(
            Broad::Forwarder.reason(),
            "It forwards to other sites, so approving it would approve them all."
        );
    }

    #[test]
    fn an_entry_matches_itself_and_its_subdomains() {
        assert!(site_matches("example.com", "example.com"));
        assert!(site_matches("example.com", "www.Example.com"));
        assert!(!site_matches("example.com", "badexample.com"));
        assert!(!site_matches("www.example.com", "example.com"));
    }
}
