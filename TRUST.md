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

## Sites

An entry in Approved sites is a host. It matches itself and its subdomains, so
`example.com` matches `www.example.com`. A site the user adds as a full link is
kept as that link's host.

## How trust is granted

Trust is granted only by the user's deliberate acts: adding a known sender,
accepting a name, approving a site or adding a favorite. Replying to a sender,
syncing, reading a message or opening a link adds nothing to these lists.

## Blocked senders

Blocked senders are kept per account, by address. When an account syncs, mail
in its inbox from a blocked address moves to its junk folder.
