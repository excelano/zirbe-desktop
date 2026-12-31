// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::cell::RefCell;
use std::collections::{BTreeSet, HashMap};
use std::time::Duration;

use chrono::{Local, NaiveDate};
use eframe::egui::text::LayoutJob;
use eframe::egui::{
    self, Align, Align2, Color32, CornerRadius, FontId, Layout, Rect, Response, RichText, Sense,
    TextFormat, Ui, UiBuilder, Vec2, pos2, vec2,
};
use zirbe_store::{
    Account, CardState, Conversation, Group, Message, Method, Moment, Person, Verdict, Warning,
    address_domain, by_name, shown_address, shown_host, shown_name,
};

use crate::audio::{self, Sound};
use crate::contacts::Faces;
use crate::dates;
use crate::file_panel;
use crate::fonts;
use crate::list;
use crate::media::{is_audio, is_video};
use crate::page::Marks;
use crate::palette::Palette;
use crate::sender_panel::{self, Act};
use crate::settings::Settings;
use crate::system::Clock;
use crate::trust::{self, Trust, known_for_images};
use crate::web_bubble::{self, Look, Shown, WebBubble};

const GAP_FOR_A_TIME: i64 = 60 * 60;
const PADDING: Vec2 = vec2(12.0, 8.0);
const EDGE: f32 = 12.0;
const AVATAR: f32 = 30.0;
const CHIP: f32 = 26.0;
const CHIP_GAP: f32 = 4.0;
const CONTROLS: f32 = 20.0;
const CONTROL_GAP: f32 = 12.0;
pub const WEB_VIEW: &str = "🌐 Web View";
const SEEN_HEIGHT: f32 = 48.0;
pub const SHOW_IMAGES: &str = "👁 Show Images";
const SHOW_QUOTED: &str = "Show quoted text";
const HIDE_QUOTED: &str = "Hide quoted text";
const SIGNATURE: &str = "Signature";

pub enum Choice {
    Web { images: bool },
    Open(usize),
    Save(usize),
    Play(usize),
    Seek(usize, f32),
    ReplyTo,
    Forward,
    Copy,
    Quoted,
    React(&'static str),
    Join(String),
    OpenInCalendar,
    Sender(Act),
    Link(String),
}

pub const REACTIONS: [&str; 6] = ["👍", "👎", "❤", "😂", "‼", "❓"];
const THUMB: f32 = 240.0;
const PLAYER: f32 = 280.0;

pub enum Thumb {
    Loading,
    Ready {
        texture: egui::TextureHandle,
        links: Vec<String>,
    },
    Failed,
}

pub fn thumb_key(message: &Message, index: usize) -> String {
    format!("{}#{index}", key_of(message))
}

fn is_image(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    [".png", ".jpg", ".jpeg", ".gif", ".webp", ".bmp"]
        .iter()
        .any(|extension| lower.ends_with(extension))
}

pub fn key_of(message: &Message) -> String {
    message
        .message_id
        .clone()
        .unwrap_or_else(|| format!("{}:{}", message.mailbox, message.uid))
}

pub struct View<'a> {
    pub settings: &'a Settings,
    pub expanded: &'a HashMap<String, String>,
    pub thumbs: &'a HashMap<String, Thumb>,
    pub wanted: &'a RefCell<Vec<(Message, usize)>>,
    pub seen: &'a RefCell<Vec<Message>>,
    pub pending: Option<(&'a str, &'a str)>,
    pub clock: Clock,
    pub found: &'a [usize],
    pub current: Option<usize>,
    pub scroll: bool,
    pub faces: &'a Faces,
    pub sound: Option<Sound<'a>>,
    pub hearing: Option<&'a str>,
    pub web: Option<&'a RefCell<WebBubble>>,
    pub trust: &'a Trust,
    pub raised: &'a Raised,
}

#[derive(Clone, Copy, PartialEq)]
enum Mark {
    Plain,
    Found,
    Current { scroll: bool },
}

struct Style<'a> {
    widest: f32,
    palette: &'a Palette,
    settings: &'a Settings,
    expanded: &'a HashMap<String, String>,
    faces: &'a Faces,
    sound: Option<&'a Sound<'a>>,
    clock: Clock,
    hearing: Option<&'a str>,
    raised: &'a Raised,
    account: &'a str,
    trust: &'a Trust,
}

fn reactions_of(
    conversation: &Conversation,
    pending: Option<(&str, &str)>,
    me: &str,
) -> HashMap<String, Vec<String>> {
    let mut latest: HashMap<(String, String), (chrono::DateTime<chrono::Utc>, String)> =
        HashMap::new();
    for message in &conversation.messages {
        let (Some(emoji), Some(target), Some(from)) =
            (&message.reaction, &message.in_reply_to, &message.from)
        else {
            continue;
        };
        let key = (target.clone(), from.address.to_lowercase());
        if latest
            .get(&key)
            .is_none_or(|(date, _)| *date <= message.date)
        {
            latest.insert(key, (message.date, emoji.clone()));
        }
    }
    if let Some((target, emoji)) = pending {
        latest.insert(
            (target.to_string(), me.to_lowercase()),
            (chrono::Utc::now(), emoji.to_string()),
        );
    }
    let mut found: HashMap<String, Vec<String>> = HashMap::new();
    for ((target, _), (_, emoji)) in latest
        .into_iter()
        .filter(|(_, (_, emoji))| !emoji.is_empty())
    {
        found.entry(target).or_default().push(emoji);
    }
    found
}

pub struct Action {
    pub message: Message,
    pub choice: Choice,
}

