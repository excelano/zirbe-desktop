// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use eframe::egui::{self, Key, RichText, TextEdit, Ui};

use zirbe_store::{Broad, shown_address, too_broad_site};

use crate::palette::Palette;
use crate::settings::Settings;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blocked {
    pub account: String,
    pub label: String,
    pub address: String,
}

#[derive(Default)]
pub struct PeopleAndSites {
    new_sender: String,
    new_favorite: String,
    new_site: String,
    naming: Option<(usize, String)>,
    sender_refusal: Option<Broad>,
    favorite_refusal: Option<Broad>,
    site_refusal: Option<Broad>,
}

impl PeopleAndSites {
    pub fn show(
        &mut self,
        ui: &mut Ui,
        palette: &Palette,
        settings: &mut Settings,
        blocked: &[Blocked],
    ) -> Option<Blocked> {
        self.known_senders(ui, palette, settings);
        section_break(ui);
        heading(ui, palette, "Favorites");
        let mut unfavored = None;
        for favorite in &settings.favorites {
            ui.horizontal(|ui| {
                ui.label(shown_address(favorite));
                if remove_button(ui, "Remove from Favorites") {
                    unfavored = Some(favorite.clone());
                }
            });
        }
        if let Some(favorite) = unfavored {
            settings.unfavor(&favorite);
        }
        if add_field(ui, &mut self.new_favorite, "Address or domain") {
            self.add_favorite(settings);
        }
        refusal(ui, palette, self.favorite_refusal);
        note(
            ui,
            palette,
            "Senders whose mail can notify you when a kind is set to Favorites. A domain also covers its subdomains.",
        );
        section_break(ui);
        heading(ui, palette, "Approved sites");
        let mut disapproved = None;
        for site in &settings.approved_sites {
            ui.horizontal(|ui| {
                ui.label(zirbe_store::shown_host(site));
                if remove_button(ui, "Remove from Approved sites") {
                    disapproved = Some(site.clone());
                }
            });
            refusal(ui, palette, too_broad_site(site));
        }
        if let Some(site) = disapproved {
            settings.disapprove(&site);
        }
        if add_field(ui, &mut self.new_site, "Site, such as example.com") {
            self.add_site(settings);
        }
        refusal(ui, palette, self.site_refusal);
        note(ui, palette, "Sites you trust links to.");
        section_break(ui);
        heading(ui, palette, "Blocked senders");
        let mut unblocking = None;
        for (index, line) in blocked.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(shown_address(&line.address));
                ui.label(RichText::new(&line.label).color(palette.secondary));
                if ui.small_button("Unblock").clicked() {
                    unblocking = Some(index);
                }
            });
        }
        note(ui, palette, "Mail from these addresses moves to Junk.");
        unblocking.and_then(|index| unblocked(blocked, index))
    }

    fn add_sender(&mut self, settings: &mut Settings) {
        let before = settings.known_senders.len();
        self.sender_refusal = settings.know(&self.new_sender).err();
        if settings.known_senders.len() > before {
            self.new_sender.clear();
        }
    }

    fn add_favorite(&mut self, settings: &mut Settings) {
        let before = settings.favorites.len();
        self.favorite_refusal = settings.favor(&self.new_favorite).err();
        if settings.favorites.len() > before {
            self.new_favorite.clear();
        }
    }

    fn add_site(&mut self, settings: &mut Settings) {
        let before = settings.approved_sites.len();
        self.site_refusal = settings.approve(&self.new_site).err();
        if settings.approved_sites.len() > before {
            self.new_site.clear();
        }
    }

    fn known_senders(&mut self, ui: &mut Ui, palette: &Palette, settings: &mut Settings) {
        heading(ui, palette, "Known senders");
        let mut forgotten = None;
        let mut naming_ended = false;
        let mut named = None;
        for (index, known) in settings.known_senders.iter().enumerate() {
            ui.horizontal(|ui| {
                ui.label(shown_address(&known.entry));
                let id = egui::Id::unique(("known sender name", index));
                match &mut self.naming {
                    Some((naming, name)) if *naming == index => {
                        let field = ui.add(
                            TextEdit::singleline(name)
                                .id(id)
                                .hint_text("Name")
                                .desired_width(180.0),
                        );
                        if field.lost_focus() {
                            naming_ended = true;
                            if !ui.input(|input| input.key_pressed(Key::Escape)) {
                                named = Some((known.entry.clone(), name.clone()));
                            }
                        }
                    }
                    _ => {
                        if let Some(name) = &known.name {
                            ui.label(RichText::new(name).color(palette.secondary));
                        }
                        if known.entry.contains('@') && ui.small_button("Name").clicked() {
                            self.naming = Some((index, known.name.clone().unwrap_or_default()));
                            ui.memory_mut(|memory| memory.request_focus(id));
                        }
                    }
                }
                if remove_button(ui, "Remove from Known senders") {
                    forgotten = Some(known.entry.clone());
                }
            });
        }
        if naming_ended {
            self.naming = None;
        }
        if let Some((address, name)) = named {
            settings.accept_name(&address, &name);
        }
        if let Some(entry) = forgotten {
            settings.forget(&entry);
            self.naming = None;
        }
        if add_field(ui, &mut self.new_sender, "Address or domain") {
            self.add_sender(settings);
        }
        refusal(ui, palette, self.sender_refusal);
        note(
            ui,
            palette,
            "Senders you know. Only you add them; replying or reading never does.",
        );
    }
}

