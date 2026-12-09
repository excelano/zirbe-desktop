// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use eframe::egui::{RichText, Ui};
use zirbe_store::{Group, Verdict, misleading, real_extension, shown_name};

use crate::palette::Palette;

pub const PROGRAMS: &str = "Zirbe doesn't open programs.";

pub fn hidden_type(name: &str) -> Option<String> {
    misleading(name).then(|| match real_extension(name) {
        Some(extension) => format!(
            "The name hides its real type: it ends in .{}.",
            shown_name(&extension)
        ),
        None => "The name hides its real type.".to_string(),
    })
}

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
    if let Some(hidden) = hidden_type(name) {
        ui.label(RichText::new(hidden).color(color));
    }
    if offered != Act::Open {
        ui.add_space(4.0);
        ui.label(RichText::new(PROGRAMS).color(palette.text));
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

#[cfg(test)]
mod tests {
    use super::hidden_type;

    #[test]
    fn a_name_that_hides_its_real_type_says_so() {
        assert_eq!(
            hidden_type("invoice.pdf.exe").as_deref(),
            Some("The name hides its real type: it ends in .exe.")
        );
        assert_eq!(
            hidden_type("report.pdf      .exe").as_deref(),
            Some("The name hides its real type: it ends in .exe.")
        );
        assert_eq!(
            hidden_type("invoice\u{202E}fdp.exe").as_deref(),
            Some("The name hides its real type: it ends in .exe.")
        );
        assert_eq!(hidden_type("setup.exe"), None);
        assert_eq!(hidden_type("report.final.pdf"), None);
    }
}