pub fn show(
    ui: &mut Ui,
    conversation: &Conversation,
    me: &Account,
    today: NaiveDate,
    clock: Clock,
    palette: &Palette,
    view: &View<'_>,
) -> Option<Action> {
    let widest = (ui.available_width() * 0.72).min(560.0);
    let style = Style {
        widest,
        palette,
        settings: view.settings,
        expanded: view.expanded,
        faces: view.faces,
        sound: view.sound.as_ref(),
        clock: view.clock,
        hearing: view.hearing,
        raised: view.raised,
        account: &conversation.account,
        trust: view.trust,
    };
    let reactions = reactions_of(conversation, view.pending, &me.address);
    let mut action = None;
    let group = conversation.members.len() > 1 || conversation.list.is_some();
    let mut previous: Option<&Message> = None;
    let mut people_before: Option<BTreeSet<String>> = None;
    for (index, message) in conversation.messages.iter().enumerate() {
        if message.reaction.is_some() {
            continue;
        }
        let mark = if view.current == Some(index) {
            Mark::Current {
                scroll: view.scroll,
            }
        } else if view.found.contains(&index) {
            Mark::Found
        } else {
            Mark::Plain
        };
        let by_user = |message: &Message| trust::by_user(message, |address| me.owns(address));
        let mine = by_user(message);
        let new_day = previous.is_none_or(|previous| {
            previous.date.with_timezone(&Local).date_naive()
                != message.date.with_timezone(&Local).date_naive()
        });
        let long_pause = previous
            .is_some_and(|previous| (message.date - previous.date).num_seconds() > GAP_FOR_A_TIME);
        if new_day || long_pause {
            ui.add_space(10.0);
            let label = if new_day {
                format!(
                    "{} {}",
                    dates::day(message.date, today),
                    dates::time(message.date, clock)
                )
            } else {
                dates::time(message.date, clock)
            };
            ui.vertical_centered(|ui| {
                ui.label(RichText::new(label).size(11.5).color(palette.secondary));
            });
            ui.add_space(4.0);
        }
        let present = people_of(message, me);
        let mut addressed = None;
        if let Some(before) = people_before.as_ref().filter(|before| **before != present) {
            let names = |addresses: Vec<&String>| -> String {
                addresses
                    .into_iter()
                    .map(|address| {
                        conversation
                            .members
                            .iter()
                            .find(|member| member.is(address))
                            .map_or_else(|| shown_address(address), Person::short)
                    })
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let answers_previous = message.in_reply_to.is_none()
                || message.in_reply_to.as_ref()
                    == previous.and_then(|previous| previous.message_id.as_ref());
            let among_several = before.len() > 1 || present.len() > 1;
            if answers_previous && among_several && conversation.list.is_none() {
                let joined: Vec<&String> = present.difference(before).collect();
                let left: Vec<&String> = before.difference(&present).collect();
                for (who, what) in [(joined, "joined"), (left, "left")] {
                    if !who.is_empty() {
                        ui.add_space(4.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new(format!("{} {what}", names(who)))
                                    .size(11.5)
                                    .italics()
                                    .color(palette.secondary),
                            );
                        });
                    }
                }
            } else if mine && !present.is_empty() {
                addressed = Some(format!("to {}", names(present.iter().collect())));
            }
        }
        people_before = Some(present);
        let same_sender = previous.is_some_and(|previous| {
            by_user(previous) == mine
                && previous
                    .from
                    .as_ref()
                    .map(|from| from.address.to_lowercase())
                    == message
                        .from
                        .as_ref()
                        .map(|from| from.address.to_lowercase())
        }) && !new_day
            && !long_pause;
        let warnings = banner_warnings(conversation, index);
        let notes = if mine { Vec::new() } else { notes(message) };
        let mut act = None;
        if !mine && (!same_sender || !warnings.is_empty() || !notes.is_empty()) {
            let called = match relayed(message) {
                Some((organizer, _)) => Some(format!("{} via", organizer.display())),
                None => message
                    .from
                    .as_ref()
                    .filter(|from| group && from.name.is_some())
                    .map(|from| from.short()),
            };
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.add_space(EDGE + AVATAR + 8.0 + PADDING.x);
                ui.vertical(|ui| {
                    ui.set_max_width(widest);
                    let weighed = Some(&message.warnings[..]);
                    act = about_sender(ui, palette, view.trust, message, warnings, weighed, called);
                });
            });
        }
        if let Some(addressed) = addressed {
            ui.add_space(10.0);
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(EDGE + PADDING.x);
                    ui.label(RichText::new(addressed).size(11.5).color(palette.secondary));
                });
            });
            ui.add_space(2.0);
        } else {
            ui.add_space(if same_sender { 2.0 } else { 6.0 });
        }
        let details = ui.scope_id().with(("details", key_of(message)));
        let avatar = (!mine).then_some(!same_sender || !group);
        let web = view.web.filter(|web| {
            let web = web.borrow();
            !web.maximized
                && !web.as_text
                && !matches!(web.shown, Shown::Failed(_))
                && key_of(&web.message) == key_of(message)
        });
        let (mut choice, shape) = if let Some(web) = web {
            web_bubble_in(ui, message, mine, &style, avatar, mark, web)
        } else if message.card.is_some() {
            let left = ui.cursor().left();
            let top = ui.cursor().top();
            let row = Rect::from_min_max(
                pos2(left + EDGE + AVATAR + 8.0, top),
                pos2(left + ui.available_width() - EDGE, top),
            );
            let around = Around {
                mine,
                shape: row,
                view,
                me,
                palette,
            };
            let chosen = invitation(ui, message, &around, folds_more(message).then_some(details));
            let shape = Rect::from_min_max(row.min, pos2(row.max.x, ui.cursor().top()));
            let open = ui
                .data(|data| data.get_temp::<bool>(details))
                .unwrap_or(false);
            let has_files = !message.shown_attachments().is_empty();
            if open || has_files {
                ui.add_space(4.0);
            }
            if !open && avatar == Some(true) && !is_answer(message) {
                let spot = Rect::from_min_size(
                    pos2(left + EDGE, shape.bottom() - AVATAR),
                    vec2(AVATAR, AVATAR),
                );
                list::avatar(ui, spot, message.from.as_ref(), style.faces);
            }
            if open || has_files {
                let shown = open.then_some(avatar).flatten();
                let (other, _) = bubble(ui, message, mine, &style, shown, mark, !open);
                (chosen.or(other), shape)
            } else {
                (chosen, shape)
            }
        } else if is_bare(message) {
            (None, Rect::from_min_size(ui.cursor().min, Vec2::ZERO))
        } else {
            bubble(ui, message, mine, &style, avatar, mark, false)
        };
        if !message.seen
            && !mine
            && web.is_none()
            && ui.clip_rect().intersect(shape).height() >= shape.height().min(SEEN_HEIGHT)
        {
            view.seen.borrow_mut().push(message.clone());
        }
        if let Some(emojis) = message.message_id.as_ref().and_then(|id| reactions.get(id)) {
            badge(ui, shape, mine, emojis, palette);
        }
        if message.waiting {
            ui.horizontal(|ui| {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.add_space(EDGE + PADDING.x);
                    ui.label(
                        RichText::new("Waiting to send")
                            .size(11.5)
                            .italics()
                            .color(palette.secondary),
                    );
                });
            });
        }
        if message.card.is_none() && message.invite.is_some() {
            let around = Around {
                mine,
                shape,
                view,
                me,
                palette,
            };
            choice = choice.or(invitation(ui, message, &around, None));
        }
        let extra = extras(
            ui,
            message,
            mine,
            shape,
            view,
            &conversation.account,
            palette,
        );
        if let Some(choice) = choice.or(extra).or(act.map(Choice::Sender)) {
            action = Some(Action {
                message: message.clone(),
                choice,
            });
        }
        previous = Some(message);
    }
    ui.add_space(12.0);
    action
}

pub fn sender_line(ui: &mut Ui, palette: &Palette, from: &Person) -> Response {
    ui.add(
        egui::Label::new(
            RichText::new(shown_address(&from.address))
                .size(11.5)
                .color(palette.secondary),
        )
        .selectable(true),
    )
}

fn banner_warnings(conversation: &Conversation, index: usize) -> &[Warning] {
    if conversation.starts_with_context && index == 0 {
        &[]
    } else {
        &conversation.messages[index].warnings
    }
}

fn judged_copy<'a>(
    conversation: &'a Conversation,
    message: &Message,
) -> Option<(&'a Message, &'a [Warning])> {
    let index = conversation
        .messages
        .iter()
        .position(|held| key_of(held) == key_of(message))?;
    Some((
        &conversation.messages[index],
        banner_warnings(conversation, index),
    ))
}

pub fn email_sender(
    ui: &mut Ui,
    palette: &Palette,
    conversation: &Conversation,
    message: &Message,
    me: Option<&Account>,
    trust: &Trust,
) -> Option<Act> {
    let judged = judged_copy(conversation, message);
    let message = judged.map_or(message, |(judged, _)| judged);
    if me.is_some_and(|me| trust::by_user(message, |address| me.owns(address))) {
        return None;
    }
    ui.add_space(6.0);
    let banner = judged.map_or(&[][..], |(_, banner)| banner);
    let weighed = judged.map(|(judged, _)| &judged.warnings[..]);
    about_sender(ui, palette, trust, message, banner, weighed, None)
}

fn about_sender(
    ui: &mut Ui,
    palette: &Palette,
    trust: &Trust,
    message: &Message,
    warnings: &[Warning],
    weighed: Option<&[Warning]>,
    called: Option<String>,
) -> Option<Act> {
    let mut act = None;
    if !warnings.is_empty() {
        banner(ui, palette, warnings);
        ui.add_space(4.0);
    }
    ui.horizontal(|ui| {
        if let Some(called) = called {
            ui.label(RichText::new(called).size(11.5).color(palette.secondary));
        }
        match &message.from {
            Some(from) => {
                sender_line(ui, palette, from).on_hover_ui(|ui| {
                    act = sender_panel::show(ui, palette, from, weighed, trust);
                });
            }
            None => {
                ui.label(RichText::new("Unknown").size(11.5).color(palette.secondary));
            }
        }
    });
    for note in notes(message) {
        ui.label(RichText::new(note).size(11.5).color(palette.secondary));
    }
    act
}

