// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use url::Url;
use zirbe_store::{LinkWarning, Sites, Targets, judge};

pub struct Check {
    pub address: String,
    pub host: String,
    pub warnings: Vec<String>,
    pub cleaned: Option<String>,
}

pub fn check(href: &str, text: &str) -> Option<Check> {
    let url = Url::parse(href.trim()).ok()?;
    let judged = |text: &str| judge(href, text, &Sites::default(), None, &Targets::default());
    let linked = judged("")?;
    let mut warnings: Vec<String> = linked
        .warnings
        .iter()
        .filter(|warning| matches!(warning, LinkWarning::Numeric | LinkWarning::Encoded { .. }))
        .map(|warning| warning.text(&linked.host))
        .collect();
    if let Some(read) = judged(text)
        && read.written.is_some()
    {
        warnings.push(format!(
            "The link reads {} but goes to {}.",
            read.host, linked.host
        ));
    }
    let cleaned =
        Some(linked.cleaned.unwrap_or(linked.address)).filter(|cleaned| cleaned != url.as_str());
    Some(Check {
        address: url.to_string(),
        host: linked.host,
        warnings,
        cleaned,
    })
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
