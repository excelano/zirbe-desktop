# Trust

This is the definition of trust that every Zirbe app follows: the Linux desktop
app in this repository and the iPhone and iPad app,
[zirbe-ios](https://github.com/excelano/zirbe-ios). A change to these rules is a
change to this file and to both apps.

## The user's lists

The user keeps three lists: Known senders, Favorites and Approved sites. Each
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
`gmail.com`, is refused when the user adds it; the user adds the address
instead. An entry of that kind already stored, in Known senders or Favorites, is
ignored when matching.

An address in the device's address book is a known sender, as an entry in
Known senders is.

## Who a sender is

The name shown for an address is the name the user accepted for it, else the
address book's name for it, else the address itself. The account's own
addresses show the name configured for the account. The name a sender writes in
its own headers is kept as the name it claims and is never shown as the
sender's name. Search finds a sender by the name it claims as well as by
the name shown and its address. This holds wherever a person is named: list rows, conversation
titles and headers, bubble labels, reply recipients, notifications, menus and
dialogs, composer suggestions, and invitation cards. Recipients of a reply are
written with the names shown, never the names claimed.

## Sites

An entry in Approved sites is a site's host. A site the user adds as a full link
is kept as that link's host. An entry that is a public suffix, such as
`github.io`, is refused when the user adds it, and one already stored is
ignored.

## How trust is granted

Trust is granted only by the user's deliberate acts: adding a known sender,
accepting a name, approving a site, adding a favorite or adding someone to the
address book. Replying to a sender,
syncing, reading a message or opening a link adds nothing to these lists.

## Blocked senders

Blocked senders are kept per account, by address. When an account syncs, mail
in its inbox from a blocked address moves to its junk folder.
