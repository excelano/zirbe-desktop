// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::collections::{HashMap, HashSet};
use std::io::Read;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender, TryRecvError};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{Duration, Instant};

use anyrender::render_to_buffer;
use anyrender_vello_cpu::VelloCpuImageRenderer;
use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use blitz_dom::{
    Attribute, BaseDocument, BoundingRect, CopyStyleGetters, DocumentConfig, LocalName, NodeData,
    NodeId, QualName, UserAgentStylesheet, local_name, ns,
};
use blitz_html::HtmlDocument;
use blitz_traits::net::{Bytes, NetHandler, NetProvider, Request};
use blitz_traits::shell::{ColorScheme, Viewport};
use eframe::egui::{
    self, Align, Color32, ColorImage, CursorIcon, Rect, Sense, TextureHandle, TextureOptions, Ui,
    pos2, vec2,
};
use parley::{Affinity, Cursor, Selection};
use style::computed_values::overflow_x::T as Overflow;
use style::values::computed::Size;
use zirbe_store::{
    Message, Query, Recipient, Sites, Targets, Tracker, by_url, declared, destination, judge,
    names_site, shown_host,
};

use crate::settings::{Settings, site_listed};
use crate::trust::{self, Trust};

pub const PROBE: f32 = 320.0;
pub const FLUID: f32 = 720.0;
const TILE: u32 = 2048;
const FOUND: Color32 = Color32::from_rgba_unmultiplied_const(255, 196, 0, 110);
const BASE_URL: &str = "zirbe-message://local/";
const TALLEST: u32 = 40_000;
const IMAGE_LIMIT: u64 = 10 * 1024 * 1024;
const IMAGE_TIMEOUT: Duration = Duration::from_secs(20);
const FETCHERS: usize = 4;
const SETTLE: Duration = Duration::from_millis(250);
const REDIRECTS: usize = 5;
const MARK: &str = "data-zirbe";
const HOLDER_MARK: &str = "data-zirbe-holder";
const SHOWN_PATH: usize = 60;
const PLACING: usize = 3;
const MARKS_CSS: &str = "\
[data-zirbe=link], [data-zirbe=link] *, [data-zirbe=host] {
  color: #C62828 !important; font-weight: bold !important;
}
[data-zirbe=link], [data-zirbe=link] *, [data-zirbe=host], [data-zirbe=address] {
  -webkit-text-fill-color: currentcolor !important;
}
[data-zirbe=link] { overflow: visible !important; text-overflow: clip !important; }
[data-zirbe=link], [data-zirbe=link] *, [data-zirbe-holder] {
  letter-spacing: normal !important; word-spacing: normal !important;
}
[data-zirbe=link], [data-zirbe=link] *, [data-zirbe-holder] {
  vertical-align: baseline !important;
}
[data-zirbe=link], [data-zirbe=link] * {
  text-decoration-thickness: auto !important; text-underline-offset: auto !important;
  text-decoration-color: currentcolor !important;
}
[data-zirbe=link]::first-letter, [data-zirbe=link] *::first-letter, [data-zirbe=host]::first-letter {
  color: #C62828 !important; font-size: inherit !important; visibility: visible !important;
  opacity: 1 !important;
}
[data-zirbe=link]::before, [data-zirbe=link]::after,
[data-zirbe=link] *::before, [data-zirbe=link] *::after,
[data-zirbe=host]::before, [data-zirbe=host]::after,
[data-zirbe-holder]::before, [data-zirbe-holder]::after,
[data-zirbe=address]::before, [data-zirbe=address]::after {
  content: none !important;
}
[data-zirbe=host], [data-zirbe=address] {
  display: inline !important; visibility: visible !important; opacity: 1 !important;
  position: static !important; font-style: normal !important; font-size: max(15px, 1em) !important;
  font-family: sans-serif !important; letter-spacing: normal !important;
  word-spacing: normal !important; vertical-align: baseline !important; margin: 0 !important;
  padding: 0 !important; text-indent: 0 !important; transform: none !important; zoom: 1 !important;
  text-decoration: none !important; float: none !important; width: auto !important;
  height: auto !important; max-width: none !important; max-height: none !important;
  min-width: 0 !important; min-height: 0 !important; overflow: visible !important;
  line-height: normal !important; translate: none !important; scale: none !important;
  rotate: none !important; clip-path: none !important; filter: none !important;
  mask: none !important; mix-blend-mode: normal !important; text-transform: none !important;
  font-stretch: normal !important; font-variation-settings: normal !important;
  font-feature-settings: normal !important; font-variant: normal !important;
  direction: ltr !important; unicode-bidi: isolate !important;
  writing-mode: horizontal-tb !important; white-space: normal !important;
  font-size-adjust: none !important; border: 0 !important; outline: none !important;
  contain: none !important; content-visibility: visible !important;
}
[data-zirbe-holder] {
  display: inline !important; visibility: visible !important; opacity: 1 !important;
  position: static !important; overflow: visible !important; zoom: 1 !important;
  transform: none !important; translate: none !important; scale: none !important;
  rotate: none !important; clip-path: none !important; filter: none !important;
  mask: none !important; text-decoration: none !important; mix-blend-mode: normal !important;
  line-height: normal !important; font-size: max(15px, 1em) !important; float: none !important;
  margin: 0 !important; padding: 0 !important; border: 0 !important; outline: none !important;
  contain: none !important; content-visibility: visible !important; width: auto !important;
  height: auto !important; max-width: none !important; max-height: none !important;
  min-width: 0 !important; min-height: 0 !important;
}
[data-zirbe=host], [data-zirbe=address], [data-zirbe-holder] {
  flex: none !important; order: 0 !important; grid-area: auto !important;
  z-index: auto !important; columns: auto !important; column-rule: none !important;
}
[data-zirbe=lock] {
  position: absolute !important; display: block !important; box-sizing: border-box !important;
  width: 20px !important; height: 20px !important; margin: 0 !important; padding: 2px 0 0 !important;
  border: 2px solid #212121 !important; border-radius: 3px !important; background: #FFD600 !important;
  visibility: visible !important; opacity: 1 !important; z-index: 2147483647 !important;
  line-height: 0 !important; font-size: 0 !important; transform: none !important;
  translate: none !important; scale: none !important; rotate: none !important;
  clip-path: none !important; filter: none !important; mask: none !important;
}
[data-zirbe=unseen] { display: none !important; }
[data-zirbe=shackle] {
  display: block !important; visibility: visible !important; box-sizing: border-box !important;
  width: 8px !important; height: 6px !important; margin: 0 auto !important;
  border: 2px solid #212121 !important; border-bottom: 0 !important;
  border-radius: 4px 4px 0 0 !important;
}
[data-zirbe=case] {
  display: block !important; visibility: visible !important; width: 12px !important;
  height: 7px !important; margin: 0 auto !important; border-radius: 1px !important;
  background: #212121 !important;
}
";
const QR_STYLE: &str = "display: block; margin: 4px 0; font: 15px sans-serif";
const BLOCKED_STYLE: &str = "display: inline-block; border: 1px solid #c8c8c8; padding: 2px 6px; \
     color: #666; font: 12px sans-serif; word-break: normal; overflow-wrap: normal";

enum Command {
    Render {
        width: u32,
        scale: f32,
        measure: bool,
    },
    Point {
        x: f32,
        y: f32,
        click: bool,
    },
    Find(String),
    Loaded,
    Stop,
}

struct Rendered {
    width: u32,
    scale: f32,
    height: u32,
    natural: Option<f32>,
    tiles: Vec<ColorImage>,
    text: String,
    found: Found,
}

/// Where a query's words are drawn, in the page's own coordinates.
#[derive(Default)]
struct Found {
    query: String,
    places: Vec<Rect>,
}

enum Reply {
    Rendered(Rendered),
    Found(Found),
    Link { link: Option<Link>, click: bool },
}

pub struct Link {
    pub href: String,
    pub text: String,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Marks {
    pub sites: Sites,
    pub claimed: Option<String>,
    pub targets: Arc<Targets>,
    pub as_addresses: bool,
}

impl Marks {
    pub fn new(settings: &Settings, message: Option<&Message>, trust: &Trust) -> Marks {
        Marks {
            sites: trust::sites(settings, message, trust),
            claimed: message
                .and_then(|message| message.from.as_ref())
                .and_then(|from| from.claimed.clone()),
            targets: Arc::clone(trust.targets()),
            as_addresses: settings.links_as_addresses,
        }
    }

    pub fn judge(&self, href: &str, text: &str) -> Option<zirbe_store::Link> {
        judge(
            href,
            text,
            &self.sites,
            self.claimed.as_deref(),
            &self.targets,
        )
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Fit {
    pub layout: f32,
    pub zoom: f32,
}

pub fn fit(natural: f32, room: f32) -> Fit {
    let layout = if natural > PROBE {
        natural
    } else {
        room.min(FLUID)
    };
    Fit {
        layout,
        zoom: (room / layout).min(1.0),
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sizing {
    Bubble,
    Fill,
}

impl Sizing {
    pub fn fit(self, natural: Option<f32>, room: f32) -> Fit {
        match (self, natural) {
            (Sizing::Bubble, Some(natural)) => fit(natural, room),
            (Sizing::Bubble, None) => Fit {
                layout: room.min(FLUID),
                zoom: 1.0,
            },
            (Sizing::Fill, Some(natural)) if natural > room => fit(natural, room),
            (Sizing::Fill, _) => Fit {
                layout: room,
                zoom: 1.0,
            },
        }
    }
}

#[derive(Clone, Default, PartialEq)]
pub struct ImagePolicy {
    pub all: bool,
    pub sites: Vec<String>,
    pub recipient: Arc<Recipient>,
}

impl ImagePolicy {
    fn allows(&self, source: &str) -> bool {
        self.all
            || url::Url::parse(source.trim()).is_ok_and(|url| {
                matches!(url.scheme(), "https" | "http")
                    && url
                        .host_str()
                        .is_some_and(|host| site_listed(&self.sites, host))
            })
    }

    pub fn loads(&self, host: &str) -> bool {
        self.all || site_listed(&self.sites, host)
    }
}

#[derive(Default)]
struct Trackers {
    elements: AtomicUsize,
    stopped: Mutex<HashSet<String>>,
}

impl Trackers {
    fn count(&self) -> usize {
        self.elements.load(Ordering::Relaxed) + self.stopped.lock().expect("trackers lock").len()
    }
}

pub struct Page {
    commands: Sender<Command>,
    trackers: Arc<Trackers>,
    image_hosts: Arc<Mutex<Vec<Vec<String>>>>,
    replies: Receiver<Reply>,
    tiles: Vec<(TextureHandle, f32)>,
    shown: Option<(u32, f32)>,
    asked: Option<(u32, f32, bool)>,
    height: u32,
    natural: Option<f32>,
    matched: bool,
    hovered: Option<String>,
    clicked: Option<Link>,
    pointer: Option<egui::Pos2>,
    area: Option<egui::Response>,
    ended: bool,
    text: String,
    finding: String,
    found: Found,
    current: bool,
    revealing: bool,
}

impl Page {
    pub fn new(html: String, images: ImagePolicy, marks: Marks, window: egui::Context) -> Page {
        let (commands, inbox) = mpsc::channel();
        let (outbox, replies) = mpsc::channel();
        let wake = commands.clone();
        let trackers = Arc::new(Trackers::default());
        let image_hosts = Arc::default();
        let answers = Answers {
            outbox,
            window,
            trackers: Arc::clone(&trackers),
            image_hosts: Arc::clone(&image_hosts),
        };
        std::thread::Builder::new()
            .name("web view".into())
            .spawn(move || Renderer::new(html, images, marks, wake, answers).run(inbox))
            .expect("a thread for the web view");
        Page {
            commands,
            trackers,
            image_hosts,
            replies,
            tiles: Vec::new(),
            shown: None,
            asked: None,
            height: 0,
            natural: None,
            matched: false,
            hovered: None,
            clicked: None,
            pointer: None,
            area: None,
            ended: false,
            text: String::new(),
            finding: String::new(),
            found: Found::default(),
            current: false,
            revealing: false,
        }
    }

    pub fn trackers(&self) -> usize {
        self.trackers.count()
    }

    pub fn image_hosts(&self) -> Vec<Vec<String>> {
        self.image_hosts.lock().expect("image hosts lock").clone()
    }

    pub fn area(&self) -> Option<&egui::Response> {
        self.area.as_ref()
    }

    /// Whether the page has been drawn, so the reader can see the message.
    pub fn ready(&self) -> bool {
        self.matched && !self.tiles.is_empty()
    }

    pub fn text(&self) -> &str {
        &self.text
    }

    /// Marks the words of a query on the page, or none for an empty one.
    pub fn find(&mut self, query: &str) {
        if self.finding != query {
            self.finding = query.to_string();
            let _ = self.commands.send(Command::Find(query.to_string()));
        }
    }

    /// Follows Find's current message: the page scrolls to its first marked
    /// word when its message becomes the current one, or when asked again, once
    /// the page is drawn and searched.
    pub fn follow(&mut self, current: bool, again: bool) {
        self.revealing |= current && (again || !self.current);
        self.revealing &= current;
        self.current = current;
    }

    pub fn take_click(&mut self) -> Option<Link> {
        self.clicked.take()
    }

    pub fn fit(&self, sizing: Sizing, room: f32) -> Fit {
        sizing.fit(self.natural, room)
    }

    pub fn show(&mut self, ui: &mut Ui) {
        let room = ui.available_width().max(200.0);
        self.show_fitted(ui, Sizing::Fill, room);
    }

    pub fn show_fitted(&mut self, ui: &mut Ui, sizing: Sizing, room: f32) {
        self.area = None;
        let ctx = ui.ctx().clone();
        let mut newest = None;
        loop {
            match self.replies.try_recv() {
                Ok(Reply::Rendered(rendered)) => newest = Some(rendered),
                Ok(Reply::Found(found)) => self.found = found,
                Ok(Reply::Link { link, click }) => {
                    if click {
                        self.clicked = link;
                    } else {
                        self.hovered = link.map(|link| link.href);
                    }
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.ended = true;
                    break;
                }
            }
        }
        let points = ctx.pixels_per_point();
        if let Some(rendered) = newest {
            self.height = rendered.height;
            self.natural = rendered.natural;
            self.found = rendered.found;
            if self.text != rendered.text {
                self.text = rendered.text;
                ctx.request_repaint();
            }
            let mut top = 0.0;
            self.tiles = rendered
                .tiles
                .into_iter()
                .enumerate()
                .map(|(index, image)| {
                    let height = image.size[1] as f32;
                    let texture = ctx.load_texture(
                        format!("email tile {index}"),
                        image,
                        TextureOptions::LINEAR,
                    );
                    let placed = (texture, top);
                    top += height;
                    placed
                })
                .collect();
            self.shown = Some((rendered.width, rendered.scale));
        }

        let fit = self.fit(sizing, room);
        let scale = points * fit.zoom;
        let wanted = ((fit.layout * scale).round() as u32, scale);
        let measure = matches!(sizing, Sizing::Bubble);
        if self.asked != Some((wanted.0, wanted.1, measure)) {
            self.asked = Some((wanted.0, wanted.1, measure));
            let _ = self.commands.send(Command::Render {
                width: wanted.0,
                scale,
                measure,
            });
        }
        if self.tiles.is_empty() && self.ended {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| ui.label("This email could not be shown."));
            return;
        }
        self.matched |= self.shown == Some(wanted);
        if !self.ready() {
            ui.add_space(24.0);
            ui.vertical_centered(|ui| ui.spinner());
            return;
        }

        let (pixels, shown_scale) = self.shown.unwrap_or((wanted.0, scale));
        let per_pixel = fit.layout * fit.zoom / pixels.max(1) as f32;
        let height = self.height as f32 * per_pixel;
        let (rect, response) =
            ui.allocate_exact_size(vec2(pixels as f32 * per_pixel, height), Sense::click());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, Color32::WHITE);
        let uv = Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0));
        for (texture, top) in &self.tiles {
            let spot = Rect::from_min_size(
                rect.min + vec2(0.0, top * per_pixel),
                texture.size_vec2() * per_pixel,
            );
            if ui.is_rect_visible(spot) && spot.intersects(rect) {
                painter.image(texture.id(), spot, uv, Color32::WHITE);
            }
        }

        if self.found.query == self.finding {
            let per_unit = per_pixel * shown_scale;
            let on_screen = |place: &Rect| {
                Rect::from_min_max(
                    rect.min + place.min.to_vec2() * per_unit,
                    rect.min + place.max.to_vec2() * per_unit,
                )
            };
            for place in &self.found.places {
                painter.rect_filled(on_screen(place), 2.0, FOUND);
            }
            if std::mem::take(&mut self.revealing) {
                match self.found.places.first() {
                    Some(place) => ui.scroll_to_rect(on_screen(place), Some(Align::Center)),
                    None => ui.scroll_to_rect(rect, Some(Align::TOP)),
                }
            }
        }

        if let Some(at) = response.hover_pos() {
            let inside = (at - rect.min) / (per_pixel * shown_scale);
            if self.pointer != Some(at) {
                self.pointer = Some(at);
                let _ = self.commands.send(Command::Point {
                    x: inside.x,
                    y: inside.y,
                    click: false,
                });
            }
            if let Some(href) = &self.hovered {
                ctx.set_cursor_icon(CursorIcon::PointingHand);
                response.clone().on_hover_text_at_pointer(href);
            }
            if response.clicked() {
                let _ = self.commands.send(Command::Point {
                    x: inside.x,
                    y: inside.y,
                    click: true,
                });
            }
        } else {
            self.pointer = None;
            self.hovered = None;
        }
        self.area = Some(response);
    }
}

impl Drop for Page {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Stop);
    }
}

/// The render thread's replies to its page, each of which wakes the window to
/// take it.
struct Answers {
    outbox: Sender<Reply>,
    window: egui::Context,
    trackers: Arc<Trackers>,
    image_hosts: Arc<Mutex<Vec<Vec<String>>>>,
}

impl Answers {
    fn send(&self, reply: Reply) -> bool {
        let sent = self.outbox.send(reply).is_ok();
        self.window.request_repaint();
        sent
    }
}

struct Renderer {
    html: String,
    images: Arc<ImagePolicy>,
    marks: Marks,
    wake: Sender<Command>,
    answers: Answers,
    document: Option<HtmlDocument>,
    marked: Marked,
    built: Option<(u32, f32, bool)>,
    fetched: Fetched,
    scanned: Scanned,
    seen: HashMap<u64, Vec<String>>,
    size: Option<(u32, f32, bool)>,
    natural: Option<f32>,
    grown: bool,
    finding: String,
}

impl Renderer {
    fn new(
        html: String,
        images: ImagePolicy,
        marks: Marks,
        wake: Sender<Command>,
        answers: Answers,
    ) -> Renderer {
        Renderer {
            html: format!("<!DOCTYPE html>\n{html}"),
            images: Arc::new(images),
            marks,
            wake,
            answers,
            document: None,
            marked: Marked::default(),
            built: None,
            fetched: Fetched::default(),
            scanned: Scanned::default(),
            seen: HashMap::new(),
            size: None,
            natural: None,
            grown: false,
            finding: String::new(),
        }
    }

