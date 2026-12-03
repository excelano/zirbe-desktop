// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use eframe::egui::containers::menu::MenuButton;
use eframe::egui::{
    self, Align, Color32, CursorIcon, Frame, Layout, Margin, Mesh, Rect, RichText, ScrollArea,
    Sense, Ui, pos2,
};
use zirbe_store::{Conversation, Message, Reply};

use crate::app::arrived;
use crate::bubbles::{self, Choice};
use crate::page::{FLUID, Link, Page, Sizing};
use crate::palette::Palette;
use crate::settings::Settings;

const FADE: f32 = 48.0;
const HEADROOM: f32 = 40.0;

pub enum Shown {
    Loading(Reply<String>),
    Ready { html: String, page: Box<Page> },
    Failed(String),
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
    pub shown: Shown,
    pub maximized: bool,
    pub as_text: bool,
    pub chosen: bool,
    pub events: Vec<Event>,
    pub scrolled: bool,
}

pub struct Look<'a> {
    pub fill: Color32,
    pub text: Color32,
    pub tone: Color32,
    pub mine: bool,
    pub palette: &'a Palette,
    pub settings: &'a Settings,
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
            shown: Shown::Loading(reply),
            maximized: false,
            as_text: false,
            chosen: false,
            events: Vec::new(),
            scrolled: false,
        }
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        if let Shown::Loading(reply) = &self.shown
            && let Some(result) = arrived(reply, ctx)
        {
            self.shown = match result {
                Ok(html) => Shown::Ready {
                    page: Box::new(Page::new(html.clone(), self.images, ctx.clone())),
                    html,
                },
                Err(error) => Shown::Failed(error),
            };
        }
    }

    pub fn toggle_images(&mut self, ctx: &egui::Context) {
        self.images = !self.images;
        if let Shown::Ready { html, page } = &mut self.shown {
            **page = Page::new(html.clone(), self.images, ctx.clone());
        }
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
                    let chip = ui.add(bubbles::attachment_button(name, look.text));
                    if let Some(choice) = bubbles::attachment_choice(&chip, index) {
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
        .filter(|sender| !settings.trusts(sender))
}

pub fn draw(
    ui: &mut Ui,
    bubble: &mut WebBubble,
    room: f32,
    cap: f32,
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
    let top = ui.cursor().top();
    let cut = page.show_fitted(ui, Sizing::Bubble, room, Some(cap));
    let shown = Rect::from_min_max(pos2(ui.min_rect().left(), top), ui.min_rect().max);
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
    if cut {
        let fade = Rect::from_min_max(pos2(shown.left(), shown.bottom() - FADE), shown.max);
        let mut mesh = Mesh::default();
        let clear = look.fill.gamma_multiply(0.0);
        for (at, color) in [
            (fade.left_top(), clear),
            (fade.right_top(), clear),
            (fade.right_bottom(), look.fill),
            (fade.left_bottom(), look.fill),
        ] {
            mesh.colored_vertex(at, color);
        }
        mesh.add_triangle(0, 1, 2);
        mesh.add_triangle(0, 2, 3);
        ui.painter().add(mesh);
        let more = ui
            .interact(fade, ui.scope_id().with("fade"), Sense::click())
            .on_hover_cursor(CursorIcon::PointingHand)
            .on_hover_text("Read the whole email on its own");
        if more.clicked() {
            bubble.events.push(Event::Maximize);
        }
    }
    bubble.after_drawing(ui, ready);
    area
}

pub fn draw_maximized(ui: &mut Ui, bubble: &mut WebBubble, look: &Look<'_>) {
    Frame::new()
        .inner_margin(Margin::symmetric(16, 8))
        .show(ui, |ui| bubble.controls(ui, look, true));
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
            page.show_fitted(ui, Sizing::Fill, room, None);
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
    use super::sender_to_trust;
    use crate::settings::Settings;
    use zirbe_store::{Message, Person};

    fn from(address: &str) -> Message {
        Message {
            from: Some(Person {
                name: None,
                address: address.into(),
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
