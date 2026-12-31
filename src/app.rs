// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::collections::{BTreeSet, HashMap, HashSet};
use std::ptr;
use std::sync::mpsc::TryRecvError;
use std::sync::{Arc, Weak};
use std::time::Duration;

use eframe::egui::containers::menu::{MenuButton, MenuConfig};
use eframe::egui::{
    self, Align, Frame, Key, Layout, Margin, Modifiers, PopupCloseBehavior, Rect, RichText,
    ScrollArea, TextEdit, Ui, UiBuilder, pos2,
};
use zirbe_store::{
    Account, Alert, Arrival, Change, Conversation, Draft, Filter as JunkFilter, FolderInfo, Group,
    INBOX, Invite, Kind, Link, MailSource, Message, Outgoing, Person, Query, Recall, Reply, Role,
    Scope, Status, Store, Verdict, Warning, address_domain, by_bytes, shown_address, shown_name,
    too_broad_sender,
};

use crate::audio::{self, Audio};
use crate::bubbles::{self, Action, Choice};
use crate::composer::{self, Composer};
use crate::contacts::Contacts;
use crate::dates;
use crate::demo::Demo;
use crate::file_panel;
use crate::files;
use crate::filter::{self, Filter, View};
use crate::fonts;
use crate::held::Held;
use crate::instance::Instance;
use crate::link;
use crate::link_panel;
use crate::list;
use crate::media;
use crate::notify::Notifier;
use crate::page::{ImagePolicy, Marks};
use crate::palette::{self, Palette};
use crate::people;
use crate::people_and_sites::{Blocked, PeopleAndSites};
use crate::sender_panel::Act;
use crate::settings::{HtmlOpens, ImagesFrom, Settings, Who};
use crate::setup::{self, Chosen, Setup, Suggestions};
use crate::signin::{Outcome, SignIn};
use crate::system::Clock;
use crate::transcribe;
use crate::trust::{self, Trust};
use crate::video;
use crate::voice;
use crate::web_bubble::{self, Allow, Pressed, Shown, WebBubble};

const SEARCH: &str = "conversation search";

pub enum Source {
    Live(Store),
    Demo(Box<Demo>),
}

impl Source {
    fn mail(&self) -> &dyn MailSource {
        match self {
            Source::Live(store) => store,
            Source::Demo(demo) => demo.as_ref(),
        }
    }
}

enum Pane {
    Conversation,
    New(Box<Composer>),
}

#[derive(Default)]
struct Replying {
    target: Option<Message>,
    removed: Vec<Person>,
    all_recipients: bool,
    attachments: Vec<Outgoing>,
    picking: Option<std::sync::mpsc::Receiver<Vec<Outgoing>>>,
    recording: Option<RecordingStep>,
}

struct Hearing {
    account: String,
    key: String,
    message: Message,
    words: Vec<String>,
    stage: Heard,
}

enum Heard {
    Fetching { name: String, reply: Reply<Vec<u8>> },
    Transcribing(std::sync::mpsc::Receiver<Result<String, String>>),
}

enum RecordingStep {
    Voice(voice::Recording),
    VoiceReview(voice::Clip),
    Video(video::Recording, Option<Preview>),
    VideoReview(video::Clip, Preview),
    Preparing(
        &'static str,
        std::sync::mpsc::Receiver<Result<voice::Prepared, String>>,
    ),
}

struct Preview {
    number: u64,
    texture: egui::TextureHandle,
}

impl Preview {
    fn of(ctx: &egui::Context, frame: &video::Frame) -> Preview {
        let pixels = egui::ColorImage::from_rgba_unmultiplied(video::PREVIEW, &frame.rgba);
        Preview {
            number: frame.number,
            texture: ctx.load_texture("video message", pixels, egui::TextureOptions::LINEAR),
        }
    }

    fn show(&self, ui: &mut Ui) {
        ui.add(egui::Image::new(&self.texture).corner_radius(10.0));
        ui.add_space(4.0);
    }
}

enum Purpose {
    Forward { account: String, message: Message },
    Quoted { key: String },
    Draft { account: String, message: Message },
}

struct Reacting {
    conversation: String,
    account: String,
    target: Message,
    emoji: &'static str,
    at: std::time::Instant,
}

const COLUMN: f32 = 720.0;
const UNDO: Duration = Duration::from_secs(5);
const SETTINGS_MARGIN: f32 = 120.0;
/// The narrowest conversation pane that shows Web View beside the
/// conversation; a narrower one shows it in place of the conversation.
const WEB_VIEW_BESIDE: f32 = 1000.0;
const CONVERSATION_BESIDE: f32 = 360.0;
const WEB_VIEW_WIDTH: f32 = 680.0;
const WEB_VIEW_NARROWEST: f32 = 480.0;
const PREFETCH: usize = 5;
const TYPING_PAUSE: Duration = Duration::from_millis(250);

#[derive(Clone, Copy)]
enum Origin<'a> {
    Page(&'a Message),
    Offered(&'a Message),
}

enum Unsubscribing {
    Reading {
        conversation: String,
        account: String,
        message: Box<Message>,
        reply: Reply<zirbe_store::Original>,
    },
    Asking {
        conversation: String,
        draft: Box<Draft>,
    },
    Sending {
        conversation: String,
        reply: Reply,
    },
}

struct Fetching {
    conversation: String,
    work: Work,
}

/// A search of the mail kept on this computer, asked for once the typing
/// pauses.
struct KeptSearch {
    query: String,
    scope: Scope,
    typed: std::time::Instant,
    reply: Option<Reply<usize>>,
    done: bool,
}

struct ServerSearch {
    query: String,
    reply: Option<Reply<usize>>,
    result: Option<Result<usize, String>>,
}

struct Find {
    conversation: String,
    query: String,
    current: usize,
    scroll: bool,
    focus: bool,
    read: Option<(String, String)>,
}

impl Find {
    fn current_of(&self, found: &[usize]) -> Option<usize> {
        found
            .get(self.current.min(found.len().saturating_sub(1)))
            .copied()
    }
}

fn messages_found(
    conversation: &Conversation,
    query: &str,
    pages: &[(String, String)],
) -> Vec<usize> {
    let query = Query::new(query);
    if query.is_empty() {
        return Vec::new();
    }
    conversation
        .messages
        .iter()
        .enumerate()
        .filter(|(_, message)| {
            let key = bubbles::key_of(message);
            match pages.iter().find(|(page, _)| *page == key) {
                Some((_, text)) => query.matches_page(message, text),
                None => query.matches_message(message),
            }
        })
        .map(|(index, _)| index)
        .collect()
}

struct Emptying {
    account: String,
    name: String,
    label: String,
}

enum ListAction {
    SelectAll,
    MarkAllRead,
}

enum SenderAction {
    Know(String),
    Block(String, Person),
}

struct Reading {
    conversation: String,
    account: String,
    message: Message,
    attachment: Option<String>,
    images: ImagePolicy,
    pressed: Pressed,
    marks: Marks,
    shown: Shown,
}

enum Work {
    Original {
        purpose: Box<Purpose>,
        reply: Reply<zirbe_store::Original>,
    },
    Open {
        attached: Attached,
        agreed: Group,
        reply: Reply<Vec<u8>>,
    },
    Save {
        attached: Attached,
        agreed: Group,
        reply: Reply<Vec<u8>>,
    },
    Saving {
        name: String,
        reply: Reply,
    },
    Opening {
        name: String,
        reply: Reply,
    },
}

impl Work {
    fn doing(&self) -> String {
        match self {
            Work::Original { purpose, .. } => match purpose.as_ref() {
                Purpose::Forward { .. } => "Preparing the forward…".into(),
                Purpose::Quoted { .. } => "Downloading the quoted text…".into(),
                Purpose::Draft { .. } => "Opening the draft…".into(),
            },
            Work::Open { attached, .. } | Work::Save { attached, .. } => {
                format!("Downloading {}…", shown_name(&attached.name))
            }
            Work::Saving { name, .. } => format!("Saving {}…", shown_name(name)),
            Work::Opening { name, .. } => format!("Opening {}…", shown_name(name)),
        }
    }

    fn failed(&self, error: &str) -> String {
        match self {
            Work::Original { .. } => format!("The message could not be downloaded: {error}"),
            Work::Open { attached, .. } => {
                format!("{} did not open: {error}", shown_name(&attached.name))
            }
            Work::Opening { name, .. } => format!("{} did not open: {error}", shown_name(name)),
            Work::Save { attached, .. } => {
                format!("{} was not saved: {error}", shown_name(&attached.name))
            }
            Work::Saving { name, .. } => format!("{} was not saved: {error}", shown_name(name)),
        }
    }
}

fn column<R>(ui: &mut Ui, add: impl FnOnce(&mut Ui) -> R) -> R {
    let full = ui.available_rect_before_wrap();
    let width = full.width().min(COLUMN);
    let mut rect = full;
    rect.min.x = full.center().x - width / 2.0;
    rect.max.x = rect.min.x + width;
    ui.scope_builder(UiBuilder::new().max_rect(rect).layout(*ui.layout()), add)
        .inner
}

fn only_from(conversation: &Conversation, sender: &Person) -> bool {
    let mut others = conversation
        .messages
        .iter()
        .filter_map(|message| message.from.as_ref())
        .filter(|from| !from.is(&conversation.account))
        .peekable();
    others.peek().is_some() && others.all(|from| from.is(&sender.address))
}

fn stranger<'a>(conversation: &'a Conversation, account: Option<&Account>) -> Option<&'a Person> {
    conversation
        .own_messages()
        .iter()
        .rev()
        .filter_map(|message| message.from.as_ref())
        .find(|from| account.is_none_or(|account| !account.owns(&from.address)))
}

fn offers(sender: &Person) -> Vec<String> {
    let address = sender.address.trim().to_lowercase();
    if !address.contains('@') {
        return Vec::new();
    }
    let domain = address_domain(&address);
    let mut entries = vec![address];
    if domain != entries[0] && too_broad_sender(&domain).is_none() {
        entries.push(domain);
    }
    entries
}

const WARNED_SENDER: &str =
    "This sender has warnings. Hover over its address in the conversation to see them.";

fn known_refusal(trust: &Trust, entry: &str) -> Option<&'static str> {
    if trust.warnings_for(entry).is_empty() {
        None
    } else if entry.contains('@') {
        Some(WARNED_SENDER)
    } else {
        Some(
            "Someone at this domain has warnings. Hover over their address in a conversation to see them.",
        )
    }
}

fn favorite_refusal(settings: &Settings, trust: &Trust, address: &str) -> Option<&'static str> {
    if !trust.warnings_for(address).is_empty() {
        Some(WARNED_SENDER)
    } else if settings.is_favorite(address)
        && !settings.favorites.iter().any(|entry| entry == address)
    {
        Some("In Favorites by its domain")
    } else {
        None
    }
}

fn view_choice(ui: &mut Ui, view: View, unread: usize, searching: bool) -> Option<View> {
    let unknown = match unread {
        0 => "Unknown".to_string(),
        unread => format!("Unknown ({unread})"),
    };
    let mut chosen = None;
    ui.horizontal(|ui| {
        ui.add_space(10.0);
        for (choice, label) in [(View::Known, "Known".to_string()), (View::Unknown, unknown)] {
            let button = egui::Button::selectable(view == choice && !searching, label);
            if ui
                .add_enabled(!searching, button)
                .on_disabled_hover_text("A search looks at known and unknown senders together")
                .clicked()
                && view != choice
            {
                chosen = Some(choice);
            }
        }
    });
    chosen
}

enum Picture {
    Image,
    Video(String),
    Poster,
}

type Decoded = (egui::ColorImage, Vec<String>);

type ThumbJob = (
    Vec<u8>,
    bool,
    std::sync::mpsc::Sender<Result<Decoded, String>>,
);

struct Thumbnailer {
    work: fn(&[u8], bool) -> Result<Decoded, String>,
    jobs: std::cell::OnceCell<std::sync::mpsc::Sender<ThumbJob>>,
}

impl Default for Thumbnailer {
    fn default() -> Thumbnailer {
        Thumbnailer {
            work: thumbnail,
            jobs: std::cell::OnceCell::new(),
        }
    }
}

impl Thumbnailer {
    fn decode(&self, bytes: Vec<u8>, scan: bool) -> Reply<Decoded> {
        let work = self.work;
        let jobs = self.jobs.get_or_init(|| {
            let (jobs, queue) = std::sync::mpsc::channel::<ThumbJob>();
            std::thread::spawn(move || {
                for (bytes, scan, reply) in queue {
                    let decoded = std::panic::catch_unwind(|| work(&bytes, scan))
                        .unwrap_or_else(|_| Err("The picture could not be read.".into()));
                    let _ = reply.send(decoded);
                }
            });
            jobs
        });
        let (reply, receiver) = std::sync::mpsc::channel();
        let _ = jobs.send((bytes, scan, reply));
        receiver
    }
}

fn thumbnail(bytes: &[u8], scan: bool) -> Result<Decoded, String> {
    let image = crate::qr::decode(bytes)?;
    let small = image.thumbnail(480, 480).to_rgba8();
    let size = [small.width() as usize, small.height() as usize];
    let pixels = egui::ColorImage::from_rgba_unmultiplied(size, small.as_raw());
    let links = if scan {
        crate::qr::links_in(&image)
    } else {
        Vec::new()
    };
    Ok((pixels, links))
}

fn allow_images(settings: &mut Settings, allow: &Allow) -> Result<(), zirbe_store::Broad> {
    match allow {
        Allow::Sender(entry) => settings.add_image_sender(entry),
        Allow::Site(entry) => settings.add_image_site(entry),
    }
}

fn judged_message<'a>(conversation: &'a Conversation, message: &'a Message) -> &'a Message {
    conversation
        .messages
        .iter()
        .find(|judged| bubbles::key_of(judged) == bubbles::key_of(message))
        .unwrap_or(message)
}

fn ask(ctx: &egui::Context, title: &str, text: &str, yes: &str) -> Option<bool> {
    let mut answer = None;
    egui::Window::new(title)
        .collapsible(false)
        .resizable(false)
        .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
        .show(ctx, |ui| {
            ui.label(text);
            ui.add_space(8.0);
            ui.horizontal(|ui| {
                if ui.button(yes).clicked() {
                    answer = Some(true);
                }
                if ui.button("Cancel").clicked() {
                    answer = Some(false);
                }
            });
        });
    if ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape)) {
        answer = Some(false);
    }
    answer
}

/// A page built on a thread of its own, or why it could not be.
fn built(build: impl FnOnce() -> String + Send + 'static) -> Reply<String> {
    let (sender, page) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let page = std::panic::catch_unwind(std::panic::AssertUnwindSafe(build))
            .map_err(|_| "it could not be read".to_string());
        let _ = sender.send(page);
    });
    page
}

pub(crate) fn arrived<T>(reply: &Reply<T>, ctx: &egui::Context) -> Option<Result<T, String>> {
    match reply.try_recv() {
        Ok(result) => Some(result),
        Err(TryRecvError::Empty) => {
            ctx.request_repaint_after(Duration::from_millis(150));
            None
        }
        Err(TryRecvError::Disconnected) => Some(Err("the mail engine stopped".into())),
    }
}

struct AudioLoad {
    attached: Attached,
    key: String,
    reply: Reply<Vec<u8>>,
}

#[derive(Clone)]
struct Attached {
    conversation: String,
    account: String,
    message: Message,
    index: usize,
    name: String,
}

enum Asking {
    Program {
        verdict: Verdict,
        attached: Attached,
    },
    Risky {
        verdict: Verdict,
        attached: Attached,
    },
}

struct LinkPanel {
    link: Link,
    sender: Option<(String, Vec<Warning>)>,
    warned: bool,
    refusal: Option<String>,
    focused: bool,
}

struct Judged {
    source: Arc<Vec<Conversation>>,
    junk_filter: Arc<JunkFilter>,
    written_to: Arc<HashSet<String>>,
    trust: Arc<Trust>,
    view: Arc<Vec<Conversation>>,
}

pub struct App {
    source: Source,
    judged: Option<Judged>,
    rejudge: bool,
    palette: Palette,
    clock: Clock,
    selected: Option<String>,
    drafts: HashMap<String, String>,
    sending: HashMap<String, Held>,
    outgoing: Vec<Held>,
    unsent: Vec<(Draft, String)>,
    notices: Vec<String>,
    fetching: Vec<Fetching>,
    reading: Option<Reading>,
    failures: HashMap<String, String>,
    pane: Pane,
    scope: Scope,
    settings: Settings,
    settings_open: bool,
    people: PeopleAndSites,
    people_open: bool,
    setup: Option<Setup>,
    picked: BTreeSet<String>,
    anchor: Option<String>,
    shown: Vec<String>,
    filter: Filter,
    view: View,
    reveal: bool,
    page: usize,
    confirm_delete: Option<Vec<Conversation>>,
    confirm_empty: Option<Emptying>,
    confirm_sweep: Option<(Person, Vec<Conversation>)>,
    notifier: Option<Notifier>,
    instance: Option<Instance>,
    query: String,
    matches: Option<(String, Weak<Vec<Conversation>>, BTreeSet<String>)>,
    server_search: Option<ServerSearch>,
    kept_search: Option<KeptSearch>,
    older: Option<Reply<usize>>,
    reading_beside: bool,
    find: Option<Find>,
    replying: HashMap<String, Replying>,
    retry: HashMap<String, Draft>,
    expanded: HashMap<String, String>,
    opening_draft: Option<String>,
    known: Option<(Weak<Vec<Conversation>>, Vec<Person>)>,
    contacts: Contacts,
    labels: HashMap<String, String>,
    aliases: HashMap<String, String>,
    reauth: HashMap<String, (String, Option<Reply>, Option<String>)>,
    confirm_block: Option<(String, Person)>,
    link_panel: Option<LinkPanel>,
    opener: Box<dyn FnMut(&str)>,
    file_opener: Box<dyn FnMut(String, Vec<u8>) -> Reply>,
    raised: bubbles::Raised,
    asking: Option<Asking>,
    asking_focused: bool,
    unsubscribing: Option<Unsubscribing>,
    thumbs: HashMap<String, bubbles::Thumb>,
    thumb_loads: Vec<(String, Picture, Reply<Vec<u8>>)>,
    thumb_decodes: Vec<(String, Reply<Decoded>)>,
    thumbnailer: Thumbnailer,
    audio: Audio,
    audio_load: Option<AudioLoad>,
    hearing: Option<Hearing>,
    unheard: (String, HashSet<String>),
    reacting: Option<Reacting>,
    reaction_sends: Vec<(String, Reply)>,
    auto_opened: Option<String>,
    web: Option<std::cell::RefCell<WebBubble>>,
    prefetched: HashSet<(String, String)>,
    adding_account: bool,
    sign_in: SignIn,
    marked: (String, HashSet<(String, u32)>),
    #[cfg(feature = "screenshot")]
    screenshot: Option<crate::screenshot::Screenshot>,
    #[cfg(feature = "screenshot")]
    screenshot_opening: Option<String>,
}

impl App {
    pub fn new(source: Source, palette: Palette, clock: Clock, instance: Option<Instance>) -> App {
        let (settings, notice) = match source {
            Source::Demo(_) => (crate::demo::settings(), None),
            Source::Live(_) => Settings::load(),
        };
        App {
            source,
            judged: None,
            rejudge: false,
            palette,
            clock,
            selected: None,
            drafts: HashMap::new(),
            sending: HashMap::new(),
            outgoing: Vec::new(),
            unsent: Vec::new(),
            notices: notice.into_iter().collect(),
            fetching: Vec::new(),
            reading: None,
            failures: HashMap::new(),
            pane: Pane::Conversation,
            scope: Scope::AllInboxes,
            setup: (!settings.setup_done).then(Setup::default),
            settings,
            settings_open: false,
            people: PeopleAndSites::default(),
            people_open: false,
            picked: BTreeSet::new(),
            anchor: None,
            shown: Vec::new(),
            filter: Filter::default(),
            view: View::default(),
            reveal: false,
            page: 1,
            confirm_delete: None,
            confirm_empty: None,
            confirm_sweep: None,
            notifier: None,
            instance,
            query: String::new(),
            matches: None,
            server_search: None,
            kept_search: None,
            older: None,
            reading_beside: false,
            find: None,
            replying: HashMap::new(),
            retry: HashMap::new(),
            expanded: HashMap::new(),
            opening_draft: None,
            known: None,
            contacts: Contacts::default(),
            labels: HashMap::new(),
            aliases: HashMap::new(),
            reauth: HashMap::new(),
            confirm_block: None,
            link_panel: None,
            opener: Box::new(|address| {
                let _ = open::that_detached(address);
            }),
            file_opener: Box::new(files::open),
            raised: bubbles::Raised::new(),
            asking: None,
            asking_focused: false,
            unsubscribing: None,
            thumbs: HashMap::new(),
            thumb_loads: Vec::new(),
            thumb_decodes: Vec::new(),
            thumbnailer: Thumbnailer::default(),
            audio: Audio::default(),
            audio_load: None,
            hearing: None,
            unheard: (String::new(), HashSet::new()),
            reacting: None,
            reaction_sends: Vec::new(),
            auto_opened: None,
            web: None,
            prefetched: HashSet::new(),
            adding_account: false,
            sign_in: SignIn::default(),
            marked: (String::new(), HashSet::new()),
            #[cfg(feature = "screenshot")]
            screenshot: crate::screenshot::Screenshot::from_environment(),
            #[cfg(feature = "screenshot")]
            screenshot_opening: None,
        }
    }

    #[cfg(feature = "screenshot")]
    pub fn open_for_screenshot(&mut self, opening: &str) {
        match opening {
            "new" => self.start_new(),
            "settings" => self.settings_open = true,
            "people" => self.people_open = true,
            opening if opening.starts_with("setup") => {
                let step = opening.trim_start_matches("setup").parse().unwrap_or(1);
                let mut setup = Setup::default();
                setup.review(self.suggestions());
                setup.turn_to(step);
                self.setup = Some(setup);
            }
            title => {
                self.selected = self
                    .conversations()
                    .iter()
                    .find(|conversation| conversation.title == title)
                    .map(|conversation| conversation.key.clone());
                if self.selected.is_none() {
                    self.screenshot_opening = Some(title.to_string());
                }
            }
        }
    }

    fn judged(&mut self) -> &Judged {
        let source = self.source.mail().conversations();
        let junk_filter = self.source.mail().junk_filter();
        let written_to = self.source.mail().written_to();
        let current = self.judged.as_ref().is_some_and(|judged| {
            Arc::ptr_eq(&judged.source, &source)
                && Arc::ptr_eq(&judged.junk_filter, &junk_filter)
                && Arc::ptr_eq(&judged.written_to, &written_to)
        });
        if self.rejudge || !current {
            let people = self
                .settings
                .known_addresses()
                .chain(
                    self.contacts
                        .people()
                        .iter()
                        .map(|person| crate::trust::key(&person.address)),
                )
                .collect();
            self.source.mail().set_people(people);
            let mut trust = Trust::new(&self.settings, self.contacts.people());
            let view = trust::judge(
                &source,
                &mut trust,
                &self.source.mail().accounts(),
                &junk_filter,
                &written_to,
            );
            self.judged = Some(Judged {
                source,
                junk_filter,
                written_to,
                trust: Arc::new(trust),
                view: Arc::new(view),
            });
            self.rejudge = false;
        }
        self.judged.as_ref().expect("judged above")
    }

    fn conversations(&mut self) -> Arc<Vec<Conversation>> {
        Arc::clone(&self.judged().view)
    }

    fn trust(&mut self) -> Arc<Trust> {
        Arc::clone(&self.judged().trust)
    }

    fn image_policy(&mut self, account: &str, message: &Message, pressed: Pressed) -> ImagePolicy {
        let trust = self.trust();
        let policy = trust::image_policy(
            &self.settings,
            message,
            &trust,
            account,
            pressed == Pressed::Show,
        );
        if pressed == Pressed::Hide {
            ImagePolicy {
                all: false,
                sites: Vec::new(),
                ..policy
            }
        } else {
            policy
        }
    }

    fn refresh_web(&mut self, conversation: &Conversation, ctx: &egui::Context) {
        let Some((account, message, pressed)) = self.web.as_ref().map(|web| {
            let web = web.borrow();
            (web.account.clone(), web.message.clone(), web.pressed)
        }) else {
            return;
        };
        let trust = self.trust();
        let marks = self.marks_for(conversation, &message, &trust);
        let images = self.image_policy(&account, judged_message(conversation, &message), pressed);
        if let Some(web) = &self.web {
            web.borrow_mut().refresh(images, marks, ctx);
        }
    }

    fn refresh_reading(&mut self, conversation: &Conversation, ctx: &egui::Context) {
        let Some((account, message, pressed)) = self.reading.as_ref().map(|reading| {
            (
                reading.account.clone(),
                reading.message.clone(),
                reading.pressed,
            )
        }) else {
            return;
        };
        let trust = self.trust();
        let marks = self.marks_for(conversation, &message, &trust);
        let images = self.image_policy(&account, judged_message(conversation, &message), pressed);
        if let Some(reading) = &mut self.reading {
            reading.shown.refresh(
                (&mut reading.images, images),
                (&mut reading.marks, marks),
                ctx,
            );
        }
    }

    fn act_on_sender(&mut self, act: Act) {
        match act {
            Act::Accept(address, name) => self.settings.accept_name(&address, &name),
            Act::Know(address) => {
                if self.settings.know(&address).is_err() {
                    return;
                }
            }
        }
        self.settings.save();
        self.rejudge = true;
    }

    fn leave_composer(&mut self) -> bool {
        let Pane::New(composer) = &mut self.pane else {
            return true;
        };
        if let Some(held) = composer.take_sending() {
            self.outgoing.push(held);
        } else if !composer.cancel() {
            return false;
        }
        self.pane = Pane::Conversation;
        true
    }

    fn start_new(&mut self) {
        if !self.leave_composer() {
            return;
        }
        let from = self
            .source
            .mail()
            .accounts()
            .first()
            .map(Account::key)
            .unwrap_or_default();
        self.pane = Pane::New(Box::new(Composer::new(from)));
    }

    fn account(&self, key: &str) -> Option<Account> {
        self.source
            .mail()
            .accounts()
            .into_iter()
            .find(|account| account.key() == key)
    }

