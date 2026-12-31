# Zirbe for the desktop

Zirbe is an email client that reads like a texting app while keeping real email
underneath. A conversation is an email thread, not a person, shown like a named
group chat, with the subject as the title, the people on the thread as the
members, and each message as a bubble in time order. Both Zirbe apps follow the
same [definition of a conversation](CONVERSATIONS.md),
which says how messages are grouped, when a private reply starts a conversation
of its own, and how reactions travel. Starting a new conversation means naming
it, and that name is the subject.

This is the primary Zirbe app, for Linux and Windows. The [Zirbe app for iPhone and iPad](https://github.com/excelano/zirbe-ios)
follows it, with the same principles. It speaks only the email standards (IMAP, SMTP and
MIME), has no backend and no telemetry, and connects to nothing but the mail
servers you sign in to.

## What it does

The window lists your conversations beside the one that is open. The list
starts on All Inboxes, every account's inbox together, and the menu at its top
switches to one account's folder instead; a conversation shows in each folder
holding one of its messages, always as the whole thread. A conversation can be
archived, trashed, moved, sent to Junk, flagged, pinned to the top or marked
read or unread from the buttons above it, from its right-click menu, or with
E for Archive, Delete for Trash and Shift+U for read or unread. The Up and Down
arrows step through the list; Shift with an arrow, Shift-click and Ctrl-click
pick several at once, and Ctrl+A or Select All in the ⋯ menu above the list
picks every conversation shown, which the same menu can also mark read. Filter
at the foot of the list narrows it to conversations that are unread or read,
plain text or HTML, from people or from mailing lists, flagged, with
attachments, or holding voice or video messages, and a conversation with a
voice or video message shows a microphone or a camera before its preview. Archive makes an Archive folder if the account has none, Delete
inside Trash removes for good after asking, and Empty Trash or Empty Junk at
the top of those folders deletes everything in them after asking, keeping any
mail that arrived since the last check. New mail in an inbox shows
within seconds, and while Zirbe is open but not in front it posts a
notification for each new message, which opens the conversation when clicked;
Settings can turn the notifications off. The unread count shows on the launcher
or the taskbar button. The search field above the list
(Ctrl+F) finds conversations by words or the start of words in their subject,
people and messages, ignoring case and accents, and can then ask the server for
older matches in the folder being shown, which Zirbe keeps once found. Zirbe
keeps the newest 5,000 messages of each inbox, Sent folder and folder you open
on this computer, downloading the older ones in the background: search covers
them without the server, a conversation shows its older messages, and Show
Older Mail at the end of the list adds the next ones. Junk, Trash and Drafts
keep the newest 300. Find in
Conversation (Ctrl+Shift+F) steps through the messages of one conversation that
match, and in an email drawn as a page it marks the words found and scrolls to
the first. Right-clicking a message replies to that message alone, forwards it with
its attachments, or copies its text, and hovering over it shows the day and
time it was sent.
Above the reply box are the people a reply reaches, any of whom can be left out
of it, and files can be attached with the paperclip or by dropping them on the
window. The microphone beside the paperclip records a voice message, which can
be played back before it goes and is sent as Voice Message.m4a, or as a WAV
file where ffmpeg is not installed. On Linux the camera beside it records a video
message of up to three minutes with the first camera and the default
microphone, shown as it films and played back in your video player before it
goes; it needs ffmpeg. On Linux, where whisper.cpp is installed, Zirbe
transcribes either recording on this computer and sends the transcript as the
message's text, as the iPhone app does, so the words reach a recipient in any
mail program; a voice or video message that arrives with no text is
transcribed too, its transcript shown in the bubble and found by search.
Settings says whether transcription is installed and what to install if not. A new conversation has Cc and Bcc, takes its name from its people when
it has no subject, suggests addresses from the mail already synced and from the
Linux desktop's address book, offers the same people as a searchable list under
Contacts, and can be saved to the server's Drafts folder instead of sent; opening a draft from the
Drafts folder brings it back to finish. Undo send in Settings holds a message
for a few seconds after Send, with an Undo that keeps it in the reply box. A
message that cannot go out yet, with
the computer offline or the server not answering, shows Waiting to send and goes
at a later check for mail, even after Zirbe restarts; one the server refuses
keeps a Retry button, and one refused while waiting is kept in Drafts. Moving a
conversation to Trash or Junk cancels a message in it that is still waiting and keeps
that message in Drafts. An
archive, move, delete or flag that does not reach the server is tried again at
every check for mail, and the conversation stays where you put it meanwhile. A
note between messages says when someone joins or leaves the conversation. Image attachments show as pictures under their message, fetched
when the message comes into view, and a picture you send shows at once. A
video shows its first frame that is not black and opens in the default player when clicked, and
an audio attachment plays in its bubble, with a bar to move through it. An invitation shows as a card with its time,
place and organizer, a Join button for Teams, Meet, Zoom and Webex links, and
Add to Calendar, which hands the invitation to the calendar application; answers
to it read as a line such as "Ana accepted". The right-click menu also reacts
to a message with 👍 👎 ❤ 😂 ‼ or ❓, shown at once and sent after five seconds
unless undone. Reactions are standard email reactions (RFC 9078), so each Zirbe
app shows the other's as badges, and so do mail programs that support the
standard, such as Delta Chat; Gmail's reactions show the same way. In Settings each account
can have a label and one of eight colors, shown as a dot beside its
conversations in All Inboxes; an account whose server starts refusing the saved
password says so there and takes a new one with Sign In Again; and the list can
show none to three lines of each conversation's latest message. Block, in a
conversation's menu, moves that sender's mail to Junk now and at every check
for mail after, until the sender is unblocked in Settings; Trash All from the
same menu moves every conversation in the folder shown whose mail comes only
from that sender to Trash. Unsubscribe, in the menu of a conversation from a
mailing list, sends the list's unsubscribe request through your own mail
server after asking, or opens the list's unsubscribe page in your browser when
that is all it offers. If the copy of a sent message cannot be
saved to the server's Sent folder, the status line says so and Zirbe keeps
trying at every check for mail. Mail you sent
is read from the account's Sent folder and sits on the right, so a thread reads
the same whichever program you answered it from. A reply goes to everyone in
the conversation and has the threading headers, so it stays in the thread
for every other mail program too. Mail from a mailing list reads as one conversation
named for the list, where a reply goes to the list and a reaction only to the
person who wrote the message. The quoted history that most mailers append
is folded away, leaving each bubble with what that message said, and a Show
quoted text link under the bubble brings it back.

Junk and Not Junk teach a filter on your device what you consider junk. Mail
from people you do not know that looks like your junk is marked Likely junk in
the list and arrives without a notification. The filter is never shared between
devices, and it never moves mail on its own: only Junk, Not Junk and Block do.

A program, a script or an installer is marked in red on its chip, and so is an
archive once Zirbe finds one inside, and none of them opens from Zirbe: clicking
one says what the file is and offers only Save As. An HTML attachment opens in
Web View with its links checked, not in your browser. A document that can run
macros, an archive Zirbe can't see into, or an attached email is marked in amber
and opens after a warning that says why. A file is judged by its bytes and the
list of files in it as well as by its name, so a program renamed `invoice.pdf`
still does not open, and no sender is trusted enough to change that. Invisible
characters in a file's name are shown written out and left out of the name it is
saved under, and a name that hides its real type says so. On Windows, every file
Zirbe opens or saves is marked as coming from the internet, so Office opens it
in Protected View. [TRUST.md](TRUST.md#attachments) states the rules.

It signs in to any IMAP and SMTP account with a password or an app-specific
password, and knows the servers of the large providers from the address alone.
More than one account can be signed in, and their conversations share one list.

After the first sign-in, a short setup shows how Zirbe presents senders and
links, then offers to review the mail on your computer and suggest people you
know, organizations that write often, and likely spam. Nothing is sent anywhere,
and nothing changes until you finish. Settings runs it again.

## Install

On Debian and Ubuntu, from the Excelano apt repository:

```
curl -fsSL https://excelano.com/apt/setup.sh | sudo sh && sudo apt install zirbe
```

ffmpeg, which encodes voice messages, records video messages and reads received
recordings and videos,
comes along as a recommended package. Transcription is optional and needs
whisper.cpp and its speech model, close to 500 MB, from the same repository:

```
sudo apt install whisper.cpp-tools whisper.cpp-model-small
```

On Windows, from the [Microsoft Store](https://apps.microsoft.com/detail/9NLZQ4LN5K3C).
Voice messages are encoded as M4A when ffmpeg is on the PATH, and there is no
transcription or address book.

## Building

It is a Rust workspace and builds with a current stable toolchain:

    cargo build --release
    ./packaging/debian/build-deb.sh

The second line writes a `.deb` to `dist/` with the desktop entry, icon and
manual page. `cargo run --release -- --demo` opens sample conversations without
an account.

## First run

Sign in with your email address, your name as others should see it, and the
password. iCloud, Gmail, Yahoo, AOL and Fastmail want an app-specific password
rather than the account's own, and the sign-in form says where to make one. The
servers are filled in from the address and can be changed under Servers before
signing in. Zirbe checks both servers before it keeps anything, then saves the
password in the system keyring (the Secret Service on Linux, Credential Manager
on Windows) under `service=zirbe`.

## Privacy

The newest message of a conversation, when it is a designed email such as a
newsletter or a receipt rather than a note written in a mail program, is
downloaded again from your server and drawn in its bubble as the sender laid it
out; older messages are shown as text and have Web View and Show Images at the
top of their bubbles, which draw that message's HTML in its bubble instead (or
in the reading pane, when Settings opens HTML email in Web View). Chat View
turns a drawn message back into text. Either way the HTML is drawn by Zirbe
itself with nothing loaded from the network until the Images setting or Show
Images allows it; pictures the sender embedded in the message always show. Show
Images loads the sender's linked pictures too (Hide Images stops them), which
can tell the sender you opened the message and roughly where you are. Settings
can show HTML email as text instead or open it in Web View, and sets when
pictures load without being asked: Never, From Known Senders (the default) or
Always. Always Show Images, beside Show Images, loads pictures for one sender or
for anyone at their domain, and a site's pictures can be allowed for every
message; those choices hold under Never too, and People and Sites lists them
to take back. Zirbe leaves out images it recognizes as trackers, such as a
1-pixel image or one that contains your address, and the message says how many
it left out. A link in Web View opens in your browser after a dialog shows
the site it really goes to, warns when the link's text names a different site
or the address is numeric or written in look-alike letters, and offers the
address without its tracking parameters. Apart from those images, the only
connections are to your own IMAP and SMTP servers. The microphone is open only
while a voice or video message is recording, the camera only while a video
message is, and transcription, on Linux, runs on this
computer, so a recording and its transcript go nowhere but into the message.
The junk filter's file, which holds words and addresses from your mail, stays
on this computer and is deleted when the last account signs out.
[SECURITY.md](SECURITY.md#what-zirbe-can-access) says what else Zirbe reads,
and [What Zirbe stores](SECURITY.md#what-zirbe-stores) where it keeps your
mail, settings and password.

## License

MIT. See [LICENSE](LICENSE).