fn banner(ui: &mut Ui, palette: &Palette, warnings: &[Warning]) {
    egui::Frame::new()
        .fill(palette.failure.gamma_multiply(0.06))
        .stroke(egui::Stroke::new(1.0, palette.failure))
        .corner_radius(8)
        .inner_margin(egui::Margin::symmetric(10, 6))
        .show(ui, |ui| {
            for warning in warnings {
                ui.label(
                    RichText::new(warning.text())
                        .size(12.5)
                        .color(palette.failure),
                );
            }
        });
}

fn notes(message: &Message) -> Vec<String> {
    let sender = message
        .from
        .as_ref()
        .map(|from| address_domain(&from.address));
    let elsewhere: Vec<String> = message
        .reply_to
        .iter()
        .filter(|person| Some(address_domain(&person.address)) != sender)
        .map(|person| shown_address(&person.address))
        .collect();
    let mut notes = Vec::new();
    if !elsewhere.is_empty() {
        notes.push(format!("Replies go to {}", elsewhere.join(", ")));
    }
    if message.first_from {
        notes.push("First message from this address".to_string());
    }
    notes
}

fn people_of(message: &Message, me: &Account) -> BTreeSet<String> {
    message
        .from
        .iter()
        .chain(&message.to)
        .chain(&message.cc)
        .filter(|person| !me.owns(&person.address))
        .map(|person| person.address.to_lowercase())
        .collect()
}

fn content(
    message: &Message,
    full: Option<&String>,
    hearing: bool,
    color: Color32,
    wrap: f32,
) -> LayoutJob {
    let mut job = LayoutJob::default();
    let body = full.unwrap_or(&message.text).trim();
    let mut add = |text: &str, size: f32, color: Color32, italics: bool| {
        if !job.text.is_empty() {
            job.append("\n", 0.0, TextFormat::simple(fonts::written(size), color));
        }
        job.append(
            text,
            0.0,
            TextFormat {
                font_id: fonts::written(size),
                color,
                italics,
                ..TextFormat::default()
            },
        );
    };
    let transcript = message
        .transcript
        .as_deref()
        .map(str::trim)
        .filter(|transcript| !transcript.is_empty());
    if !body.is_empty() {
        add(body, 14.0, color, false);
    } else if let Some(transcript) = transcript {
        add(transcript, 14.0, color, true);
    } else if hearing {
        add("Transcribing…", 12.5, color.gamma_multiply(0.75), true);
    } else if message.shown_attachments().is_empty() {
        add("No text", 14.0, color.gamma_multiply(0.7), true);
    }
    if message.partial {
        add(
            "Large message: only the first part was downloaded",
            11.5,
            color.gamma_multiply(0.75),
            true,
        );
    }
    job.wrap.max_width = wrap;
    job
}

pub type Raised = HashMap<(String, String, usize), Verdict>;

pub fn raised_key(account: &str, message: &Message, index: usize) -> (String, String, usize) {
    let held = match (message.uid, &message.message_id) {
        (0, Some(id)) => format!("id {id}"),
        (0, None) => format!("unsynced {} {}", message.date.to_rfc3339(), message.subject),
        (uid, _) => format!("uid {uid} {}", message.mailbox),
    };
    (account.to_string(), held, index)
}

pub fn verdict(raised: &Raised, account: &str, message: &Message, index: usize) -> Verdict {
    raised
        .get(&raised_key(account, message, index))
        .cloned()
        .unwrap_or_else(|| {
            let name = message.attachments.get(index).map_or("", String::as_str);
            by_name(name, message.attachment_type(index))
        })
}

pub fn chip_label(name: &str, verdict: &Verdict) -> String {
    let mark = match verdict.group {
        Group::Program => "⛔",
        Group::Risky => "⚠",
        Group::WebPage | Group::Ordinary => "📎",
    };
    format!("{mark} {}", shown_name(name))
}

pub fn chip_color(verdict: &Verdict, color: Color32, palette: &Palette) -> Color32 {
    match verdict.group {
        Group::Program => palette.failure,
        Group::Risky => palette.warning,
        Group::WebPage | Group::Ordinary => color,
    }
}

pub fn attachment_button(
    name: &str,
    verdict: &Verdict,
    color: Color32,
    palette: &Palette,
) -> egui::Button<'static> {
    let color = chip_color(verdict, color, palette);
    egui::Button::new(
        RichText::new(chip_label(name, verdict))
            .size(13.0)
            .color(color),
    )
    .fill(color.gamma_multiply(0.12))
    .corner_radius(10.0)
    .truncate()
}

pub fn chip_hint(name: &str, verdict: &Verdict) -> String {
    let hint = match verdict.group {
        Group::Program => format!("{} {}", verdict.text(), file_panel::PROGRAMS),
        Group::Risky => format!("{} Click to open, right-click to save", verdict.text()),
        Group::WebPage | Group::Ordinary => "Click to open, right-click to save".into(),
    };
    match zirbe_store::hidden_type(name) {
        Some(hidden) => format!("{hidden} {hint}"),
        None => hint,
    }
}

pub fn attachment_choice(
    chip: &egui::Response,
    name: &str,
    index: usize,
    verdict: &Verdict,
) -> Option<Choice> {
    let chip = chip.clone().on_hover_text(chip_hint(name, verdict));
    file_menu(&chip, index).or(chip.clicked().then_some(Choice::Open(index)))
}

fn file_menu(chip: &egui::Response, index: usize) -> Option<Choice> {
    let mut chosen = None;
    chip.context_menu(|ui| {
        if ui.button("Open").clicked() {
            chosen = Some(Choice::Open(index));
        }
        if ui.button("Save As…").clicked() {
            chosen = Some(Choice::Save(index));
        }
    });
    chosen
}

fn player(
    ui: &mut Ui,
    spot: Rect,
    name: &str,
    index: usize,
    sound: Option<&Sound<'_>>,
    color: Color32,
) -> Option<Choice> {
    ui.painter()
        .rect_filled(spot, CornerRadius::same(10), color.gamma_multiply(0.12));
    let row = ui
        .interact(
            spot,
            ui.scope_id().with(("player", name, index)),
            Sense::click(),
        )
        .on_hover_text(format!(
            "{}: click to play, right-click to open or save",
            shown_name(name)
        ));
    let mut chosen = file_menu(&row, index).or(row.clicked().then_some(Choice::Play(index)));
    let symbol = match sound {
        Some(sound) if sound.loading => "…",
        Some(sound) if sound.playing => "⏸",
        _ => "▶",
    };
    let button = Rect::from_min_size(spot.min, vec2(CHIP + 4.0, CHIP));
    let play = egui::Button::new(RichText::new(symbol).size(14.0).color(color)).frame(false);
    if ui.put(button, play).clicked() {
        chosen = Some(Choice::Play(index));
    }
    let position = sound.map_or(Duration::ZERO, |sound| sound.position);
    let duration = sound.and_then(|sound| sound.duration);
    let time = match duration {
        Some(duration) => format!("{} / {}", audio::clock(position), audio::clock(duration)),
        None if position > Duration::ZERO => audio::clock(position),
        None => shown_name(name),
    };
    let time_width = label_width(ui, &time, color).min(spot.width() * 0.5);
    let time_rect = Rect::from_min_max(
        pos2(spot.right() - time_width - PADDING.x, spot.top()),
        pos2(spot.right() - PADDING.x, spot.bottom()),
    );
    ui.put(
        time_rect,
        egui::Label::new(
            RichText::new(time)
                .size(12.0)
                .color(color.gamma_multiply(0.85)),
        )
        .truncate()
        .selectable(false),
    );
    let bar = Rect::from_min_max(
        pos2(button.right() + 2.0, spot.center().y - 2.0),
        pos2(time_rect.left() - PADDING.x, spot.center().y + 2.0),
    );
    if bar.width() > 8.0 {
        let fraction = duration
            .filter(|duration| !duration.is_zero())
            .map_or(0.0, |duration| {
                (position.as_secs_f32() / duration.as_secs_f32()).min(1.0)
            });
        let painter = ui.painter();
        painter.rect_filled(bar, CornerRadius::same(2), color.gamma_multiply(0.3));
        let mut done = bar;
        done.max.x = bar.left() + bar.width() * fraction;
        painter.rect_filled(done, CornerRadius::same(2), color);
        let seek = ui.interact(
            bar.expand2(vec2(0.0, 8.0)),
            ui.scope_id().with(("seek", name, index)),
            Sense::click(),
        );
        if seek.clicked()
            && let Some(pointer) = seek.interact_pointer_pos()
        {
            chosen = Some(Choice::Seek(index, (pointer.x - bar.left()) / bar.width()));
        }
    }
    chosen
}