    fn shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::N)) {
            self.start_new();
        }
        if ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::R)) {
            self.source.mail().refresh();
        }
        if ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND | Modifiers::SHIFT, Key::F)) {
            self.open_find();
        }
        if ctx.input_mut(|input| input.consume_key(Modifiers::COMMAND, Key::F)) {
            ctx.memory_mut(|memory| memory.request_focus(egui::Id::unique(SEARCH)));
        }
        if self.link_panel.is_some()
            && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.link_panel = None;
        }
        if self.asking.is_some()
            && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.asking = None;
        }
        if self.find.is_some()
            && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.find = None;
        }
        if matches!(self.pane, Pane::New(_))
            && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.leave_composer();
        }
        if self.reading.is_some()
            && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
        {
            self.reading = None;
        }
        if self.web.as_ref().is_some_and(|web| web.borrow().maximized)
            && ctx.input_mut(|input| input.consume_key(Modifiers::NONE, Key::Escape))
            && let Some(web) = &self.web
        {
            web.borrow_mut().maximized = false;
        }
    }

    fn poll_sending(&mut self, ctx: &egui::Context) {
        let mut finished = Vec::new();
        for (conversation, held) in &mut self.sending {
            if let Some(result) = held.poll(self.source.mail(), ctx) {
                finished.push((conversation.clone(), result));
            }
        }
        let mut waiting = Vec::new();
        for mut held in std::mem::take(&mut self.outgoing) {
            match held.poll(self.source.mail(), ctx) {
                None => waiting.push(held),
                Some(Ok(())) => {}
                Some(Err(error)) => self.unsent.push((held.draft, error)),
            }
        }
        self.outgoing = waiting;
        for (conversation, result) in finished {
            let Some(held) = self.sending.remove(&conversation) else {
                continue;
            };
            match result {
                Ok(()) => {
                    self.drafts.remove(&conversation);
                    self.replying.remove(&conversation);
                }
                Err(error) => {
                    self.failures
                        .insert(conversation.clone(), format!("Not sent. {error}"));
                    self.retry.insert(conversation, held.draft);
                }
            }
        }
    }

    fn poll_thumbs(&mut self, ctx: &egui::Context) {
        let mut waiting = Vec::new();
        for (key, picture, reply) in std::mem::take(&mut self.thumb_loads) {
            match (arrived(&reply, ctx), picture) {
                (None, picture) => waiting.push((key, picture, reply)),
                (Some(Ok(bytes)), Picture::Video(name)) => {
                    waiting.push((key, Picture::Poster, media::poster(&name, bytes)));
                }
                (Some(Ok(bytes)), picture) => {
                    let scan = matches!(picture, Picture::Image);
                    self.thumb_decodes
                        .push((key, self.thumbnailer.decode(bytes, scan)));
                }
                (Some(Err(_)), _) => {
                    self.thumbs.insert(key, bubbles::Thumb::Failed);
                }
            }
        }
        self.thumb_loads = waiting;
        let mut decoding = Vec::new();
        for (key, reply) in std::mem::take(&mut self.thumb_decodes) {
            match arrived(&reply, ctx) {
                None => decoding.push((key, reply)),
                Some(result) => {
                    let thumb = result.map_or(bubbles::Thumb::Failed, |(pixels, links)| {
                        bubbles::Thumb::Ready {
                            texture: ctx.load_texture(&key, pixels, egui::TextureOptions::LINEAR),
                            links,
                        }
                    });
                    self.thumbs.insert(key, thumb);
                }
            }
        }
        self.thumb_decodes = decoding;
    }

    fn poll_audio(&mut self, ctx: &egui::Context) {
        if let Some(load) = self.audio_load.take() {
            match arrived(&load.reply, ctx) {
                None => self.audio_load = Some(load),
                Some(Ok(bytes)) => {
                    let bytes = Arc::new(bytes);
                    if self
                        .audio
                        .play(&load.key, &load.attached.name, bytes.clone())
                        .is_err()
                    {
                        self.audio.stop();
                        let bytes = Arc::unwrap_or_clone(bytes);
                        if let Some(work) =
                            self.open_downloaded(&load.attached, Group::Ordinary, bytes)
                        {
                            self.fetching.push(Fetching {
                                conversation: load.attached.conversation,
                                work,
                            });
                        }
                    }
                }
                Some(Err(error)) => {
                    self.audio.stop();
                    self.failures.insert(
                        load.attached.conversation,
                        format!("{} did not play: {error}", shown_name(&load.attached.name)),
                    );
                }
            }
        }
        if self.audio.is_busy() {
            ctx.request_repaint_after(Duration::from_millis(100));
        }
    }

    fn listen(&mut self, conversation: &Conversation, me: &Account) {
        if self.unheard.0 != conversation.key {
            self.unheard = (conversation.key.clone(), HashSet::new());
        }
        if self.hearing.is_some() {
            return;
        }
        let Some((message, index)) = conversation.messages.iter().find_map(|message| {
            let waiting = message.text.trim().is_empty()
                && message.transcript.is_none()
                && message.message_id.is_some()
                && !message
                    .from
                    .as_ref()
                    .is_some_and(|from| me.owns(&from.address))
                && !self.unheard.1.contains(&bubbles::key_of(message));
            let index = message
                .attachments
                .iter()
                .position(|name| media::is_audio(name) || media::is_video(name));
            index.filter(|_| waiting).map(|index| (message, index))
        }) else {
            return;
        };
        let key = bubbles::key_of(message);
        if transcribe::setup().is_none() {
            self.unheard.1.insert(key);
            return;
        }
        self.hearing = Some(Hearing {
            account: conversation.account.clone(),
            key,
            message: message.clone(),
            words: transcribe::hints(&conversation.members),
            stage: Heard::Fetching {
                name: message.attachments[index].clone(),
                reply: self
                    .source
                    .mail()
                    .attachment(&conversation.account, message, index),
            },
        });
    }

    fn poll_hearing(&mut self, ctx: &egui::Context) {
        let Some(mut hearing) = self.hearing.take() else {
            return;
        };
        let heard = match hearing.stage {
            Heard::Fetching { name, reply } => match arrived(&reply, ctx) {
                None => {
                    hearing.stage = Heard::Fetching { name, reply };
                    self.hearing = Some(hearing);
                    return;
                }
                Some(Ok(bytes)) => {
                    let words = hearing.words.clone();
                    hearing.stage = Heard::Transcribing(transcribe::received(name, bytes, words));
                    self.hearing = Some(hearing);
                    return;
                }
                Some(Err(error)) => Err(error),
            },
            Heard::Transcribing(receiver) => match receiver.try_recv() {
                Ok(result) => result,
                Err(TryRecvError::Empty) => {
                    ctx.request_repaint_after(Duration::from_millis(250));
                    hearing.stage = Heard::Transcribing(receiver);
                    self.hearing = Some(hearing);
                    return;
                }
                Err(TryRecvError::Disconnected) => Err("transcription stopped".into()),
            },
        };
        match heard {
            Ok(text) => self
                .source
                .mail()
                .transcribed(&hearing.account, &hearing.message, text),
            Err(_) => {
                self.unheard.1.insert(hearing.key);
            }
        }
    }

    fn flush_reaction(&mut self) {
        let Some(reacting) = self.reacting.take() else {
            return;
        };
        let conversations = self.conversations();
        let (Some(conversation), Some(account)) = (
            conversations
                .iter()
                .find(|c| c.key == reacting.conversation),
            self.account(&reacting.account),
        ) else {
            return;
        };
        let draft = zirbe_store::reaction(conversation, &account, &reacting.target, reacting.emoji);
        self.reaction_sends
            .push((reacting.conversation, self.source.mail().send(draft)));
    }

    fn poll_reactions(&mut self, ctx: &egui::Context) {
        if let Some(reacting) = &self.reacting {
            let left = UNDO.saturating_sub(reacting.at.elapsed());
            if left.is_zero() {
                self.flush_reaction();
            } else {
                ctx.request_repaint_after(left.min(Duration::from_millis(250)));
            }
        }
        let mut waiting = Vec::new();
        for (key, reply) in std::mem::take(&mut self.reaction_sends) {
            match arrived(&reply, ctx) {
                None => waiting.push((key, reply)),
                Some(Ok(())) => {}
                Some(Err(error)) => {
                    self.failures
                        .insert(key, format!("The reaction was not sent: {error}"));
                }
            }
        }
        self.reaction_sends = waiting;
    }

    fn poll_fetching(&mut self, ctx: &egui::Context) {
        for fetching in std::mem::take(&mut self.fetching) {
            self.poll_fetch(fetching, ctx);
        }
    }

    fn poll_fetch(&mut self, Fetching { conversation, work }: Fetching, ctx: &egui::Context) {
        let failed = |error: String| work.failed(&error);
        let mut original = None;
        let next = match &work {
            Work::Original { reply, .. } => arrived(reply, ctx).map(|result| {
                result.map(|found| {
                    original = Some(found);
                    None
                })
            }),
            Work::Open {
                attached,
                agreed,
                reply,
            } => arrived(reply, ctx)
                .map(|result| result.map(|bytes| self.open_downloaded(attached, *agreed, bytes))),
            Work::Save {
                attached,
                agreed,
                reply,
            } => arrived(reply, ctx)
                .map(|result| result.map(|bytes| self.save_downloaded(attached, *agreed, bytes))),
            Work::Saving { reply, .. } | Work::Opening { reply, .. } => {
                arrived(reply, ctx).map(|result| result.map(|()| None))
            }
        };
        let error = match next {
            None => {
                self.fetching.push(Fetching { conversation, work });
                return;
            }
            Some(Ok(Some(work))) => {
                self.fetching.push(Fetching { conversation, work });
                return;
            }
            Some(Ok(None)) => None,
            Some(Err(error)) => Some(failed(error)),
        };
        if matches!(&work, Work::Original { purpose, .. } if matches!(**purpose, Purpose::Draft { .. }))
        {
            self.opening_draft = None;
        }
        if let Some(error) = error {
            self.failures.insert(conversation, error);
            return;
        }
        if let (Work::Original { purpose, .. }, Some(original)) = (work, original) {
            match *purpose {
                Purpose::Forward { account, message } => {
                    if self.leave_composer() {
                        self.reading = None;
                        self.pane =
                            Pane::New(Box::new(Composer::forward(account, &message, original)));
                    }
                }
                Purpose::Quoted { key } => {
                    self.expanded.insert(key, original.text);
                }
                Purpose::Draft { account, message } => {
                    let place = (message.mailbox.clone(), message.uid);
                    if self.leave_composer() {
                        self.pane = Pane::New(Box::new(Composer::draft(
                            account, &message, original, place,
                        )));
                    }
                }
            }
        }
    }

    fn sidebar(&mut self, ui: &mut Ui, conversations: &[Conversation]) {
        let palette = self.palette;
        egui::Panel::left("conversations")
            .resizable(true)
            .default_size(340.0)
            .size_range(260.0..=520.0)
            .frame(
                Frame::new()
                    .fill(palette.sidebar)
                    .inner_margin(Margin::symmetric(0, 6)),
            )
            .show(ui, |ui| {
                let mut action = None;
                ui.horizontal(|ui| {
                    ui.add_space(10.0);
                    if let Some(scope) = self.switcher(ui)
                        && scope != self.scope
                    {
                        self.source.mail().open(&scope);
                        if self.selected.as_ref().is_some_and(|key| {
                            !conversations.iter().any(|conversation| {
                                &conversation.key == key && scope.holds(conversation)
                            })
                        }) {
                            self.selected = None;
                        }
                        self.scope = scope;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        ui.add_space(10.0);
                        if ui.button("⚙").on_hover_text("Settings").clicked() {
                            self.settings_open = true;
                        }
                        if ui
                            .button("✏")
                            .on_hover_text("New conversation (Ctrl+N)")
                            .clicked()
                        {
                            self.start_new();
                        }
                        ui.menu_button("⋯", |ui| {
                            let select_all =
                                egui::Button::new("Select All").shortcut_text("Ctrl+A");
                            if ui.add(select_all).clicked() {
                                action = Some(ListAction::SelectAll);
                                ui.close();
                            }
                            if ui.button("Mark All as Read").clicked() {
                                action = Some(ListAction::MarkAllRead);
                                ui.close();
                            }
                        })
                        .response
                        .on_hover_text("List actions");
                    });
                });
                ui.add_space(6.0);
                self.search_field(ui);
                ui.add_space(4.0);
                let searching = self.matches.is_some();
                let in_scope: Vec<&Conversation> = conversations
                    .iter()
                    .filter(|conversation| self.scope.holds(conversation))
                    .filter(|conversation| {
                        self.matches
                            .as_ref()
                            .is_none_or(|(_, _, keys)| keys.contains(&conversation.key))
                    })
                    .collect();
                let unknown: Vec<&Conversation> = in_scope
                    .iter()
                    .filter(|conversation| !conversation.known && self.filter.admits(conversation))
                    .copied()
                    .collect();
                if !self.settings.show_all_senders {
                    let unread: usize =
                        unknown.iter().map(|conversation| conversation.unread).sum();
                    if let Some(view) = view_choice(ui, self.view, unread, searching) {
                        self.show_view(view, conversations);
                    }
                    ui.add_space(4.0);
                }
                if let Some(emptying) = self.emptiable()
                    && conversations.iter().any(|c| self.scope.holds(c))
                {
                    ui.horizontal(|ui| {
                        ui.add_space(10.0);
                        if ui
                            .small_button(format!("Empty {}…", emptying.label))
                            .clicked()
                        {
                            self.confirm_empty = Some(emptying);
                        }
                    });
                    ui.add_space(4.0);
                }
                egui::Panel::bottom("status")
                    .frame(
                        Frame::new()
                            .fill(palette.sidebar)
                            .inner_margin(Margin::symmetric(14, 6)),
                    )
                    .show(ui, |ui| self.status(ui));
                let shown: Vec<&Conversation> = in_scope
                    .into_iter()
                    .filter(|conversation| {
                        (self.filter.admits(conversation)
                            && filter::shows(conversation, self.view, &self.settings, searching))
                            || self.selected.as_ref() == Some(&conversation.key)
                            || self.picked.contains(&conversation.key)
                    })
                    .collect();
                self.shown = shown.iter().map(|c| c.key.clone()).collect();
                self.prefetch(&shown);
                match action {
                    Some(ListAction::SelectAll) => self.select_all(),
                    Some(ListAction::MarkAllRead) => {
                        let unread = shown
                            .iter()
                            .filter(|c| c.unread > 0)
                            .map(|c| (*c).clone())
                            .collect();
                        self.apply(unread, Change::Read(true));
                    }
                    None => {}
                }
                if shown.is_empty() {
                    ui.add_space(24.0);
                    ui.vertical_centered(|ui| {
                        let text = if self.kept_search.as_ref().is_some_and(|search| !search.done) {
                            "Searching older mail…".into()
                        } else if self.matches.is_some() {
                            "No matches here".into()
                        } else if !self.source.mail().loaded(&self.scope) {
                            format!("Loading {}…", self.scope_label())
                        } else {
                            self.filter.empty_text(
                                self.view == View::Known && !self.settings.show_all_senders,
                                !unknown.is_empty(),
                            )
                        };
                        ui.label(RichText::new(text).size(13.0).color(palette.secondary));
                    });
                }
                let mut pending = None;
                let mut favorite = None;
                let mut sender_action = None;
                let trust = self.trust();
                let accounts = self.source.mail().accounts();
                let colours: HashMap<String, egui::Color32> = accounts
                    .iter()
                    .map(|account| (account.key(), palette::account(account.colour)))
                    .collect();
                let several = accounts.len() > 1;
                let older = !searching && self.source.mail().has_older(&self.scope);
                ScrollArea::vertical().auto_shrink(false).show_rows(
                    ui,
                    list::height(self.settings.preview),
                    shown.len() + usize::from(older),
                    |ui, range| {
                        let ends = range.end > shown.len();
                        let range = range.start.min(shown.len())..range.end.min(shown.len());
                        let row = list::height(self.settings.preview) + ui.spacing().item_spacing.y;
                        self.page = list::page(ui.clip_rect().height(), row);
                        if std::mem::take(&mut self.reveal)
                            && let Some(at) = self
                                .selected
                                .as_ref()
                                .and_then(|key| shown.iter().position(|c| &c.key == key))
                        {
                            let top = ui.cursor().top() + (at as f32 - range.start as f32) * row;
                            let rect = Rect::from_min_size(
                                pos2(ui.cursor().left(), top),
                                egui::vec2(1.0, row),
                            );
                            ui.scroll_to_rect(rect, None);
                        }
                        let today = dates::today();
                        for conversation in &shown[range] {
                            let key = &conversation.key;
                            let selected = matches!(self.pane, Pane::Conversation)
                                && (self.selected.as_ref() == Some(key)
                                    || self.picked.contains(key));
                            let look = list::Look {
                                lines: self.settings.preview,
                                account: accounts
                                    .iter()
                                    .find(|account| account.key() == conversation.account),
                                dot: several
                                    .then(|| colours.get(&conversation.account).copied())
                                    .flatten(),
                                faces: self.contacts.faces(),
                            };
                            let response = list::row(
                                ui,
                                conversation,
                                selected,
                                today,
                                self.clock,
                                &palette,
                                &look,
                            );
                            if response.clicked() {
                                let modifiers = ui.input(|input| input.modifiers);
                                self.pick(key, modifiers);
                            }
                            response.context_menu(|ui| {
                                let targets: Vec<Conversation> =
                                    if self.picked.len() > 1 && self.picked.contains(key) {
                                        shown
                                            .iter()
                                            .filter(|c| self.picked.contains(&c.key))
                                            .map(|c| (*c).clone())
                                            .collect()
                                    } else {
                                        vec![(*conversation).clone()]
                                    };
                                if let [conversation] = targets.as_slice() {
                                    if let Some(change) = alert_menu(ui, conversation.alert) {
                                        pending = Some((targets.clone(), change));
                                    }
                                    if let Some(address) =
                                        self.favorites_menu(ui, conversation, &trust)
                                    {
                                        favorite = Some(address);
                                    }
                                    ui.separator();
                                    if !conversation.known
                                        && let Some(action) =
                                            self.stranger_menu(ui, conversation, &trust)
                                    {
                                        sender_action = Some(action);
                                    }
                                }
                                if let Some(change) = self.actions_menu(ui, &targets) {
                                    pending = Some((targets, change));
                                }
                            });
                        }
                        if ends {
                            self.older_row(ui);
                        }
                    },
                );
                if let Some((targets, change)) = pending {
                    self.apply(targets, change);
                }
                if let Some(address) = favorite {
                    self.toggle_favorite(&address);
                }
                match sender_action {
                    Some(SenderAction::Know(entry)) => self.act_on_sender(Act::Know(entry)),
                    Some(SenderAction::Block(account, sender)) => {
                        self.confirm_block = Some((account, sender));
                    }
                    None => {}
                }
            });
    }

    fn show_view(&mut self, view: View, conversations: &[Conversation]) {
        let hidden = |key: &String| {
            conversations
                .iter()
                .any(|conversation| &conversation.key == key && View::of(conversation) != view)
        };
        if self.selected.as_ref().is_some_and(hidden) {
            self.selected = None;
            self.picked.clear();
        }
        self.picked.retain(|key| !hidden(key));
        self.view = view;
    }

    fn stranger_menu(
        &self,
        ui: &mut Ui,
        conversation: &Conversation,
        trust: &Trust,
    ) -> Option<SenderAction> {
        let account = self.account(&conversation.account);
        let sender = stranger(conversation, account.as_ref())?;
        let mut chosen = None;
        for entry in offers(sender) {
            let refusal = known_refusal(trust, &entry);
            let button =
                egui::Button::new(format!("Add {} to Known senders", shown_address(&entry)));
            if ui
                .add_enabled(refusal.is_none(), button)
                .on_disabled_hover_text(refusal.unwrap_or_default())
                .clicked()
            {
                chosen = Some(SenderAction::Know(entry));
                ui.close();
            }
        }
        if ui.button(format!("Block {}…", sender.display())).clicked() {
            chosen = Some(SenderAction::Block(
                conversation.account.clone(),
                sender.clone(),
            ));
            ui.close();
        }
        ui.separator();
        chosen
    }

    fn news(&mut self, ctx: &egui::Context) {
        let arrivals = self.source.mail().arrivals();
        let conversations = self.conversations();
        let trust = self.trust();
        let arrivals: Vec<Arrival> = arrivals
            .into_iter()
            .filter(|arrival| {
                !likely_junk(&conversations, arrival)
                    && self.settings.notifies(
                        &arrival.kinds,
                        arrival.address.as_deref(),
                        alert_for(&conversations, arrival),
                        arrival
                            .address
                            .as_deref()
                            .is_some_and(|address| trust.knows(address)),
                    )
            })
            .collect();
        let arrivals: Vec<Arrival> = arrivals
            .into_iter()
            .map(|arrival| Arrival {
                sender: trust::sender_of(&arrival, &trust),
                ..arrival
            })
            .collect();
        let notifier = self.notifier.get_or_insert_with(|| Notifier::new(ctx));
        let focused = ctx.input(|input| input.viewport().focused.unwrap_or(false));
        if self.settings.notify && !focused && !arrivals.is_empty() {
            notifier.post(&arrivals);
        }
        let badge = if self.settings.notify {
            badged(
                &self.source.mail().accounts(),
                &conversations,
                &self.settings,
                &trust,
            )
        } else {
            0
        };
        notifier.badge(badge);
        let Some(target) = notifier.clicked() else {
            return;
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        if !self.leave_composer() {
            return;
        }
        let found = target.and_then(|id| {
            conversations.iter().find(|conversation| {
                conversation
                    .copies
                    .iter()
                    .any(|copy| copy.message_id.as_ref() == Some(&id))
            })
        });
        if let Some(conversation) = found {
            if !self.scope.holds(conversation) {
                self.scope = Scope::AllInboxes;
                self.source.mail().open(&self.scope);
            }
            self.view = View::of(conversation);
            self.selected = Some(conversation.key.clone());
            self.picked.clear();
        }
    }

    fn raise(&mut self, ctx: &egui::Context) {
        let Some(token) = self.instance.as_ref().and_then(Instance::raised) else {
            return;
        };
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
        #[cfg(target_os = "linux")]
        if let Some(token) = token {
            crate::activation::activate(&token);
        }
        #[cfg(not(target_os = "linux"))]
        let _ = token;
    }

    fn search_field(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        ui.horizontal(|ui| {
            ui.add_space(10.0);
            let field = ui.add(
                TextEdit::singleline(&mut self.query)
                    .id(egui::Id::unique(SEARCH))
                    .hint_text("Search (Ctrl+F)")
                    .desired_width(ui.available_width() - 40.0),
            );
            if field.lost_focus() && ui.input(|input| input.key_pressed(Key::Escape)) {
                self.query.clear();
            }
            if !self.query.is_empty() && ui.small_button("✕").on_hover_text("Clear").clicked() {
                self.query.clear();
            }
        });
        if Query::new(&self.query).is_empty() {
            return;
        }
        let place = match &self.scope {
            Scope::AllInboxes => "Inboxes".to_string(),
            Scope::Mailbox { .. } => self.scope_label(),
        };
        let query = self.query.trim().to_string();
        let state = match self
            .server_search
            .as_ref()
            .filter(|search| search.query == query)
        {
            Some(ServerSearch { reply: Some(_), .. }) => Some(None),
            Some(ServerSearch {
                result: Some(result),
                ..
            }) => Some(Some(match result {
                Ok(0) => "Nothing more on the server".to_string(),
                Ok(count) => format!("Found {count} more on the server"),
                Err(error) => format!("Server search failed: {error}"),
            })),
            _ => None,
        };
        let mut start = false;
        ui.horizontal(|ui| {
            ui.add_space(14.0);
            match &state {
                Some(None) => {
                    ui.spinner();
                    ui.label(
                        RichText::new("Searching the server…")
                            .size(12.0)
                            .color(palette.secondary),
                    );
                }
                Some(Some(text)) => {
                    ui.label(RichText::new(text).size(12.0).color(palette.secondary));
                }
                None => {
                    let link = egui::Button::new(
                        RichText::new(format!("Search {place} on Server"))
                            .size(12.0)
                            .color(palette.accent),
                    )
                    .frame(false);
                    start = ui
                        .add(link)
                        .on_hover_text("Ask the mail server for older messages that match")
                        .clicked();
                }
            }
        });
        if start {
            self.server_search = Some(ServerSearch {
                reply: Some(self.source.mail().search_server(&self.scope, &query)),
                query,
                result: None,
            });
        }
        if let Some(search) = &mut self.server_search
            && let Some(reply) = &search.reply
            && let Some(result) = arrived(reply, ui.ctx())
        {
            search.result = Some(result);
            search.reply = None;
        }
    }

    fn search_kept(&mut self, ctx: &egui::Context) {
        let query = self.query.trim();
        if Query::new(query).is_empty() {
            self.kept_search = None;
            return;
        }
        if self
            .kept_search
            .as_ref()
            .is_none_or(|search| search.query != query || search.scope != self.scope)
        {
            self.kept_search = Some(KeptSearch {
                query: query.to_string(),
                scope: self.scope.clone(),
                typed: std::time::Instant::now(),
                reply: None,
                done: false,
            });
        }
        let Some(search) = &mut self.kept_search else {
            return;
        };
        if let Some(reply) = &search.reply {
            search.done = search.done || arrived(reply, ctx).is_some();
        } else {
            match TYPING_PAUSE.checked_sub(search.typed.elapsed()) {
                Some(left) if !left.is_zero() => ctx.request_repaint_after(left),
                _ => {
                    search.reply = Some(
                        self.source
                            .mail()
                            .recall(&search.scope, Recall::Matching(search.query.clone())),
                    );
                }
            }
        }
    }

    fn older_row(&mut self, ui: &mut Ui) {
        if let Some(reply) = &self.older {
            if arrived(reply, ui.ctx()).is_none() {
                ui.vertical_centered(|ui| ui.spinner());
                return;
            }
            self.older = None;
        }
        ui.vertical_centered(|ui| {
            let button = egui::Button::new(
                RichText::new("Show Older Mail")
                    .size(12.0)
                    .color(self.palette.accent),
            )
            .frame(false);
            if ui
                .add(button)
                .on_hover_text("Add the next older messages kept on this computer")
                .clicked()
            {
                self.older = Some(self.source.mail().recall(&self.scope, Recall::Older));
            }
        });
    }

    fn update_matches(&mut self, conversations: &Arc<Vec<Conversation>>) {
        let query = Query::new(&self.query);
        if query.is_empty() {
            self.matches = None;
            return;
        }
        if self.matches.as_ref().is_some_and(|(text, from, _)| {
            *text == self.query && ptr::eq(from.as_ptr(), Arc::as_ptr(conversations))
        }) {
            return;
        }
        let keys = conversations
            .iter()
            .filter(|conversation| query.matches(conversation))
            .map(|conversation| conversation.key.clone())
            .collect();
        self.matches = Some((self.query.clone(), Arc::downgrade(conversations), keys));
    }

    fn open_find(&mut self) {
        if let (Pane::Conversation, Some(key)) = (&self.pane, &self.selected)
            && self.picked.len() < 2
        {
            let read = self.reading_text();
            if !self.reading_beside {
                self.reading = None;
            }
            if let Some(web) = &self.web {
                let mut web = web.borrow_mut();
                web.maximized = false;
                web.scrolled = true;
            }
            self.find = Some(Find {
                conversation: key.clone(),
                query: String::new(),
                current: 0,
                scroll: false,
                focus: true,
                read,
            });
        }
    }

    fn reading_text(&self) -> Option<(String, String)> {
        self.reading
            .as_ref()
            .filter(|reading| reading.attachment.is_none())
            .map(|reading| {
                (
                    bubbles::key_of(&reading.message),
                    reading.shown.text().to_string(),
                )
            })
    }

    /// The text of the messages drawn as pages, by the message's key.
    fn page_texts(&self) -> Vec<(String, String)> {
        let web = self.web.as_ref().map(|web| {
            let web = web.borrow();
            (bubbles::key_of(&web.message), web.page_text().to_string())
        });
        let read = self.find.as_ref().and_then(|find| find.read.clone());
        web.into_iter()
            .chain(self.reading_text().or(read))
            .filter(|(_, text)| !text.is_empty())
            .collect()
    }

    fn find_in_pages(&mut self, conversation: &Conversation, found: &[usize]) {
        let (query, current, again) = match &self.find {
            Some(find) => (find.query.as_str(), find.current_of(found), find.scroll),
            None => ("", None, false),
        };
        let find = |shown: &mut Shown, message: &Message| {
            let key = bubbles::key_of(message);
            let index = found
                .iter()
                .copied()
                .find(|index| bubbles::key_of(&conversation.messages[*index]) == key);
            let query = if index.is_some() { query } else { "" };
            shown.find(query, index.is_some() && index == current, again);
        };
        if let Some(web) = &self.web {
            let web = &mut *web.borrow_mut();
            find(&mut web.shown, &web.message);
        }
        if let Some(reading) = self
            .reading
            .as_mut()
            .filter(|reading| reading.attachment.is_none())
        {
            find(&mut reading.shown, &reading.message);
        }
    }

    fn find_bar(&mut self, ui: &mut Ui, conversation: &Conversation) -> Vec<usize> {
        let palette = self.palette;
        let pages = self.page_texts();
        let Some(find) = &mut self.find else {
            return Vec::new();
        };
        let mut found = messages_found(conversation, &find.query, &pages);
        find.scroll = false;
        let mut close = false;
        egui::Panel::top("find")
            .frame(
                Frame::new()
                    .fill(palette.canvas)
                    .inner_margin(Margin::symmetric(16, 6)),
            )
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    let field = ui.add(
                        TextEdit::singleline(&mut find.query)
                            .hint_text("Find in conversation")
                            .desired_width(260.0),
                    );
                    if find.focus {
                        field.request_focus();
                        find.focus = false;
                    }
                    if field.changed() {
                        found = messages_found(conversation, &find.query, &pages);
                        find.current = found.len().saturating_sub(1);
                        find.scroll = true;
                    }
                    let count = found.len();
                    let step = |find: &mut Find, forward: bool| {
                        if count > 0 {
                            find.current = if forward {
                                (find.current + 1) % count
                            } else {
                                (find.current + count - 1) % count
                            };
                            find.scroll = true;
                        }
                    };
                    if field.lost_focus() && ui.input(|input| input.key_pressed(Key::Enter)) {
                        step(find, false);
                        field.request_focus();
                    }
                    let place = if count == 0 {
                        if find.query.trim().is_empty() {
                            String::new()
                        } else {
                            "No matches".into()
                        }
                    } else {
                        format!("{} of {count}", count - find.current.min(count - 1))
                    };
                    ui.label(RichText::new(place).size(12.0).color(palette.secondary));
                    if ui
                        .small_button("↑")
                        .on_hover_text("Earlier match")
                        .clicked()
                    {
                        step(find, false);
                    }
                    if ui.small_button("↓").on_hover_text("Later match").clicked() {
                        step(find, true);
                    }
                    if ui.small_button("✕").on_hover_text("Close (Esc)").clicked() {
                        close = true;
                    }
                });
            });
        if close {
            self.find = None;
        }
        found
    }

    fn pick(&mut self, key: &str, modifiers: Modifiers) {
        if !self.leave_composer() {
            return;
        }
        if modifiers.command {
            if self.picked.is_empty()
                && let Some(selected) = &self.selected
            {
                self.picked.insert(selected.clone());
            }
            if !self.picked.remove(key) {
                self.picked.insert(key.to_string());
            }
            self.anchor = Some(key.to_string());
        } else if modifiers.shift
            && let Some(anchor) = self.anchor.clone().or_else(|| self.selected.clone())
            && let (Some(from), Some(to)) = (
                self.shown.iter().position(|k| *k == anchor),
                self.shown.iter().position(|k| k == key),
            )
        {
            self.picked = self.shown[from.min(to)..=from.max(to)]
                .iter()
                .cloned()
                .collect();
        } else {
            self.picked.clear();
            self.anchor = Some(key.to_string());
        }
        self.selected = Some(key.to_string());
    }

    fn select_all(&mut self) {
        if !self.leave_composer() {
            return;
        }
        match self.shown.as_slice() {
            [] => {}
            [only] => self.pick(&only.clone(), Modifiers::NONE),
            all => {
                self.picked = all.iter().cloned().collect();
                if self
                    .selected
                    .as_ref()
                    .is_none_or(|key| !self.picked.contains(key))
                {
                    self.selected = all.first().cloned();
                }
            }
        }
    }

    fn step(&mut self, by: isize, modifiers: Modifiers) {
        let at = self
            .selected
            .as_ref()
            .and_then(|key| self.shown.iter().position(|k| k == key));
        if let Some(next) = list::step(at, by, self.shown.len()) {
            let key = self.shown[next].clone();
            self.pick(&key, modifiers);
            self.reveal = true;
        }
    }

    fn emptiable(&self) -> Option<Emptying> {
        let Scope::Mailbox { account, name } = &self.scope else {
            return None;
        };
        self.folders(&self.account(account)?)
            .into_iter()
            .find(|folder| {
                &folder.name == name && matches!(folder.role, Some(Role::Trash | Role::Junk))
            })
            .map(|folder| Emptying {
                account: account.clone(),
                name: name.clone(),
                label: folder.label,
            })
    }

    fn in_trash(&self) -> bool {
        self.in_role(Role::Trash)
    }

    fn offers_not_junk(&self, conversations: &[Conversation]) -> bool {
        !conversations.is_empty()
            && (self.in_role(Role::Junk)
                || conversations
                    .iter()
                    .all(|conversation| conversation.likely_junk))
    }

    fn in_role(&self, role: Role) -> bool {
        let Scope::Mailbox { account, name } = &self.scope else {
            return false;
        };
        self.account(account).is_some_and(|account| {
            self.folders(&account)
                .iter()
                .any(|folder| &folder.name == name && folder.role == Some(role))
        })
    }

    fn favorites_menu(
        &self,
        ui: &mut Ui,
        conversation: &Conversation,
        trust: &Trust,
    ) -> Option<String> {
        let account = self.account(&conversation.account);
        let people: Vec<&Person> = conversation
            .members
            .iter()
            .filter(|person| {
                account
                    .as_ref()
                    .is_none_or(|own| !own.owns(&person.address))
            })
            .collect();
        let mut toggled = None;
        ui.add_enabled_ui(!people.is_empty(), |ui| {
            ui.menu_button("Favorites", |ui| {
                for person in people {
                    let address = person.address.trim().to_lowercase();
                    let mut favored = self.settings.is_favorite(&address);
                    let refusal = favorite_refusal(&self.settings, trust, &address);
                    let label = match &person.name {
                        Some(name) => format!("{name} ({})", shown_address(&address)),
                        None => shown_address(&address),
                    };
                    let response = ui
                        .add_enabled(refusal.is_none(), egui::Checkbox::new(&mut favored, label))
                        .on_disabled_hover_text(refusal.unwrap_or_default());
                    if response.clicked() {
                        toggled = Some(address);
                    }
                }
            });
        });
        toggled
    }

    fn toggle_favorite(&mut self, address: &str) {
        if self.settings.is_favorite(address) {
            self.settings.unfavor(address);
        } else if self.settings.favor(address).is_err() {
            return;
        }
        self.settings.save();
        self.rejudge = true;
    }

    fn actions_menu(&self, ui: &mut Ui, targets: &[Conversation]) -> Option<Change> {
        let mut chosen = None;
        let unread = targets.iter().any(|c| c.unread > 0);
        let flagged = targets.iter().all(|c| c.flagged);
        let pinned = targets.iter().all(|c| c.pinned);
        let accounts: BTreeSet<&str> = targets.iter().map(|c| c.account.as_str()).collect();
        let account = (accounts.len() == 1)
            .then(|| accounts.first().and_then(|key| self.account(key)))
            .flatten();
        let items = [
            (
                if unread {
                    "Mark as Read"
                } else {
                    "Mark as Unread"
                },
                Change::Read(unread),
            ),
            (
                if flagged { "Unflag" } else { "Flag" },
                Change::Flag(!flagged),
            ),
            (if pinned { "Unpin" } else { "Pin" }, Change::Pin(!pinned)),
        ];
        for (label, change) in items {
            if ui.button(label).clicked() {
                chosen = Some(change);
                ui.close();
            }
        }
        ui.separator();
        if ui.button("Archive").clicked() {
            chosen = Some(Change::Archive);
            ui.close();
        }
        ui.add_enabled_ui(account.is_some(), |ui| {
            ui.menu_button("Move to", |ui| {
                for folder in account.iter().flat_map(|account| self.folders(account)) {
                    let here =
                        matches!(&self.scope, Scope::Mailbox { name, .. } if *name == folder.name);
                    let label = format!("{}{}", "    ".repeat(folder.depth), folder.label);
                    if folder.selectable && !here && ui.button(label).clicked() {
                        chosen = Some(Change::Move(folder.name.clone()));
                        ui.close();
                    }
                }
            });
        });
        if ui.button("Move to Junk").clicked() {
            chosen = Some(Change::Junk);
            ui.close();
        }
        if self.offers_not_junk(targets) && ui.button("Not Junk").clicked() {
            chosen = Some(Change::NotJunk);
            ui.close();
        }
        let trash = if self.in_trash() {
            "Delete Forever…"
        } else {
            "Trash"
        };
        if ui.button(trash).clicked() {
            chosen = Some(Change::Trash);
            ui.close();
        }
        chosen
    }

    fn apply(&mut self, targets: Vec<Conversation>, change: Change) {
        if targets.is_empty() {
            return;
        }
        let change = if change == Change::Trash && self.in_trash() {
            Change::Delete
        } else {
            change
        };
        if change == Change::Delete {
            self.confirm_delete = Some(targets);
            return;
        }
        let offer = if change == Change::Junk {
            let trust = self.trust();
            block_offer(&targets, &trust, &self.source.mail().accounts())
                .map(|sender| (targets[0].account.clone(), sender))
        } else {
            None
        };
        self.commit(targets, change);
        if offer.is_some() {
            self.confirm_block = offer;
        }
    }

    fn commit(&mut self, targets: Vec<Conversation>, change: Change) {
        let leaves = change.leaves();
        self.source.mail().change(&targets, &self.scope, change);
        if leaves {
            let gone: BTreeSet<&str> = targets.iter().map(|c| c.key.as_str()).collect();
            let at = self
                .selected
                .as_ref()
                .and_then(|key| self.shown.iter().position(|k| k == key));
            self.selected = at.and_then(|at| {
                self.shown[at..]
                    .iter()
                    .chain(self.shown[..at].iter().rev())
                    .find(|key| !gone.contains(key.as_str()))
                    .cloned()
            });
            self.picked.clear();
            self.reading = None;
        }
    }

    fn targets(&self, conversations: &[Conversation]) -> Vec<Conversation> {
        conversations
            .iter()
            .filter(|c| {
                if self.picked.len() > 1 {
                    self.picked.contains(&c.key)
                } else {
                    self.selected.as_ref() == Some(&c.key)
                }
            })
            .cloned()
            .collect()
    }

    fn keys(&mut self, ctx: &egui::Context, conversations: &[Conversation]) {
        if ctx.egui_wants_keyboard_input()
            || !matches!(self.pane, Pane::Conversation)
            || self.settings_open
            || self.people_open
            || self.confirm_delete.is_some()
            || self.confirm_block.is_some()
            || self.link_panel.is_some()
            || self.asking.is_some()
            || matches!(self.unsubscribing, Some(Unsubscribing::Asking { .. }))
            || self.confirm_empty.is_some()
            || self.confirm_sweep.is_some()
        {
            return;
        }
        let pressed = |modifiers, key| ctx.input_mut(|input| input.consume_key(modifiers, key));
        if pressed(Modifiers::COMMAND, Key::A) {
            self.select_all();
            return;
        }
        for (key, by) in list::moves(self.page) {
            for modifiers in [Modifiers::SHIFT, Modifiers::NONE] {
                if pressed(modifiers, key) {
                    self.step(by, modifiers);
                    return;
                }
            }
        }
        let change = if pressed(Modifiers::NONE, Key::Delete) {
            Some(Change::Trash)
        } else if pressed(Modifiers::NONE, Key::E) {
            Some(Change::Archive)
        } else if pressed(Modifiers::SHIFT, Key::U) {
            let targets = self.targets(conversations);
            Some(Change::Read(targets.iter().all(|c| c.unread > 0)))
        } else {
            None
        };
        if let Some(change) = change {
            let targets = self.targets(conversations);
            self.apply(targets, change);
        }
    }

    fn confirm_window(&mut self, ctx: &egui::Context) {
        let Some(targets) = &self.confirm_delete else {
            return;
        };
        let what = match targets.len() {
            1 => "this conversation".to_string(),
            count => format!("these {count} conversations"),
        };
        let text = format!("Delete {what} from Trash for good? This cannot be undone.");
        match ask(ctx, "Delete Forever", &text, "Delete") {
            Some(true) => {
                let targets = self.confirm_delete.take().unwrap_or_default();
                self.commit(targets, Change::Delete);
            }
            Some(false) => self.confirm_delete = None,
            None => {}
        }
    }

    fn empty_window(&mut self, ctx: &egui::Context) {
        let Some(emptying) = &self.confirm_empty else {
            return;
        };
        let accounts = self.source.mail().accounts();
        let place = match accounts.iter().find(|a| a.key() == emptying.account) {
            Some(account) if accounts.len() > 1 => {
                format!("{} for {}", emptying.label, account.title())
            }
            _ => emptying.label.clone(),
        };
        let text = format!(
            "Delete everything in {place} for good? Mail that arrived after Zirbe last checked is kept. This cannot be undone."
        );
        let title = format!("Empty {}", emptying.label);
        match ask(ctx, &title, &text, "Empty") {
            Some(true) => {
                if let Some(emptying) = self.confirm_empty.take() {
                    self.source.mail().empty(&emptying.account, &emptying.name);
                    self.selected = None;
                    self.picked.clear();
                    self.reading = None;
                }
            }
            Some(false) => self.confirm_empty = None,
            None => {}
        }
    }

    fn sweep_window(&mut self, ctx: &egui::Context) {
        let Some((sender, targets)) = &self.confirm_sweep else {
            return;
        };
        let what = match targets.len() {
            1 => "the conversation".to_string(),
            count => format!("all {count} conversations"),
        };
        let text = format!(
            "Move {what} with {} <{}> from {} to Trash?",
            sender.display(),
            shown_address(&sender.address),
            self.scope_label()
        );
        match ask(ctx, "Trash All from Sender", &text, "Trash") {
            Some(true) => {
                if let Some((_, targets)) = self.confirm_sweep.take() {
                    self.commit(targets, Change::Trash);
                }
            }
            Some(false) => self.confirm_sweep = None,
            None => {}
        }
    }

    fn mark_seen(&mut self, conversation: &Conversation, seen: Vec<Message>) {
        if self.marked.0 != conversation.key {
            self.marked = (conversation.key.clone(), HashSet::new());
        }
        let fresh: Vec<(String, u32)> = seen
            .iter()
            .map(|message| (message.mailbox.clone(), message.uid))
            .filter(|place| place.1 != 0 && !self.marked.1.contains(place))
            .collect();
        if fresh.is_empty() {
            return;
        }
        let ids: HashSet<&str> = seen
            .iter()
            .filter_map(|message| message.message_id.as_deref())
            .collect();
        let mut part = conversation.clone();
        part.copies.retain(|copy| {
            copy.message_id.as_deref().map_or_else(
                || fresh.contains(&(copy.mailbox.clone(), copy.uid)),
                |id| ids.contains(id),
            )
        });
        self.marked.1.extend(fresh);
        self.source.mail().mark_read(&part);
    }

    fn marks_for(&self, conversation: &Conversation, message: &Message, trust: &Trust) -> Marks {
        Marks::new(
            &self.settings,
            Some(judged_message(conversation, message)),
            trust,
        )
    }

    fn follow(&mut self, href: &str, text: &str, origin: Origin<'_>) {
        let (Origin::Page(from) | Origin::Offered(from)) = origin;
        if href.trim().to_ascii_lowercase().starts_with("mailto:") {
            (self.opener)(href.trim());
            return;
        }
        let trust = self.trust();
        let Some(link) = Marks::new(&self.settings, Some(from), &trust).judge(href, text) else {
            return;
        };
        if matches!(origin, Origin::Page(_)) && link.opens_at_once() {
            (self.opener)(&link.address);
            return;
        }
        let sender_warned = !from.warnings.is_empty();
        self.link_panel = Some(LinkPanel {
            warned: sender_warned || !link.warnings.is_empty(),
            link,
            sender: from
                .from
                .as_ref()
                .map(|person| (person.address.clone(), from.warnings.clone())),
            refusal: None,
            focused: false,
        });
    }

    fn link_act(&mut self, act: link_panel::Act, ctx: &egui::Context) {
        match act {
            link_panel::Act::ApproveAndOpen(site, address) => {
                if let Err(broad) = self.settings.approve(&site) {
                    if let Some(panel) = &mut self.link_panel {
                        panel.refusal = Some(broad.reason().to_string());
                    }
                    return;
                }
                self.settings.save();
                self.rejudge = true;
                (self.opener)(&address);
            }
            link_panel::Act::Open(address) => (self.opener)(&address),
            link_panel::Act::Copy(address) => ctx.copy_text(address),
            link_panel::Act::Cancel => {}
        }
        self.link_panel = None;
    }

    fn unsubscribe_step(&mut self, ctx: &egui::Context) {
        let Some(step) = self.unsubscribing.take() else {
            return;
        };
        self.unsubscribing = match step {
            Unsubscribing::Reading {
                conversation,
                account,
                message,
                reply,
            } => match arrived(&reply, ctx) {
                None => Some(Unsubscribing::Reading {
                    conversation,
                    account,
                    message,
                    reply,
                }),
                Some(Ok(original)) => {
                    let by_mail = original
                        .unsubscribe
                        .iter()
                        .find_map(|address| link::mailto(address));
                    let on_web = original.unsubscribe.iter().find(|address| {
                        let address = address.to_ascii_lowercase();
                        address.starts_with("https:") || address.starts_with("http:")
                    });
                    if let Some(asked) = by_mail {
                        Some(Unsubscribing::Asking {
                            conversation,
                            draft: Box::new(Draft {
                                account,
                                to: asked
                                    .to
                                    .into_iter()
                                    .map(|address| Person {
                                        name: None,
                                        address,
                                        claimed: None,
                                    })
                                    .collect(),
                                subject: asked.subject,
                                body: asked.body,
                                ..Draft::default()
                            }),
                        })
                    } else {
                        match on_web {
                            Some(address) => self.follow(address, "", Origin::Offered(&message)),
                            None => {
                                self.failures.insert(
                                    conversation,
                                    "This list gives no way to unsubscribe.".into(),
                                );
                            }
                        }
                        None
                    }
                }
                Some(Err(error)) => {
                    self.failures
                        .insert(conversation, format!("Could not unsubscribe: {error}"));
                    None
                }
            },
            Unsubscribing::Asking {
                conversation,
                draft,
            } => {
                let to: Vec<&str> = draft
                    .to
                    .iter()
                    .map(|person| person.address.as_str())
                    .collect();
                let text = format!(
                    "Send an unsubscribe request to {} from {}? It goes out through your own mail server like any message.",
                    to.join(", "),
                    draft.account
                );
                match ask(ctx, "Unsubscribe", &text, "Send") {
                    Some(true) => Some(Unsubscribing::Sending {
                        conversation,
                        reply: self.source.mail().send(*draft),
                    }),
                    Some(false) => None,
                    None => Some(Unsubscribing::Asking {
                        conversation,
                        draft,
                    }),
                }
            }
            Unsubscribing::Sending {
                conversation,
                reply,
            } => match arrived(&reply, ctx) {
                None => Some(Unsubscribing::Sending {
                    conversation,
                    reply,
                }),
                Some(Ok(())) => None,
                Some(Err(error)) => {
                    self.failures.insert(
                        conversation,
                        format!("The unsubscribe request was not sent: {error}"),
                    );
                    None
                }
            },
        };
    }

    fn link_window(&mut self, ctx: &egui::Context) {
        let Some(panel) = &self.link_panel else {
            return;
        };
        let palette = self.palette;
        let mut act = None;
        egui::Window::new("Open Link")
            .collapsible(false)
            .resizable(false)
            .min_width(460.0)
            .max_width(460.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                let sender = panel
                    .sender
                    .as_ref()
                    .map(|(address, warnings)| (address.as_str(), warnings.as_slice()));
                let focus_cancel = !panel.focused && panel.warned;
                act = link_panel::show(
                    ui,
                    &panel.link,
                    sender,
                    panel.warned,
                    panel.refusal.as_deref(),
                    focus_cancel,
                    &palette,
                );
            });
        if let Some(panel) = &mut self.link_panel {
            panel.focused = true;
        }
        if let Some(act) = act {
            self.link_act(act, ctx);
        }
    }

    fn block_window(&mut self, ctx: &egui::Context) {
        let Some((account, sender)) = &self.confirm_block else {
            return;
        };
        let text = format!(
            "Block {} <{}>? Their mail moves to Junk now, and so does anything new from them. Settings can unblock them.",
            sender.display(),
            shown_address(&sender.address)
        );
        match ask(ctx, "Block Sender", &text, "Block") {
            Some(true) => {
                self.source.mail().block(account, &sender.address, true);
                self.confirm_block = None;
            }
            Some(false) => self.confirm_block = None,
            None => {}
        }
    }

    fn several(&mut self, ui: &mut Ui, conversations: &[Conversation]) {
        let palette = self.palette;
        let targets = self.targets(conversations);
        let mut chosen = None;
        egui::CentralPanel::default()
            .frame(Frame::new().fill(palette.canvas))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space((ui.available_height() / 2.0 - 60.0).max(24.0));
                    ui.label(
                        RichText::new(format!("{} conversations", targets.len()))
                            .size(18.0)
                            .color(palette.text),
                    );
                    ui.add_space(12.0);
                    let unread = targets.iter().any(|c| c.unread > 0);
                    let trash = if self.in_trash() {
                        "Delete Forever…"
                    } else {
                        "Trash"
                    };
                    let read = if unread {
                        "Mark as Read"
                    } else {
                        "Mark as Unread"
                    };
                    ui.horizontal(|ui| {
                        ui.add_space(((ui.available_width() - 380.0) / 2.0).max(0.0));
                        if ui.button("Archive").clicked() {
                            chosen = Some(Change::Archive);
                        }
                        if ui.button(trash).clicked() {
                            chosen = Some(Change::Trash);
                        }
                        if ui.button(read).clicked() {
                            chosen = Some(Change::Read(unread));
                        }
                        ui.menu_button("More", |ui| {
                            if let Some(change) = self.actions_menu(ui, &targets) {
                                chosen = Some(change);
                            }
                        });
                    });
                    ui.add_space(8.0);
                    ui.label(
                        RichText::new("Ctrl-click to add or remove one, Shift-click for a range.")
                            .size(11.5)
                            .color(palette.secondary),
                    );
                });
            });
        if let Some(change) = chosen {
            self.apply(targets, change);
        }
    }

    fn folders(&self, account: &Account) -> Vec<FolderInfo> {
        let folders = self.source.mail().folders(&account.key());
        if folders.is_empty() {
            vec![FolderInfo {
                name: INBOX.into(),
                label: "Inbox".into(),
                depth: 0,
                role: Some(Role::Inbox),
                selectable: true,
                unread: 0,
            }]
        } else {
            folders
        }
    }

    fn scope_label(&self) -> String {
        match &self.scope {
            Scope::AllInboxes => "All Inboxes".into(),
            Scope::Mailbox { account, name } => self
                .account(account)
                .and_then(|account| {
                    self.folders(&account)
                        .into_iter()
                        .find(|folder| &folder.name == name)
                })
                .map_or_else(|| name.clone(), |folder| folder.label),
        }
    }

    fn switcher(&self, ui: &mut Ui) -> Option<Scope> {
        let palette = self.palette;
        let accounts = self.source.mail().accounts();
        let title = RichText::new(format!("{} ▾", self.scope_label()))
            .size(17.0)
            .strong()
            .color(palette.text);
        let mut chosen = None;
        let response = ui.menu_button(title, |ui| {
            ui.set_min_width(240.0);
            let count = |unread: u32| {
                if unread == 0 {
                    String::new()
                } else {
                    unread.to_string()
                }
            };
            let inboxes: u32 = accounts
                .iter()
                .filter_map(|account| {
                    self.folders(account)
                        .into_iter()
                        .find(|folder| folder.role == Some(Role::Inbox))
                })
                .map(|folder| folder.unread)
                .sum();
            if ui
                .add(
                    egui::Button::selectable(self.scope == Scope::AllInboxes, "All Inboxes")
                        .shortcut_text(count(inboxes)),
                )
                .clicked()
            {
                chosen = Some(Scope::AllInboxes);
                ui.close();
            }
            for account in &accounts {
                ui.separator();
                ui.horizontal(|ui| {
                    let (spot, _) =
                        ui.allocate_exact_size(egui::vec2(10.0, 10.0), egui::Sense::hover());
                    ui.painter().circle_filled(
                        spot.center(),
                        4.0,
                        palette::account(account.colour),
                    );
                    ui.label(
                        RichText::new(account.title())
                            .size(11.5)
                            .color(palette.secondary),
                    );
                });
                for folder in self.folders(account) {
                    let scope = Scope::Mailbox {
                        account: account.key(),
                        name: folder.name.clone(),
                    };
                    let label = format!("{}{}", "    ".repeat(folder.depth), folder.label);
                    if !folder.selectable {
                        ui.label(RichText::new(label).color(palette.secondary));
                        continue;
                    }
                    if ui
                        .add(
                            egui::Button::selectable(self.scope == scope, label)
                                .shortcut_text(count(folder.unread)),
                        )
                        .clicked()
                    {
                        chosen = Some(scope);
                        ui.close();
                    }
                }
            }
        });
        response.response.on_hover_text("Choose a mailbox");
        chosen
    }

    fn status(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        for notice in self.source.mail().notices() {
            if !self.notices.contains(&notice) {
                self.notices.push(notice);
            }
        }
        let mut dismissed = None;
        for (index, notice) in self.notices.iter().enumerate() {
            ui.horizontal(|ui| {
                if ui.small_button("✕").on_hover_text("Dismiss").clicked() {
                    dismissed = Some(index);
                }
                ui.add(
                    egui::Label::new(RichText::new(notice).size(12.0).color(palette.secondary))
                        .wrap(),
                );
            });
        }
        if let Some(index) = dismissed {
            self.notices.remove(index);
        }
        let mut reopen = None;
        for (index, (draft, error)) in self.unsent.iter().enumerate() {
            ui.horizontal(|ui| {
                let text = if draft.subject.is_empty() {
                    "A message was not sent".to_string()
                } else {
                    format!("“{}” was not sent", draft.subject)
                };
                ui.add(
                    egui::Label::new(RichText::new(text).size(12.0).color(palette.failure))
                        .truncate(),
                )
                .on_hover_text(error);
                if ui.small_button("Open").clicked() {
                    reopen = Some(index);
                }
            });
        }
        if let Some(index) = reopen
            && self.leave_composer()
        {
            let (draft, error) = self.unsent.remove(index);
            self.pane = Pane::New(Box::new(Composer::unsent(draft, error)));
        }
        ui.horizontal(|ui| {
            match self.source.mail().status() {
                Status::Syncing => {
                    ui.spinner();
                    ui.label(
                        RichText::new("Checking for mail…")
                            .size(12.0)
                            .color(palette.secondary),
                    );
                }
                Status::Synced(at) => {
                    ui.label(
                        RichText::new(format!("Updated {}", dates::time(at, self.clock)))
                            .size(12.0)
                            .color(palette.secondary),
                    );
                }
                Status::Failed(error) => {
                    let first = error.lines().next().unwrap_or_default().to_string();
                    ui.add(
                        egui::Label::new(RichText::new(first).size(12.0).color(palette.failure))
                            .truncate(),
                    )
                    .on_hover_text(error);
                }
                Status::NoAccounts => {}
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui
                    .small_button("⟳")
                    .on_hover_text("Check for mail (Ctrl+R)")
                    .clicked()
                {
                    self.source.mail().refresh();
                }
                let filter = self.filter.summary();
                let button = egui::Button::new("Filter").selected(self.filter.active());
                MenuButton::from_button(button)
                    .config(
                        MenuConfig::new().close_behavior(PopupCloseBehavior::CloseOnClickOutside),
                    )
                    .ui(ui, |ui| self.filter.menu(ui, &palette))
                    .0
                    .on_hover_text(filter);
            });
        });
    }

    fn conversation_pane(&mut self, ui: &mut Ui, conversations: &[Conversation]) {
        let palette = self.palette;
        let found = self.selected.as_ref().and_then(|key| {
            conversations
                .iter()
                .find(|conversation| &conversation.key == key)
        });
        let Some(conversation) = found else {
            self.web = None;
            egui::CentralPanel::default()
                .frame(Frame::new().fill(palette.canvas))
                .show(ui, |ui| {
                    ui.centered_and_justified(|ui| {
                        let text = if conversations.is_empty() {
                            "No conversations yet"
                        } else {
                            "Choose a conversation"
                        };
                        ui.label(RichText::new(text).size(15.0).color(palette.secondary));
                    });
                });
            return;
        };
        let conversation = conversation.clone();
        if self.in_role(Role::Drafts)
            && let Scope::Mailbox { name, .. } = &self.scope
            && let Some(draft) = conversation
                .messages
                .iter()
                .rev()
                .find(|message| &message.mailbox == name && message.uid != 0)
        {
            if let Some(error) = self.failures.get(&conversation.key).cloned() {
                let mut again = false;
                egui::CentralPanel::default()
                    .frame(Frame::new().fill(palette.canvas))
                    .show(ui, |ui| {
                        ui.centered_and_justified(|ui| {
                            ui.vertical_centered(|ui| {
                                ui.label(RichText::new(error).color(palette.failure));
                                again = ui.button("Try Again").clicked();
                            });
                        });
                    });
                if again {
                    self.failures.remove(&conversation.key);
                }
                return;
            }
            if self.opening_draft.as_ref() != Some(&conversation.key) {
                self.opening_draft = Some(conversation.key.clone());
                self.fetching.push(Fetching {
                    conversation: conversation.key.clone(),
                    work: Work::Original {
                        reply: self.source.mail().original(&conversation.account, draft),
                        purpose: Box::new(Purpose::Draft {
                            account: conversation.account.clone(),
                            message: draft.clone(),
                        }),
                    },
                });
            }
            egui::CentralPanel::default()
                .frame(Frame::new().fill(palette.canvas))
                .show(ui, |ui| {
                    ui.centered_and_justified(|ui| {
                        ui.spinner();
                    });
                });
            return;
        }
        let focused = ui
            .ctx()
            .input(|input| input.viewport().focused.unwrap_or(true));
        let account = self.account(&conversation.account);
        let trust = self.trust();

        egui::Panel::top("conversation header")
            .frame(
                Frame::new()
                    .fill(palette.canvas)
                    .inner_margin(Margin::symmetric(16, 10)),
            )
            .show(ui, |ui| {
                let actions = 190.0;
                let full = ui.available_rect_before_wrap();
                let mut chosen = None;
                let mut find = false;
                let mut block = None;
                let mut sweep = None;
                let mut unsubscribe = None;
                let mut favorite = None;
                ui.scope_builder(
                    UiBuilder::new()
                        .max_rect(Rect::from_min_max(
                            pos2(full.right() - actions, full.top()),
                            pos2(full.right(), full.top() + 36.0),
                        ))
                        .layout(Layout::right_to_left(Align::Center)),
                    |ui| {
                        ui.menu_button("…", |ui| {
                            if ui.button("Find in Conversation (Ctrl+Shift+F)").clicked() {
                                find = true;
                                ui.close();
                            }
                            if let Some(sender) = conversation
                                .messages
                                .iter()
                                .rev()
                                .filter_map(|message| message.from.as_ref())
                                .find(|from| !from.is(&conversation.account))
                            {
                                if ui.button(format!("Block {}…", sender.display())).clicked() {
                                    block = Some(sender.clone());
                                    ui.close();
                                }
                                if !self.in_trash()
                                    && ui
                                        .button(format!("Trash All from {}…", sender.display()))
                                        .clicked()
                                {
                                    sweep = Some(sender.clone());
                                    ui.close();
                                }
                            }
                            if let Some(listed) = conversation
                                .messages
                                .iter()
                                .rev()
                                .find(|message| message.list && message.uid != 0)
                                && ui.button("Unsubscribe…").clicked()
                            {
                                unsubscribe = Some(listed.clone());
                                ui.close();
                            }
                            ui.separator();
                            chosen = alert_menu(ui, conversation.alert);
                            if let Some(address) = self.favorites_menu(ui, &conversation, &trust) {
                                favorite = Some(address);
                            }
                            ui.separator();
                            chosen = self
                                .actions_menu(ui, std::slice::from_ref(&conversation))
                                .or(chosen.take());
                        })
                        .response
                        .on_hover_text("More actions");
                        let (flag, hint) = if conversation.flagged {
                            ("⚑", "Unflag")
                        } else {
                            ("⚐", "Flag")
                        };
                        let flag = RichText::new(flag).color(if conversation.flagged {
                            palette.flag
                        } else {
                            palette.text
                        });
                        if ui.button(flag).on_hover_text(hint).clicked() {
                            chosen = Some(Change::Flag(!conversation.flagged));
                        }
                        let hint = if self.in_trash() {
                            "Delete forever (Delete)"
                        } else {
                            "Move to Trash (Delete)"
                        };
                        if ui.button("🗑").on_hover_text(hint).clicked() {
                            chosen = Some(Change::Trash);
                        }
                        if ui.button("Archive").on_hover_text("Archive (E)").clicked() {
                            chosen = Some(Change::Archive);
                        }
                    },
                );
                if let Some(change) = chosen {
                    self.apply(vec![conversation.clone()], change);
                }
                if let Some(address) = favorite {
                    self.toggle_favorite(&address);
                }
                if find {
                    self.open_find();
                }
                if let Some(sender) = sweep {
                    let targets = conversations
                        .iter()
                        .filter(|c| c.account == conversation.account && self.scope.holds(c))
                        .filter(|c| only_from(c, &sender))
                        .cloned()
                        .collect();
                    self.confirm_sweep = Some((sender, targets));
                }
                if let Some(sender) = block {
                    self.confirm_block = Some((conversation.account.clone(), sender));
                }
                if let Some(message) = unsubscribe {
                    self.unsubscribing = Some(Unsubscribing::Reading {
                        conversation: conversation.key.clone(),
                        account: conversation.account.clone(),
                        reply: self.source.mail().original(&conversation.account, &message),
                        message: Box::new(message),
                    });
                }
                ui.vertical_centered(|ui| {
                    ui.set_max_width((full.width() - 2.0 * actions).max(120.0));
                    ui.add(
                        egui::Label::new(
                            RichText::new(list::title(&conversation))
                                .font(fonts::written(16.0))
                                .strong()
                                .color(palette.text),
                        )
                        .truncate(),
                    );
                    let members = conversation
                        .members
                        .iter()
                        .map(|person| person.display())
                        .collect::<Vec<_>>()
                        .join(", ");
                    let members = match &conversation.list {
                        Some(list) => list.post.clone().unwrap_or_else(|| list.id.clone()),
                        None if members.is_empty() => "Only you".to_string(),
                        None => members,
                    };
                    ui.add(
                        egui::Label::new(
                            RichText::new(members).size(12.0).color(palette.secondary),
                        )
                        .truncate(),
                    );
                });
            });
        if self
            .find
            .as_ref()
            .is_some_and(|find| find.conversation != conversation.key)
        {
            self.find = None;
        }
        let found = self.find_bar(ui, &conversation);
        let current = self.find.as_ref().and_then(|find| find.current_of(&found));
        let scroll = self.find.as_ref().is_some_and(|find| find.scroll);
        if self
            .reading
            .as_ref()
            .is_some_and(|reading| reading.conversation != conversation.key)
        {
            self.reading = None;
        }
        if self.auto_opened.as_ref() != Some(&conversation.key) {
            self.auto_opened = Some(conversation.key.clone());
            if self.settings.html_opens == HtmlOpens::WebView
                && self.reading.is_none()
                && let Some(message) = opens_in_web_view(&conversation)
            {
                self.open_reading(&conversation, message.clone(), Pressed::Neither);
            }
        }
        self.place_web_bubble(&conversation);
        self.refresh_web(&conversation, ui.ctx());
        if let Some(web) = &self.web {
            web.borrow_mut().poll(ui.ctx());
        }
        self.find_in_pages(&conversation, &found);
        let beside = self.reading.is_some() && ui.available_width() >= WEB_VIEW_BESIDE;
        self.reading_beside = beside;
        if beside {
            let widest = ui.available_width() - CONVERSATION_BESIDE;
            egui::Panel::right("web view")
                .resizable(true)
                .default_size(WEB_VIEW_WIDTH.min(widest))
                .size_range(WEB_VIEW_NARROWEST..=widest)
                .frame(Frame::new().fill(palette.canvas))
                .show(ui, |ui| self.reading_view(ui, &conversation, true));
        }
        egui::Panel::bottom("composer")
            .frame(
                Frame::new()
                    .fill(palette.canvas)
                    .inner_margin(Margin::symmetric(16, 10)),
            )
            .show(ui, |ui| {
                column(ui, |ui| self.composer(ui, &conversation, account.as_ref()))
            });
        if self.reading.is_some() && !beside {
            egui::CentralPanel::default()
                .frame(Frame::new().fill(palette.canvas))
                .show(ui, |ui| self.reading_view(ui, &conversation, false));
            return;
        }
        if let Some(web) = self.web.as_ref().filter(|web| web.borrow().maximized) {
            let message = web.borrow().message.clone();
            let mut act = None;
            let look = web_bubble::Look {
                text: palette.text,
                tone: palette.secondary,
                mine: account.as_ref().is_some_and(|account| {
                    trust::by_user(&message, |address| account.owns(address))
                }),
                palette: &palette,
                settings: &self.settings,
                raised: &self.raised,
            };
            egui::CentralPanel::default()
                .frame(Frame::new().fill(palette.canvas))
                .show(ui, |ui| {
                    web_bubble::draw_maximized(ui, &mut web.borrow_mut(), &look, &mut |ui| {
                        act = bubbles::email_sender(
                            ui,
                            &palette,
                            &conversation,
                            &message,
                            account.as_ref(),
                            &trust,
                        )
                    })
                });
            if let Some(act) = act {
                self.act_on_sender(act);
            }
            self.web_events(&conversation, ui.ctx());
            return;
        }
        egui::CentralPanel::default()
            .frame(Frame::new().fill(palette.canvas))
            .show(ui, |ui| {
                let me = account.clone().unwrap_or_else(|| Account {
                    address: conversation.account.clone(),
                    ..Account::default()
                });
                let wanted = std::cell::RefCell::new(Vec::new());
                let seen = std::cell::RefCell::new(
                    conversation
                        .messages
                        .iter()
                        .filter(|message| !message.seen && message.reaction.is_some())
                        .cloned()
                        .collect::<Vec<_>>(),
                );
                let action = ScrollArea::vertical()
                    .id_salt(&conversation.key)
                    .stick_to_bottom(true)
                    .auto_shrink(false)
                    .show(ui, |ui| {
                        ui.add_space(8.0);
                        column(ui, |ui| {
                            bubbles::show(
                                ui,
                                &conversation,
                                &me,
                                dates::today(),
                                self.clock,
                                &palette,
                                &bubbles::View {
                                    settings: &self.settings,
                                    expanded: &self.expanded,
                                    thumbs: &self.thumbs,
                                    wanted: &wanted,
                                    seen: &seen,
                                    pending: self
                                        .reacting
                                        .as_ref()
                                        .filter(|reacting| {
                                            reacting.conversation == conversation.key
                                        })
                                        .and_then(|reacting| {
                                            reacting
                                                .target
                                                .message_id
                                                .as_deref()
                                                .map(|id| (id, reacting.emoji))
                                        }),
                                    clock: self.clock,
                                    found: &found,
                                    current,
                                    scroll,
                                    faces: self.contacts.faces(),
                                    sound: self.audio.sound(),
                                    hearing: self
                                        .hearing
                                        .as_ref()
                                        .map(|hearing| hearing.key.as_str()),
                                    web: self.web.as_ref(),
                                    trust: &trust,
                                    raised: &self.raised,
                                },
                            )
                        })
                    })
                    .inner;
                self.listen(&conversation, &me);
                self.web_events(&conversation, ui.ctx());
                if focused {
                    self.mark_seen(&conversation, seen.into_inner());
                }
                for (message, index) in wanted.into_inner() {
                    let key = bubbles::thumb_key(&message, index);
                    if !self.thumbs.contains_key(&key) {
                        self.thumbs.insert(key.clone(), bubbles::Thumb::Loading);
                        let picture = match message.attachments.get(index) {
                            Some(name) if media::is_video(name) => Picture::Video(name.clone()),
                            _ => Picture::Image,
                        };
                        self.thumb_loads.push((
                            key,
                            picture,
                            self.source
                                .mail()
                                .attachment(&conversation.account, &message, index),
                        ));
                    }
                }
                if let Some(Action { message, choice }) = action {
                    match choice {
                        Choice::React(emoji) => {
                            self.flush_reaction();
                            self.reacting = Some(Reacting {
                                conversation: conversation.key.clone(),
                                account: conversation.account.clone(),
                                target: message,
                                emoji,
                                at: std::time::Instant::now(),
                            });
                        }
                        Choice::Join(address) => {
                            self.follow(&address, "", Origin::Offered(&message))
                        }
                        Choice::Link(address) => self.follow(&address, "", Origin::Page(&message)),
                        Choice::Sender(act) => self.act_on_sender(act),
                        Choice::OpenInCalendar => {
                            if let Some(invite) = &message.invite {
                                self.fetching.push(Fetching {
                                    conversation: conversation.key.clone(),
                                    work: Work::Opening {
                                        name: "invitation.ics".into(),
                                        reply: (self.file_opener)(
                                            "invitation.ics".into(),
                                            invite.ics.clone().into_bytes(),
                                        ),
                                    },
                                });
                            }
                        }
                        Choice::Web { images } => self.open_web(&conversation, message, images),
                        Choice::ReplyTo => {
                            self.replying
                                .entry(conversation.key.clone())
                                .or_default()
                                .target = Some(message);
                            let editor = egui::Id::unique(("composer", &conversation.key));
                            ui.memory_mut(|memory| memory.request_focus(editor));
                        }
                        Choice::Copy => {
                            let key = bubbles::key_of(&message);
                            let text = self.expanded.get(&key).cloned().unwrap_or(message.text);
                            ui.ctx().copy_text(text);
                        }
                        Choice::Quoted => {
                            let key = bubbles::key_of(&message);
                            if self.expanded.remove(&key).is_none() {
                                self.fetching.push(Fetching {
                                    conversation: conversation.key.clone(),
                                    work: Work::Original {
                                        reply: self
                                            .source
                                            .mail()
                                            .original(&conversation.account, &message),
                                        purpose: Box::new(Purpose::Quoted { key }),
                                    },
                                });
                            }
                        }
                        Choice::Forward => {
                            self.fetching.push(Fetching {
                                conversation: conversation.key.clone(),
                                work: Work::Original {
                                    reply: self
                                        .source
                                        .mail()
                                        .original(&conversation.account, &message),
                                    purpose: Box::new(Purpose::Forward {
                                        account: conversation.account.clone(),
                                        message,
                                    }),
                                },
                            });
                        }
                        choice => self.attachment(
                            &conversation.key,
                            &conversation.account,
                            &message,
                            choice,
                        ),
                    }
                }
            });
    }

    /// The message open in Web View, `beside` the conversation or in place of
    /// it.
    fn reading_view(&mut self, ui: &mut Ui, conversation: &Conversation, beside: bool) {
        let palette = self.palette;
        let account = self.account(&conversation.account);
        let sender_trust = self.trust();
        self.refresh_reading(conversation, ui.ctx());
        let Some(reading) = &mut self.reading else {
            return;
        };
        reading
            .shown
            .poll(&reading.images, &reading.marks, ui.ctx());
        let mut close = false;
        let mut toggle = false;
        let mut clicked = None;
        let mut allow = None;
        let mut act = None;
        let message = reading
            .attachment
            .is_none()
            .then_some(judged_message(conversation, &reading.message));
        let (hosts, trackers) = match &reading.shown {
            Shown::Ready { page, .. } => (page.image_hosts(), page.trackers()),
            _ => (Vec::new(), 0),
        };
        let offers = web_bubble::image_offers(&self.settings, &reading.images, message, &hosts);
        let hiding = Pressed::toggled(&reading.images, &hosts) == Pressed::Hide;
        let mut choice = None;
        Frame::new()
            .inner_margin(Margin::symmetric(16, 8))
            .show(ui, |ui| {
                let control = |text: &str| {
                    egui::Button::new(RichText::new(text).size(13.0).color(palette.accent))
                        .frame(false)
                };
                ui.horizontal(|ui| {
                    let (label, hint) = if beside {
                        ("✕ Close", "Close the email and widen the conversation (Esc)")
                    } else {
                        ("☰ Chat View", "Back to the conversation (Esc)")
                    };
                    if ui.add(control(label)).on_hover_text(hint).clicked() {
                        close = true;
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let (label, hint) = match (hiding, &reading.attachment) {
                            (true, None) => {
                                ("👁 Hide Images", "Stop loading the pictures in this email")
                            }
                            (true, Some(_)) => {
                                ("👁 Hide Images", "Stop loading the pictures on this page")
                            }
                            (false, None) => (
                                "👁 Show Images",
                                "Load pictures from the sender's servers, which can tell the sender you opened this",
                            ),
                            (false, Some(_)) => (
                                "👁 Show Images",
                                "Load pictures from the servers this page names, which can tell them you opened it",
                            ),
                        };
                        if ui.add(control(label)).on_hover_text(hint).clicked() {
                            toggle = true;
                        }
                        allow = web_bubble::allow_menu(
                            ui,
                            control("Always Show Images"),
                            &offers,
                        );
                        web_bubble::trackers_left_out(ui, trackers, &palette);
                    });
                });
                act = bubbles::email_sender(
                    ui,
                    &palette,
                    conversation,
                    &reading.message,
                    account.as_ref(),
                    &sender_trust,
                );
                let files = reading.message.shown_attachments();
                if let Some(name) = &reading.attachment {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(format!("📎 {}", shown_name(name)))
                            .size(13.0)
                            .color(palette.text),
                    );
                    if let Some(hidden) = zirbe_store::hidden_type(name) {
                        ui.label(RichText::new(hidden).size(12.5).color(palette.warning));
                    }
                } else if !files.is_empty() {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        for (index, name) in files {
                            let verdict = bubbles::verdict(&self.raised, &reading.account, &reading.message, index);
                            let chip = ui.add(bubbles::attachment_button(
                                name,
                                &verdict,
                                palette.text,
                                &palette,
                            ));
                            if let Some(chosen) =
                                bubbles::attachment_choice(&chip, name, index, &verdict)
                            {
                                choice = Some(chosen);
                            }
                        }
                    });
                }
            });
        ui.separator();
        match &mut reading.shown {
            Shown::Loading(_) => {
                ui.add_space(24.0);
                ui.vertical_centered(|ui| {
                    ui.spinner();
                    ui.label(
                        RichText::new(if reading.attachment.is_some() {
                            "Opening the attachment…"
                        } else {
                            "Downloading the email…"
                        })
                        .size(12.0)
                        .color(palette.secondary),
                    );
                });
            }
            Shown::Failed(error) => {
                ui.add_space(24.0);
                ui.vertical_centered(|ui| {
                    ui.label(
                        RichText::new(if reading.attachment.is_some() {
                            format!("The attachment did not open: {error}")
                        } else {
                            format!("The email did not open: {error}")
                        })
                        .color(palette.failure),
                    );
                });
            }
            Shown::Ready { page, .. } => {
                ScrollArea::vertical()
                    .id_salt((
                        "email",
                        &reading.conversation,
                        reading.message.uid,
                        &reading.attachment,
                    ))
                    .auto_shrink(false)
                    .show(ui, |ui| page.show(ui));
                clicked = page.take_click();
            }
        }
        if toggle {
            reading.pressed = Pressed::toggled(&reading.images, &hosts);
        }
        if let Some(allow) = &allow
            && allow_images(&mut self.settings, allow).is_ok()
        {
            self.settings.save();
            reading.pressed = reading.pressed.allowed(allow);
        }
        let focused = ui
            .ctx()
            .input(|input| input.viewport().focused.unwrap_or(true));
        let read = (focused
            && !reading.message.seen
            && reading.attachment.is_none()
            && matches!(&reading.shown, Shown::Ready { page, .. } if page.ready()))
        .then(|| reading.message.clone());
        let clicked = clicked.map(|clicked| (clicked, reading.message.clone()));
        if let Some(choice) = choice {
            let message = reading.message.clone();
            let account = reading.account.clone();
            let conversation = reading.conversation.clone();
            self.attachment(&conversation, &account, &message, choice);
        }
        if let Some(message) = read {
            self.mark_seen(conversation, vec![message]);
        }
        if let Some((clicked, message)) = clicked {
            let from = judged_message(conversation, &message);
            self.follow(&clicked.href, &clicked.text, Origin::Page(from));
        }
        if let Some(act) = act {
            self.act_on_sender(act);
        }
        if close {
            self.reading = None;
        }
    }

    fn place_web_bubble(&mut self, conversation: &Conversation) {
        let wanted =
            in_web_bubble(conversation).filter(|_| self.settings.html_opens == HtmlOpens::Bubble);
        let keep = self.web.as_ref().is_some_and(|web| {
            let web = web.borrow();
            let held = conversation
                .messages
                .iter()
                .any(|message| bubbles::key_of(message) == bubbles::key_of(&web.message));
            web.conversation == conversation.key
                && held
                && self.settings.html_opens == HtmlOpens::Bubble
                && (web.maximized
                    || web.chosen
                    || wanted.is_some_and(|message| {
                        bubbles::key_of(message) == bubbles::key_of(&web.message)
                    }))
        });
        if keep {
            return;
        }
        self.web = wanted.map(|message| {
            let images = self.image_policy(&conversation.account, message, Pressed::Neither);
            let reply = self.source.mail().email(&conversation.account, message);
            let mut web = WebBubble::new(conversation, message.clone(), images, reply);
            web.scrolled = self.find.is_some();
            std::cell::RefCell::new(web)
        });
    }

    fn prefetch(&mut self, shown: &[&Conversation]) {
        if self.settings.html_opens == HtmlOpens::Text {
            return;
        }
        let ahead = shown
            .iter()
            .filter_map(|conversation| {
                in_web_bubble(conversation).map(|message| (*conversation, message))
            })
            .take(PREFETCH);
        for (conversation, message) in ahead {
            let place = (conversation.account.clone(), bubbles::key_of(message));
            if self.prefetched.insert(place) {
                self.source.mail().prefetch(&conversation.account, message);
            }
        }
    }

    fn open_web(&mut self, conversation: &Conversation, message: Message, shown: bool) {
        let pressed = if shown {
            Pressed::Show
        } else {
            Pressed::Neither
        };
        if self.settings.html_opens != HtmlOpens::Bubble {
            self.open_reading(conversation, message, pressed);
            return;
        }
        if let Some(web) = &self.web {
            let mut web = web.borrow_mut();
            if web.conversation == conversation.key
                && bubbles::key_of(&web.message) == bubbles::key_of(&message)
            {
                if shown {
                    web.pressed = Pressed::Show;
                }
                web.as_text = false;
                web.chosen = true;
                return;
            }
        }
        let images = self.image_policy(
            &conversation.account,
            judged_message(conversation, &message),
            pressed,
        );
        let reply = self.source.mail().email(&conversation.account, &message);
        let mut web = WebBubble::new(conversation, message, images, reply);
        web.pressed = pressed;
        web.chosen = true;
        self.web = Some(std::cell::RefCell::new(web));
    }

    fn web_events(&mut self, conversation: &Conversation, ctx: &egui::Context) {
        let events = self
            .web
            .as_ref()
            .map(|web| std::mem::take(&mut web.borrow_mut().events))
            .unwrap_or_default();
        for event in events {
            self.web_event(conversation, event, ctx);
        }
    }

    fn web_event(
        &mut self,
        conversation: &Conversation,
        event: web_bubble::Event,
        ctx: &egui::Context,
    ) {
        let Some(web) = &self.web else {
            return;
        };
        match event {
            web_bubble::Event::ToggleImages => {
                {
                    let mut web = web.borrow_mut();
                    let hosts = web.shown.image_hosts();
                    web.pressed = Pressed::toggled(&web.images, &hosts);
                }
                self.refresh_web(conversation, ctx);
            }
            web_bubble::Event::Allow(allow) => {
                if allow_images(&mut self.settings, &allow).is_ok() {
                    self.settings.save();
                    {
                        let mut web = web.borrow_mut();
                        web.pressed = web.pressed.allowed(&allow);
                    }
                    self.refresh_web(conversation, ctx);
                }
            }
            web_bubble::Event::Maximize => web.borrow_mut().maximized = true,
            web_bubble::Event::Restore => web.borrow_mut().maximized = false,
            web_bubble::Event::ChatView => {
                let mut web = web.borrow_mut();
                web.maximized = false;
                web.as_text = true;
            }
            web_bubble::Event::Attachment(choice) => {
                let (key, account, message) = {
                    let web = web.borrow();
                    (
                        web.conversation.clone(),
                        web.account.clone(),
                        web.message.clone(),
                    )
                };
                self.attachment(&key, &account, &message, choice);
            }
            web_bubble::Event::Link(link) => {
                let message = web.borrow().message.clone();
                let from = judged_message(conversation, &message);
                self.follow(&link.href, &link.text, Origin::Page(from));
            }
            web_bubble::Event::Read => {
                let message = web.borrow().message.clone();
                self.mark_seen(conversation, vec![message]);
            }
        }
    }

    fn open_reading(&mut self, conversation: &Conversation, message: Message, pressed: Pressed) {
        let images = self.image_policy(
            &conversation.account,
            judged_message(conversation, &message),
            pressed,
        );
        self.reading = Some(Reading {
            conversation: conversation.key.clone(),
            account: conversation.account.clone(),
            shown: Shown::Loading(self.source.mail().email(&conversation.account, &message)),
            message,
            attachment: None,
            images,
            pressed,
            marks: Marks::default(),
        });
    }

    fn attachment(&mut self, conversation: &str, account: &str, message: &Message, choice: Choice) {
        let attached = |index: usize| Attached {
            conversation: conversation.to_string(),
            account: account.to_string(),
            message: message.clone(),
            index,
            name: message.attachments.get(index).cloned().unwrap_or_default(),
        };
        match choice {
            Choice::Web { .. }
            | Choice::React(_)
            | Choice::Join(_)
            | Choice::Link(_)
            | Choice::OpenInCalendar
            | Choice::Sender(_)
            | Choice::ReplyTo
            | Choice::Forward
            | Choice::Copy
            | Choice::Quoted => {}
            Choice::Play(index) => {
                let key = bubbles::thumb_key(message, index);
                if !self.audio.toggle(&key) {
                    self.audio.loading(&key);
                    self.audio_load = Some(AudioLoad {
                        attached: attached(index),
                        key,
                        reply: self.source.mail().attachment(account, message, index),
                    });
                }
            }
            Choice::Seek(index, fraction) => {
                self.audio
                    .seek(&bubbles::thumb_key(message, index), fraction);
            }
            Choice::Open(index) => {
                let verdict = self.verdict(account, message, index);
                match verdict.group {
                    Group::Program => self.present(Asking::Program {
                        verdict,
                        attached: attached(index),
                    }),
                    Group::Risky => self.present(Asking::Risky {
                        verdict,
                        attached: attached(index),
                    }),
                    Group::WebPage | Group::Ordinary => {
                        self.download_to_open(attached(index), verdict.group)
                    }
                }
            }
            Choice::Save(index) => {
                let verdict = self.verdict(account, message, index);
                if verdict.group == Group::Program {
                    self.present(Asking::Program {
                        verdict,
                        attached: attached(index),
                    });
                } else {
                    self.download_to_save(attached(index), verdict.group);
                }
            }
        }
    }

    fn verdict(&self, account: &str, message: &Message, index: usize) -> Verdict {
        bubbles::verdict(&self.raised, account, message, index)
    }

    fn present(&mut self, asking: Asking) {
        self.asking = Some(asking);
        self.asking_focused = false;
    }

    fn open_web_page(&mut self, attached: Attached, bytes: Vec<u8>) {
        let name = attached.name.clone();
        let page = built(move || zirbe_store::attachment_page(&name, &bytes));
        let images = self.image_policy(&attached.account, &attached.message, Pressed::Neither);
        self.reading = Some(Reading {
            conversation: attached.conversation,
            account: attached.account,
            message: attached.message,
            attachment: Some(attached.name),
            images,
            pressed: Pressed::Neither,
            marks: Marks::default(),
            shown: Shown::Loading(page),
        });
    }

    fn download_to_open(&mut self, attached: Attached, agreed: Group) {
        let reply = self.downloaded(&attached);
        self.fetch(
            attached.conversation.clone(),
            Work::Open {
                attached,
                agreed,
                reply,
            },
        );
    }

    fn download_to_save(&mut self, attached: Attached, agreed: Group) {
        let reply = self.downloaded(&attached);
        self.fetch(
            attached.conversation.clone(),
            Work::Save {
                attached,
                agreed,
                reply,
            },
        );
    }

    fn downloaded(&self, attached: &Attached) -> Reply<Vec<u8>> {
        self.source
            .mail()
            .attachment(&attached.account, &attached.message, attached.index)
    }

    fn fetch(&mut self, conversation: String, work: Work) {
        self.failures.remove(&conversation);
        self.fetching.push(Fetching { conversation, work });
    }

    fn judged_download(&mut self, attached: &Attached, bytes: &[u8]) -> Verdict {
        let found = by_bytes(
            &attached.name,
            attached.message.attachment_type(attached.index),
            bytes,
        );
        if found.group
            > self
                .verdict(&attached.account, &attached.message, attached.index)
                .group
        {
            self.raised.insert(
                bubbles::raised_key(&attached.account, &attached.message, attached.index),
                found.clone(),
            );
        }
        found
    }

    fn open_downloaded(
        &mut self,
        attached: &Attached,
        agreed: Group,
        bytes: Vec<u8>,
    ) -> Option<Work> {
        let verdict = self.judged_download(attached, &bytes);
        let attached = attached.clone();
        match verdict.group {
            Group::Program => self.present(Asking::Program { verdict, attached }),
            Group::WebPage => self.open_web_page(attached, bytes),
            Group::Risky if agreed < Group::Risky => {
                self.present(Asking::Risky { verdict, attached })
            }
            Group::Risky | Group::Ordinary => {
                return Some(Work::Opening {
                    reply: (self.file_opener)(attached.name.clone(), bytes),
                    name: attached.name,
                });
            }
        }
        None
    }

    fn save_downloaded(
        &mut self,
        attached: &Attached,
        agreed: Group,
        bytes: Vec<u8>,
    ) -> Option<Work> {
        let verdict = self.judged_download(attached, &bytes);
        if verdict.group == Group::Program && agreed < Group::Program {
            self.present(Asking::Program {
                verdict,
                attached: attached.clone(),
            });
            return None;
        }
        Some(Work::Saving {
            name: attached.name.clone(),
            reply: files::save(attached.name.clone(), bytes),
        })
    }

    fn answer(&mut self, act: file_panel::Act) {
        match (self.asking.take(), act) {
            (Some(Asking::Program { verdict, attached }), file_panel::Act::SaveAs) => {
                self.download_to_save(attached, verdict.group)
            }
            (Some(Asking::Risky { verdict, attached }), file_panel::Act::Open) => {
                self.download_to_open(attached, verdict.group)
            }
            _ => {}
        }
    }

    fn file_window(&mut self, ctx: &egui::Context) {
        let Some(asking) = &self.asking else {
            return;
        };
        let (verdict, attached, offered) = match asking {
            Asking::Program { verdict, attached } => (verdict, attached, file_panel::Act::SaveAs),
            Asking::Risky { verdict, attached } => (verdict, attached, file_panel::Act::Open),
        };
        let palette = self.palette;
        let mut act = None;
        egui::Window::new("Attachment")
            .collapsible(false)
            .resizable(false)
            .min_width(420.0)
            .max_width(420.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                act = file_panel::show(
                    ui,
                    &attached.name,
                    verdict,
                    offered,
                    !self.asking_focused,
                    &palette,
                );
            });
        self.asking_focused = true;
        if let Some(act) = act {
            self.answer(act);
        }
    }

    fn recording_bar(&mut self, ui: &mut Ui, key: &str, conversation: &Conversation) -> bool {
        let palette = self.palette;
        let playback = format!("voice:{key}");
        let Some(step) = self
            .replying
            .get_mut(key)
            .and_then(|state| state.recording.take())
        else {
            return false;
        };
        let mut send = false;
        let shown = std::mem::discriminant(&step);
        let next = match step {
            RecordingStep::Voice(recording) => match recording.finished() {
                Some(Ok(clip)) => Some(RecordingStep::VoiceReview(clip)),
                Some(Err(error)) => {
                    self.failures
                        .insert(key.to_string(), format!("Not recorded: {error}"));
                    None
                }
                None => {
                    ui.ctx().request_repaint_after(Duration::from_millis(100));
                    let (mut stop, mut cancel) = (false, false);
                    ui.horizontal(|ui| {
                        ui.label(RichText::new("●").color(palette.failure));
                        ui.label(audio::clock(recording.elapsed()));
                        let (meter, _) =
                            ui.allocate_exact_size(egui::vec2(140.0, 6.0), egui::Sense::hover());
                        ui.painter().rect_filled(meter, 3.0, palette.field);
                        let mut level = meter;
                        level.max.x =
                            meter.left() + meter.width() * (recording.level() * 3.0).min(1.0);
                        ui.painter().rect_filled(level, 3.0, palette.accent);
                        stop = ui.button("Stop").clicked();
                        cancel = ui.button("Cancel").clicked();
                    });
                    if stop {
                        recording.stop();
                    }
                    (!cancel).then_some(RecordingStep::Voice(recording))
                }
            },
            RecordingStep::VoiceReview(clip) => {
                let playing = self
                    .audio
                    .sound()
                    .is_some_and(|sound| sound.key == playback && sound.playing);
                let (mut play, mut post, mut discard) = (false, false, false);
                ui.horizontal(|ui| {
                    play = ui
                        .button(if playing { "⏸" } else { "▶" })
                        .on_hover_text("Listen before sending")
                        .clicked();
                    ui.label(format!("Voice message, {}", audio::clock(clip.length)));
                    let button = egui::Button::new(RichText::new("Send").color(palette.on_accent))
                        .fill(palette.accent)
                        .corner_radius(14.0);
                    post = ui.add(button).clicked();
                    discard = ui.button("Discard").clicked();
                });
                if play && !self.audio.toggle(&playback) {
                    let _ = self.audio.play(&playback, "voice.wav", clip.wav.clone());
                }
                if post || discard {
                    self.audio.stop();
                }
                if post {
                    Some(RecordingStep::Preparing(
                        "Preparing the voice message…",
                        voice::prepare(clip.wav.clone(), transcribe::hints(&conversation.members)),
                    ))
                } else {
                    (!discard).then_some(RecordingStep::VoiceReview(clip))
                }
            }
            RecordingStep::Video(recording, preview) => match recording.finished() {
                Some(Ok(clip)) => {
                    let last = Preview::of(ui.ctx(), &clip.last);
                    Some(RecordingStep::VideoReview(clip, last))
                }
                Some(Err(error)) => {
                    self.failures
                        .insert(key.to_string(), format!("Not recorded: {error}"));
                    None
                }
                None => {
                    ui.ctx().request_repaint_after(Duration::from_millis(50));
                    let shown = preview.as_ref().map_or(0, |preview| preview.number);
                    let preview = recording
                        .frame(shown)
                        .map(|frame| Preview::of(ui.ctx(), &frame))
                        .or(preview);
                    if let Some(preview) = &preview {
                        preview.show(ui);
                    }
                    let (mut stop, mut cancel) = (false, false);
                    ui.horizontal(|ui| {
                        if let Some(elapsed) = recording.elapsed() {
                            ui.label(RichText::new("●").color(palette.failure));
                            ui.label(audio::clock(elapsed));
                            stop = ui.button("Stop").clicked();
                        } else {
                            ui.spinner();
                            ui.label("Opening the camera…");
                        }
                        cancel = ui.button("Cancel").clicked();
                    });
                    if stop {
                        recording.stop();
                    }
                    (!cancel).then_some(RecordingStep::Video(recording, preview))
                }
            },
            RecordingStep::VideoReview(clip, last) => {
                last.show(ui);
                let (mut play, mut post, mut discard) = (false, false, false);
                ui.horizontal(|ui| {
                    play = ui
                        .button("▶")
                        .on_hover_text("Watch it in your video player before sending")
                        .clicked();
                    ui.label(format!("Video message, {}", audio::clock(clip.length)));
                    let button = egui::Button::new(RichText::new("Send").color(palette.on_accent))
                        .fill(palette.accent)
                        .corner_radius(14.0);
                    post = ui.add(button).clicked();
                    discard = ui.button("Discard").clicked();
                });
                if play {
                    self.fetching.push(Fetching {
                        conversation: key.to_string(),
                        work: Work::Opening {
                            reply: (self.file_opener)(video::NAME.into(), clip.mp4.to_vec()),
                            name: video::NAME.into(),
                        },
                    });
                }
                if post {
                    Some(RecordingStep::Preparing(
                        "Preparing the video message…",
                        video::prepare(clip.mp4, transcribe::hints(&conversation.members)),
                    ))
                } else {
                    (!discard).then_some(RecordingStep::VideoReview(clip, last))
                }
            }
            RecordingStep::Preparing(doing, preparing) => match preparing.try_recv() {
                Ok(Ok(prepared)) => {
                    let draft = self.drafts.entry(key.to_string()).or_default();
                    let typed = draft.trim().to_string();
                    *draft = match (typed.is_empty(), prepared.transcript.is_empty()) {
                        (true, _) => prepared.transcript,
                        (false, true) => typed,
                        (false, false) => format!("{typed}\n\n{}", prepared.transcript),
                    };
                    if let Some(state) = self.replying.get_mut(key) {
                        state.attachments.push(prepared.file);
                    }
                    send = true;
                    None
                }
                Ok(Err(error)) => {
                    self.failures
                        .insert(key.to_string(), format!("Not sent: {error}"));
                    None
                }
                Err(TryRecvError::Empty) => {
                    ui.ctx().request_repaint_after(Duration::from_millis(150));
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new(doing).size(12.0).color(palette.secondary));
                    });
                    Some(RecordingStep::Preparing(doing, preparing))
                }
                Err(TryRecvError::Disconnected) => None,
            },
        };
        if next.as_ref().map(std::mem::discriminant) != Some(shown) {
            ui.ctx()
                .request_discard("the recording moved to its next step");
            ui.ctx().request_repaint();
        }
        if let Some(state) = self.replying.get_mut(key) {
            state.recording = next;
        }
        send
    }

    fn composer(&mut self, ui: &mut Ui, conversation: &Conversation, account: Option<&Account>) {
        let palette = self.palette;
        let key = conversation.key.clone();
        if let Some(error) = self.failures.get(&key) {
            let mut retry = false;
            ui.horizontal(|ui| {
                ui.label(RichText::new(error).size(12.0).color(palette.failure));
                if self.retry.contains_key(&key)
                    && !self.sending.contains_key(&key)
                    && ui.small_button("Retry").clicked()
                {
                    retry = true;
                }
            });
            if retry && let Some(draft) = self.retry.remove(&key) {
                self.failures.remove(&key);
                self.hold_reply(key.clone(), draft, Duration::ZERO);
            }
            ui.add_space(4.0);
        }
        if let Some(fetching) = self
            .fetching
            .iter()
            .find(|fetching| fetching.conversation == key)
        {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(
                    RichText::new(fetching.work.doing())
                        .size(12.0)
                        .color(palette.secondary),
                );
            });
            ui.add_space(4.0);
        }
        if let Some(reacting) = &self.reacting
            && reacting.conversation == key
        {
            let mut undo = false;
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new(format!("Reacted {}", reacting.emoji))
                        .font(fonts::written(12.0))
                        .color(palette.secondary),
                );
                let link =
                    egui::Button::new(RichText::new("Undo").size(12.0).color(palette.accent))
                        .frame(false);
                undo = ui.add(link).clicked();
            });
            if undo {
                self.reacting = None;
            }
            ui.add_space(4.0);
        }
        let sending = self.sending.contains_key(&key);
        let waiting = self.sending.get(&key).and_then(Held::waiting);
        let mut unsend = false;
        let state = self.replying.entry(key.clone()).or_default();
        if let Some(picking) = &state.picking {
            match picking.try_recv() {
                Ok(files) => {
                    state.attachments.extend(files);
                    state.picking = None;
                }
                Err(TryRecvError::Empty) => {
                    ui.ctx().request_repaint_after(Duration::from_millis(200))
                }
                Err(TryRecvError::Disconnected) => state.picking = None,
            }
        }
        if let Some(target) = &state.target {
            let mut cancel = false;
            ui.horizontal(|ui| {
                let sender = target.from.as_ref().map_or("someone".into(), Person::short);
                let snippet: String = target
                    .text
                    .split_whitespace()
                    .take(12)
                    .collect::<Vec<_>>()
                    .join(" ");
                ui.add(
                    egui::Label::new(
                        RichText::new(format!("Replying to {sender}: {snippet}"))
                            .size(12.0)
                            .color(palette.secondary),
                    )
                    .truncate(),
                );
                cancel = ui
                    .small_button("✕")
                    .on_hover_text("Reply to the latest message instead")
                    .clicked();
            });
            if cancel {
                state.target = None;
            }
        }
        let recipients: Vec<Person> = account
            .map(|account| {
                let draft =
                    zirbe_store::reply(conversation, account, String::new(), state.target.as_ref());
                draft.to.into_iter().chain(draft.cc).collect()
            })
            .unwrap_or_default();
        let mut remove = None;
        let mut undo = false;
        let kept: Vec<&Person> = recipients
            .iter()
            .filter(|person| !state.removed.iter().any(|gone| gone.is(&person.address)))
            .collect();
        let row = ui.spacing().interact_size.y + ui.spacing().item_spacing.y;
        let rows = if state.all_recipients { 8.0 } else { 2.0 };
        let chips = egui::ScrollArea::vertical()
            .id_salt(("recipients", &key))
            .max_height(rows * row)
            .auto_shrink([false, true])
            .show(ui, |ui| {
                ui.horizontal_wrapped(|ui| {
                    ui.label(RichText::new("To").size(12.0).color(palette.secondary));
                    for person in &kept {
                        let chip = egui::Button::new(
                            RichText::new(format!("{} ✕", person.short()))
                                .size(12.0)
                                .color(palette.text),
                        )
                        .fill(palette.field)
                        .corner_radius(10.0);
                        if ui
                            .add(chip)
                            .on_hover_text(format!(
                                "Leave {} out of this reply",
                                shown_address(&person.address)
                            ))
                            .clicked()
                        {
                            remove = Some((*person).clone());
                        }
                    }
                });
            });
        let overflows = chips.content_size.y > chips.inner_rect.height() + 1.0;
        if overflows || state.all_recipients || !state.removed.is_empty() {
            ui.horizontal(|ui| {
                if overflows || state.all_recipients {
                    let label = if state.all_recipients {
                        "Show fewer".to_string()
                    } else {
                        format!("Show all {} people", kept.len())
                    };
                    let toggle =
                        egui::Button::new(RichText::new(label).size(12.0).color(palette.accent))
                            .frame(false);
                    if ui.add(toggle).clicked() {
                        state.all_recipients = !state.all_recipients;
                    }
                }
                if let Some(last) = state.removed.last() {
                    let link = egui::Button::new(
                        RichText::new(format!("Undo removing {}", last.short()))
                            .size(12.0)
                            .color(palette.accent),
                    )
                    .frame(false);
                    undo = ui.add(link).clicked();
                }
            });
        }
        if let Some(person) = remove {
            state.removed.push(person);
        }
        if undo {
            state.removed.pop();
        }
        let mut drop_file = None;
        if !state.attachments.is_empty() {
            ui.horizontal_wrapped(|ui| {
                for (index, file) in state.attachments.iter().enumerate() {
                    if ui
                        .small_button(format!("📎 {} ✕", file.name))
                        .on_hover_text("Remove")
                        .clicked()
                    {
                        drop_file = Some(index);
                    }
                }
            });
            if files::size(&state.attachments) > files::LARGE {
                ui.label(
                    RichText::new(
                        "These attachments come to more than 25 MB; many mail servers refuse that.",
                    )
                    .size(12.0)
                    .color(palette.failure),
                );
            }
        }
        if let Some(index) = drop_file {
            state.attachments.remove(index);
        }
        let mut send = false;
        let mut record = false;
        let mut film = false;
        let mut pick = false;
        if self
            .replying
            .get(&key)
            .is_some_and(|state| state.recording.is_some())
        {
            send = self.recording_bar(ui, &key, conversation);
        } else {
            let editor_id = egui::Id::unique(("composer", &key));
            let focused = ui.ctx().memory(|memory| memory.has_focus(editor_id));
            let enter = focused
                && ui.input_mut(|input| {
                    let before = input.events.len();
                    input.events.retain(|event| {
                        !matches!(
                            event,
                            egui::Event::Key { key: Key::Enter, pressed: true, modifiers, .. }
                                if modifiers.is_none()
                        )
                    });
                    input.events.len() != before
                });
            ui.horizontal(|ui| {
                let draft = self.drafts.entry(key.clone()).or_default();
                let ready = !draft.trim().is_empty() && !sending && account.is_some();
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let button = egui::Button::new(RichText::new("Send").color(palette.on_accent))
                        .fill(palette.accent)
                        .corner_radius(14.0)
                        .min_size(egui::vec2(64.0, 30.0));
                    if ui.add_enabled(ready, button).clicked() {
                        send = true;
                    }
                    if let Some(left) = waiting {
                        unsend = ui
                            .small_button(format!("Undo ({}s)", left.as_secs() + 1))
                            .on_hover_text("Keep the message here instead of sending it")
                            .clicked();
                    } else if sending {
                        ui.spinner();
                    }
                    record = ui
                        .add_enabled(!sending && account.is_some(), egui::Button::new("🎤"))
                        .on_hover_text("Record a voice message")
                        .clicked();
                    if cfg!(target_os = "linux") {
                        film = ui
                            .add_enabled(!sending && account.is_some(), egui::Button::new("🎥"))
                            .on_hover_text("Record a video message")
                            .clicked();
                    }
                    pick = ui
                        .button("📎")
                        .on_hover_text("Attach files, or drop them on the window")
                        .clicked();
                    ui.add(
                        TextEdit::multiline(draft)
                            .id(editor_id)
                            .font(fonts::written_body(ui))
                            .hint_text("Message")
                            .desired_rows(1)
                            .desired_width(ui.available_width())
                            .background_color(palette.field)
                            .margin(Margin::symmetric(10, 7))
                            .interactive(!sending),
                    );
                });
                if enter && ready {
                    send = true;
                }
            });
            ui.label(
                RichText::new("Enter sends, Shift+Enter starts a new line.")
                    .size(10.5)
                    .color(palette.secondary),
            );
        }
        if unsend {
            self.sending.remove(&key);
        }
        let state = self.replying.entry(key.clone()).or_default();
        if pick && state.picking.is_none() {
            state.picking = Some(files::pick());
        }
        if record {
            state.recording = Some(RecordingStep::Voice(voice::Recording::start()));
        }
        if film {
            match video::Recording::start() {
                Ok(recording) => state.recording = Some(RecordingStep::Video(recording, None)),
                Err(error) => {
                    self.failures
                        .insert(key.clone(), format!("Not recorded: {error}"));
                }
            }
        }
        if send && let Some(account) = account {
            let body = self.drafts.get(&key).cloned().unwrap_or_default();
            let mut draft = zirbe_store::reply(
                conversation,
                account,
                body.trim().to_string(),
                state.target.as_ref(),
            );
            let kept = |people: Vec<Person>| -> Vec<Person> {
                people
                    .into_iter()
                    .filter(|person| !state.removed.iter().any(|gone| gone.is(&person.address)))
                    .collect()
            };
            draft.to = kept(draft.to);
            draft.cc = kept(draft.cc);
            draft.attachments = state.attachments.clone();
            if draft.to.is_empty() && draft.cc.is_empty() {
                self.failures.insert(
                    key,
                    "Not sent. Everyone has been left out of this reply.".into(),
                );
                return;
            }
            self.failures.remove(&key);
            self.retry.remove(&key);
            self.hold_reply(key, draft, self.settings.undo_delay());
        }
    }

    fn hold_reply(&mut self, conversation: String, draft: Draft, delay: Duration) {
        let held = Held::new(draft, delay, self.source.mail());
        self.sending.insert(conversation, held);
    }

    fn new_pane(&mut self, ui: &mut Ui, conversations: &Arc<Vec<Conversation>>) {
        let accounts = self.source.mail().accounts();
        if self
            .known
            .as_ref()
            .is_none_or(|(from, _)| !ptr::eq(from.as_ptr(), Arc::as_ptr(conversations)))
        {
            let known = people::known(conversations, self.contacts.people(), &accounts);
            self.known = Some((Arc::downgrade(conversations), known));
        }
        let known = self
            .known
            .as_ref()
            .map_or(&[][..], |(_, people)| people.as_slice());
        let palette = self.palette;
        let Pane::New(composer) = &mut self.pane else {
            return;
        };
        match composer.show(
            ui,
            self.source.mail(),
            &accounts,
            known,
            &palette,
            self.settings.undo_delay(),
        ) {
            composer::Outcome::Open => {}
            composer::Outcome::Closed => {
                if self.in_role(Role::Drafts) {
                    self.selected = None;
                }
                self.pane = Pane::Conversation;
            }
            composer::Outcome::Sent { subject } => {
                let fresh = self.conversations();
                self.selected = fresh
                    .iter()
                    .filter(|c| subject.is_empty() || c.title == subject)
                    .filter(|c| c.messages.iter().any(|m| m.uid == 0))
                    .max_by_key(|c| c.latest())
                    .map(|c| c.key.clone());
                self.pane = Pane::Conversation;
            }
        }
    }

    fn suggestions(&mut self) -> Suggestions {
        let accounts = self.source.mail().accounts();
        let judged = self.judged();
        Suggestions::new(&judged.source, &judged.view, &judged.trust, &accounts)
    }

    fn set_up(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        let fetched = !matches!(self.source.mail().status(), Status::Syncing);
        if fetched && self.setup.as_ref().is_some_and(Setup::waiting) {
            let found = self.suggestions();
            if let Some(setup) = &mut self.setup {
                setup.review(found);
            }
        }
        let Some(setup) = &mut self.setup else {
            return;
        };
        match setup.show(ui, &palette) {
            setup::Outcome::Open => {}
            setup::Outcome::Review => {
                setup.wait();
                ui.ctx().request_repaint();
            }
            setup::Outcome::Done(chosen) => self.finish_setup(chosen),
        }
    }

    fn finish_setup(&mut self, chosen: Chosen) {
        for (address, name) in &chosen.people {
            match name {
                Some(name) => self.settings.accept_name(address, name),
                None => {
                    let _ = self.settings.know(address);
                }
            }
        }
        for domain in &chosen.domains {
            let _ = self.settings.know(domain);
        }
        self.settings.setup_done = true;
        self.settings.save();
        self.rejudge = true;
        self.setup = None;
        if chosen.junk.is_empty() {
            return;
        }
        let conversations = self.conversations();
        let mut moved = Vec::new();
        let mut blocked = BTreeSet::new();
        for junked in chosen.junk {
            let Some(conversation) = conversations
                .iter()
                .find(|conversation| conversation.key == junked.conversation)
            else {
                continue;
            };
            if let Some(sender) = junked.block {
                blocked.insert((conversation.account.clone(), sender));
            }
            moved.push(conversation.clone());
        }
        let mail = self.source.mail();
        mail.change(&moved, &Scope::AllInboxes, Change::Junk);
        for (account, sender) in blocked {
            mail.block(&account, &sender, true);
        }
    }

    fn settings_window(&mut self, ctx: &egui::Context) {
        if !self.settings_open {
            return;
        }
        let palette = self.palette;
        let mut open = true;
        let mut sign_out = None;
        let mut settings = self.settings.clone();
        let height = ctx.content_rect().height() - SETTINGS_MARGIN;
        egui::Window::new("Settings")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(460.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ScrollArea::vertical()
                    .max_height(height)
                    .min_scrolled_height(height)
                    .show(ui, |ui| {
                        ui.label(RichText::new("Reading").strong().color(palette.text));
                        ui.horizontal(|ui| {
                            if ui.button("People and Sites…").clicked() {
                                self.people_open = true;
                            }
                            if ui.button("Run Setup Again").clicked() {
                                self.setup = Some(Setup::default());
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label("HTML email opens");
                            for choice in HtmlOpens::ALL {
                                ui.radio_value(&mut settings.html_opens, choice, choice.label());
                            }
                        });
                        ui.horizontal_wrapped(|ui| {
                            ui.label("Images");
                            for choice in ImagesFrom::ALL {
                                ui.radio_value(&mut settings.images, choice, choice.label());
                            }
                        });
                        ui.checkbox(&mut settings.links_as_addresses, "Show links as their addresses")
                            .on_hover_text("Write each link in an email as the site and path it goes to, in place of the sender's words");
                        ui.checkbox(&mut settings.notify, "New mail notifications");
                        ui.add_enabled_ui(settings.notify, |ui| {
                            self.notify_rules(ui, &mut settings);
                        });
                        ui.horizontal(|ui| {
                            ui.label("Undo send");
                            let label = |seconds: u8| match seconds {
                                0 => "Off".to_string(),
                                seconds => format!("{seconds} seconds"),
                            };
                            egui::ComboBox::from_id_salt("undo send")
                                .selected_text(label(settings.undo_seconds))
                                .show_ui(ui, |ui| {
                                    for seconds in [0, 5, 10, 20] {
                                        ui.selectable_value(&mut settings.undo_seconds, seconds, label(seconds));
                                    }
                                });
                        });
                        ui.horizontal(|ui| {
                            ui.label("Preview");
                            let names = ["None", "1 line", "2 lines", "3 lines"];
                            egui::ComboBox::from_id_salt("preview")
                                .selected_text(names[usize::from(settings.preview.min(3))])
                                .show_ui(ui, |ui| {
                                    for (lines, name) in names.iter().enumerate() {
                                        ui.selectable_value(&mut settings.preview, lines as u8, *name);
                                    }
                                });
                        });
                        ui.checkbox(&mut settings.show_all_senders, "Show all senders together")
                            .on_hover_text("List conversations from known and unknown senders together, without the choice between Known and Unknown");
                        ui.label(
                            RichText::new("Zirbe draws the newest designed email, such as a newsletter or a receipt, in its own bubble as the sender laid it out, and other messages as text. A text bubble shows only the plain-text version; Web View opens the message beside the conversation. Loading remote images can let a sender know you opened the message and roughly where you are, so by default they load only from known senders, image senders and image sites, which People and Sites lists.")
                                .size(11.0)
                                .color(palette.secondary),
                        );
                        ui.add_space(8.0);
                        ui.separator();
                        ui.label(RichText::new("Voice messages").strong().color(palette.text));
                        if transcribe::setup().is_some() {
                            ui.label(
                                RichText::new("Voice messages are transcribed on this computer, and the transcript is sent as the message's text.")
                                    .size(11.0)
                                    .color(palette.secondary),
                            );
                        } else if let Some(install) = transcribe::INSTALL {
                            ui.label(
                                RichText::new("Voice messages are sent without a transcript. To transcribe them on this computer, install the speech recognizer and its model:")
                                    .size(11.0)
                                    .color(palette.secondary),
                            );
                            ui.horizontal(|ui| {
                                ui.code(install);
                                if ui.small_button("Copy").clicked() {
                                    ui.ctx().copy_text(install.to_string());
                                }
                            });
                        } else {
                            ui.label(
                                RichText::new("Voice messages are sent without a transcript.")
                                    .size(11.0)
                                    .color(palette.secondary),
                            );
                        }
                        ui.add_space(8.0);
                        ui.separator();
                        ui.label(RichText::new("Accounts").strong().color(palette.text));
                        for account in self.source.mail().accounts() {
                            self.account_section(ui, &account, &mut sign_out);
                            ui.separator();
                        }
                        if let Source::Live(store) = &self.source {
                            if self.adding_account {
                                if let Outcome::SignedIn = self.sign_in.show(ui, store, &palette) {
                                    self.adding_account = false;
                                }
                            } else if ui.button("Add Account").clicked() {
                                self.adding_account = true;
                            }
                        }
                        ui.add_space(6.0);
                        ui.label(
                            RichText::new("Passwords stay in this computer's keyring. Mail is fetched only from your own servers.")
                                .size(11.0)
                                .color(palette.secondary),
                        );
                    });
            });
        if let (Some(account), Source::Live(store)) = (sign_out, &self.source) {
            if matches!(&self.scope, Scope::Mailbox { account: key, .. } if *key == account.key()) {
                self.scope = Scope::AllInboxes;
                self.selected = None;
            }
            store.sign_out(&account);
        }
        if settings != self.settings {
            settings.save();
            self.settings = settings;
            self.rejudge = true;
        }
        self.settings_open = open && self.setup.is_none();
    }

    fn people_window(&mut self, ctx: &egui::Context) {
        if !self.people_open {
            return;
        }
        let palette = self.palette;
        let mut open = true;
        let mut settings = self.settings.clone();
        let mut blocked = Vec::new();
        for account in self.source.mail().accounts() {
            let key = account.key();
            for address in self.source.mail().blocked(&key) {
                blocked.push(Blocked {
                    account: key.clone(),
                    label: account.address.clone(),
                    address,
                });
            }
        }
        let mut unblocking = None;
        let height = ctx.content_rect().height() - SETTINGS_MARGIN;
        egui::Window::new("People and Sites")
            .open(&mut open)
            .collapsible(false)
            .resizable(false)
            .default_width(460.0)
            .anchor(egui::Align2::CENTER_CENTER, egui::vec2(0.0, 0.0))
            .show(ctx, |ui| {
                ScrollArea::vertical()
                    .max_height(height)
                    .min_scrolled_height(height)
                    .show(ui, |ui| {
                        unblocking = self.people.show(ui, &palette, &mut settings, &blocked);
                    });
            });
        if let Some(line) = unblocking {
            self.source
                .mail()
                .block(&line.account, &line.address, false);
        }
        if settings != self.settings {
            settings.save();
            self.settings = settings;
            self.rejudge = true;
        }
        self.people_open = open;
    }

    fn notify_rules(&self, ui: &mut Ui, settings: &mut Settings) {
        let palette = self.palette;
        ui.horizontal(|ui| {
            ui.add_space(12.0);
            ui.vertical(|ui| {
                ui.label(RichText::new("Notify me about").color(palette.text));
                egui::Grid::new("notify kinds")
                    .num_columns(4)
                    .spacing([8.0, 4.0])
                    .show(ui, |ui| {
                        for (index, kind) in Kind::ALL.into_iter().enumerate() {
                            ui.label(kind.label());
                            let mut who = settings.who(kind);
                            egui::ComboBox::from_id_salt(("notify kind", index))
                                .selected_text(who.label())
                                .width(90.0)
                                .show_ui(ui, |ui| {
                                    for choice in
                                        [Who::Everyone, Who::Known, Who::Favorites, Who::Nobody]
                                    {
                                        ui.selectable_value(&mut who, choice, choice.label());
                                    }
                                });
                            settings.set_who(kind, who);
                            if index % 2 == 1 {
                                ui.end_row();
                            }
                        }
                    });
                ui.label(
                    RichText::new("Known senders and Favorites are kept in People and Sites.")
                        .size(11.0)
                        .color(palette.secondary),
                );
            });
        });
    }

    fn account_section(&mut self, ui: &mut Ui, account: &Account, sign_out: &mut Option<Account>) {
        let palette = self.palette;
        let key = account.key();
        let live = matches!(self.source, Source::Live(_));
        ui.horizontal(|ui| {
            let (spot, _) = ui.allocate_exact_size(egui::vec2(12.0, 12.0), egui::Sense::hover());
            ui.painter()
                .circle_filled(spot.center(), 5.0, palette::account(account.colour));
            ui.label(RichText::new(&account.address).strong().color(palette.text));
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if live && ui.button("Sign Out").clicked() {
                    *sign_out = Some(account.clone());
                }
            });
        });
        ui.label(
            RichText::new(format!(
                "{}:{}  ·  {}:{}",
                account.imap_host, account.imap_port, account.smtp_host, account.smtp_port
            ))
            .size(11.5)
            .color(palette.secondary),
        );
        let mut changed = account.clone();
        ui.horizontal(|ui| {
            ui.label("Label");
            let label = self
                .labels
                .entry(key.clone())
                .or_insert_with(|| account.label.clone());
            if ui
                .add(
                    TextEdit::singleline(label)
                        .hint_text(account.address.as_str())
                        .desired_width(200.0),
                )
                .changed()
            {
                changed.label = label.clone();
            }
        });
        ui.horizontal(|ui| {
            ui.label("Other addresses");
            let aliases = self
                .aliases
                .entry(key.clone())
                .or_insert_with(|| account.aliases.join(", "));
            if ui
                .add(
                    TextEdit::singleline(aliases)
                        .hint_text("hello@example.com, …")
                        .desired_width(260.0),
                )
                .changed()
            {
                changed.aliases = aliases
                    .split([',', ' ', ';'])
                    .map(str::trim)
                    .filter(|address| address.contains('@'))
                    .map(str::to_lowercase)
                    .collect();
            }
        });
        ui.horizontal(|ui| {
            ui.label("Colour");
            for (index, colour) in palette::ACCOUNTS.iter().enumerate() {
                let (spot, response) =
                    ui.allocate_exact_size(egui::vec2(20.0, 20.0), egui::Sense::click());
                ui.painter().circle_filled(spot.center(), 7.0, *colour);
                if account.colour == Some(index as u8) {
                    ui.painter().circle_stroke(
                        spot.center(),
                        9.5,
                        egui::Stroke::new(2.0, palette.text),
                    );
                }
                if response
                    .on_hover_text(palette::ACCOUNT_NAMES[index])
                    .clicked()
                {
                    changed.colour = Some(index as u8);
                }
            }
        });
        if changed != *account {
            self.source.mail().update_account(changed);
        }
        if self.source.mail().locked(&key) {
            ui.label(
                RichText::new("Password needed: the server refused the saved password.")
                    .size(12.0)
                    .color(palette.failure),
            );
            let entry = self.reauth.entry(key.clone()).or_default();
            if let Some(reply) = &entry.1
                && let Some(result) = arrived(reply, ui.ctx())
            {
                entry.1 = None;
                match result {
                    Ok(()) => entry.0.clear(),
                    Err(error) => entry.2 = Some(error),
                }
            }
            let mut start = false;
            ui.horizontal(|ui| {
                ui.add(
                    TextEdit::singleline(&mut entry.0)
                        .password(true)
                        .hint_text("Password or app password")
                        .desired_width(200.0),
                );
                start = ui
                    .add_enabled(
                        entry.1.is_none() && !entry.0.trim().is_empty(),
                        egui::Button::new("Sign In Again"),
                    )
                    .clicked();
                if entry.1.is_some() {
                    ui.spinner();
                }
            });
            if let Some(error) = &entry.2 {
                ui.label(RichText::new(error).size(12.0).color(palette.failure));
            }
            if start && let Source::Live(store) = &self.source {
                entry.2 = None;
                entry.1 = Some(store.sign_in_again(&key, entry.0.trim().to_string()));
            }
        }
    }

    fn welcome(&mut self, ui: &mut Ui) {
        let palette = self.palette;
        egui::CentralPanel::default()
            .frame(Frame::new().fill(palette.canvas))
            .show(ui, |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space((ui.available_height() / 2.0 - 220.0).max(24.0));
                    ui.label(RichText::new("Zirbe").size(26.0).strong().color(palette.text));
                    ui.add_space(8.0);
                    ui.set_max_width(460.0);
                    ui.label(
                        RichText::new("Email that reads like a conversation. Sign in with your email account; Zirbe talks only to your own mail servers.")
                            .color(palette.secondary),
                    );
                    ui.add_space(18.0);
                    ui.allocate_ui_with_layout(
                        egui::vec2(ui.available_width().min(460.0), 0.0),
                        Layout::top_down(Align::Min),
                        |ui| {
                            if let Source::Live(store) = &self.source {
                                self.sign_in.show(ui, store, &palette);
                            }
                        },
                    );
                });
            });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut Ui, frame: &mut eframe::Frame) {
        #[cfg(target_os = "linux")]
        crate::activation::track(frame);
        #[cfg(not(target_os = "linux"))]
        let _ = frame;
        let ctx = ui.ctx().clone();
        #[cfg(feature = "screenshot")]
        if let Some(screenshot) = &mut self.screenshot {
            screenshot.tick(&ctx);
        }
        #[cfg(feature = "screenshot")]
        if let Some(title) = self.screenshot_opening.take() {
            self.open_for_screenshot(&title);
        }
        self.raise(&ctx);
        if self.setup.is_none() {
            self.shortcuts(&ctx);
        }
        self.poll_sending(&ctx);
        self.poll_fetching(&ctx);
        self.poll_thumbs(&ctx);
        self.poll_audio(&ctx);
        self.poll_hearing(&ctx);
        self.poll_reactions(&ctx);
        if !matches!(self.source, Source::Demo(_)) && self.contacts.poll(&ctx) {
            self.known = None;
            self.rejudge = true;
        }
        let needs_account = match &self.source {
            Source::Live(store) => {
                store.accounts().is_empty() && matches!(store.status(), Status::NoAccounts)
            }
            Source::Demo(_) => false,
        };
        if needs_account {
            self.welcome(ui);
            return;
        }
        let conversations = self.conversations();
        self.search_kept(&ctx);
        self.update_matches(&conversations);
        self.news(&ctx);
        if self.setup.is_some() {
            self.set_up(ui);
            return;
        }
        self.keys(&ctx, &conversations);
        let dropped = files::dropped(&ctx);
        if !dropped.is_empty() {
            match &mut self.pane {
                Pane::New(composer) => composer.attach(dropped),
                Pane::Conversation => {
                    if let Some(key) = &self.selected {
                        let state = self.replying.entry(key.clone()).or_default();
                        state.picking = Some(files::read_dropped(dropped, state.picking.take()));
                    }
                }
            }
        }
        self.sidebar(ui, &conversations);
        match self.pane {
            Pane::Conversation if self.picked.len() > 1 => self.several(ui, &conversations),
            Pane::Conversation => self.conversation_pane(ui, &conversations),
            Pane::New(_) => self.new_pane(ui, &conversations),
        }
        self.settings_window(&ctx);
        self.people_window(&ctx);
        self.confirm_window(&ctx);
        self.block_window(&ctx);
        self.link_window(&ctx);
        self.file_window(&ctx);
        self.unsubscribe_step(&ctx);
        self.empty_window(&ctx);
        self.sweep_window(&ctx);
    }

    #[cfg(target_os = "linux")]
    fn on_exit(&mut self) {
        crate::activation::release();
    }
}

