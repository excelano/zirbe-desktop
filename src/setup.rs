// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::collections::{BTreeMap, BTreeSet, HashSet};

use chrono::{DateTime, Utc};
use eframe::egui::{self, Align, Align2, FontId, Frame, Layout, Margin, RichText, ScrollArea, Ui};
use zirbe_store::{
    Account, Conversation, Message, address_domain, is_shared_host, name_warnings, shown_address,
    shown_host, too_broad_sender,
};

use crate::palette::Palette;
use crate::trust::{Trust, by_user, key};

const OFTEN: usize = 5;
const OPENED: usize = 3;
const WIDTH: f32 = 620.0;
const PICTURE: f32 = 230.0;
const FOOTER: f32 = 52.0;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Step {
    #[default]
    Intro,
    Permission,
    People,
    Organizations,
    Spam,
    Finish,
}

const STEPS: [Step; 6] = [
    Step::Intro,
    Step::Permission,
    Step::People,
    Step::Organizations,
    Step::Spam,
    Step::Finish,
];

#[derive(Clone, Debug, PartialEq, Eq)]
struct PersonRow {
    on: bool,
    address: String,
    name: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct OrganizationRow {
    on: bool,
    domain: String,
    messages: usize,
    addresses: usize,
    note: Option<&'static str>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct SpamRow {
    on: bool,
    conversation: String,
    title: String,
    sender: Option<String>,
    blocks: bool,
    reasons: Vec<String>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Suggestions {
    people: Vec<PersonRow>,
    organizations: Vec<OrganizationRow>,
    spam: Vec<SpamRow>,
}

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Chosen {
    pub people: Vec<(String, Option<String>)>,
    pub domains: Vec<String>,
    pub junk: Vec<Junked>,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Junked {
    pub conversation: String,
    pub block: Option<String>,
}

pub enum Outcome {
    Open,
    Review,
    Done(Chosen),
}

#[derive(Default)]
pub struct Setup {
    step: Step,
    waiting: bool,
    found: Suggestions,
}

impl Suggestions {
    pub fn new(
        raw: &[Conversation],
        judged: &[Conversation],
        trust: &Trust,
        accounts: &[Account],
    ) -> Suggestions {
        Suggestions {
            people: people(raw, trust, accounts),
            organizations: organizations(judged, trust, accounts),
            spam: spam(judged, trust, accounts),
        }
    }

    fn chosen(&self) -> Chosen {
        Chosen {
            people: self
                .people
                .iter()
                .filter(|row| row.on)
                .map(|row| (row.address.clone(), row.name.clone()))
                .collect(),
            domains: self
                .organizations
                .iter()
                .filter(|row| row.on)
                .map(|row| row.domain.clone())
                .collect(),
            junk: self
                .spam
                .iter()
                .filter(|row| row.on)
                .map(|row| Junked {
                    conversation: row.conversation.clone(),
                    block: row.sender.clone().filter(|_| row.blocks),
                })
                .collect(),
        }
    }
}

fn owned(accounts: &[Account], address: &str) -> bool {
    accounts.iter().any(|account| account.owns(address))
}

fn distinct<'a>(
    conversations: &'a [Conversation],
    wanted: impl Fn(&Message) -> bool,
) -> Vec<&'a Message> {
    let mut seen = HashSet::new();
    conversations
        .iter()
        .flat_map(Conversation::own_messages)
        .filter(|message| wanted(message))
        .filter(|message| {
            message
                .message_id
                .as_ref()
                .is_none_or(|id| seen.insert(id.as_str()))
        })
        .collect()
}

fn people(raw: &[Conversation], trust: &Trust, accounts: &[Account]) -> Vec<PersonRow> {
    struct Written {
        times: usize,
        last: DateTime<Utc>,
        name: Option<(DateTime<Utc>, String)>,
    }
    let lists: HashSet<String> = raw
        .iter()
        .flat_map(|conversation| {
            let held = conversation
                .messages
                .iter()
                .filter_map(|message| message.mailing_list.as_ref());
            conversation.list.iter().chain(held)
        })
        .filter_map(|list| list.post.as_deref().map(key))
        .collect();
    let mut written: BTreeMap<String, Written> = BTreeMap::new();
    let mine = |message: &Message| by_user(message, |address| owned(accounts, address));
    for message in distinct(raw, mine) {
        if message.subject.trim().eq_ignore_ascii_case("unsubscribe") {
            continue;
        }
        for person in message.to.iter().chain(&message.cc) {
            let address = key(&person.address);
            if !address.contains('@')
                || owned(accounts, &address)
                || trust.knows(&address)
                || !trust.warnings_for(&address).is_empty()
                || lists.contains(&address)
            {
                continue;
            }
            let entry = written.entry(address.clone()).or_insert(Written {
                times: 0,
                last: message.date,
                name: None,
            });
            entry.times += 1;
            entry.last = entry.last.max(message.date);
            let name = person
                .name
                .as_deref()
                .map(str::trim)
                .filter(|name| !name.is_empty() && key(name) != address)
                .filter(|name| name_warnings(name, &address).is_empty());
            if let Some(name) = name
                && entry
                    .name
                    .as_ref()
                    .is_none_or(|(date, _)| *date <= message.date)
            {
                entry.name = Some((message.date, name.to_string()));
            }
        }
    }
    let mut written: Vec<_> = written.into_iter().collect();
    written.sort_by(|(_, a), (_, b)| b.times.cmp(&a.times).then(b.last.cmp(&a.last)));
    written
        .into_iter()
        .map(|(address, written)| PersonRow {
            on: true,
            address,
            name: written.name.map(|(_, name)| name),
        })
        .collect()
}

fn organizations(
    judged: &[Conversation],
    trust: &Trust,
    accounts: &[Account],
) -> Vec<OrganizationRow> {
    #[derive(Default)]
    struct Mail {
        messages: usize,
        opened: usize,
        addresses: BTreeSet<String>,
    }
    let own: HashSet<String> = accounts
        .iter()
        .flat_map(|account| std::iter::once(&account.address).chain(&account.aliases))
        .map(|address| address_domain(address))
        .collect();
    let mut domains: BTreeMap<String, Mail> = BTreeMap::new();
    for message in distinct(judged, Message::in_inbox) {
        let Some(from) = &message.from else {
            continue;
        };
        let address = key(&from.address);
        let domain = address_domain(&address);
        if domain.is_empty()
            || own.contains(&domain)
            || owned(accounts, &address)
            || trust.knows(&address)
            || too_broad_sender(&domain).is_some()
            || is_shared_host(&domain)
        {
            continue;
        }
        let mail = domains.entry(domain).or_default();
        mail.messages += 1;
        mail.opened += usize::from(message.seen);
        mail.addresses.insert(address);
    }
    let mut rows: Vec<OrganizationRow> = domains
        .into_iter()
        .filter(|(_, mail)| mail.messages >= OFTEN)
        .map(|(domain, mail)| {
            let note = if !trust.warnings_for(&domain).is_empty() {
                Some("Some of its mail has a warning")
            } else if mail.opened == 0 {
                Some("You have opened none of these")
            } else if mail.opened < OPENED {
                Some("You have opened few of these")
            } else {
                None
            };
            OrganizationRow {
                on: note.is_none(),
                domain,
                messages: mail.messages,
                addresses: mail.addresses.len(),
                note,
            }
        })
        .collect();
    rows.sort_by_key(|row| std::cmp::Reverse(row.messages));
    rows
}

fn spam(judged: &[Conversation], trust: &Trust, accounts: &[Account]) -> Vec<SpamRow> {
    let mine = |message: &Message| by_user(message, |address| owned(accounts, address));
    let mut rows: Vec<(DateTime<Utc>, SpamRow)> = judged
        .iter()
        .filter(|conversation| conversation.in_inbox)
        .filter(|conversation| !conversation.own_messages().iter().any(mine))
        .filter_map(|conversation| {
            let mut reasons: Vec<String> = Vec::new();
            for warning in conversation
                .own_messages()
                .iter()
                .flat_map(|message| &message.warnings)
            {
                let text = warning.text();
                if !reasons.contains(&text) {
                    reasons.push(text);
                }
            }
            if conversation.likely_junk {
                reasons.push("Looks like your junk.".into());
            }
            if reasons.is_empty() {
                return None;
            }
            let sender = conversation
                .own_messages()
                .first()
                .and_then(|message| message.from.as_ref())
                .map(|from| key(&from.address));
            let blocks = sender
                .as_deref()
                .is_some_and(|sender| !owned(accounts, sender) && !trust.knows(sender));
            Some((
                conversation.latest(),
                SpamRow {
                    on: false,
                    conversation: conversation.key.clone(),
                    title: conversation.title.clone(),
                    sender,
                    blocks,
                    reasons,
                },
            ))
        })
        .collect();
    rows.sort_by_key(|(date, _)| std::cmp::Reverse(*date));
    rows.into_iter().map(|(_, row)| row).collect()
}

fn counted(count: usize, one: &str, many: &str) -> String {
    if count == 1 {
        format!("1 {one}")
    } else {
        format!("{count} {many}")
    }
}

fn summary(chosen: &Chosen) -> Vec<String> {
    let mut lines = Vec::new();
    if !chosen.people.is_empty() {
        let named = chosen
            .people
            .iter()
            .filter(|(_, name)| name.is_some())
            .count();
        let people = counted(chosen.people.len(), "person", "people");
        lines.push(match named {
            0 => format!("{people} added to Known senders"),
            named => format!("{people} added to Known senders, {named} with a name"),
        });
    }
    if !chosen.domains.is_empty() {
        let organizations = counted(chosen.domains.len(), "organization", "organizations");
        lines.push(format!("{organizations} added to Known senders"));
    }
    if !chosen.junk.is_empty() {
        let blocked: BTreeSet<&String> = chosen
            .junk
            .iter()
            .filter_map(|junked| junked.block.as_ref())
            .collect();
        let moved = counted(chosen.junk.len(), "conversation", "conversations");
        lines.push(match blocked.len() {
            0 => format!("{moved} moved to Junk"),
            senders => format!(
                "{moved} moved to Junk, and {} blocked",
                counted(senders, "sender", "senders")
            ),
        });
    }
    lines
}

impl Setup {
    pub fn review(&mut self, found: Suggestions) {
        self.found = found;
        self.waiting = false;
        self.step = Step::Permission;
        self.forward();
    }

