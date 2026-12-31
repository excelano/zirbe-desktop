// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use eframe::egui::containers::menu::MenuButton;
use eframe::egui::{self, Align, Color32, Frame, Layout, Margin, RichText, ScrollArea, Ui};
use zirbe_store::{Conversation, Message, Reply, approvable_site, shown_address, shown_host};

use crate::app::arrived;
use crate::bubbles::{self, Choice};
use crate::page::{FLUID, ImagePolicy, Link, Marks, Page, Sizing};
use crate::palette::Palette;
use crate::settings::{Settings, site_listed};

const HEADROOM: f32 = 40.0;
const SITES_OFFERED: usize = 3;
const TRACKERS_EXPLAINED: &str = "Images that only report that you opened the message, such as a 1-pixel image or one that contains your address.";

pub enum Shown {
    Loading(Reply<String>),
    Ready { html: String, page: Box<Page> },
    Failed(String),
}

impl Shown {
    pub fn poll(&mut self, images: &ImagePolicy, marks: &Marks, ctx: &egui::Context) {
        if let Shown::Loading(reply) = self
            && let Some(result) = arrived(reply, ctx)
        {
            *self = match result {
                Ok(html) => Shown::Ready {
                    page: Box::new(Page::new(
                        html.clone(),
                        images.clone(),
                        marks.clone(),
                        ctx.clone(),
                    )),
                    html,
                },
                Err(error) => Shown::Failed(error),
            };
        }
    }

    pub fn image_hosts(&self) -> Vec<Vec<String>> {
        match self {
            Shown::Ready { page, .. } => page.image_hosts(),
            _ => Vec::new(),
        }
    }

    pub fn redraw(&mut self, images: &ImagePolicy, marks: &Marks, ctx: &egui::Context) {
        if let Shown::Ready { html, page } = self {
            **page = Page::new(html.clone(), images.clone(), marks.clone(), ctx.clone());
        }
    }

    pub fn text(&self) -> &str {
        match self {
            Shown::Ready { page, .. } => page.text(),
            _ => "",
        }
    }

    pub fn find(&mut self, query: &str, current: bool, again: bool) {
        if let Shown::Ready { page, .. } = self {
            page.find(query);
            page.follow(current, again);
        }
    }