fn alert_menu(ui: &mut Ui, alert: Alert) -> Option<Change> {
    let mut chosen = None;
    ui.menu_button("Notifications", |ui| {
        for (choice, label) in [
            (Alert::Default, "Default"),
            (Alert::Always, "Always notify"),
            (Alert::Mute, "Mute"),
        ] {
            if ui.selectable_label(alert == choice, label).clicked() {
                chosen = Some(Change::Alert(choice));
                ui.close();
            }
        }
    });
    chosen
}

fn badged(
    accounts: &[Account],
    conversations: &[Conversation],
    settings: &Settings,
    trust: &Trust,
) -> u32 {
    let mut count = 0;
    for conversation in conversations
        .iter()
        .filter(|conversation| !conversation.likely_junk)
    {
        let account = accounts
            .iter()
            .find(|account| account.key() == conversation.account);
        for message in conversation.own_messages() {
            let address = message
                .from
                .as_ref()
                .map(|from| from.address.to_lowercase());
            let mine = address
                .as_deref()
                .is_some_and(|address| account.is_some_and(|account| account.owns(address)));
            if message.mailbox == INBOX
                && !message.seen
                && message.reaction.as_deref() != Some("")
                && !mine
                && settings.notifies(
                    &message.kinds,
                    address.as_deref(),
                    conversation.alert,
                    address
                        .as_deref()
                        .is_some_and(|address| trust.knows(address)),
                )
            {
                count += 1;
            }
        }
    }
    count
}