    /// Renders on each new size at once, and after images load only once the
    /// loads have gone quiet for `SETTLE` or have kept on for that long, so a
    /// page of many pictures is not drawn again for each one.
    fn run(mut self, inbox: Receiver<Command>) {
        while let Ok(first) = inbox.recv() {
            let mut render = None;
            let mut loaded: Option<Instant> = None;
            let mut next = Some(first);
            while let Some(command) = next {
                match command {
                    Command::Render {
                        width,
                        scale,
                        measure,
                    } => render = Some((width, scale, measure)),
                    Command::Find(query) => {
                        self.finding = query;
                        if !self.answers.send(Reply::Found(self.found())) {
                            return;
                        }
                    }
                    Command::Loaded => loaded = loaded.or(Some(Instant::now())),
                    Command::Stop => return,
                    Command::Point { x, y, click } => {
                        let link = self.link_at(x, y);
                        if !self.answers.send(Reply::Link { link, click }) {
                            return;
                        }
                    }
                }
                next = match (inbox.try_recv(), loaded) {
                    (Ok(command), _) => Some(command),
                    (Err(_), Some(since)) if render.is_none() => {
                        let left = SETTLE.saturating_sub(since.elapsed());
                        inbox.recv_timeout(left).ok()
                    }
                    (Err(_), _) => None,
                };
            }
            let loaded = loaded.is_some();
            if let Some(size) = render {
                self.size = Some(size);
            }
            if (render.is_some() || loaded)
                && let Some((width, scale, measure)) = self.size
            {
                let rendered = self.render(width, scale, measure);
                if !self.answers.send(Reply::Rendered(rendered)) {
                    return;
                }
            }
        }
    }

    fn document(&mut self, width: u32, scale: f32, fetch: bool) -> &mut HtmlDocument {
        if self.built != Some((width, scale, fetch)) {
            let mut seen = HashMap::new();
            let mut parse = |allowed: HashSet<String>| {
                let provider = Arc::new(Provider {
                    allowed,
                    policy: Arc::clone(&self.images),
                    trackers: Arc::clone(&self.answers.trackers),
                    fetched: Arc::clone(&self.fetched),
                    scanned: Arc::clone(&self.scanned),
                    wake: self.wake.clone(),
                    jobs: OnceLock::new(),
                });
                let config = DocumentConfig {
                    viewport: Some(Viewport::new(width, 800, scale, ColorScheme::Light)),
                    base_url: Some(BASE_URL.into()),
                    ua_stylesheets: vec![UserAgentStylesheet::default_sheet(), marks_sheet()],
                    net_provider: Some(Arc::clone(&provider) as Arc<dyn NetProvider>),
                    ..DocumentConfig::default()
                };
                let mut document = HtmlDocument::from_html(&self.html, config);
                drop_compressed_svgs(&mut document);
                let left_out = leave_out_trackers(&mut document, &self.images.recipient);
                self.answers
                    .trackers
                    .elements
                    .store(left_out, Ordering::Relaxed);
                *self.answers.image_hosts.lock().expect("image hosts lock") =
                    image_hosts(&document);
                label_blocked_images(&mut document, &self.images);
                add_qr_links(&mut document, &provider, &mut seen);
                let marked = mark_links(&mut document, &self.marks);
                (document, marked)
            };
            let (mut probe, marked) = parse(HashSet::new());
            probe.resolve(0.0);
            let cells = cellless_runs(&probe);
            let allowed = if fetch {
                image_sources(&probe, &self.images)
            } else {
                HashSet::new()
            };
            let (document, marked) = if cells.is_empty() && allowed.is_empty() {
                (probe, marked)
            } else {
                let (mut document, marked) = parse(allowed);
                add_cells(&mut document, &cells);
                drop_compressed_svgs(&mut document);
                document.resolve(0.0);
                (document, marked)
            };
            self.document = Some(document);
            self.marked = marked;
            self.built = Some((width, scale, fetch));
            self.seen = seen;
        }
        self.document.as_mut().expect("a document")
    }

    fn render(&mut self, width: u32, scale: f32, measure: bool) -> Rendered {
        if measure && self.natural.is_none() {
            let probe = (PROBE * scale).round() as u32;
            self.natural = Some(content_width(self.document(probe, scale, false)));
        }
        let natural = self.natural;
        if self.scanned_since() {
            self.built = None;
        }
        self.document(width, scale, true);
        let document = self.document.as_mut().expect("a document");
        document.handle_messages();
        document.set_viewport(Viewport::new(width, 800, scale, ColorScheme::Light));
        document.resolve(0.0);
        let height = ((content_height(document) * scale).ceil() as u32).clamp(1, TALLEST);
        document.set_viewport(Viewport::new(width, height, scale, ColorScheme::Light));
        document.resolve(0.0);
        for _ in 0..PLACING {
            if !place_locks(document, &mut self.marked.locks) {
                break;
            }
            document.resolve(0.0);
        }
        let tiles = (0..height)
            .step_by(TILE as usize)
            .map(|top| {
                let tall = TILE.min(height - top);
                document.set_viewport_scroll(blitz_dom::Point {
                    x: 0.0,
                    y: f64::from(top) / f64::from(scale),
                });
                let pixels = render_to_buffer::<VelloCpuImageRenderer, _>(
                    |scene| {
                        blitz_paint::paint_scene(scene, document, scale as f64, width, tall, 0, 0)
                    },
                    width,
                    tall,
                );
                ColorImage::from_rgba_premultiplied([width as usize, tall as usize], &pixels)
            })
            .collect();
        document.set_viewport_scroll(blitz_dom::Point { x: 0.0, y: 0.0 });
        let reached = content_width(document);
        let natural = if !self.grown && reached > width as f32 / scale + 1.0 {
            self.grown = true;
            Some(natural.map_or(reached, |natural| natural.max(reached)))
        } else {
            natural
        };
        self.natural = natural;
        let text = drawn_text(document);
        Rendered {
            width,
            scale,
            height,
            natural,
            tiles,
            text,
            found: self.found(),
        }
    }

    fn found(&self) -> Found {
        let query = Query::new(&self.finding);
        Found {
            query: self.finding.clone(),
            places: match &self.document {
                Some(document) if !query.is_empty() => places(document, &query),
                _ => Vec::new(),
            },
        }
    }

    fn scanned_since(&self) -> bool {
        let scanned = self.scanned.lock().expect("scanned lock");
        self.seen.iter().any(|(key, links)| {
            links.is_empty() && scanned.get(key).is_some_and(|found| !found.is_empty())
        })
    }

    fn link_at(&self, x: f32, y: f32) -> Option<Link> {
        let document = self.document.as_ref()?;
        let (x, y) = (f64::from(x), f64::from(y));
        document
            .tree()
            .iter()
            .filter(|(_, node)| node.data.is_element_with_tag_name(&local_name!("a")))
            .filter_map(|(id, node)| Some((id, followable(node.data.attr(local_name!("href"))?)?)))
            .find(|(id, _)| {
                let mut areas = Vec::new();
                link_areas(document, *id, &mut areas);
                areas.iter().any(|area| {
                    x >= area.x
                        && x < area.x + area.width
                        && y >= area.y
                        && y < area.y + area.height
                })
            })
            .map(|(id, href)| Link {
                href,
                text: self.marked.texts.get(&id).cloned().unwrap_or_else(|| {
                    document
                        .get_node(id)
                        .map(|node| node.text_content())
                        .unwrap_or_default()
                }),
            })
    }
}

fn drawn_text(document: &BaseDocument) -> String {
    let mut texts: Vec<(NodeId, &str)> = document
        .tree()
        .iter()
        .filter_map(|(id, node)| {
            let layout = node.element_data()?.inline_layout_data.as_ref()?;
            Some((id, layout.text.as_str()))
        })
        .collect();
    texts.sort_by_key(|(id, _)| *id);
    let texts: Vec<&str> = texts.into_iter().map(|(_, text)| text).collect();
    texts.join("\n")
}

fn places(document: &BaseDocument, query: &Query) -> Vec<Rect> {
    let mut places = Vec::new();
    for (id, node) in document.tree().iter() {
        let Some(inline) = node
            .element_data()
            .and_then(|element| element.inline_layout_data.as_ref())
        else {
            continue;
        };
        let words = query.places(&inline.text);
        if words.is_empty() {
            continue;
        }
        let Some(spot) = document.get_client_bounding_rect(id) else {
            continue;
        };
        let inset = node.unrounded_layout().padding + node.unrounded_layout().border;
        let origin = pos2(
            spot.x as f32 + inset.left,
            spot.y as f32 + inset.top + inline.block_offset,
        );
        for word in words {
            let cursor = |at, affinity| Cursor::from_byte_index(&inline.layout, at, affinity);
            let selection = Selection::new(
                cursor(word.start, Affinity::Downstream),
                cursor(word.end, Affinity::Upstream),
            );
            selection.geometry_with(&inline.layout, |area, _| {
                let place = Rect::from_min_max(
                    origin + vec2(area.x0 as f32, area.y0 as f32),
                    origin + vec2(area.x1 as f32, area.y1 as f32),
                );
                if place.is_positive() {
                    places.push(place);
                }
            });
        }
    }
    places.sort_by(|a, b| {
        a.min
            .y
            .total_cmp(&b.min.y)
            .then(a.min.x.total_cmp(&b.min.x))
    });
    places
}

/// How far down the page's content reaches. The root box alone falls short
/// when a template sets `height: 100%` on it, or lays its content out of flow.
fn content_height(document: &BaseDocument) -> f32 {
    let layout = document.root_element().final_layout();
    let elements = document
        .tree()
        .iter()
        .filter(|(_, node)| node.data.downcast_element().is_some())
        .filter_map(|(id, _)| document.get_client_bounding_rect(id))
        .map(|rect| (rect.y + rect.height) as f32);
    elements.fold(
        layout
            .size
            .height
            .max(layout.scrollable_overflow_rect.bottom()),
        f32::max,
    )
}

fn content_width(document: &BaseDocument) -> f32 {
    let root = document.root_element();
    let mut widest = root.final_layout().size.width;
    let mut stack = vec![(root.id, f32::INFINITY)];
    while let Some((id, clip)) = stack.pop() {
        let Some(node) = document.get_node(id) else {
            continue;
        };
        let mut inner = clip;
        if node.data.downcast_element().is_some()
            && let Some(rect) = document.get_client_bounding_rect(id)
            && let Some(styles) = node.primary_styles()
        {
            let left = rect.x as f32;
            let right = left + rect.width as f32;
            let visible = styles.clone_overflow_x() == Overflow::Visible;
            let reach = if visible {
                left + node.final_layout().scrollable_overflow_rect.right()
            } else {
                right
            };
            widest = widest.max(reach.max(right).min(clip));
            let fixed = matches!(
                &styles.get_position().width,
                Size::LengthPercentage(width) if width.0.to_length().is_some()
            );
            if !visible && fixed {
                inner = clip.min(right);
            }
        }
        stack.extend(node.children.iter().map(|&child| (child, inner)));
    }
    widest
}

fn followable(href: &str) -> Option<String> {
    let href = href.trim();
    ["https:", "http:", "mailto:"]
        .iter()
        .any(|scheme| {
            href.len() > scheme.len()
                && href
                    .get(..scheme.len())
                    .is_some_and(|start| start.eq_ignore_ascii_case(scheme))
        })
        .then(|| href.to_string())
}

fn link_areas(document: &BaseDocument, id: NodeId, areas: &mut Vec<BoundingRect>) {
    match document.inline_fragment_rects(id) {
        Some(fragments) => areas.extend(fragments),
        None => areas.extend(document.get_client_bounding_rect(id)),
    }
    let Some(node) = document.get_node(id) else {
        return;
    };
    for &child in &node.children {
        if document
            .get_node(child)
            .is_some_and(|child| child.data.downcast_element().is_some())
        {
            link_areas(document, child, areas);
        }
    }
}

fn remote(source: &str) -> bool {
    let source = source.trim_start();
    !source.is_empty()
        && !source
            .get(..5)
            .is_some_and(|start| start.eq_ignore_ascii_case("data:"))
}

fn image_sources(document: &BaseDocument, policy: &ImagePolicy) -> HashSet<String> {
    images(document)
        .into_iter()
        .map(|image| web_sources(document, &image))
        .filter(|urls| admitted(urls, policy))
        .flatten()
        .map(String::from)
        .collect()
}

fn web_sources(document: &BaseDocument, image: &[NodeId]) -> Vec<url::Url> {
    image
        .iter()
        .filter_map(|id| document.get_node(*id))
        .filter(|node| !svg_image(node))
        .flat_map(sources)
        .filter_map(|source| web_url(&source))
        .collect()
}

fn admitted(urls: &[url::Url], policy: &ImagePolicy) -> bool {
    urls.iter().all(|url| policy.allows(url.as_str()))
}

fn image_hosts(document: &BaseDocument) -> Vec<Vec<String>> {
    let mut found = images(document);
    found.sort_by_key(|image| image.first().copied());
    found
        .into_iter()
        .map(|image| {
            let mut hosts: Vec<String> = Vec::new();
            for host in web_sources(document, &image)
                .iter()
                .filter_map(|url| url.host_str())
            {
                if !hosts.iter().any(|known| known == host) {
                    hosts.push(host.to_string());
                }
            }
            hosts
        })
        .filter(|hosts| !hosts.is_empty())
        .collect()
}

fn web_url(source: &str) -> Option<url::Url> {
    url::Url::parse(source.trim())
        .ok()
        .filter(|url| matches!(url.scheme(), "https" | "http"))
}

fn svg_image(node: &blitz_dom::Node) -> bool {
    node.data
        .downcast_element()
        .is_some_and(|element| element.name.ns == ns!(svg) && &*element.name.local == "image")
}

fn source_attribute(name: &QualName) -> bool {
    name.local == local_name!("src")
        || name.local == local_name!("srcset")
        || (name.local == local_name!("href") && (name.ns == ns!() || name.ns == ns!(xlink)))
}

fn sources(node: &blitz_dom::Node) -> Vec<String> {
    let Some(element) = node.data.downcast_element() else {
        return Vec::new();
    };
    let wanted = |name: &QualName| {
        if svg_image(node) {
            name.local == local_name!("href") && (name.ns == ns!() || name.ns == ns!(xlink))
        } else if node.data.is_element_with_tag_name(&local_name!("img")) {
            name.local == local_name!("src") || name.local == local_name!("srcset")
        } else {
            node.data.is_element_with_tag_name(&local_name!("source"))
                && name.local == local_name!("srcset")
        }
    };
    element
        .attrs()
        .iter()
        .filter(|attr| wanted(&attr.name))
        .flat_map(|attr| {
            if attr.name.local == local_name!("srcset") {
                candidates(&attr.value)
            } else {
                vec![attr.value.trim().to_string()]
            }
        })
        .filter(|source| !source.is_empty())
        .collect()
}

fn candidates(srcset: &str) -> Vec<String> {
    let mut found = Vec::new();
    let mut rest = srcset;
    loop {
        rest = rest.trim_start_matches(|c: char| c.is_ascii_whitespace() || c == ',');
        if rest.is_empty() {
            return found;
        }
        let end = rest
            .find(|c: char| c.is_ascii_whitespace())
            .unwrap_or(rest.len());
        let (url, after) = rest.split_at(end);
        found.push(url.trim_end_matches(',').to_string());
        rest = if url.ends_with(',') {
            after
        } else {
            after.find(',').map_or("", |comma| &after[comma + 1..])
        };
    }
}

fn images(document: &BaseDocument) -> Vec<Vec<NodeId>> {
    let mut attached = Vec::new();
    let mut unvisited = vec![document.root_node().id];
    while let Some(id) = unvisited.pop() {
        if let Some(node) = document.get_node(id) {
            attached.push((id, node));
            unvisited.extend(&node.children);
        }
    }
    attached
        .into_iter()
        .filter_map(|(id, node)| {
            if node.data.is_element_with_tag_name(&local_name!("picture")) {
                Some(
                    node.children
                        .iter()
                        .copied()
                        .filter(|child| {
                            document.get_node(*child).is_some_and(|child| {
                                child.data.is_element_with_tag_name(&local_name!("source"))
                                    || child.data.is_element_with_tag_name(&local_name!("img"))
                            })
                        })
                        .collect(),
                )
            } else if node.data.is_element_with_tag_name(&local_name!("img")) {
                let in_picture = node
                    .parent
                    .and_then(|parent| document.get_node(parent))
                    .is_some_and(|parent| {
                        parent
                            .data
                            .is_element_with_tag_name(&local_name!("picture"))
                    });
                (!in_picture).then(|| vec![id])
            } else {
                svg_image(node).then(|| vec![id])
            }
        })
        .collect()
}

fn leave_out_trackers(document: &mut BaseDocument, recipient: &Recipient) -> usize {
    let trackers: Vec<Vec<NodeId>> = images(document)
        .into_iter()
        .filter(|image| {
            let nodes: Vec<&blitz_dom::Node> = image
                .iter()
                .filter_map(|id| document.get_node(*id))
                .collect();
            let urls: Vec<String> = nodes
                .iter()
                .flat_map(|node| sources(node))
                .filter(|source| web_url(source).is_some())
                .collect();
            !urls.is_empty()
                && (nodes.iter().any(|node| tracker_by_look(node))
                    || urls.iter().any(|url| by_url(url, recipient).is_some()))
        })
        .collect();
    let cleared: Vec<(NodeId, QualName)> = trackers
        .iter()
        .flatten()
        .filter_map(|id| Some((*id, document.get_node(*id)?.data.attrs()?)))
        .flat_map(|(id, attrs)| {
            attrs
                .iter()
                .filter(|attr| source_attribute(&attr.name))
                .map(move |attr| (id, attr.name.clone()))
        })
        .collect();
    let mut mutator = document.mutate();
    for (id, name) in cleared {
        mutator.clear_attribute(id, name);
    }
    trackers.len()
}

fn tracker_by_look(node: &blitz_dom::Node) -> bool {
    declared(
        node.data.attr(local_name!("width")),
        node.data.attr(local_name!("height")),
        node.data.attr(local_name!("style")),
        node.data.attr(local_name!("hidden")).is_some(),
    )
    .is_some()
}

fn label_blocked_images(document: &mut BaseDocument, policy: &ImagePolicy) {
    let refused: HashSet<NodeId> = images(document)
        .into_iter()
        .filter(|image| !admitted(&web_sources(document, image), policy))
        .flatten()
        .collect();
    let refused_sources: Vec<NodeId> = refused
        .iter()
        .copied()
        .filter(|id| {
            document
                .get_node(*id)
                .is_some_and(|node| node.data.is_element_with_tag_name(&local_name!("source")))
        })
        .collect();
    let blocked: Vec<(blitz_dom::NodeId, String)> = document
        .tree()
        .iter()
        .filter(|(_, node)| node.data.is_element_with_tag_name(&local_name!("img")))
        .filter(|(id, node)| {
            refused.contains(id)
                || node
                    .data
                    .attr(local_name!("src"))
                    .is_some_and(|source| remote(source) && !policy.allows(source))
        })
        .map(|(id, node)| {
            let alt = node
                .data
                .attr(local_name!("alt"))
                .unwrap_or_default()
                .trim();
            (id, alt.to_string())
        })
        .collect();
    let mut mutator = document.mutate();
    for id in refused_sources {
        mutator.remove_node(id);
    }
    for (id, alt) in blocked {
        if alt.is_empty() {
            mutator.remove_node(id);
            continue;
        }
        let label = mutator.create_element(
            QualName::new(None, ns!(html), local_name!("span")),
            vec![Attribute {
                name: QualName::new(None, ns!(), local_name!("style")),
                value: BLOCKED_STYLE.into(),
            }],
        );
        let text = mutator.create_text_node(&alt);
        mutator.append_children(label, &[text]);
        mutator.replace_node_with(id, &[label]);
    }
}

