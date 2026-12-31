// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use eframe::egui::{Id, RichText, Ui};
use zirbe_store::{Person, Warning, name_warnings, shown_address, visible};

use crate::palette::Palette;
use crate::trust::Trust;

const WIDEST: f32 = 340.0;

pub enum Act {
    Accept(String, String),
    Know(String),
}

pub fn show(
    ui: &mut Ui,
    palette: &Palette,
    from: &Person,
    weighed: Option<&[Warning]>,
    trust: &Trust,
) -> Option<Act> {
    let id = Id::unique("sender panel clearing");
    let mut clearing: Clearing = ui.data(|data| data.get_temp(id)).unwrap_or_default();
    clearing.drawn(ui.ctx().cumulative_frame_nr());
    let act = panel(ui, palette, from, weighed, trust, &mut clearing);
    ui.data_mut(|data| data.insert_temp(id, clearing));
    act
}

fn panel(
    ui: &mut Ui,
    palette: &Palette,
    from: &Person,
    weighed: Option<&[Warning]>,
    trust: &Trust,
    clearing: &mut Clearing,
) -> Option<Act> {
    let claimed = claimed(from);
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
                    shown_address(&other)
                ))
                .color(palette.secondary),
            );
        }
    }
    let weighed = weighed?;
    let warned = trust.warnings_for(&from.address);
    let clears: Vec<Warning> = warned
        .iter()
        .filter(|warning| warning.cleared_by_knowing())
        .cloned()
        .collect();
    let (accepting, adding) = offers(
        from,
        warned,
        trust.knows(&from.address),
        trust.name(&from.address).as_deref(),
    );
    let asking = adding && clearing.asking(&from.address);
    let listed = if asking { clears.as_slice() } else { weighed };
    if !listed.is_empty() {
        ui.add_space(4.0);
        if asking {
            ui.label(RichText::new("This clears:").color(palette.text));
        }
        for warning in listed {
            ui.label(RichText::new(warning.text()).color(palette.failure));
        }
    }
    if !accepting && !adding {
        return None;
    }
    let mut act = None;
    ui.add_space(4.0);
    let now = ui.input(|input| input.time);
    ui.horizontal(|ui| {
        if asking {
            if ui.button("Cancel").clicked() {
                clearing.close();
            }
            if ui.button("Confirm").clicked() && clearing.press_confirm(&from.address, now) {
                act = Some(Act::Know(from.address.clone()));
            }
            return;
        }
        if let Some(name) = claimed.filter(|_| accepting)
            && ui.button("Accept Name").clicked()
        {
            act = Some(Act::Accept(from.address.clone(), name.to_string()));
        }
        if adding && ui.button("Add to Known senders").clicked() {
            act = add(from, &clears);
            if act.is_none() {
                let pause = ui
                    .ctx()
                    .options(|options| options.input_options.max_double_click_delay);
                clearing.press_add(&from.address, now, pause);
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

fn offers(from: &Person, warnings: &[Warning], known: bool, shown: Option<&str>) -> (bool, bool) {
    let accept = warnings.is_empty()
        && claimed(from).is_some_and(|name| {
            Some(name) != shown.map(str::trim) && name_warnings(name, &from.address).is_empty()
        });
    (accept, !known)
}

fn add(from: &Person, warnings: &[Warning]) -> Option<Act> {
    warnings.is_empty().then(|| Act::Know(from.address.clone()))
}

#[derive(Clone, Default)]
struct Clearing {
    asked: Option<Asked>,
    frame: u64,
}

#[derive(Clone)]
struct Asked {
    address: String,
    ready: f64,
}

impl Clearing {
    fn press_add(&mut self, address: &str, now: f64, pause: f64) {
        self.asked = Some(Asked {
            address: address.to_lowercase(),
            ready: now + pause,
        });
    }

    fn asking(&self, address: &str) -> bool {
        self.asked
            .as_ref()
            .is_some_and(|asked| asked.address == address.to_lowercase())
    }

    fn press_confirm(&mut self, address: &str, now: f64) -> bool {
        let confirmed =
            self.asking(address) && self.asked.as_ref().is_some_and(|asked| now >= asked.ready);
        if confirmed {
            self.close();
        }
        confirmed
    }

    fn close(&mut self) {
        self.asked = None;
    }

    fn drawn(&mut self, frame: u64) {
        if frame > self.frame + 1 {
            self.close();
        }
        self.frame = frame;
    }
}

#[cfg(test)]
mod tests {
    use zirbe_store::{Account, Alert, Conversation, Message, Person, Warning};

    use super::{Act, Clearing, add, offers};
    use crate::settings::Settings;
    use crate::trust::{Trust, judge};

    const PAUSE: f64 = 0.3;

    fn from(claimed: Option<&str>) -> Person {
        Person {
            name: None,
            address: "ana@vendor.example".into(),
            claimed: claimed.map(str::to_string),
        }
    }

    fn brand() -> Vec<Warning> {
        vec![Warning::Brand {
            brand: "DocuSign".into(),
            domain: "vendor.example".into(),
        }]
    }

    #[test]
    fn an_unknown_sender_with_a_clean_name_offers_both() {
        assert_eq!(
            offers(&from(Some("Ana Lopez")), &[], false, None),
            (true, true)
        );
    }

    #[test]
    fn a_warning_withholds_accept_name() {
        assert_eq!(
            offers(&from(Some("DocuSign")), &brand(), false, None),
            (false, true)
        );
    }

    #[test]
    fn no_name_given_withholds_accept_name() {
        assert_eq!(offers(&from(None), &[], false, None), (false, true));
        assert_eq!(offers(&from(Some("  ")), &[], false, None), (false, true));
    }

    #[test]
    fn a_known_sender_is_not_offered_to_known_senders() {
        assert_eq!(
            offers(&from(Some("Ana Lopez")), &[], true, None),
            (true, false)
        );
    }

    #[test]
    fn a_known_sender_is_not_offered_a_name_that_is_itself_a_warning() {
        let address_in_name = from(Some("notices@glenmoor-pay.example"));
        assert_eq!(offers(&address_in_name, &[], true, None), (false, false));
        let brand = from(Some("DocuSign Billing"));
        assert_eq!(offers(&brand, &[], true, None), (false, false));
    }

    #[test]
    fn the_name_already_accepted_is_not_offered_again() {
        let sender = from(Some(" Ana Lopez "));
        assert_eq!(
            offers(&sender, &[], true, Some("Ana Lopez")),
            (false, false)
        );
        assert_eq!(offers(&sender, &[], true, Some("Ana L.")), (true, false));
    }

    #[test]
    fn a_name_with_invisible_characters_is_never_accepted_even_once_known() {
        let sender = from(Some("Ana\u{200B} Lopez"));
        assert_eq!(
            offers(&sender, &[Warning::Invisible], false, None),
            (false, true)
        );
        assert_eq!(offers(&sender, &[], true, None), (false, false));
    }

    #[test]
    fn a_confirm_after_the_double_click_interval_overrules() {
        let mut clearing = Clearing::default();
        clearing.press_add("Ana@vendor.example", 10.0, PAUSE);
        assert!(clearing.asking("ana@vendor.example"));
        assert!(clearing.press_confirm("ana@vendor.example", 11.0));
        assert!(!clearing.asking("ana@vendor.example"));
    }

    #[test]
    fn a_confirm_within_the_double_click_interval_is_ignored() {
        let mut clearing = Clearing::default();
        clearing.press_add("ana@vendor.example", 10.0, PAUSE);
        assert!(!clearing.press_confirm("ana@vendor.example", 10.2));
        assert!(clearing.asking("ana@vendor.example"));
    }

    #[test]
    fn a_confirm_for_another_address_is_ignored() {
        let mut clearing = Clearing::default();
        clearing.press_add("ana@vendor.example", 10.0, PAUSE);
        assert!(!clearing.asking("ben@other.example"));
        assert!(!clearing.press_confirm("ben@other.example", 11.0));
    }

    #[test]
    fn closing_the_panel_clears_the_question() {
        let mut clearing = Clearing::default();
        clearing.press_add("ana@vendor.example", 10.0, PAUSE);
        clearing.close();
        assert!(!clearing.asking("ana@vendor.example"));
        assert!(!clearing.press_confirm("ana@vendor.example", 11.0));
    }

    #[test]
    fn a_panel_not_drawn_for_a_frame_was_closed() {
        let mut clearing = Clearing::default();
        clearing.drawn(5);
        clearing.press_add("ana@vendor.example", 10.0, PAUSE);
        clearing.drawn(6);
        assert!(clearing.asking("ana@vendor.example"));
        clearing.drawn(8);
        assert!(!clearing.asking("ana@vendor.example"));
    }

    fn held(key: &str, claimed: &str, subject: &str) -> Conversation {
        let from = Person {
            name: Some(claimed.into()),
            address: "ana@vendor.example".into(),
            claimed: None,
        };
        let me = Person {
            name: None,
            address: "me@example.com".into(),
            claimed: None,
        };
        let message = Message {
            junk_tokens: Vec::new(),
            receipt: None,
            arrived: None,
            mailbox: "INBOX".into(),
            uid: 1,
            message_id: Some(format!("<{key}>")),
            in_reply_to: None,
            references: Vec::new(),
            from: Some(from.clone()),
            to: vec![me],
            cc: Vec::new(),
            reply_to: Vec::new(),
            subject: subject.into(),
            date: chrono::Utc::now(),
            text: String::new(),
            quoted: false,
            signature: None,
            transcript: None,
            attachments: Vec::new(),
            attachment_types: Vec::new(),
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
        };
        Conversation {
            key: key.into(),
            account: "me@example.com".into(),
            title: subject.into(),
            list: None,
            members: vec![from],
            messages: vec![message],
            starts_with_context: false,
            unread: 1,
            in_inbox: true,
            flagged: false,
            pinned: false,
            alert: Alert::Default,
            known: false,
            likely_junk: false,
            copies: Vec::new(),
        }
    }

    #[test]
    fn a_clean_message_from_a_warned_address_offers_no_name_and_asks_before_adding() {
        let accounts = [Account {
            address: "me@example.com".into(),
            ..Account::default()
        }];
        let mut trust = Trust::new(&Settings::default(), &[]);
        let judged = judge(
            &[
                held("a@x", "DocuSign", "Sign this"),
                held("b@x", "Ana", "Hello"),
            ],
            &mut trust,
            &accounts,
            &zirbe_store::Filter::default(),
            &std::collections::HashSet::new(),
        );
        let greeting = &judged[1].messages[0];
        assert!(greeting.warnings.is_empty());
        let from = greeting.from.as_ref().unwrap();
        let clears = trust.warnings_for(&from.address);
        assert_eq!(
            clears,
            [Warning::Brand {
                brand: "DocuSign".into(),
                domain: "vendor.example".into(),
            }]
        );
        assert_eq!(offers(from, clears, false, None), (false, true));
        assert!(add(from, clears).is_none());
        assert!(matches!(add(from, &[]), Some(Act::Know(_))));
    }
}
