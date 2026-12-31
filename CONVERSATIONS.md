# Conversations

This is the definition of a conversation that every Zirbe app follows: the
Linux desktop app in this repository and the iPhone and iPad app,
[zirbe-ios](https://github.com/excelano/zirbe-ios). A change to these rules is a
change to this file and to both apps.

## What a conversation is

A conversation is an email thread, not a person. Messages are joined by the
RFC 5322 `Message-ID`, `In-Reply-To` and `References` headers: two messages
belong together when one names the other, or when both name the same message,
even one that was never received. The same person writing under five subjects
produces five conversations, which is correct email behavior. Subjects alone
never join messages; the one place a subject counts is a reply that lost its
threading headers, below.

A conversation reads like a named group chat. Its title is the subject of its
oldest message, with its reply and forward prefixes removed: `Re:`, `AW:`,
`SV:`, `VS:`, `Antw:`, `Odp:`, `Ynt:` and `Rif:` mark a reply, and `Fwd:`,
`Fw:` and `WG:` a forward, each with or without a counter such as `Re[2]:`.
Its members are everyone on `From`, `To` and `Cc` across its messages, the
account's own addresses aside. Its messages are bubbles in time order.

The account's own addresses are the one it signs in with and any others the
user lists for it in settings, such as aliases. They count as the user
everywhere these rules mention people.

## Replying

A reply goes to the people on the message it answers, the newest one unless the
user picked another: its sender and everyone on its `To`, as `To`, and everyone
on its `Cc`, as `Cc`, the account's own addresses aside. When that message
names a `Reply-To` (RFC 5322 §3.6.2), the reply goes to the `Reply-To`
addresses in place of its sender; a `Reply-To` that names only the account's
own addresses is ignored. The conversation's members still come from `From`,
`To` and `Cc`. A mailing list's conversation replies to the list instead, below.

## Read and unread

Opening a conversation marks its messages read as they come into view. Mark
Unread marks one message unread: the newest, by date, from someone other than
the account's own addresses. The conversation then counts as unread, and the
user's own messages stay as they were.

## A reply that lost its threading headers

Some mail programs reply without `In-Reply-To` or `References`, and a reply's
parent can be missing from what an app holds. Such a message joins an existing
conversation when all of these hold: its subject starts with a reply prefix,
not a forward; none of its threading headers names a message held; its subject
without prefixes equals the conversation's title; its people, the account's own
addresses aside, are exactly the conversation's members; and the conversation
has a message from the 30 days before it. Otherwise it starts a conversation of
its own.

## Mailing lists

A message with a `List-Id` header (RFC 2919) belongs to the conversation of its
list, one per list and account, whatever its threading headers say. So does a
message without one that is addressed, in `To` or `Cc`, to a posting address
the list's mail names in `List-Post` (RFC 2369). Lists and their posting
addresses are learned only from mail the user did not really send (`TRUST.md`):
no copy of a message the user sent, in Sent or any other folder, gives a list,
so a forged copy cannot move the user's message into a list or teach Zirbe a
posting address. Nor is a posting address ever taken from an address that is a
person: one the account holds a plain message from, that the user did not
really send and that has no `List-Id` in any copy of it, or one the user knows
as a sender by an address entry, in Known senders, Favorites or the address
book (`TRUST.md`); addresses are compared in lower case. A list whose
`List-Post` names such an address has no posting address, and its mail still
joins its conversation by `List-Id`. Someone the user writes to who has never
written back and is not known can still be named, and a list whose address once
sends plain mail, such as a moderation notice, keeps its own mail but no longer
collects the user's posts. The user's posts join a list by their recipients
alone, every copy of one placed with its Sent copy, so a post to a list from
which nothing else is held is an ordinary conversation until other mail from the
list arrives. The list's name, from the `List-Id` phrase or its identifier when
the phrase is empty, and its posting address are read from the deciding message,
the newest message with `List-Id` that the user did not really send. The
conversation's title is the list's name, judged against the deciding message.
When the name, as the name of that message's sender, would draw a brand,
invisible characters or address in the name warning, the title is the
registrable domain of that sender's address instead, so a list cannot name
itself after a brand its sender is not; the name stands when the brand warning
is the only one, the sender's address would draw no invisible characters, mixed
script or look-alike warning of its own (look-alike judged against the brands'
domains), and, for each brand the name holds other than one the sender's domain
belongs to, a message with `List-Id` from one of that brand's domains is held.
When the deciding message has no sender address the title is the list's
identifier. An identifier or domain in the title is shown as `TRUST.md` shows a
domain. Its members are everyone on `From`, `To` and `Cc` across its messages,
the posting address and the account's own addresses aside; a list conversation
shows no notes of people joining or leaving, and no reply inside it splits off.

A reply to the conversation goes to the list's posting address, with the
subject of the message it answers. A reaction goes only to the person who wrote
the message reacted to. A reply sent to that person alone, not to the list, is
a private reply under the rule below, with the list message as its context.

## Private replies

A reply leaves its thread and starts a conversation of its own when it is
private to the message it answers. The message a reply answers is the one named
by its `In-Reply-To`, or failing that the newest message named in its
`References` that is held. Comparing the people on each, the account's own
addresses aside, the reply is private when it shares no one with the message it
answers, or when it goes to one person while that message went to several. An
answer to a message sent to many people by Bcc is the common case.

Replies to a private reply stay with it unless they are private in turn. The
new conversation shows the message it answers at its top as context. That
message still belongs to the conversation it came from, so archiving or
deleting the private conversation never moves it.

A reaction and an answer to a meeting invitation never split off, whoever they
go to. They stay with the message they answer.

## Meeting messages

Some services send a meeting's updates and answers without `In-Reply-To` or
`References`. The `UID` of a meeting's calendar part counts as a threading
identifier, so the messages that carry it join one conversation, under a check
that they belong to the meeting. The earliest message held with a given `UID`
decides the meeting's organizer and attendees; messages sent at the same moment
are ordered by the lower `Message-ID`, a message without a `Message-ID` sorting
before one with, then by folder name, then by IMAP UID. That message is held to
the same check as every other. A message with an empty `UID` never qualifies.

A message qualifies when its method is `REQUEST`, `CANCEL` or `PUBLISH` and its
calendar part names the same organizer as the earliest message, or when its
method is `REPLY` or `COUNTER`, it is from one of the earliest message's
attendees and, if both name an organizer, the organizer is the same. An
organizer's or attendee's address is its `EMAIL` parameter when it has one, and
its `mailto:` value otherwise, and addresses compare ignoring case. When the
earliest message names no organizer, only a `REPLY` or `COUNTER` from its
attendees qualifies. A message that does not qualify stays apart even with the
same `UID`, such as a meeting that moved to another organizer. The account's
own messages count like anyone else's.

Outside mailing lists, whole threads join: a qualifying message brings the
conversation its headers already place it in, so an invitation sent as a reply
in an email thread pulls that thread together with the meeting's other
messages. The mailing list rule and the private replies rule apply after this.
A qualifying message with no list of its own belongs to the list conversation
of the earliest qualifying message of that `UID` that has one, so an
invitation posted to a list stays in the list's conversation and its updates
join it there; the other messages of an update's own thread do not follow it.

## Meeting cards

A message whose calendar part is a `REQUEST`, `CANCEL` or `PUBLISH` carries a
card, and so does one whose part is a `REPLY` or `COUNTER`. A message carries
none when it has no calendar part, and a context message at the top of a
conversation carries none.

The messages of one meeting are grouped by `UID` and `RECURRENCE-ID`, so the
series and each of its occurrences are groups of their own. Only `REQUEST`,
`CANCEL` and `PUBLISH` messages belong to a group. Messages in a group are
compared by newness, the tuple of `SEQUENCE`, `DTSTAMP` and the message's date,
in that order. A message without a `DTSTAMP` is read as stamped at its own
date. Copies of one message that share a `Message-ID` are the same message,
whatever folder holds them, and never replace one another. When two messages
of a group tie on newness, the one later in the conversation's order is the
newest. The conversation's order is by date, and messages of equal date keep
the order of the held copies: the INBOX, then Sent, then the other folders by
name, then unfiled messages, and within a folder by IMAP UID.

The newest message of a group is Live, whatever its method, so a cancellation
that is newest keeps its Open in Calendar button. Every earlier message of the
group is Replaced, or Cancelled when the newest message cancels. A message
cancels when its method is `CANCEL` or its calendar part says
`STATUS:CANCELLED`. A cancellation of the series, one without a
`RECURRENCE-ID`, also makes Cancelled every card of that `UID` whose group's
newest message is older than it, the series' occurrences included, so a series
invited again after the cancellation stays Live. Across groups the comparison
is by `DTSTAMP` alone, or by the message's date when there is none, because
each occurrence counts its own `SEQUENCE`. A `REPLY` or `COUNTER` card is
always Live.

An invitation card is marked Updated when its message has a `SEQUENCE` above
zero or the group holds an older message. A `REPLY` or `COUNTER` card is never
marked Updated.

The user's answer appears on the Live card of an invitation. It is the newest by
message date of the `REPLY` and `COUNTER` messages of the same group that are
from one of the account's own addresses, its main address or an alias, are not
held only in the Drafts folder (a copy filed anywhere else counts), and have a
`SEQUENCE` at least that of the Live invitation or are dated after it. A reply
or counter from anyone else is never the user's answer, whoever its attendee
lines list. In a qualifying message the answer is that of the attendee line with
a participation status whose address the account owns, and when there is none,
of the only attendee line with a status. The answer names the address of the
owned attendee line, the first such in the calendar part when several, or the
message's `From` when it took the only attendee line with a status, trimmed and
in lower case. A Live card that cancels does not show it.

When an invitation is addressed to one of the account's aliases, or to several
of its addresses and not the main one, the card records the first of the
account's addresses it names as the one invited. It records nothing when the
main address is among the attendees.

A card's title is the summary of its own calendar part, except for a `CANCEL`
or `REPLY`, whose summary some services prefix with `Canceled: `,
`Cancelled: `, `Accepted: `, `Declined: `, `Tentative: ` or
`Tentatively accepted: `. When the conversation holds a `REQUEST` or `PUBLISH`
of the same `UID` with a summary, the newest, preferring the same group, gives
the title of every `CANCEL`, `REPLY` and `COUNTER` card. Otherwise the
prefix is removed, ignoring case, from a `CANCEL` or `REPLY` summary.

## Signatures

A bubble shows a message's own text without the signature under it, and a
Signature control below the text that opens and closes it. The signature begins
after the first line above the quoted history that is only `--`, or at the first
such line a mail program adds by itself: `Sent from my` and at most 30 more
characters, or a line beginning `Sent from Outlook`, `Get Outlook for` or `Sent
via`, ignoring case. It ends where the quoted history begins. A message with no
other text shows whole and has no control, and neither does a signature with no
text. List previews leave the signature out.

## Copies

A message filed in more than one folder is one bubble in its conversation, and
each folder holding a copy shows the whole conversation. An action on a
conversation applies to the copies of its own messages, never to a context
message.

## Reactions

A reaction follows RFC 9078. It is a reply to the message it reacts to, sent
through the user's own SMTP server like any other mail, answering its target
through `In-Reply-To`. Its body is a single `text/plain; charset=utf-8` part
marked `Content-Disposition: reaction` and holding only the emoji. It goes to
everyone in the conversation, except in a mailing list, where it goes to the
target's author. A Zirbe app also writes the emoji in an `X-Zirbe-Reaction`
header, which earlier versions read, and reads that header when it is present.

A Zirbe app reads a reaction from a message that has `In-Reply-To` and a part
marked `Content-Disposition: reaction`, either its whole body or the first part
of a multipart body. It shows the reaction as a badge on the message named by
`In-Reply-To` rather than as a bubble. A newer reaction from the same person to
the same message replaces the earlier one, and an empty one withdraws it.

A reaction to a message the app does not hold, such as one in a folder it has
not fetched, makes no conversation of its own, counts as no unread message and
posts no notification. It shows as its badge once that message is held.

## Notifications

Every new message arrives, syncs and counts as unread the same way; these
rules decide only whether it posts a notification. Mail the user sent, mail
already read, a reaction that withdraws an earlier one and mail outside the
inbox never notify, and the rules below apply to the rest.

A message has one or more kinds, read from its headers and MIME structure when
it is stored, never from a body fetched for the purpose.

| Kind | A message has it when |
|---|---|
| Plain text | It has a body and no HTML part. |
| Formatted text | It has a body with an HTML part. |
| Pictures | It carries an image attachment. |
| Audio | It carries an audio attachment. |
| Video | It carries a video attachment. |
| Other attachments | It carries an attachment that is none of the three above. |
| Invitations | It carries a calendar part whose method is any other than `REPLY` or `COUNTER`, or cannot be read, or it carries a calendar file (`application/ics`, or a name ending `.ics`) and no calendar part. |
| Invitation replies | It carries a calendar part whose method is `REPLY` or `COUNTER`. |
| Reactions | It is a reaction, as defined above. |
| Newsletters and lists | It has `List-Id`, `List-Unsubscribe`, or `Precedence: bulk` or `list`. |
| Automatic notices | It is a delivery report (`multipart/report`), a read receipt (`message/disposition-notification`), or has `Auto-Submitted` other than `no`. |
| Anything else | None of the above applies. |

Kinds combine, so a text with a voice clip is Plain text and Audio, with these
exceptions. A newsletter, a reaction, an invitation and an invitation reply are
not also Plain or Formatted text. An automatic notice is only Automatic notices,
and an encrypted message (PGP/MIME, or S/MIME `smime.p7m` that is not only
signed) is only Anything else. Attachments are recognized by their MIME type or
their file name's extension. Signature parts (`signature.asc`, `smime.p7s`),
encryption parts, the calendar part of an invitation and the `.ics` copy of it
that some senders attach beside it, and images under 100 KB that carry a
`Content-ID` and are not marked as an attachment are not attachments for this
purpose, since they come with ordinary mail. Every message has at least one
kind, because Anything else catches what the others do not.

For each kind the user chooses who may notify: Everyone, Known senders,
Favorites or Nobody, each narrower than the one before. A known sender is one in
Known senders or Favorites, or in the address book, as `TRUST.md` defines.
Favorites is one list of addresses and domains. An address matches itself,
ignoring case, and a domain matches itself and its subdomains; an entry typed
with a leading `@` is a domain. Each conversation is set to Default, Always
notify or Mute.

For one arriving message, the decision runs in this order. If new mail
notifications are off, it does not notify. If its conversation is set to Mute,
it does not notify, and if set to Always notify, it does. Otherwise it notifies
when any of its kinds allows its sender, where Everyone allows every sender,
Known senders allows a known sender, Favorites allows a sender on the Favorites
list, and Nobody allows none. A message with no sender address is allowed only
by Everyone.

Every kind starts at Everyone, Favorites starts empty, and every conversation
starts at Default, so out of the box every message notifies. When several
messages arrive together and they are summarized as one notification, the
count is of the messages that passed.

The unread counts inside the app count every unread message. The app's badge,
on its icon or launcher entry, is a notification shown outside the app, so it
counts the unread inbox messages the app holds that these rules let notify at
the moment it is drawn. Muting a conversation or changing a rule changes the
badge at once, and with new mail notifications off the badge is empty.
