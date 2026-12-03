// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use url::{Host, Url};

const TRACKING_PARAMETERS: &[&str] = &[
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

pub struct Check {
    pub address: String,
    pub host: String,
    pub warnings: Vec<String>,
    pub cleaned: Option<String>,
}

/// What the link dialog shows about a link before it opens. A Safe Link or a
/// Google redirect is judged by the address it leads to, since that is the
/// site Open Without Tracking goes to.
pub fn check(href: &str, text: &str) -> Option<Check> {
    let url = Url::parse(href.trim()).ok()?;
    let destination = unwrapped(&url);
    let host = destination.host_str()?.to_string();
    let mut warnings = Vec::new();
    if matches!(destination.host(), Some(Host::Ipv4(_) | Host::Ipv6(_))) {
        warnings.push(format!(
            "This link goes to a numeric address, {host}, not a named site."
        ));
    }
    if host.split('.').any(|label| label.starts_with("xn--")) {
        let (shown, _) = idna::domain_to_unicode(&host);
        warnings.push(format!(
            "The site's name is written with international letters: it reads {shown} but is {host}. Letters that look alike are a common trick."
        ));
    }
    if let Some(named) = named_host(text)
        && !same_site(&named, &host)
    {
        warnings.push(format!("The link reads {named} but goes to {host}."));
    }
    let cleaned =
        Some(String::from(untracked(&destination))).filter(|cleaned| cleaned != url.as_str());
    Some(Check {
        address: url.to_string(),
        host,
        warnings,
        cleaned,
    })
}

fn named_host(text: &str) -> Option<String> {
    let text = text.trim().trim_end_matches(['.', ',', ';', ':', ')']);
    if text.is_empty() || text.contains(char::is_whitespace) {
        return None;
    }
    let url = if text.contains("://") {
        Url::parse(text).ok()?
    } else {
        Url::parse(&format!("https://{text}")).ok()?
    };
    let host = url.host_str()?.trim_end_matches('.').to_ascii_lowercase();
    let (_, top) = host.rsplit_once('.')?;
    (top.len() >= 2 && top.chars().all(|letter| letter.is_ascii_alphabetic())
        || top.starts_with("xn--"))
    .then_some(host)
}

fn same_site(named: &str, host: &str) -> bool {
    let bare = |host: &str| {
        let host = host.to_ascii_lowercase();
        host.strip_prefix("www.")
            .map(str::to_string)
            .unwrap_or(host)
    };
    let (named, host) = (bare(named), bare(host));
    host == named || host.ends_with(&format!(".{named}"))
}

/// The address a Safe Link or Google redirect wraps, followed through any
/// further wrapping, or the link itself.
fn unwrapped(url: &Url) -> Url {
    let host = url.host_str().unwrap_or_default().to_ascii_lowercase();
    let wrapped = if host.ends_with("safelinks.protection.outlook.com") {
        parameter(url, "url")
    } else if host == "www.google.com" && url.path() == "/url" {
        parameter(url, "q").or_else(|| parameter(url, "url"))
    } else {
        None
    };
    match wrapped.and_then(|inner| Url::parse(&inner).ok()) {
        Some(inner) if matches!(inner.scheme(), "https" | "http") => unwrapped(&inner),
        _ => url.clone(),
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

pub struct Mailto {
    pub to: Vec<String>,
    pub subject: String,
    pub body: String,
}

pub fn mailto(address: &str) -> Option<Mailto> {
    let url = Url::parse(address.trim()).ok()?;
    if url.scheme() != "mailto" {
        return None;
    }
    let to: Vec<String> = percent_encoding::percent_decode_str(url.path())
        .decode_utf8_lossy()
        .split(',')
        .map(str::trim)
        .filter(|address| address.contains('@'))
        .map(str::to_string)
        .collect();
    if to.is_empty() {
        return None;
    }
    let field = |name: &str| parameter(&url, name).filter(|value| !value.trim().is_empty());
    Some(Mailto {
        to,
        subject: field("subject").unwrap_or_else(|| "unsubscribe".into()),
        body: field("body").unwrap_or_else(|| "unsubscribe".into()),
    })
}

#[cfg(test)]
mod tests {
    use super::{check, mailto};

    #[test]
    fn reads_a_mailto_address_with_its_subject() {
        let asked =
            mailto("mailto:leave%2Bnews@example.com?subject=Remove%20me").expect("a mailto");
        assert_eq!(asked.to, ["leave+news@example.com"]);
        assert_eq!(asked.subject, "Remove me");
        assert_eq!(asked.body, "unsubscribe");
        assert!(mailto("https://example.com/u").is_none());
        assert!(mailto("mailto:?subject=x").is_none());
    }

    #[test]
    fn an_ordinary_link_carries_no_warning() {
        let checked = check("https://www.example.com/account", "example.com").expect("a link");
        assert_eq!(checked.host, "www.example.com");
        assert!(checked.warnings.is_empty());
        assert_eq!(checked.cleaned, None);
        assert!(
            check("https://news.example.com/a", "Read the story")
                .is_some_and(|checked| checked.warnings.is_empty())
        );
    }

    #[test]
    fn link_text_naming_another_site_is_flagged() {
        let checked =
            check("https://login.example.net/", "https://www.mybank.com/login").expect("a link");
        assert_eq!(
            checked.warnings,
            ["The link reads www.mybank.com but goes to login.example.net."]
        );
        assert!(
            check("https://click.mybank.com/x", "mybank.com.")
                .is_some_and(|checked| checked.warnings.is_empty())
        );
        assert!(
            check("https://example.com/", "here.")
                .is_some_and(|checked| checked.warnings.is_empty())
        );
    }

    #[test]
    fn numeric_and_international_hosts_are_flagged() {
        let numeric = check("http://3232235777/login", "").expect("a link");
        assert_eq!(numeric.host, "192.168.1.1");
        assert_eq!(numeric.warnings.len(), 1);
        let lookalike = check("https://аpple.com/", "").expect("a link");
        assert_eq!(lookalike.host, "xn--pple-43d.com");
        assert!(lookalike.warnings[0].contains("аpple.com"));
    }

    #[test]
    fn a_wrapped_link_is_checked_where_it_leads() {
        let lookalike = check(
            "https://www.google.com/url?q=https://xn--pple-43d.com/login",
            "Sign in",
        )
        .expect("a link");
        assert_eq!(lookalike.host, "xn--pple-43d.com");
        assert_eq!(lookalike.warnings.len(), 1);
        assert!(lookalike.warnings[0].contains("аpple.com"));
        let genuine = check(
            "https://eur01.safelinks.protection.outlook.com/?url=https%3A%2F%2Fwww.example.org%2Fdoc&data=x",
            "example.org",
        )
        .expect("a link");
        assert_eq!(genuine.host, "www.example.org");
        assert!(genuine.warnings.is_empty(), "{:?}", genuine.warnings);
    }

    #[test]
    fn tracking_is_cleaned_away() {
        let tagged = check(
            "https://shop.example/item?id=7&utm_source=mail&fbclid=abc",
            "",
        )
        .expect("a link");
        assert_eq!(
            tagged.cleaned.as_deref(),
            Some("https://shop.example/item?id=7")
        );
        let wrapped = check(
            "https://eur01.safelinks.protection.outlook.com/?url=https%3A%2F%2Fexample.org%2Fdoc%3Futm_medium%3Demail&data=x",
            "",
        )
        .expect("a link");
        assert_eq!(wrapped.cleaned.as_deref(), Some("https://example.org/doc"));
    }
}
