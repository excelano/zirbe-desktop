// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use eframe::egui::containers::menu::MenuButton;
use eframe::egui::{self, Align, Color32, Frame, Layout, Margin, RichText, ScrollArea, Ui};
use zirbe_store::{Conversation, Message, Reply};

use crate::app::arrived;
use crate::bubbles::{self, Choice};
use crate::page::{FLUID, ImagePolicy, Link, Marks, Page, Sizing};
use crate::palette::Palette;
use crate::settings::Settings;

const HEADROOM: f32 = 40.0;

pub enum Shown {
    Loading(Reply<String>),
    Ready { html: String, page: Box<Page> },
    Failed(String),
}

impl Shown {
    pub fn poll(&mut self, images: bool, marks: &Marks, ctx: &egui::Context) {
        if let Shown::Loading(reply) = self
            && let Some(result) = arrived(reply, ctx)
        {
            *self = match result {
                Ok(html) => Shown::Ready {
                    page: Box::new(Page::new(
                        html.clone(),
                        ImagePolicy {
                            all: images,
                            ..Default::default()
                        },
                        marks.clone(),
                        ctx.clone(),
                    )),
                    html,
                },
                Err(error) => Shown::Failed(error),
            };
        }
    }

    pub fn redraw(&mut self, images: bool, marks: &Marks, ctx: &egui::Context) {
        if let Shown::Ready { html, page } = self {
            **page = Page::new(
                html.clone(),
                ImagePolicy {
                    all: images,
                    ..Default::default()
                },
                marks.clone(),
                ctx.clone(),
            );
        }
    }

    pub fn remark(&mut self, images: bool, held: &mut Marks, marks: Marks, ctx: &egui::Context) {
        if marks != *held {
            *held = marks;
            self.redraw(images, held, ctx);
        }
    }
}

pub enum Event {
    ToggleImages,
    Trust(String),
    Maximize,
    Restore,
    ChatView,
    Attachment(Choice),
    Link(Link),
    Read,
}

pub struct WebBubble {
    pub conversation: String,
    pub account: String,
    pub message: Message,
    pub images: bool,
    pub marks: Marks,
    pub shown: Shown,
    pub maximized: bool,
    pub as_text: bool,
    pub chosen: bool,
    pub events: Vec<Event>,
    pub scrolled: bool,
}

pub struct Look<'a> {
    pub text: Color32,
    pub tone: Color32,
    pub mine: bool,
    pub palette: &'a Palette,
    pub settings: &'a Settings,
    pub raised: &'a bubbles::Raised,
}

impl WebBubble {
    pub fn new(
        conversation: &Conversation,
        message: Message,
        images: bool,
        reply: Reply<String>,
    ) -> WebBubble {
        WebBubble {
            conversation: conversation.key.clone(),
            account: conversation.account.clone(),
            message,
            images,
            marks: Marks::default(),
            shown: Shown::Loading(reply),
            maximized: false,
            as_text: false,
            chosen: false,
            events: Vec::new(),
            scrolled: false,
        }
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        self.shown.poll(self.images, &self.marks, ctx);
    }

    pub fn toggle_images(&mut self, ctx: &egui::Context) {
        self.images = !self.images;
        self.shown.redraw(self.images, &self.marks, ctx);
    }

    pub fn mark(&mut self, marks: Marks, ctx: &egui::Context) {
        self.shown.remark(self.images, &mut self.marks, marks, ctx);
    }

    pub fn width(&self, room: f32) -> f32 {
        match &self.shown {
            Shown::Ready { page, .. } => {
                let fitted = page.fit(Sizing::Bubble, room);
                fitted.layout * fitted.zoom
            }
            _ => room.min(FLUID),
        }
    }