    pub fn wait(&mut self) {
        self.waiting = true;
    }

    pub fn waiting(&self) -> bool {
        self.waiting
    }

    fn has(&self, step: Step) -> bool {
        match step {
            Step::People => !self.found.people.is_empty(),
            Step::Organizations => !self.found.organizations.is_empty(),
            Step::Spam => !self.found.spam.is_empty(),
            Step::Intro | Step::Permission | Step::Finish => true,
        }
    }

    fn forward(&mut self) {
        let at = self.step as usize;
        if let Some(next) = STEPS[at + 1..].iter().find(|step| self.has(**step)) {
            self.step = *next;
        }
    }

    fn back(&mut self) {
        let at = self.step as usize;
        self.waiting = false;
        if let Some(previous) = STEPS[..at].iter().rev().find(|step| self.has(**step)) {
            self.step = *previous;
        }
    }

    #[cfg(feature = "screenshot")]
    pub fn turn_to(&mut self, step: usize) {
        self.step = STEPS[step.clamp(1, STEPS.len()) - 1];
    }

    pub fn show(&mut self, ui: &mut Ui, palette: &Palette) -> Outcome {
        let mut outcome = Outcome::Open;
        egui::CentralPanel::default()
            .frame(
                Frame::new()
                    .fill(palette.canvas)
                    .inner_margin(Margin::symmetric(24, 28)),
            )
            .show(ui, |ui| {
                let full = ui.available_rect_before_wrap();
                let width = full.width().min(WIDTH);
                let column = Align2::CENTER_CENTER
                    .align_size_within_rect(egui::vec2(width, full.height()), full);
                ui.scope_builder(egui::UiBuilder::new().max_rect(column), |ui| {
                    ui.set_width(width);
                    let (title, intro) = self.heading();
                    ui.label(RichText::new(title).size(24.0).strong().color(palette.text));
                    ui.add_space(4.0);
                    ui.label(RichText::new(intro).size(14.0).color(palette.secondary));
                    ui.add_space(14.0);
                    let room = (ui.available_height() - FOOTER).max(80.0);
                    ui.allocate_ui(egui::vec2(width, room), |ui| {
                        ui.set_min_height(room);
                        ui.set_width(width);
                        self.body(ui, palette);
                    });
                    outcome = self.footer(ui, palette);
                });
            });
        outcome
    }

