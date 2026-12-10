// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use eframe::egui::{self, Key, RichText, TextEdit, Ui};

use zirbe_store::{Broad, shown_address, shown_host, too_broad_sender, too_broad_site};

use crate::palette::Palette;
use crate::settings::{Settings, too_broad_image_site};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Blocked {
    pub account: String,
    pub label: String,
    pub address: String,
}

const UNREADABLE_ADDRESS: &str = "Enter an address or a domain, with no spaces.";
const UNREADABLE_SITE: &str = "Enter a site, such as example.com.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Note {
    Refused(Broad),
    Listed,
    Unreadable,
}

impl Note {
    fn text(self, unreadable: &'static str) -> &'static str {
        match self {
            Note::Refused(broad) => broad.reason(),
            Note::Listed => "Already in the list.",
            Note::Unreadable => unreadable,
        }
    }

    fn after_attempt(refused: Result<(), Broad>, added: bool, listed: bool) -> Option<Note> {
        match refused {
            Err(broad) => Some(Note::Refused(broad)),
            Ok(()) if added => None,
            Ok(()) if listed => Some(Note::Listed),
            Ok(()) => Some(Note::Unreadable),
        }
    }
}

#[derive(Default)]
pub struct PeopleAndSites {
    new_sender: String,
    new_favorite: String,
    new_site: String,
    new_image_sender: String,
    new_image_site: String,
    naming: Option<(usize, String)>,
    sender_note: Option<Note>,
    favorite_note: Option<Note>,
    site_note: Option<Note>,
    image_sender_note: Option<Note>,
    image_site_note: Option<Note>,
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
        if add_field(
            ui,
            &mut self.new_favorite,
            &mut self.favorite_note,
            "Address or domain",
        ) {
            self.add_favorite(settings);
        }
        note_line(ui, palette, self.favorite_note, UNREADABLE_ADDRESS);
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
                ui.label(shown_host(site));
                if remove_button(ui, "Remove from Approved sites") {
                    disapproved = Some(site.clone());
                }
            });
            if let Some(broad) = too_broad_site(site) {
                problem(ui, palette, broad.reason());
            }
        }
        if let Some(site) = disapproved {
            settings.disapprove(&site);
        }
        if add_field(
            ui,
            &mut self.new_site,
            &mut self.site_note,
            "Site, such as example.com",
        ) {
            self.add_site(settings);
        }
        note_line(ui, palette, self.site_note, UNREADABLE_SITE);
        note(ui, palette, "Sites you trust links to.");
        section_break(ui);
        self.image_senders(ui, palette, settings);
        section_break(ui);
        self.image_sites(ui, palette, settings);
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
        let listed = settings.knows(&self.new_sender);
        let refused = settings.know(&self.new_sender);
        let added = !listed && settings.knows(&self.new_sender);
        self.sender_note = Note::after_attempt(refused, added, listed);
        if added {
            self.new_sender.clear();
        }
    }

    fn add_favorite(&mut self, settings: &mut Settings) {
        let listed = settings.has_favorite(&self.new_favorite);
        let refused = settings.favor(&self.new_favorite);
        let added = !listed && settings.has_favorite(&self.new_favorite);
        self.favorite_note = Note::after_attempt(refused, added, listed);
        if added {
            self.new_favorite.clear();
        }
    }

    fn add_site(&mut self, settings: &mut Settings) {
        let listed = settings.has_approved(&self.new_site);
        let refused = settings.approve(&self.new_site);
        let added = !listed && settings.has_approved(&self.new_site);
        self.site_note = Note::after_attempt(refused, added, listed);
        if added {
            self.new_site.clear();
        }
    }

    fn add_image_sender(&mut self, settings: &mut Settings) {
        let listed = settings.has_image_sender(&self.new_image_sender);
        let refused = settings.add_image_sender(&self.new_image_sender);
        let added = !listed && settings.has_image_sender(&self.new_image_sender);
        self.image_sender_note = Note::after_attempt(refused, added, listed);
        if added {
            self.new_image_sender.clear();
        }
    }

    fn add_image_site(&mut self, settings: &mut Settings) {
        let listed = settings.has_image_site(&self.new_image_site);
        let refused = settings.add_image_site(&self.new_image_site);
        let added = !listed && settings.has_image_site(&self.new_image_site);
        self.image_site_note = Note::after_attempt(refused, added, listed);
        if added {
            self.new_image_site.clear();
        }
    }

    fn image_senders(&mut self, ui: &mut Ui, palette: &Palette, settings: &mut Settings) {
        heading(ui, palette, "Image senders");
        let mut removed = None;
        for sender in &settings.image_senders {
            ui.horizontal(|ui| {
                ui.label(shown_address(sender));
                if remove_button(ui, "Remove from Image senders") {
                    removed = Some(sender.clone());
                }
            });
            if let Some(broad) = too_broad_sender(sender) {
                problem(ui, palette, broad.reason());
            }
        }
        if let Some(sender) = removed {
            settings.remove_image_sender(&sender);
        }
        if add_field(
            ui,
            &mut self.new_image_sender,
            &mut self.image_sender_note,
            "Address or domain",
        ) {
            self.add_image_sender(settings);
        }
        note_line(ui, palette, self.image_sender_note, UNREADABLE_ADDRESS);
        note(
            ui,
            palette,
            "Senders whose images load without asking, as known senders' do. A domain also covers its subdomains.",
        );
    }

    fn image_sites(&mut self, ui: &mut Ui, palette: &Palette, settings: &mut Settings) {
        heading(ui, palette, "Image sites");
        let mut removed = None;
        for site in &settings.image_sites {
            ui.horizontal(|ui| {
                ui.label(shown_host(site));
                if remove_button(ui, "Remove from Image sites") {
                    removed = Some(site.clone());
                }
            });
            if let Some(broad) = too_broad_image_site(site) {
                problem(ui, palette, broad.reason());
            }
        }
        if let Some(site) = removed {
            settings.remove_image_site(&site);
        }
        if add_field(
            ui,
            &mut self.new_image_site,
            &mut self.image_site_note,
            "Site, such as example.com",
        ) {
            self.add_image_site(settings);
        }
        note_line(ui, palette, self.image_site_note, UNREADABLE_SITE);
        note(
            ui,
            palette,
            "Sites whose images load in any message. A site covers its subdomains.",
        );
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
        if add_field(
            ui,
            &mut self.new_sender,
            &mut self.sender_note,
            "Address or domain",
        ) {
            self.add_sender(settings);
        }
        note_line(ui, palette, self.sender_note, UNREADABLE_ADDRESS);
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

fn note_line(ui: &mut Ui, palette: &Palette, note: Option<Note>, unreadable: &'static str) {
    if let Some(note) = note {
        problem(ui, palette, note.text(unreadable));
    }
}

fn problem(ui: &mut Ui, palette: &Palette, text: &str) {
    ui.label(RichText::new(text).size(11.0).color(palette.failure));
}

fn section_break(ui: &mut Ui) {
    ui.add_space(8.0);
    ui.separator();
}

fn remove_button(ui: &mut Ui, hover: &str) -> bool {
    ui.small_button("✕").on_hover_text(hover).clicked()
}

fn add_field(ui: &mut Ui, text: &mut String, note: &mut Option<Note>, hint: &str) -> bool {
    ui.horizontal(|ui| {
        let field = ui.add(
            TextEdit::singleline(text)
                .hint_text(hint)
                .desired_width(220.0),
        );
        if field.changed() {
            *note = None;
        }
        let entered = field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter));
        (ui.button("Add").clicked() || entered) && !text.trim().is_empty()
    })
    .inner
}