    pub fn refresh(
        &mut self,
        (held_images, images): (&mut ImagePolicy, ImagePolicy),
        (held_marks, marks): (&mut Marks, Marks),
        ctx: &egui::Context,
    ) {
        if images != *held_images || marks != *held_marks {
            *held_images = images;
            *held_marks = marks;
            self.redraw(held_images, held_marks, ctx);
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Pressed {
    #[default]
    Neither,
    Show,
    Hide,
}

impl Pressed {
    pub fn toggled(images: &ImagePolicy, hosts: &[Vec<String>]) -> Pressed {
        if images.all
            || hosts
                .iter()
                .any(|image| image.iter().all(|host| images.loads(host)))
        {
            Pressed::Hide
        } else {
            Pressed::Show
        }
    }

    pub fn allowed(self, allow: &Allow) -> Pressed {
        match (allow, self) {
            (Allow::Sender(_), _) => Pressed::Show,
            (Allow::Site(_), Pressed::Hide) => Pressed::Neither,
            (Allow::Site(_), pressed) => pressed,
        }
    }
}

pub enum Event {
    ToggleImages,
    Allow(Allow),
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
    pub images: ImagePolicy,
    pub pressed: Pressed,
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
        images: ImagePolicy,
        reply: Reply<String>,
    ) -> WebBubble {
        WebBubble {
            conversation: conversation.key.clone(),
            account: conversation.account.clone(),
            message,
            images,
            pressed: Pressed::Neither,
            marks: Marks::default(),
            shown: Shown::Loading(reply),
            maximized: false,
            as_text: false,
            chosen: false,
            events: Vec::new(),
            scrolled: false,
        }
    }

    /// The text its page draws, while the bubble shows the page.
    pub fn page_text(&self) -> &str {
        if self.as_text { "" } else { self.shown.text() }
    }

    pub fn poll(&mut self, ctx: &egui::Context) {
        self.shown.poll(&self.images, &self.marks, ctx);
    }

    pub fn refresh(&mut self, images: ImagePolicy, marks: Marks, ctx: &egui::Context) {
        self.shown
            .refresh((&mut self.images, images), (&mut self.marks, marks), ctx);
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
            let hosts = self.shown.image_hosts();
            let (label, hint) = if Pressed::toggled(&self.images, &hosts) == Pressed::Hide {
                ("👁 Hide Images", "Stop loading the pictures in this email")
            } else {
                (
                    "👁 Show Images",
                    "Load pictures from the sender's servers, which can tell the sender you opened this",
                )
            };
            if ui.add(control(label)).on_hover_text(hint).clicked() {
                self.events.push(Event::ToggleImages);
            }
            let message = (!look.mine).then_some(&self.message);
            let offers = image_offers(look.settings, &self.images, message, &hosts);
            if let Some(allow) = allow_menu(ui, control("Always Show Images"), &offers) {
                self.events.push(Event::Allow(allow));
            }
            if let Shown::Ready { page, .. } = &self.shown {
                trackers_left_out(ui, page.trackers(), look.palette);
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

#[derive(Clone, Debug, PartialEq)]
pub enum Allow {
    Sender(String),
    Site(String),
}

impl Allow {
    fn label(&self) -> String {
        match self {
            Allow::Sender(entry) if entry.contains('@') => format!("From {}", shown_address(entry)),
            Allow::Sender(domain) => format!("From anyone at {}", shown_address(domain)),
            Allow::Site(site) => format!("From the site {}", shown_host(site)),
        }
    }
}

pub fn image_offers(
    settings: &Settings,
    images: &ImagePolicy,
    message: Option<&Message>,
    hosts: &[Vec<String>],
) -> Vec<Allow> {
    let mut offers = Vec::new();
    if let Some(sender) = message
        .filter(|message| message.warnings.is_empty())
        .and_then(|message| message.from.as_ref())
        .map(|from| from.address.to_lowercase())
        .filter(|sender| !settings.image_sender(sender) && !images.recipient.is(sender))
    {
        let domain = sender
            .rsplit_once('@')
            .map(|(_, domain)| domain.to_string())
            .filter(|domain| zirbe_store::too_broad_sender(domain).is_none());
        offers.push(Allow::Sender(sender));
        offers.extend(domain.map(Allow::Sender));
    }
    let mut sites: Vec<String> = Vec::new();
    for site in hosts
        .iter()
        .flatten()
        .filter(|host| !images.loads(host) && !site_listed(&settings.image_sites, host))
        .filter_map(|host| approvable_site(host).ok())
    {
        if sites.len() < SITES_OFFERED && !sites.contains(&site) {
            sites.push(site);
        }
    }
    offers.extend(sites.into_iter().map(Allow::Site));
    offers
}

pub fn allow_menu(ui: &mut Ui, button: egui::Button<'_>, offers: &[Allow]) -> Option<Allow> {
    if offers.is_empty() {
        return None;
    }
    let mut chosen = None;
    MenuButton::from_button(button).ui(ui, |ui| {
        for offer in offers {
            if ui.button(offer.label()).clicked() {
                chosen = Some(offer.clone());
                ui.close();
            }
        }
    });
    chosen
}

fn trackers_text(count: usize) -> Option<String> {
    match count {
        0 => None,
        1 => Some("1 tracker left out".into()),
        count => Some(format!("{count} trackers left out")),
    }
}

pub fn trackers_left_out(ui: &mut Ui, count: usize, palette: &Palette) {
    if let Some(text) = trackers_text(count) {
        ui.label(
            RichText::new(text)
                .size(12.0)
                .italics()
                .color(palette.secondary),
        )
        .on_hover_text(TRACKERS_EXPLAINED);
    }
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
    use super::{Allow, Look, Pressed, Shown, WebBubble, draw, image_offers, trackers_text};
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
            images: ImagePolicy::default(),
            pressed: super::Pressed::Neither,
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
        bubble.refresh(ImagePolicy::default(), Marks::default(), &ctx);
        assert!(drawn(&bubble));
        let mut approving = Marks::default();
        approving.sites.approved = vec!["evil.example".into()];
        bubble.refresh(ImagePolicy::default(), approving.clone(), &ctx);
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
            images: ImagePolicy::default(),
            pressed: super::Pressed::Neither,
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

    fn hosts(hosts: &[&str]) -> Vec<Vec<String>> {
        hosts.iter().map(|host| vec![host.to_string()]).collect()
    }

    fn policy(all: bool, sites: &[&str]) -> ImagePolicy {
        ImagePolicy {
            all,
            sites: sites.iter().map(|site| site.to_string()).collect(),
            ..ImagePolicy::default()
        }
    }

    #[test]
    fn the_button_shows_while_no_image_has_every_source_on_an_image_site() {
        let page = vec![vec![
            "img.shop.example".to_string(),
            "cdn.mail.example".to_string(),
        ]];
        assert_eq!(
            Pressed::toggled(&policy(false, &["mail.example"]), &page),
            Pressed::Show
        );
        assert_eq!(
            Pressed::toggled(&policy(false, &["mail.example", "shop.example"]), &page),
            Pressed::Hide
        );
        assert_eq!(Pressed::toggled(&policy(true, &[]), &page), Pressed::Hide);
    }

    #[test]
    fn a_message_from_your_own_address_offers_neither_it_nor_its_domain() {
        let images = ImagePolicy {
            recipient: std::sync::Arc::new(zirbe_store::Recipient::new([
                "david@anderix.com",
                "me@alias.example",
            ])),
            ..ImagePolicy::default()
        };
        for own in ["David@Anderix.com", "me@alias.example"] {
            assert_eq!(
                image_offers(
                    &Settings::default(),
                    &images,
                    Some(&from(own)),
                    &hosts(&["img.shop.example"])
                ),
                vec![Allow::Site("shop.example".into())]
            );
        }
        assert_eq!(
            image_offers(
                &Settings::default(),
                &images,
                Some(&from("friend@anderix.com")),
                &[]
            )
            .len(),
            2
        );
    }

    #[test]
    fn the_button_hides_whenever_a_picture_of_the_page_is_allowed() {
        let page = hosts(&["img.shop.example", "cdn.mail.example"]);
        assert_eq!(Pressed::toggled(&policy(true, &[]), &page), Pressed::Hide);
        assert_eq!(
            Pressed::toggled(&policy(false, &["mail.example"]), &page),
            Pressed::Hide
        );
        assert_eq!(
            Pressed::toggled(&policy(false, &["other.example"]), &page),
            Pressed::Show
        );
        assert_eq!(Pressed::toggled(&policy(false, &[]), &page), Pressed::Show);
    }

    #[test]
    fn the_menu_offers_only_the_sites_whose_pictures_are_blocked() {
        let page = hosts(&[
            "img.shop.example",
            "cdn.mail.example",
            "a.photos.example",
            "cdn.fourth.example",
        ]);
        let mut settings = Settings::default();
        settings.add_image_site("mail.example").unwrap();
        let sender = from("news@shop.example");
        let sites = |images: &ImagePolicy| -> Vec<Allow> {
            image_offers(&settings, images, Some(&sender), &page)
                .into_iter()
                .filter(|offer| matches!(offer, Allow::Site(_)))
                .collect()
        };
        assert_eq!(
            sites(&policy(false, &["mail.example"])),
            vec![
                Allow::Site("shop.example".into()),
                Allow::Site("photos.example".into()),
                Allow::Site("fourth.example".into()),
            ]
        );
        assert_eq!(sites(&policy(false, &[])).len(), 3);
        assert!(!sites(&policy(false, &[])).contains(&Allow::Site("mail.example".into())));
        assert_eq!(sites(&policy(true, &["mail.example"])), Vec::new());
    }

    #[test]
    fn a_listed_domain_offers_neither_its_sender_nor_itself() {
        let mut settings = Settings::default();
        settings.add_image_sender("shop.example").unwrap();
        assert_eq!(
            image_offers(
                &settings,
                &ImagePolicy::default(),
                Some(&from("news@mail.shop.example")),
                &[]
            ),
            Vec::new()
        );
    }

    #[test]
    fn the_menu_offers_the_sender_its_domain_and_three_image_sites_in_order() {
        let settings = Settings::default();
        let offers = image_offers(
            &settings,
            &ImagePolicy::default(),
            Some(&from("News@Shop.example")),
            &hosts(&[
                "img.shop.example",
                "cdn.mail.example",
                "img.shop.example",
                "a.photos.example",
                "s3.amazonaws.com",
                "cdn.fourth.example",
            ]),
        );
        assert_eq!(
            offers,
            vec![
                Allow::Sender("news@shop.example".into()),
                Allow::Sender("shop.example".into()),
                Allow::Site("shop.example".into()),
                Allow::Site("mail.example".into()),
                Allow::Site("photos.example".into()),
            ]
        );
    }

    #[test]
    fn the_menu_leaves_out_refused_and_listed_entries() {
        let mut settings = Settings::default();
        settings.add_image_site("mail.example").unwrap();
        let offers = image_offers(
            &settings,
            &ImagePolicy::default(),
            Some(&from("friend@gmail.com")),
            &hosts(&["co.uk", "cdn.mail.example", "img.shop.example"]),
        );
        assert_eq!(
            offers,
            vec![
                Allow::Sender("friend@gmail.com".into()),
                Allow::Site("shop.example".into()),
            ]
        );
        settings.add_image_sender("gmail.com").unwrap_err();
        settings.add_image_sender("friend@gmail.com").unwrap();
        assert_eq!(
            image_offers(
                &settings,
                &ImagePolicy::default(),
                Some(&from("friend@gmail.com")),
                &[]
            ),
            Vec::new()
        );
    }

    #[test]
    fn a_warned_message_offers_neither_its_sender_nor_its_domain() {
        let warned = Message {
            warnings: vec![zirbe_store::Warning::Invisible],
            ..from("news@shop.example")
        };
        assert_eq!(
            image_offers(
                &Settings::default(),
                &ImagePolicy::default(),
                Some(&warned),
                &hosts(&["img.shop.example"])
            ),
            vec![Allow::Site("shop.example".into())]
        );
    }

    #[test]
    fn the_count_reads_one_tracker_or_many_and_nothing_for_none() {
        assert_eq!(trackers_text(0), None);
        assert_eq!(trackers_text(1).as_deref(), Some("1 tracker left out"));
        assert_eq!(trackers_text(3).as_deref(), Some("3 trackers left out"));
    }

    #[test]
    fn your_own_message_offers_only_its_image_sites() {
        assert_eq!(
            image_offers(
                &Settings::default(),
                &ImagePolicy::default(),
                None,
                &hosts(&["img.shop.example"])
            ),
            vec![Allow::Site("shop.example".into())]
        );
    }
}