    fn controls(&mut self, ui: &mut Ui, look: &Look<'_>, maximized: bool) {
        let control = |text: &str| {
            egui::Button::new(RichText::new(text).size(13.0).color(look.tone)).frame(false)
        };
        ui.horizontal(|ui| {
            if ui
                .add(control("☰ Chat View"))
                .on_hover_text("Show this message as text in the conversation")
                .clicked()
            {
                self.events.push(Event::ChatView);
            }
            let (label, hint) = if self.images {
                ("👁 Hide Images", "Stop loading pictures from the sender's servers")
            } else {
                (
                    "👁 Show Images",
                    "Load pictures from the sender's servers, which can tell the sender you opened this",
                )
            };
            if ui.add(control(label)).on_hover_text(hint).clicked() {
                self.events.push(Event::ToggleImages);
            }
            if let Some(sender) = sender_to_trust(&self.message, look.mine, look.settings) {
                let domain = sender
                    .rsplit_once('@')
                    .map(|(_, domain)| domain.to_string())
                    .filter(|domain| zirbe_store::too_broad_sender(domain).is_none())
                    .unwrap_or_default();
                MenuButton::from_button(control("Always Show Images")).ui(ui, |ui| {
                    if ui.button(format!("From {sender}")).clicked() {
                        self.events.push(Event::Trust(sender.clone()));
                        ui.close();
                    }
                    if !domain.is_empty()
                        && ui.button(format!("From anyone at {domain}")).clicked()
                    {
                        self.events.push(Event::Trust(domain.clone()));
                        ui.close();
                    }
                });
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let (label, hint, event) = if maximized {
                    ("🗗 Restore", "Back to the conversation (Esc)", Event::Restore)
                } else {
                    ("🗖 Maximize", "Read the whole email on its own", Event::Maximize)
                };
                if ui.add(control(label)).on_hover_text(hint).clicked() {
                    self.events.push(event);
                }
            });
        });
        let files = self.message.shown_attachments();
        if !files.is_empty() {
            ui.horizontal_wrapped(|ui| {
                for (index, name) in files {
                    let verdict =
                        bubbles::verdict(look.raised, &self.account, &self.message, index);
                    let chip = ui.add(bubbles::attachment_button(
                        name,
                        &verdict,
                        look.text,
                        look.palette,
                    ));
                    if let Some(choice) = bubbles::attachment_choice(&chip, name, index, &verdict) {
                        self.events.push(Event::Attachment(choice));
                    }
                }
            });
        }
    }

    fn waiting(&self, ui: &mut Ui, look: &Look<'_>) -> bool {
        match &self.shown {
            Shown::Loading(_) => {
                ui.add_space(24.0);
                ui.vertical_centered(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new("Downloading the email…")
                            .size(12.0)
                            .color(look.tone),
                    );
                });
                ui.add_space(24.0);
                true
            }
            Shown::Failed(error) => {
                ui.add_space(12.0);
                ui.label(
                    RichText::new(format!("The email did not open: {error}"))
                        .color(look.palette.failure),
                );
                true
            }
            Shown::Ready { .. } => false,
        }
    }

    fn after_drawing(&mut self, ui: &Ui, ready: bool) {
        let focused = ui
            .ctx()
            .input(|input| input.viewport().focused.unwrap_or(true));
        if ready && focused && !self.message.seen {
            self.message.seen = true;
            self.events.push(Event::Read);
        }
    }
}

fn sender_to_trust(message: &Message, mine: bool, settings: &Settings) -> Option<String> {
    message
        .from
        .as_ref()
        .filter(|_| !mine)
        .map(|from| from.address.to_lowercase())
        .filter(|sender| !settings.image_sender(sender))
}

pub fn draw(
    ui: &mut Ui,
    bubble: &mut WebBubble,
    room: f32,
    look: &Look<'_>,
) -> Option<egui::Response> {
    bubble.controls(ui, look, false);
    ui.add_space(4.0);
    if bubble.waiting(ui, look) {
        return None;
    }
    let Shown::Ready { page, .. } = &mut bubble.shown else {
        return None;
    };
    page.show_fitted(ui, Sizing::Bubble, room);
    let clicked = page.take_click();
    let ready = page.ready();
    let area = page.area().cloned();
    if let Some(link) = clicked {
        bubble.events.push(Event::Link(link));
    }
    if ready && !bubble.scrolled {
        bubble.scrolled = true;
        let bubble_top = ui.min_rect().top() - HEADROOM;
        ui.scroll_to_rect(ui.min_rect().with_min_y(bubble_top), Some(Align::TOP));
    }
    bubble.after_drawing(ui, ready);
    area
}

pub fn draw_maximized(
    ui: &mut Ui,
    bubble: &mut WebBubble,
    look: &Look<'_>,
    sender: &mut dyn FnMut(&mut Ui),
) {
    Frame::new()
        .inner_margin(Margin::symmetric(16, 8))
        .show(ui, |ui| {
            bubble.controls(ui, look, true);
            sender(ui);
        });
    ui.separator();
    if bubble.waiting(ui, look) {
        return;
    }
    let salt = ("maximized", bubble.conversation.clone(), bubble.message.uid);
    let Shown::Ready { page, .. } = &mut bubble.shown else {
        return;
    };
    ScrollArea::vertical()
        .id_salt(salt)
        .auto_shrink(false)
        .show(ui, |ui| {
            let room = ui.available_width();
            page.show_fitted(ui, Sizing::Fill, room);
        });
    let clicked = page.take_click();
    let ready = page.ready();
    if let Some(link) = clicked {
        bubble.events.push(Event::Link(link));
    }
    bubble.after_drawing(ui, ready);
}

