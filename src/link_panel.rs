// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use eframe::egui::text::LayoutJob;
use eframe::egui::{Align, FontSelection, RichText, Style, Ui};
use zirbe_store::{Link, Warning, registrable, shown_address, shown_host};

use crate::palette::Palette;

const SHOWN_ADDRESS: usize = 300;

pub enum Act {
    ApproveAndOpen(String, String),
    Open(String),
    Copy(String),
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Approve,
    OpenOnce,
    OpenAnyway,
    WithoutTracking,
    Copy,
    Cancel,
}

impl Button {
    pub fn label(self) -> &'static str {
        match self {
            Button::Approve => "Approve Site and Open",
            Button::OpenOnce => "Open Once",
            Button::OpenAnyway => "Open Anyway",
            Button::WithoutTracking => "Open Without Tracking",
            Button::Copy => "Copy Address",
            Button::Cancel => "Cancel",
        }
    }

    fn act(self, link: &Link) -> Act {
        let address = link.address.clone();
        match self {
            Button::Approve => {
                Act::ApproveAndOpen(link.approve.clone().unwrap_or_default(), address)
            }
            Button::OpenOnce | Button::OpenAnyway => Act::Open(address),
            Button::WithoutTracking => Act::Open(link.cleaned.clone().unwrap_or(address)),
            Button::Copy => Act::Copy(address),
            Button::Cancel => Act::Cancel,
        }
    }
}

pub fn buttons(link: &Link, warned: bool) -> Vec<Button> {
    let mut buttons = Vec::new();
    if link.approve.is_some() && !warned {
        buttons.push(Button::Approve);
    }
    if !warned {
        buttons.push(Button::OpenOnce);
        if link.cleaned.is_some() {
            buttons.push(Button::WithoutTracking);
        }
    }
    buttons.extend([Button::Copy, Button::Cancel]);
    if warned {
        if link.cleaned.is_some() {
            buttons.push(Button::WithoutTracking);
        }
        buttons.push(Button::OpenAnyway);
    }
    buttons
}

pub fn gaps(buttons: &[Button]) -> Vec<bool> {
    let mut previous = None;
    buttons
        .iter()
        .map(|&button| previous.replace(button) == Some(Button::Cancel))
        .collect()
}

pub fn show(
    ui: &mut Ui,
    link: &Link,
    sender: Option<(&str, &[Warning])>,
    warned: bool,
    refusal: Option<&str>,
    focus_cancel: bool,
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
    if let Some(refusal) = refusal {
        ui.add_space(4.0);
        ui.label(RichText::new(refusal).color(palette.failure));
    }
    ui.add_space(10.0);
    let mut act = None;
    ui.horizontal_wrapped(|ui| {
        let buttons = buttons(link, warned);
        for (button, gap) in buttons.iter().zip(gaps(&buttons)) {
            if gap {
                ui.add_space(24.0);
            }
            let mut response = ui.button(button.label());
            if *button == Button::Cancel && focus_cancel {
                response.request_focus();
            }
            if *button == Button::WithoutTracking
                && let Some(cleaned) = &link.cleaned
            {
                response = response.on_hover_text(cleaned);
            }
            if response.clicked() {
                act = Some(button.act(link));
            }
        }
    });
    act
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
        .color(palette.text)
        .append_to(&mut job, style, FontSelection::Default, Align::BOTTOM);
    job
}

#[cfg(test)]
mod tests {
    use zirbe_store::{Link, Sites, Targets, judge};

    use super::{Button, buttons, destination, gaps};

    fn labels(link: &Link) -> Vec<&'static str> {
        buttons(link, !link.warnings.is_empty())
            .into_iter()
            .map(Button::label)
            .collect()
    }

    fn judged(href: &str) -> Link {
        judge(href, "", &Sites::default(), None, &Targets::default()).expect("a link")
    }

    #[test]
    fn a_numeric_address_is_shown_as_one_piece() {
        let style = eframe::egui::Style::default();
        let palette = crate::palette::LIGHT;
        for href in ["http://192.0.2.7/login", "http://0xC0000207/"] {
            let host = judged(href).host;
            let job = destination(&style, &host, &palette);
            let pieces: Vec<&str> = job
                .sections
                .iter()
                .map(|s| &job.text[s.byte_range.start.0..s.byte_range.end.0])
                .filter(|t| !t.is_empty())
                .collect();
            assert_eq!(pieces, ["192.0.2.7"], "{href}");
        }
    }

    #[test]
    fn a_clean_link_offers_approve_site_and_open_once() {
        assert_eq!(
            labels(&judged("https://garden.example/seeds")),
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
        assert!(!labels(&warned).contains(&"Approve Site and Open"));
        let shared = judged("https://docs.google.com/forms/d/e/x/viewform");
        assert!(shared.shared && shared.warnings.is_empty());
        assert!(!labels(&shared).contains(&"Approve Site and Open"));
    }

    #[test]
    fn open_anyway_replaces_open_once_when_warned() {
        let warned = labels(&judged("http://192.0.2.7/login"));
        assert!(!warned.contains(&"Open Once"));
        assert_eq!(warned.last(), Some(&"Open Anyway"));
        let shared = labels(&judged("https://docs.google.com/forms/d/e/x/viewform"));
        assert!(shared.contains(&"Open Once"));
        assert!(!shared.contains(&"Open Anyway"));
    }

    #[test]
    fn a_warned_sender_s_clean_link_offers_no_approval_and_opens_only_anyway() {
        let clean = judged("https://garden.example/seeds?utm_source=mail");
        assert!(clean.warnings.is_empty() && clean.approve.is_some());
        let labels: Vec<&str> = buttons(&clean, true)
            .into_iter()
            .map(Button::label)
            .collect();
        assert_eq!(
            labels,
            [
                "Copy Address",
                "Cancel",
                "Open Without Tracking",
                "Open Anyway"
            ]
        );
    }

    #[test]
    fn opening_without_tracking_is_offered_when_the_address_has_tracking() {
        let tagged = labels(&judged("https://garden.example/seeds?utm_source=mail"));
        assert!(tagged.contains(&"Open Without Tracking"));
        let warned = labels(&judged("http://192.0.2.7/login?utm_source=mail"));
        assert_eq!(
            warned[warned.len() - 2..],
            ["Open Without Tracking", "Open Anyway"]
        );
    }

    #[test]
    fn one_gap_sets_the_opening_buttons_apart_after_cancel() {
        let warned = buttons(&judged("http://192.0.2.7/login?utm_source=mail"), true);
        let gapped: Vec<Button> = warned
            .iter()
            .zip(gaps(&warned))
            .filter(|(_, gap)| *gap)
            .map(|(button, _)| *button)
            .collect();
        assert_eq!(gapped, [Button::WithoutTracking]);
        let clean = buttons(
            &judged("https://garden.example/seeds?utm_source=mail"),
            false,
        );
        assert!(gaps(&clean).iter().all(|gap| !gap));
    }
}
