# Trust

This is the definition of trust that every Zirbe app follows: the Linux desktop
app in this repository and the iPhone and iPad app,
[zirbe-ios](https://github.com/excelano/zirbe-ios). A change to these rules is a
change to this file and to both apps.

## The user's lists

The user keeps five lists: Known senders, Favorites, Approved sites, Image
senders and Image sites. Each
list applies to all of the accounts on the device and is kept with the app's
settings on that device. The lists are not synced, either between devices or to
a mail server.

## Senders

An entry in Known senders or Favorites is an address or a domain. An address
entry matches that address, ignoring case. A domain entry matches addresses at
that domain and at its subdomains, so `example.com` matches `news@example.com`
and `news@mail.example.com`. An entry typed with a leading `@` is a domain.

An address entry in Known senders may hold a name the user accepted for that
address. A domain entry holds no name.

An entry that would trust everyone at a public suffix, such as `com`, `co.uk` or
`github.io`, or everyone with an account at a free mail service, such as
`gmail.com`, is refused when the user adds it to Known senders or Favorites, and
People and Sites says which of the two it is; the user adds the address instead.
An entry of that kind already stored, in either list, is ignored when matching,
for knowing a sender and for notifications limited to Favorites. The free mail
services are listed in `store/src/broad.rs`; public suffixes come from the
Public Suffix List.

An address in the device's address book is a known sender, as an entry in Known
senders is.

## Who a sender is

The name shown for an address is the name the user accepted for it, else the
address book's name for it, else the address itself. The account's own addresses
show the name configured for the account. The name a sender writes in its own
headers is kept as the name it claims and is never shown as the sender's name.
This holds wherever a person is named: list rows, conversation titles and
headers, bubble labels, reply recipients, notifications, menus and dialogs,
composer suggestions, and invitation cards. Wherever an address is shown, in
those places and in the lists of People and Sites, its hidden characters are
written out as their code points, and a domain whose labels mix alphabets is
shown in its encoded `xn--` form; any other domain is shown readable. When the
part of an address before the `@` mixes alphabets, each letter outside the
alphabet most of its letters are in (on a tie, the alphabet of its first letter)
is written out as its code point the same way, so `jоe` with a Cyrillic `о` is
shown `j<U+043E>e`. Alphabets are counted as Unicode's augmented script sets
(TR39), so Han with Hiragana and Katakana is one alphabet, as Japanese is
written, and so are Han with Hangul and Han with Bopomofo. Search
finds a sender by the name it claims as well as by the name shown and its
address. Recipients of a reply are written with the names shown, never the names
claimed.

The reading pane shows the full address of messages from someone else without
hovering, in one-to-one conversations too: above each run of messages from one
address, and again above any message with a warning or a note. Below the
address, two facts are noted without alarm: where replies go, when the message's
Reply-To is at another registrable domain than the sender's, and that it is the
first message from that address Zirbe holds, which is never noted on the user's
own mail or on a copy in the Drafts folder from one of the account's own
addresses. Web View, and a message's HTML maximized in the reading pane, show
the same address, warnings and notes above the page.

Hovering over a sender's address opens a panel with the name the sender claims,
its hidden characters written out, or "No name given", each other address at
which the user knows that name, and the message's warnings. It offers Accept
Name, which stores the claimed name on a Known senders entry for that address
and creates the entry, unless any message Zirbe holds from that address has a
warning, the name is already the one shown for the address, or the name is
itself a warning: it holds a brand the sender's domain is not one of, format
characters, or an address at another domain. A known sender's name is judged
that way too, since knowing a sender overrules its messages' warnings and not a
fault in its name. It offers Add to Known senders when the sender is not known;
when any message from that address has warnings, the panel first lists every
warning on mail from that address under "This clears:" and adds the sender only
when the user confirms. On the post that a private reply answers, the panel
lists that post's warnings, though its banner is hidden there. For a message
Zirbe has not judged, such as one Web View still shows after it has left its
conversation, the panel shows only the name it claims and the other addresses at
which the user knows that name. The panel changes nothing until the user clicks,
and Zirbe never prompts the user to accept a name.

## Sender warnings

A message from the user is mail the user really sent: it is from one of the
account's own addresses, and it is the copy held in the account's Sent folder.
When copies of a message share a Message-ID and one of them is in Sent, that
copy is the one shown and judged, so a message elsewhere cannot borrow the ID of
one the user sent. A message that only claims an own address in its From line,
outside Sent, is judged like anyone else's and drawn on the other side of the
conversation, with its address above it.

A message from an address that is not a known sender, and not from the user, is
checked for six warnings, unless it is a reaction. A message not from the user
is checked for the own domain warning, whether its sender is known or not. The sender's domain in these
rules is the registrable domain of its address. A domain holding a hidden
character, such as a zero-width space or a soft hyphen, is shown with that
character written out and judged as written, never with the character dropped,
so `pay<U+200B>pal.com` is not `paypal.com`.

A brand warning is given when the name the sender claims holds the name of a
brand as a whole word, and the sender's domain is neither one of that brand's
domains nor a subdomain of one. A name holds a brand's name when the two match
after both are folded: compatibility forms are normalized (NFKC, so full-width
letters become plain ones), format characters are dropped, and each word is
compared by its confusable skeleton (Unicode TR39), case ignored. Each word is
folded two ways, by taking its skeleton and then ignoring case, and by ignoring
case and then taking its skeleton, and a match by either counts, so `PayPal`
written with a Cyrillic `а`, with a zero-width joiner inside or as `PAYPAI`
still names PayPal, and `NETFLIX` names Netflix. The brands, their names and
their domains are listed in `store/src/brands.rs`, and no brand's domains include a
free mail service.

An invisible characters warning is given when the claimed name or the address
holds format characters, such as zero-width spaces or direction overrides.

An address in the name is warned when the claimed name holds an email address at
another domain than the sender's.

A fake reply is warned when the message's subject starts with a reply prefix,
such as `Re:`, `AW:` or `SV:`; the user's address is in its To or Cc; its
conversation holds no message the user really sent (the user's own post that a
private reply answers counts); none of the conversation's members is a known
sender or someone the user has written to; and it is not mailing list mail,
meaning it has neither `List-Id` nor `List-Unsubscribe`.

A look-alike domain is warned when the sender's domain differs from, and
imitates, the domain of a known sender, a favorite, an address in the address
book, one of the account's own addresses, an approved site or a brand. The two
domains are compared only when they share a public suffix. They imitate each
other when their first labels are one edit apart (one character added, removed
or changed, or two neighbouring characters swapped), which counts only when both
first labels have at least five characters, or when the two domains have the
same confusable skeleton (Unicode TR39), at any length. Two free mail domains
are never compared with each other.

A mixed script warning is given when the local part of the sender's address
mixes alphabets, or when the first label of the sender's domain, read as
Unicode, does.

An own domain warning is given when the sender's domain is one of the own
domains of the account that holds the message, and the account's mail server
received the message from a sender not signed in to it. An account's own
domains are the registrable domains of its address and aliases, other than a
free mail service or a public suffix, and an account has them only once Zirbe
holds a message in it from one of its own addresses that its server received
from a sender signed in, since only then is it known that the server records
sign-ins. How the server received a message is read from the topmost Received
header whose `with` clause names an SMTP protocol: `SMTP`, `ESMTP`, `ESMTPS`,
`UTF8SMTP` or `UTF8SMTPS` from a sender not signed in, and `ESMTPA`, `ESMTPSA`,
`UTF8SMTPA` or `UTF8SMTPSA` from one signed in (RFC 3848 and RFC 6531). The word
after `with` is read ignoring case, outside the header's comments and before the
`;` that starts its date. Those protocols are the `SMTP_PROTOCOLS` table in
`store/src/received.rs`. A message with no such header gets no own domain
warning. Knowing the sender does not overrule it: anyone can write a known
address in the From line, and the server's record says no one signed in sent
this message.

A mailing list's name is a claim as well. The list is judged by its deciding
message: the newest message with `List-Id` that the user did not really send.
When the name a list gives itself would draw a brand, invisible characters or
address in the name warning as the name of that message's sender, the list's
conversation is titled by that sender's domain instead, unless the only warning
is the brand warning, the sender's address would draw no invisible characters,
mixed script or look-alike warning of its own (look-alike judged against the
brands' domains), and, for each brand the name holds other than one the
sender's domain belongs to, a message with `List-Id` from one of that brand's
domains is held. When the deciding message has no sender address, the list is
titled by its identifier. `CONVERSATIONS.md` states the title in full.

A warning is shown as a banner above its message in the reading pane, and as a
mark before its conversation's title in the list. Warnings follow the lists and
the address book at once, without waiting for a sync. Adding a sender to Known
senders or Favorites overrules every warning about its messages but the own
domain warning, which the sender panel leaves out of "This clears:", so each offer
Zirbe makes to add a sender with warnings either asks first or is unavailable,
as the sender panel and the list's rows below describe; an entry the user types
in People and Sites is added as typed. Someone the user has written to is any
address on To or Cc of a message from the user that Zirbe holds; it only keeps
the fake reply warning away, and grants no name, no trust and no place in the
Known view.

A conversation is known when one of its own messages is from a known sender or
from the user, and none of its own messages has a warning. A copy in the Drafts
folder from one of the account's own addresses counts as from the user for this
rule alone, and only when no message from anyone else in the conversation is
older, since then the user started it; an unsent reply in someone else's
conversation does not count. A draft does not make its recipients people the
user has written to, and its bubble is drawn as anyone else's. The post that a
private reply answers, shown at the top of its conversation, is not one of the
conversation's own messages. Replying in an unknown conversation makes that
conversation known unless one of its own messages has a warning, and makes
neither the sender nor the sender's next conversation known.

The conversation list shows known conversations. A choice at its top, in All
Inboxes and in each folder, switches it between Known and Unknown, and the
Unknown choice shows how many unread messages the unknown conversations that
pass the list's filter hold there. A search finds conversations in both, and the
setting Show all senders together lists them in one list without the choice. The
views change only what the list shows: nothing moves on the server. A row of an
unknown conversation offers to add its sender to Known senders, by address or by
its domain when the domain is not one that would be refused, and to block the
sender. Adding the address is unavailable while any message from it has a
warning, and adding the domain while any message from an address at that domain
has one. The Favorites menu, on a row and in the conversation's header, cannot
add a sender with a warning on any of its messages; its hover text points to the
sender panel, which adds a warned sender after the user confirms.

## Sites

An entry in Approved sites is a site's host. A site the user adds as a full link
is kept as that link's host. An entry that is a public suffix, such as
`github.io`, is refused when the user adds it, and so is a host where anyone can
publish, such as a document-sharing service, a file host or a link shortener;
those hosts are the `SHARED_HOSTS` table in `store/src/broad.rs`, where a `*`
label matches any one label, so `objectstorage.*.oraclecloud.com` covers that
host in every region. A site with
one of those hosts under it, such as `amazonaws.com` above `s3.amazonaws.com`,
is refused as well, since an entry covers its subdomains. A click-tracking
service is refused too, since it forwards to other sites and approving it would
approve them all; Safe Links hosts count among them. Those are the
`CLICK_TRACKERS` table in `store/src/links.rs`. A stored entry the
rules refuse approves nothing, and People and Sites shows why under it.

## Images

A message's pictures from the network load by the Images setting: Never, From
Known Senders, which is the default, or Always. A picture loads when its
message is from a sender known for images. Under From Known Senders a sender is
known for images when it vouches (a known sender, a favorite or an address in
the address book, in a message with no sender warning), or is on Image senders
and the message has no sender warning. Under Never only the second counts: a
sender on Image senders, in a message with no sender warning. A conversation
the user replied in does not make its sender known. A picture whose site is on
Image sites loads in any message under every setting, and when it loads only
because of an image site, every web address it names (its `src`, each `srcset`
candidate, and each source of its `<picture>`) must be on an image site, or none
of them loads; an address of a picture embedded in the message does not count.
An entry in Image senders is an address or a domain as in Known senders, and an
entry in Image sites is a host that the rules for Approved sites refuse or
accept the same way, including the host offered in place of a domain with a
shared host under it.

Show Images loads one message's pictures, and Hide Images stops loading them,
image sites included. A message with a sender warning offers neither a sender nor
a domain to add to Image senders or Image sites, and a message from one of the
account's own addresses or aliases offers neither to add to Image senders. When
all of a message's pictures load, by Show Images, Always or a sender known for
images, on iPhone and iPad its CSS backgrounds, `background` attributes, video
posters and image inputs also load from any host that is not on the tracker list
and through any address that names none of the account's addresses or aliases;
the desktop loads none of these.

Trackers are left out under every setting, in Show Images, an image site, a
known sender, a message drawn in its bubble, Web View, an attached web page and
the reading of QR codes. An image is a tracker when it is one pixel or less in
either dimension, by its attributes or by an inline `width`, `height`,
`max-width` or `max-height`; when it is hidden, by `display:none`,
`visibility:hidden`, `opacity:0` or the `hidden` attribute; when its host is on
Zirbe's own list, `store/data/trackers.txt`; or when its address names one of
the account's addresses or aliases, written plain, percent-encoded, in base64,
or as an MD5 or SHA-256 hash in hex. A `<picture>` is one image, and a tracker
when any of its `<source>` or `<img>` elements is one by its attributes or
style. On the desktop every hop of a redirect is judged the same way, up to five
hops; on iPhone and iPad a hop is checked by content rules against the tracker
list and every written form of the account's addresses, except a form that
percent-encodes ordinary characters needlessly. When a picture loads only
because of an image site, every hop must stay on an image site, and on iPhone
and iPad a redirect is followed only to a host that one of the message's loaded
pictures names. A picture embedded in the message is not a tracker and is not
counted.

The message shows how many trackers were left out. A tracker of normal size on
the sender's own domain with no address in it is not caught.

## Links

A link is judged by where it leads. Two redirectors are recognized: a Microsoft
Safe Link, on any host under `safelinks.protection.outlook.com`, which wraps its
`url` parameter, and Google's `/url` path, in any case and with or without a
trailing slash, on any host whose registrable domain's first label is `google`
(`google.com`, `www.google.co.uk`, `www.google.de` and the like), which wraps
its `q` parameter, else its `url` parameter. A recognized redirector is followed
to the address it wraps, through any further wrapping. When the wrapped address
cannot be followed, because the parameter is missing, has no `https` or `http`
scheme, names no host or cannot be read, the link is judged as the redirector,
is never approved, and gets the unfollowed warning below. When the link's text
is itself a web address or a host, on a site other than the one the link leads
to (a `www.` prefix and subdomains of the text's host count as the same site),
the link leads to the address its text shows, written with `https://` when the
text has no scheme, so what the user read is what opens. The text counts as an
address only when its host ends in a label of at least two letters or an `xn--`
label, and surrounding parentheses and trailing punctuation are ignored. Text
with a scheme other than `https` or `http`, or with a user name or password
before its host, is never followed, and the link is judged as written. Redirects
are followed at most five levels deep; a link still wrapped after five is judged
as the redirect it stops at in the same way. A host is read without a trailing
dot and ignoring case. A link that cannot be read as an address, or that names
no host, is not judged.

A link's site is approved when its host matches an entry in Approved sites, as
the entry itself or a subdomain of it, ignoring case, or when the host's
registrable domain is the domain of a known sender that vouches for the
message, unless that domain is a free mail service, a public suffix or a host
where anyone can publish, from which anyone can write. A host where anyone can
publish, or a click-tracking service, is never approved, whatever the lists
hold. A sender vouches for a message when the sender is known and the message
raises no sender warning.

In a message drawn as HTML, in its bubble or in Web View, each link that leads
to an `https` or `http` address is drawn by where it leads; a `mailto:` link,
and a link that is not judged, is left as the sender drew it. A link to an
approved site with no link warning is left as the sender styled it. Any other
link's text is drawn in red (`#C62828`) and bold and is followed by its host in
parentheses in the same style, unless the link holds only text, with no element
inside it, and that text is itself an address on the host's site by the rule
above. A link that holds an image and no text gets a yellow lock badge over the
image's top left corner in place of the host, and no badge while the image is
not shown; a link with neither text nor an image is followed by its host. With
"Show links as their addresses" on, each link with text is written as the host
and path it leads to, the path cut to 60 characters, and a link that holds only
an image keeps its image. The written address is drawn as the host after a link
is: the sender's styling cannot shrink it below 15 pixels, hide, move, zoom,
float, clip, strike through or space it out, and the link around it cannot do
those things to it either. An approved link's address keeps the sender's colour,
any colour the sender chooses, transparent included, since the site is approved
and the link opens at once; a marked link's address is red and bold, and no fill
can make it transparent. The page is drawn again when Approved sites, the
setting or the sender's vouching changes. The marking resists a sender's styling
of the link and its host: their colour, spacing and generated text cannot be
overridden, the host's font size is never below 15 pixels, a link cannot clip
its own text, and marks a message writes itself are removed before the page is
marked. Both 15 pixel floors are in the page's own pixels: a page wider than the
space it is shown in is scaled down to fit, in either app, and the address and
host with it, so they can be drawn smaller than 15 pixels on the screen. A
message can still cover, strike through, clip, fade, filter or scale part of its
own page from an element around or beside a link, and text beside a link can
imitate or extend its address or host, so the marking is not the guarantee; the
link panel, which every link that does not open at once opens, always shows the
true host.

A link is checked for six warnings, about the host it leads to. A numeric
address warning is given when the host is an IPv4 or IPv6 address. An
international letters warning is given when any label of the host is written
in its encoded `xn--` form; it shows both the name as it reads and as it is. A
WordPress warning is given when a segment of the path, ignoring case, is
`wp-admin`, `wp-content` or `wp-includes`, where a hacked site keeps a
phishing page. A look-alike warning is given when the host's registrable domain
imitates a domain the sender look-alike warning compares against, by the same
rules. An outside brand warning is given when the name the message's sender
claims holds a brand's name, by the brand warning's rule, and the host is
neither one of that brand's domains nor a subdomain of one; when the host is a
click-tracking service, the warning says that where the link ends up is not
known until it opens. The click-tracking services are the `CLICK_TRACKERS`
table in `store/src/links.rs`, matched as the entry itself or a subdomain of
it. An unfollowed warning is given when the link is still a recognized
redirect, because its wrapped address cannot be followed or it is wrapped more
than five levels deep, since where it ends up is not known. A host where
anyone can publish gets no warning, because links to one are common in
legitimate mail; the link is marked as shared instead, a plain fact that who
wrote the page is unknown.

A QR code in a picture is read as a link. In an image attachment, and in an
image in a message drawn as HTML (one the message holds, or a remote one once
the image policy has loaded it, as Images describes), each QR code whose content is
an `https` or `http` address with a host becomes a chip under the picture that
names the host it leads to; a code holding anything else, such as text or a
phone number, is ignored. An attachment's chip is drawn in red unless its site
is approved and it has no link warning, and a chip in a page is marked like any
other link there. A chip is judged as a link in a message drawn as HTML is, with
the same warnings. Codes are read on the device, nothing is fetched to read
them, and a picture of more than 40 million pixels is not read.

Approving a link's site approves the registrable domain of its host, which on a
platform that gives customers their own subdomains, such as `github.io`, is that
customer's subdomain. When that domain has a host where anyone can publish under
it, the host itself is approved instead, so a link to `www.google.com` approves
`www.google.com` and not `google.com`. The `approvable_site` function in
`store/src/broad.rs` makes this choice for the link panel and for image sites,
and decides what Approved sites refuses. Approving is not offered for a numeric
address, a host where anyone can publish, a click-tracking service, a domain the
rules refuse as too broad, a link with any warning, or a link in a message with
a sender warning.

Clicking a link in a message drawn as HTML, or a QR code's chip, opens it at
once when its site is approved and it has no link warning, even when its sender
has a warning, since the user approved where it leads. Any other link, and every
other web link Zirbe offers outside a message's page (a meeting's join link, a
list's unsubscribe page), opens the link panel first, and nothing opens until
the user chooses. The panel shows the sender's address and the message's sender
warnings; the host the link leads to, its registrable domain larger than the
rest; the full address, cut to 300 characters; when the link's text named the
site it opens, the host the message linked to instead; that the host is a
click-tracking service, or one where anyone can publish, when it is; and each
link warning. It offers Approve Site and Open when approving the site is
offered, Open Once, Open Without Tracking when the address holds tracking
parameters, Copy Address and Cancel. When a link warning or a sender warning
applies, Approve Site and Open is not offered, Open Once reads Open Anyway, and
it and Open Without Tracking stand apart after Cancel, which holds the keyboard
focus.

## Attachments

Each attachment is sorted into one of four groups: programs, web pages, risky
files and ordinary files. The group alone decides what Zirbe does with the
file. Who sent it plays no part, so a known sender, a favorite or an approved
site never makes a file easier to open.

A program never opens from Zirbe. Its chip is red and marked ⛔, and clicking
it, or choosing Open or Save As from its menu, opens a panel that says what the
file is, such as "This is a Windows program." or "This archive holds a program:
setup.scr.", and that Zirbe doesn't open programs. On the desktop the panel
offers Save As; on iPhone and iPad it offers nothing more, and a program is
neither shared to another app nor saved to Files.

A web page opens in Web View, Zirbe's own view of a message's HTML, and never
in a browser. Its links are judged, marked and opened as the
links of a message drawn as HTML are, with the page's message standing for it,
so the warnings and the vouching of that message's sender apply. Its pictures
from the network load by the rules in Images. On iPhone and iPad a saved web
archive (`.mht` or `.mhtml`) does not open, and its chip says it opens only in
Zirbe for desktop.

A risky file can run something or hides what it holds. Its chip is marked ⚠,
and it opens only after a panel names the risk, such as "This document can run
macros." or "Zirbe can't check what's inside this archive.", with Open and
Cancel, Cancel holding the keyboard focus. Save As on the desktop saves it
without the panel. On iPhone and iPad, QuickLook previews a risky file without
the panel, since QuickLook runs nothing, and the panel comes before the file is
shared to another app or saved to Files.

An ordinary file opens as any file does.

A file's group is the most dangerous of what its name, its MIME type, and, once
the file is downloaded, its first bytes and its ZIP listing say it is, ranked
program, web page, risky, ordinary. The extensions and MIME types of each group
are the tables in `store/src/attachments.rs`. Programs include scripts,
shortcuts, launchers, installers, disk images, files that change a device's
settings, and other files mail programs block because they can be used to run
code. Web pages are HTML, saved web archives (`.mht`) and SVG. Risky files are
documents that can run macros (the macro-enabled Office formats, the legacy
binary Office formats and flat OpenDocument files), documents that can run
commands or open other files (OneNote, web queries and SYLK), archives, and
attached emails, whether named `.eml`, `.emlx` or `.msg` or sent as a
`message/rfc822` part, whose warning says Zirbe can't check what is inside them.

A name is judged by its real extension: the part after the last dot of the
name Zirbe writes to disk, described below, ignoring case. So
`report.pdf.exe.` and `invoice<U+202E>fdp.exe` are judged as `.exe`, and
`run.bat` followed by a tab as `.bat`. A MIME type is judged without its
parameters, ignoring case.

A file whose bytes begin as a Windows, Linux or Mac program (`MZ`, ELF or
Mach-O), a script (`#!`), a Windows shortcut or a desktop launcher
(`[Desktop Entry]`) is a program, and one that begins with HTML markup (the
starts shared-mime-info knows HTML by, such as `<!doctype html`, `<html`,
`<div`, `<p` and `<!--`, after any byte order mark and white space, ignoring
case) is a web page, whatever its name says. A Microsoft compound file, the
container of the legacy Office formats and of Outlook's `.msg`, is at least
risky, as a document that can run macros. A file that begins with a ZIP
signature, or ends with a ZIP's directory, is judged by its listing as well.

The listing is read from the ZIP's central directory alone. Nothing is
decompressed or unpacked. An entry's name is read as UTF-8 when the ZIP flags it
so, and as Latin-1 otherwise. An entry with an Info-ZIP Unicode Path field has
that name judged as well, and whichever of its two names is more dangerous
counts. An entry's name is judged both as Zirbe would write it and with its
leading dots kept, as an unzip tool keeps them, so an entry named `.exe` is a
program. When any entry's name, or the name of a folder in its path, sorts as a
program, the whole file is a program and its panel names that entry. Otherwise
an encrypted entry makes the file risky, with a warning that nothing inside it
can be checked. A file holding `[Content_Types].xml` is Office Open XML: risky
as a macro document when an entry in any folder is named `vbaProject.bin`, and
ordinary otherwise. A file holding a `mimetype` entry is OpenDocument: risky as
a macro document when it has entries under a `Basic` or `Scripts` folder at its
top, written with either separator, and ordinary otherwise. Any other ZIP, a
Slipcase included, is a risky archive whatever its name, so renaming a ZIP never
makes it ordinary. An entry whose name sorts as risky, such as an archive, a
macro document or an attached email, makes the file risky. A ZIP that cannot be
listed is risky, with a warning that Zirbe can't read its list of files: one
that is truncated or damaged, split across disks, or holds more than 10,000
entries or an entry name longer than 1,024 bytes. RAR, 7z and other archive
formats are not read. Their names and types make them risky.

Before a file is downloaded, its chip shows the group its name and MIME type
give. When it is downloaded to open or save, its bytes can raise the group and
never lower it, and the open or save follows the raised group: a "PDF" whose
bytes are a program does not open, and its chip shows it as a program for the
rest of the session.

Wherever an attachment's name is shown, its invisible and direction characters,
and any white space other than a single space between two visible characters,
are written out as their code points, as an address's hidden characters are.
The name Zirbe writes to disk, to open a file or as Save As's suggestion, is
the name it judges: its invisible and direction characters are removed, its
trailing dots and white space of any kind trimmed, `/ \ : < > " | ? *` and
control characters replaced with `_`, and its leading dots and white space
trimmed, so a file manager shows its real extension. A name whose part before
its first dot is a Windows device name, such as `CON`, `NUL`, `COM0` or `LPT1`,
gets a leading `_`, and a name with nothing left is written `attachment`. A
name longer than 255 bytes of UTF-8 or 255 UTF-16 units loses the end of the
part before its last dot, so its extension stays.

A name hides its real type when it holds invisible or direction characters or
ends in dots or white space, when its extension is not plain ASCII, when two or
more white space characters come before its extension, or when a program's name
has a second extension a person would trust, such as a document's, a picture's
or an archive's, as `invoice.pdf.exe` does and `jquery.min.js` does not.
Wherever the file's verdict is shown, in its panel, its chip's hover text and
above it in Web View, such a name gets a line naming the extension it really
ends in.

On Windows, every file Zirbe writes, to open it or by Save As, gets a
`Zone.Identifier` stream marking it as from the internet (`ZoneId=3`), so
Office opens it in Protected View and SmartScreen checks a program before it
runs. When the stream cannot be written, the file still opens or saves.

## How trust is granted

Trust is granted only by the user's deliberate acts: adding a known sender,
accepting a name, approving a site, adding a favorite or adding someone to the
address book, one at a time or by finishing the guided setup. Replying to a
sender, syncing, reading a message or opening a link adds nothing to these lists.

## Guided setup

The guided setup opens in place of the mail list once: after the first account
signs in, or at the first launch of a version that has it. Settings opens it
again. It explains how senders, unknown conversations and links are shown, then
asks before it reviews mail. The review reads only the mail held on the device
and sends nothing. Skipping changes nothing, and what the user checks takes
effect only at Finish.

The review makes three lists, and a list with nothing in it is passed over:

- People are the To and Cc addresses of messages from the user, those written to
  most first, each checked. An address is left out when it is the user's own,
  known already, a mailing list's posting address, or has a warning on any mail
  held from it, and so are the recipients of a message whose subject is only
  "unsubscribe". Finishing adds each address to Known senders with the newest
  name the user's own mail wrote for it, unless that name would draw a brand,
  invisible characters or address in the name warning. A name from received
  mail is never used.
- Organizations are the registrable domains, not the user's own, that sent five
  or more messages now in the inbox from addresses not known. A free mail
  service, a public suffix and a host where anyone can publish are left out. One
  is checked only when at least three of those messages were opened and no mail
  held from the domain has a warning, and the row says which of the two is
  missing. Finishing adds the domain to Known senders.
- Likely spam is each inbox conversation the user has not written in that has a
  sender warning or is likely junk, with each reason, and none is checked.
  Finishing does to it what Junk does and blocks the sender of its first
  message, unless that address is the user's own or known, since a forged
  message names an address that is not its sender's.

## Blocked senders

Blocked senders are kept per account, by address. When an account syncs, mail in
its inbox from a blocked address moves to its junk folder.

## Junk

Junk moves a conversation's messages to the account's junk folder and teaches
the device's junk filter that their tokens are junk, unless the sender is the
user's own address. After Junk, a conversation whose first sender is one
address, not the user's own and not known, offers to block that sender. Not Junk
teaches the filter that the messages are good and, in a junk folder, moves them
back to the inbox. Zirbe moves mail on the server only for Junk, Not Junk and
blocking, never by the filter's verdict.

The filter is one per device, shared by every account, and is never synced. A
message's tokens are its sender address, the registrable domain of the sender
and of a different Reply-To address (an address without an `@` has no domain),
the words of its subject, the words of its
text, the registrable domain of each `http` or `https` address in its text or
in an HTML message's `href` and `src` attributes, whether it is HTML, from a
list, which attachment groups it holds, and the spam headers: a `yes` in
X-Spam-Flag, and a score from X-Spam-Status, else X-Spam-Score, else the stars
of X-Spam-Level, at or above 5. A word is a run of letters and digits, lowercase,
three to 24 characters; a longer run is the token `long:` and its first four
characters. Format characters, such as zero-width spaces and joiners and soft
hyphens, are ignored in a word: they neither end it nor count in it. HTML is
read up to its first 4 MB and reduced to text by Zirbe's own reader, which drops
scripts, styles, comments and hidden elements and decodes entities, and at most
the first 32 KB of a message's text, after that reduction, is read. An element
is hidden when it has the `hidden` attribute, or its `style` attribute declares
`display:none`, `visibility:hidden`, `opacity:0` or a font size of zero, in any
unit. A hidden element is dropped whole, from its start tag through the end tag
that closes it as a stack of open elements would, the links and pictures inside
it included; one that no end tag closes is kept, and a void element such as
`img` or `br` is never dropped. A message's text bubble leaves out the same
hidden elements.

On first sight of an account the filter learns from the newest 500 messages of
its junk folder, except mail from the user's own addresses, and of its inbox:
inbox mail counts as good only when it arrived at least a day ago, has no sender
warning and is not from a blocked sender. Each message is learned once, and a
later Junk or Not Junk replaces what it was learned as.

A message scores from 0 to 1 by combining its most telling tokens, at most 150
of those whose chance of being junk is at least 0.1 away from 0.5, each chance
tempered toward 0.5 by how rarely the token has been seen. The filter judges a
message junk at a score of 0.8 or more, and judges nothing until it has learned
from at least 20 junk and 20 good messages. A conversation is marked Likely junk
when its newest inbox message is judged junk. It is never marked when it is
known, when the user wrote in it, when its newest inbox message is from an
address the user has written to and has no sender warning, or when the user
taught the filter that message as good. A marked conversation notifies nothing.

Each device learns on its own, so two devices can disagree about the same
message.