    fn heading(&self) -> (&'static str, &'static str) {
        match self.step {
            Step::Intro => (
                "How Zirbe shows your mail",
                "Zirbe shows the address mail comes from and the site a link leads to, so fakes are easier to spot.",
            ),
            Step::Permission => (
                "Let Zirbe suggest who you know?",
                "Zirbe can go through the recent mail on this computer and suggest people you know, organizations that write to you often, and likely spam.",
            ),
            Step::People => (
                "People you have written to",
                "Checked people become known senders, so their mail is listed under Known. The names are the ones your sent mail used.",
            ),
            Step::Organizations => (
                "Organizations that write often",
                "Checking one adds its whole domain, so mail from any of its addresses is listed under Known. An organization starts checked if you have opened several of its messages and none has a warning.",
            ),
            Step::Spam => (
                "Likely spam",
                "Checked conversations move to your junk folder and their senders are blocked. Zirbe's junk filter also learns from them. None start out checked.",
            ),
            Step::Finish => ("Ready to finish", self.closing()),
        }
    }

    fn closing(&self) -> &'static str {
        if self.found == Suggestions::default() {
            "Zirbe found nothing to suggest yet. You can add people as they write to you."
        } else if self.found.chosen() == Chosen::default() {
            "You haven't chosen anything, so nothing will change."
        } else {
            "Nothing has changed yet. Finish makes these changes."
        }
    }

