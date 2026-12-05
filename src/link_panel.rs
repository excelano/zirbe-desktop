// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use eframe::egui::text::LayoutJob;
use eframe::egui::{Align, FontSelection, RichText, Style, Ui};
use zirbe_store::{Link, Warning, registrable, shown_address, shown_host};

use crate::palette::Palette;

const APPROVE: &str = "Approve Site and Open";
const OPEN_ONCE: &str = "Open Once";
const OPEN_ANYWAY: &str = "Open Anyway";
const WITHOUT_TRACKING: &str = "Open Without Tracking";
const COPY: &str = "Copy Address";
const CANCEL: &str = "Cancel";

const SHOWN_ADDRESS: usize = 300;

pub enum Act {
    ApproveAndOpen(String, String),
    Open(String),
    Copy(String),
    Cancel,
}

pub fn buttons(link: &Link) -> Vec<&'static str> {
    let warned = !link.warnings.is_empty();
    let mut buttons = Vec::new();
    if link.approve.is_some() {
        buttons.push(APPROVE);
    }
    if !warned {
        buttons.push(OPEN_ONCE);
        if link.cleaned.is_some() {
            buttons.push(WITHOUT_TRACKING);
        }
    }
    buttons.extend([COPY, CANCEL]);
    if warned {
        if link.cleaned.is_some() {
            buttons.push(WITHOUT_TRACKING);
        }
        buttons.push(OPEN_ANYWAY);
    }
    buttons
}

pub fn show(
    ui: &mut Ui,
    link: &Link,
    sender: Option<(&str, &[Warning])>,
    palette: &Palette,
) -> Option<Act> {
    if let Some((address, warnings)) = sender {
        ui.label(RichText::new(shown_address(address)).color(palette.secondary));
        for warning in warnings {
            ui.label(RichText::new(format!("⚠ {}", warning.text())).color(palette.failure));
        }
        ui.add_space(8.0);
    }
    ui.label(destination(ui.style(), &link.host, palette));
    let address: String = link.address.chars().take(SHOWN_ADDRESS).collect();
    ui.label(RichText::new(address).size(12.0).color(palette.secondary));
    let host = shown_host(&link.host);
    let facts = [
        link.written.as_ref().map(|written| {
            format!(
                "The message linked this to {}; Zirbe opens the address it shows.",
                shown_host(written)
            )
        }),
        link.tracking.then(|| {
            format!(
                "{host} is a click-tracking service: it records the click and sends you on to another site."
            )
        }),
        link.shared
            .then(|| format!("Anyone can publish on {host}, so who wrote this page is unknown.")),
    ];
    for fact in facts.into_iter().flatten() {
        ui.add_space(4.0);
        ui.label(RichText::new(fact).color(palette.text));
    }
    for warning in &link.warnings {
        ui.add_space(4.0);
        ui.label(RichText::new(format!("⚠ {}", warning.text(&link.host))).color(palette.failure));
    }
    ui.add_space(10.0);
    let mut act = None;
    ui.horizontal_wrapped(|ui| {
        for label in buttons(link) {
            if label == OPEN_ANYWAY || (label == WITHOUT_TRACKING && !link.warnings.is_empty()) {
                ui.add_space(24.0);
            }
            let button = ui.button(label);
            if label == CANCEL
                && !link.warnings.is_empty()
                && ui.memory(|memory| memory.focused().is_none())
            {
                button.request_focus();
            }
            let button = match label {
                WITHOUT_TRACKING => button.on_hover_text(link.cleaned.as_deref().unwrap_or("")),
                _ => button,
            };
            if button.clicked() {
                act = Some(chosen(label, link));
            }
        }
    });
    act
}

fn chosen(label: &str, link: &Link) -> Act {
    let address = link.address.clone();
    match label {
        APPROVE => Act::ApproveAndOpen(link.approve.clone().unwrap_or_default(), address),
        WITHOUT_TRACKING => Act::Open(link.cleaned.clone().unwrap_or(address)),
        COPY => Act::Copy(address),
        CANCEL => Act::Cancel,
        _ => Act::Open(address),
    }
}

fn destination(style: &Style, host: &str, palette: &Palette) -> LayoutJob {
    let shown = shown_host(host);
    let site = registrable(host).map(|site| shown_host(&site));
    let (rest, site) = match site {
        Some(site) if shown.ends_with(&site) => (&shown[..shown.len() - site.len()], site),
        _ => ("", shown.clone()),
    };
    let mut job = LayoutJob::default();
    RichText::new(rest)
        .size(15.0)
        .color(palette.secondary)
        .append_to(&mut job, style, FontSelection::Default, Align::BOTTOM);
    RichText::new(site)
        .size(20.0)
        .strong()
        .color(palette.text)
        .append_to(&mut job, style, FontSelection::Default, Align::BOTTOM);
    job
}

#[cfg(test)]
mod tests {
    use zirbe_store::{Link, Sites, Targets, judge};

    use super::buttons;

    fn judged(href: &str) -> Link {
        judge(href, "", &Sites::default(), None, &Targets::default()).expect("a link")
    }

    #[test]
    fn a_clean_link_offers_approve_site_and_open_once() {
        assert_eq!(
            buttons(&judged("https://garden.example/seeds")),
            [
                "Approve Site and Open",
                "Open Once",
                "Copy Address",
                "Cancel"
            ]
        );
    }

    #[test]
    fn approve_site_is_withheld_when_a_warning_applies() {
        let warned = judged("https://garden.example/wp-content/order.html");
        assert!(!warned.warnings.is_empty());
        assert!(!buttons(&warned).contains(&"Approve Site and Open"));
        let shared = judged("https://docs.google.com/forms/d/e/x/viewform");
        assert!(shared.shared && shared.warnings.is_empty());
        assert!(!buttons(&shared).contains(&"Approve Site and Open"));
    }

    #[test]
    fn open_anyway_replaces_open_once_when_warned() {
        let warned = buttons(&judged("http://192.0.2.7/login"));
        assert!(!warned.contains(&"Open Once"));
        assert_eq!(warned.last(), Some(&"Open Anyway"));
        let shared = buttons(&judged("https://docs.google.com/forms/d/e/x/viewform"));
        assert!(shared.contains(&"Open Once"));
        assert!(!shared.contains(&"Open Anyway"));
    }

    #[test]
    fn opening_without_tracking_is_offered_when_the_address_has_tracking() {
        let tagged = buttons(&judged("https://garden.example/seeds?utm_source=mail"));
        assert!(tagged.contains(&"Open Without Tracking"));
        let warned = buttons(&judged("http://192.0.2.7/login?utm_source=mail"));
        assert_eq!(
            warned[warned.len() - 2..],
            ["Open Without Tracking", "Open Anyway"]
        );
    }
}