fn source_key(source: &str) -> u64 {
    let mut hasher = std::hash::DefaultHasher::new();
    std::hash::Hash::hash(source, &mut hasher);
    std::hash::Hasher::finish(&hasher)
}

fn image_key(source: &str) -> Option<(u64, bool)> {
    let source = source.trim();
    if remote(source) {
        let url = url::Url::parse(source).ok()?;
        Some((source_key(url.as_str()), true))
    } else {
        Some((source_key(source), false))
    }
}

fn add_qr_links(
    document: &mut BaseDocument,
    provider: &Provider,
    seen: &mut HashMap<u64, Vec<String>>,
) {
    let images: Vec<(NodeId, u64, bool)> = document
        .tree()
        .iter()
        .filter(|(_, node)| node.data.is_element_with_tag_name(&local_name!("img")))
        .filter_map(|(id, node)| {
            let (key, is_remote) = image_key(node.data.attr(local_name!("src"))?)?;
            Some((id, key, is_remote))
        })
        .collect();
    let mut found = Vec::new();
    for (image, key, is_remote) in images {
        let links = match seen.get(&key) {
            Some(links) => links.clone(),
            None => {
                let known = provider
                    .scanned
                    .lock()
                    .expect("scanned lock")
                    .get(&key)
                    .cloned();
                let links = match known {
                    Some(links) => links,
                    None if is_remote => Vec::new(),
                    None => {
                        let source = document
                            .get_node(image)
                            .and_then(|node| node.data.attr(local_name!("src")))
                            .unwrap_or_default();
                        provider.scan(key, data_url(source.trim()));
                        Vec::new()
                    }
                };
                seen.insert(key, links.clone());
                links
            }
        };
        if !links.is_empty() {
            found.push((outermost_link(document, image).unwrap_or(image), links));
        }
    }
    let mut mutator = document.mutate();
    for (after, links) in found {
        let chips: Vec<NodeId> = links
            .iter()
            .filter_map(|link| {
                let host = destination(link, "")?.host_str()?.to_string();
                let chip = mutator.create_element(
                    QualName::new(None, ns!(html), local_name!("span")),
                    vec![Attribute {
                        name: style(),
                        value: QR_STYLE.into(),
                    }],
                );
                let anchor = mutator.create_element(
                    QualName::new(None, ns!(html), local_name!("a")),
                    vec![Attribute {
                        name: QualName::new(None, ns!(), local_name!("href")),
                        value: link.as_str().into(),
                    }],
                );
                let symbol = mutator.create_text_node("⧉ ");
                let named = mutator.create_text_node(&shown_host(&host));
                mutator.append_children(anchor, &[named]);
                mutator.append_children(chip, &[symbol, anchor]);
                Some(chip)
            })
            .collect();
        mutator.insert_nodes_after(after, &chips);
    }
}

fn outermost_link(document: &BaseDocument, id: NodeId) -> Option<NodeId> {
    let mut outermost = None;
    let mut parent = document.get_node(id)?.parent;
    while let Some(ancestor) = parent {
        let node = document.get_node(ancestor)?;
        if node.data.is_element_with_tag_name(&local_name!("a")) {
            outermost = Some(ancestor);
        }
        parent = node.parent;
    }
    outermost
}

fn marks_sheet() -> UserAgentStylesheet {
    static SHEET: OnceLock<UserAgentStylesheet> = OnceLock::new();
    SHEET
        .get_or_init(|| UserAgentStylesheet::parse(MARKS_CSS))
        .clone()
}

enum Content {
    Text { text: String, plain: bool },
    Image(NodeId),
    Empty,
}

struct Marking {
    link: NodeId,
    opens: bool,
    host: String,
    address: String,
    content: Content,
}

#[derive(Default)]
struct Marked {
    texts: HashMap<NodeId, String>,
    locks: Vec<Lock>,
}

struct Lock {
    badge: NodeId,
    image: NodeId,
    at: (f64, f64),
    seen: bool,
}

fn mark_links(document: &mut BaseDocument, marks: &Marks) -> Marked {
    let forged: Vec<NodeId> = document
        .tree()
        .iter()
        .filter(|(_, node)| {
            node.data.attr(LocalName::from(MARK)).is_some()
                || node.data.attr(LocalName::from(HOLDER_MARK)).is_some()
        })
        .map(|(id, _)| id)
        .collect();
    {
        let mut mutator = document.mutate();
        for id in forged {
            mutator.clear_attribute(id, mark_name());
            mutator.clear_attribute(id, holder_mark_name());
        }
    }
    let markings: Vec<Marking> = document
        .tree()
        .iter()
        .filter(|(_, node)| node.data.is_element_with_tag_name(&local_name!("a")))
        .filter_map(|(id, node)| {
            let href = followable(node.data.attr(local_name!("href"))?)?;
            if href.to_ascii_lowercase().starts_with("mailto:") {
                return None;
            }
            let text = node.text_content();
            let judged = marks.judge(&href, &text)?;
            let content = if !text.trim().is_empty() {
                let plain = node.children.iter().all(|&child| {
                    document
                        .get_node(child)
                        .is_some_and(|child| matches!(child.data, NodeData::Text(_)))
                });
                Content::Text { text, plain }
            } else {
                first_image(document, id).map_or(Content::Empty, Content::Image)
            };
            Some(Marking {
                link: id,
                opens: judged.opens_at_once(),
                host: judged.host,
                address: judged.address,
                content,
            })
        })
        .collect();
    let body = document
        .tree()
        .iter()
        .find(|(_, node)| node.data.is_element_with_tag_name(&local_name!("body")))
        .map_or(document.root_element().id, |(id, _)| id);
    let mark = |value: &str| Attribute {
        name: mark_name(),
        value: value.into(),
    };
    let mut marked = Marked::default();
    let mut mutator = document.mutate();
    for marking in markings {
        if !marking.opens {
            mutator.set_attribute(marking.link, mark_name(), "link");
        }
        let host_after = match marking.content {
            Content::Text { text, plain } => {
                let named = if marks.as_addresses {
                    let address = shown_address_of(&marking.address, &marking.host);
                    let written = mutator.create_text_node(&address);
                    let holder = mutator.create_element(
                        QualName::new(None, ns!(html), local_name!("span")),
                        vec![mark("address")],
                    );
                    mutator.append_children(holder, &[written]);
                    mutator.replace_children(marking.link, &[holder]);
                    mutator.set_attribute(marking.link, holder_mark_name(), "address");
                    marked.texts.insert(marking.link, text);
                    true
                } else {
                    plain && names_site(&text, &marking.host)
                };
                !named
            }
            Content::Image(image) if !marking.opens => {
                let span = |mutator: &mut blitz_dom::DocumentMutator, value: &str| {
                    mutator.create_element(
                        QualName::new(None, ns!(html), local_name!("span")),
                        vec![mark(value)],
                    )
                };
                let lock = span(&mut mutator, "lock");
                mutator.set_attribute(lock, style(), &placed((0.0, 0.0)));
                let shackle = span(&mut mutator, "shackle");
                let case = span(&mut mutator, "case");
                mutator.append_children(lock, &[shackle, case]);
                mutator.append_children(body, &[lock]);
                marked.locks.push(Lock {
                    badge: lock,
                    image,
                    at: (0.0, 0.0),
                    seen: true,
                });
                false
            }
            Content::Image(_) => false,
            Content::Empty => true,
        };
        if host_after && !marking.opens {
            let host = mutator.create_element(
                QualName::new(None, ns!(html), local_name!("span")),
                vec![mark("host")],
            );
            let shown = mutator.create_text_node(&format!(" ({})", shown_host(&marking.host)));
            mutator.append_children(host, &[shown]);
            mutator.insert_nodes_after(marking.link, &[host]);
        }
    }
    marked
}

fn holder_mark_name() -> QualName {
    QualName::new(None, ns!(), LocalName::from(HOLDER_MARK))
}

fn mark_name() -> QualName {
    QualName::new(None, ns!(), LocalName::from(MARK))
}

fn style() -> QualName {
    QualName::new(None, ns!(), local_name!("style"))
}

fn placed((left, top): (f64, f64)) -> String {
    format!("left: {left}px !important; top: {top}px !important")
}

fn place_locks(document: &mut BaseDocument, locks: &mut [Lock]) -> bool {
    let mut changes = Vec::new();
    for lock in locks.iter_mut() {
        let image = document
            .get_client_bounding_rect(lock.image)
            .filter(|image| image.width > 0.0 && image.height > 0.0);
        let badge = document
            .get_client_bounding_rect(lock.badge)
            .filter(|_| lock.seen);
        let at = match (image, badge) {
            (Some(image), Some(badge)) => {
                (lock.at.0 + image.x - badge.x, lock.at.1 + image.y - badge.y)
            }
            _ => lock.at,
        };
        let seen = image.is_some();
        if seen != lock.seen || (at.0 - lock.at.0).abs() > 0.5 || (at.1 - lock.at.1).abs() > 0.5 {
            lock.seen = seen;
            lock.at = at;
            changes.push((lock.badge, seen, at));
        }
    }
    if changes.is_empty() {
        return false;
    }
    let mut mutator = document.mutate();
    for (badge, seen, at) in changes {
        mutator.set_attribute(badge, mark_name(), if seen { "lock" } else { "unseen" });
        mutator.set_attribute(badge, style(), &placed(at));
    }
    true
}

fn first_image(document: &BaseDocument, id: NodeId) -> Option<NodeId> {
    let node = document.get_node(id)?;
    node.children.iter().find_map(|&child| {
        let found = document.get_node(child)?;
        if found.data.is_element_with_tag_name(&local_name!("img")) {
            Some(child)
        } else {
            first_image(document, child)
        }
    })
}

fn shown_address_of(address: &str, host: &str) -> String {
    let path = url::Url::parse(address)
        .map(|url| url.path().to_string())
        .unwrap_or_default();
    let path = if path == "/" { "" } else { path.as_str() };
    let cut: String = path.chars().take(SHOWN_PATH).collect();
    let ellipsis = if path.chars().count() > SHOWN_PATH {
        "…"
    } else {
        ""
    };
    format!("{}{cut}{ellipsis}", shown_host(host))
}

/// The runs of children that a table or a table row holds outside any cell, as
/// paths of child positions from the document, in a laid-out document. Blitz
/// lays such children out as nothing, so a template that nests `display: table`
/// straight inside another, or turns its cells into blocks to stack them, would
/// collapse to a strip.
fn cellless_runs(document: &BaseDocument) -> Vec<Vec<Vec<usize>>> {
    let display = |id: NodeId| {
        document
            .get_node(id)
            .filter(|node| node.primary_styles().is_some())
            .map(|_| document.resolved_style_value(id, "display"))
            .unwrap_or_default()
    };
    let mut runs = Vec::new();
    for (id, node) in document.tree().iter() {
        if node.data.downcast_element().is_none() {
            continue;
        }
        let holds_rows = match display(id).as_str() {
            "table" | "inline-table" | "table-row-group" | "table-header-group"
            | "table-footer-group" => true,
            "table-row" => false,
            _ => continue,
        };
        let parent = path(document, id);
        let mut run: Vec<usize> = Vec::new();
        for (index, &child) in node.children.iter().enumerate() {
            let Some(child_node) = document.get_node(child) else {
                continue;
            };
            let stray = match &child_node.data {
                NodeData::Text(text) if text.content.trim().is_empty() => {
                    if !run.is_empty() {
                        run.push(index);
                    }
                    continue;
                }
                NodeData::Text(_) => true,
                NodeData::Element(_) => {
                    let kind = display(child);
                    match kind.as_str() {
                        "" | "none" | "contents" | "table-cell" => false,
                        _ if holds_rows => !kind.starts_with("table-"),
                        _ => true,
                    }
                }
                _ => continue,
            };
            if stray {
                run.push(index);
            } else if !run.is_empty() {
                runs.push(locate(&parent, &std::mem::take(&mut run)));
            }
        }
        if !run.is_empty() {
            runs.push(locate(&parent, &run));
        }
    }
    runs
}

fn locate(parent: &[usize], run: &[usize]) -> Vec<Vec<usize>> {
    run.iter()
        .map(|&index| parent.iter().copied().chain([index]).collect())
        .collect()
}

fn path(document: &BaseDocument, id: NodeId) -> Vec<usize> {
    let mut path = Vec::new();
    let mut at = id;
    while let Some(parent) = document.get_node(at).and_then(|node| node.parent) {
        let siblings = &document.get_node(parent).expect("a parent").children;
        path.push(siblings.iter().position(|&child| child == at).unwrap_or(0));
        at = parent;
    }
    path.reverse();
    path
}

fn node_at(document: &BaseDocument, path: &[usize]) -> Option<NodeId> {
    path.iter().try_fold(document.root_node().id, |at, &index| {
        document.get_node(at)?.children.get(index).copied()
    })
}

/// Gives each run found by `cellless_runs` a cell of its own, in a document of
/// the same HTML not yet laid out, as CSS 2.1 §17.2.1 has a browser do.
fn add_cells(document: &mut BaseDocument, runs: &[Vec<Vec<usize>>]) {
    let runs: Vec<Vec<NodeId>> = runs
        .iter()
        .map(|run| {
            run.iter()
                .filter_map(|path| node_at(document, path))
                .collect()
        })
        .filter(|run: &Vec<NodeId>| !run.is_empty())
        .collect();
    let mut mutator = document.mutate();
    for run in runs {
        let cell = mutator.create_element(
            QualName::new(None, ns!(html), local_name!("div")),
            vec![Attribute {
                name: QualName::new(None, ns!(), local_name!("style")),
                value: "display: table-cell".into(),
            }],
        );
        mutator.insert_nodes_before(run[0], &[cell]);
        mutator.append_children(cell, &run);
    }
}

type Fetched = Arc<Mutex<HashMap<String, Bytes>>>;
type Scanned = Arc<Mutex<HashMap<u64, Vec<String>>>>;

struct Provider {
    allowed: HashSet<String>,
    policy: Arc<ImagePolicy>,
    trackers: Arc<Trackers>,
    fetched: Fetched,
    scanned: Scanned,
    wake: Sender<Command>,
    jobs: OnceLock<Sender<Job>>,
}

enum Job {
    Fetch(String, Box<dyn NetHandler>),
    Scan(u64, Vec<u8>),
}

impl Provider {
    /// The queue of `FETCHERS` threads that fetch the page's images and read
    /// its QR codes, started on its first job and ended with its document.
    fn jobs(&self) -> &Sender<Job> {
        self.jobs.get_or_init(|| {
            let (jobs, queue) = mpsc::channel::<Job>();
            let queue = Arc::new(Mutex::new(queue));
            for _ in 0..FETCHERS {
                let queue = Arc::clone(&queue);
                let wake = self.wake.clone();
                let fetched = Arc::clone(&self.fetched);
                let scanned = Arc::clone(&self.scanned);
                let policy = Arc::clone(&self.policy);
                let trackers = Arc::clone(&self.trackers);
                std::thread::spawn(move || {
                    loop {
                        let next = queue.lock().map(|queue| queue.recv());
                        let Ok(Ok(job)) = next else {
                            return;
                        };
                        match job {
                            Job::Fetch(url, handler) => {
                                let bytes = match fetch_image(&url, &policy) {
                                    Ok(bytes) => bytes.unwrap_or_default(),
                                    Err(_) => {
                                        trackers
                                            .stopped
                                            .lock()
                                            .expect("trackers lock")
                                            .insert(url.clone());
                                        Vec::new()
                                    }
                                };
                                let bytes = Bytes::from(bytes);
                                let links = qr_links(&bytes);
                                scanned
                                    .lock()
                                    .expect("scanned lock")
                                    .insert(source_key(&url), links);
                                fetched
                                    .lock()
                                    .expect("fetched lock")
                                    .insert(url.clone(), bytes.clone());
                                handler.bytes(url, bytes);
                            }
                            Job::Scan(key, bytes) => {
                                let links = qr_links(&bytes);
                                scanned.lock().expect("scanned lock").insert(key, links);
                            }
                        }
                        let _ = wake.send(Command::Loaded);
                    }
                });
            }
            jobs
        })
    }

    fn scan(&self, key: u64, bytes: Vec<u8>) {
        self.scanned
            .lock()
            .expect("scanned lock")
            .insert(key, Vec::new());
        let _ = self.jobs().send(Job::Scan(key, bytes));
    }
}

fn qr_links(bytes: &[u8]) -> Vec<String> {
    std::panic::catch_unwind(|| crate::qr::links(bytes)).unwrap_or_default()
}

impl NetProvider for Provider {
    fn fetch(&self, _doc_id: usize, request: Request, handler: Box<dyn NetHandler>) {
        let url = request.url.to_string();
        if request.url.scheme() == "data" {
            let image = url[5..]
                .get(..6)
                .is_some_and(|kind| kind.eq_ignore_ascii_case("image/"));
            let bytes = if image { data_url(&url) } else { Vec::new() };
            handler.bytes(url, Bytes::from(uncompressed(bytes)));
            return;
        }
        if !self.allowed.contains(&url) {
            handler.bytes(url, Bytes::new());
            return;
        }
        let kept = self
            .fetched
            .lock()
            .expect("fetched lock")
            .get(&url)
            .cloned();
        match kept {
            Some(bytes) => handler.bytes(url, bytes),
            None => {
                let _ = self.jobs().send(Job::Fetch(url, handler));
            }
        }
    }
}

/// The bytes of a `data:` URL, as RFC 2397 reads them: percent-escapes
/// decoded, then base64 if its parameters end in `;base64`, in any case.
fn data_url(url: &str) -> Vec<u8> {
    let Some((meta, data)) = url
        .get(..5)
        .filter(|scheme| scheme.eq_ignore_ascii_case("data:"))
        .and_then(|_| url[5..].split_once(','))
    else {
        return Vec::new();
    };
    let data: Vec<u8> = percent_encoding::percent_decode_str(data).collect();
    if meta.to_ascii_lowercase().ends_with(";base64") {
        let text: Vec<u8> = data
            .into_iter()
            .filter(|byte| !byte.is_ascii_whitespace())
            .collect();
        STANDARD.decode(text).unwrap_or_default()
    } else {
        data
    }
}

fn image_agent() -> ureq::Agent {
    ureq::Agent::config_builder()
        .max_redirects(0)
        .tls_config(
            ureq::tls::TlsConfig::builder()
                .unversioned_rustls_crypto_provider(Arc::new(
                    rustls::crypto::aws_lc_rs::default_provider(),
                ))
                .build(),
        )
        .build()
        .new_agent()
}