    fn body(&mut self, ui: &mut Ui, palette: &Palette) {
        match self.step {
            Step::Intro => {
                ScrollArea::vertical().show(ui, |ui| intro(ui, palette));
            }
            Step::Permission => permission(ui, palette, self.waiting),
            Step::People => {
                let rows = &mut self.found.people;
                selection(ui, palette, rows, |row| &mut row.on);
                list(ui, palette, "setup people", rows, |ui, row| {
                    let (name, colour) = match &row.name {
                        Some(name) => (name.as_str(), palette.text),
                        None => ("No name", palette.secondary),
                    };
                    let detail = shown_address(&row.address);
                    line(
                        ui,
                        palette,
                        &mut row.on,
                        RichText::new(name).color(colour),
                        &detail,
                    );
                });
            }
            Step::Organizations => {
                let rows = &mut self.found.organizations;
                selection(ui, palette, rows, |row| &mut row.on);
                list(ui, palette, "setup organizations", rows, |ui, row| {
                    let detail = format!(
                        "{} from {}",
                        counted(row.messages, "message", "messages"),
                        counted(row.addresses, "address", "addresses")
                    );
                    let name = RichText::new(shown_host(&row.domain)).color(palette.text);
                    line(ui, palette, &mut row.on, name, &detail);
                    if let Some(note) = row.note {
                        under(ui, RichText::new(note).size(12.0).color(palette.secondary));
                    }
                });
            }
            Step::Spam => {
                let rows = &mut self.found.spam;
                selection(ui, palette, rows, |row| &mut row.on);
                list(ui, palette, "setup spam", rows, |ui, row| {
                    let detail = row.sender.as_deref().map(shown_address).unwrap_or_default();
                    let title = RichText::new(&row.title).color(palette.text);
                    line(ui, palette, &mut row.on, title, &detail);
                    for reason in &row.reasons {
                        under(ui, RichText::new(reason).size(12.0).color(palette.warning));
                    }
                    if !row.blocks {
                        let kept = "Its address is yours or one you know, so it won't be blocked.";
                        under(ui, RichText::new(kept).size(12.0).color(palette.secondary));
                    }
                });
            }
            Step::Finish => {
                let lines = summary(&self.found.chosen());
                if !lines.is_empty() {
                    card(palette).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        for line in lines {
                            ui.label(RichText::new(line).size(15.0).color(palette.text));
                        }
                    });
                    ui.add_space(10.0);
                }
                ui.label(
                    RichText::new("You can change your choices later in People and Sites. To see these screens again, choose Run Setup Again in Settings.")
                        .color(palette.secondary),
                );
            }
        }
    }

    fn footer(&mut self, ui: &mut Ui, palette: &Palette) -> Outcome {
        let mut outcome = Outcome::Open;
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if self.step == Step::Intro {
                if ui.button("Skip Setup").clicked() {
                    outcome = Outcome::Done(Chosen::default());
                }
            } else if ui.button("Back").clicked() {
                self.back();
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| match self.step {
                Step::Permission => {
                    if ui
                        .add_enabled(!self.waiting, primary("Review My Mail", palette))
                        .clicked()
                    {
                        outcome = Outcome::Review;
                    }
                    if ui.button("Skip the Review").clicked() {
                        outcome = Outcome::Done(Chosen::default());
                    }
                }
                Step::Finish => {
                    if ui.add(primary("Finish", palette)).clicked() {
                        outcome = Outcome::Done(self.found.chosen());
                    }
                }
                _ => {
                    if ui.add(primary("Continue", palette)).clicked() {
                        self.forward();
                    }
                }
            });
        });
        outcome
    }
}

