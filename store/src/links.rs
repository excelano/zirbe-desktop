// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use url::{Host, Url};

use crate::brands::Brand;
use crate::broad::{approvable_site, is_shared_host, listed, site_matches, too_broad_sender};
use crate::host::{registrable, shown_host};
use crate::warnings::{Folded, Targets, brand_names, visible};

pub const TRACKING_PARAMETERS: &[&str] = &[
    "fbclid",
    "gclid",
    "dclid",
    "gbraid",
    "wbraid",
    "msclkid",
    "yclid",
    "igshid",
    "mc_cid",
    "mc_eid",
    "_hsenc",
    "_hsmi",
    "mkt_tok",
    "oly_anon_id",
    "oly_enc_id",
    "vero_id",
];

pub const SAFE_LINKS: &str = "safelinks.protection.outlook.com";

pub const CLICK_TRACKERS: &[&str] = &[
    SAFE_LINKS,
    "sendgrid.net",
    "list-manage.com",
    "mailchi.mp",
    "mandrillapp.com",
    "mailgun.org",
    "hubspotlinks.com",
    "hs-email.click",
    "exacttarget.com",
    "mlsend.com",
    "klclick.com",
    "klclick1.com",
    "rs6.net",
    "cmail19.com",
    "cmail20.com",
    "createsend1.com",
    "sparkpostmail.com",
    "mjt.lu",
    "awstrack.me",
    "brevo.com",
    "sendibt3.com",
    "links.iterable.com",
    "customeriomail.com",
    "bnc.lt",
    "app.link",
];

pub const UNWRAPPED_LEVELS: usize = 5;

pub const WORDPRESS_FOLDERS: &[&str] = &["wp-admin", "wp-content", "wp-includes"];

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Sites {
    pub approved: Vec<String>,
    pub vouched: Option<String>,
}