#[cfg(test)]
mod tests {
    use zirbe_store::Broad;

    use super::{Blocked, Note, PeopleAndSites, unblocked};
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
        assert_eq!(people.sender_note, Some(Note::Unreadable));
        assert_eq!(people.site_note, Some(Note::Unreadable));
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
        assert_eq!(people.sender_note, Some(Note::Refused(Broad::FreeMail)));
        assert_eq!(
            people.favorite_note,
            Some(Note::Refused(Broad::PublicSuffix))
        );
        assert_eq!(people.site_note, Some(Note::Refused(Broad::PublicSuffix)));
    }

    #[test]
    fn a_favorite_with_doubled_at_signs_is_refused_as_free_mail() {
        let mut settings = Settings::default();
        let mut people = PeopleAndSites {
            new_favorite: "@@gmail.com".into(),
            ..Default::default()
        };
        people.add_favorite(&mut settings);
        assert_eq!(people.favorite_note, Some(Note::Refused(Broad::FreeMail)));
        assert!(settings.favorites.is_empty());
    }

    #[test]
    fn an_entry_already_listed_says_so_and_stays_in_its_field() {
        let mut settings = Settings::default();
        settings.know("ana@vendor.example").unwrap();
        let mut people = PeopleAndSites {
            new_sender: " Ana@Vendor.example ".into(),
            ..Default::default()
        };
        people.add_sender(&mut settings);
        assert_eq!(people.sender_note, Some(Note::Listed));
        assert_eq!(settings.known_senders.len(), 1);
        assert_eq!(people.new_sender, " Ana@Vendor.example ");
    }

    #[test]
    fn a_favorite_or_site_already_listed_says_so() {
        let mut settings = Settings::default();
        settings.favor("vendor.example").unwrap();
        settings.approve("https://Example.org/path").unwrap();
        let mut people = PeopleAndSites {
            new_favorite: "@Vendor.example".into(),
            new_site: "example.org".into(),
            ..Default::default()
        };
        people.add_favorite(&mut settings);
        people.add_site(&mut settings);
        assert_eq!(people.favorite_note, Some(Note::Listed));
        assert_eq!(people.site_note, Some(Note::Listed));
    }

    #[test]
    fn an_entry_with_a_space_says_it_cannot_be_read() {
        let mut settings = Settings::default();
        let mut people = PeopleAndSites {
            new_sender: "ana vendor.example".into(),
            new_favorite: "ana vendor.example".into(),
            new_site: "not a site".into(),
            ..Default::default()
        };
        people.add_sender(&mut settings);
        people.add_favorite(&mut settings);
        people.add_site(&mut settings);
        assert_eq!(people.sender_note, Some(Note::Unreadable));
        assert_eq!(people.favorite_note, Some(Note::Unreadable));
        assert_eq!(people.site_note, Some(Note::Unreadable));
        assert!(settings.favorites.is_empty());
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
        assert_eq!(people.sender_note, None);
        assert_eq!(people.new_sender, "");
        assert_eq!(people.new_site, "");
    }

    #[test]
    fn an_image_sender_or_site_is_added_once_and_refused_with_its_reason() {
        let mut settings = Settings::default();
        let mut people = PeopleAndSites {
            new_image_sender: "News@Shop.example".into(),
            new_image_site: "https://img.news.example.com/a.png".into(),
            ..Default::default()
        };
        people.add_image_sender(&mut settings);
        people.add_image_site(&mut settings);
        assert_eq!(people.image_sender_note, None);
        assert_eq!(people.image_site_note, None);
        assert_eq!(people.new_image_sender, "");
        assert_eq!(people.new_image_site, "");
        assert_eq!(settings.image_senders, ["news@shop.example"]);
        assert_eq!(settings.image_sites, ["example.com"]);

        people.new_image_sender = "news@shop.example".into();
        people.new_image_site = "cdn.example.com".into();
        people.add_image_sender(&mut settings);
        people.add_image_site(&mut settings);
        assert_eq!(people.image_sender_note, Some(Note::Listed));
        assert_eq!(people.image_site_note, Some(Note::Listed));

        people.new_image_sender = "gmail.com".into();
        people.new_image_site = "amazonaws.com".into();
        people.add_image_sender(&mut settings);
        people.add_image_site(&mut settings);
        assert_eq!(
            people.image_sender_note,
            Some(Note::Refused(Broad::FreeMail))
        );
        assert_eq!(
            people.image_site_note,
            Some(Note::Refused(Broad::SharedHost))
        );
        assert_eq!(people.new_image_sender, "gmail.com");
        assert_eq!(people.new_image_site, "amazonaws.com");

        people.new_image_sender = "not a sender".into();
        people.new_image_site = "not a site".into();
        people.add_image_sender(&mut settings);
        people.add_image_site(&mut settings);
        assert_eq!(people.image_sender_note, Some(Note::Unreadable));
        assert_eq!(people.image_site_note, Some(Note::Unreadable));
        assert_eq!(settings.image_senders.len(), 1);
        assert_eq!(settings.image_sites.len(), 1);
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