fn primary(label: &str, palette: &Palette) -> egui::Button<'static> {
    egui::Button::new(RichText::new(label).color(palette.on_accent)).fill(palette.accent)
}

fn card(palette: &Palette) -> Frame {
    Frame::new()
        .fill(palette.field)
        .stroke(egui::Stroke::new(1.0, palette.separator))
        .corner_radius(8)
        .inner_margin(Margin::symmetric(14, 10))
}

fn intro(ui: &mut Ui, palette: &Palette) {
    explained(
        ui,
        palette,
        "Senders by address",
        "Anyone can put any name on an email. Zirbe shows the address until you accept a name for it.",
        |ui| {
            ui.label(
                RichText::new("ana@example.org")
                    .size(12.0)
                    .color(palette.secondary),
            );
            Frame::new()
                .fill(palette.received)
                .corner_radius(14)
                .inner_margin(Margin::symmetric(12, 8))
                .show(ui, |ui| {
                    ui.label(RichText::new("Are we still on for Saturday?").color(palette.text))
                });
        },
    );
    explained(
        ui,
        palette,
        "Strangers in Unknown",
        "The list opens on people you know and conversations you have written in. Everyone else is under Unknown. Nothing moves on your mail server.",
        |ui| {
            ui.horizontal(|ui| {
                for (label, fill) in [("Known", palette.selected), ("Unknown (3)", palette.field)] {
                    Frame::new()
                        .fill(fill)
                        .stroke(egui::Stroke::new(1.0, palette.separator))
                        .corner_radius(6)
                        .inner_margin(Margin::symmetric(12, 6))
                        .show(ui, |ui| ui.label(RichText::new(label).color(palette.text)));
                }
            });
        },
    );
    explained(
        ui,
        palette,
        "Links by where they lead",
        "A link shows its site in red until you approve that site. After that, its links open at once.",
        |ui| {
            card(palette).show(ui, |ui| {
                ui.label(RichText::new("Track your parcel").color(palette.text));
                ui.label(
                    RichText::new("parcels.example.net")
                        .size(12.0)
                        .underline()
                        .color(palette.failure),
                );
            });
        },
    );
}