impl Sites {
    pub fn approves(&self, host: &str) -> bool {
        if is_shared_host(host) || is_click_tracker(host) {
            return false;
        }
        self.approved.iter().any(|entry| site_matches(entry, host))
            || self.vouched.as_deref().is_some_and(|vouched| {
                let vouched = normalized(vouched);
                too_broad_sender(&vouched).is_none()
                    && !is_shared_host(&vouched)
                    && registrable(host) == Some(vouched)
            })
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LinkWarning {
    Numeric,
    Encoded { shown: String },
    WordPress,
    LookAlike { like: String },
    OutsideBrand { brand: String, tracking: bool },
    Unfollowed,
}

impl LinkWarning {
    pub fn text(&self, host: &str) -> String {
        let shown = shown_host(host);
        match self {
            LinkWarning::Numeric => {
                format!("This link goes to a numeric address, {shown}, not a named site.")
            }
            LinkWarning::Encoded { shown: reads } => format!(
                "The site's name is written with international letters: it reads {reads} but is {}. Letters that look alike are a common trick.",
                visible(host)
            ),
            LinkWarning::WordPress => "This link goes into a website's WordPress files, where a hacked site keeps a phishing page.".into(),
            LinkWarning::LookAlike { like } => {
                format!("{shown} looks like {}.", shown_host(like))
            }
            LinkWarning::OutsideBrand {
                brand,
                tracking: false,
            } => format!(
                "The sender calls itself {brand}, but this link leaves {brand}'s sites."
            ),
            LinkWarning::OutsideBrand {
                brand,
                tracking: true,
            } => format!(
                "The sender calls itself {brand}, but this link goes through {shown}, a click-tracking service, so where it ends up isn't known until it opens."
            ),
            LinkWarning::Unfollowed => "This link passes through more redirects than Zirbe follows, so where it ends up isn't known.".into(),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Link {
    pub address: String,
    pub host: String,
    pub written: Option<String>,
    pub approved: bool,
    pub approve: Option<String>,
    pub warnings: Vec<LinkWarning>,
    pub tracking: bool,
    pub shared: bool,
    pub cleaned: Option<String>,
}

impl Link {
    pub fn opens_at_once(&self) -> bool {
        self.approved && self.warnings.is_empty()
    }
}

pub fn destination(href: &str, text: &str) -> Option<Url> {
    let (linked, shown) = resolved(href, text)?;
    Some(shown.unwrap_or(linked))
}

pub fn judge(
    href: &str,
    text: &str,
    sites: &Sites,
    claimed: Option<&str>,
    targets: &Targets,
) -> Option<Link> {
    let (linked, shown) = resolved(href, text)?;
    let written = shown.as_ref().and(linked.host_str()).map(normalized);
    let unfollowed = shown.is_none() && wrapper(&linked).is_some();
    let to = shown.unwrap_or(linked);
    let host = normalized(to.host_str()?);
    let numeric = matches!(to.host(), Some(Host::Ipv4(_) | Host::Ipv6(_)));
    let tracking = is_click_tracker(&host);
    let shared = is_shared_host(&host);
    let site = registrable(&host).unwrap_or_else(|| host.clone());
    let mut warnings = Vec::new();
    if numeric {
        warnings.push(LinkWarning::Numeric);
    }
    if host.split('.').any(|label| label.starts_with("xn--")) {
        let (reads, _) = idna::domain_to_unicode(&host);
        warnings.push(LinkWarning::Encoded {
            shown: visible(&reads),
        });
    }
    if to.path_segments().is_some_and(|mut segments| {
        segments.any(|segment| {
            WORDPRESS_FOLDERS
                .iter()
                .any(|folder| segment.eq_ignore_ascii_case(folder))
        })
    }) {
        warnings.push(LinkWarning::WordPress);
    }
    if !numeric && let Some(like) = targets.look_alike(&site) {
        warnings.push(LinkWarning::LookAlike {
            like: like.to_string(),
        });
    }
    if let Some(brand) = claimed.and_then(brand_named)
        && !brand.domains.iter().any(|own| site_matches(own, &host))
    {
        warnings.push(LinkWarning::OutsideBrand {
            brand: brand.names[0].to_string(),
            tracking,
        });
    }
    if unfollowed {
        warnings.push(LinkWarning::Unfollowed);
    }
    let approve = (!numeric && warnings.is_empty())
        .then(|| approvable_site(&host).ok())
        .flatten();
    let address = to.to_string();
    let cleaned = Some(String::from(untracked(&to))).filter(|cleaned| *cleaned != address);
    Some(Link {
        approved: !unfollowed && sites.approves(&host),
        address,
        host,
        written,
        approve,
        warnings,
        tracking,
        shared,
        cleaned,
    })
}

pub fn names_site(text: &str, host: &str) -> bool {
    shown_url(text)
        .and_then(|url| url.host_str().map(|named| same_site(named, host)))
        .unwrap_or(false)
}

pub fn is_click_tracker(host: &str) -> bool {
    listed(CLICK_TRACKERS, host)
}

pub fn brand_named(claimed: &str) -> Option<&'static Brand> {
    let claimed = Folded::new(claimed);
    brand_names()
        .iter()
        .find(|(_, _, name)| claimed.names(name))
        .map(|(brand, _, _)| *brand)
}

fn normalized(host: &str) -> String {
    host.trim_end_matches('.').to_lowercase()
}

fn resolved(href: &str, text: &str) -> Option<(Url, Option<Url>)> {
    let linked = unwrapped(Url::parse(href.trim()).ok()?);
    let host = linked.host_str()?;
    let shown = shown_url(text).filter(|shown| {
        shown
            .host_str()
            .is_some_and(|named| !same_site(named, host))
    });
    Some((linked, shown))
}

fn shown_url(text: &str) -> Option<Url> {
    let text = text
        .trim()
        .trim_start_matches('(')
        .trim_end_matches(['.', ',', ';', ':', ')']);
    if text.is_empty() || text.contains(char::is_whitespace) {
        return None;
    }
    let url = if text.contains("://") {
        Url::parse(text).ok()?
    } else {
        Url::parse(&format!("https://{text}")).ok()?
    };
    if !matches!(url.scheme(), "https" | "http")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return None;
    }
    let host = url.host_str()?.trim_end_matches('.');
    let (_, top) = host.rsplit_once('.')?;
    (top.len() >= 2 && top.chars().all(|letter| letter.is_ascii_alphabetic())
        || top.starts_with("xn--"))
    .then_some(url)
}

fn same_site(named: &str, host: &str) -> bool {
    let bare = |host: &str| {
        let host = host.trim_end_matches('.').to_ascii_lowercase();
        host.strip_prefix("www.")
            .map(str::to_string)
            .unwrap_or(host)
    };
    let (named, host) = (bare(named), bare(host));
    host == named || host.ends_with(&format!(".{named}"))
}

fn unwrapped(url: Url) -> Url {
    let mut url = url;
    for _ in 0..UNWRAPPED_LEVELS {
        match wrapped(&url) {
            Some(inner) => url = inner,
            None => break,
        }
    }
    url
}

fn wrapped(url: &Url) -> Option<Url> {
    let inner = match wrapper(url)? {
        Wrapper::SafeLink => parameter(url, "url"),
        Wrapper::Google => parameter(url, "q").or_else(|| parameter(url, "url")),
    };
    inner
        .and_then(|inner| Url::parse(&inner).ok())
        .filter(|inner| matches!(inner.scheme(), "https" | "http"))
        .filter(|inner| inner.host_str().is_some_and(|host| !host.is_empty()))
}

enum Wrapper {
    SafeLink,
    Google,
}

fn wrapper(url: &Url) -> Option<Wrapper> {
    let host = normalized(url.host_str()?);
    if listed(&[SAFE_LINKS], &host) {
        Some(Wrapper::SafeLink)
    } else if url
        .path()
        .trim_end_matches('/')
        .eq_ignore_ascii_case("/url")
        && registrable(&host).is_some_and(|domain| domain.split('.').next() == Some("google"))
    {
        Some(Wrapper::Google)
    } else {
        None
    }
}

fn untracked(url: &Url) -> Url {
    let kept: Vec<(String, String)> = url
        .query_pairs()
        .filter(|(name, _)| {
            let name = name.to_ascii_lowercase();
            !name.starts_with("utm_") && !TRACKING_PARAMETERS.contains(&name.as_str())
        })
        .map(|(name, value)| (name.into_owned(), value.into_owned()))
        .collect();
    let mut cleaned = url.clone();
    if kept.is_empty() {
        cleaned.set_query(None);
    } else {
        cleaned.query_pairs_mut().clear().extend_pairs(&kept);
    }
    cleaned
}

fn parameter(url: &Url, name: &str) -> Option<String> {
    url.query_pairs()
        .find(|(key, _)| key == name)
        .map(|(_, value)| value.into_owned())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::broad::SHARED_HOSTS;
    use crate::warnings::Targets;

    fn sites(approved: &[&str], vouched: Option<&str>) -> Sites {
        Sites {
            approved: approved.iter().map(|s| s.to_string()).collect(),
            vouched: vouched.map(str::to_string),
        }
    }

    fn plain(href: &str, text: &str) -> Link {
        judge(href, text, &Sites::default(), None, &Targets::default()).expect("a link")
    }

    #[test]
    fn approving_a_numeric_address_covers_that_address_only() {
        let approved = sites(&["192.0.2.7"], None);
        let link =
            |href: &str| judge(href, "", &approved, None, &Targets::default()).expect("a link");
        let followed = link("http://192.0.2.7/x");
        assert!(followed.approved);
        assert_eq!(followed.host, "192.0.2.7");
        assert!(!link("http://192.0.3.7/x").approved);
        let hex = link("http://0xC0000207/");
        assert_eq!(hex.host, "192.0.2.7");
        assert!(hex.approved);
    }

    #[test]
    fn a_link_whose_text_is_an_address_elsewhere_opens_the_address_shown() {
        let to = destination("https://evil.example/x", "www.paypal.com").unwrap();
        assert_eq!(to.as_str(), "https://www.paypal.com/");
        let same = destination("https://www.paypal.com/signin?x=1", "paypal.com").unwrap();
        assert_eq!(same.as_str(), "https://www.paypal.com/signin?x=1");
        let link = judge(
            "https://evil.example/x",
            "www.paypal.com",
            &Sites::default(),
            None,
            &Targets::default(),
        )
        .unwrap();
        assert_eq!(link.written.as_deref(), Some("evil.example"));
        assert_eq!(link.host, "www.paypal.com");
    }

    #[test]
    fn link_text_naming_its_own_site_or_no_site_keeps_the_link() {
        let full = destination("https://login.example.net/", "https://www.mybank.com/login");
        assert_eq!(
            full.as_ref().map(Url::as_str),
            Some("https://www.mybank.com/login")
        );
        let sub = plain("https://click.mybank.com/x", "mybank.com.");
        assert_eq!(sub.written, None);
        assert_eq!(sub.host, "click.mybank.com");
        assert_eq!(plain("https://example.com/", "here.").written, None);
        assert_eq!(
            plain("https://example.com/", "Read the story").written,
            None
        );
    }

    #[test]
    fn text_names_a_site_when_it_is_an_address_on_it() {
        assert!(names_site("www.evil.example", "evil.example"));
        assert!(names_site("evil.example", "www.evil.example"));
        assert!(names_site("https://evil.example/a", "login.evil.example"));
        assert!(!names_site("login.evil.example", "evil.example"));
        assert!(!names_site("Click here", "evil.example"));
        assert!(!names_site("paypal.com@evil.example", "evil.example"));
    }

    #[test]
    fn link_text_with_another_scheme_is_not_opened() {
        let link = plain(
            "https://example.com/",
            "javascript://evil.example/%0Aalert(1)",
        );
        assert_eq!(link.written, None);
        assert_eq!(link.address, "https://example.com/");
    }

    #[test]
    fn a_link_without_a_host_is_not_judged() {
        assert!(destination("javascript:alert(1)", "").is_none());
        assert!(destination("not a link", "").is_none());
        assert!(
            judge(
                "mailto:a@example.com",
                "",
                &Sites::default(),
                None,
                &Targets::default()
            )
            .is_none()
        );
    }

    #[test]
    fn a_wrapped_link_is_judged_where_it_leads() {
        let href = "https://nam02.safelinks.protection.outlook.com/?url=https%3A%2F%2Fwww.example.org%2Fa&data=x";
        let link = judge(
            href,
            "Read more",
            &sites(&["example.org"], None),
            None,
            &Targets::default(),
        )
        .unwrap();
        assert!(link.approved);
        assert_eq!(link.address, "https://www.example.org/a");
        let google = plain(
            "https://www.google.com/url?q=https://xn--pple-43d.com/login",
            "Sign in",
        );
        assert_eq!(google.host, "xn--pple-43d.com");
        assert!(matches!(google.warnings[..], [LinkWarning::Encoded { .. }]));
    }

    #[test]
    fn a_known_senders_own_domain_approves_its_links_but_shared_hosts_never() {
        let vouched = sites(&[], Some("amazon.com"));
        assert!(vouched.approves("www.amazon.com"));
        assert!(!vouched.approves("amazon.com.evil.example"));
        assert!(!sites(&["docs.google.com"], None).approves("docs.google.com"));
        assert!(!sites(&[], Some("google.com")).approves("docs.google.com"));
        assert!(sites(&["example.org"], None).approves("Www.Example.org"));
        assert!(!sites(&["example.org"], None).approves("badexample.org"));
        assert!(!Sites::default().approves("example.org"));
    }

    #[test]
    fn each_link_warning_fires_on_its_case() {
        let targets = Targets::new(["paypal.com".to_string()]);
        let none = Sites::default();
        let w = |href: &str, claimed: Option<&str>| {
            judge(href, "", &none, claimed, &targets).unwrap().warnings
        };
        assert_eq!(w("http://192.0.2.7/login", None), [LinkWarning::Numeric]);
        assert!(matches!(
            w("https://xn--pypal-4ve.com/", None)[..],
            [LinkWarning::Encoded { .. }, ..]
        ));
        assert_eq!(
            w("https://shop.example/wp-content/uploads/a.html", None),
            [LinkWarning::WordPress]
        );
        assert_eq!(
            w("https://shop.example/blog/WP-Admin/x", None),
            [LinkWarning::WordPress]
        );
        assert!(w("https://shop.example/wp-contented/a", None).is_empty());
        assert_eq!(
            w("https://paypa1.com/", None),
            [LinkWarning::LookAlike {
                like: "paypal.com".into()
            }]
        );
        assert!(w("https://www.paypal.com/", None).is_empty());
        assert!(w("https://docs.google.com/forms/d/x", None).is_empty());
        assert_eq!(
            w("https://evil.example/", Some("Microsoft 365")),
            [LinkWarning::OutsideBrand {
                brand: "Microsoft".into(),
                tracking: false
            }]
        );
        assert_eq!(
            w("https://evil.example/", Some("OneDrive Notice")),
            [LinkWarning::OutsideBrand {
                brand: "Microsoft".into(),
                tracking: false
            }]
        );
        assert!(w("https://login.microsoftonline.com/", Some("Microsoft 365")).is_empty());
        assert!(w("https://evil.example/", Some("Microsofty")).is_empty());
        assert_eq!(
            w(
                "https://u123.ct.sendgrid.net/ls/click?x",
                Some("Microsoft 365")
            ),
            [LinkWarning::OutsideBrand {
                brand: "Microsoft".into(),
                tracking: true
            }]
        );
        let tracked = judge(
            "https://u123.ct.sendgrid.net/ls/click?x",
            "",
            &none,
            None,
            &targets,
        )
        .unwrap();
        assert!(tracked.tracking && tracked.warnings.is_empty());
    }

    #[test]
    fn a_shared_host_is_a_fact_not_a_warning() {
        let listed = sites(&["docs.google.com"], None);
        let targets = Targets::default();
        let shared = judge(
            "https://docs.google.com/forms/d/x",
            "",
            &listed,
            None,
            &targets,
        )
        .unwrap();
        assert!(shared.shared);
        assert!(shared.warnings.is_empty());
        assert!(!shared.approved);
        assert_eq!(shared.approve, None);
        let own = judge("https://www.example.org/", "", &listed, None, &targets).unwrap();
        assert!(!own.shared);
    }

    #[test]
    fn approve_site_is_offered_only_for_a_clean_unshared_named_host() {
        let none = Sites::default();
        let t = Targets::default();
        let approve = |href: &str| judge(href, "", &none, None, &t).unwrap().approve;
        assert_eq!(
            approve("https://shop.alice.github.io/x").as_deref(),
            Some("alice.github.io")
        );
        assert_eq!(
            approve("https://www.example.org/").as_deref(),
            Some("example.org")
        );
        assert_eq!(approve("https://bit.ly/x"), None);
        assert_eq!(approve("http://192.0.2.7/"), None);
        assert_eq!(approve("https://xn--pple-43d.com/"), None);
        assert_eq!(approve("https://shop.example/wp-admin/"), None);
    }

    #[test]
    fn a_site_with_a_shared_part_offers_its_own_host() {
        let none = Sites::default();
        let t = Targets::default();
        let approve = |href: &str| judge(href, "", &none, None, &t).unwrap().approve;
        assert_eq!(
            approve("https://www.google.com/maps").as_deref(),
            Some("www.google.com")
        );
        assert_eq!(
            approve("https://Maps.Google.com/").as_deref(),
            Some("maps.google.com")
        );
        assert_eq!(approve("https://google.com/"), None);
        assert_eq!(approve("https://sites.google.com/view/x"), None);
        assert_eq!(approve("https://bucket.s3.amazonaws.com/a.png"), None);
    }

    #[test]
    fn a_vouched_domain_anyone_can_write_from_approves_nothing() {
        assert!(!sites(&[], Some("gmail.com")).approves("mail.gmail.com"));
        assert!(!sites(&[], Some("github.io")).approves("alice.github.io"));
        assert!(!sites(&[], Some("dropbox.com")).approves("www.dropbox.com"));
        assert!(!sites(&["dropbox.com"], Some("gmail.com")).approves("example.org"));
    }

    #[test]
    fn a_trailing_dot_does_not_hide_the_host() {
        let targets = Targets::default();
        let none = Sites::default();
        let shared = judge(
            "https://docs.google.com./forms/x",
            "",
            &none,
            None,
            &targets,
        )
        .unwrap();
        assert_eq!(shared.host, "docs.google.com");
        assert!(shared.shared);
        assert!(shared.warnings.is_empty());
        assert_eq!(shared.approve, None);
        let brand = judge(
            "https://login.microsoftonline.com./",
            "",
            &none,
            Some("Microsoft 365"),
            &targets,
        )
        .unwrap();
        assert!(brand.warnings.is_empty());
        let tracked = judge(
            "https://u1.ct.sendgrid.net./ls/click",
            "",
            &none,
            None,
            &targets,
        )
        .unwrap();
        assert!(tracked.tracking);
        assert!(sites(&["example.org"], None).approves("www.example.org."));
    }

    #[test]
    fn link_text_with_a_user_name_does_not_override_the_link() {
        for text in [
            "paypal.com@evil.example",
            "paypal.com%2F@evil.example",
            "paypal.com:443@evil.example",
            "https://paypal.com@evil.example/login",
        ] {
            let link = plain("https://shop.example/a", text);
            assert_eq!(link.written, None, "{text}");
            assert_eq!(link.host, "shop.example", "{text}");
        }
    }

    #[test]
    fn link_text_in_parentheses_names_its_host() {
        let link = plain("https://evil.example/x", "(paypal.com)");
        assert_eq!(link.host, "paypal.com");
        assert_eq!(link.written.as_deref(), Some("evil.example"));
    }

    fn nested(levels: usize, wrap: fn(&str) -> String) -> String {
        (0..levels).fold("https://evil.example/login".to_string(), |inner, _| {
            wrap(&inner)
        })
    }

    fn google(inner: &str) -> String {
        format!(
            "https://www.google.com/url?q={}",
            url::form_urlencoded::byte_serialize(inner.as_bytes()).collect::<String>()
        )
    }

    fn safelink(inner: &str) -> String {
        format!(
            "https://nam02.safelinks.protection.outlook.com/?url={}&data=x",
            url::form_urlencoded::byte_serialize(inner.as_bytes()).collect::<String>()
        )
    }

    #[test]
    fn a_link_still_wrapped_past_the_cap_is_never_approved() {
        let t = Targets::default();
        for (href, sites) in [
            (nested(6, google), sites(&["google.com"], None)),
            (nested(6, google), sites(&[], Some("google.com"))),
            (nested(6, safelink), sites(&["outlook.com"], None)),
        ] {
            let link = judge(&href, "", &sites, None, &t).unwrap();
            assert!(!link.approved, "{}", link.host);
            assert_eq!(link.approve, None);
            assert_eq!(link.warnings, [LinkWarning::Unfollowed]);
        }
        let followed = judge(
            &nested(5, google),
            "",
            &sites(&["google.com"], None),
            None,
            &t,
        )
        .unwrap();
        assert_eq!(followed.host, "evil.example");
        assert!(!followed.warnings.contains(&LinkWarning::Unfollowed));
        assert_eq!(
            LinkWarning::Unfollowed.text("www.google.com"),
            "This link passes through more redirects than Zirbe follows, so where it ends up isn't known."
        );
    }

    #[test]
    fn a_redirect_that_cannot_be_followed_is_never_the_site_it_goes_to() {
        let t = Targets::default();
        let outlook = sites(&["outlook.com"], None);
        let google = sites(&["google.com", "google.co.uk"], None);
        for (href, sites) in [
            (
                "https://nam02.safelinks.protection.outlook.com/?url=evil.example%2Flogin&data=x",
                &outlook,
            ),
            (
                "https://nam02.safelinks.protection.outlook.com/?url=%2F%2Fevil.example%2Flogin",
                &outlook,
            ),
            (
                "https://nam02.safelinks.protection.outlook.com/?data=x",
                &outlook,
            ),
            (
                "https://nam02.safelinks.protection.outlook.com/?url=javascript%3Aalert(1)",
                &outlook,
            ),
            ("https://www.google.co.uk/url?q=evil.example", &google),
            ("https://google.com/url?sa=t", &google),
        ] {
            let link = judge(href, "", sites, None, &t).unwrap();
            assert!(!link.approved, "{href}");
            assert_eq!(link.approve, None, "{href}");
            assert!(link.warnings.contains(&LinkWarning::Unfollowed), "{href}");
        }
    }

    #[test]
    fn google_redirects_on_any_google_domain_are_followed() {
        let t = Targets::default();
        let google = sites(&["google.com", "google.co.uk"], None);
        for href in [
            "https://google.com/url?q=https://evil.example/",
            "https://www.google.co.uk/url?q=https://evil.example/",
            "https://www.google.de/url?url=https://evil.example/",
            "https://www.google.com/url/?q=https://evil.example/",
            "https://www.google.com/URL?q=https://evil.example/",
        ] {
            let link = judge(href, "", &google, None, &t).unwrap();
            assert_eq!(link.host, "evil.example", "{href}");
            assert!(!link.approved, "{href}");
            assert_eq!(link.approve.as_deref(), Some("evil.example"), "{href}");
        }
        assert_eq!(
            plain("https://www.google.com/search?q=https://evil.example/", "").host,
            "www.google.com"
        );
        assert_eq!(
            plain("https://notgoogle.com/url?q=https://evil.example/", "").host,
            "notgoogle.com"
        );
    }

    #[test]
    fn a_link_opens_at_once_only_when_approved_and_unwarned() {
        let t = Targets::default();
        let approved = sites(&["example.org"], None);
        assert!(
            judge("https://www.example.org/a", "", &approved, None, &t)
                .unwrap()
                .opens_at_once()
        );
        let warned = judge(
            "https://www.example.org/wp-admin/x",
            "",
            &approved,
            None,
            &t,
        )
        .unwrap();
        assert!(warned.approved);
        assert!(!warned.opens_at_once());
        assert!(
            !judge("https://garden.example/a", "", &approved, None, &t)
                .unwrap()
                .opens_at_once()
        );
    }

    #[test]
    fn a_safe_link_host_is_a_forwarder() {
        assert!(is_click_tracker("nam02.safelinks.protection.outlook.com"));
        assert_eq!(
            crate::broad::too_broad_site("nam02.safelinks.protection.outlook.com"),
            Some(crate::broad::Broad::Forwarder)
        );
        assert!(
            !sites(&["nam02.safelinks.protection.outlook.com"], None)
                .approves("nam02.safelinks.protection.outlook.com")
        );
    }

    #[test]
    fn a_click_tracker_is_never_approved() {
        let t = Targets::default();
        assert!(!sites(&["sendgrid.net"], None).approves("u1.ct.sendgrid.net"));
        assert!(!sites(&["iterable.com"], None).approves("links.iterable.com"));
        assert!(!sites(&[], Some("sendgrid.net")).approves("u1.ct.sendgrid.net"));
        let tracked = judge(
            "https://links.iterable.com/a",
            "",
            &Sites::default(),
            None,
            &t,
        )
        .unwrap();
        assert_eq!(tracked.approve, None);
        assert_eq!(
            judge(
                "https://u1.ct.sendgrid.net/a",
                "",
                &Sites::default(),
                None,
                &t
            )
            .unwrap()
            .approve,
            None
        );
    }

    #[test]
    fn the_written_host_and_the_vouched_domain_are_read_without_a_dot_or_case() {
        let link = plain("https://Evil.Example./x", "www.paypal.com");
        assert_eq!(link.written.as_deref(), Some("evil.example"));
        assert!(sites(&[], Some("Amazon.com.")).approves("www.amazon.com"));
    }

    #[test]
    fn deeply_nested_redirects_stop_after_a_few_levels() {
        let mut href = "https://example.org/end".to_string();
        for _ in 0..50 {
            href = format!(
                "https://www.google.com/url?q={}",
                url::form_urlencoded::byte_serialize(href.as_bytes()).collect::<String>()
            );
        }
        let link = plain(&href, "");
        assert_eq!(link.host, "www.google.com");
        let mut five = "https://example.org/end".to_string();
        for _ in 0..5 {
            five = format!(
                "https://www.google.com/url?q={}",
                url::form_urlencoded::byte_serialize(five.as_bytes()).collect::<String>()
            );
        }
        assert_eq!(plain(&five, "").host, "example.org");
    }

    #[test]
    fn an_ordinary_link_has_no_warning() {
        let link = plain("https://www.example.com/account", "example.com");
        assert_eq!(link.host, "www.example.com");
        assert_eq!(link.address, "https://www.example.com/account");
        assert!(link.warnings.is_empty());
        assert!(!link.approved && !link.tracking);
        assert_eq!(link.cleaned, None);
        assert_eq!(link.written, None);
    }

    #[test]
    fn numeric_and_international_hosts_are_read_as_they_are() {
        let numeric = plain("http://3232235777/login", "");
        assert_eq!(numeric.host, "192.168.1.1");
        assert_eq!(numeric.warnings, [LinkWarning::Numeric]);
        let lookalike = plain("https://аpple.com/", "");
        assert_eq!(lookalike.host, "xn--pple-43d.com");
        assert_eq!(
            lookalike.warnings,
            [LinkWarning::Encoded {
                shown: "аpple.com".into()
            }]
        );
    }

    #[test]
    fn tracking_is_cleaned_away() {
        let tagged = plain(
            "https://shop.example/item?id=7&utm_source=mail&fbclid=abc",
            "",
        );
        assert_eq!(
            tagged.cleaned.as_deref(),
            Some("https://shop.example/item?id=7")
        );
        let wrapped = plain(
            "https://eur01.safelinks.protection.outlook.com/?url=https%3A%2F%2Fexample.org%2Fdoc%3Futm_medium%3Demail&data=x",
            "",
        );
        assert_eq!(wrapped.address, "https://example.org/doc?utm_medium=email");
        assert_eq!(wrapped.cleaned.as_deref(), Some("https://example.org/doc"));
    }

    #[test]
    fn a_click_tracker_is_known_with_its_subdomains() {
        assert!(is_click_tracker("u123.ct.sendgrid.net"));
        assert!(is_click_tracker("Click.List-Manage.com"));
        assert!(is_click_tracker("mailchi.mp"));
        assert!(!is_click_tracker("notsendgrid.net"));
        assert!(!is_click_tracker("example.com"));
        for host in CLICK_TRACKERS.iter().chain(SHARED_HOSTS) {
            assert_eq!(*host, host.to_lowercase(), "{host}");
        }
    }

    #[test]
    fn a_brand_is_named_by_a_whole_word() {
        assert_eq!(
            brand_named("Microsoft 365").map(|brand| brand.names[0]),
            Some("Microsoft")
        );
        assert_eq!(
            brand_named("paypal support").map(|brand| brand.names[0]),
            Some("PayPal")
        );
        assert!(brand_named("Microsofty").is_none());
        assert!(brand_named("Ana Lopez").is_none());
    }

    #[test]
    fn each_link_warning_reads_as_written() {
        assert_eq!(
            LinkWarning::Numeric.text("192.0.2.7"),
            "This link goes to a numeric address, 192.0.2.7, not a named site."
        );
        assert_eq!(
            LinkWarning::Encoded {
                shown: "аpple.com".into()
            }
            .text("xn--pple-43d.com"),
            "The site's name is written with international letters: it reads аpple.com but is xn--pple-43d.com. Letters that look alike are a common trick."
        );
        assert_eq!(
            LinkWarning::Encoded {
                shown: "пример.рф".into()
            }
            .text("xn--e1afmkfd.xn--p1ai"),
            "The site's name is written with international letters: it reads пример.рф but is xn--e1afmkfd.xn--p1ai. Letters that look alike are a common trick."
        );
        assert_eq!(
            LinkWarning::WordPress.text("shop.example"),
            "This link goes into a website's WordPress files, where a hacked site keeps a phishing page."
        );
        assert_eq!(
            LinkWarning::LookAlike {
                like: "paypal.com".into()
            }
            .text("paypa1.com"),
            "paypa1.com looks like paypal.com."
        );
        assert_eq!(
            LinkWarning::OutsideBrand {
                brand: "Microsoft".into(),
                tracking: false
            }
            .text("evil.example"),
            "The sender calls itself Microsoft, but this link leaves Microsoft's sites."
        );
        assert_eq!(
            LinkWarning::OutsideBrand {
                brand: "Microsoft".into(),
                tracking: true
            }
            .text("u1.ct.sendgrid.net"),
            "The sender calls itself Microsoft, but this link goes through u1.ct.sendgrid.net, a click-tracking service, so where it ends up isn't known until it opens."
        );
        assert_eq!(
            LinkWarning::LookAlike {
                like: "paypal.com".into()
            }
            .text("xn--pypal-4ve.com"),
            "xn--pypal-4ve.com looks like paypal.com."
        );
    }
}
