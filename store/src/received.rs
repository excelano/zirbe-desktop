// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use crate::model::Receipt;

pub const SMTP_PROTOCOLS: &[(&str, bool)] = &[
    ("smtp", false),
    ("esmtp", false),
    ("esmtps", false),
    ("esmtpa", true),
    ("esmtpsa", true),
    ("utf8smtp", false),
    ("utf8smtps", false),
    ("utf8smtpa", true),
    ("utf8smtpsa", true),
];

pub fn receipt<'a>(received: impl IntoIterator<Item = &'a str>) -> Option<Receipt> {
    received.into_iter().find_map(|value| {
        let protocol = protocol(value)?;
        let (_, authenticated) = SMTP_PROTOCOLS
            .iter()
            .find(|(name, _)| protocol.eq_ignore_ascii_case(name))?;
        Some(if *authenticated {
            Receipt::Authenticated
        } else {
            Receipt::Unauthenticated
        })
    })
}

fn protocol(value: &str) -> Option<String> {
    let mut plain = String::with_capacity(value.len());
    let mut depth = 0usize;
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        match c {
            '\\' if depth > 0 => {
                chars.next();
            }
            '(' => depth += 1,
            ')' if depth > 0 => {
                depth -= 1;
                plain.push(' ');
            }
            ';' if depth == 0 => break,
            _ if depth == 0 => plain.push(c),
            _ => {}
        }
    }
    let mut words = plain.split_ascii_whitespace();
    words.find(|word| word.eq_ignore_ascii_case("with"))?;
    words.next().map(str::to_string)
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOCAL: &str = "from premium142.web-hosting.com\r\n\tby premium142.web-hosting.com with LMTP\r\n\tid f+BFAP+FIWvleSMAdKCmFQ\r\n\t(envelope-from <a@example.org>)\r\n\tfor <b@example.org>; Tue, 15 Dec 2026 13:25:03 -0500";
    const OUTSIDE: &str = "from [140.238.161.80] (port=59707 helo=[10.89.0.2])\r\n\tby premium142.web-hosting.com with esmtp (Exim 4.100.3)\r\n\t(envelope-from <a@example.org>)\r\n\tid 1xdXCu-00000009k58-3sLl; Tue, 15 Dec 2026 13:25:02 -0500";
    const SUBMITTED: &str = "from [162.199.21.76] (port=52860 helo=anderixnuc)\r\n\tby premium142.web-hosting.com with esmtpsa  (TLS1.3) tls TLS_AES_256_GCM_SHA384\r\n\t(Exim 4.100.3); Tue, 15 Dec 2026 10:00:00 -0500";

    #[test]
    fn the_topmost_smtp_hop_decides_past_local_delivery() {
        assert_eq!(receipt([LOCAL, OUTSIDE]), Some(Receipt::Unauthenticated));
        assert_eq!(receipt([LOCAL, SUBMITTED]), Some(Receipt::Authenticated));
        assert_eq!(
            receipt([LOCAL, OUTSIDE, SUBMITTED]),
            Some(Receipt::Unauthenticated)
        );
    }

    #[test]
    fn no_smtp_hop_gives_no_receipt() {
        assert_eq!(receipt([LOCAL]), None);
        assert_eq!(receipt([]), None);
        assert_eq!(
            receipt([
                "from a by b with Microsoft SMTP Server (version=TLS1_2) id 15.20; Mon, 1 Jan 2026"
            ]),
            None
        );
    }

    #[test]
    fn with_is_read_outside_comments_and_before_the_date() {
        assert_eq!(
            receipt(["from x (helo=with esmtpsa) by y with ESMTP id 1; d"]),
            Some(Receipt::Unauthenticated)
        );
        assert_eq!(
            receipt(["from x (a (with esmtpsa) \\) with esmtpsa) by y with UTF8SMTPSA id 1"]),
            Some(Receipt::Authenticated)
        );
        assert_eq!(receipt(["from x by y id 1; with esmtpsa"]), None);
        assert_eq!(
            receipt(["from x\r\n by y\r\n WITH\r\n ESMTPA\r\n id 1"]),
            Some(Receipt::Authenticated)
        );
    }

    #[test]
    fn every_smtp_protocol_is_known_by_name_ignoring_case() {
        for (name, authenticated) in SMTP_PROTOCOLS {
            let header = format!("from x by y with {} id 1", name.to_uppercase());
            let expected = if *authenticated {
                Receipt::Authenticated
            } else {
                Receipt::Unauthenticated
            };
            assert_eq!(receipt([header.as_str()]), Some(expected), "{name}");
        }
        assert_eq!(receipt(["from x by y with SMTPS id 1"]), None);
    }
}