fn unblocked(blocked: &[Blocked], index: usize) -> Option<Blocked> {
    blocked.get(index).cloned()
}

fn heading(ui: &mut Ui, palette: &Palette, text: &str) {
    ui.label(RichText::new(text).strong().color(palette.text));
}

fn note(ui: &mut Ui, palette: &Palette, text: &str) {
    ui.label(RichText::new(text).size(11.0).color(palette.secondary));
}

fn refusal(ui: &mut Ui, palette: &Palette, broad: Option<Broad>) {
    if let Some(broad) = broad {
        ui.label(
            RichText::new(broad.reason())
                .size(11.0)
                .color(palette.failure),
        );
    }
}

fn section_break(ui: &mut Ui) {
    ui.add_space(8.0);
    ui.separator();
}

fn remove_button(ui: &mut Ui, hover: &str) -> bool {
    ui.small_button("✕").on_hover_text(hover).clicked()
}

fn add_field(ui: &mut Ui, text: &mut String, hint: &str) -> bool {
    ui.horizontal(|ui| {
        let field = ui.add(
            TextEdit::singleline(text)
                .hint_text(hint)
                .desired_width(220.0),
        );
        let entered = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
        (ui.button("Add").clicked() || entered) && !text.trim().is_empty()
    })
    .inner
}

#[cfg(test)]
mod tests {
    use zirbe_store::Broad;

    use super::{Blocked, PeopleAndSites, unblocked};
    use crate::settings::Settings;

    #[test]
    fn text_that_cannot_be_added_stays_in_its_field() {
        let mut settings = Settings::default();
        let mut people = PeopleAndSites {
            new_sender: "not a sender".into(),
            new_site: "not a site".into(),
            ..Default::default()
        };
        people.add_sender(&mut settings);
        people.add_site(&mut settings);
        assert_eq!(people.new_sender, "not a sender");
        assert_eq!(people.new_site, "not a site");
        assert_eq!(people.sender_refusal, None);
        assert_eq!(people.site_refusal, None);
        assert!(settings.known_senders.is_empty());
        assert!(settings.approved_sites.is_empty());
    }

    #[test]
    fn a_refused_entry_stays_in_its_field_with_its_reason() {
        let mut settings = Settings::default();
        let mut people = PeopleAndSites {
            new_sender: "gmail.com".into(),
            new_favorite: "co.uk".into(),
            new_site: "github.io".into(),
            ..Default::default()
        };
        people.add_sender(&mut settings);
        people.add_favorite(&mut settings);
        people.add_site(&mut settings);
        assert_eq!(people.new_sender, "gmail.com");
        assert_eq!(people.new_favorite, "co.uk");
        assert_eq!(people.new_site, "github.io");
        assert_eq!(people.sender_refusal, Some(Broad::FreeMail));
        assert_eq!(people.favorite_refusal, Some(Broad::PublicSuffix));
        assert_eq!(people.site_refusal, Some(Broad::PublicSuffix));
    }

    #[test]
    fn an_added_entry_clears_its_field() {
        let mut settings = Settings::default();
        let mut people = PeopleAndSites {
            new_sender: "ana@example.com".into(),
            new_site: "example.org".into(),
            ..Default::default()
        };
        people.add_sender(&mut settings);
        people.add_site(&mut settings);
        assert_eq!(people.new_sender, "");
        assert_eq!(people.new_site, "");
    }

    #[test]
    fn unblocking_names_the_account_on_its_line() {
        let blocked = [
            Blocked {
                account: "a".into(),
                label: "me@one.example".into(),
                address: "x@spam.example".into(),
            },
            Blocked {
                account: "b".into(),
                label: "me@two.example".into(),
                address: "x@spam.example".into(),
            },
        ];
        assert_eq!(
            unblocked(&blocked, 1).map(|line| line.account),
            Some("b".into())
        );
        assert_eq!(unblocked(&blocked, 2).map(|line| line.account), None);
    }
}