/// The message Web View opens on when the conversation opens, under "Open
/// HTML email in Web View": the newest message, if it has HTML. Reactions and
/// meeting answers are not messages the reader would open.
fn opens_in_web_view(conversation: &Conversation) -> Option<&Message> {
    conversation
        .own_messages()
        .iter()
        .rev()
        .find(|message| {
            message.reaction.is_none() && !message.invite.as_ref().is_some_and(Invite::is_answer)
        })
        .filter(|message| message.html && message.designed)
}

fn in_web_bubble(conversation: &Conversation) -> Option<&Message> {
    opens_in_web_view(conversation).filter(|message| message.invite.is_none())
}

fn conversation_of<'a>(
    conversations: &'a [Conversation],
    arrival: &Arrival,
) -> Option<&'a Conversation> {
    let id = arrival.message_id.as_ref()?;
    conversations.iter().find(|conversation| {
        conversation.account == arrival.account
            && conversation
                .copies
                .iter()
                .any(|copy| copy.message_id.as_ref() == Some(id))
    })
}

fn alert_for(conversations: &[Conversation], arrival: &Arrival) -> Alert {
    conversation_of(conversations, arrival)
        .map_or(Alert::Default, |conversation| conversation.alert)
}

fn block_offer(
    conversations: &[Conversation],
    trust: &Trust,
    accounts: &[Account],
) -> Option<Person> {
    let starters: Vec<&Person> = conversations
        .iter()
        .map(|conversation| {
            conversation
                .own_messages()
                .first()
                .and_then(|message| message.from.as_ref())
        })
        .collect::<Option<_>>()?;
    let first = *starters.first()?;
    let one_account = conversations
        .iter()
        .all(|conversation| conversation.account == conversations[0].account);
    let one_sender = starters
        .iter()
        .all(|starter| starter.address.eq_ignore_ascii_case(&first.address));
    let own = accounts.iter().any(|account| account.owns(&first.address));
    (one_account && one_sender && !own && !trust.knows(&first.address)).then(|| first.clone())
}