fn fetch_image(url: &str, policy: &ImagePolicy) -> Result<Option<Vec<u8>>, Tracker> {
    let agent = image_agent();
    let deadline = Instant::now() + IMAGE_TIMEOUT;
    let Some(mut url) = web_url(url) else {
        return Ok(None);
    };
    for _ in 0..=REDIRECTS {
        if let Some(tracker) = by_url(url.as_str(), &policy.recipient) {
            return Err(tracker);
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if !policy.allows(url.as_str()) || left.is_zero() {
            return Ok(None);
        }
        let Ok(response) = agent
            .get(url.as_str())
            .header("User-Agent", "Mozilla/5.0")
            .config()
            .timeout_global(Some(left))
            .build()
            .call()
        else {
            return Ok(None);
        };
        if !response.status().is_redirection() {
            return Ok(image_body(response));
        }
        let next = response
            .headers()
            .get("location")
            .and_then(|location| location.to_str().ok())
            .and_then(|location| url.join(location.trim()).ok())
            .and_then(|next| web_url(next.as_str()));
        match next {
            Some(next) => url = next,
            None => return Ok(None),
        }
    }
    Ok(None)
}

fn image_body(mut response: ureq::http::Response<ureq::Body>) -> Option<Vec<u8>> {
    let image = response
        .headers()
        .get("content-type")
        .and_then(|kind| kind.to_str().ok())
        .is_some_and(|kind| kind.trim_start().to_ascii_lowercase().starts_with("image/"));
    if !image {
        return None;
    }
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(IMAGE_LIMIT)
        .read_to_end(&mut bytes)
        .ok()?;
    Some(uncompressed(bytes))
}

/// An image's bytes, or none if the SVG reader would inflate gzip reading
/// them, which it does with no limit on the size.
fn uncompressed(bytes: Vec<u8>) -> Vec<u8> {
    if inflates(&bytes) { Vec::new() } else { bytes }
}

fn inflates(bytes: &[u8]) -> bool {
    if bytes.starts_with(b"\x1f\x8b") {
        return true;
    }
    let Ok(text) = std::str::from_utf8(bytes) else {
        return picture(bytes).is_none();
    };
    if text.contains("<!ENTITY") {
        return true;
    }
    let options = roxmltree::ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    match roxmltree::Document::parse_with_options(text, options) {
        Ok(svg) => svg
            .descendants()
            .flat_map(|node| node.attributes())
            .any(|attribute| attribute.name() == "href" && !harmless(attribute.value())),
        Err(_) => picture(bytes).is_none(),
    }
}

fn harmless(href: &str) -> bool {
    let Ok(url) = ::data_url::DataUrl::process(href) else {
        return !href
            .bytes()
            .filter(|byte| *byte > b' ')
            .take(5)
            .map(|byte| byte.to_ascii_lowercase())
            .eq(*b"data:");
    };
    let mut start = Vec::new();
    let decoded = url
        .decode(|bytes| {
            if start.len() < 12 {
                start.extend_from_slice(&bytes[..bytes.len().min(12)]);
            }
            Ok::<_, std::convert::Infallible>(())
        })
        .is_ok();
    let kind = url.mime_type();
    let subtype = match kind.subtype.as_str() {
        "jpg" => "jpeg",
        subtype => subtype,
    };
    decoded && kind.type_ == "image" && picture(&start) == Some(subtype)
}

fn picture(bytes: &[u8]) -> Option<&'static str> {
    if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if bytes.starts_with(b"\xff\xd8\xff") {
        Some("jpeg")
    } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
        Some("gif")
    } else if bytes.starts_with(b"RIFF") && bytes.get(8..12) == Some(b"WEBP") {
        Some("webp")
    } else {
        None
    }
}

fn drop_compressed_svgs(document: &mut BaseDocument) {
    let mut refused = Vec::new();
    let mut unvisited = vec![document.root_node().id];
    while let Some(id) = unvisited.pop() {
        let Some(node) = document.get_node(id) else {
            continue;
        };
        let svg = node
            .data
            .downcast_element()
            .is_some_and(|element| &*element.name.local == "svg");
        if svg {
            if inflates(node.svg_source().as_bytes()) {
                refused.push(id);
            }
        } else {
            unvisited.extend(&node.children);
        }
    }
    let mut mutator = document.mutate();
    for id in refused {
        mutator.remove_and_drop_node(id);
    }
}