fn explained(
    ui: &mut Ui,
    palette: &Palette,
    title: &str,
    text: &str,
    picture: impl FnOnce(&mut Ui),
) {
    ui.separator();
    ui.add_space(12.0);
    ui.horizontal_top(|ui| {
        ui.allocate_ui_with_layout(
            egui::vec2(PICTURE, 0.0),
            Layout::top_down(Align::Min),
            |ui| {
                ui.set_width(PICTURE);
                picture(ui);
            },
        );
        ui.add_space(12.0);
        ui.vertical(|ui| {
            ui.label(RichText::new(title).size(16.0).strong().color(palette.text));
            ui.label(RichText::new(text).color(palette.secondary));
        });
    });
    ui.add_space(12.0);
}

fn permission(ui: &mut Ui, palette: &Palette, waiting: bool) {
    card(palette).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.label(
            RichText::new("What happens to your mail")
                .size(16.0)
                .strong()
                .color(palette.text),
        );
        for text in [
            "The review runs on this computer. Nothing about your mail is sent anywhere.",
            "Zirbe only makes suggestions. You choose from each list, and nothing changes until you press Finish on the last screen.",
            "If you skip the review, Zirbe works the same way, and you can add people as they write to you.",
        ] {
            ui.add_space(6.0);
            ui.label(RichText::new(text).color(palette.text));
        }
    });
    if waiting {
        ui.add_space(12.0);
        ui.horizontal(|ui| {
            ui.spinner();
            ui.label(
                RichText::new("Fetching your mail. The review starts when it is here.")
                    .color(palette.secondary),
            );
        });
    }
}

fn selection<T>(ui: &mut Ui, palette: &Palette, rows: &mut [T], on: impl Fn(&mut T) -> &mut bool) {
    let all = rows.len();
    let chosen = rows
        .iter_mut()
        .filter_map(|row| on(row).then_some(()))
        .count();
    ui.horizontal(|ui| {
        ui.label(RichText::new(format!("{chosen} of {all} selected")).color(palette.secondary));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            for (label, value) in [("Select None", false), ("Select All", true)] {
                if ui.button(label).clicked() {
                    rows.iter_mut().for_each(|row| *on(row) = value);
                }
            }
        });
    });
    ui.add_space(6.0);
}

fn list<T>(
    ui: &mut Ui,
    palette: &Palette,
    id: &str,
    rows: &mut [T],
    mut draw: impl FnMut(&mut Ui, &mut T),
) {
    let height = ui.available_height() - 24.0;
    card(palette).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ScrollArea::vertical()
            .id_salt(id)
            .max_height(height)
            .show(ui, |ui| {
                for (index, row) in rows.iter_mut().enumerate() {
                    if index > 0 {
                        ui.separator();
                    }
                    draw(ui, row);
                }
            });
    });
}

fn line(ui: &mut Ui, palette: &Palette, on: &mut bool, title: RichText, detail: &str) {
    ui.allocate_ui_with_layout(
        egui::vec2(ui.available_width(), ui.spacing().interact_size.y),
        Layout::right_to_left(Align::Center),
        |ui| {
            let widest = ui.available_width() * 0.55;
            let detail = ui.painter().layout(
                detail.to_string(),
                FontId::proportional(12.0),
                palette.secondary,
                widest,
            );
            ui.label(detail);
            ui.add_space(8.0);
            ui.with_layout(Layout::left_to_right(Align::Center), |ui| {
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                ui.checkbox(on, title);
            });
        },
    );
}

fn under(ui: &mut Ui, text: RichText) {
    ui.horizontal(|ui| {
        ui.add_space(ui.spacing().icon_width + ui.spacing().icon_spacing);
        ui.add(egui::Label::new(text).wrap());
    });
}

#[cfg(test)]
mod tests {
    use chrono::Duration;
    use zirbe_store::{Account, Conversation, Filter, Message, Receipt, thread};