fn likely_junk(conversations: &[Conversation], arrival: &Arrival) -> bool {
    conversation_of(conversations, arrival).is_some_and(|conversation| conversation.likely_junk)
}

#[cfg(test)]
mod tests {
    use chrono::Utc;
    use zirbe_store::{
        Account, Alert, Arrival, Conversation, Copy, Kind, Message, Person, Warning,
    };

    use std::collections::BTreeSet;
    use std::sync::Arc;
    use std::time::Duration;

    use eframe::egui::{self, Modifiers};
    use zirbe_store::Draft;

    use super::{
        App, Asking, Attached, Fetching, Origin, Pane, Purpose, Reading, Source, Unsubscribing,
        Work, alert_for, badged, block_offer, favorite_refusal, known_refusal, likely_junk, offers,
        opens_in_web_view,
    };
    use crate::bubbles::Choice;
    use crate::composer::Composer;
    use crate::demo::Demo;
    use crate::file_panel;
    use crate::filter::View;
    use crate::held::Held;
    use crate::link_panel::Act;
    use crate::page::{ImagePolicy, Marks, Page};
    use crate::palette;
    use crate::settings::{HtmlOpens, Settings, Who};
    use crate::setup::{Chosen, Junked, Setup, Suggestions};
    use crate::system::Clock;
    use crate::trust::Trust;
    use crate::web_bubble::{Pressed, Shown, WebBubble};
    use std::cell::RefCell;
    use std::rc::Rc;
    use zirbe_store::{Group, Scope};