fn label_width(ui: &Ui, text: &str, color: Color32) -> f32 {
    ui.fonts_mut(|fonts| {
        fonts
            .layout_no_wrap(text.to_string(), FontId::proportional(13.0), color)
            .size()
            .x
    })
}

fn badge(ui: &Ui, shape: Rect, mine: bool, emojis: &[String], palette: &Palette) {
    let mut counted: Vec<(String, usize)> = Vec::new();
    for emoji in emojis {
        match counted.iter_mut().find(|(known, _)| known == emoji) {
            Some((_, count)) => *count += 1,
            None => counted.push((emoji.clone(), 1)),
        }
    }
    let text: String = counted
        .iter()
        .map(|(emoji, count)| {
            if *count > 1 {
                format!("{emoji}{count}")
            } else {
                emoji.clone()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
    let galley = ui
        .painter()
        .layout_no_wrap(text, fonts::written(18.0), palette.text);
    let size = galley.size() + vec2(14.0, 6.0);
    let corner = if mine {
        pos2(shape.left() - size.x * 0.4, shape.top() - size.y * 0.55)
    } else {
        pos2(shape.right() - size.x * 0.6, shape.top() - size.y * 0.55)
    };
    let rect = Rect::from_min_size(corner, size);
    let painter = ui.painter();
    painter.rect_filled(rect, CornerRadius::same(10), palette.field);
    painter.rect_stroke(
        rect,
        CornerRadius::same(10),
        egui::Stroke::new(1.0, palette.separator),
        egui::StrokeKind::Inside,
    );
    painter.galley(rect.min + vec2(7.0, 3.0), galley, palette.text);
}

fn clock_text(naive: chrono::NaiveDateTime, clock: Clock) -> String {
    match clock {
        Clock::TwelveHour => naive.format("%-I:%M %p").to_string(),
        Clock::TwentyFourHour => naive.format("%H:%M").to_string(),
    }
}

fn dated(naive: chrono::NaiveDateTime, clock: Clock) -> String {
    format!("{} {}", naive.format("%a %-d %b"), clock_text(naive, clock))
}

fn when(moment: &Moment, clock: Clock) -> String {
    match moment {
        Moment::At(at) => dated(at.with_timezone(&Local).naive_local(), clock),
        Moment::Day(date) => date.format("%a %-d %b").to_string(),
        Moment::Floating(naive) => dated(*naive, clock),
    }
}

fn span(start: &Moment, end: Option<&Moment>, clock: Clock) -> String {
    let Some(end) = end else {
        return when(start, clock);
    };
    match (start, end) {
        (Moment::Day(first), Moment::Day(after)) => {
            let last = *after - chrono::Duration::days(1);
            if last <= *first {
                when(start, clock)
            } else {
                format!(
                    "{} – {}",
                    when(start, clock),
                    when(&Moment::Day(last), clock)
                )
            }
        }
        (Moment::At(first), Moment::At(last)) => {
            let (first, last) = (
                first.with_timezone(&Local).naive_local(),
                last.with_timezone(&Local).naive_local(),
            );
            if first.date() == last.date() {
                format!("{} – {}", dated(first, clock), clock_text(last, clock))
            } else {
                format!("{} – {}", dated(first, clock), dated(last, clock))
            }
        }
        (Moment::Floating(first), Moment::Floating(last)) if first.date() == last.date() => {
            format!("{} – {}", dated(*first, clock), clock_text(*last, clock))
        }
        _ => format!("{} – {}", when(start, clock), when(end, clock)),
    }
}

fn placed(ui: &mut Ui, mine: bool, shape: Rect, width: f32, add: &mut dyn FnMut(&mut Ui)) {
    ui.horizontal(|ui| {
        if mine {
            ui.add_space((shape.right() - ui.min_rect().left() - width).max(0.0));
        } else {
            ui.add_space((shape.left() - ui.min_rect().left()).max(0.0));
        }
        ui.vertical(|ui| add(ui));
    });
}

fn answer_line(message: &Message, mine: bool) -> Option<String> {
    let invite = message.invite.as_ref().filter(|_| is_answer(message))?;
    let sender = message.from.as_ref().map(|from| from.address.as_str());
    let attendee = invite.answer(sender)?;
    let said = match attendee.answer.as_deref().unwrap_or_default() {
        _ if invite.method == Method::Counter => "proposed a new time for",
        "ACCEPTED" => "accepted",
        "DECLINED" => "declined",
        "TENTATIVE" => "said maybe to",
        _ => "answered",
    };
    let who = if mine {
        "You".to_string()
    } else {
        attendee
            .name
            .clone()
            .unwrap_or_else(|| shown_address(&attendee.address))
    };
    let title = message
        .card
        .as_ref()
        .map_or(invite.summary.as_str(), |card| card.title.as_str());
    Some(format!("{who} {said} {title}"))
}

pub fn meeting_line(message: &Message, mine: bool) -> Option<String> {
    let invite = message.invite.as_ref()?;
    if is_answer(message) {
        return answer_line(message, mine);
    }
    let title = message
        .card
        .as_ref()
        .map_or(invite.summary.as_str(), |card| card.title.as_str());
    let cancelling = invite.cancelled || invite.method == Method::Cancel;
    Some(if cancelling {
        format!("Cancelled: {title}")
    } else {
        title.to_string()
    })
}

fn is_bare(message: &Message) -> bool {
    message.invite.is_some() && !folds_more(message) && message.shown_attachments().is_empty()
}

fn folds_more(message: &Message) -> bool {
    !message.text.trim().is_empty()
        || message.transcript.is_some()
        || message.html
        || message.partial
}

fn is_answer(message: &Message) -> bool {
    message
        .invite
        .as_ref()
        .is_some_and(|invite| matches!(invite.method, Method::Reply | Method::Counter))
}

fn relayed(message: &Message) -> Option<(&Person, &Person)> {
    let invite = message.invite.as_ref()?;
    let (organizer, from) = (invite.organizer.as_ref()?, message.from.as_ref()?);
    let known = organizer.is(&from.address)
        || invite
            .attendees
            .iter()
            .any(|attendee| from.is(&attendee.address));
    (!is_answer(message) && !known).then_some((organizer, from))
}

fn details_button(ui: &mut Ui, id: egui::Id, palette: &Palette) {
    let open = ui.data(|data| data.get_temp::<bool>(id)).unwrap_or(false);
    let label = if open { "Hide details" } else { "Details" };
    let button =
        egui::Button::new(RichText::new(label).size(12.5).color(palette.secondary)).frame(false);
    if ui.add(button).clicked() {
        ui.data_mut(|data| data.insert_temp(id, !open));
    }
}

struct Around<'a> {
    mine: bool,
    shape: Rect,
    view: &'a View<'a>,
    me: &'a Account,
    palette: &'a Palette,
}

fn invitation(
    ui: &mut Ui,
    message: &Message,
    around: &Around<'_>,
    details: Option<egui::Id>,
) -> Option<Choice> {
    let Around {
        mine,
        shape,
        view,
        me,
        palette,
    } = *around;
    let invite = message.invite.as_ref()?;
    let mut chosen = None;
    let menu = (
        view.expanded.get(&key_of(message)),
        known_for_images(view.settings, message, view.trust),
    );
    ui.add_space(4.0);
    if is_answer(message) {
        if let Some(text) = answer_line(message, mine) {
            ui.vertical_centered(|ui| {
                let line = ui.add(
                    egui::Label::new(
                        RichText::new(text)
                            .size(11.5)
                            .italics()
                            .color(palette.secondary),
                    )
                    .sense(Sense::click()),
                );
                if let Some(id) = details.filter(|_| message.card.is_some()) {
                    details_button(ui, id, palette);
                    let folded = !ui.data(|data| data.get_temp::<bool>(id)).unwrap_or(false);
                    message_menu(&line, message, menu, folded, &mut chosen);
                }
            });
        }
        return chosen;
    }
    let card = message.card.as_ref();
    let state = card.map(|card| card.state);
    let cancelling = invite.cancelled || invite.method == Method::Cancel;
    let live = state == Some(CardState::Live);
    let heading = match state {
        Some(CardState::Replaced) => Some(("Replaced by a later update", palette.secondary)),
        Some(CardState::Cancelled) => Some(("Cancelled", palette.failure)),
        Some(CardState::Live) if cancelling => Some(("Cancelled", palette.failure)),
        Some(CardState::Live) if invite.method == Method::Publish => {
            Some(("Event", palette.secondary))
        }
        Some(CardState::Live) if card.is_some_and(|card| card.updated) => {
            Some(("Updated", palette.accent))
        }
        _ => None,
    };
    let title = card.map_or(invite.summary.as_str(), |card| card.title.as_str());
    placed(ui, mine, shape, 320.0, &mut |ui| {
        let area = ui.scope_builder(UiBuilder::new().sense(Sense::click()), |ui| {
            egui::Frame::new()
                .fill(palette.field)
                .stroke(egui::Stroke::new(1.0, palette.separator))
                .corner_radius(12.0)
                .inner_margin(egui::Margin::same(10))
                .show(ui, |ui| {
                    ui.set_width(300.0);
                    if let Some((text, color)) = heading {
                        ui.label(RichText::new(text).size(11.5).strong().color(color));
                    }
                    ui.label(RichText::new(title).size(14.0).strong().color(palette.text));
                    if live && invite.method == Method::Publish && invite.more_events > 0 {
                        ui.label(
                            RichText::new(format!("and {} more", invite.more_events))
                                .size(12.0)
                                .color(palette.secondary),
                        );
                    }
                    if let Some(start) = &invite.start {
                        ui.label(
                            RichText::new(span(start, invite.end.as_ref(), view.clock))
                                .size(12.5)
                                .color(palette.text),
                        );
                    }
                    if !invite.location.is_empty() {
                        ui.label(
                            RichText::new(&invite.location)
                                .size(12.0)
                                .color(palette.secondary),
                        );
                    }
                    if let Some(organizer) = &invite.organizer {
                        let from = match relayed(message) {
                            Some((_, sender)) => {
                                format!(
                                    "{} via {}",
                                    organizer.display(),
                                    shown_address(&sender.address)
                                )
                            }
                            None => organizer.display(),
                        };
                        ui.label(
                            RichText::new(format!("From {from}"))
                                .size(12.0)
                                .color(palette.secondary),
                        );
                    }
                    if let Some(card) = card {
                        if let Some(alias) = &card.invited_as {
                            ui.label(
                                RichText::new(format!("To {alias}"))
                                    .size(12.0)
                                    .color(palette.secondary),
                            );
                        }
                        let said = card.mine.as_ref().and_then(|mine| {
                            let said = match mine.answer.as_str() {
                                "ACCEPTED" => "You accepted",
                                "DECLINED" => "You declined",
                                "TENTATIVE" => "You said maybe",
                                "DELEGATED" => "You delegated it",
                                _ => return None,
                            };
                            Some(if mine.address.eq_ignore_ascii_case(me.address.trim()) {
                                said.to_string()
                            } else {
                                format!("{said} as {}", mine.address)
                            })
                        });
                        if let Some(said) = said.filter(|_| live && !cancelling) {
                            ui.label(RichText::new(said).size(12.5).strong().color(palette.text));
                        }
                    }
                    if live {
                        ui.horizontal(|ui| {
                            if let Some(link) = &invite.join
                                && !cancelling
                                && ui.button("Join").on_hover_text(link).clicked()
                            {
                                chosen = Some(Choice::Join(link.clone()));
                            }
                            let label = if invite.method == Method::Publish {
                                "Add to Calendar"
                            } else {
                                "Open in Calendar"
                            };
                            if ui.button(label).clicked() {
                                chosen = Some(Choice::OpenInCalendar);
                            }
                        });
                    }
                    if let Some(id) = details {
                        details_button(ui, id, palette);
                    }
                });
        });
        if let Some(id) = details {
            let folded = !ui.data(|data| data.get_temp::<bool>(id)).unwrap_or(false);
            message_menu(&area.response, message, menu, folded, &mut chosen);
        }
    });
    chosen
}

fn extras(
    ui: &mut Ui,
    message: &Message,
    mine: bool,
    shape: Rect,
    view: &View<'_>,
    account: &str,
    palette: &Palette,
) -> Option<Choice> {
    let mut chosen = None;
    let place = |ui: &mut Ui, width: f32, add: &mut dyn FnMut(&mut Ui)| {
        placed(ui, mine, shape, width, add);
    };
    let images: Vec<(usize, &String)> = message
        .attachments
        .iter()
        .enumerate()
        .filter(|(_, name)| is_image(name) || is_video(name))
        .collect();
    if images.is_empty() || (message.uid == 0 && message.message_id.is_none()) {
        return chosen;
    }
    ui.add_space(4.0);
    let mut wanted = view.wanted.borrow_mut();
    let width = images.len() as f32 * (THUMB + 6.0);
    place(ui, width.min(THUMB * 2.0 + 6.0), &mut |ui| {
        ui.horizontal_wrapped(|ui| {
            ui.set_max_width(THUMB * 2.0 + 12.0);
            for (index, name) in &images {
                let verdict = verdict(view.raised, account, message, *index);
                match view.thumbs.get(&thumb_key(message, *index)) {
                    Some(Thumb::Ready { texture, links }) => {
                        let choice = ui
                            .vertical(|ui| {
                                let opened = thumbnail(ui, texture, name, *index, &verdict);
                                let followed = qr_chips(ui, message, links, view, palette);
                                opened.or(followed)
                            })
                            .inner;
                        if choice.is_some() {
                            chosen = choice;
                        }
                    }
                    Some(Thumb::Loading) => {
                        ui.add_sized(vec2(THUMB * 0.5, THUMB * 0.35), egui::Spinner::new());
                    }
                    Some(Thumb::Failed) => {}
                    None => {
                        if ui.is_rect_visible(shape.expand(400.0)) {
                            wanted.push((message.clone(), *index));
                        }
                        ui.add_sized(vec2(THUMB * 0.5, THUMB * 0.35), egui::Spinner::new());
                    }
                }
            }
        });
    });
    chosen
}

fn thumbnail(
    ui: &mut Ui,
    texture: &egui::TextureHandle,
    name: &str,
    index: usize,
    verdict: &Verdict,
) -> Option<Choice> {
    let size = texture.size_vec2();
    let scale = (THUMB / size.x.max(size.y)).min(1.0);
    let image = egui::Image::new((texture.id(), size * scale))
        .corner_radius(10.0)
        .sense(Sense::click());
    let response = ui.add(image).on_hover_text(format!(
        "{}: click to open, right-click to save",
        shown_name(name)
    ));
    if is_video(name) {
        let center = response.rect.center();
        let painter = ui.painter();
        painter.circle_filled(center, 22.0, Color32::from_black_alpha(150));
        painter.text(
            center + vec2(2.0, 0.0),
            Align2::CENTER_CENTER,
            "▶",
            FontId::proportional(20.0),
            Color32::WHITE,
        );
    }
    attachment_choice(&response, name, index, verdict)
}

fn chip(link: &str, marks: &Marks) -> Option<(String, bool)> {
    let judged = marks.judge(link, "")?;
    Some((shown_host(&judged.host), judged.opens_at_once()))
}

fn qr_chips(
    ui: &mut Ui,
    message: &Message,
    links: &[String],
    view: &View<'_>,
    palette: &Palette,
) -> Option<Choice> {
    if links.is_empty() {
        return None;
    }
    let marks = Marks::new(view.settings, Some(message), view.trust);
    let mut chosen = None;
    for link in links {
        let Some((host, opens)) = chip(link, &marks) else {
            continue;
        };
        let color = if opens { palette.text } else { palette.failure };
        let chip = ui
            .add(egui::Button::new(
                RichText::new(format!("⧉ {host}")).color(color),
            ))
            .on_hover_text("A web address read from a QR code in this image");
        if chip.clicked() {
            chosen = Some(Choice::Link(link.clone()));
        }
    }
    chosen
}

fn message_menu(
    area: &egui::Response,
    message: &Message,
    (full, images_by_default): (Option<&String>, bool),
    folded: bool,
    chosen: &mut Option<Choice>,
) {
    area.context_menu(|ui| {
        if message.message_id.is_some() && message.uid != 0 {
            ui.horizontal(|ui| {
                for emoji in REACTIONS {
                    if ui
                        .button(RichText::new(emoji).font(fonts::written(16.0)))
                        .clicked()
                    {
                        *chosen = Some(Choice::React(emoji));
                        ui.close();
                    }
                }
            });
            ui.separator();
        }
        let mut item = |ui: &mut Ui, label: &str, choice: Choice| {
            if ui.button(label).clicked() {
                *chosen = Some(choice);
                ui.close();
            }
        };
        item(ui, "Reply to This Message", Choice::ReplyTo);
        item(ui, "Forward…", Choice::Forward);
        item(ui, "Copy Text", Choice::Copy);
        if message.html && folded {
            item(
                ui,
                "Web View",
                Choice::Web {
                    images: images_by_default,
                },
            );
            item(ui, "Web View with Images", Choice::Web { images: true });
        }
        if message.quoted && !folded {
            let quoted = if full.is_some() {
                "Hide Quoted Text"
            } else {
                "Show Quoted Text"
            };
            item(ui, quoted, Choice::Quoted);
        }
    });
}

fn outline(ui: &Ui, shape: Rect, mark: Mark, palette: &Palette) {
    let stroke = match mark {
        Mark::Plain => return,
        Mark::Found => egui::Stroke::new(1.5, palette.flag.gamma_multiply(0.6)),
        Mark::Current { scroll } => {
            if scroll {
                ui.scroll_to_rect(shape, Some(Align::Center));
            }
            egui::Stroke::new(2.5, palette.flag)
        }
    };
    ui.painter().rect_stroke(
        shape.expand(2.0),
        CornerRadius::same(18),
        stroke,
        egui::StrokeKind::Outside,
    );
}

fn web_bubble_in(
    ui: &mut Ui,
    message: &Message,
    mine: bool,
    style: &Style<'_>,
    avatar: Option<bool>,
    mark: Mark,
    web: &RefCell<WebBubble>,
) -> (Option<Choice>, Rect) {
    let palette = style.palette;
    let (fill, tone) = if mine {
        (palette.accent, palette.on_accent.gamma_multiply(0.85))
    } else {
        (palette.received, palette.secondary)
    };
    let images_by_default = known_for_images(style.settings, message, style.trust);
    let full = ui.available_width();
    let room = (full - 2.0 * EDGE - AVATAR - 8.0 - 2.0 * PADDING.x).max(120.0);
    let mut bubble = web.borrow_mut();
    let mark = match mark {
        Mark::Current { scroll } => Mark::Current {
            scroll: scroll && !matches!(bubble.shown, Shown::Ready { .. }),
        },
        mark => mark,
    };
    let width = bubble.width(room);
    let origin = ui.cursor().min;
    let left = if mine {
        origin.x + full - EDGE - width - 2.0 * PADDING.x
    } else {
        origin.x + EDGE + AVATAR + 8.0
    };
    let id = ui.scope_id().with(("web bubble", key_of(message)));
    let mut chosen = None;
    if let Some(shape) = ui.data(|data| data.get_temp::<Rect>(id)) {
        let area = ui
            .interact(shape, id.with("menu"), Sense::click())
            .on_hover_text(dates::stamp(message.date, style.clock));
        message_menu(&area, message, (None, images_by_default), true, &mut chosen);
    }
    let background = ui.painter().add(egui::Shape::Noop);
    let inner = Rect::from_min_size(
        pos2(left + PADDING.x, origin.y + PADDING.y),
        vec2(width, f32::MAX / 4.0),
    );
    let look = Look {
        text: if mine {
            palette.on_accent
        } else {
            palette.text
        },
        tone,
        mine,
        palette,
        settings: style.settings,
        raised: style.raised,
    };
    let drawn = ui.scope_builder(
        UiBuilder::new()
            .max_rect(inner)
            .layout(Layout::top_down(Align::Min)),
        |ui| {
            ui.set_width(width);
            web_bubble::draw(ui, &mut bubble, room, &look)
        },
    );
    if let Some(page) = &drawn.inner {
        message_menu(page, message, (None, images_by_default), true, &mut chosen);
    }
    let drawn = drawn.response.rect;
    let shape = Rect::from_min_max(
        pos2(left, origin.y),
        pos2(left + width + 2.0 * PADDING.x, drawn.bottom() + PADDING.y),
    );
    ui.painter().set(
        background,
        egui::epaint::RectShape::filled(shape, CornerRadius::same(16), fill),
    );
    ui.data_mut(|data| data.insert_temp(id, shape));
    ui.add_space(PADDING.y);
    outline(ui, shape, mark, palette);
    if avatar == Some(true) {
        let spot = Rect::from_min_size(
            pos2(origin.x + EDGE, shape.bottom() - AVATAR),
            vec2(AVATAR, AVATAR),
        );
        list::avatar(ui, spot, message.from.as_ref(), style.faces);
    }
    (chosen, shape)
}

fn bubble(
    ui: &mut Ui,
    message: &Message,
    mine: bool,
    style: &Style<'_>,
    avatar: Option<bool>,
    mark: Mark,
    folded: bool,
) -> (Option<Choice>, Rect) {
    let palette = style.palette;
    let images_by_default = known_for_images(style.settings, message, style.trust);
    let (fill, color) = if mine {
        (palette.accent, palette.on_accent)
    } else {
        (palette.received, palette.text)
    };
    let tone = if mine {
        palette.on_accent.gamma_multiply(0.85)
    } else {
        palette.secondary
    };
    let inner = style.widest - 2.0 * PADDING.x;
    let full = style.expanded.get(&key_of(message));
    let hearing = style.hearing == Some(key_of(message).as_str());
    let job = content(message, full, hearing, color, inner);
    let has_text = !folded && !job.text.is_empty();
    let galley = ui.fonts_mut(|fonts| fonts.layout_job(job.clone()));
    let text = if has_text { galley.size() } else { Vec2::ZERO };
    let separate_images = !images_by_default;
    let html = message.html && !folded;
    let controls_width = if !html {
        0.0
    } else if separate_images {
        label_width(ui, WEB_VIEW, tone) + label_width(ui, SHOW_IMAGES, tone) + 3.0 * CONTROL_GAP
    } else {
        label_width(ui, WEB_VIEW, tone)
    };
    let controls_height = if html { CONTROLS + CHIP_GAP } else { 0.0 };
    let fold = (message.quoted && has_text).then_some(if full.is_some() {
        HIDE_QUOTED
    } else {
        SHOW_QUOTED
    });
    let fold_height = if fold.is_some() {
        CONTROLS + CHIP_GAP
    } else {
        0.0
    };
    let fold_width = fold.map_or(0.0, |label| label_width(ui, label, tone));
    let signature = message
        .signature
        .as_ref()
        .filter(|_| has_text && full.is_none());
    let signature_id = ui
        .scope_id()
        .with(("signature", message.uid, &message.message_id));
    let signed = signature
        .filter(|_| ui.data(|data| data.get_temp(signature_id).unwrap_or(false)))
        .map(|text| {
            ui.painter()
                .layout(text.clone(), fonts::written(12.5), tone, inner)
        });
    let signed_size = signed.as_ref().map_or(Vec2::ZERO, |signed| signed.size());
    let signature_width = signature.map_or(0.0, |_| label_width(ui, SIGNATURE, tone));
    let signature_height = match (&signature, &signed) {
        (Some(_), Some(_)) => CONTROLS + signed_size.y + 2.0 * CHIP_GAP,
        (Some(_), None) => CONTROLS + CHIP_GAP,
        _ => 0.0,
    };
    let files: Vec<(usize, &String, Verdict)> = message
        .shown_attachments()
        .into_iter()
        .map(|(index, name)| {
            (
                index,
                name,
                verdict(style.raised, style.account, message, index),
            )
        })
        .collect();
    let plays = |name: &str, verdict: &Verdict| is_audio(name) && verdict.group == Group::Ordinary;
    let chips_width = files
        .iter()
        .map(|(_, name, verdict)| {
            if plays(name, verdict) {
                PLAYER
            } else {
                label_width(ui, &chip_label(name, verdict), color) + 2.0 * PADDING.x
            }
        })
        .fold(0.0, f32::max);
    let chips_height = files.len() as f32 * (CHIP + CHIP_GAP)
        - if has_text || files.is_empty() {
            0.0
        } else {
            CHIP_GAP
        };
    let size = vec2(
        text.x
            .max(chips_width)
            .max(controls_width)
            .max(fold_width)
            .max(signature_width)
            .max(signed_size.x)
            .min(inner),
        controls_height + text.y + signature_height + fold_height + chips_height,
    ) + 2.0 * PADDING;
    let (row, _) = ui.allocate_exact_size(vec2(ui.available_width(), size.y), Sense::hover());
    let left = if mine {
        row.right() - EDGE - size.x
    } else {
        row.left() + EDGE + AVATAR + 8.0
    };
    let shape = Rect::from_min_size(pos2(left, row.top()), size);
    ui.painter()
        .rect_filled(shape, CornerRadius::same(16), fill);
    outline(ui, shape, mark, palette);
    if avatar == Some(true) {
        let spot = Rect::from_min_size(
            pos2(row.left() + EDGE, row.bottom() - AVATAR),
            vec2(AVATAR, AVATAR),
        );
        list::avatar(ui, spot, message.from.as_ref(), style.faces);
    }
    let mut area = ui.interact(
        shape,
        ui.scope_id()
            .with(("bubble", message.uid, &message.message_id)),
        Sense::click(),
    );
    let mut chosen = None;
    let inside = shape.shrink2(PADDING);
    let mut top = inside.top();
    let control =
        |text: &str| egui::Button::new(RichText::new(text).size(13.0).color(tone)).frame(false);
    if html {
        let web_width = label_width(ui, WEB_VIEW, tone);
        let images_width = label_width(ui, SHOW_IMAGES, tone);
        let web = Rect::from_min_size(pos2(inside.left(), top), vec2(web_width, CONTROLS));
        let images = Rect::from_min_size(
            pos2(inside.right() - images_width, top),
            vec2(images_width, CONTROLS),
        );
        let hint = if separate_images {
            "Show this message as the sender laid it out, without loading pictures from the sender's servers"
        } else {
            "Show this message as the sender laid it out, with its pictures"
        };
        if ui.put(web, control(WEB_VIEW)).on_hover_text(hint).clicked() {
            chosen = Some(Choice::Web {
                images: images_by_default,
            });
        }
        if separate_images {
            let middle = (web.right() + images.left()) / 2.0;
            ui.painter().vline(
                middle,
                (top + 3.0)..=(top + CONTROLS - 3.0),
                egui::Stroke::new(1.0, tone.gamma_multiply(0.5)),
            );
            if ui
                .put(images, control(SHOW_IMAGES))
                .on_hover_text("Show this message as laid out, loading its pictures from the sender's servers, which can tell the sender you opened it")
                .clicked()
            {
                chosen = Some(Choice::Web { images: true });
            }
        }
        top += CONTROLS + CHIP_GAP;
    }
    if has_text {
        let text_rect = Rect::from_min_size(pos2(inside.left(), top), text).expand2(vec2(1.0, 0.0));
        let label = ui
            .scope_builder(
                UiBuilder::new()
                    .max_rect(text_rect)
                    .layout(Layout::top_down(Align::Min)),
                |ui| {
                    let selection = &mut ui.visuals_mut().selection;
                    selection.bg_fill = color;
                    selection.stroke.color = fill;
                    ui.add(egui::Label::new(job).wrap().selectable(true))
                },
            )
            .inner;
        area = area.union(label);
        top += text.y + CHIP_GAP;
    }
    if signature.is_some() {
        let spot = Rect::from_min_size(pos2(inside.left(), top), vec2(signature_width, CONTROLS));
        if ui.put(spot, control(SIGNATURE)).clicked() {
            ui.data_mut(|data| data.insert_temp(signature_id, signed.is_none()));
        }
        top += CONTROLS + CHIP_GAP;
    }
    if let Some(signed) = signed {
        let spot = Rect::from_min_size(pos2(inside.left(), top), signed_size);
        let label = ui.put(spot, egui::Label::new(signed).selectable(true));
        area = area.union(label);
        top += signed_size.y + CHIP_GAP;
    }
    if let Some(label) = fold {
        let spot = Rect::from_min_size(pos2(inside.left(), top), vec2(fold_width, CONTROLS));
        if ui.put(spot, control(label)).clicked() {
            chosen = Some(Choice::Quoted);
        }
        top += CONTROLS + CHIP_GAP;
    }
    let area = area.on_hover_text(dates::stamp(message.date, style.clock));
    message_menu(
        &area,
        message,
        (full, images_by_default),
        folded,
        &mut chosen,
    );
    for (index, name, verdict) in files {
        let spot = Rect::from_min_size(pos2(inside.left(), top), vec2(inside.width(), CHIP));
        let choice = if plays(name, &verdict) {
            let key = thumb_key(message, index);
            let sound = style.sound.filter(|sound| sound.key == key);
            player(ui, spot, name, index, sound, color)
        } else {
            let chip = ui.put(spot, attachment_button(name, &verdict, color, palette));
            attachment_choice(&chip, name, index, &verdict)
        };
        if choice.is_some() {
            chosen = choice;
        }
        top += CHIP + CHIP_GAP;
    }
    (chosen, shape)
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use zirbe_store::{Alert, Conversation, Invite, Message, Person, Warning};

    use super::{
        Raised, chip, chip_color, chip_hint, chip_label, folds_more, judged_copy, notes,
        raised_key, verdict,
    };
    use crate::page::Marks;
    use crate::settings::Settings;
    use crate::trust::Trust;
    use zirbe_store::Group;

    #[test]
    fn a_qr_chip_is_red_unless_its_link_opens_at_once() {
        let mut settings = Settings::default();
        settings.approve("example.org").expect("a narrow site");
        let trust = Trust::new(&settings, &[]);
        let message = Message {
            from: Some(Person {
                name: None,
                address: "ana@vendor.example".into(),
                claimed: None,
            }),
            ..invitation("")
        };
        let marks = Marks::new(&settings, Some(&message), &trust);
        assert_eq!(
            chip("https://www.example.org/a", &marks),
            Some(("www.example.org".to_string(), true))
        );
        assert_eq!(
            chip("https://www.example.org/wp-admin/x", &marks),
            Some(("www.example.org".to_string(), false))
        );
        assert_eq!(
            chip("https://garden.example/", &marks),
            Some(("garden.example".to_string(), false))
        );
    }

    fn invitation(text: &str) -> Message {
        Message {
            junk_tokens: Vec::new(),
            receipt: None,
            arrived: None,
            mailbox: "INBOX".into(),
            uid: 1,
            message_id: None,
            in_reply_to: None,
            references: Vec::new(),
            from: None,
            to: Vec::new(),
            cc: Vec::new(),
            reply_to: Vec::new(),
            subject: "Lunch".into(),
            date: Utc::now(),
            text: text.into(),
            quoted: false,
            signature: None,
            transcript: None,
            attachments: vec!["invite.ics".into()],
            attachment_types: Vec::new(),
            calendar_files: vec![0],
            seen: true,
            partial: false,
            html: false,
            designed: false,
            list: false,
            mailing_list: None,
            flagged: false,
            reaction: None,
            invite: Some(Invite::default()),
            waiting: false,
            card: None,
            in_drafts: false,
            in_sent: false,
            warnings: Vec::new(),
            first_from: false,
            kinds: Vec::new(),
        }
    }

    fn person(address: &str) -> Person {
        Person {
            name: None,
            address: address.into(),
            claimed: None,
        }
    }

    fn replying_to(address: &str) -> Message {
        Message {
            from: Some(person("ana@mail.example.com")),
            reply_to: vec![person(address)],
            ..invitation("Hello")
        }
    }

    fn with_context(post: Message, reply: Message) -> Conversation {
        Conversation {
            key: "<a@x>".into(),
            account: "me@example.com".into(),
            title: "Trail day".into(),
            list: None,
            members: Vec::new(),
            messages: vec![post, reply],
            starts_with_context: true,
            unread: 0,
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
    fn a_context_post_keeps_its_own_warnings_for_the_panel_and_hides_its_banner() {
        let post = Message {
            message_id: Some("<post@x>".into()),
            warnings: vec![Warning::FakeReply],
            ..replying_to("desk@example.com")
        };
        let reply = Message {
            message_id: Some("<reply@x>".into()),
            ..replying_to("desk@example.com")
        };
        let conversation = with_context(post.clone(), reply);
        let stale = Message {
            warnings: Vec::new(),
            ..post
        };
        let (judged, banner) = judged_copy(&conversation, &stale).unwrap();
        assert!(banner.is_empty());
        assert_eq!(judged.warnings, vec![Warning::FakeReply]);
    }

    #[test]
    fn a_message_outside_the_judged_view_has_no_judged_copy() {
        let conversation = with_context(
            Message {
                message_id: Some("<post@x>".into()),
                ..replying_to("desk@example.com")
            },
            Message {
                message_id: Some("<reply@x>".into()),
                ..replying_to("desk@example.com")
            },
        );
        let elsewhere = Message {
            message_id: Some("<gone@x>".into()),
            ..replying_to("desk@example.com")
        };
        assert!(judged_copy(&conversation, &elsewhere).is_none());
    }

    #[test]
    fn replies_to_another_domain_are_noted_with_the_address_shown() {
        assert_eq!(
            notes(&replying_to("desk@xn--bcher-kva.example")),
            vec!["Replies go to desk@bücher.example"]
        );
    }

    #[test]
    fn hidden_characters_in_an_address_are_shown() {
        assert_eq!(
            notes(&replying_to("d\u{200B}esk@other.example")),
            vec!["Replies go to d<U+200B>esk@other.example"]
        );
    }

    #[test]
    fn replies_within_the_sender_s_domain_are_not_noted() {
        assert!(notes(&replying_to("desk@example.com")).is_empty());
        assert!(notes(&replying_to("Desk@Mail.Example.com")).is_empty());
    }

    #[test]
    fn a_first_message_from_an_address_is_noted() {
        let first = Message {
            first_from: true,
            ..replying_to("desk@example.com")
        };
        assert_eq!(notes(&first), vec!["First message from this address"]);
    }

    #[test]
    fn a_card_offers_details_only_when_there_is_more_to_read() {
        assert!(!folds_more(&invitation("  ")));
        assert!(folds_more(&invitation("Bring the slides.")));
        let formatted = Message {
            html: true,
            ..invitation("")
        };
        assert!(folds_more(&formatted));
    }

    #[test]
    fn a_program_s_chip_is_red_and_marked_and_a_risky_one_warns() {
        let palette = crate::palette::LIGHT;
        let text = palette.text;
        let program = zirbe_store::by_name("setup.exe", "");
        let risky = zirbe_store::by_name("plan.docm", "");
        let ordinary = zirbe_store::by_name("report.pdf", "");
        let page = zirbe_store::by_name("invoice.html", "");
        assert_eq!(chip_color(&program, text, &palette), palette.failure);
        assert_eq!(chip_color(&risky, text, &palette), palette.warning);
        assert_eq!(chip_color(&ordinary, text, &palette), text);
        assert_eq!(chip_color(&page, text, &palette), text);
        assert_eq!(chip_label("setup.exe", &program), "⛔ setup.exe");
        assert_eq!(chip_label("plan.docm", &risky), "⚠ plan.docm");
        assert_eq!(chip_label("report.pdf", &ordinary), "📎 report.pdf");
    }

    #[test]
    fn a_chip_s_hint_says_when_the_name_hides_its_real_type() {
        for name in ["invoice.pdf.exe", "report.pdf      .exe"] {
            let hint = chip_hint(name, &zirbe_store::by_name(name, ""));
            assert!(
                hint.starts_with("The name hides its real type: it ends in .exe. "),
                "{hint}"
            );
        }
        let plain = chip_hint("setup.exe", &zirbe_store::by_name("setup.exe", ""));
        assert!(!plain.contains("hides"));
    }

    #[test]
    fn a_chip_shows_a_hidden_character_in_the_name() {
        let name = "invoice\u{202E}fdp.exe";
        let verdict = zirbe_store::by_name(name, "");
        assert_eq!(
            chip_label(name, &verdict),
            format!("⛔ {}", zirbe_store::shown_name(name))
        );
        assert!(!chip_label(name, &verdict).contains('\u{202E}'));
    }

    #[test]
    fn a_raised_verdict_outlasts_the_name_s() {
        let mut message = invitation("");
        message.attachments = vec!["report.pdf".into()];
        let mut raised = Raised::new();
        let account = "me@example.com";
        assert_eq!(
            verdict(&raised, account, &message, 0).group,
            Group::Ordinary
        );
        raised.insert(
            raised_key(account, &message, 0),
            zirbe_store::by_bytes("report.pdf", "", b"MZ"),
        );
        assert_eq!(verdict(&raised, account, &message, 0).group, Group::Program);
    }

    #[test]
    fn a_raised_verdict_belongs_to_one_account_and_one_message() {
        let mut message = invitation("");
        message.attachments = vec!["report.pdf".into()];
        let mut raised = Raised::new();
        raised.insert(
            raised_key("me@example.com", &message, 0),
            zirbe_store::by_bytes("report.pdf", "", b"MZ"),
        );
        assert_eq!(
            verdict(&raised, "other@example.org", &message, 0).group,
            Group::Ordinary
        );
        let mut unsynced = message.clone();
        unsynced.uid = 0;
        unsynced.message_id = Some("<a@example.com>".into());
        let mut other = unsynced.clone();
        other.message_id = Some("<b@example.com>".into());
        raised.insert(
            raised_key("me@example.com", &unsynced, 0),
            zirbe_store::by_bytes("report.pdf", "", b"MZ"),
        );
        assert_eq!(
            verdict(&raised, "me@example.com", &other, 0).group,
            Group::Ordinary
        );
        let mut nameless = unsynced.clone();
        nameless.message_id = None;
        let mut later = nameless.clone();
        later.date += chrono::Duration::seconds(1);
        raised.insert(
            raised_key("me@example.com", &nameless, 0),
            zirbe_store::by_bytes("report.pdf", "", b"MZ"),
        );
        assert_eq!(
            verdict(&raised, "me@example.com", &later, 0).group,
            Group::Ordinary
        );
    }
}
