# CLAUDE.md

Zirbe for the Linux desktop: an IMAP and SMTP account read as conversations, an
egui application. It is the primary Zirbe app: a feature, and any rule both
apps follow, is settled here first, and excelano/zirbe-ios, the iPhone and iPad
app (cloned beside this repo at `../zirbe-ios`), follows it with the same model
and principles. A conversation is an email thread named by its subject, defined
for both apps in `CONVERSATIONS.md`; read it before changing threading,
reactions or the kinds notification rules match, and change it with them. The
trust rules both apps follow are in `TRUST.md`; read it before changing them,
and change it with them. Only the email standards are implemented,
and the only network destinations are the user's own mail servers, and a
message's image sources when the image policy allows them.

## Layout

The store crate, `store/` (`zirbe-store`), is the mail engine behind
`MailSource`: `imap.rs` (async-imap over tokio-rustls), `smtp.rs` (lettre),
`mime.rs` and `content.rs` (mail-parser, html2text, quote folding), `email.rs`
(a message's HTML for Web View, its embedded images inlined, and an attached
web page's), `folders.rs` (the folder list: special-use roles, modified UTF-7
names, the order shown),
`actions.rs` (which copies of a conversation's messages a change touches),
`received.rs` (how the user's mail server received a message, from its
Received headers, whether from a sender signed in to it or not), `owed.rs`
(work owed to the server: changes and sends it has not yet accepted,
saved with the account's cache, settled before every sync and applied to the
synced view until then), `design.rs` (whether an HTML message was laid out as
designed mail, a newsletter or a receipt, rather than written in a mail
program), `trackers.rs` and `data/trackers.txt` (whether an image is a tracker,
by its size, hiding, host or the account address in its URL, and Zirbe's own
list of tracker hosts), `broad.rs` (the free mail services, public suffixes and
hosts where anyone can publish that Known senders, Favorites and Approved sites
refuse to trust whole), `host.rs` (a host's registrable domain, public suffixes,
and the readable or encoded form it is shown in), `warnings.rs` (the sender
warnings: a name that claims a brand from another domain, invisible characters,
another address in the name, a reply sent to the user in a conversation the
user never wrote in, a domain that imitates one the user knows, an address
whose local part or first domain label mixes alphabets, and mail from the
account's own domain that its server received from a sender not signed in),
`brands.rs` (the brands and their domains that the brand and look-alike
warnings check), `links.rs`
(where a link leads after unwrapping, whether its site is approved, and the link
warnings), `attachments.rs` (an attachment's group, program, web page, risky or
ordinary, from its name, MIME type, first bytes and ZIP listing, the name it is
shown under, and the name it is judged and written under), `search.rs`
(word-start matching that ignores case and accents), `invite.rs` (the
text/calendar reader behind invitation cards), `kinds.rs` (the kinds a message
is, from its parts and headers, that notification rules match), `junk.rs` (the
local junk filter: a message's tokens from its sender, subject, text, links,
attachments and spam headers, an HTML stripper that keeps link addresses, and a
filter whose token strengths are combined with a chi-square test, trained by
Junk, Not Junk and each account's first folders, and whose score marks a
conversation likely junk), `thread.rs` (the conversation rules, as connected
components over the threading headers, and a list's title, its sender's domain
when the list names itself after a brand its sender is not), `compose.rs` (reply
recipients and the outgoing message), `secrets.rs` (keyring-core), `cache.rs` (one JSON file per account: its
settings on conversations, the work it owes, and the newest 300 messages of each
synced folder), `archive.rs` (one SQLite file per account, `*.mail.db`: a row
per message kept of a synced folder, the ids that thread it, and an FTS5 index of
its words, folded and split as `search.rs` does),
and `server.rs`, the `Server` and `Session` traits every IMAP, SMTP and keyring
call of the worker goes through, with `Live` as the real implementation. Its
tests in `store/src/tests/` drive a
`Store` through `MailSource` the way the window does: `worker.rs` against
`fake.rs`, an in-memory server that logs each command it receives and can be
told to fail one, and `live.rs`, ignored by default, against a real test
account, seeding and removing its own tagged messages. Its worker thread runs
tokio, syncs on a timer, and publishes snapshots the window reads without
waiting. Every sync lists each account's folders and fetches INBOX and Sent;
another folder is fetched only while it is the one open, and stays cached after.
Only the synced window and what was recalled from the archive are in memory. The
archive repeats what the server holds and nothing else, so a damaged one, or one
of an older `FORMAT`, is deleted and fills again; anything the server does not
hold belongs in the JSON file. After a sync the archive mirrors the synced
folders, and the rest of each thread in memory is recalled from it. A task per
account, on a connection of its own, lists the newest 5,000 messages of each
synced folder except Junk, Trash and Drafts every half hour, follows flags and
deletions, and downloads what the archive lacks. A message removed here is
remembered for a day, so a listing taken before the server caught up does not
bring it back. Search and Show Older Mail recall messages into the folder's
`recalled` set, which the JSON file leaves out.
Besides the two-minute timer, a task per account holds INBOX in IMAP IDLE in
25-second rounds and asks for that account's sync when the server reports a
change or the message count moves; new unread mail from others found by a sync
is queued for the window as arrivals, only after the snapshot holding those
messages is published, so an arrival's conversation is always in the list the
window reads. Downloads of a message from the server (an email for Web View or a
web bubble, an attachment, the quoted text) run on their own task beside the
sync, one at a time per account, and the emails built from them are kept in
memory for the session. The window asks for the newest designed email of the
first five conversations it lists ahead of time, unless HTML opens as text;
those downloads take a lane of their own per account, so they never hold up one
the user asked for. Each account keeps one connection for downloads, checked
with NOOP before it is used again and closed after three idle minutes; a
download that finds it busy opens its own and closes it after. A sent message's
raw text stays in the cache until its copy is seen in the Sent folder, and every
sync retries saving it there. An account's first junk training, and the one
read of every address its whole Sent folder was written to, run on a task of
their own beside the sync, on a connection of their own, and hand each batch to
the worker to apply; a task that fails is reported and not tried again until
Zirbe next starts. The app crate is the window: `app.rs` lays it out,
`list.rs` draws the conversation rows, `filter.rs` the list's filter and its
Known and Unknown views, `bubbles.rs` the messages, the address each came from
with its warnings, and their attachment chips, `sender_panel.rs` the panel
hovering over that address opens (the name the sender gives, the message's
warnings, Accept Name, and Add to Known senders with its confirmation listing
every warning on mail from that address), `web_bubble.rs` the newest HTML
message drawn inside its bubble, `files.rs` opening, saving, picking and
dropping files, `composer.rs` the new-conversation, forward and draft pane,
`people.rs` recipient suggestions drawn from the synced mail,
`people_and_sites.rs` the People and Sites window (known senders, favorites,
approved sites, image senders, image sites, blocked senders), `setup.rs` the
guided setup that fills the window until it is finished or skipped, and the
review of held mail behind its suggestions, and `contacts.rs` the desktop address book (Evolution Data Server over the session
bus: names and addresses for suggestions, photos for avatars from the card or a
local file and never a URL, checked each minute and reread when a book's
revision changes), `trust.rs` the view of the conversation list every window
read goes through, naming each person
by the name the user accepted, else the address book's, else none so the address
shows, deciding each message's warnings and first-message note, which
conversations are known, the warnings on mail from each address and domain, the
site a known sender vouches for, and the domains link look-alikes are compared
against, rebuilt when the synced list, the settings or the address book change,
`notify.rs` new-mail notifications and the unread count, `instance.rs` the one
Zirbe per profile (a lock in the cache folder; a second launch raises the
running window, over the session bus on Linux, and exits), `signin.rs` the
account form, `audio.rs` the audio player in a bubble (rodio), `media.rs` which
attachments are audio or video and a video's poster frame through ffmpeg,
`voice.rs` recording a voice message and preparing it to send, `video.rs` the
same for a video message, filmed by ffmpeg on Linux, `transcribe.rs`
running whisper-cli under the calling contract in
excelano/whisper.cpp-model-small's README, `demo.rs` the sample conversations
behind `--demo`, `link.rs` reading a list's `mailto:` unsubscribe address,
`link_panel.rs` the panel every link that does not open at once opens (its true
host, the facts and warnings about it, Approve Site and the ways to open it),
`file_panel.rs` the panel a program's or risky attachment's chip opens (what the
file is, with Save As or Open), `qr.rs` the web addresses read offline from the
QR codes in a picture, `fonts.rs` the font of anything a person wrote,
and `page.rs` the Web View: Blitz (`blitz-html`, pinned
to an exact beta) lays out and paints a message's HTML on its own thread into
tiles the reading pane draws, after adding a link after each image holding a QR
code and marking each link that does not open at once, finds the words Find
looks for in the text it laid out, and its `NetProvider` is
the only way the page reaches anything outside the message.

## Platforms

Linux and Windows are built; macOS is not. Code that differs by platform sits
behind `cfg(target_os)`: the keyring store in `store/src/secrets.rs`, the
desktop's light or dark setting and clock format in `src/system.rs` (the XDG
portal on Linux, the registry on Windows), notifications and the unread count
in `src/notify.rs` (the session bus on Linux, WinRT toasts and the taskbar
badge on Windows, which work only inside the MSIX package, whose identity they
need), the Mark of the Web on files written in `src/files.rs`, the empty window
icon on macOS in `src/main.rs`, and the Windows manifest `build.rs` embeds.
`src/win32.rs` is the one module that allows unsafe code: it raises the running
window on a second launch and tells a live process from a dead one. On Windows
what a person wrote is drawn with Segoe UI Emoji, in colour (`src/fonts.rs`),
while egui takes the window's own symbols from the fonts it bundles
(`monochrome_emoji_fonts`), because Windows' own fonts draw some of them as
empty boxes.
Transcription and the address book are Linux only. Paths come from `dirs`, except
inside the MSIX package, where `src/paths.rs` takes them from the package's own
storage so uninstalling removes them.

The Windows build runs on winwork: `stylo`'s build script needs Python there,
and `aws-lc-rs` compiles C, so a cross-target `cargo check` from Linux needs
the Windows SDK headers. `packaging/windows/build-msix.ps1` packages the
release build as the MSIX the Microsoft Store takes, `render-assets.sh`
redraws its images from `packaging/linux/zirbe.svg`, and `shots.ps1` takes the
Store screenshots with the `screenshot` feature. `packaging/store-listing.toml`
and `packaging/release-notes.toml` are what the Store shows, pushed by
`ship-winstore` on each release. `~/notes/desktop_app_from_the_start.md` lists
what a macOS lane would still need.

## Commands

    cargo test --workspace
    ZIRBE_TEST_ADDRESS=... ZIRBE_TEST_HOST=... ZIRBE_TEST_PASSWORD=... cargo test -p zirbe-store -- --ignored
    cargo run -- --demo
    ZIRBE_PASSWORD=... cargo run --example sync -p zirbe-store -- <address>
    cargo run --example signals -p zirbe-store -- --me <address> --inbox <dir> [--sent <dir>] [--sent-limit 300] [--spam <dir>]
    cargo run --release --example junk -p zirbe-store -- --inbox <dir> --spam <dir>
    cargo run --example parity -p zirbe-store -- tables <dir>
    cargo run --example parity -p zirbe-store -- vectors <file>
    ./packaging/debian/build-deb.sh
    ./packaging/linux/check-libraries.sh

The `screenshot` feature lets a build photograph its own window:
`ZIRBE_SCREENSHOT=<png>` saves one after `ZIRBE_SCREENSHOT_DELAY` seconds and
closes, `ZIRBE_SCREENSHOT_SIZE=<w>x<h>` sizes the window, and
`ZIRBE_SCREENSHOT_OPEN` opens a conversation by title, `new`, `settings`,
`people`, or `setup1` to `setup6` first. To drive it with keys and clicks, run it on `Xvfb` with
`DISPLAY` pointed there and `WAYLAND_DISPLAY` unset, or winit opens the window
on the session's Wayland display and `xdotool` reaches nothing; with no window
manager on `Xvfb`, clicks go to the window under the pointer, but keys reach
nothing until `xdotool windowfocus` gives the window the keyboard. The `sync`
example signs in, syncs, prints the conversations and signs out again in a
scratch profile. The `signals` example reads folders of `.eml` files, threads
them with the newest sent messages, and prints how often each sender warning
fires in the inbox and in spam, with examples, and a tracker candidates section
listing image hosts that look like trackers. The `junk` example reads a folder
of inbox and spam `.eml` files, runs 10-fold cross-validation of the junk filter
alone, and prints the share of the inbox marked and of the spam caught at each
threshold from 0.80 to 0.99. The `parity` example writes what zirbe-ios checks
its trust rules against: `tables` writes `Tables.swift`, `UnicodeData.swift` and
`IDNAData.swift` (the brand, free mail, shared host, click tracker and
attachment rules, the junk filter's constants and HTML entities, the other rule
tables, the Unicode skeleton, script, letter, space, normalization and lowercase
data the rules use, and the UTS 46 mapping, bidirectional classes, joining types
and marks the idna crate turns hosts into ASCII with) into a directory, and
`vectors` writes a JSON file of inputs (the junk filter's among them, with its
training set) with the answers this crate's rules give them, one case to a line.
Neither names a commit, so the output changes only when a table or case does.
The example reaches items this crate keeps internal through the hidden
`zirbe_store::parity` module. After a change to any table or rule, rerun both
and bring the output to zirbe-ios before its next build. Point `XDG_CONFIG_HOME`
and `XDG_CACHE_HOME` at a scratch directory to run against a live account
without touching the real profile.

## Rules

Messages are shown as text, except the newest message of a conversation when it
is designed HTML (list mail, or HTML that `design.rs` judges laid out), which
its bubble draws as HTML unless "HTML email opens" is set to a text bubble or
Web View. HTML is rendered only by Blitz, which runs no script: in that bubble,
and in Web View, which the user opens per message and where an attached web
page opens, under its message's sender. The page's `NetProvider` in
`src/page.rs` answers images embedded in the message or page and nothing else,
unless the image policy allows the message's images (Show Images, Always, a
sender known for images, or an image site); then it fetches the message's or
attached page's image sources (`<img>` `src` and `srcset`, `<picture>`
sources), never one `trackers.rs` judges a tracker,
judging every redirect hop, and keeps a response only if it is an image. Neither
it nor the page hands Blitz's SVG reader anything that leads
to gzip, which that reader inflates without limit: no gzip image, no SVG that
declares an entity or that its XML parser cannot read, and no SVG whose `href`
is a `data:` URL other than a PNG, JPEG, GIF or WebP whose bytes are that
picture, judged by the `roxmltree` and `data-url` crates the reader itself
uses. An inline `<svg>` is judged on the source Blitz will hand the reader, and
removed from the page when it fails, before the page's links are marked or its
pictures read for QR codes. Plain IMAP or SMTP without TLS is never
offered. ffmpeg (a recommended package) and whisper.cpp (a suggested one) run on
files in Zirbe's private runtime folder, and Zirbe never downloads a speech
model.
Server discovery is the offline table in `store/src/presets.rs`, never a
network lookup, because autoconfig and SRV lookups leak the address to a third
party. Don't commit, push or publish unless David asks.
