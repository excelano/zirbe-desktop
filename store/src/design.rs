// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

pub const LAYOUT_WIDTHS: std::ops::Range<u32> = 500..900;
pub const BUTTON_PADDING: u32 = 10;
pub const QUOTE_STARTS: [&str; 6] = [
    "class=\"gmail_quote",
    "<blockquote",
    "id=\"divrplyfwdmsg",
    "id=\"appendonsend",
    "class=\"moz-cite-prefix",
    "id=\"mail-editor-reference-message-container",
];

pub fn designed(html: &str) -> bool {
    let html = html.to_ascii_lowercase();
    let own = QUOTE_STARTS
        .iter()
        .filter_map(|start| html.find(start))
        .min()
        .unwrap_or(html.len());
    let mut wide = false;
    let mut blocks = 0;
    let mut button = false;
    for (name, body) in tags(&html[..own]) {
        match name {
            "img" if remote(body) && !pixel(body) => return true,
            "table" | "td" | "div" => {
                wide |= numbers_after(body, "width").any(|n| LAYOUT_WIDTHS.contains(&n));
                if coloured(body) {
                    blocks += 1;
                }
            }
            "a" => {
                button |= body.contains("background")
                    || numbers_after(body, "padding").any(|n| n >= BUTTON_PADDING);
            }
            _ => {}
        }
    }
    [wide, blocks >= 2, button]
        .iter()
        .filter(|&&sign| sign)
        .count()
        >= 2
}

fn tags(html: &str) -> impl Iterator<Item = (&str, &str)> {
    html.split('<').skip(1).filter_map(|rest| {
        let tag = &rest[..rest.find('>')?];
        let end = tag
            .find(|c: char| c.is_ascii_whitespace() || c == '/')
            .unwrap_or(tag.len());
        Some((&tag[..end], &tag[end..]))
    })
}

fn value<'a>(body: &'a str, name: &str) -> Option<&'a str> {
    body.match_indices(name).find_map(|(at, _)| {
        let before = body[..at].chars().next_back();
        if !before.is_some_and(|c| c.is_ascii_whitespace()) {
            return None;
        }
        let rest = body[at + name.len()..].trim_start().strip_prefix('=')?;
        let rest = rest.trim_start();
        let (quote, rest) = match rest.chars().next() {
            Some(q @ ('"' | '\'')) => (Some(q), &rest[1..]),
            _ => (None, rest),
        };
        let end = rest
            .find(|c: char| Some(c) == quote || (quote.is_none() && c.is_ascii_whitespace()))
            .unwrap_or(rest.len());
        Some(&rest[..end])
    })
}

fn remote(body: &str) -> bool {
    value(body, "src").is_some_and(|src| src.starts_with("http:") || src.starts_with("https:"))
}

fn pixel(body: &str) -> bool {
    ["width", "height"].iter().any(|side| {
        value(body, side)
            .and_then(|size| size.trim_end_matches("px").parse::<u32>().ok())
            .is_some_and(|size| size <= 1)
    })
}

fn numbers_after<'a>(body: &'a str, word: &'a str) -> impl Iterator<Item = u32> + 'a {
    body.match_indices(word).filter_map(move |(at, _)| {
        let rest = body[at + word.len()..].trim_start_matches(|c: char| {
            c.is_ascii_whitespace() || matches!(c, ':' | '=' | '"' | '\'')
        });
        let digits = rest.len() - rest.trim_start_matches(|c: char| c.is_ascii_digit()).len();
        rest[..digits].parse().ok()
    })
}

fn coloured(body: &str) -> bool {
    ["bgcolor", "background-color", "background"]
        .iter()
        .any(|word| {
            body.match_indices(word).any(|(at, _)| {
                let rest = body[at + word.len()..].trim_start_matches(|c: char| {
                    c.is_ascii_whitespace() || matches!(c, ':' | '=' | '"' | '\'')
                });
                let colour = &rest[..rest
                    .find(|c: char| c.is_ascii_whitespace() || matches!(c, ';' | '"' | '\'' | '!'))
                    .unwrap_or(rest.len())];
                !colour.is_empty()
                    && !colour.starts_with('-')
                    && !matches!(
                        colour,
                        "#fff" | "#ffffff" | "white" | "transparent" | "none" | "inherit"
                    )
            })
        })
}

#[cfg(test)]
mod tests {
    use super::designed;

    #[test]
    fn a_personal_note_from_a_mail_program_is_not_designed() {
        let gmail = r##"<div dir="ltr">See you at noon.<div><br></div><div>Ana</div>
            <img src="cid:ii_logo" width="120" height="40"></div>"##;
        assert!(!designed(gmail));
        let outlook = r##"<html><head><style>p.MsoNormal {margin:0in;font-size:11.0pt}</style></head>
            <body lang="EN-US"><div class="WordSection1"><p class="MsoNormal">Thanks, that works.</p>
            <div style="border:none;border-top:solid #E1E1E1 1.0pt;padding:3.0pt 0in 0in 0in">
            <p class="MsoNormal"><b>From:</b> Ben</p></div></div></body></html>"##;
        assert!(!designed(outlook));
    }

    #[test]
    fn a_picture_loaded_from_the_web_makes_it_designed() {
        assert!(designed(
            r##"<p>Our winter range is here.</p><img src="https://cdn.example.com/hero.jpg" width="600">"##
        ));
    }

    #[test]
    fn a_tracking_pixel_alone_does_not() {
        assert!(!designed(
            r##"<p>Hi Dana, a quick note.</p><img src="https://t.example.com/o.gif" width="1" height="1" alt="">"##
        ));
        assert!(!designed(
            r##"<p>Hi.</p><img height='0' width='0' src='https://t.example.com/p'>"##
        ));
    }

    #[test]
    fn two_signs_of_a_layout_make_it_designed() {
        let receipt = r##"<table width="600" align="center"><tr><td bgcolor="#1a73e8">Receipt</td></tr>
            <tr><td style="background-color: #f1f3f4">Total 12.00</td></tr></table>"##;
        assert!(designed(receipt));
        let notice = r##"<div style="max-width: 560px; margin: 0 auto">
            <a href="https://example.com/verify" style="background:#0a7;padding:12px 24px;color:#fff">Verify</a></div>"##;
        assert!(designed(notice));
    }

    #[test]
    fn a_reply_quoting_designed_mail_is_judged_by_its_own_words() {
        let reply = r##"<div dir="ltr">Count me in.</div><br><div class="gmail_quote">
            <img src="https://cdn.example.com/hero.jpg" width="600"></div>"##;
        assert!(!designed(reply));
        let outlook = r##"<p>Sounds good.</p><div id="divRplyFwdMsg"></div>
            <table width="600"><tr><td bgcolor="#123456">a</td><td bgcolor="#654321">b</td></tr></table>"##;
        assert!(!designed(outlook));
        let apple = r##"<div>Yes.</div><blockquote type="cite"><img src="https://x.example.com/a.png"></blockquote>"##;
        assert!(!designed(apple));
    }

    #[test]
    fn one_sign_alone_does_not() {
        assert!(!designed(
            r##"<table width="600"><tr><td>Plain words in a fixed table.</td></tr></table>"##
        ));
        assert!(!designed(
            r##"<div style="background-color:#ffffff"><p>White is no colour here.</p></div>
               <td bgcolor="white">Nor here.</td>"##
        ));
    }
}
