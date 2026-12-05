// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use eframe::egui::{RichText, Ui};
use zirbe_store::{Message, Person, invisible, shown_address, visible};

use crate::palette::Palette;
use crate::trust::Trust;

const WIDEST: f32 = 340.0;

pub enum Act {
    Accept(String, String),
    Know(String),
}

pub fn show(ui: &mut Ui, palette: &Palette, message: &Message, trust: &Trust) -> Option<Act> {
    let from = message.from.as_ref()?;
    let claimed = claimed(from);
    let (accept, add) = offers(message, trust.knows(&from.address));
    ui.set_max_width(WIDEST);
    match claimed {
        Some(name) => ui.label(RichText::new(visible(name)).strong().color(palette.text)),
        None => ui.label(
            RichText::new("No name given")
                .italics()
                .color(palette.secondary),
        ),
    };
    if let Some(name) = claimed {
        for other in trust.named_elsewhere(name, &from.address) {
            ui.label(
                RichText::new(format!(
                    "You know {} at {}",
                    visible(name),
                    visible(&shown_address(&other))
                ))
                .color(palette.secondary),
            );
        }
    }
    if !accept && !add {
        return None;
    }
    let confirming = ui.scope_id().with("confirming");
    let mut act = None;
    ui.add_space(4.0);
    if ui
        .data(|data| data.get_temp::<bool>(confirming))
        .unwrap_or(false)
    {
        ui.label(RichText::new("This clears:").color(palette.text));
        for warning in &message.warnings {
            ui.label(RichText::new(warning.text()).color(palette.failure));
        }
        ui.horizontal(|ui| {
            if ui.button("Confirm").clicked() {
                act = Some(Act::Know(from.address.clone()));
            }
            if ui.button("Cancel").clicked() || act.is_some() {
                ui.data_mut(|data| data.remove::<bool>(confirming));
            }
        });
        return act;
    }
    ui.horizontal(|ui| {
        if let Some(name) = claimed.filter(|_| accept)
            && ui.button("Accept Name").clicked()
        {
            act = Some(Act::Accept(from.address.clone(), name.to_string()));
        }
        if add && ui.button("Add to Known senders").clicked() {
            if message.warnings.is_empty() {
                act = Some(Act::Know(from.address.clone()));
            } else {
                ui.data_mut(|data| data.insert_temp(confirming, true));
            }
        }
    });
    act
}

fn claimed(from: &Person) -> Option<&str> {
    from.claimed
        .as_deref()
        .map(str::trim)
        .filter(|name| !name.is_empty())
}

pub fn offers(message: &Message, known: bool) -> (bool, bool) {
    let accept = message.warnings.is_empty()
        && message
            .from
            .as_ref()
            .and_then(claimed)
            .is_some_and(|name| !invisible(name));
    (accept, !known)
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use zirbe_store::{Message, Person, Warning};

    use super::offers;

    fn from(claimed: Option<&str>) -> Message {
        Message {
            mailbox: "INBOX".into(),
            uid: 1,
            message_id: None,
            in_reply_to: None,
            references: Vec::new(),
            from: Some(Person {
                name: None,
                address: "ana@vendor.example".into(),
                claimed: claimed.map(str::to_string),
            }),
            to: Vec::new(),
            cc: Vec::new(),
            reply_to: Vec::new(),
            subject: "Quote".into(),
            date: Utc::now(),
            text: String::new(),
            quoted: false,
            transcript: None,
            attachments: Vec::new(),
            calendar_files: Vec::new(),
            seen: false,
            partial: false,
            html: false,
            designed: false,
            list: false,
            mailing_list: None,
            flagged: false,
            reaction: None,
            invite: None,
            waiting: false,
            card: None,
            in_drafts: false,
            in_sent: false,
            warnings: Vec::new(),
            first_from: false,
            kinds: Vec::new(),
        }
    }

    #[test]
    fn an_unknown_sender_with_a_clean_name_offers_both() {
        assert_eq!(offers(&from(Some("Ana Lopez")), false), (true, true));
    }

    #[test]
    fn a_warning_withholds_accept_name() {
        let mut message = from(Some("DocuSign"));
        message.warnings = vec![Warning::Brand {
            brand: "DocuSign".into(),
            domain: "vendor.example".into(),
        }];
        assert_eq!(offers(&message, false), (false, true));
    }

    #[test]
    fn no_name_given_withholds_accept_name() {
        assert_eq!(offers(&from(None), false), (false, true));
        assert_eq!(offers(&from(Some("  ")), false), (false, true));
    }

    #[test]
    fn a_known_sender_is_not_offered_to_known_senders() {
        assert_eq!(offers(&from(Some("Ana Lopez")), true), (true, false));
    }

    #[test]
    fn a_name_with_invisible_characters_is_never_accepted_even_once_known() {
        let mut message = from(Some("Ana\u{200B} Lopez"));
        message.warnings = vec![Warning::Invisible];
        assert_eq!(offers(&message, false), (false, true));
        message.warnings.clear();
        assert_eq!(offers(&message, true), (false, false));
    }
}