#[cfg(test)]
mod tests {
    use super::{
        Answers, Command, FLUID, ImagePolicy, Marks, PROBE, Page, Renderer, Sizing, data_url,
        fetch_image, fit, followable, image_agent, image_sources, leave_out_trackers, remote,
        sources,
    };
    use blitz_dom::{BaseDocument, DocumentConfig, LocalName, NodeId, local_name};
    use blitz_html::HtmlDocument;
    use eframe::egui;
    use std::sync::mpsc;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};
    use zirbe_store::{Recipient, Tracker};

    #[test]
    fn an_image_is_fetched_offering_post_quantum_key_exchange_first() {
        let agent = image_agent();
        let provider = agent
            .config()
            .tls_config()
            .unversioned_rustls_crypto_provider()
            .clone()
            .unwrap();
        assert_eq!(
            provider.kx_groups[0].name(),
            rustls::NamedGroup::X25519MLKEM768
        );
    }

    fn link_finder(body: &str) -> Renderer {
        marked(body, Marks::default())
    }

    fn marked(body: &str, marks: Marks) -> Renderer {
        let html = format!("<html><body style=\"margin:0\">{body}</body></html>");
        let (wake, _) = mpsc::channel();
        let mut renderer = Renderer::new(html, ImagePolicy::default(), marks, wake, answers());
        renderer.render(800, 1.0, true);
        renderer
    }

    fn approving(site: &str) -> Marks {
        let mut marks = Marks::default();
        marks.sites.approved = vec![site.into()];
        marks
    }

    fn the_link(document: &BaseDocument) -> NodeId {
        document
            .tree()
            .iter()
            .find(|(_, node)| node.data.is_element_with_tag_name(&local_name!("a")))
            .map(|(id, _)| id)
            .expect("a link")
    }

    fn page_text(document: &BaseDocument) -> String {
        document.root_element().text_content()
    }

    const RED: &str = "rgb(198, 40, 40)";

    #[test]
    fn an_unapproved_link_is_red_and_bold_with_its_host_after_it() {
        let renderer = marked(
            "<p><a href=\"https://evil.example/a\" style=\"color:#0000ee !important;\
             font-weight:normal !important\">Click <span style=\"color:#00ee00\">here</span></a></p>",
            Marks::default(),
        );
        let document = renderer.document.as_ref().expect("a document");
        let link = the_link(document);
        assert_eq!(document.resolved_style_value(link, "color"), RED);
        assert_eq!(document.resolved_style_value(link, "font-weight"), "700");
        let inner = document.get_node(link).expect("the link").children[1];
        assert_eq!(document.resolved_style_value(inner, "color"), RED);
        assert!(
            page_text(document).contains("Click here (evil.example)"),
            "{}",
            page_text(document)
        );
        let host = document
            .get_node(link)
            .and_then(|node| node.parent)
            .and_then(|parent| document.get_node(parent))
            .map(|parent| parent.children.clone())
            .and_then(|children| children.last().copied())
            .expect("the host after the link");
        assert_eq!(document.resolved_style_value(host, "color"), RED);
        assert_eq!(document.resolved_style_value(host, "font-weight"), "700");
    }

    #[test]
    fn an_approved_link_keeps_the_senders_style() {
        let renderer = marked(
            "<p><a href=\"https://evil.example/a\" style=\"color:#0000ee\">Click here</a></p>",
            approving("evil.example"),
        );
        let document = renderer.document.as_ref().expect("a document");
        let link = the_link(document);
        assert_eq!(
            document.resolved_style_value(link, "color"),
            "rgb(0, 0, 238)"
        );
        assert!(!page_text(document).contains("(evil.example)"));
    }

    #[test]
    fn an_approved_site_s_warned_link_is_marked() {
        let renderer = marked(
            "<p><a href=\"https://www.example.org/wp-admin/x\">Sign in</a></p>",
            approving("example.org"),
        );
        let document = renderer.document.as_ref().expect("a document");
        assert_eq!(
            document.resolved_style_value(the_link(document), "color"),
            RED
        );
        assert!(page_text(document).contains("Sign in (www.example.org)"));
    }

    #[test]
    fn a_link_leaving_the_brand_the_sender_claims_is_marked() {
        let mut marks = approving("evil.example");
        marks.claimed = Some("PayPal".into());
        let renderer = marked("<p><a href=\"https://evil.example/a\">Pay</a></p>", marks);
        let document = renderer.document.as_ref().expect("a document");
        assert_eq!(
            document.resolved_style_value(the_link(document), "color"),
            RED
        );
    }

    #[test]
    fn a_link_whose_text_is_its_host_gets_no_host_after_it() {
        for text in [
            "www.evil.example",
            "evil.example",
            "https://www.evil.example/",
        ] {
            let renderer = link_finder(&format!(
                "<p><a href=\"https://www.evil.example/\">{text}</a></p>"
            ));
            let document = renderer.document.as_ref().expect("a document");
            assert_eq!(page_text(document).trim(), text);
            assert_eq!(
                document.resolved_style_value(the_link(document), "color"),
                RED
            );
        }
    }

    #[test]
    fn a_link_whose_text_is_another_sites_address_is_marked_for_that_site() {
        let renderer = marked(
            "<p><a href=\"https://evil.example/\">www.paypal.com</a> \
             <a href=\"https://www.paypal.com/\">evil.example</a></p>",
            approving("evil.example"),
        );
        let document = renderer.document.as_ref().expect("a document");
        assert_eq!(page_text(document).trim(), "www.paypal.com evil.example");
        let links: Vec<String> = document
            .tree()
            .iter()
            .filter(|(_, node)| node.data.is_element_with_tag_name(&local_name!("a")))
            .map(|(id, _)| document.resolved_style_value(id, "color"))
            .collect();
        assert_eq!(links[0], RED);
        assert_ne!(links[1], RED);
    }

    #[test]
    fn an_image_link_gets_a_lock_badge() {
        let mut renderer = link_finder(
            "<p style=\"text-align:center\">Pay now: <a href=\"https://evil.example/\">\
             <img src=\"data:image/png;base64,iVBORw0KGgo=\" width=\"40\" height=\"40\"></a></p>\
             <p><a href=\"https://evil.example/b\"><img style=\"display:block;margin:0 auto\" \
             src=\"data:image/png;base64,iVBORw0KGgo=\" width=\"60\" height=\"30\"></a></p>",
        );
        for width in [800, 400] {
            renderer.render(width, 1.0, true);
            let document = renderer.document.as_ref().expect("a document");
            let badge = LocalName::from("data-zirbe");
            let badges: Vec<NodeId> = document
                .tree()
                .iter()
                .filter(|(_, node)| node.data.attr(badge.clone()) == Some("lock"))
                .map(|(id, _)| id)
                .collect();
            let images: Vec<NodeId> = document
                .tree()
                .iter()
                .filter(|(_, node)| node.data.is_element_with_tag_name(&local_name!("img")))
                .map(|(id, _)| id)
                .collect();
            assert_eq!(badges.len(), 2);
            assert!(!page_text(document).contains("(evil.example)"));
            for (badge, image) in badges.into_iter().zip(images) {
                let badge = document.get_client_bounding_rect(badge).expect("a badge");
                let image = document.get_client_bounding_rect(image).expect("an image");
                assert!(badge.width > 8.0 && badge.height > 8.0, "{badge:?}");
                assert!(
                    (badge.x - image.x).abs() <= 1.0,
                    "{width}: {badge:?} {image:?}"
                );
                assert!(
                    (badge.y - image.y).abs() <= 1.0,
                    "{width}: {badge:?} {image:?}"
                );
            }
        }
        let height = |marks: Marks| {
            let renderer = marked(
                "<a href=\"https://evil.example/b\"><img style=\"display:block\" \
                 src=\"data:image/png;base64,iVBORw0KGgo=\" width=\"60\" height=\"30\"></a>",
                marks,
            );
            let document = renderer.document.as_ref().expect("a document");
            super::content_height(document)
        };
        assert_eq!(height(Marks::default()), height(approving("evil.example")));
    }

    #[test]
    fn a_hidden_image_link_shows_no_badge() {
        let renderer = link_finder(
            "<p>Text</p><a href=\"https://evil.example/\"><img style=\"display:none\" \
             src=\"data:image/png;base64,iVBORw0KGgo=\" width=\"40\" height=\"40\"></a>",
        );
        let document = renderer.document.as_ref().expect("a document");
        let badge = LocalName::from("data-zirbe");
        let shown: Vec<_> = document
            .tree()
            .iter()
            .filter(|(_, node)| node.data.attr(badge.clone()) == Some("lock"))
            .filter_map(|(id, _)| document.get_client_bounding_rect(id))
            .filter(|rect| rect.width > 0.0)
            .collect();
        assert!(shown.is_empty(), "{shown:?}");
    }

    #[test]
    fn an_approved_image_link_gets_no_badge() {
        let renderer = marked(
            "<a href=\"https://evil.example/\"><img src=\"data:image/png;base64,iVBORw0KGgo=\" \
             width=\"40\" height=\"40\"></a>",
            approving("evil.example"),
        );
        let document = renderer.document.as_ref().expect("a document");
        let badge = LocalName::from("data-zirbe");
        assert!(
            !document
                .tree()
                .iter()
                .any(|(_, node)| node.data.attr(badge.clone()).is_some())
        );
    }

    #[test]
    fn links_shown_as_addresses_read_their_host_and_path() {
        let long = "a".repeat(80);
        let renderer = marked(
            &format!(
                "<p><a href=\"https://evil.example/account/verify?id=1\">Verify</a></p>\
                 <p><a href=\"https://good.example/\">Home</a></p>\
                 <p><a href=\"https://good.example/{long}\">Long</a></p>\
                 <p><a href=\"https://evil.example/q\"><img src=\"data:image/png;base64,iVBORw0KGgo=\" \
                 width=\"40\" height=\"40\"></a></p>"
            ),
            Marks {
                as_addresses: true,
                ..approving("good.example")
            },
        );
        let document = renderer.document.as_ref().expect("a document");
        let texts: Vec<String> = document
            .tree()
            .iter()
            .filter(|(_, node)| node.data.is_element_with_tag_name(&local_name!("a")))
            .map(|(_, node)| node.text_content())
            .collect();
        assert_eq!(
            texts,
            [
                "evil.example/account/verify".to_string(),
                "good.example".to_string(),
                format!("good.example/{}…", "a".repeat(59)),
                String::new(),
            ]
        );
        assert!(!page_text(document).contains("(evil.example)"));
        assert_eq!(
            renderer.link_at(1.0, 25.0).map(|link| link.text).as_deref(),
            Some("Verify")
        );
    }

    fn drawn(body: &str) -> (Renderer, Vec<egui::Color32>) {
        drawn_with(body, Marks::default())
    }

    fn drawn_with(body: &str, marks: Marks) -> (Renderer, Vec<egui::Color32>) {
        let html = format!("<html><body style=\"margin:0;font-size:20px\">{body}</body></html>");
        let (wake, _) = mpsc::channel();
        let mut renderer = Renderer::new(html, ImagePolicy::default(), marks, wake, answers());
        let pixels = renderer
            .render(800, 1.0, true)
            .tiles
            .into_iter()
            .flat_map(|tile| tile.pixels)
            .collect();
        (renderer, pixels)
    }

    #[test]
    fn a_page_finds_its_drawn_words_where_they_are() {
        let (mut renderer, _) = drawn(
            "<style>.h{display:none}</style><p class=h>Snow hidden</p>\
             <div style=\"height:3000px\"></div>\
             <p style=\"margin:0;padding-left:50px\"><b>Deep</b> snow</p>\
             <p>Snowfall</p>",
        );
        let document = renderer.document.as_ref().expect("a document");
        let text = super::drawn_text(document);
        assert!(text.contains("Deep snow"), "{text}");
        assert!(!text.contains("hidden"), "{text}");
        assert!(!text.contains("display"), "{text}");
        renderer.finding = "snow".into();
        let places = renderer.found().places;
        assert_eq!(places.len(), 2, "{places:?}");
        assert!((3000.0..3010.0).contains(&places[0].min.y), "{places:?}");
        assert!((80.0..120.0).contains(&places[0].min.x), "{places:?}");
        assert!(places[1].min.y > places[0].max.y);
        renderer.finding.clear();
        assert!(renderer.found().places.is_empty());
    }

    #[test]
    fn a_page_taller_than_a_tile_paints_below_it() {
        let (_, pixels) = drawn(
            "<div style=\"height:3000px\"></div><div style=\"height:200px;background:#ff0000\"></div>",
        );
        let red = egui::Color32::from_rgb(255, 0, 0);
        let row = |y: usize| &pixels[y * 800..(y + 1) * 800];
        assert!(row(3100).iter().all(|pixel| *pixel == red));
        assert!(row(2900).iter().all(|pixel| *pixel != red));
    }

    fn host_width(renderer: &Renderer) -> f64 {
        let document = renderer.document.as_ref().expect("a document");
        let mark = LocalName::from("data-zirbe");
        document
            .tree()
            .iter()
            .find(|(_, node)| node.data.attr(mark.clone()) == Some("host"))
            .and_then(|(id, _)| document.get_client_bounding_rect(id))
            .map_or(0.0, |rect| rect.width)
    }

    #[test]
    fn the_host_after_a_link_keeps_its_size_whatever_the_sender_sets() {
        for body in [
            "<p style=\"font-size:0\"><a href=\"https://evil.example/a\" style=\"font-size:20px\">\
             Click</a></p>",
            "<style>[data-zirbe=host]{letter-spacing:-100px;word-spacing:-100px;\
             text-indent:-5000px;margin-left:-5000px}</style>\
             <p><a href=\"https://evil.example/a\">Click</a></p>",
            "<style>p > span{font-size:0 !important}</style>\
             <p><a href=\"https://evil.example/a\">Click</a></p>",
        ] {
            let (renderer, _) = drawn(body);
            assert!(
                host_width(&renderer) > 60.0,
                "{body}: {}",
                host_width(&renderer)
            );
        }
    }

    fn host_size(renderer: &Renderer) -> String {
        let document = renderer.document.as_ref().expect("a document");
        let mark = LocalName::from("data-zirbe");
        document
            .tree()
            .iter()
            .find(|(_, node)| node.data.attr(mark.clone()) == Some("host"))
            .map(|(id, _)| document.resolved_style_value(id, "font-size"))
            .expect("the host")
    }

    #[test]
    fn the_host_after_a_link_is_never_smaller_than_15px_and_grows_with_its_text() {
        let (tiny, _) = drawn(
            "<p style=\"font-size:0\"><a href=\"https://evil.example/a\" style=\"font-size:20px\">\
             Click</a></p>",
        );
        assert_eq!(host_size(&tiny), "15px");
        let (large, _) =
            drawn("<p style=\"font-size:30px\"><a href=\"https://evil.example/a\">Click</a></p>");
        assert_eq!(host_size(&large), "30px");
    }

    fn written_address(renderer: &Renderer) -> NodeId {
        let document = renderer.document.as_ref().expect("a document");
        let mark = LocalName::from("data-zirbe");
        document
            .tree()
            .iter()
            .find(|(_, node)| node.data.attr(mark.clone()) == Some("address"))
            .map(|(id, _)| id)
            .expect("a written address")
    }

    fn addressed(body: &str, marks: Marks) -> Renderer {
        marked(
            body,
            Marks {
                as_addresses: true,
                ..marks
            },
        )
    }

    fn style_of(renderer: &Renderer, node: NodeId, property: &str) -> String {
        let document = renderer.document.as_ref().expect("a document");
        document.resolved_style_value(node, property)
    }

    fn size_of(renderer: &Renderer, node: NodeId) -> f32 {
        style_of(renderer, node, "font-size")
            .trim_end_matches("px")
            .parse()
            .expect("a size")
    }

    #[test]
    fn a_written_address_is_never_smaller_than_15px() {
        let renderer = addressed(
            "<a href=\"https://evil.example/a\" style=\"font-size:2px;opacity:0;\
             letter-spacing:-5px\">Click</a>",
            Marks::default(),
        );
        let address = written_address(&renderer);
        assert!(size_of(&renderer, address) >= 15.0);
        assert_eq!(style_of(&renderer, address, "opacity"), "1");
        assert_eq!(style_of(&renderer, address, "letter-spacing"), "normal");
    }

    #[test]
    fn a_link_cannot_hide_the_address_written_in_it() {
        for hiding in [
            "opacity:0",
            "visibility:hidden",
            "transform:scale(0)",
            "display:none",
            "filter:opacity(0)",
            "clip-path:inset(100%)",
            "font-size:0",
        ] {
            for marks in [Marks::default(), approving("evil.example")] {
                let renderer = addressed(
                    &format!("<a href=\"https://evil.example/a\" style=\"{hiding}\">Click</a>"),
                    marks,
                );
                let document = renderer.document.as_ref().expect("a document");
                let link = the_link(document);
                let address = written_address(&renderer);
                assert_eq!(style_of(&renderer, link, "opacity"), "1", "{hiding}");
                assert_eq!(
                    style_of(&renderer, link, "visibility"),
                    "visible",
                    "{hiding}"
                );
                assert_eq!(style_of(&renderer, link, "transform"), "none", "{hiding}");
                assert_eq!(style_of(&renderer, link, "display"), "inline", "{hiding}");
                assert_eq!(
                    style_of(&renderer, address, "visibility"),
                    "visible",
                    "{hiding}"
                );
                let size: f32 = style_of(&renderer, address, "font-size")
                    .trim_end_matches("px")
                    .parse()
                    .expect("a size");
                assert!(size >= 15.0, "{hiding}: {size}");
                assert!(
                    document
                        .get_client_bounding_rect(address)
                        .is_some_and(|r| r.width > 40.0),
                    "{hiding}"
                );
            }
        }
    }

    #[test]
    fn a_written_address_under_a_hidden_ancestor_still_shows() {
        let renderer = addressed(
            "<p style=\"font-size:0\"><a href=\"https://evil.example/a\">Click</a></p>",
            Marks::default(),
        );
        let address = written_address(&renderer);
        assert!(size_of(&renderer, address) >= 15.0);
    }

    #[test]
    fn a_written_address_replaces_nested_children() {
        let renderer = addressed(
            "<p><a href=\"https://x.example/p\"><b><i>t</i></b></a></p>",
            Marks::default(),
        );
        let document = renderer.document.as_ref().expect("a document");
        let link = document.get_node(the_link(document)).expect("the link");
        assert_eq!(link.children, [written_address(&renderer)]);
        assert_eq!(link.text_content(), "x.example/p");
    }

    #[test]
    fn an_approved_links_written_address_is_readable_but_not_red() {
        let renderer = addressed(
            "<a href=\"https://good.example/a\" style=\"font-size:2px;opacity:0\">Home</a>",
            approving("good.example"),
        );
        let address = written_address(&renderer);
        assert!(size_of(&renderer, address) >= 15.0);
        assert_eq!(style_of(&renderer, address, "opacity"), "1");
        assert_ne!(style_of(&renderer, address, "color"), "rgb(198, 40, 40)");
    }

    fn red_pixels(pixels: &[egui::Color32]) -> usize {
        pixels
            .iter()
            .filter(|pixel| pixel.r() > 150 && pixel.g() < 90 && pixel.b() < 90)
            .count()
    }

    const STYLES_BOTH_MODES: [&str; 6] = [
        "text-decoration:line-through 50px white",
        "text-decoration:underline white;text-decoration-thickness:50px;text-underline-offset:-30px",
        "vertical-align:3000px",
        "display:inline-block;vertical-align:-3000px",
        "vertical-align:-3000px",
        "letter-spacing:-20px;word-spacing:-20px",
    ];

    const STYLES_FOR_THE_ADDRESS: [&str; 10] = [
        "display:none;x:(",
        "display:none;/*",
        "display:none;x:'",
        "position:absolute;left:5000px;top:5000px",
        "position:fixed;left:-5000px",
        "zoom:0.01",
        "-webkit-text-fill-color:transparent",
        "opacity:0",
        "font-size:0;line-height:0",
        "mix-blend-mode:screen",
    ];

    const SHEETS_BOTH_MODES: [&str; 3] = [
        "{}{float:left;width:0;overflow:hidden}",
        "{}{float:left;height:0;overflow:hidden}",
        "{}{text-decoration:line-through 50px white}",
    ];

    fn link_page(style: &str, sheet: &str) -> String {
        format!(
            "<style>a:link, a {{{style}}} {sheet}</style><p><a href=\"https://evil.example/path\" \
             style=\"{style}\">Click</a></p>"
        )
    }

    fn assert_red_kept(body: &str, marks: &Marks, baseline: usize, what: &str) {
        let (_, pixels) = drawn_with(body, marks.clone());
        let red = red_pixels(&pixels);
        assert!(
            red >= baseline * 9 / 10 && red <= baseline * 11 / 10,
            "{what}: {red} against {baseline}"
        );
    }

    #[test]
    fn a_senders_styling_cannot_draw_the_written_address_out_of_sight() {
        let addresses = Marks {
            as_addresses: true,
            ..Marks::default()
        };
        let (_, plain) = drawn_with(&link_page("", ""), addresses.clone());
        let baseline = red_pixels(&plain);
        assert!(baseline > 200, "{baseline}");
        for style in STYLES_FOR_THE_ADDRESS.into_iter().chain(STYLES_BOTH_MODES) {
            assert_red_kept(&link_page(style, ""), &addresses, baseline, style);
        }
        for sheet in SHEETS_BOTH_MODES
            .iter()
            .map(|sheet| sheet.replace("{}", "a span"))
            .chain([
                "a span{line-height:0;max-height:0;overflow:hidden}".into(),
                "a::before{content:'';position:absolute;width:900px;height:90px;background:#fff}"
                    .into(),
            ])
        {
            assert_red_kept(&link_page("", &sheet), &addresses, baseline, &sheet);
        }
    }

    #[test]
    fn a_senders_box_over_an_approved_links_address_is_not_drawn() {
        let approved = Marks {
            as_addresses: true,
            ..approving("evil.example")
        };
        let bare = |sheet: &str| {
            format!(
                "<style>{sheet}</style><p><a href=\"https://evil.example/path\" \
                 style=\"color:#C62828\">Click</a></p>"
            )
        };
        let (_, plain) = drawn_with(&bare(""), approved.clone());
        let baseline = red_pixels(&plain);
        assert!(baseline > 100, "{baseline}");
        for sheet in [
            "a::before{content:'';position:absolute;width:900px;height:90px;background:#fff}",
            "a::after{content:'';position:absolute;width:900px;height:90px;background:#fff}",
        ] {
            assert_red_kept(&bare(sheet), &approved, baseline, sheet);
        }
    }

    #[test]
    fn a_senders_styling_cannot_draw_a_marked_link_or_its_host_out_of_sight() {
        let (_, plain) = drawn(&link_page("", ""));
        let baseline = red_pixels(&plain);
        assert!(baseline > 200, "{baseline}");
        for style in STYLES_BOTH_MODES {
            assert_red_kept(&link_page(style, ""), &Marks::default(), baseline, style);
        }
        for sheet in SHEETS_BOTH_MODES
            .iter()
            .map(|sheet| sheet.replace("{}", "a + span"))
            .chain([
                "a + span{line-height:0;max-height:0;overflow:hidden}".into(),
                "[data-zirbe=host]{-webkit-text-fill-color:transparent}".into(),
                "a *{-webkit-text-fill-color:transparent}".into(),
                "a::before{content:'';position:absolute;width:900px;height:90px;background:#fff}"
                    .into(),
            ])
        {
            assert_red_kept(&link_page("", &sheet), &Marks::default(), baseline, &sheet);
        }
    }

    fn red_extent(pixels: &[egui::Color32]) -> usize {
        let columns = || {
            pixels
                .iter()
                .enumerate()
                .filter(|(_, pixel)| pixel.r() > 150 && pixel.g() < 90 && pixel.b() < 90)
                .map(|(index, _)| index % 800)
        };
        columns().max().unwrap_or(0) - columns().min().unwrap_or(0)
    }

    fn assert_extent_kept(body: &str, marks: &Marks, baseline: usize, what: &str) {
        let (_, pixels) = drawn_with(body, marks.clone());
        let extent = red_extent(&pixels);
        assert!(
            extent >= baseline * 9 / 10 && extent <= baseline * 11 / 10,
            "{what}: {extent} wide against {baseline}"
        );
    }

    #[test]
    fn a_flex_or_grid_container_cannot_hide_the_address_or_host() {
        let addresses = Marks {
            as_addresses: true,
            ..Marks::default()
        };
        let cases = [
            ("p{display:flex;background:#fff}", "z-index:-1"),
            ("p{display:grid;background:#fff}", "z-index:-1"),
            ("p{display:flex}", "flex:0 0 0;min-width:0;contain:paint"),
            ("p{display:grid;grid-template-columns:0}", "contain:paint"),
            (
                "p{display:grid;grid-template-columns:repeat(1000,1px)}",
                "grid-column:999",
            ),
            (
                "p{display:flex}p::before{content:'';flex:0 0 2000px;order:1}",
                "order:2",
            ),
            ("p{display:flex}", "margin-left:-3000px"),
        ];
        for (marks, target) in [(addresses, "a"), (Marks::default(), "a + span")] {
            for (parent, item) in cases {
                let (_, placed) = drawn_with(&link_page("", parent), marks.clone());
                let baseline = red_pixels(&placed);
                assert!(baseline > 100, "{parent}: {baseline}");
                let sheet = format!("{parent} {target}{{{item}}}");
                assert_red_kept(&link_page("", &sheet), &marks, baseline, &sheet);
            }
        }
    }

    #[test]
    fn a_stretched_or_uppercased_address_or_host_keeps_its_width() {
        let addresses = Marks {
            as_addresses: true,
            ..Marks::default()
        };
        for (marks, target) in [(addresses, "a span"), (Marks::default(), "a + span")] {
            let (_, plain) = drawn_with(&link_page("", ""), marks.clone());
            let baseline = red_extent(&plain);
            assert!(baseline > 100, "{baseline}");
            for sheet in [
                format!("{target}{{text-transform:uppercase}}"),
                format!("{target}{{font-stretch:50%}}"),
                format!("{target}{{font-stretch:200%;text-transform:uppercase}}"),
            ] {
                assert_extent_kept(&link_page("", &sheet), &marks, baseline, &sheet);
            }
        }
    }

    fn symbol_font() -> Option<String> {
        [
            "/usr/share/fonts/truetype/libreoffice/opens___.ttf",
            "/usr/share/fonts/truetype/noto/NotoSansSymbols-Medium.ttf",
            "/usr/share/fonts/truetype/ancient-scripts/Symbola_hint.ttf",
        ]
        .into_iter()
        .find_map(|path| std::fs::read(path).ok())
        .map(|bytes| base64::Engine::encode(&super::STANDARD, bytes))
    }

    #[test]
    fn a_message_cannot_load_a_font_or_style_sheet_of_its_own() {
        let Some(font) = symbol_font() else {
            eprintln!(
                "SKIPPED, not run: no symbol font is installed to stand in for a sender's own"
            );
            return;
        };
        let face = |family: &str| {
            format!(
                "@font-face{{font-family:{family};src:url(data:font/ttf;base64,{font})}}\
                 @import url(data:text/css,a%7Bfont-family:{family}%7D);"
            )
        };
        let paragraph = "<p style=\"color:#C62828;font-family:Plain\">evil.example/path</p>";
        let (_, without) = drawn(paragraph);
        let (_, with) = drawn(&format!("<style>{}</style>{paragraph}", face("Plain")));
        assert_eq!(
            (red_extent(&with), red_pixels(&with)),
            (red_extent(&without), red_pixels(&without))
        );
        let (_, imported) = drawn(&format!(
            "<style>@import url(data:text/css,p%7Bdisplay:none%7D);</style>{paragraph}"
        ));
        assert_eq!(red_pixels(&imported), red_pixels(&without));
        let addresses = Marks {
            as_addresses: true,
            ..Marks::default()
        };
        let (_, address_plain) = drawn_with(&link_page("", ""), addresses.clone());
        let (_, host_plain) = drawn(&link_page("", ""));
        let resolved = std::process::Command::new("fc-match")
            .args(["-f", "%{family[0]}", "sans-serif"])
            .output()
            .ok()
            .and_then(|output| String::from_utf8(output.stdout).ok())
            .filter(|family| !family.is_empty())
            .map(|family| format!("\"{family}\""));
        let families = [
            "sans-serif",
            "\"sans-serif\"",
            "\"Noto Sans\"",
            "\"DejaVu Sans\"",
        ]
        .map(String::from)
        .into_iter()
        .chain(resolved);
        for family in families {
            for (marks, plain) in [
                (&addresses, &address_plain),
                (&Marks::default(), &host_plain),
            ] {
                let (_, pixels) = drawn_with(&link_page("", &face(&family)), marks.clone());
                assert_eq!(
                    (red_extent(&pixels), red_pixels(&pixels)),
                    (red_extent(plain), red_pixels(plain)),
                    "{family}"
                );
            }
        }
    }

    fn rightmost_red(pixels: &[egui::Color32]) -> usize {
        pixels
            .iter()
            .enumerate()
            .filter(|(_, pixel)| pixel.r() > 150 && pixel.g() < 90 && pixel.b() < 90)
            .map(|(index, _)| index % 800)
            .max()
            .unwrap_or(0)
    }

    #[test]
    fn a_link_cannot_clip_its_own_text() {
        let (_, pixels) = drawn(
            "<p><a href=\"https://paypal.com.evil.example/\" style=\"display:inline-block;\
             width:120px;overflow:hidden;white-space:nowrap;text-overflow:ellipsis\">\
             paypal.com.evil.example</a></p>",
        );
        assert!(rightmost_red(&pixels) > 200, "{}", rightmost_red(&pixels));
    }

    #[test]
    fn a_senders_first_letter_style_does_not_escape_the_red() {
        let blue = |pixels: &[egui::Color32]| {
            pixels
                .iter()
                .filter(|pixel| pixel.b() > 150 && pixel.r() < 90 && pixel.g() < 90)
                .count()
        };
        for body in [
            "<style>a::first-letter{color:#0000ff !important}</style>\
             <p><a href=\"https://evil.example/a\">Click</a></p>",
            "<style>b::first-letter{color:#0000ff !important}</style>\
             <p><a href=\"https://evil.example/a\"><b>Click</b></a></p>",
            "<style>[data-zirbe=host]::first-letter{color:#0000ff !important}</style>\
             <p><a href=\"https://evil.example/a\">Click</a></p>",
        ] {
            let (_, pixels) = drawn(body);
            assert_eq!(blue(&pixels), 0, "{body}");
        }
    }

    #[test]
    fn text_a_sender_generates_in_a_link_or_its_host_is_not_drawn() {
        let blue = |pixels: &[egui::Color32]| {
            pixels
                .iter()
                .filter(|pixel| pixel.b() > 150 && pixel.r() < 90 && pixel.g() < 90)
                .count()
        };
        for body in [
            "<style>a::after{content:\" paypal\";color:#0000ff !important}</style>\
             <p><a href=\"https://evil.example/a\">Click</a></p>",
            "<style>b::before{content:\"paypal\";color:#0000ff !important}</style>\
             <p><a href=\"https://evil.example/a\"><b>Click</b></a></p>",
            "<style>[data-zirbe=host]::before{content:\"paypal\";color:#0000ff !important}</style>\
             <p><a href=\"https://evil.example/a\">Click</a></p>",
        ] {
            let (_, pixels) = drawn(body);
            assert_eq!(blue(&pixels), 0, "{body}");
        }
    }

    #[test]
    fn a_link_whose_text_hides_part_of_itself_gets_its_host() {
        let renderer = link_finder(
            "<p><a href=\"https://paypal.com.evil.example/\">paypal.com\
             <span style=\"display:none\">.evil.example</span></a></p>",
        );
        let document = renderer.document.as_ref().expect("a document");
        assert!(
            page_text(document).contains("(paypal.com.evil.example)"),
            "{}",
            page_text(document)
        );
    }

    #[test]
    fn a_link_with_no_text_or_image_gets_its_host() {
        let renderer = link_finder(
            "<p><a href=\"https://evil.example/\" style=\"display:inline-block;width:80px;\
             height:20px;background:#0000ff\"></a></p>",
        );
        let document = renderer.document.as_ref().expect("a document");
        assert!(page_text(document).contains("(evil.example)"));
    }

    #[test]
    fn a_lock_badge_cannot_be_shrunk_away() {
        let yellow = |body: &str| {
            let (_, pixels) = drawn(body);
            pixels
                .iter()
                .filter(|pixel| pixel.r() > 200 && pixel.g() > 180 && pixel.b() < 60)
                .count()
        };
        let link = "<div style=\"padding:20px\"><a href=\"https://evil.example/\">\
                    <img src=\"data:image/png;base64,iVBORw0KGgo=\" width=\"60\" height=\"60\" \
                    style=\"display:block\"></a></div>";
        let plain = yellow(link);
        assert!(plain > 100, "{plain}");
        for attack in [
            "[data-zirbe=lock]{transform:scale(0)}",
            "body>span{filter:opacity(0)}",
            "body>span{clip-path:inset(50%)}",
            "body>span{rotate:90deg;scale:0;translate:-500px}",
        ] {
            assert_eq!(
                yellow(&format!("<style>{attack}</style>{link}")),
                plain,
                "{attack}"
            );
        }
    }

    #[test]
    fn a_senders_own_marks_get_none_of_zirbes_style() {
        let renderer = link_finder(
            "<p><span id=\"own\" data-zirbe=\"host\" style=\"color:#0000ee\"> (paypal.com)</span>\
             <span data-zirbe=\"lock\" style=\"color:#0000ee\">x</span>\
             <span data-zirbe-holder=\"address\">y</span></p>",
        );
        let document = renderer.document.as_ref().expect("a document");
        for name in ["data-zirbe", "data-zirbe-holder"] {
            let mark = LocalName::from(name);
            assert!(
                !document
                    .tree()
                    .iter()
                    .any(|(_, node)| node.data.attr(mark.clone()).is_some())
            );
        }
        let own = document
            .tree()
            .iter()
            .find(|(_, node)| node.data.attr(local_name!("id")) == Some("own"))
            .map(|(id, _)| id)
            .expect("the sender's span");
        assert_eq!(
            document.resolved_style_value(own, "color"),
            "rgb(0, 0, 238)"
        );
    }

    fn qr_links(document: &BaseDocument) -> Vec<(NodeId, String)> {
        document
            .tree()
            .iter()
            .filter(|(_, node)| node.data.is_element_with_tag_name(&local_name!("a")))
            .filter_map(|(id, node)| Some((id, node.data.attr(local_name!("href"))?.to_string())))
            .filter(|(_, href)| href == "https://pay-portal.example/q")
            .collect()
    }

    fn inline_qr() -> String {
        use base64::Engine;
        let encoded = base64::engine::general_purpose::STANDARD.encode(crate::demo::DEMO_QR_PNG);
        format!("<img src=\"data:image/png;base64,{encoded}\" width=\"222\" height=\"222\">")
    }

    fn scanned(body: &str, marks: Marks) -> Renderer {
        let html = format!("<html><body style=\"margin:0\">{body}</body></html>");
        let (wake, loads) = mpsc::channel();
        let mut renderer = Renderer::new(html, ImagePolicy::default(), marks, wake, answers());
        renderer.render(800, 1.0, true);
        let deadline = Instant::now() + Duration::from_secs(10);
        while !matches!(loads.try_recv(), Ok(Command::Loaded)) {
            assert!(Instant::now() < deadline, "never scanned");
            std::thread::sleep(Duration::from_millis(20));
        }
        renderer.render(800, 1.0, true);
        renderer
    }

    #[test]
    fn a_qr_code_in_an_inline_image_adds_a_link_after_it() {
        let mut renderer = scanned(
            &format!("<p>Scan to pay:</p>{}<p>Thanks</p>", inline_qr()),
            Marks::default(),
        );
        let document = renderer.document.as_ref().expect("a document");
        let links = qr_links(document);
        assert_eq!(links.len(), 1);
        let (link, _) = links[0];
        let image = document
            .tree()
            .iter()
            .find(|(_, node)| node.data.is_element_with_tag_name(&local_name!("img")))
            .map(|(id, _)| id)
            .expect("the image");
        let image_rect = document.get_client_bounding_rect(image).expect("the image");
        let link_rect = document.get_client_bounding_rect(link).expect("the link");
        assert!(
            link_rect.y >= image_rect.y + image_rect.height - 1.0,
            "{link_rect:?}"
        );
        assert_eq!(document.resolved_style_value(link, "color"), RED);
        let text = page_text(document);
        assert!(text.contains("pay-portal.example"), "{text}");
        assert!(!text.contains("(pay-portal.example)"), "{text}");
        let found = renderer
            .link_at(
                (link_rect.x + link_rect.width / 2.0) as f32,
                (link_rect.y + link_rect.height / 2.0) as f32,
            )
            .expect("the link where it is drawn");
        assert_eq!(found.href, "https://pay-portal.example/q");
        renderer.render(400, 1.0, true);
        assert_eq!(
            qr_links(renderer.document.as_ref().expect("a document")).len(),
            1
        );
    }

    #[test]
    fn a_qr_code_to_an_approved_site_keeps_the_page_style() {
        let renderer = scanned(&inline_qr(), approving("pay-portal.example"));
        let document = renderer.document.as_ref().expect("a document");
        let (link, _) = qr_links(document)[0];
        assert_ne!(document.resolved_style_value(link, "color"), RED);
    }

    #[test]
    fn a_qr_code_inside_a_link_adds_its_link_after_that_link() {
        let renderer = scanned(
            &format!(
                "<p><a href=\"https://other.example/\">{}</a></p>",
                inline_qr()
            ),
            Marks::default(),
        );
        let document = renderer.document.as_ref().expect("a document");
        let (link, _) = qr_links(document)[0];
        let mut parent = document.get_node(link).and_then(|node| node.parent);
        while let Some(id) = parent {
            let node = document.get_node(id).expect("a node");
            assert!(!node.data.is_element_with_tag_name(&local_name!("a")));
            parent = node.parent;
        }
    }

    #[test]
    fn a_qr_code_in_a_remote_image_adds_its_link_once_shown_and_loaded() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = listener.local_addr().expect("an address").port();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let _ = stream.read(&mut [0; 1024]);
                let body = crate::demo::DEMO_QR_PNG;
                let head = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: image/png\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let _ = stream.write_all(head.as_bytes());
                let _ = stream.write_all(body);
            }
        });
        let html = format!(
            "<p><img width=222 height=222 alt=\"Scan\" src=\"http://127.0.0.1:{port}/qr.png\"></p>"
        );
        let (wake, _keep) = mpsc::channel();
        let mut hidden = Renderer::new(
            html.clone(),
            ImagePolicy::default(),
            Marks::default(),
            wake,
            answers(),
        );
        hidden.render(400, 1.0, true);
        assert!(qr_links(hidden.document.as_ref().expect("a document")).is_empty());
        let (wake, loads) = mpsc::channel();
        let mut renderer = Renderer::new(html, everything(), Marks::default(), wake, answers());
        renderer.render(400, 1.0, true);
        let deadline = Instant::now() + Duration::from_secs(10);
        while !matches!(loads.try_recv(), Ok(Command::Loaded)) {
            assert!(Instant::now() < deadline, "never loaded");
            std::thread::sleep(Duration::from_millis(20));
        }
        renderer.render(400, 1.0, true);
        assert_eq!(
            qr_links(renderer.document.as_ref().expect("a document")).len(),
            1
        );
    }

    #[test]
    fn a_mailto_link_is_left_alone() {
        let renderer = link_finder(
            "<p><a href=\"mailto:help@evil.example\" style=\"color:#0000ee\">Write to us</a></p>",
        );
        let document = renderer.document.as_ref().expect("a document");
        let link = the_link(document);
        assert_eq!(
            document.resolved_style_value(link, "color"),
            "rgb(0, 0, 238)"
        );
        assert_eq!(page_text(document).trim(), "Write to us");
    }

    #[test]
    fn a_link_whose_scheme_holds_a_wide_character_is_not_followed() {
        for href in ["httpsé://x", "httpé://x", "mailtoé:x", "ht€ps://x", "é"] {
            assert_eq!(followable(href), None, "{href}");
        }
        assert_eq!(
            followable(" HTTPS://good.example ").as_deref(),
            Some("HTTPS://good.example")
        );
        assert_eq!(followable("https:"), None);
    }

    #[test]
    fn a_page_with_a_wide_character_in_a_links_scheme_is_drawn() {
        let renderer = link_finder(
            "<p style=\"margin:0;font-size:20px\"><a href=\"httpsé://x\">Odd</a> \
             <a href=\"https://evil.example/\">Plain</a></p>",
        );
        let document = renderer.document.as_ref().expect("a document");
        assert!(page_text(document).contains("Odd"));
        assert!(page_text(document).contains("Plain (evil.example)"));
        assert_eq!(renderer.link_at(1.0, 10.0).map(|link| link.href), None);
    }

    fn rendered_height(html: String) -> u32 {
        let (wake, _) = mpsc::channel();
        Renderer::new(
            html,
            ImagePolicy::default(),
            Marks::default(),
            wake,
            answers(),
        )
        .render(800, 1.0, true)
        .height
    }

    #[test]
    fn a_blocked_images_label_breaks_only_between_words() {
        let renderer = link_finder(
            "<table width=32 height=32 style=\"width:32px;height:32px;display:inline-block;\
             table-layout:fixed\"><tr><td style=\"word-break:break-word\">\
             <img src=\"https://x.test/f.png\" alt=\"Facebook icon\"></td></tr></table>",
        );
        let document = renderer.document.as_ref().expect("a document");
        let label = document
            .tree()
            .iter()
            .find(|(_, node)| node.data.is_element_with_tag_name(&local_name!("span")))
            .and_then(|(id, _)| document.get_client_bounding_rect(id))
            .expect("a label");
        assert!(label.height < 60.0, "{label:?}");
    }

    #[test]
    fn measures_a_page_whose_root_is_as_tall_as_the_window() {
        let lines = "<p>line</p>".repeat(100);
        let html = format!(
            "<html><head><style>html, body {{ height: 100% !important; }}</style></head>\
             <body>{lines}</body></html>"
        );
        assert!(rendered_height(html) > 3000);
    }

    #[test]
    fn measures_a_page_laid_out_outside_its_root() {
        let lines = "<p>line</p>".repeat(100);
        let html = format!(
            "<html><body><div style=\"position:absolute;top:0\">{lines}</div></body></html>"
        );
        assert!(rendered_height(html) > 3000);
    }

    #[test]
    fn measures_a_table_nested_straight_in_a_table() {
        let lines = "<p>line</p>".repeat(100);
        let html = format!(
            "<html><body><div style=\"display:table;width:100%\">\
             <div style=\"display:table;width:100%\"><div style=\"display:table-cell\">{lines}\
             </div></div></div></body></html>"
        );
        assert!(rendered_height(html) > 3000);
    }

    #[test]
    fn a_blocked_image_before_a_table_without_cells_leaves_it_whole() {
        let lines = "<p>line</p>".repeat(100);
        let html = format!(
            "<html><body><div style=\"display:table;width:100%\">\
             <img src=\"https://cdn.example.com/a.png\">\
             <div style=\"display:table;width:100%\"><div style=\"display:table-cell\">{lines}\
             </div></div></div></body></html>"
        );
        assert!(rendered_height(html) > 3000);
    }

    #[test]
    fn a_page_parsed_again_keeps_its_layout_after_a_narrow_measure() {
        let lines = "<p>line</p>".repeat(50);
        let html = format!(
            "<html><head><style>@media (max-width:520px){{.stack .column{{display:block}}}}</style>\
             </head><body><table class=\"stack\" width=\"600\"><tr><td class=\"column\">{lines}</td>\
             </tr></table><div style=\"display:table\"><div>{lines}</div></div></body></html>"
        );
        assert!(rendered_height(html) > 3000);
    }

    #[test]
    fn an_email_that_declares_itself_xhtml_is_read_as_html() {
        let rules = ".a { color: #123456 } ".repeat(400);
        let starts = [
            "<!DOCTYPE html PUBLIC \"-//W3C//DTD XHTML 1.0 Transitional//EN\" \
             \"http://www.w3.org/TR/xhtml1/DTD/xhtml1-transitional.dtd\">\n<html>",
            "<?xml version=\"1.0\" encoding=\"utf-8\"?>\n<html>",
            "<html xmlns=\"http://www.w3.org/1999/xhtml\">",
        ];
        for start in starts {
            let html =
                format!("{start}<head><style>{rules}</style></head><body><p>Hi</p></body></html>");
            assert!(rendered_height(html) < 100, "{start}");
        }
    }

    #[test]
    fn a_page_redrawn_past_its_own_breakpoint_draws_its_content() {
        let column = "<p>Words in a column of the template.</p>".repeat(30);
        let html = format!(
            "<html><head><style>@media (max-width:520px){{.stack .column{{display:block;width:100%}}}}\
             </style></head><body><table class=\"stack\" width=\"500\" align=\"center\"><tr>\
             <td class=\"column\" width=\"250\">{column}</td><td class=\"column\" width=\"250\">{column}</td>\
             </tr></table></body></html>"
        );
        let inked = |rendered: &super::Rendered| {
            rendered
                .tiles
                .iter()
                .flat_map(|tile| tile.pixels.iter())
                .filter(|pixel| pixel.r() < 128)
                .count()
        };
        let fresh = {
            let (wake, _) = mpsc::channel();
            Renderer::new(
                html.clone(),
                ImagePolicy::default(),
                Marks::default(),
                wake,
                answers(),
            )
            .render(500, 1.0, false)
        };
        let (wake, _) = mpsc::channel();
        let mut renderer = Renderer::new(
            html,
            ImagePolicy::default(),
            Marks::default(),
            wake,
            answers(),
        );
        renderer.render(634, 1.0, true);
        let redrawn = renderer.render(500, 1.0, true);
        assert_eq!(redrawn.height, fresh.height);
        assert_eq!(inked(&redrawn), inked(&fresh));
        assert!(inked(&fresh) > 0);
    }

    #[test]
    fn stacks_the_blocks_a_table_holds_without_cells() {
        let lines = "<p>line</p>".repeat(50);
        let html = format!(
            "<html><body><div style=\"display:table\"><div>{lines}</div> <div>{lines}</div>\
             </div></body></html>"
        );
        assert!(rendered_height(html) > 3000);
    }

    #[test]
    fn the_render_thread_ends_when_its_page_goes() {
        let mut page = Page::new(
            "<p>Hello</p>".into(),
            ImagePolicy::default(),
            Marks::default(),
            egui::Context::default(),
        );
        let replies = std::mem::replace(&mut page.replies, mpsc::channel().1);
        drop(page);
        let deadline = Instant::now() + Duration::from_secs(5);
        let ended = loop {
            match replies.try_recv() {
                Err(mpsc::TryRecvError::Disconnected) => break true,
                _ if Instant::now() > deadline => break false,
                _ => std::thread::sleep(Duration::from_millis(20)),
            }
        };
        assert!(ended);
    }

    #[test]
    fn an_answer_from_the_render_thread_wakes_the_window() {
        let window = egui::Context::default();
        for _ in 0..3 {
            window
                .run_ui(egui::RawInput::default(), |_| {})
                .textures_delta
                .clear();
        }
        assert!(!window.has_requested_repaint());
        let page = Page::new(
            "<p>Hello</p>".into(),
            ImagePolicy::default(),
            Marks::default(),
            window.clone(),
        );
        let _ = page.commands.send(Command::Point {
            x: 1.0,
            y: 1.0,
            click: false,
        });
        let deadline = Instant::now() + Duration::from_secs(5);
        while !window.has_requested_repaint() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(window.has_requested_repaint());
    }

    fn natural(body: &str) -> f32 {
        let html = format!("<html><body style=\"margin:0\">{body}</body></html>");
        let (wake, _) = mpsc::channel();
        Renderer::new(
            html,
            ImagePolicy::default(),
            Marks::default(),
            wake,
            answers(),
        )
        .render(800, 1.0, true)
        .natural
        .expect("a measured width")
    }

    #[test]
    fn the_pane_skips_measuring_an_email_that_fits() {
        let render = |body: &str| {
            let html = format!("<html><body style=\"margin:0\">{body}</body></html>");
            let (wake, _) = mpsc::channel();
            Renderer::new(
                html,
                ImagePolicy::default(),
                Marks::default(),
                wake,
                answers(),
            )
            .render(800, 1.0, false)
            .natural
        };
        assert_eq!(render("<p>A short note.</p>"), None);
        let wide =
            render("<table width=1200 style=\"width:1200px\"><tr><td>Wide</td></tr></table>");
        assert!(wide.is_some_and(|width| width >= 1199.0), "{wide:?}");
    }

    #[test]
    fn content_that_always_overshoots_its_layout_settles() {
        let html = "<html><body style=\"margin:0\"><div style=\"width:100%;padding-right:20px\">\
                    Fluid text in a full-width block with padding.</div></body></html>";
        for room in [480.0, 634.0, 900.0] {
            let (wake, _) = mpsc::channel();
            let mut renderer = Renderer::new(
                html.into(),
                ImagePolicy::default(),
                Marks::default(),
                wake,
                answers(),
            );
            let mut natural = None;
            let mut asked = Vec::new();
            for _ in 0..4 {
                let fit = Sizing::Bubble.fit(natural, room);
                let width = fit.layout.round() as u32;
                let request = (width, fit.zoom.to_bits());
                if asked.last() == Some(&request) {
                    break;
                }
                asked.push(request);
                natural = renderer.render(width, fit.zoom, true).natural;
            }
            assert!(asked.len() < 4, "{room}: {asked:?}");
        }
    }

    #[test]
    fn a_fixed_template_measures_its_own_width() {
        let width =
            natural("<table width=600 style=\"width:600px\"><tr><td>Statement</td></tr></table>");
        assert!((598.0..=602.0).contains(&width), "{width}");
    }

    #[test]
    fn content_clipped_by_its_box_is_not_measured() {
        let width = natural(
            "<div style=\"width:300px;overflow:hidden\">\
             <div style=\"width:2000px\">a carousel strip</div></div>",
        );
        assert!(width <= PROBE + 1.0, "{width}");
    }

    #[test]
    fn a_template_in_a_box_that_only_clears_floats_keeps_its_width() {
        for wrapper in [
            "<div style=\"overflow:hidden\">",
            "<div style=\"overflow-x:hidden\">",
        ] {
            let width = natural(&format!(
                "{wrapper}<table width=600 style=\"width:600px\"><tr><td>Statement</td></tr></table></div>"
            ));
            assert!(width >= 599.0, "{wrapper}: {width}");
        }
    }

    #[test]
    fn a_long_preformatted_line_is_measured() {
        let width = natural(&format!("<pre>{}</pre>", "x".repeat(300)));
        assert!(width > 1000.0, "{width}");
    }

    #[test]
    fn flowing_text_measures_no_wider_than_the_probe() {
        let width = natural(&"<p>words that wrap </p>".repeat(40));
        assert!(width <= PROBE + 1.0, "{width}");
    }

    #[test]
    fn a_template_wider_than_the_room_is_shrunk_whole() {
        let fitted = fit(1200.0, 600.0);
        assert_eq!(fitted.layout, 1200.0);
        assert!((fitted.zoom - 0.5).abs() < 1e-6);
    }

    #[test]
    fn a_template_that_fits_is_drawn_at_its_own_size() {
        let fitted = fit(600.0, 900.0);
        assert_eq!((fitted.layout, fitted.zoom), (600.0, 1.0));
    }

    #[test]
    fn flowing_text_takes_the_room_up_to_the_cap() {
        assert_eq!(fit(PROBE, 500.0).layout, 500.0);
        assert_eq!(fit(PROBE, 1400.0).layout, FLUID);
    }

    fn frame(ctx: &egui::Context, events: Vec<egui::Event>, draw: &mut dyn FnMut(&mut egui::Ui)) {
        let input = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1400.0, 900.0),
            )),
            events,
            ..egui::RawInput::default()
        };
        ctx.run_ui(input, |ui| draw(ui)).textures_delta.clear();
    }

    fn until(what: &mut dyn FnMut() -> bool) {
        let deadline = Instant::now() + Duration::from_secs(20);
        while !what() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn a_link_is_found_where_it_is_painted_at_half_size() {
        let html = "<html><body style=\"margin:0\"><div style=\"width:1200px;height:40px;\
                    position:relative\"><a href=\"https://x.test/far\" style=\"position:absolute;\
                    left:1000px;top:0;width:100px;height:40px;display:block\">Far</a></div>\
                    </body></html>";
        let ctx = egui::Context::default();
        let mut page = Page::new(
            html.into(),
            ImagePolicy::default(),
            Marks::default(),
            ctx.clone(),
        );
        let origin = std::cell::Cell::new(egui::Pos2::ZERO);
        let draw = |page: &mut Page, ui: &mut egui::Ui| {
            origin.set(ui.next_widget_position());
            page.show_fitted(ui, Sizing::Bubble, 600.0);
        };
        until(&mut || {
            frame(&ctx, Vec::new(), &mut |ui| draw(&mut page, ui));
            page.ready()
                && page
                    .shown
                    .is_some_and(|(_, scale)| (scale - 0.5).abs() < 1e-3)
        });
        let at = origin.get() + egui::vec2(525.0, 10.0);
        let press = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: egui::Modifiers::NONE,
        };
        frame(&ctx, vec![egui::Event::PointerMoved(at)], &mut |ui| {
            draw(&mut page, ui)
        });
        frame(&ctx, vec![press(true)], &mut |ui| draw(&mut page, ui));
        frame(&ctx, vec![press(false)], &mut |ui| draw(&mut page, ui));
        let mut clicked = None;
        until(&mut || {
            frame(&ctx, Vec::new(), &mut |ui| draw(&mut page, ui));
            clicked = page.take_click();
            clicked.is_some()
        });
        assert_eq!(
            clicked.map(|link| link.href).as_deref(),
            Some("https://x.test/far")
        );
    }

    #[test]
    fn a_drawn_page_offers_its_area_for_a_menu() {
        let ctx = egui::Context::default();
        let mut page = Page::new(
            "<p>Hello</p>".into(),
            ImagePolicy::default(),
            Marks::default(),
            ctx.clone(),
        );
        frame(&ctx, Vec::new(), &mut |ui| {
            page.show_fitted(ui, Sizing::Bubble, 600.0);
        });
        assert!(page.area().is_none());
        until(&mut || {
            frame(&ctx, Vec::new(), &mut |ui| {
                page.show_fitted(ui, Sizing::Bubble, 600.0);
            });
            page.ready()
        });
        let area = page.area().expect("the page's area");
        assert!((area.rect.width() - 600.0).abs() < 1.0, "{:?}", area.rect);
    }

    #[test]
    fn a_page_drawn_before_its_new_render_fills_the_width_it_is_given() {
        let html = format!(
            "<html><body>{}</body></html>",
            "<p>words that wrap </p>".repeat(20)
        );
        let ctx = egui::Context::default();
        let mut page = Page::new(html, ImagePolicy::default(), Marks::default(), ctx.clone());
        let mut width = 0.0;
        let mut draw = |page: &mut Page, room: f32| {
            frame(&ctx, Vec::new(), &mut |ui| {
                let left = ui.next_widget_position().x;
                page.show_fitted(ui, Sizing::Bubble, room);
                width = ui.min_rect().right() - left;
            });
        };
        until(&mut || {
            draw(&mut page, 600.0);
            page.ready()
        });
        draw(&mut page, 400.0);
        assert!((width - 400.0).abs() < 1.0, "{width}");
    }

    #[test]
    fn a_wide_email_is_never_shown_at_the_width_it_was_first_guessed() {
        let html = "<html><body style=\"margin:0\"><table width=1200 style=\"width:1200px\">\
                    <tr><td>Wide</td></tr></table></body></html>";
        let ctx = egui::Context::default();
        let mut page = Page::new(
            html.into(),
            ImagePolicy::default(),
            Marks::default(),
            ctx.clone(),
        );
        let mut widths = Vec::new();
        until(&mut || {
            frame(&ctx, Vec::new(), &mut |ui| {
                page.show_fitted(ui, Sizing::Bubble, 600.0);
            });
            if page.ready() {
                widths.extend(page.shown.map(|(pixels, scale)| pixels as f32 / scale));
            }
            page.ready() && page.natural.is_some_and(|natural| natural > 1000.0) && widths.len() > 3
        });
        assert!(!widths.is_empty());
        assert!(widths.iter().all(|width| *width > 1100.0), "{widths:?}");
    }

    #[test]
    fn an_email_wider_than_its_narrow_layout_measures_its_full_width() {
        let html = "<html><body style=\"margin:0\"><style>.card{width:640px} \
                    @media (max-width:480px){.card{width:100%}}</style>\
                    <div class=\"card\">Statement</div></body></html>";
        let (wake, _) = mpsc::channel();
        let width = Renderer::new(
            html.into(),
            ImagePolicy::default(),
            Marks::default(),
            wake,
            answers(),
        )
        .render(600, 1.0, true)
        .natural
        .expect("a measured width");
        assert!(width >= 639.0, "{width}");
    }

    fn answers() -> Answers {
        Answers {
            outbox: mpsc::channel().0,
            window: egui::Context::default(),
            trackers: Arc::default(),
            image_hosts: Arc::default(),
        }
    }

    #[test]
    fn a_burst_of_loaded_images_renders_the_page_once() {
        let (commands, inbox) = mpsc::channel();
        let (outbox, replies) = mpsc::channel();
        let wake = commands.clone();
        let answers = Answers {
            outbox,
            window: egui::Context::default(),
            trackers: Arc::default(),
            image_hosts: Arc::default(),
        };
        std::thread::spawn(move || {
            Renderer::new(
                "<p>Hello</p>".into(),
                ImagePolicy::default(),
                Marks::default(),
                wake,
                answers,
            )
            .run(inbox)
        });
        let _ = commands.send(Command::Render {
            width: 400,
            scale: 1.0,
            measure: true,
        });
        assert!(replies.recv_timeout(Duration::from_secs(5)).is_ok());
        for _ in 0..20 {
            let _ = commands.send(Command::Loaded);
            std::thread::sleep(Duration::from_millis(5));
        }
        std::thread::sleep(Duration::from_secs(1));
        let _ = commands.send(Command::Stop);
        assert_eq!(replies.iter().count(), 1);
    }

    #[test]
    fn images_are_fetched_a_few_at_a_time() {
        use std::io::{Read, Write};
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = listener.local_addr().expect("an address").port();
        let open = Arc::new(AtomicUsize::new(0));
        let most = Arc::new(AtomicUsize::new(0));
        let served = Arc::new(AtomicUsize::new(0));
        {
            let (open, most, served) = (open.clone(), most.clone(), served.clone());
            std::thread::spawn(move || {
                for stream in listener.incoming().flatten() {
                    let (open, most, served) = (open.clone(), most.clone(), served.clone());
                    std::thread::spawn(move || {
                        let mut stream = stream;
                        let now = open.fetch_add(1, Ordering::SeqCst) + 1;
                        most.fetch_max(now, Ordering::SeqCst);
                        let _ = stream.read(&mut [0; 1024]);
                        std::thread::sleep(Duration::from_millis(150));
                        open.fetch_sub(1, Ordering::SeqCst);
                        let _ = stream.write_all(
                            b"HTTP/1.1 200 OK\r\nContent-Type: image/gif\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        );
                        served.fetch_add(1, Ordering::SeqCst);
                    });
                }
            });
        }
        let images: String = (0..12)
            .map(|n| format!("<img width=100 height=100 src=\"http://127.0.0.1:{port}/{n}.gif\">"))
            .collect();
        let (wake, _keep) = mpsc::channel();
        let mut renderer = Renderer::new(
            format!("<p>{images}</p>"),
            everything(),
            Marks::default(),
            wake,
            answers(),
        );
        renderer.render(400, 1.0, true);
        let deadline = Instant::now() + Duration::from_secs(10);
        while served.load(Ordering::SeqCst) < 12 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(served.load(Ordering::SeqCst), 12);
        assert!(most.load(Ordering::SeqCst) <= super::FETCHERS);
    }

    #[test]
    fn a_page_drawn_at_a_new_width_does_not_fetch_its_images_again() {
        use std::io::{Read, Write};
        use std::sync::Arc;
        use std::sync::atomic::{AtomicUsize, Ordering};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = listener.local_addr().expect("an address").port();
        let served = Arc::new(AtomicUsize::new(0));
        {
            let served = served.clone();
            std::thread::spawn(move || {
                for mut stream in listener.incoming().flatten() {
                    let _ = stream.read(&mut [0; 1024]);
                    let _ = stream.write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Type: image/gif\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                    served.fetch_add(1, Ordering::SeqCst);
                }
            });
        }
        let html =
            format!("<p><img width=100 height=100 src=\"http://127.0.0.1:{port}/a.gif\"></p>");
        let (wake, _keep) = mpsc::channel();
        let mut renderer = Renderer::new(html, everything(), Marks::default(), wake, answers());
        renderer.render(400, 1.0, true);
        let deadline = Instant::now() + Duration::from_secs(10);
        while served.load(Ordering::SeqCst) < 1 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(100));
        renderer.render(600, 1.0, true);
        renderer.render(500, 2.0, true);
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(served.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn renders_a_message_with_relative_urls() {
        let html = "<html><head><link rel=stylesheet href=\"s.css\">\
            <style>@import \"t.css\";</style></head><body>\
            <img src=\"image001.png\"><img src=\"//tracker.example/p.gif\">\
            <img src=\" \"><p>Text</p></body></html>";
        for all in [false, true] {
            let (wake, _) = mpsc::channel();
            let images = ImagePolicy {
                all,
                ..Default::default()
            };
            let mut renderer =
                Renderer::new(html.into(), images, Marks::default(), wake, answers());
            assert!(renderer.render(800, 1.0, true).height > 0);
        }
    }

    fn provided(url: &str) -> Vec<u8> {
        let (wake, _keep) = mpsc::channel();
        let provider = super::Provider {
            allowed: [url.to_string()].into(),
            policy: Arc::new(everything()),
            trackers: Arc::default(),
            fetched: Default::default(),
            scanned: Default::default(),
            wake,
            jobs: std::sync::OnceLock::new(),
        };
        provide(&provider, url)
    }

    fn provide(provider: &super::Provider, url: &str) -> Vec<u8> {
        use blitz_traits::net::{Bytes, NetHandler, NetProvider, Request, Url};
        struct Handler(mpsc::Sender<Vec<u8>>);
        impl NetHandler for Handler {
            fn bytes(self: Box<Self>, _url: String, bytes: Bytes) {
                let _ = self.0.send(bytes.to_vec());
            }
        }
        let (sender, answer) = mpsc::channel();
        provider.fetch(
            0,
            Request::get(Url::parse(url).expect("a URL")),
            Box::new(Handler(sender)),
        );
        answer
            .recv_timeout(Duration::from_secs(10))
            .expect("an answer")
    }

    fn quoted_sources(html: &str) -> Vec<String> {
        html.split("src=\"")
            .skip(1)
            .map(|rest| rest[..rest.find('"').expect("a closing quote")].to_string())
            .collect()
    }

    const GZIP: &[u8] = b"\x1f\x8b\x08\x00\x00\x00\x00\x00\x00\x03\xb3\x29\x2e\x4b\xb7\x03\x00";

    #[test]
    fn a_compressed_svg_is_never_inflated() {
        let svg = zirbe_store::attachment_page("bomb.svg", GZIP);
        let svgz = zirbe_store::attachment_page("bomb.svgz", GZIP);
        let plain = zirbe_store::attachment_page("logo.svg", b"<svg></svg>");
        assert_eq!(provided(&quoted_sources(&svg)[0]), Vec::<u8>::new());
        assert_eq!(provided(&quoted_sources(&svgz)[0]), Vec::<u8>::new());
        assert_eq!(provided(&quoted_sources(&plain)[0]), b"<svg></svg>");
        let encoded = base64::Engine::encode(&super::STANDARD, GZIP);
        let archive = format!(
            "From: <Saved by Blink>\r\nContent-Type: multipart/related; boundary=x\r\n\r\n--x\r\nContent-Type: text/html\r\n\r\n<img src=\"cid:bomb@host\">\r\n--x\r\nContent-Type: image/svg+xml\r\nContent-ID: <bomb@host>\r\nContent-Transfer-Encoding: base64\r\n\r\n{encoded}\r\n--x--\r\n"
        );
        let page = zirbe_store::attachment_page("page.mht", archive.as_bytes());
        let embedded = &quoted_sources(&page)[0];
        assert!(embedded.starts_with("data:image/"), "{embedded}");
        assert_eq!(provided(embedded), Vec::<u8>::new());
    }

    fn encoded(bytes: &[u8]) -> String {
        base64::Engine::encode(&super::STANDARD, bytes)
    }

    fn prepared(html: &str) -> Vec<String> {
        let (wake, _keep) = mpsc::channel();
        let mut renderer = Renderer::new(
            html.into(),
            ImagePolicy::default(),
            Marks::default(),
            wake,
            answers(),
        );
        let document = renderer.document(800, 1.0, false);
        document
            .tree()
            .iter()
            .filter(|(_, node)| {
                node.data
                    .downcast_element()
                    .is_some_and(|element| &*element.name.local == "svg")
            })
            .map(|(_, node)| node.svg_source())
            .collect()
    }

    fn nested_gzip() -> Vec<(String, String)> {
        let gzip = encoded(GZIP);
        let nested = encoded(
            format!(
                "<svg xmlns=\"http://www.w3.org/2000/svg\"><image href=\"data:image/svg+xml;base64,{gzip}\"/></svg>"
            )
            .as_bytes(),
        );
        let spaced: String = gzip.chars().flat_map(|c| [c, ' ']).collect();
        let mut forms: Vec<(String, String)> = [
            format!("data:image/svg+xml;base64,{gzip}"),
            format!("data:;base64,{gzip}"),
            format!(" DATA:Image/SVG+XML;BASE64,{spaced}"),
            format!("data:image/png&quot;;base64,{gzip}"),
            format!("&#000000000100;ata:image/svg+xml;base64,{gzip}"),
            format!("d&#9;ata:image/svg+xml;base64,{gzip}"),
            format!("d&#10;ata:;base64,{gzip}"),
            format!("d\nata:;base64,{gzip}"),
            format!("data:image/png;base64,{gzip}"),
        ]
        .into_iter()
        .map(|href| (href, gzip.clone()))
        .collect();
        forms.push((format!("data:image/svg+xml;base64,{nested}"), nested));
        forms.push((
            "data:image/svg+xml,%1F%8B%08%00%00%00%00%00%00%03".into(),
            "%1F%8B".into(),
        ));
        forms
    }

    fn real_png() -> String {
        format!(
            "data:image/png;base64,{}",
            encoded(crate::demo::DEMO_QR_PNG)
        )
    }

    const SVG_OPEN: &str = "<svg xmlns=\"http://www.w3.org/2000/svg\" \
        xmlns:xlink=\"http://www.w3.org/1999/xlink\" \
        xmlns:q=\"http://www.w3.org/1999/xlink\" width=\"10\" height=\"10\">";

    fn images(attribute: &str, href: &str) -> [String; 2] {
        [
            format!("<image {attribute}=\"{href}\" width=\"10\" height=\"10\"/>"),
            format!(
                "<filter id=\"f\"><feImage {attribute}=\"{href}\"/></filter><rect filter=\"url(#f)\" width=\"10\" height=\"10\"/>"
            ),
        ]
    }

    #[test]
    fn no_compressed_svg_in_the_html_reaches_the_svg_reader() {
        let gzip = encoded(GZIP);
        let unread = |html: &str, payload: &str| {
            for source in prepared(html) {
                assert!(!source.contains(payload), "{html}\n{source}");
                assert!(!super::inflates(source.as_bytes()), "{html}\n{source}");
            }
        };
        for (href, payload) in nested_gzip() {
            for attribute in ["href", "xlink:href", "q:href"] {
                for image in images(attribute, &href) {
                    unread(&format!("<p>{SVG_OPEN}{image}</svg></p>"), &payload);
                }
            }
        }
        let image = format!(
            "<image xmlns=\"http://www.w3.org/2000/svg\" id=\"b\" href=\"data:image/svg+xml;base64,{gzip}\" width=\"10\" height=\"10\"/>"
        );
        for hidden in ["style", "xmp", "noembed", "noframes", "iframe"] {
            for point in ["desc", "title", "foreignObject"] {
                unread(
                    &format!(
                        "{SVG_OPEN}<{point}><{hidden}>{image}</{hidden}></{point}><use href=\"#b\" width=\"10\" height=\"10\"/></svg>"
                    ),
                    &gzip,
                );
            }
        }
        unread(
            &format!(
                "{SVG_OPEN}<desc><plaintext></plaintext></desc><image href=\"data:image/svg+xml;base64,{gzip}\"/><desc><plaintext>"
            ),
            &gzip,
        );
        let png = real_png();
        for (kept, href) in [
            (
                format!("<image href=\"{png}\" width=\"10\" height=\"10\"/>"),
                png.as_str(),
            ),
            (
                "<path d=\"M0 0L10 10\" stroke=\"red\"/><image href=\"#shape\"/>".to_string(),
                "#shape",
            ),
        ] {
            let html = format!("<p>{SVG_OPEN}{kept}</svg></p>");
            let sources = prepared(&html);
            assert_eq!(sources.len(), 1, "{html}");
            assert!(!super::inflates(sources[0].as_bytes()), "{}", sources[0]);
            assert!(
                sources[0].contains(&format!("href=\"{href}\"")),
                "{}",
                sources[0]
            );
        }
    }

    #[test]
    fn no_mark_is_made_inside_a_compressed_svg() {
        let gzip = encoded(GZIP);
        let png = real_png();
        let html = format!(
            "<p>{SVG_OPEN}<foreignObject><a href=\"https://evil.example/a\"><img src=\"{png}\" width=\"10\" height=\"10\"></a></foreignObject><image href=\"data:image/svg+xml;base64,{gzip}\"/></svg></p>"
        );
        let (wake, _keep) = mpsc::channel();
        let mut renderer = Renderer::new(
            html,
            ImagePolicy::default(),
            Marks::default(),
            wake,
            answers(),
        );
        let document = renderer.document(800, 1.0, false);
        let marks = document
            .tree()
            .iter()
            .filter(|(_, node)| node.data.attr(LocalName::from(super::MARK)).is_some())
            .count();
        assert_eq!(marks, 0);
        assert!(renderer.marked.locks.is_empty());
    }

    #[test]
    fn no_served_svg_leads_the_svg_reader_to_gzip() {
        let served = |inner: &str| {
            let svg = format!("{SVG_OPEN}{inner}</svg>");
            provided(&format!(
                "data:image/svg+xml;base64,{}",
                encoded(svg.as_bytes())
            ))
        };
        for (href, _) in nested_gzip() {
            for attribute in ["href", "xlink:href", "q:href", "other:href"] {
                for image in images(attribute, &href) {
                    let image =
                        image.replace("<image ", "<image xmlns:other=\"urn:example:other\" ");
                    assert_eq!(served(&image), Vec::<u8>::new(), "{image}");
                }
            }
        }
        for inner in [
            "<image href=\"data:image/svg+xml,%3Csvg%2F%3E\"/>",
            "<image href=\"data:TEXT/Plain;charset=utf-8,%3Csvg%2F%3E\"/>",
            "<image href=\"data:image svg,%3Csvg%2F%3E\"/>",
            "<image href=\"data:image/png;base64,R0lGODlh\"/>",
            "<image href=\"data:image/jpg;base64,R0lGODlh\"/>",
            "<image href=\"<\"/>",
            "<image href=\"x\">",
        ] {
            assert_eq!(served(inner), Vec::<u8>::new(), "{inner}");
        }
        let entity =
            format!("<!DOCTYPE svg [<!ENTITY i \"x\">]>{SVG_OPEN}<image href=\"&i;\"/></svg>");
        assert_eq!(
            provided(&format!(
                "data:image/svg+xml;base64,{}",
                encoded(entity.as_bytes())
            )),
            Vec::<u8>::new()
        );
        let png = real_png();
        for inner in [
            format!("<image href=\"{png}\"/>"),
            format!("<image xlink:href=\"{png}\"/>"),
            "<image href=\"#shape\"/>".to_string(),
            "<image href=\"data:image/jpg;base64,/9j/4AAQSkZJRgABAQ==\"/>".to_string(),
            "<image href=\"data:image/jpeg;base64,/9j/4AAQSkZJRgABAQ==\"/>".to_string(),
            "<metadata>metadata: none, at all</metadata>".to_string(),
            "<style>@font-face { src: url(data:font/woff2;base64,d09GMg==) }</style>".to_string(),
        ] {
            assert!(!served(&inner).is_empty(), "{inner}");
        }
        assert_eq!(provided(&png), crate::demo::DEMO_QR_PNG);
    }

    #[test]
    fn judging_a_served_svg_or_an_href_stays_linear() {
        let size = 4 * 1024 * 1024;
        let within = |what: &str, judge: &dyn Fn()| {
            let started = Instant::now();
            judge();
            let took = started.elapsed();
            assert!(took < Duration::from_secs(2), "{what} took {took:?}");
        };
        for (what, href) in [
            ("&amp;", format!("data:,{}", "&amp;".repeat(size / 5))),
            ("data:", format!("data:,{}", "data:".repeat(size / 5))),
            ("spaces", format!("{}data:,", " ".repeat(size))),
        ] {
            let svg = format!("{SVG_OPEN}<image href=\"{href}\"/></svg>");
            within(what, &|| assert!(super::inflates(svg.as_bytes())));
        }
        let unparsed = format!("{SVG_OPEN}{}</svg>", "&#".repeat(size / 2));
        within("&#", &|| assert!(super::inflates(unparsed.as_bytes())));
        let dropping = |inner: &dyn Fn(usize) -> String, size: usize| {
            let mut document = HtmlDocument::from_html(
                &format!("{SVG_OPEN}{}</svg>", inner(size)),
                DocumentConfig::default(),
            );
            let started = Instant::now();
            super::drop_compressed_svgs(&mut document);
            let took = started.elapsed();
            assert!(!document.tree().iter().any(|(_, node)| {
                node.data
                    .downcast_element()
                    .is_some_and(|element| &*element.name.local == "svg")
            }));
            took
        };
        let inline: [(&str, &dyn Fn(usize) -> String); 3] = [
            ("&", &|size| {
                format!("<image href=\"data:,{}\"/>", "&".repeat(size))
            }),
            ("<image", &|size| {
                format!("<desc><style>{}</style></desc>", "<image ".repeat(size / 7))
            }),
            ("tabs", &|size| {
                format!("<image href=\"{}data:,\"/>", "\t".repeat(size))
            }),
        ];
        for (what, inner) in inline {
            let quarter = dropping(inner, size / 4);
            let whole = dropping(inner, size);
            assert!(
                whole < quarter * 8 + Duration::from_millis(100),
                "{what}: a quarter took {quarter:?}, the whole {whole:?}"
            );
        }
    }

    #[test]
    fn a_compressed_remote_image_is_never_inflated() {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = listener.local_addr().expect("an address").port();
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let _ = stream.read(&mut [0; 1024]);
                let mut response = format!(
                    "HTTP/1.1 200 OK\r\nContent-Type: image/svg+xml\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    GZIP.len()
                )
                .into_bytes();
                response.extend_from_slice(GZIP);
                let _ = stream.write_all(&response);
            }
        });
        assert_eq!(
            provided(&format!("http://127.0.0.1:{port}/bomb.svg")),
            Vec::<u8>::new()
        );
    }

    #[test]
    fn reads_data_urls_and_tells_remote_sources_apart() {
        assert_eq!(data_url("data:image/png;base64,aGk="), b"hi");
        assert_eq!(data_url("data:text/plain,hi"), b"hi");
        assert_eq!(data_url("data:image/png;BASE64,aGk="), b"hi");
        assert_eq!(
            data_url("data:image/svg+xml,%3Csvg%20width='1'%3E%3C/svg%3E"),
            b"<svg width='1'></svg>"
        );
        assert_eq!(data_url("data:image/png;base64,aG%6B="), b"hi");
        assert!(remote("https://example.com/a.png"));
        assert!(remote("//tracker.example/p.gif"));
        assert!(!remote("data:image/png;base64,aGk="));
        assert!(!remote(""));
    }

    #[test]
    fn finds_a_link_where_it_is_painted() {
        let button = link_finder(
            "<div style=\"padding:40px 0 0 100px\"><a href=\"https://x.test/button\" \
             style=\"display:inline-block;padding:14px 36px;line-height:20px\">Sign in</a></div>",
        );
        assert_eq!(
            button.link_at(110.0, 45.0).map(|link| link.href).as_deref(),
            Some("https://x.test/button")
        );
        assert!(button.link_at(250.0, 84.0).is_none());

        let column = link_finder(
            "<div style=\"padding-top:40px;font-size:0\"><div style=\"display:inline-block; \
             font-size:16px;width:300px\"><a href=\"https://x.test/text\">Support</a> \
             <a href=\"javascript:go()\">Script</a></div></div>",
        );
        assert_eq!(
            column.link_at(10.0, 50.0).map(|link| link.text).as_deref(),
            Some("Support")
        );
        assert!(column.link_at(10.0, 20.0).is_none());
        assert!(column.link_at(100.0, 50.0).is_none());
    }

    #[test]
    fn show_images_still_leaves_out_tracking_pixels() {
        let html = "<img src=\"https://x.test/logo.png\" width=\"120\" height=\"40\">\
            <img src=\"https://x.test/photo.jpg\">\
            <img src=\"https://x.test/open.gif\" width=\"1\" height=\"1\">\
            <img src=\"https://x.test/beacon.gif\" style=\"width: 1px; height: 1px\">\
            <img src=\"https://x.test/hidden.gif\" style=\"display:none\">\
            <img src=\"https://x.test/pixel.gif\" width=\"5\" height=\"5\">";
        let mut document = HtmlDocument::from_html(html, DocumentConfig::default());
        assert_eq!(leave_out_trackers(&mut document, &Recipient::default()), 3);
        let mut allowed: Vec<String> = image_sources(&document, &everything())
            .into_iter()
            .collect();
        allowed.sort();
        assert_eq!(
            allowed,
            [
                "https://x.test/logo.png",
                "https://x.test/photo.jpg",
                "https://x.test/pixel.gif"
            ]
        );
    }

    fn everything() -> ImagePolicy {
        ImagePolicy {
            all: true,
            ..Default::default()
        }
    }

    fn attribute_values(document: &BaseDocument) -> Vec<String> {
        let mut values = Vec::new();
        let mut unvisited = vec![document.root_node().id];
        while let Some(id) = unvisited.pop() {
            let node = document.get_node(id).expect("a node");
            if let Some(element) = node.data.downcast_element() {
                values.extend(element.attrs().iter().map(|attr| attr.value.to_string()));
            }
            unvisited.extend(node.children.iter().rev());
        }
        values
    }

    #[test]
    fn a_tracker_counts_once_and_loses_every_source() {
        let html = "<img src=\"https://x.test/a.gif\" width=1 height=1>\
            <img srcset=\"https://t.example/x?e=david%40anderix.com 1x, https://x.test/big.png 2x\">\
            <picture><source srcset=\"https://acme.us1.list-manage.com/open.php?u=1 1x\">\
            <img src=\"https://x.test/ok.png\"></picture>\
            <svg><image href=\"https://x.test/hidden.png\" style=\"display:none\"/>\
            <image xlink:href=\"https://x.test/also.png\" width=1 /></svg>\
            <img src=\"https://x.test/photo.png\" width=5 height=5>\
            <svg><image href=\"https://x.test/drawn.png\"/></svg>\
            <img src=\"data:image/gif;base64,R0lGODlhAQABAAAAACw=\" width=1 height=1>";
        let mut document = HtmlDocument::from_html(html, DocumentConfig::default());
        let recipient = Recipient::new(["david@anderix.com"]);
        assert_eq!(leave_out_trackers(&mut document, &recipient), 5);
        let left: Vec<String> = attribute_values(&document)
            .into_iter()
            .filter(|value| value.contains("://"))
            .collect();
        assert_eq!(
            left,
            ["https://x.test/photo.png", "https://x.test/drawn.png"]
        );
        let allowed: Vec<String> = image_sources(&document, &everything())
            .into_iter()
            .collect();
        assert_eq!(allowed, ["https://x.test/photo.png"]);
    }

    #[test]
    fn sources_are_every_url_an_image_can_load() {
        let html = "<img src=\"a.png\" srcset=\"https://x.test/1.png 1x,https://x.test/2,0.png 2x , c.png\">\
            <picture><source srcset=\"https://x.test/s.webp\"></picture>\
            <video><source srcset=\"https://x.test/v.png\"></video>\
            <svg><image href=\"https://x.test/h.png\" xlink:href=\"https://x.test/x.png\"/></svg>";
        let document = HtmlDocument::from_html(html, DocumentConfig::default());
        let found: Vec<Vec<String>> = document
            .tree()
            .iter()
            .map(|(_, node)| sources(node))
            .filter(|found| !found.is_empty())
            .collect();
        assert_eq!(
            found,
            [
                vec![
                    "a.png",
                    "https://x.test/1.png",
                    "https://x.test/2,0.png",
                    "c.png"
                ],
                vec!["https://x.test/s.webp"],
                vec!["https://x.test/v.png"],
                vec!["https://x.test/h.png", "https://x.test/x.png"],
            ]
        );
        let mut allowed: Vec<String> = image_sources(&document, &everything())
            .into_iter()
            .collect();
        allowed.sort();
        assert_eq!(
            allowed,
            [
                "https://x.test/1.png",
                "https://x.test/2,0.png",
                "https://x.test/s.webp"
            ]
        );
    }

    #[test]
    fn a_page_counts_the_trackers_it_leaves_out() {
        let html = "<p><img src=\"https://x.test/a.gif\" width=1 height=1>\
            <img src=\"https://x.test/b.gif\" hidden></p>";
        let page = Page::new(
            html.into(),
            everything(),
            Marks::default(),
            egui::Context::default(),
        );
        assert_eq!(page.trackers(), 0);
        let _ = page.commands.send(Command::Render {
            width: 400,
            scale: 1.0,
            measure: true,
        });
        let deadline = Instant::now() + Duration::from_secs(10);
        while page.trackers() < 2 && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        std::thread::sleep(Duration::from_millis(100));
        assert_eq!(page.trackers(), 2);
    }

    #[test]
    fn a_page_lists_its_image_hosts_in_order_without_trackers() {
        let html = "<p><img src=\"https://img.b.test/1.png\">\
            <img srcset=\"https://cdn.a.test/2.png 1x, https://img.b.test/3.png 2x\">\
            <img src=\"https://t.test/open.gif\" width=1 height=1>\
            <img src=\"data:image/gif;base64,R0lGODlhAQABAAAAACw=\">\
            <svg><image href=\"https://s.test/4.png\"/></svg>\
            <picture><source srcset=\"https://p.test/5.webp\"><img src=\"https://img.b.test/6.png\"></picture></p>";
        let page = Page::new(
            html.into(),
            ImagePolicy::default(),
            Marks::default(),
            egui::Context::default(),
        );
        assert!(page.image_hosts().is_empty());
        let _ = page.commands.send(Command::Render {
            width: 400,
            scale: 1.0,
            measure: true,
        });
        let deadline = Instant::now() + Duration::from_secs(10);
        while page.image_hosts().is_empty() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(
            page.image_hosts(),
            [
                vec!["img.b.test"],
                vec!["cdn.a.test", "img.b.test"],
                vec!["p.test", "img.b.test"]
            ]
        );
    }

    #[test]
    fn an_image_site_loads_while_other_images_stay_blocked() {
        let policy = ImagePolicy {
            all: false,
            sites: vec!["example.com".into()],
            ..Default::default()
        };
        let html = "<p><img alt=\"Logo\" src=\"https://img.example.com/a.png\">\
            <img alt=\"Banner\" src=\"https://other.net/b.png\">\
            <img alt=\"Lookalike\" src=\"https://badexample.com/c.png\"></p>";
        let document = HtmlDocument::from_html(html, DocumentConfig::default());
        let allowed: Vec<String> = image_sources(&document, &policy).into_iter().collect();
        assert_eq!(allowed, ["https://img.example.com/a.png"]);
        let (wake, _) = mpsc::channel();
        let mut renderer = Renderer::new(html.into(), policy, Marks::default(), wake, answers());
        renderer.render(400, 1.0, true);
        let document = renderer.document.as_ref().expect("a document");
        let text = page_text(document);
        assert!(
            text.contains("Banner") && text.contains("Lookalike"),
            "{text}"
        );
        assert!(!text.contains("Logo"), "{text}");
        assert_eq!(
            attribute_values(document)
                .into_iter()
                .filter(|value| value.contains("://"))
                .collect::<Vec<_>>(),
            ["https://img.example.com/a.png"]
        );
    }

    #[test]
    fn an_image_site_loads_an_image_only_when_every_source_is_on_an_image_site() {
        let html = "<p><img alt=\"Mixed\" src=\"data:image/gif;base64,R0lGODlhAQABAAAAACw=\" \
            srcset=\"https://img.example.com/1.png 1x, https://other.net/2.png 2x\">\
            <picture><source srcset=\"https://img.example.com/s.webp\">\
            <img alt=\"Fallback\" src=\"https://other.net/f.png\"></picture></p>";
        let document = HtmlDocument::from_html(html, DocumentConfig::default());
        let site = |sites: &[&str]| ImagePolicy {
            sites: sites.iter().map(|site| site.to_string()).collect(),
            ..Default::default()
        };
        assert!(image_sources(&document, &site(&["example.com"])).is_empty());
        let mut allowed: Vec<String> =
            image_sources(&document, &site(&["example.com", "other.net"]))
                .into_iter()
                .collect();
        allowed.sort();
        let every = [
            "https://img.example.com/1.png",
            "https://img.example.com/s.webp",
            "https://other.net/2.png",
            "https://other.net/f.png",
        ];
        assert_eq!(allowed, every);
        let mut allowed: Vec<String> = image_sources(&document, &everything())
            .into_iter()
            .collect();
        allowed.sort();
        assert_eq!(allowed, every);
        let (wake, _) = mpsc::channel();
        let mut renderer = Renderer::new(
            html.into(),
            site(&["example.com"]),
            Marks::default(),
            wake,
            answers(),
        );
        renderer.render(400, 1.0, true);
        let document = renderer.document.as_ref().expect("a document");
        assert!(
            attribute_values(document)
                .iter()
                .all(|value| !value.contains("://")),
            "{:?}",
            attribute_values(document)
        );
        let text = page_text(document);
        assert!(
            text.contains("Mixed") && text.contains("Fallback"),
            "{text}"
        );
    }

    fn redirecting(location: &str) -> (u16, Arc<Mutex<Vec<String>>>) {
        use std::io::{Read, Write};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = listener.local_addr().expect("an address").port();
        let location = location.replace("{port}", &port.to_string());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = Arc::clone(&asked);
        std::thread::spawn(move || {
            for mut stream in listener.incoming().flatten() {
                let mut request = [0; 2048];
                let read = stream.read(&mut request).unwrap_or(0);
                let request = String::from_utf8_lossy(&request[..read]).to_string();
                let path = request.split(' ').nth(1).unwrap_or_default().to_string();
                log.lock().expect("log lock").push(path.clone());
                let response = match path.strip_prefix("/hop/").map(str::parse::<u32>) {
                    _ if path == "/a.png" => format!(
                        "HTTP/1.1 302 Found\r\nLocation: {location}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
                    ),
                    Some(Ok(hop)) => format!(
                        "HTTP/1.1 302 Found\r\nLocation: /hop/{}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                        hop + 1
                    ),
                    _ => "HTTP/1.1 200 OK\r\nContent-Type: image/gif\r\nContent-Length: 6\r\nConnection: close\r\n\r\nGIF89a".to_string(),
                };
                let _ = stream.write_all(response.as_bytes());
            }
        });
        (port, asked)
    }

    #[test]
    fn a_redirect_to_a_url_naming_the_recipient_is_not_followed() {
        let policy = ImagePolicy {
            all: true,
            recipient: Arc::new(Recipient::new(["david@anderix.com"])),
            ..Default::default()
        };
        let (port, asked) = redirecting("/p.gif?e=david%40anderix.com");
        assert_eq!(
            fetch_image(&format!("http://127.0.0.1:{port}/a.png"), &policy),
            Err(Tracker::Recipient)
        );
        assert_eq!(*asked.lock().expect("log lock"), ["/a.png"]);
    }

    #[test]
    fn a_redirect_to_a_tracker_host_is_counted_once_however_often_it_is_asked_for() {
        let (port, asked) = redirecting("https://acme.us1.list-manage.com/open.php?u=1");
        let trackers = Arc::new(super::Trackers::default());
        let url = format!("http://127.0.0.1:{port}/a.png");
        for _ in 0..2 {
            let (wake, _keep) = mpsc::channel();
            let provider = super::Provider {
                allowed: [url.clone()].into(),
                policy: Arc::new(everything()),
                trackers: Arc::clone(&trackers),
                fetched: Default::default(),
                scanned: Default::default(),
                wake,
                jobs: std::sync::OnceLock::new(),
            };
            assert_eq!(provide(&provider, &url), Vec::<u8>::new());
        }
        assert_eq!(trackers.count(), 1);
        assert_eq!(*asked.lock().expect("log lock"), ["/a.png", "/a.png"]);
    }

    #[test]
    fn a_redirect_is_followed_relative_to_its_url_up_to_five_hops() {
        let (port, asked) = redirecting("/hop/1");
        assert_eq!(
            fetch_image(&format!("http://127.0.0.1:{port}/hop/1"), &everything()),
            Ok(None)
        );
        assert_eq!(asked.lock().expect("log lock").len(), 6);
        let (port, _) = redirecting("/b.gif");
        assert_eq!(
            fetch_image(&format!("http://127.0.0.1:{port}/a.png"), &everything()),
            Ok(Some(b"GIF89a".to_vec()))
        );
    }

    #[test]
    fn a_redirect_to_another_scheme_stops_the_fetch() {
        let (port, asked) = redirecting("file:///etc/passwd");
        assert_eq!(
            fetch_image(&format!("http://127.0.0.1:{port}/a.png"), &everything()),
            Ok(None)
        );
        assert_eq!(*asked.lock().expect("log lock"), ["/a.png"]);
    }

    #[test]
    fn an_image_site_s_redirect_is_followed_only_on_an_image_site() {
        let site = ImagePolicy {
            sites: vec!["127.0.0.1".into()],
            ..Default::default()
        };
        let (port, asked) = redirecting("http://localhost:{port}/b.gif");
        let url = format!("http://127.0.0.1:{port}/a.png");
        assert_eq!(fetch_image(&url, &site), Ok(None));
        assert_eq!(*asked.lock().expect("log lock"), ["/a.png"]);
        assert_eq!(
            fetch_image(&url, &everything()),
            Ok(Some(b"GIF89a".to_vec()))
        );
        let (port, _) = redirecting("/b.gif");
        assert_eq!(
            fetch_image(&format!("http://127.0.0.1:{port}/a.png"), &site),
            Ok(Some(b"GIF89a".to_vec()))
        );
    }

    #[test]
    fn an_image_left_out_of_the_page_cannot_open_its_url_to_a_background() {
        let (port, asked) = redirecting("/unused");
        let tracker = format!("http://127.0.0.1:{port}/t.gif");
        let html = format!(
            "<template><img src=\"{tracker}\" width=1 height=1></template>\
             <div style=\"width:50px;height:50px;background:url({tracker})\"></div>"
        );
        let document = HtmlDocument::from_html(&html, DocumentConfig::default());
        assert!(image_sources(&document, &everything()).is_empty());
        let (wake, _keep) = mpsc::channel();
        let mut renderer = Renderer::new(html, everything(), Marks::default(), wake, answers());
        renderer.render(400, 1.0, true);
        std::thread::sleep(Duration::from_millis(500));
        renderer.render(400, 1.0, true);
        assert!(asked.lock().expect("log lock").is_empty());
    }
}