    fn conversation(message_id: &str, alert: Alert) -> Conversation {
        Conversation {
            key: message_id.into(),
            account: "me@example.com".into(),
            title: "Hello".into(),
            list: None,
            members: Vec::new(),
            messages: Vec::new(),
            starts_with_context: false,
            unread: 1,
            in_inbox: true,
            flagged: false,
            pinned: false,
            alert,
            known: false,
            likely_junk: false,
            copies: vec![Copy {
                mailbox: "INBOX".into(),
                uid: 1,
                message_id: Some(message_id.into()),
                sender: None,
                seen: false,
                flagged: false,
            }],
        }
    }

    fn started_by(address: &str) -> Conversation {
        holding(vec![unread(address, &[])], Alert::Default)
    }

    #[test]
    fn junk_offers_to_block_one_unknown_sender() {
        let trust = Trust::new(&Settings::default(), &[]);
        let one = [
            started_by("promo@shop.example"),
            started_by("PROMO@shop.example"),
        ];
        assert_eq!(
            block_offer(&one, &trust, &me()).map(|sender| sender.address),
            Some("promo@shop.example".to_string())
        );
        let two = [
            started_by("promo@shop.example"),
            started_by("other@shop.example"),
        ];
        assert_eq!(block_offer(&two, &trust, &me()), None);
        assert_eq!(block_offer(&[], &trust, &me()), None);
        assert_eq!(
            block_offer(&[started_by("me@example.com")], &trust, &me()),
            None
        );
    }

    #[test]
    fn junk_offers_no_block_for_a_known_sender() {
        let mut settings = Settings::default();
        settings.know("promo@shop.example").unwrap();
        let trust = Trust::new(&settings, &[]);
        assert_eq!(
            block_offer(&[started_by("promo@shop.example")], &trust, &me()),
            None
        );
    }

    #[test]
    fn not_junk_is_offered_in_the_junk_folder_and_on_likely_junk() {
        let mut app = demo_app();
        let ordinary = started_by("ana@example.org");
        let mut marked = started_by("promo@shop.example");
        marked.likely_junk = true;
        assert!(!app.offers_not_junk(std::slice::from_ref(&ordinary)));
        assert!(app.offers_not_junk(std::slice::from_ref(&marked)));
        assert!(!app.offers_not_junk(&[ordinary.clone(), marked]));
        assert!(!app.offers_not_junk(&[]));
        let account = app.source.mail().accounts()[0].key();
        app.scope = Scope::Mailbox {
            account,
            name: "Junk".into(),
        };
        assert!(app.offers_not_junk(&[ordinary]));
    }

    #[test]
    fn web_view_opens_on_the_newest_message_only() {
        let mut newsletter = unread("news@example.com", &[]);
        newsletter.html = true;
        newsletter.designed = true;
        let reply = unread("ana@example.com", &[]);
        let mut reaction = unread("ana@example.com", &[]);
        reaction.reaction = Some("👍".into());
        let mut thread = conversation("<a@x>", Alert::Default);
        thread.messages = vec![newsletter.clone(), reaction.clone()];
        assert_eq!(opens_in_web_view(&thread), Some(&newsletter));
        thread.messages = vec![newsletter, reply, reaction];
        assert_eq!(opens_in_web_view(&thread), None);
    }

    #[test]
    fn a_personal_html_note_opens_as_text() {
        let mut note = unread("ana@example.com", &[]);
        note.html = true;
        let mut thread = conversation("<a@x>", Alert::Default);
        thread.messages = vec![note];
        assert_eq!(opens_in_web_view(&thread), None);
    }

    fn arrival(message_id: Option<&str>) -> Arrival {
        Arrival {
            account: "me@example.com".into(),
            message_id: message_id.map(str::to_string),
            sender: "Sender".into(),
            address: None,
            subject: "Hello".into(),
            text: "Hi".into(),
            kinds: Vec::new(),
        }
    }

    fn unread(from: &str, kinds: &[Kind]) -> Message {
        Message {
            junk_tokens: Vec::new(),
            receipt: None,
            arrived: None,
            mailbox: "INBOX".into(),
            uid: 1,
            message_id: None,
            in_reply_to: None,
            references: Vec::new(),
            from: Some(Person {
                name: None,
                address: from.into(),
                claimed: None,
            }),
            to: Vec::new(),
            cc: Vec::new(),
            reply_to: Vec::new(),
            subject: "Hello".into(),
            date: Utc::now(),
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
            kinds: kinds.to_vec(),
        }
    }

    fn holding(messages: Vec<Message>, alert: Alert) -> Conversation {
        let mut conversation = conversation("<a@x>", alert);
        conversation.messages = messages;
        conversation
    }

    fn me() -> Vec<Account> {
        vec![Account {
            address: "me@example.com".into(),
            ..Account::default()
        }]
    }

    #[test]
    fn badge_counts_unread_inbox_mail_that_would_notify() {
        let mut settings = Settings::default();
        settings.set_who(Kind::Newsletters, Who::Nobody);
        let mut seen = unread("a@x.example", &[Kind::PlainText]);
        seen.seen = true;
        let mut archived = unread("a@x.example", &[Kind::PlainText]);
        archived.mailbox = "Archive".into();
        let mut withdrawn = unread("a@x.example", &[Kind::Reactions]);
        withdrawn.reaction = Some(String::new());
        let conversations = [
            holding(
                vec![
                    unread("a@x.example", &[Kind::PlainText]),
                    unread("list@x.example", &[Kind::Newsletters]),
                    unread("me@example.com", &[Kind::PlainText]),
                    seen,
                    archived,
                    withdrawn,
                ],
                Alert::Default,
            ),
            holding(vec![unread("b@x.example", &[Kind::PlainText])], Alert::Mute),
            holding(
                vec![unread("c@x.example", &[Kind::Newsletters])],
                Alert::Always,
            ),
        ];
        assert_eq!(
            badged(
                &me(),
                &conversations,
                &settings,
                &Trust::new(&settings, &[])
            ),
            2
        );
    }

    #[test]
    fn badge_skips_the_context_message_another_conversation_holds() {
        let mut conversation = holding(
            vec![
                unread("a@x.example", &[Kind::PlainText]),
                unread("b@x.example", &[Kind::PlainText]),
            ],
            Alert::Default,
        );
        conversation.starts_with_context = true;
        let settings = Settings::default();
        assert_eq!(
            badged(
                &me(),
                &[conversation],
                &settings,
                &Trust::new(&settings, &[])
            ),
            1
        );
    }

    #[test]
    fn badge_counts_only_known_senders_when_a_kind_is_limited_to_them() {
        let mut settings = Settings::default();
        settings.set_who(Kind::PlainText, Who::Known);
        settings.know("a@x.example").unwrap();
        let conversation = holding(
            vec![
                unread("a@x.example", &[Kind::PlainText]),
                unread("b@x.example", &[Kind::PlainText]),
            ],
            Alert::Default,
        );
        assert_eq!(
            badged(
                &me(),
                &[conversation],
                &settings,
                &Trust::new(&settings, &[])
            ),
            1
        );
    }

    #[test]
    fn a_likely_junk_arrival_does_not_notify() {
        let mut junk = conversation("<a@x>", Alert::Default);
        junk.likely_junk = true;
        let conversations = [junk, conversation("<b@x>", Alert::Default)];
        assert!(likely_junk(&conversations, &arrival(Some("<a@x>"))));
        assert!(!likely_junk(&conversations, &arrival(Some("<b@x>"))));
        assert!(!likely_junk(&conversations, &arrival(Some("<c@x>"))));
        assert!(!likely_junk(&conversations, &arrival(None)));
        let mut elsewhere = conversation("<a@x>", Alert::Default);
        elsewhere.likely_junk = true;
        elsewhere.account = "other@example.com".into();
        assert!(!likely_junk(&[elsewhere], &arrival(Some("<a@x>"))));
    }

    #[test]
    fn badge_leaves_out_likely_junk() {
        let settings = Settings::default();
        let mut junk = holding(
            vec![unread("a@x.example", &[Kind::PlainText])],
            Alert::Default,
        );
        junk.likely_junk = true;
        let kept = holding(
            vec![unread("b@x.example", &[Kind::PlainText])],
            Alert::Default,
        );
        assert_eq!(
            badged(&me(), &[junk, kept], &settings, &Trust::new(&settings, &[])),
            1
        );
    }

    #[test]
    fn alert_for_is_the_conversation_holding_the_message() {
        let conversations = [
            conversation("<a@x>", Alert::Mute),
            conversation("<b@x>", Alert::Always),
        ];
        assert_eq!(
            alert_for(&conversations, &arrival(Some("<b@x>"))),
            Alert::Always
        );
        assert_eq!(
            alert_for(&conversations, &arrival(Some("<a@x>"))),
            Alert::Mute
        );
    }

    #[test]
    fn alert_for_looks_only_in_the_arrivals_account() {
        let mut elsewhere = conversation("<a@x>", Alert::Mute);
        elsewhere.account = "other@example.com".into();
        assert_eq!(
            alert_for(&[elsewhere], &arrival(Some("<a@x>"))),
            Alert::Default
        );
    }

    #[test]
    fn alert_for_is_default_when_no_conversation_holds_it() {
        let conversations = [conversation("<a@x>", Alert::Mute)];
        assert_eq!(
            alert_for(&conversations, &arrival(Some("<c@x>"))),
            Alert::Default
        );
        assert_eq!(alert_for(&conversations, &arrival(None)), Alert::Default);
    }

    fn web_bubble_app(opens: HtmlOpens) -> (App, Conversation) {
        let mut app = demo_app();
        app.settings.html_opens = opens;
        let conversation = app
            .source
            .mail()
            .conversations()
            .iter()
            .find(|conversation| {
                opens_in_web_view(conversation).is_some_and(|message| message.invite.is_none())
            })
            .cloned()
            .expect("a demo conversation ending in HTML mail");
        app.selected = Some(conversation.key.clone());
        (app, conversation)
    }