    use super::*;
    use crate::settings::Settings;
    use crate::trust::judge;

    fn me() -> Vec<Account> {
        vec![Account {
            address: "me@example.com".into(),
            ..Account::default()
        }]
    }

    fn message(id: usize, headers: &str) -> Message {
        let raw = format!(
            "Message-ID: <{id}@test>\r\nDate: Mon, 01 Jun 2026 10:00:00 +0000\r\n{headers}\r\nHello\r\n"
        );
        let mut message = zirbe_store::read_eml(raw.as_bytes()).expect("a readable message");
        message.mailbox = "INBOX".into();
        message.uid = id as u32;
        message.date += Duration::minutes(id as i64);
        message
    }

    fn sent(id: usize, to: &str) -> Message {
        let mut message = message(
            id,
            &format!("From: me@example.com\r\nTo: {to}\r\nSubject: Note {id}\r\n"),
        );
        message.mailbox = "Sent".into();
        message.in_sent = true;
        message
    }

    fn received(id: usize, from: &str, seen: bool) -> Message {
        let mut message = message(
            id,
            &format!("From: {from}\r\nTo: me@example.com\r\nSubject: News {id}\r\n"),
        );
        message.seen = seen;
        message
    }

    fn found_with(settings: &Settings, messages: Vec<Message>) -> Suggestions {
        let accounts = me();
        let sent: HashSet<u32> = messages
            .iter()
            .filter(|message| message.in_sent)
            .map(|message| message.uid)
            .collect();
        let mut raw: Vec<Conversation> = thread(messages, &accounts[0], &HashSet::new());
        for conversation in &mut raw {
            conversation.in_inbox = conversation.messages.iter().any(Message::in_inbox);
            for message in &mut conversation.messages {
                message.in_sent = sent.contains(&message.uid);
            }
        }
        let mut trust = Trust::new(settings, &[]);
        let judged = judge(
            &raw,
            &mut trust,
            &accounts,
            &Filter::default(),
            &HashSet::new(),
        );
        Suggestions::new(&raw, &judged, &trust, &accounts)
    }

    fn found(messages: Vec<Message>) -> Suggestions {
        found_with(&Settings::default(), messages)
    }

    #[test]
    fn people_are_those_written_to_most_written_first() {
        let found = found(vec![
            sent(1, "Ben <ben@example.org>"),
            sent(2, "Ana <ana@example.org>, me@example.com"),
            sent(3, "ANA@example.org"),
            received(4, "Stranger <stranger@example.org>", true),
        ]);
        let people: Vec<_> = found
            .people
            .iter()
            .map(|row| (row.address.as_str(), row.name.as_deref(), row.on))
            .collect();
        assert_eq!(
            people,
            [
                ("ana@example.org", Some("Ana"), true),
                ("ben@example.org", Some("Ben"), true)
            ]
        );
    }

    #[test]
    fn a_persons_name_is_the_newest_the_user_wrote_never_the_senders() {
        let found = found(vec![
            sent(1, "Ana <ana@example.org>"),
            sent(2, "Ana Bell <ana@example.org>"),
            received(3, "Your Bank <ana@example.org>", true),
            received(4, "Nameless <ben@example.org>", true),
            sent(5, "ben@example.org"),
        ]);
        let name = |address: &str| {
            let row = found.people.iter().find(|row| row.address == address);
            row.expect("suggested").name.clone()
        };
        assert_eq!(name("ana@example.org"), Some("Ana Bell".to_string()));
        assert_eq!(name("ben@example.org"), None);
    }

    #[test]
    fn a_name_that_would_earn_a_warning_is_left_out() {
        let found = found(vec![sent(1, "PayPal <pay@example.org>")]);
        assert_eq!(found.people.len(), 1);
        assert_eq!(found.people[0].name, None);
    }

    #[test]
    fn known_people_are_not_suggested_again() {
        let mut settings = Settings::default();
        settings.know("ana@example.org").expect("an address");
        let found = found_with(&settings, vec![sent(1, "Ana <ana@example.org>")]);
        assert_eq!(found.people, []);
    }

