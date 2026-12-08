// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use eframe::egui::{RichText, Ui};
use zirbe_store::{Group, Verdict, shown_name};

use crate::palette::Palette;

pub const PROGRAMS: &str = "Zirbe doesn't open programs.";
const WEB_PAGES: &str = "Zirbe doesn't open web pages yet.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Act {
    Open,
    SaveAs,
    Dismiss,
}

impl Act {
    fn label(self, offered: Act) -> &'static str {
        match (self, offered) {
            (Act::Open, _) => "Open",
            (Act::SaveAs, _) => "Save As…",
            (Act::Dismiss, Act::Open) => "Cancel",
            (Act::Dismiss, _) => "Close",
        }
    }
}

pub fn show(
    ui: &mut Ui,
    name: &str,
    verdict: &Verdict,
    offered: Act,
    focus_dismiss: bool,
    palette: &Palette,
) -> Option<Act> {
    ui.label(
        RichText::new(shown_name(name))
            .size(16.0)
            .color(palette.text),
    );
    ui.add_space(6.0);
    let color = if verdict.group == Group::Program {
        palette.failure
    } else {
        palette.warning
    };
    ui.label(RichText::new(format!("⚠ {}", verdict.text())).color(color));
    let refusal = match (offered, verdict.group) {
        (Act::Open, _) => None,
        (_, Group::WebPage) => Some(WEB_PAGES),
        _ => Some(PROGRAMS),
    };
    if let Some(refusal) = refusal {
        ui.add_space(4.0);
        ui.label(RichText::new(refusal).color(palette.text));
    }
    ui.add_space(10.0);
    let mut act = None;
    ui.horizontal(|ui| {
        for button in [offered, Act::Dismiss] {
            let response = ui.button(button.label(offered));
            if button == Act::Dismiss && focus_dismiss {
                response.request_focus();
            }
            if response.clicked() {
                act = Some(button);
            }
        }
    });
    act
}