#[cfg(test)]
mod tests {
    use super::{Look, Shown, WebBubble, draw, sender_to_trust};
    use crate::page::{ImagePolicy, Marks, Page};
    use crate::palette::LIGHT;
    use crate::settings::Settings;
    use eframe::egui;
    use std::time::{Duration, Instant};
    use zirbe_store::{Message, Person};

    #[test]
    fn the_page_is_drawn_again_only_when_its_marks_change() {
        let html = "<p><a href=\"https://evil.example/\">Click</a></p>".to_string();
        let ctx = egui::Context::default();
        let mut bubble = WebBubble {
            conversation: "c".into(),
            account: "a".into(),
            message: from("news@example.com"),
            images: false,
            marks: Marks::default(),
            shown: Shown::Ready {
                page: Box::new(Page::new(
                    html.clone(),
                    ImagePolicy::default(),
                    Marks::default(),
                    ctx.clone(),
                )),
                html,
            },
            maximized: false,
            as_text: false,
            chosen: false,
            events: Vec::new(),
            scrolled: false,
        };
        let settings = Settings::default();
        let look = Look {
            text: LIGHT.text,
            tone: LIGHT.secondary,
            mine: false,
            palette: &LIGHT,
            settings: &settings,
            raised: &crate::bubbles::Raised::new(),
        };
        let ready = |bubble: &mut WebBubble| {
            let deadline = Instant::now() + Duration::from_secs(20);
            let mut shown = false;
            while !shown && Instant::now() < deadline {
                ctx.run_ui(egui::RawInput::default(), |ui| {
                    draw(ui, bubble, 600.0, &look);
                })
                .textures_delta
                .clear();
                shown = matches!(&bubble.shown, Shown::Ready { page, .. } if page.ready());
                std::thread::sleep(Duration::from_millis(20));
            }
            shown
        };
        let drawn =
            |bubble: &WebBubble| matches!(&bubble.shown, Shown::Ready { page, .. } if page.ready());
        assert!(ready(&mut bubble));
        bubble.mark(Marks::default(), &ctx);
        assert!(drawn(&bubble));
        let mut approving = Marks::default();
        approving.sites.approved = vec!["evil.example".into()];
        bubble.mark(approving.clone(), &ctx);
        assert!(!drawn(&bubble));
        assert_eq!(bubble.marks, approving);
        assert!(ready(&mut bubble));
    }

    #[test]
    fn a_long_email_is_drawn_at_its_full_length() {
        let html = format!("<html><body>{}</body></html>", "<p>line</p>".repeat(200));
        let ctx = egui::Context::default();
        let mut bubble = WebBubble {
            conversation: "c".into(),
            account: "a".into(),
            message: from("news@example.com"),
            images: false,
            marks: Marks::default(),
            shown: Shown::Ready {
                page: Box::new(Page::new(
                    html.clone(),
                    ImagePolicy::default(),
                    Marks::default(),
                    ctx.clone(),
                )),
                html,
            },
            maximized: false,
            as_text: false,
            chosen: false,
            events: Vec::new(),
            scrolled: false,
        };
        let settings = Settings::default();
        let look = Look {
            text: LIGHT.text,
            tone: LIGHT.secondary,
            mine: false,
            palette: &LIGHT,
            settings: &settings,
            raised: &crate::bubbles::Raised::new(),
        };
        let deadline = Instant::now() + Duration::from_secs(20);
        let mut height = 0.0;
        while Instant::now() < deadline {
            let input = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(1200.0, 800.0),
                )),
                ..egui::RawInput::default()
            };
            ctx.run_ui(input, |ui| {
                height = draw(ui, &mut bubble, 600.0, &look).map_or(0.0, |area| area.rect.height());
            })
            .textures_delta
            .clear();
            if height > 0.0 {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(height > 3000.0, "{height}");
    }

    fn from(address: &str) -> Message {
        Message {
            from: Some(Person {
                name: None,
                address: address.into(),
                claimed: None,
            }),
            ..serde_json::from_str(
                r#"{"mailbox":"INBOX","uid":1,"message_id":null,"in_reply_to":null,"references":[],"from":null,"to":[],"cc":[],"subject":"","date":"2026-12-03T12:00:00Z","text":"","attachments":[],"seen":true,"partial":false}"#,
            )
            .expect("a message")
        }
    }

    #[test]
    fn your_own_message_offers_no_trust_for_your_address() {
        let settings = Settings::default();
        assert_eq!(
            sender_to_trust(&from("me@example.org"), true, &settings),
            None
        );
        assert_eq!(
            sender_to_trust(&from("News@Example.com"), false, &settings),
            Some("news@example.com".into())
        );
    }
}