    #[test]
    fn unsubscribe_requests_make_nobody_known() {
        let mut request = sent(1, "leave@news.example");
        request.subject = "Unsubscribe".into();
        assert_eq!(found(vec![request]).people, []);
    }

    #[test]
    fn organizations_are_checked_only_when_opened_and_without_a_warning() {
        let mut messages = Vec::new();
        for index in 0..5 {
            messages.push(received(10 + index, "Shop <news@mail.shop.example>", true));
            messages.push(received(20 + index, "Loud <loud@loud.example>", false));
            messages.push(received(30 + index, "Rare <rare@rare.example>", index < 2));
            messages.push(received(40 + index, "PayPal <pay@pretend.example>", true));
            messages.push(received(50 + index, "Pal <pal@gmail.com>", true));
        }
        messages.push(received(60, "Once <once@once.example>", true));
        let mut rows: Vec<_> = found(messages)
            .organizations
            .into_iter()
            .map(|row| (row.domain, row.on, row.note))
            .collect();
        rows.sort();
        assert_eq!(
            rows,
            [
                (
                    "loud.example".to_string(),
                    false,
                    Some("You have opened none of these")
                ),
                (
                    "pretend.example".to_string(),
                    false,
                    Some("Some of its mail has a warning")
                ),
                (
                    "rare.example".to_string(),
                    false,
                    Some("You have opened few of these")
                ),
                ("shop.example".to_string(), true, None),
            ]
        );
    }

    #[test]
    fn likely_spam_starts_unchecked_and_says_why() {
        let found = found(vec![
            received(1, "PayPal <pay@pretend.example>", false),
            received(2, "Ana <ana@example.org>", false),
        ]);
        assert_eq!(found.spam.len(), 1);
        let row = &found.spam[0];
        assert!(!row.on && row.blocks);
        assert_eq!(row.sender.as_deref(), Some("pay@pretend.example"));
        assert!(row.reasons[0].contains("PayPal"));
        assert_eq!(found.chosen().junk, []);
    }

    #[test]
    fn mail_forging_a_known_or_own_address_is_junked_without_blocking_it() {
        let mut settings = Settings::default();
        settings.know("boss@example.com").expect("an address");
        let mut own = sent(1, "ana@example.org");
        own.receipt = Some(Receipt::Authenticated);
        let mut messages = vec![own];
        for (id, from) in [(2, "boss@example.com"), (3, "me@example.com")] {
            let mut forged = received(id, from, false);
            forged.receipt = Some(Receipt::Unauthenticated);
            messages.push(forged);
        }
        let mut found = found_with(&settings, messages);
        found.spam.iter_mut().for_each(|row| row.on = true);
        let junk = found.chosen().junk;
        assert_eq!(junk.len(), 2);
        assert!(junk.iter().all(|junked| junked.block.is_none()));
    }

    #[test]
    fn screens_with_nothing_to_show_are_passed_over_both_ways() {
        let mut setup = Setup::default();
        setup.forward();
        assert_eq!(setup.step, Step::Permission);
        setup.review(found(vec![received(
            1,
            "PayPal <pay@pretend.example>",
            false,
        )]));
        assert_eq!(setup.step, Step::Spam);
        setup.forward();
        assert_eq!(setup.step, Step::Finish);
        setup.back();
        setup.back();
        assert_eq!(setup.step, Step::Permission);
    }

    #[test]
    fn the_summary_counts_what_finish_will_do() {
        let mut found = found(vec![
            sent(1, "Ana <ana@example.org>"),
            sent(2, "ben@example.org"),
            received(3, "PayPal <pay@pretend.example>", false),
            received(4, "PayPal <pay@pretend.example>", false),
        ]);
        found.spam.iter_mut().for_each(|row| row.on = true);
        assert_eq!(
            summary(&found.chosen()),
            [
                "2 people added to Known senders, 1 with a name",
                "2 conversations moved to Junk, and 1 sender blocked"
            ]
        );
    }
}