    fn pane_frame(app: &mut App, ctx: &egui::Context) {
        let conversations = app.source.mail().conversations();
        let window = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 800.0),
            )),
            focused: true,
            ..egui::RawInput::default()
        };
        ctx.run_ui(window, |ui| app.conversation_pane(ui, &conversations))
            .textures_delta
            .clear();
    }

    fn drawn_texts(
        app: &mut App,
        ctx: &egui::Context,
        events: Vec<egui::Event>,
    ) -> Vec<(String, egui::Rect)> {
        fn collect(shape: &egui::Shape, found: &mut Vec<(String, egui::Rect)>) {
            match shape {
                egui::Shape::Vec(shapes) => shapes.iter().for_each(|shape| collect(shape, found)),
                egui::Shape::Text(text) => {
                    found.push((text.galley.text().to_string(), text.visual_bounding_rect()));
                }
                _ => {}
            }
        }
        let conversations = app.source.mail().conversations();
        let window = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 800.0),
            )),
            focused: true,
            events,
            ..egui::RawInput::default()
        };
        let mut output = ctx.run_ui(window, |ui| app.conversation_pane(ui, &conversations));
        output.textures_delta.clear();
        let mut found = Vec::new();
        for clipped in &output.shapes {
            collect(&clipped.shape, &mut found);
        }
        found
    }

    #[test]
    fn a_signature_shows_only_after_a_click_on_its_control() {
        let mut app = demo_app();
        app.selected = Some("books".into());
        let ctx = egui::Context::default();
        let control = |texts: &[(String, egui::Rect)]| {
            let found: Vec<_> = texts
                .iter()
                .filter(|(text, _)| text == "Signature")
                .collect();
            assert_eq!(found.len(), 1, "one message is signed");
            found[0].1.center()
        };
        let shown = |texts: &[(String, egui::Rect)]| {
            texts
                .iter()
                .any(|(text, _)| text.contains("Riverside Book Club"))
        };
        let click = |app: &mut App| {
            for _ in 0..3 {
                drawn_texts(app, &ctx, Vec::new());
            }
            let at = control(&drawn_texts(app, &ctx, Vec::new()));
            let button = |pressed| egui::Event::PointerButton {
                pos: at,
                button: egui::PointerButton::Primary,
                pressed,
                modifiers: Modifiers::NONE,
            };
            drawn_texts(app, &ctx, vec![egui::Event::PointerMoved(at)]);
            drawn_texts(app, &ctx, vec![button(true)]);
            drawn_texts(app, &ctx, vec![button(false)]);
            drawn_texts(app, &ctx, Vec::new())
        };
        assert!(!shown(&drawn_texts(&mut app, &ctx, Vec::new())));
        assert!(shown(&click(&mut app)));
        assert!(!shown(&click(&mut app)));
    }

    #[test]
    fn a_recording_step_that_ends_gives_way_in_the_same_frame() {
        let mut app = demo_app();
        app.selected = Some("books".into());
        let ctx = egui::Context::default();
        let (sender, preparing) = std::sync::mpsc::channel();
        app.replying.entry("books".into()).or_default().recording =
            Some(super::RecordingStep::Preparing("Preparing…", preparing));
        let has = |texts: &[(String, egui::Rect)], wanted: &str| {
            texts.iter().any(|(text, _)| text == wanted)
        };
        assert!(has(&drawn_texts(&mut app, &ctx, Vec::new()), "Preparing…"));
        sender.send(Err("no room".into())).expect("a listener");
        let after = drawn_texts(&mut app, &ctx, Vec::new());
        assert!(has(&after, "Not sent: no room"));
        assert!(ctx.has_requested_repaint());
        assert!(has(&drawn_texts(&mut app, &ctx, Vec::new()), "Send"));
    }

    fn web_key(app: &App) -> Option<String> {
        app.web
            .as_ref()
            .map(|web| crate::bubbles::key_of(&web.borrow().message))
    }

    #[test]
    fn the_newest_html_message_opens_in_a_web_bubble() {
        let (mut app, conversation) = web_bubble_app(HtmlOpens::Bubble);
        pane_frame(&mut app, &egui::Context::default());
        let newest = opens_in_web_view(&conversation).expect("an HTML message");
        assert_eq!(web_key(&app), Some(crate::bubbles::key_of(newest)));
        assert!(app.reading.is_none());
    }

    #[test]
    fn text_and_web_view_settings_make_no_web_bubble() {
        for opens in [HtmlOpens::Text, HtmlOpens::WebView] {
            let (mut app, _) = web_bubble_app(opens);
            pane_frame(&mut app, &egui::Context::default());
            assert!(app.web.is_none(), "{opens:?}");
        }
    }

    #[test]
    fn a_web_bubble_moves_to_newer_mail_unless_maximized() {
        let (mut app, conversation) = web_bubble_app(HtmlOpens::Bubble);
        app.place_web_bubble(&conversation);
        let older = web_key(&app).expect("a web bubble");
        let mut newer = conversation.clone();
        let mut message = opens_in_web_view(&conversation).cloned().expect("HTML");
        message.uid += 1000;
        message.message_id = Some("<newer@example.com>".into());
        message.date += chrono::Duration::minutes(5);
        newer.messages.push(message.clone());
        app.web
            .as_ref()
            .expect("a web bubble")
            .borrow_mut()
            .maximized = true;
        app.place_web_bubble(&newer);
        assert_eq!(web_key(&app), Some(older));
        app.web
            .as_ref()
            .expect("a web bubble")
            .borrow_mut()
            .maximized = false;
        app.place_web_bubble(&newer);
        assert_eq!(web_key(&app), Some(crate::bubbles::key_of(&message)));
    }

    #[test]
    fn leaving_the_conversation_drops_its_web_bubble_and_late_email() {
        let (mut app, conversation) = web_bubble_app(HtmlOpens::Bubble);
        let message = opens_in_web_view(&conversation).cloned().expect("HTML");
        let (send, reply) = std::sync::mpsc::channel();
        app.web = Some(RefCell::new(WebBubble::new(
            &conversation,
            message,
            ImagePolicy::default(),
            reply,
        )));
        let other = app
            .source
            .mail()
            .conversations()
            .iter()
            .find(|other| other.key != conversation.key)
            .cloned()
            .expect("a second conversation");
        app.selected = Some(other.key.clone());
        let ctx = egui::Context::default();
        pane_frame(&mut app, &ctx);
        let _ = send.send(Ok("<p>late</p>".into()));
        pane_frame(&mut app, &ctx);
        assert!(
            app.web
                .as_ref()
                .is_none_or(|web| web.borrow().conversation == other.key)
        );
    }

    #[test]
    fn a_failed_download_is_kept_as_failed() {
        let (mut app, conversation) = web_bubble_app(HtmlOpens::Bubble);
        let message = opens_in_web_view(&conversation).cloned().expect("HTML");
        let (send, reply) = std::sync::mpsc::channel();
        app.web = Some(RefCell::new(WebBubble::new(
            &conversation,
            message,
            ImagePolicy::default(),
            reply,
        )));
        let _ = send.send(Err("gone".into()));
        pane_frame(&mut app, &egui::Context::default());
        let web = app.web.as_ref().expect("a web bubble").borrow();
        assert!(matches!(&web.shown, Shown::Failed(error) if error == "gone"));
    }

    #[test]
    fn a_web_bubble_marks_its_message_read_once_drawn() {
        let (mut app, conversation) = web_bubble_app(HtmlOpens::Bubble);
        let message = opens_in_web_view(&conversation).cloned().expect("HTML");
        assert!(
            !message.seen,
            "the demo's newest HTML message starts unread"
        );
        let place = (message.mailbox.clone(), message.uid);
        let ctx = egui::Context::default();
        let deadline = std::time::Instant::now() + Duration::from_secs(20);
        while !app.marked.1.contains(&place) && std::time::Instant::now() < deadline {
            pane_frame(&mut app, &ctx);
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(app.marked.1.contains(&place));
    }

    #[test]
    fn a_web_bubble_holds_its_place_while_its_email_downloads() {
        let (mut app, conversation) = web_bubble_app(HtmlOpens::Bubble);
        let message = opens_in_web_view(&conversation).cloned().expect("HTML");
        let (_send, reply) = std::sync::mpsc::channel();
        app.web = Some(RefCell::new(WebBubble::new(
            &conversation,
            message.clone(),
            ImagePolicy::default(),
            reply,
        )));
        let place = (message.mailbox.clone(), message.uid);
        let ctx = egui::Context::default();
        for _ in 0..5 {
            pane_frame(&mut app, &ctx);
        }
        assert!(!app.marked.1.contains(&place));
        assert!(matches!(
            app.web.as_ref().expect("a web bubble").borrow().shown,
            Shown::Loading(_)
        ));
    }

    #[test]
    fn a_message_whose_email_failed_still_reads_as_text() {
        let (mut app, conversation) = web_bubble_app(HtmlOpens::Bubble);
        let message = opens_in_web_view(&conversation).cloned().expect("HTML");
        let (send, reply) = std::sync::mpsc::channel();
        app.web = Some(RefCell::new(WebBubble::new(
            &conversation,
            message.clone(),
            ImagePolicy::default(),
            reply,
        )));
        let _ = send.send(Err("gone".into()));
        let place = (message.mailbox.clone(), message.uid);
        let ctx = egui::Context::default();
        for _ in 0..5 {
            pane_frame(&mut app, &ctx);
        }
        assert!(app.marked.1.contains(&place));
    }

    #[test]
    fn chat_view_shows_the_message_as_text_until_the_conversation_is_left() {
        let (mut app, conversation) = web_bubble_app(HtmlOpens::Bubble);
        let ctx = egui::Context::default();
        pane_frame(&mut app, &ctx);
        app.web
            .as_ref()
            .expect("a web bubble")
            .borrow_mut()
            .maximized = true;
        app.web_event(&conversation, crate::web_bubble::Event::ChatView, &ctx);
        pane_frame(&mut app, &ctx);
        {
            let web = app.web.as_ref().expect("a web bubble").borrow();
            assert!(web.as_text);
            assert!(!web.maximized);
        }
        app.selected = None;
        pane_frame(&mut app, &ctx);
        app.selected = Some(conversation.key.clone());
        pane_frame(&mut app, &ctx);
        assert!(!app.web.as_ref().expect("a web bubble").borrow().as_text);
    }

    fn older_html(conversation: &Conversation) -> Message {
        let newest = opens_in_web_view(conversation).expect("HTML");
        conversation
            .messages
            .iter()
            .find(|message| message.html && message.uid != newest.uid)
            .cloned()
            .unwrap_or_else(|| {
                let mut older = newest.clone();
                older.uid += 500;
                older.message_id = Some("<older@example.com>".into());
                older
            })
    }

    #[test]
    fn web_view_on_a_text_bubble_opens_it_in_its_bubble() {
        let (mut app, _) = web_bubble_app(HtmlOpens::Bubble);
        let conversation = app
            .source
            .mail()
            .conversations()
            .iter()
            .find(|conversation| {
                conversation
                    .messages
                    .iter()
                    .filter(|message| message.html)
                    .count()
                    >= 2
            })
            .cloned()
            .expect("a demo conversation with two HTML messages");
        app.selected = Some(conversation.key.clone());
        let ctx = egui::Context::default();
        pane_frame(&mut app, &ctx);
        let older = conversation
            .messages
            .iter()
            .find(|message| message.html)
            .cloned()
            .expect("an older HTML message");
        app.open_web(&conversation, older.clone(), false);
        pane_frame(&mut app, &ctx);
        pane_frame(&mut app, &ctx);
        assert!(app.reading.is_none());
        assert_eq!(web_key(&app), Some(crate::bubbles::key_of(&older)));
        assert!(!app.web.as_ref().expect("a web bubble").borrow().as_text);
    }

    #[test]
    fn web_view_on_a_message_switched_to_chat_view_shows_it_again() {
        let (mut app, conversation) = web_bubble_app(HtmlOpens::Bubble);
        let ctx = egui::Context::default();
        pane_frame(&mut app, &ctx);
        app.web_event(&conversation, crate::web_bubble::Event::ChatView, &ctx);
        let newest = opens_in_web_view(&conversation).cloned().expect("HTML");
        app.open_web(&conversation, newest, false);
        pane_frame(&mut app, &ctx);
        assert!(!app.web.as_ref().expect("a web bubble").borrow().as_text);
        assert!(app.reading.is_none());
    }

    #[test]
    fn web_view_still_opens_the_pane_when_that_is_chosen() {
        let (mut app, conversation) = web_bubble_app(HtmlOpens::WebView);
        let ctx = egui::Context::default();
        pane_frame(&mut app, &ctx);
        app.reading = None;
        let older = older_html(&conversation);
        app.open_web(&conversation, older.clone(), false);
        assert!(app.reading.is_some());
        assert!(app.web.is_none());
    }

    #[test]
    fn a_maximized_web_bubble_goes_when_its_message_or_the_setting_does() {
        let (mut app, conversation) = web_bubble_app(HtmlOpens::Bubble);
        app.place_web_bubble(&conversation);
        let maximize = |app: &mut App| {
            let web = app.web.as_ref().expect("a web bubble");
            let mut web = web.borrow_mut();
            web.maximized = true;
            web.chosen = true;
        };
        maximize(&mut app);
        let mut emptied = conversation.clone();
        let key = web_key(&app);
        emptied
            .messages
            .retain(|message| Some(crate::bubbles::key_of(message)) != key);
        app.place_web_bubble(&emptied);
        assert_eq!(web_key(&app), None);
        app.place_web_bubble(&conversation);
        maximize(&mut app);
        app.settings.html_opens = HtmlOpens::Text;
        app.place_web_bubble(&conversation);
        assert!(app.web.is_none());
    }

    #[test]
    fn the_newest_designed_emails_in_the_list_are_fetched_ahead() {
        for (opens, expected) in [
            (HtmlOpens::Bubble, true),
            (HtmlOpens::WebView, true),
            (HtmlOpens::Text, false),
        ] {
            let (mut app, conversation) = web_bubble_app(opens);
            app.selected = None;
            let conversations = app.source.mail().conversations();
            let shown: Vec<&Conversation> = conversations.iter().collect();
            app.prefetch(&shown);
            let newest = opens_in_web_view(&conversation).expect("HTML");
            let place = (conversation.account.clone(), crate::bubbles::key_of(newest));
            assert_eq!(app.prefetched.contains(&place), expected, "{opens:?}");
        }
    }

    fn maximized_app() -> (App, egui::Context) {
        let (mut app, _) = web_bubble_app(HtmlOpens::Bubble);
        let ctx = egui::Context::default();
        pane_frame(&mut app, &ctx);
        app.web
            .as_ref()
            .expect("a web bubble")
            .borrow_mut()
            .maximized = true;
        (app, ctx)
    }

    #[test]
    fn find_restores_a_maximized_web_bubble_and_keeps_its_scroll_away() {
        let (mut app, ctx) = maximized_app();
        pane_frame(&mut app, &ctx);
        app.open_find();
        let web = app.web.as_ref().expect("a web bubble").borrow();
        assert!(!web.maximized);
        assert!(web.scrolled);
    }

    fn finding(app: &mut App, ctx: &egui::Context, text: &str) -> Vec<usize> {
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        loop {
            pane_frame(app, ctx);
            let drawn = !app.page_texts().is_empty();
            if drawn || std::time::Instant::now() > deadline {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(20));
        }
        app.find.as_mut().expect("the find bar").query = text.into();
        let conversation = app
            .source
            .mail()
            .conversations()
            .iter()
            .find(|found| Some(&found.key) == app.selected.as_ref())
            .cloned()
            .expect("the open conversation");
        super::messages_found(&conversation, text, &app.page_texts())
    }

    #[test]
    fn a_search_asks_for_older_mail_once_when_the_typing_pauses() {
        let mut app = demo_app();
        let ctx = egui::Context::default();
        let asked = |app: &App| match &app.source {
            Source::Demo(demo) => demo.recalled.lock().expect("recalled lock").clone(),
            _ => Vec::new(),
        };
        app.query = "sn".into();
        app.search_kept(&ctx);
        app.query = "snow ".into();
        app.search_kept(&ctx);
        assert!(asked(&app).is_empty());
        std::thread::sleep(super::TYPING_PAUSE);
        for _ in 0..3 {
            app.search_kept(&ctx);
        }
        let wanted = zirbe_store::Recall::Matching("snow".into());
        assert_eq!(asked(&app), [wanted]);
        assert!(app.kept_search.as_ref().is_some_and(|search| search.done));
        app.query.clear();
        app.search_kept(&ctx);
        assert!(app.kept_search.is_none());
    }

    #[test]
    fn find_reads_a_designed_email_as_it_is_drawn() {
        for opens in [HtmlOpens::Bubble, HtmlOpens::WebView] {
            let (mut app, conversation) = web_bubble_app(opens);
            let newest = conversation.messages.len() - 1;
            assert!(
                !zirbe_store::Query::new("snow").matches_message(&conversation.messages[newest]),
                "the demo's text part must not hold the word"
            );
            let ctx = egui::Context::default();
            pane_frame(&mut app, &ctx);
            app.open_find();
            assert_eq!(finding(&mut app, &ctx, "snow line"), [newest], "{opens:?}");
            assert!(finding(&mut app, &ctx, "snow avalanche").is_empty());
        }
    }

    #[test]
    fn a_web_bubble_placed_while_finding_leaves_the_scroll_to_find() {
        let (mut app, conversation) = web_bubble_app(HtmlOpens::Bubble);
        app.open_find();
        app.place_web_bubble(&conversation);
        assert!(app.web.as_ref().expect("a web bubble").borrow().scrolled);
    }

    #[test]
    fn esc_restores_a_maximized_web_bubble() {
        let (mut app, ctx) = maximized_app();
        pane_frame(&mut app, &ctx);
        assert!(app.web.as_ref().expect("a web bubble").borrow().maximized);
        let esc = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        let conversations = app.source.mail().conversations();
        let window = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 800.0),
            )),
            events: vec![esc],
            ..egui::RawInput::default()
        };
        ctx.run_ui(window, |ui| {
            app.shortcuts(ui.ctx());
            app.conversation_pane(ui, &conversations);
        })
        .textures_delta
        .clear();
        assert!(!app.web.as_ref().expect("a web bubble").borrow().maximized);
    }

    #[test]
    fn showing_images_while_maximized_stays_maximized() {
        let (mut app, ctx) = maximized_app();
        let conversation = app
            .source
            .mail()
            .conversations()
            .iter()
            .find(|found| Some(&found.key) == app.selected.as_ref())
            .cloned()
            .expect("the open conversation");
        let before = app.web.as_ref().expect("a web bubble").borrow().images.all;
        app.web_event(&conversation, crate::web_bubble::Event::ToggleImages, &ctx);
        let web = app.web.as_ref().expect("a web bubble").borrow();
        assert_eq!(web.images.all, !before);
        assert!(web.maximized);
    }

    #[test]
    fn an_open_web_bubble_follows_its_image_policy_and_hiding_loads_nothing() {
        let (mut app, ctx) = maximized_app();
        app.settings.images = crate::settings::ImagesFrom::Never;
        pane_frame(&mut app, &ctx);
        let images = |app: &App| {
            app.web
                .as_ref()
                .expect("a web bubble")
                .borrow()
                .images
                .clone()
        };
        assert!(!images(&app).all);
        assert!(images(&app).sites.is_empty());
        app.settings.add_image_site("cdn.shop.example").unwrap();
        pane_frame(&mut app, &ctx);
        assert_eq!(images(&app).sites, ["shop.example"]);
        app.settings.images = crate::settings::ImagesFrom::Always;
        pane_frame(&mut app, &ctx);
        assert!(images(&app).all);
        let conversation = app
            .source
            .mail()
            .conversations()
            .iter()
            .find(|found| Some(&found.key) == app.selected.as_ref())
            .cloned()
            .expect("the open conversation");
        app.web_event(&conversation, crate::web_bubble::Event::ToggleImages, &ctx);
        pane_frame(&mut app, &ctx);
        assert!(!images(&app).all);
        assert!(images(&app).sites.is_empty());
    }

    fn recording(app: &mut App) -> Rc<RefCell<Vec<String>>> {
        let opened = Rc::new(RefCell::new(Vec::new()));
        let log = Rc::clone(&opened);
        app.opener = Box::new(move |address| log.borrow_mut().push(address.to_string()));
        opened
    }

    #[test]
    fn an_approved_link_opens_without_the_panel() {
        let mut app = demo_app();
        let opened = recording(&mut app);
        app.settings.approve("example.org").unwrap();
        let message = unread("ana@vendor.example", &[]);
        app.follow(
            "https://www.example.org/a",
            "Read more",
            Origin::Page(&message),
        );
        assert!(app.link_panel.is_none());
        assert_eq!(*opened.borrow(), ["https://www.example.org/a"]);
    }

    #[test]
    fn an_unapproved_link_opens_the_panel() {
        let mut app = demo_app();
        let opened = recording(&mut app);
        app.settings.approve("example.org").unwrap();
        let message = unread("ana@vendor.example", &[]);
        let panel_host = |app: &App| app.link_panel.as_ref().map(|panel| panel.link.host.clone());
        app.follow("https://garden.example/a", "", Origin::Page(&message));
        assert_eq!(panel_host(&app).as_deref(), Some("garden.example"));
        app.link_panel = None;
        app.follow(
            "https://www.example.org/wp-admin/x",
            "",
            Origin::Page(&message),
        );
        assert_eq!(panel_host(&app).as_deref(), Some("www.example.org"));
        app.link_panel = None;
        app.follow("https://www.example.org/a", "", Origin::Offered(&message));
        assert_eq!(panel_host(&app).as_deref(), Some("www.example.org"));
        assert!(opened.borrow().is_empty());
    }

    fn unsubscribe_page(app: &mut App, message: Message, address: &str) {
        let (reply, receiver) = std::sync::mpsc::channel();
        reply
            .send(Ok(zirbe_store::Original {
                text: String::new(),
                attachments: Vec::new(),
                unsubscribe: vec![address.to_string()],
            }))
            .unwrap();
        app.unsubscribing = Some(Unsubscribing::Reading {
            conversation: "list".into(),
            account: "me@example.org".into(),
            message: Box::new(message),
            reply: receiver,
        });
        app.unsubscribe_step(&egui::Context::default());
    }

    #[test]
    fn join_on_an_approved_site_still_opens_the_panel_with_the_sender() {
        let mut app = demo_app();
        let opened = recording(&mut app);
        app.settings.approve("meet.example").unwrap();
        let message = unread("ana@vendor.example", &[]);
        app.follow("https://meet.example/j/1", "", Origin::Offered(&message));
        let panel = app.link_panel.as_ref().expect("the panel");
        assert_eq!(
            panel.sender,
            Some(("ana@vendor.example".to_string(), vec![]))
        );
        assert!(opened.borrow().is_empty());
    }

    #[test]
    fn join_from_a_warned_sender_offers_no_approve_site() {
        let mut app = demo_app();
        recording(&mut app);
        let mut message = unread("ana@vendor.example", &[]);
        message.warnings = vec![Warning::FakeReply];
        app.follow("https://meet.example/j/1", "", Origin::Offered(&message));
        let panel = app.link_panel.as_ref().expect("the panel");
        assert!(panel.warned);
        assert!(
            !crate::link_panel::buttons(&panel.link, panel.warned)
                .contains(&crate::link_panel::Button::Approve)
        );
    }

    #[test]
    fn a_web_unsubscribe_on_an_approved_site_still_opens_the_panel_with_the_sender() {
        let mut app = demo_app();
        let opened = recording(&mut app);
        app.settings.approve("lists.example").unwrap();
        unsubscribe_page(
            &mut app,
            unread("ana@vendor.example", &[]),
            "https://lists.example/out",
        );
        let panel = app.link_panel.as_ref().expect("the panel");
        assert_eq!(
            panel.sender,
            Some(("ana@vendor.example".to_string(), vec![]))
        );
        assert!(opened.borrow().is_empty());
    }

    #[test]
    fn a_web_unsubscribe_from_a_warned_sender_offers_no_approve_site() {
        let mut app = demo_app();
        recording(&mut app);
        let mut message = unread("ana@vendor.example", &[]);
        message.warnings = vec![Warning::FakeReply];
        unsubscribe_page(&mut app, message, "https://lists.example/out");
        let panel = app.link_panel.as_ref().expect("the panel");
        assert!(panel.warned);
        assert!(
            !crate::link_panel::buttons(&panel.link, panel.warned)
                .contains(&crate::link_panel::Button::Approve)
        );
    }

    #[test]
    fn the_panel_names_the_sender_and_its_warnings() {
        let mut app = demo_app();
        recording(&mut app);
        let mut message = unread("ana@vendor.example", &[]);
        message.warnings = vec![Warning::FakeReply];
        app.follow("https://garden.example/a", "", Origin::Page(&message));
        let panel = app.link_panel.as_ref().expect("the panel");
        assert_eq!(
            panel.sender,
            Some(("ana@vendor.example".to_string(), vec![Warning::FakeReply]))
        );
    }

    #[test]
    fn a_warned_sender_s_link_opens_the_panel_warned() {
        let mut app = demo_app();
        let opened = recording(&mut app);
        app.settings.approve("example.org").unwrap();
        let mut message = unread("ana@vendor.example", &[]);
        message.warnings = vec![Warning::FakeReply];
        app.follow("https://garden.example/a", "", Origin::Page(&message));
        let panel = app.link_panel.as_ref().expect("the panel");
        assert!(panel.link.warnings.is_empty());
        assert!(panel.warned);
        app.link_panel = None;
        app.follow("https://www.example.org/a", "", Origin::Page(&message));
        assert!(app.link_panel.is_none());
        assert_eq!(*opened.borrow(), ["https://www.example.org/a"]);
        app.follow(
            "https://garden.example/a",
            "",
            Origin::Page(&unread("ana@vendor.example", &[])),
        );
        assert!(!app.link_panel.as_ref().expect("the panel").warned);
    }

    #[test]
    fn a_warned_sender_s_panel_takes_the_focus_from_the_composer() {
        let mut app = demo_app();
        recording(&mut app);
        let ctx = egui::Context::default();
        let elsewhere = egui::Id::unique("composer field");
        ctx.memory_mut(|memory| memory.request_focus(elsewhere));
        let mut message = unread("ana@vendor.example", &[]);
        message.warnings = vec![Warning::FakeReply];
        app.follow("https://garden.example/a", "", Origin::Page(&message));
        key_frame(&mut app, &ctx, Vec::new());
        let focused = ctx.memory(|memory| memory.focused());
        assert!(
            focused.is_some() && focused != Some(elsewhere),
            "{focused:?}"
        );
    }

    fn warned_panel(app: &mut App) {
        let message = unread("ana@vendor.example", &[]);
        app.follow("http://192.0.2.7/login", "", Origin::Page(&message));
        assert!(app.link_panel.is_some());
    }

    fn key_frame(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) {
        let window = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 800.0),
            )),
            focused: true,
            events,
            ..egui::RawInput::default()
        };
        ctx.run_ui(window, |ui| {
            app.shortcuts(ui.ctx());
            app.link_window(ui.ctx());
        })
        .textures_delta
        .clear();
    }

    #[test]
    fn a_refused_approval_keeps_the_panel_open_and_opens_nothing() {
        let mut app = demo_app();
        let opened = recording(&mut app);
        warned_panel(&mut app);
        let ctx = egui::Context::default();
        app.link_act(
            Act::ApproveAndOpen("com".into(), "https://example.com/".into()),
            &ctx,
        );
        assert!(opened.borrow().is_empty());
        let panel = app.link_panel.as_ref().expect("the panel stays open");
        assert_eq!(
            panel.refusal.as_deref(),
            Some(zirbe_store::Broad::PublicSuffix.reason())
        );
        assert!(!app.settings.approved_sites.contains(&"com".to_string()));
    }

    #[test]
    fn a_warned_link_s_panel_takes_the_focus_from_the_composer() {
        let mut app = demo_app();
        recording(&mut app);
        let ctx = egui::Context::default();
        let elsewhere = egui::Id::unique("composer field");
        ctx.memory_mut(|memory| memory.request_focus(elsewhere));
        warned_panel(&mut app);
        key_frame(&mut app, &ctx, Vec::new());
        let focused = ctx.memory(|memory| memory.focused());
        assert!(
            focused.is_some() && focused != Some(elsewhere),
            "{focused:?}"
        );
    }

    #[test]
    fn escape_closes_the_panel_before_the_find_bar() {
        let (mut app, _) = web_bubble_app(HtmlOpens::Bubble);
        recording(&mut app);
        app.open_find();
        assert!(app.find.is_some());
        warned_panel(&mut app);
        let ctx = egui::Context::default();
        let esc = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        key_frame(&mut app, &ctx, vec![esc]);
        assert!(app.link_panel.is_none());
        assert!(app.find.is_some());
    }

    #[test]
    fn approving_a_site_redraws_the_open_page() {
        let mut app = demo_app();
        let opened = recording(&mut app);
        app.settings.html_opens = HtmlOpens::Bubble;
        let conversation = app
            .conversations()
            .iter()
            .find(|conversation| conversation.title == "Spring offers at Lindenmoor")
            .cloned()
            .expect("the links sample");
        app.selected = Some(conversation.key.clone());
        let ctx = egui::Context::default();
        pane_frame(&mut app, &ctx);
        let host = "lindenmoor-offers.example";
        let approves = |app: &App| {
            app.web
                .as_ref()
                .expect("a web bubble")
                .borrow()
                .marks
                .sites
                .approves(host)
        };
        assert!(!approves(&app));
        let message = app
            .web
            .as_ref()
            .expect("a web bubble")
            .borrow()
            .message
            .clone();
        app.follow(
            "https://lindenmoor-offers.example/spring",
            "the spring offers page",
            Origin::Page(&message),
        );
        let link = app.link_panel.as_ref().expect("the panel").link.clone();
        let site = link.approve.clone().expect("an approvable site");
        app.link_act(Act::ApproveAndOpen(site, link.address.clone()), &ctx);
        assert!(app.link_panel.is_none());
        assert_eq!(
            *opened.borrow(),
            ["https://lindenmoor-offers.example/spring"]
        );
        pane_frame(&mut app, &ctx);
        assert!(approves(&app));
    }

    #[test]
    fn a_large_image_is_decoded_off_the_ui_thread() {
        let mut app = demo_app();
        let ctx = egui::Context::default();
        let image = crate::qr::tests::code_image(&["https://big.example/scan"], 4000);
        let (reply, receiver) = std::sync::mpsc::channel();
        reply
            .send(Ok(crate::qr::tests::png(&image)))
            .expect("the bytes");
        app.thumbs
            .insert("scan".into(), crate::bubbles::Thumb::Loading);
        app.thumb_loads
            .push(("scan".into(), super::Picture::Image, receiver));
        let started = std::time::Instant::now();
        app.poll_thumbs(&ctx);
        assert!(started.elapsed() < Duration::from_millis(500));
        assert!(matches!(
            app.thumbs.get("scan"),
            Some(crate::bubbles::Thumb::Loading)
        ));
        let deadline = std::time::Instant::now() + Duration::from_secs(60);
        while matches!(app.thumbs.get("scan"), Some(crate::bubbles::Thumb::Loading)) {
            assert!(std::time::Instant::now() < deadline, "never decoded");
            std::thread::sleep(Duration::from_millis(20));
            app.poll_thumbs(&ctx);
        }
        let Some(crate::bubbles::Thumb::Ready { texture, links }) = app.thumbs.get("scan") else {
            panic!("no thumbnail");
        };
        assert_eq!(links, &["https://big.example/scan"]);
        assert_eq!(texture.size(), [480, 480]);
    }

    #[test]
    fn a_picture_claiming_more_than_the_cap_fails_without_decoding() {
        let claimed = crate::qr::tests::claiming(10001, 10000);
        assert_eq!(
            super::thumbnail(&claimed, true).err().as_deref(),
            Some(crate::qr::TOO_LARGE)
        );
        let mut app = demo_app();
        let ctx = egui::Context::default();
        let (reply, receiver) = std::sync::mpsc::channel();
        reply.send(Ok(claimed)).expect("the bytes");
        app.thumbs
            .insert("huge".into(), crate::bubbles::Thumb::Loading);
        app.thumb_loads
            .push(("huge".into(), super::Picture::Image, receiver));
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while matches!(app.thumbs.get("huge"), Some(crate::bubbles::Thumb::Loading)) {
            assert!(std::time::Instant::now() < deadline, "never answered");
            std::thread::sleep(Duration::from_millis(20));
            app.poll_thumbs(&ctx);
        }
        assert!(matches!(
            app.thumbs.get("huge"),
            Some(crate::bubbles::Thumb::Failed)
        ));
    }

    #[test]
    fn a_picture_that_breaks_the_decoder_leaves_the_next_one_working() {
        fn breaking(bytes: &[u8], scan: bool) -> Result<super::Decoded, String> {
            if bytes.is_empty() {
                std::panic::resume_unwind(Box::new("a broken decoder"));
            }
            super::thumbnail(bytes, scan)
        }
        let thumbnailer = super::Thumbnailer {
            work: breaking,
            jobs: std::cell::OnceCell::new(),
        };
        let wait = |reply: zirbe_store::Reply<super::Decoded>| {
            reply
                .recv_timeout(Duration::from_secs(10))
                .unwrap_or_else(|_| Err("no answer".into()))
        };
        assert!(wait(thumbnailer.decode(Vec::new(), false)).is_err());
        let picture =
            crate::qr::tests::png(&crate::qr::tests::code_image(&["https://a.example/"], 200));
        let (pixels, links) = wait(thumbnailer.decode(picture, true)).expect("a thumbnail");
        assert_eq!(pixels.size, [480, 480]);
        assert_eq!(links, ["https://a.example/"]);
    }

    fn demo_app() -> App {
        App::new(
            Source::Demo(Box::new(Demo::new())),
            palette::LIGHT,
            Clock::TwentyFourHour,
            None,
        )
    }

    fn draft(subject: &str) -> Draft {
        Draft {
            to: vec![Person {
                name: None,
                address: "ana@example.com".into(),
                claimed: None,
            }],
            subject: subject.into(),
            body: "Hi".into(),
            ..Draft::default()
        }
    }

    fn holds(app: &App, subject: &str) -> bool {
        app.source
            .mail()
            .conversations()
            .iter()
            .any(|conversation| conversation.messages.iter().any(|m| m.subject == subject))
    }

    fn settle(app: &mut App) {
        let ctx = egui::Context::default();
        for _ in 0..50 {
            std::thread::sleep(Duration::from_millis(2));
            app.poll_sending(&ctx);
        }
    }

    fn shown_sender(app: &mut App, address: &str) -> Option<String> {
        app.conversations()
            .iter()
            .flat_map(|conversation| &conversation.messages)
            .filter_map(|message| message.from.as_ref())
            .find(|from| from.is(address))
            .map(|from| from.display())
    }

    #[test]
    fn a_row_offers_the_sender_s_address_and_its_registrable_domain() {
        let sender = |address: &str| Person {
            name: None,
            address: address.into(),
            claimed: None,
        };
        assert_eq!(
            offers(&sender("Jo@Mail.Example.org")),
            ["jo@mail.example.org", "example.org"]
        );
        assert_eq!(offers(&sender("jo@gmail.com")), ["jo@gmail.com"]);
        assert!(offers(&sender("undisclosed-recipients")).is_empty());
    }

    fn warned_at_vendor() -> Trust {
        let mut signing = holding(vec![unread("x@vendor.example", &[])], Alert::Default);
        signing.messages[0].from.as_mut().unwrap().name = Some("DocuSign".into());
        let mut greeting = conversation("<b@x>", Alert::Default);
        greeting.messages = vec![unread("y@vendor.example", &[])];
        let mut trust = Trust::new(&Settings::default(), &[]);
        crate::trust::judge(
            &[signing, greeting],
            &mut trust,
            &me(),
            &zirbe_store::Filter::default(),
            &std::collections::HashSet::new(),
        );
        trust
    }

    #[test]
    fn a_warned_sender_or_domain_cannot_be_added_from_a_row() {
        let trust = warned_at_vendor();
        let clean = Person {
            name: None,
            address: "y@vendor.example".into(),
            claimed: None,
        };
        assert_eq!(offers(&clean), ["y@vendor.example", "vendor.example"]);
        assert_eq!(known_refusal(&trust, "y@vendor.example"), None);
        assert!(known_refusal(&trust, "vendor.example").is_some());
        assert!(known_refusal(&trust, "x@vendor.example").is_some());
        assert_eq!(known_refusal(&trust, "other.example"), None);
    }

    #[test]
    fn a_warned_sender_cannot_be_made_a_favorite() {
        let trust = warned_at_vendor();
        let mut settings = Settings::default();
        assert!(favorite_refusal(&settings, &trust, "x@vendor.example").is_some());
        assert_eq!(
            favorite_refusal(&settings, &trust, "y@vendor.example"),
            None
        );
        settings.favor("other.example").unwrap();
        assert_eq!(
            favorite_refusal(&settings, &trust, "ana@other.example"),
            Some("In Favorites by its domain")
        );
        settings.favor("ana@other.example").unwrap();
        assert_eq!(
            favorite_refusal(&settings, &trust, "ana@other.example"),
            None
        );
    }

    #[test]
    fn switching_views_selects_nothing_the_new_view_hides() {
        let mut app = demo_app();
        let conversations = app.conversations();
        let key = |known: bool| {
            conversations
                .iter()
                .find(|conversation| conversation.known == known)
                .map(|conversation| conversation.key.clone())
                .expect("the demo has known and unknown conversations")
        };
        let (known, unknown) = (key(true), key(false));
        app.selected = Some(known.clone());
        app.show_view(View::Unknown, &conversations);
        assert!(app.view == View::Unknown);
        assert_eq!(app.selected, None);
        app.selected = Some(unknown.clone());
        app.picked = BTreeSet::from([known, unknown.clone()]);
        app.show_view(View::Unknown, &conversations);
        assert_eq!(app.selected, Some(unknown.clone()));
        assert_eq!(app.picked, BTreeSet::from([unknown]));
    }

    #[test]
    fn the_window_reads_senders_by_address_until_a_name_is_accepted() {
        let mut app = demo_app();
        app.settings = Settings::default();
        app.rejudge = true;
        let address = "dana@contoso.example";
        assert_eq!(shown_sender(&mut app, address).as_deref(), Some(address));
        let view = app.conversations();
        assert!(Arc::ptr_eq(&view, &app.conversations()));
        app.settings.accept_name(address, "Dana W.");
        assert!(Arc::ptr_eq(&view, &app.conversations()));
        app.rejudge = true;
        assert_eq!(shown_sender(&mut app, address).as_deref(), Some("Dana W."));
    }

    #[test]
    fn a_new_message_held_for_undo_is_sent_after_leaving_its_pane() {
        let mut app = demo_app();
        let held = Held::new(
            draft("Sent after leaving"),
            Duration::from_millis(5),
            app.source.mail(),
        );
        app.pane = Pane::New(Box::new(Composer::holding(held)));
        let key = app.source.mail().conversations()[0].key.clone();
        app.pick(&key, Modifiers::NONE);
        settle(&mut app);
        assert!(holds(&app, "Sent after leaving"));
    }

    #[test]
    fn replies_held_in_two_conversations_are_both_sent() {
        let mut app = demo_app();
        let keys: Vec<String> = app.source.mail().conversations()[..2]
            .iter()
            .map(|conversation| conversation.key.clone())
            .collect();
        app.hold_reply(
            keys[0].clone(),
            draft("First reply"),
            Duration::from_millis(5),
        );
        app.hold_reply(
            keys[1].clone(),
            draft("Second reply"),
            Duration::from_millis(5),
        );
        settle(&mut app);
        assert!(holds(&app, "First reply"));
        assert!(holds(&app, "Second reply"));
    }

    #[test]
    fn a_draft_that_fails_to_open_says_why_and_can_be_opened_again() {
        let mut app = demo_app();
        let (answer, reply) = std::sync::mpsc::channel();
        answer
            .send(Err("the server did not answer".into()))
            .expect("a reply");
        app.opening_draft = Some("draft".into());
        app.fetching.push(Fetching {
            conversation: "draft".into(),
            work: Work::Original {
                reply,
                purpose: Box::new(Purpose::Draft {
                    account: "me@example.com".into(),
                    message: unread("me@example.com", &[]),
                }),
            },
        });
        app.poll_fetching(&egui::Context::default());
        assert_eq!(app.opening_draft, None);
        assert!(app.failures["draft"].contains("the server did not answer"));
    }

    #[test]
    fn list_shortcuts_wait_while_settings_is_open() {
        let mut app = demo_app();
        let conversations = app.source.mail().conversations();
        let first = conversations
            .first()
            .expect("a demo conversation")
            .key
            .clone();
        app.selected = Some(first.clone());
        app.settings_open = true;
        let ctx = egui::Context::default();
        let press = egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::E,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::NONE,
            }],
            ..egui::RawInput::default()
        };
        ctx.run_ui(press, |ui| app.keys(ui.ctx(), &conversations))
            .textures_delta
            .clear();
        let held = |app: &App| {
            app.source
                .mail()
                .conversations()
                .iter()
                .any(|conversation| conversation.key == first && conversation.in_inbox)
        };
        assert!(held(&app), "E archived the conversation behind Settings");
    }

    #[test]
    fn a_message_read_in_web_view_is_marked_read_once_its_page_is_shown() {
        let mut app = demo_app();
        let unread = |app: &App, key: &str| {
            app.source
                .mail()
                .conversations()
                .iter()
                .find(|conversation| conversation.key == key)
                .is_some_and(|conversation| conversation.messages.iter().any(|m| !m.seen))
        };
        let conversation = app
            .source
            .mail()
            .conversations()
            .iter()
            .find(|conversation| conversation.messages.iter().any(|m| !m.seen))
            .cloned()
            .expect("an unread demo conversation");
        let message = conversation
            .messages
            .iter()
            .rfind(|m| !m.seen)
            .cloned()
            .expect("an unread message");
        let ctx = egui::Context::default();
        app.reading = Some(Reading {
            conversation: conversation.key.clone(),
            account: conversation.account.clone(),
            message,
            attachment: None,
            images: ImagePolicy::default(),
            pressed: Pressed::Neither,
            marks: Marks::default(),
            shown: Shown::Ready {
                html: "<p>Hello</p>".into(),
                page: Box::new(Page::new(
                    "<p>Hello</p>".into(),
                    ImagePolicy::default(),
                    Marks::default(),
                    ctx.clone(),
                )),
            },
        });
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while unread(&app, &conversation.key) && std::time::Instant::now() < deadline {
            let window = egui::RawInput {
                screen_rect: Some(egui::Rect::from_min_size(
                    egui::Pos2::ZERO,
                    egui::vec2(800.0, 600.0),
                )),
                ..egui::RawInput::default()
            };
            ctx.run_ui(window, |ui| app.reading_view(ui, &conversation, false))
                .textures_delta
                .clear();
            std::thread::sleep(Duration::from_millis(20));
        }
        assert!(!unread(&app, &conversation.key));
    }

    #[test]
    fn leaving_a_written_message_asks_before_discarding_it() {
        let mut app = demo_app();
        app.pane = Pane::New(Box::new(Composer::unsent(draft("Typed"), String::new())));
        let key = app.source.mail().conversations()[0].key.clone();
        app.pick(&key, Modifiers::NONE);
        assert!(matches!(app.pane, Pane::New(_)));
        assert_eq!(app.selected, None);

        app.pane = Pane::New(Box::new(Composer::new(String::new())));
        app.pick(&key, Modifiers::NONE);
        assert!(matches!(app.pane, Pane::Conversation));
        assert_eq!(app.selected, Some(key));
    }

    fn with_file(from: &str, name: &str) -> Message {
        let mut message = unread(from, &[]);
        message.uid = 7;
        message.attachments = vec![name.into()];
        message.attachment_types = vec![String::new()];
        message
    }

    fn files_opened(app: &mut App) -> Rc<RefCell<Vec<String>>> {
        let opened = Rc::new(RefCell::new(Vec::new()));
        let log = Rc::clone(&opened);
        app.file_opener = Box::new(move |name, _bytes| {
            log.borrow_mut().push(name);
            let (answer, reply) = std::sync::mpsc::channel();
            let _ = answer.send(Ok(()));
            reply
        });
        opened
    }

    fn downloading(app: &App) -> Vec<&'static str> {
        app.fetching
            .iter()
            .map(|fetching| match fetching.work {
                Work::Open { .. } => "open",
                Work::Save { .. } => "save",
                Work::Opening { .. } => "opening",
                Work::Saving { .. } => "saving",
                Work::Original { .. } => "original",
            })
            .collect()
    }

    fn arriving(app: &mut App, message: &Message, agreed: Group, bytes: &[u8]) {
        let (answer, reply) = std::sync::mpsc::channel();
        answer.send(Ok(bytes.to_vec())).expect("the bytes");
        app.fetching.push(Fetching {
            conversation: "files".into(),
            work: Work::Open {
                attached: Attached {
                    conversation: "files".into(),
                    account: "me@example.com".into(),
                    message: message.clone(),
                    index: 0,
                    name: message.attachments[0].clone(),
                },
                agreed,
                reply,
            },
        });
        app.poll_fetching(&egui::Context::default());
    }

    #[test]
    fn a_program_s_chip_explains_instead_of_downloading() {
        let mut app = demo_app();
        let message = with_file("ana@vendor.example", "setup.exe");
        app.attachment("files", "me@example.com", &message, Choice::Open(0));
        assert!(matches!(app.asking, Some(Asking::Program { .. })));
        assert!(downloading(&app).is_empty());
    }

    #[test]
    fn a_program_is_saved_only_after_the_panel_s_save_as() {
        let mut app = demo_app();
        let message = with_file("ana@vendor.example", "setup.exe");
        app.attachment("files", "me@example.com", &message, Choice::Save(0));
        assert!(matches!(app.asking, Some(Asking::Program { .. })));
        assert!(downloading(&app).is_empty());
        app.answer(file_panel::Act::SaveAs);
        assert!(app.asking.is_none());
        assert_eq!(downloading(&app), ["save"]);
    }

    #[test]
    fn a_program_s_panel_offers_no_open() {
        let mut app = demo_app();
        let opened = files_opened(&mut app);
        let message = with_file("ana@vendor.example", "setup.exe");
        app.attachment("files", "me@example.com", &message, Choice::Open(0));
        app.answer(file_panel::Act::Open);
        assert!(downloading(&app).is_empty());
        assert!(opened.borrow().is_empty());
    }

    #[test]
    fn a_macro_document_opens_only_after_the_warning() {
        let mut app = demo_app();
        let opened = files_opened(&mut app);
        let message = with_file("ana@vendor.example", "plan.docm");
        app.attachment("files", "me@example.com", &message, Choice::Open(0));
        assert!(matches!(app.asking, Some(Asking::Risky { .. })));
        assert!(downloading(&app).is_empty());
        app.answer(file_panel::Act::Open);
        assert!(app.asking.is_none());
        assert_eq!(downloading(&app), ["open"]);
        app.poll_fetching(&egui::Context::default());
        assert_eq!(*opened.borrow(), ["plan.docm"]);
    }

    #[test]
    fn cancelling_the_warning_downloads_nothing() {
        let mut app = demo_app();
        let message = with_file("ana@vendor.example", "plan.docm");
        app.attachment("files", "me@example.com", &message, Choice::Open(0));
        app.answer(file_panel::Act::Dismiss);
        assert!(app.asking.is_none());
        assert!(downloading(&app).is_empty());
    }

    #[test]
    fn a_pdf_that_is_a_program_does_not_open_and_stays_a_program() {
        let mut app = demo_app();
        let opened = files_opened(&mut app);
        let message = with_file("ana@vendor.example", "report.pdf");
        assert_eq!(
            app.verdict("me@example.com", &message, 0).group,
            Group::Ordinary
        );
        arriving(
            &mut app,
            &message,
            Group::Ordinary,
            b"MZ\x90\x00 a Windows program",
        );
        assert!(opened.borrow().is_empty());
        assert!(matches!(app.asking, Some(Asking::Program { .. })));
        assert_eq!(
            app.raised
                .get(&crate::bubbles::raised_key("me@example.com", &message, 0))
                .map(|verdict| verdict.group),
            Some(Group::Program)
        );
        assert_eq!(
            app.verdict("me@example.com", &message, 0).group,
            Group::Program
        );
        assert_eq!(
            app.verdict("other@example.org", &message, 0).group,
            Group::Ordinary
        );
        app.asking = None;
        app.attachment("files", "me@example.com", &message, Choice::Open(0));
        assert!(matches!(app.asking, Some(Asking::Program { .. })));
        assert!(downloading(&app).is_empty());
    }

    #[test]
    fn a_pdf_that_is_a_program_is_explained_before_it_is_saved() {
        let mut app = demo_app();
        let message = with_file("ana@vendor.example", "report.pdf");
        let (answer, reply) = std::sync::mpsc::channel();
        answer.send(Ok(b"MZ\x90\x00".to_vec())).expect("the bytes");
        app.fetching.push(Fetching {
            conversation: "files".into(),
            work: Work::Save {
                attached: Attached {
                    conversation: "files".into(),
                    account: "me@example.com".into(),
                    message: message.clone(),
                    index: 0,
                    name: "report.pdf".into(),
                },
                agreed: Group::Ordinary,
                reply,
            },
        });
        app.poll_fetching(&egui::Context::default());
        assert!(matches!(app.asking, Some(Asking::Program { .. })));
        assert!(downloading(&app).is_empty());
    }

    #[test]
    fn a_document_found_to_hold_macros_warns_before_it_opens() {
        let mut app = demo_app();
        let opened = files_opened(&mut app);
        let message = with_file("ana@vendor.example", "budget.xls");
        let mut compound = b"\xD0\xCF\x11\xE0\xA1\xB1\x1A\xE1".to_vec();
        compound.extend([0; 64]);
        let renamed = with_file("ana@vendor.example", "budget.txt");
        arriving(&mut app, &renamed, Group::Ordinary, &compound);
        assert!(opened.borrow().is_empty());
        assert!(matches!(app.asking, Some(Asking::Risky { .. })));
        app.asking = None;
        arriving(&mut app, &message, Group::Risky, &compound);
        assert_eq!(*opened.borrow(), ["budget.xls"]);
    }

    #[test]
    fn an_ordinary_file_opens_at_once() {
        let mut app = demo_app();
        let opened = files_opened(&mut app);
        let message = with_file("ana@vendor.example", "report.pdf");
        app.attachment("files", "me@example.com", &message, Choice::Open(0));
        assert!(app.asking.is_none());
        assert_eq!(downloading(&app), ["open"]);
        app.poll_fetching(&egui::Context::default());
        assert_eq!(*opened.borrow(), ["report.pdf"]);
    }

    #[test]
    fn a_web_page_opens_in_email_view_under_its_message() {
        let mut app = demo_app();
        let opened = files_opened(&mut app);
        let browsed = recording(&mut app);
        let message = with_file("ana@vendor.example", "invoice.html");
        app.attachment("files", "me@example.com", &message, Choice::Open(0));
        assert!(app.asking.is_none());
        assert_eq!(downloading(&app), ["open"]);
        app.fetching.clear();
        arriving(&mut app, &message, Group::WebPage, b"<p>Pay here</p>");
        let reading = app.reading.as_mut().expect("the page in Web View");
        assert_eq!(reading.message, message);
        assert_eq!(reading.attachment.as_deref(), Some("invoice.html"));
        assert!(!reading.images.all);
        assert!(matches!(&reading.shown, Shown::Loading(_)));
        let ctx = egui::Context::default();
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while matches!(&reading.shown, Shown::Loading(_)) && std::time::Instant::now() < deadline {
            reading
                .shown
                .poll(&ImagePolicy::default(), &Marks::default(), &ctx);
            std::thread::sleep(Duration::from_millis(10));
        }
        assert!(
            matches!(&reading.shown, Shown::Ready { html, .. } if html.contains("<p>Pay here</p>"))
        );

        app.reading = None;
        let renamed = with_file("ana@vendor.example", "invoice.txt");
        arriving(
            &mut app,
            &renamed,
            Group::Ordinary,
            b"<!DOCTYPE html><p>Pay here</p>",
        );
        assert_eq!(
            app.reading
                .as_ref()
                .and_then(|reading| reading.attachment.as_deref()),
            Some("invoice.txt")
        );
        assert!(opened.borrow().is_empty());
        assert!(browsed.borrow().is_empty());
    }

    #[test]
    fn a_page_that_cannot_be_built_says_so() {
        let page = super::built(|| panic!("unreadable"));
        assert_eq!(
            page.recv_timeout(Duration::from_secs(10))
                .expect("an answer"),
            Err("it could not be read".to_string())
        );
    }

    #[test]
    fn a_web_page_that_is_a_program_does_not_open() {
        let mut app = demo_app();
        let opened = files_opened(&mut app);
        let message = with_file("ana@vendor.example", "invoice.html");
        arriving(&mut app, &message, Group::WebPage, b"MZ\x90\x00");
        assert!(app.reading.is_none());
        assert!(matches!(
            &app.asking,
            Some(Asking::Program { verdict, .. }) if verdict.group == Group::Program
        ));
        assert!(opened.borrow().is_empty());
    }

    fn attached_page(html: &str) -> (App, Conversation, Message) {
        let mut app = demo_app();
        let conversation = app
            .source
            .mail()
            .conversations()
            .iter()
            .find(|conversation| {
                conversation
                    .messages
                    .iter()
                    .any(|m| !m.seen && m.from.is_some())
            })
            .cloned()
            .expect("an unread demo conversation");
        let mut message = conversation
            .messages
            .iter()
            .rfind(|m| !m.seen && m.from.is_some())
            .cloned()
            .expect("an unread message");
        message.attachments = vec!["statement.html".into()];
        message.attachment_types = vec!["text/html".into()];
        let (answer, reply) = std::sync::mpsc::channel();
        answer
            .send(Ok(html.as_bytes().to_vec()))
            .expect("the bytes");
        app.fetching.push(Fetching {
            conversation: conversation.key.clone(),
            work: Work::Open {
                attached: Attached {
                    conversation: conversation.key.clone(),
                    account: conversation.account.clone(),
                    message: message.clone(),
                    index: 0,
                    name: "statement.html".into(),
                },
                agreed: Group::WebPage,
                reply,
            },
        });
        app.poll_fetching(&egui::Context::default());
        assert!(app.reading.is_some());
        (app, conversation, message)
    }

    fn reading_frame(
        app: &mut App,
        ctx: &egui::Context,
        conversation: &Conversation,
        events: Vec<egui::Event>,
    ) {
        let window = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(800.0, 600.0),
            )),
            focused: true,
            events,
            ..egui::RawInput::default()
        };
        ctx.run_ui(window, |ui| app.reading_view(ui, conversation, false))
            .textures_delta
            .clear();
    }

    fn page_area(app: &mut App, ctx: &egui::Context, conversation: &Conversation) -> egui::Rect {
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        loop {
            reading_frame(app, ctx, conversation, Vec::new());
            let area = app
                .reading
                .as_ref()
                .and_then(|reading| match &reading.shown {
                    Shown::Ready { page, .. } => page.area().map(|area| area.rect),
                    _ => None,
                });
            if let Some(area) = area {
                return area;
            }
            assert!(
                std::time::Instant::now() < deadline,
                "the page was not drawn"
            );
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn a_link_in_an_attached_page_asks_under_its_message_s_sender() {
        let (mut app, conversation, message) = attached_page(
            "<body style=\"margin:0\"><a href=\"https://secure-login.example/verify\" \
             style=\"display:block;height:300px\">Sign in</a></body>",
        );
        let browsed = recording(&mut app);
        let ctx = egui::Context::default();
        let area = page_area(&mut app, &ctx, &conversation);
        let at = area.min + egui::vec2(20.0, 20.0);
        let button = |pressed| egui::Event::PointerButton {
            pos: at,
            button: egui::PointerButton::Primary,
            pressed,
            modifiers: Modifiers::NONE,
        };
        reading_frame(
            &mut app,
            &ctx,
            &conversation,
            vec![egui::Event::PointerMoved(at)],
        );
        reading_frame(&mut app, &ctx, &conversation, vec![button(true)]);
        reading_frame(&mut app, &ctx, &conversation, vec![button(false)]);
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while app.link_panel.is_none() && std::time::Instant::now() < deadline {
            reading_frame(&mut app, &ctx, &conversation, Vec::new());
            std::thread::sleep(Duration::from_millis(20));
        }
        let panel = app.link_panel.as_ref().expect("the link panel");
        assert!(
            panel.link.address.contains("secure-login.example"),
            "{}",
            panel.link.address
        );
        assert_eq!(
            panel.sender.as_ref().map(|(address, _)| address.as_str()),
            message.from.as_ref().map(|from| from.address.as_str())
        );
        assert!(browsed.borrow().is_empty());
        let still_unread = app
            .source
            .mail()
            .conversations()
            .iter()
            .find(|found| found.key == conversation.key)
            .is_some_and(|found| {
                found.messages.iter().any(|m| {
                    crate::bubbles::key_of(m) == crate::bubbles::key_of(&message) && !m.seen
                })
            });
        assert!(
            still_unread,
            "opening an attachment marked its message read"
        );
    }

    #[test]
    fn an_attached_page_fetches_no_remote_image_until_show_images() {
        use std::io::{Read, Write};
        use std::sync::atomic::{AtomicUsize, Ordering};
        let listener = std::net::TcpListener::bind("127.0.0.1:0").expect("a port");
        let port = listener.local_addr().expect("an address").port();
        let served = Arc::new(AtomicUsize::new(0));
        {
            let served = served.clone();
            std::thread::spawn(move || {
                for mut stream in listener.incoming().flatten() {
                    served.fetch_add(1, Ordering::SeqCst);
                    let _ = stream.read(&mut [0; 1024]);
                    let _ = stream.write_all(
                        b"HTTP/1.1 200 OK\r\nContent-Type: image/gif\r\nContent-Length: 0\r\nConnection: close\r\n\r\n",
                    );
                }
            });
        }
        let (mut app, conversation, _) = attached_page(&format!(
            "<p><img width=100 height=100 src=\"http://127.0.0.1:{port}/seal.gif\"></p>"
        ));
        let ctx = egui::Context::default();
        page_area(&mut app, &ctx, &conversation);
        for _ in 0..25 {
            reading_frame(&mut app, &ctx, &conversation, Vec::new());
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(served.load(Ordering::SeqCst), 0);
        {
            let reading = app.reading.as_mut().expect("the page");
            reading.pressed = Pressed::Show;
        }
        let deadline = std::time::Instant::now() + Duration::from_secs(10);
        while served.load(Ordering::SeqCst) == 0 && std::time::Instant::now() < deadline {
            reading_frame(&mut app, &ctx, &conversation, Vec::new());
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(served.load(Ordering::SeqCst), 1);
    }

    #[test]
    fn a_known_favorite_sender_s_program_does_not_open_either() {
        let mut app = demo_app();
        let opened = files_opened(&mut app);
        app.settings.know("ana@vendor.example").expect("known");
        app.settings
            .favor("ana@vendor.example")
            .expect("a favorite");
        let message = with_file("ana@vendor.example", "setup.exe");
        app.attachment("files", "me@example.com", &message, Choice::Open(0));
        assert!(matches!(app.asking, Some(Asking::Program { .. })));
        assert!(downloading(&app).is_empty());
        let pdf = with_file("ana@vendor.example", "report.pdf");
        arriving(&mut app, &pdf, Group::Ordinary, b"MZ\x90\x00");
        assert!(opened.borrow().is_empty());
    }

    fn panel_frame(app: &mut App, ctx: &egui::Context, events: Vec<egui::Event>) {
        let window = egui::RawInput {
            screen_rect: Some(egui::Rect::from_min_size(
                egui::Pos2::ZERO,
                egui::vec2(1200.0, 800.0),
            )),
            focused: true,
            events,
            ..egui::RawInput::default()
        };
        ctx.run_ui(window, |ui| {
            app.shortcuts(ui.ctx());
            app.file_window(ui.ctx());
        })
        .textures_delta
        .clear();
    }

    #[test]
    fn the_warning_takes_the_focus_and_escape_closes_it() {
        let mut app = demo_app();
        let ctx = egui::Context::default();
        let elsewhere = egui::Id::unique("composer field");
        ctx.memory_mut(|memory| memory.request_focus(elsewhere));
        let message = with_file("ana@vendor.example", "plan.docm");
        app.attachment("files", "me@example.com", &message, Choice::Open(0));
        panel_frame(&mut app, &ctx, Vec::new());
        let focused = ctx.memory(|memory| memory.focused());
        assert!(
            focused.is_some() && focused != Some(elsewhere),
            "{focused:?}"
        );
        let esc = egui::Event::Key {
            key: egui::Key::Escape,
            physical_key: None,
            pressed: true,
            repeat: false,
            modifiers: egui::Modifiers::NONE,
        };
        panel_frame(&mut app, &ctx, vec![esc]);
        assert!(app.asking.is_none());
        assert!(downloading(&app).is_empty());
    }

    fn sent_to(address: &str, name: Option<&str>) -> Message {
        let mut message = unread("me@example.com", &[]);
        message.mailbox = "Sent".into();
        message.in_sent = true;
        message.to = vec![Person {
            name: name.map(str::to_string),
            address: address.into(),
            claimed: None,
        }];
        message
    }

    #[test]
    fn setup_waits_for_a_first_run_and_does_not_return_once_done() {
        let mut app = demo_app();
        assert!(app.setup.is_none());
        app.setup = Some(Setup::default());
        app.settings.setup_done = false;
        app.finish_setup(Chosen::default());
        assert!(app.setup.is_none());
        assert!(app.settings.setup_done);
        assert!(!Settings::default().setup_done);
    }

    #[test]
    fn list_shortcuts_wait_while_setup_is_shown() {
        let mut app = demo_app();
        app.setup = Some(Setup::default());
        let ctx = egui::Context::default();
        let before = app.source.mail().conversations();
        let mut frame = eframe::Frame::_new_kittest();
        let press = egui::RawInput {
            events: vec![egui::Event::Key {
                key: egui::Key::N,
                physical_key: None,
                pressed: true,
                repeat: false,
                modifiers: Modifiers::COMMAND,
            }],
            ..egui::RawInput::default()
        };
        ctx.run_ui(press, |ui| eframe::App::ui(&mut app, ui, &mut frame))
            .textures_delta
            .clear();
        assert!(matches!(app.pane, Pane::Conversation));
        assert!(app.setup.is_some());
        assert!(Arc::ptr_eq(&before, &app.source.mail().conversations()));
    }

    #[test]
    fn finishing_setup_applies_what_was_chosen_and_nothing_else() {
        let mut app = demo_app();
        let conversations = app.conversations();
        let junk = conversations
            .iter()
            .find(|conversation| conversation.in_inbox)
            .expect("a demo conversation in the inbox")
            .clone();
        let known = app.settings.known_senders.len();
        app.finish_setup(Chosen {
            people: vec![
                ("ana@example.org".into(), Some("Ana".into())),
                ("ben@example.org".into(), None),
            ],
            domains: vec!["shop.example".into()],
            junk: vec![Junked {
                conversation: junk.key.clone(),
                block: Some("promo@spam.example".into()),
            }],
        });
        assert_eq!(app.settings.known_senders.len(), known + 3);
        let trust = app.trust();
        assert_eq!(trust.name("ana@example.org"), Some("Ana".to_string()));
        assert!(trust.knows("ben@example.org"));
        assert!(trust.knows("news@mail.shop.example"));
        let mail = app.source.mail();
        assert_eq!(mail.blocked(&junk.account), ["promo@spam.example"]);
        let left = mail
            .conversations()
            .iter()
            .filter(|conversation| conversation.in_inbox)
            .count();
        let before = conversations.iter().filter(|c| c.in_inbox).count();
        assert_eq!(left, before - 1);
    }

    #[test]
    fn suggestions_come_from_the_mail_the_window_holds() {
        let accounts = me();
        let raw = vec![holding(
            vec![sent_to("ana@example.org", Some("Ana"))],
            Alert::Default,
        )];
        let mut trust = Trust::new(&Settings::default(), &[]);
        let judged = crate::trust::judge(
            &raw,
            &mut trust,
            &accounts,
            &zirbe_store::Filter::default(),
            &std::collections::HashSet::new(),
        );
        assert_ne!(
            Suggestions::new(&raw, &judged, &trust, &accounts),
            Suggestions::default()
        );
    }
}
