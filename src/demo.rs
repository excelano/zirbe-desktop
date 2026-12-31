// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::collections::HashSet;
use std::sync::{Arc, Mutex, mpsc};

use base64::Engine;

use chrono::{DateTime, Duration, Local, NaiveTime, TimeZone, Utc};
use zirbe_store::{
    Account, Alert, Arrival, Change, Conversation, Copy, Draft, FolderInfo, Kind, MailSource,
    Message, Person, Recall, Reply, Role, Scope, Status, is_audio, is_video,
};
use zirbe_store::{Attendee, Class, Filter, Invite, Method, Moment, mark_cards};

use crate::settings::Settings;

const ME: &str = "sam@example.com";
const ALIAS: &str = "sam.rivera@example.com";

pub struct Demo {
    conversations: Mutex<Arc<Vec<Conversation>>>,
    account: Mutex<Account>,
    blocked: Mutex<Vec<String>>,
    filter: Mutex<Arc<Filter>>,
    #[cfg(test)]
    pub recalled: Mutex<Vec<Recall>>,
}

static WRITTEN_TO: std::sync::LazyLock<Arc<HashSet<String>>> =
    std::sync::LazyLock::new(Arc::default);

fn person(name: &str, address: &str) -> Person {
    Person {
        name: Some(name.to_string()),
        address: address.to_string(),
        claimed: None,
    }
}

fn me() -> Person {
    person("Sam Rivera", ME)
}

fn at(days_ago: i64, hour: u32, minute: u32) -> DateTime<Utc> {
    let date = Local::now().date_naive() - Duration::days(days_ago);
    let time = NaiveTime::from_hms_opt(hour, minute, 0).expect("a time of day");
    Local
        .from_local_datetime(&date.and_time(time))
        .earliest()
        .expect("a local time")
        .with_timezone(&Utc)
}

struct Line {
    from: Person,
    when: DateTime<Utc>,
    text: &'static str,
    signature: Option<&'static str>,
    attachments: &'static [&'static str],
    seen: bool,
}

fn line(from: Person, when: DateTime<Utc>, text: &'static str) -> Line {
    Line {
        from,
        when,
        text,
        signature: None,
        attachments: &[],
        seen: true,
    }
}

fn conversation(key: &str, title: &str, members: Vec<Person>, lines: Vec<Line>) -> Conversation {
    let messages: Vec<Message> = lines
        .into_iter()
        .enumerate()
        .map(|(index, line)| {
            let mine = line.from.is(ME);
            let to = if mine {
                members.clone()
            } else {
                members
                    .iter()
                    .filter(|person| !person.is(&line.from.address))
                    .cloned()
                    .chain(std::iter::once(me()))
                    .collect()
            };
            Message {
                junk_tokens: Vec::new(),
                receipt: None,
                arrived: None,
                mailbox: if mine { "Sent" } else { "INBOX" }.to_string(),
                uid: index as u32 + 1,
                message_id: Some(format!("<{key}.{index}@example.com>")),
                in_reply_to: None,
                references: Vec::new(),
                from: Some(line.from),
                to,
                cc: Vec::new(),
                reply_to: Vec::new(),
                subject: title.to_string(),
                date: line.when,
                text: line.text.to_string(),
                quoted: !mine && index > 0,
                signature: line.signature.map(str::to_string),
                transcript: None,
                attachment_types: Vec::new(),
                calendar_files: Vec::new(),
                attachments: line
                    .attachments
                    .iter()
                    .map(|name| name.to_string())
                    .collect(),
                seen: line.seen,
                partial: false,
                html: !mine,
                list: false,
                designed: (!mine && title == NEWSLETTER) || title == LINKS,
                mailing_list: None,
                flagged: false,
                reaction: None,
                invite: None,
                waiting: false,
                card: None,
                in_drafts: false,
                in_sent: mine,
                warnings: Vec::new(),
                first_from: false,
                kinds: Vec::new(),
            }
        })
        .collect();
    let mut found = Conversation {
        key: key.to_string(),
        account: ME.to_string(),
        title: title.to_string(),
        list: None,
        members,
        messages,
        starts_with_context: false,
        unread: 0,
        in_inbox: false,
        flagged: false,
        pinned: false,
        alert: Alert::Default,
        known: false,
        likely_junk: false,
        copies: Vec::new(),
    };
    settle(&mut found);
    found
}

fn kinds_of(message: &Message) -> Vec<Kind> {
    if message.reaction.is_some() {
        return vec![Kind::Reactions];
    }
    let mut kinds: Vec<Kind> = message
        .attachments
        .iter()
        .map(|name| match name {
            name if is_audio(name) => Kind::Audio,
            name if is_video(name) => Kind::Video,
            _ => Kind::OtherAttachments,
        })
        .collect();
    if let Some(invite) = &message.invite {
        kinds.push(match invite.method {
            Method::Reply | Method::Counter => Kind::InvitationReplies,
            _ => Kind::Invitations,
        });
    } else if message.designed {
        kinds.push(Kind::Newsletters);
    } else {
        kinds.push(if message.html {
            Kind::FormattedText
        } else {
            Kind::PlainText
        });
    }
    kinds.sort();
    kinds.dedup();
    kinds
}

fn junk_words() -> Vec<String> {
    ["winner", "prize", "claim", "urgent", "lucky"]
        .map(String::from)
        .into()
}

fn trained_filter() -> Filter {
    let good: Vec<String> = ["meeting", "agenda", "lunch", "hike", "garden"]
        .map(String::from)
        .into();
    let mut filter = Filter::default();
    for i in 0..TRAINED_EACH {
        filter.train(&format!("demo-junk-{i}"), &junk_words(), Class::Junk);
        filter.train(&format!("demo-good-{i}"), &good, Class::Good);
    }
    filter
}

fn settle(conversation: &mut Conversation) {
    for message in &mut conversation.messages {
        message.kinds = kinds_of(message);
        message.attachment_types = message
            .attachments
            .iter()
            .map(|name| attachment_type(name).to_string())
            .collect();
    }
    let messages = &conversation.messages;
    conversation.unread = messages.iter().filter(|message| !message.seen).count();
    conversation.in_inbox |= messages.iter().any(Message::in_inbox);
    conversation.flagged = messages.iter().any(|message| message.flagged);
    conversation.copies = messages.iter().map(Copy::of).collect();
}

fn archived(mut conversation: Conversation) -> Conversation {
    for message in &mut conversation.messages {
        if message.in_inbox() {
            message.mailbox = "Archive".into();
        }
    }
    conversation.in_inbox = false;
    settle(&mut conversation);
    conversation
}

fn folder(name: &str, depth: usize, role: Option<Role>, unread: u32) -> FolderInfo {
    FolderInfo {
        name: name.into(),
        label: if name == "INBOX" {
            "Inbox"
        } else {
            name.rsplit('/').next().unwrap_or(name)
        }
        .into(),
        depth,
        role,
        selectable: true,
        unread,
    }
}

const AGENDA: &str = "Agenda: roadmap review, staffing, budget. Join from your computer or phone.\nDial-in: +1 555 0100, conference ID 123 456 789#.\nThis meeting was sent by the organizer's calendar service.";

fn meeting(
    key: &str,
    title: &str,
    from: Person,
    sent: DateTime<Utc>,
    invite: Invite,
) -> Conversation {
    let mut found = conversation(
        key,
        title,
        vec![from.clone()],
        vec![line(from, sent, AGENDA)],
    );
    found.messages[0].invite = Some(invite);
    settle(&mut found);
    found
}

fn event(uid: &str, summary: &str, organizer: &Person) -> Invite {
    Invite {
        method: Method::Request,
        uid: uid.into(),
        summary: summary.into(),
        organizer: Some(organizer.clone()),
        attendees: vec![Attendee {
            address: ME.into(),
            name: Some("Sam Rivera".into()),
            answer: None,
            claimed: None,
        }],
        ics: "BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n".into(),
        ..Invite::default()
    }
}

fn demo_account() -> Account {
    Account {
        address: ME.into(),
        name: "Sam Rivera".into(),
        imap_host: "imap.example.com".into(),
        imap_port: 993,
        smtp_host: "smtp.example.com".into(),
        smtp_port: 587,
        colour: Some(0),
        aliases: vec![ALIAS.into()],
        ..Account::default()
    }
}

fn meetings() -> Vec<Conversation> {
    let dana = person("Dana Whitfield", "dana@contoso.example");
    let jo = person("Jo Park", "jo@example.org");
    let teams = "https://teams.example.com/l/meetup-join/19";
    let hours = |days: i64, hour: u32, length: i64| {
        (
            Some(Moment::At(at(-days, hour, 0))),
            Some(Moment::At(at(-days, hour, 0) + Duration::hours(length))),
        )
    };

    let (start, end) = hours(3, 14, 1);
    let mut planning = meeting(
        "planning",
        "Quarterly planning",
        dana.clone(),
        at(1, 9, 0),
        Invite {
            start,
            end,
            location: "Microsoft Teams Meeting".into(),
            join: Some(teams.into()),
            ..event("planning@contoso.example", "Quarterly planning", &dana)
        },
    );

    planning.messages[0].attachments = vec![
        "attachment".into(),
        "invite.ics".into(),
        "agenda.pdf".into(),
    ];
    planning.messages[0].calendar_files = vec![0, 1];

    let mut review = meeting(
        "review",
        "Design review",
        dana.clone(),
        at(2, 9, 0),
        Invite {
            start: hours(4, 10, 1).0,
            end: hours(4, 10, 1).1,
            location: "Room 4".into(),
            ..event("review@contoso.example", "Design review", &dana)
        },
    );
    let mut update = review.messages[0].clone();
    update.uid = 2;
    update.message_id = Some("<review.1@example.com>".into());
    update.date = at(1, 11, 0);
    update.invite = Some(Invite {
        start: hours(4, 15, 1).0,
        end: hours(4, 15, 1).1,
        location: "Room 7".into(),
        sequence: 1,
        ..event("review@contoso.example", "Design review", &dana)
    });
    review.messages.push(update);
    settle(&mut review);

    let mut dinner = meeting(
        "dinner",
        "Offsite dinner",
        dana.clone(),
        at(3, 9, 0),
        Invite {
            start: hours(5, 19, 2).0,
            end: hours(5, 19, 2).1,
            location: "Harbour Grill".into(),
            ..event("dinner@contoso.example", "Offsite dinner", &dana)
        },
    );
    let mut cancel = dinner.messages[0].clone();
    cancel.uid = 2;
    cancel.message_id = Some("<dinner.1@example.com>".into());
    cancel.date = at(1, 16, 0);
    cancel.invite = Some(Invite {
        method: Method::Cancel,
        cancelled: true,
        sequence: 1,
        summary: "Canceled: Offsite dinner".into(),
        start: hours(5, 19, 2).0,
        end: hours(5, 19, 2).1,
        location: "Harbour Grill".into(),
        ..event("dinner@contoso.example", "Offsite dinner", &dana)
    });
    dinner.messages.push(cancel);
    settle(&mut dinner);

    let mut answered = meeting(
        "answered",
        "Hiring sync",
        dana.clone(),
        at(2, 8, 0),
        Invite {
            start: hours(2, 13, 1).0,
            end: hours(2, 13, 1).1,
            join: Some("https://meet.example.com/abc-defg-hij".into()),
            attendees: vec![Attendee {
                address: ALIAS.into(),
                name: None,
                answer: None,
                claimed: None,
            }],
            ..event("sync@contoso.example", "Hiring sync", &dana)
        },
    );
    let mut reply = answered.messages[0].clone();
    reply.uid = 2;
    reply.mailbox = "Sent".into();
    reply.message_id = Some("<answered.1@example.com>".into());
    reply.date = at(2, 8, 30);
    reply.from = Some(person("Sam Rivera", ALIAS));
    reply.to = vec![dana.clone()];
    reply.seen = true;
    reply.html = false;
    reply.text = String::new();
    reply.quoted = false;
    reply.attachments = vec!["invite.ics".into()];
    reply.calendar_files = vec![0];
    reply.invite = Some(Invite {
        method: Method::Reply,
        attendees: vec![Attendee {
            address: ALIAS.into(),
            name: None,
            answer: Some("ACCEPTED".into()),
            claimed: None,
        }],
        ..event("sync@contoso.example", "Accepted: Hiring sync", &dana)
    });
    answered.messages.push(reply);
    settle(&mut answered);

    let service = person("cPanel", "cpanel@hosting.example.net");
    let mut website = meeting(
        "website",
        "Website handover",
        service,
        at(1, 7, 0),
        Invite {
            start: hours(6, 9, 1).0,
            end: hours(6, 9, 1).1,
            ..event("handover@hosting.example.net", "Website handover", &jo)
        },
    );
    website.members = vec![jo.clone()];
    website.messages[0].from = Some(person("cPanel", "cpanel@hosting.example.net"));

    let fair = meeting(
        "fair",
        "Book fair",
        jo.clone(),
        at(0, 7, 0),
        Invite {
            method: Method::Publish,
            start: Some(Moment::Day((Local::now() + Duration::days(8)).date_naive())),
            end: Some(Moment::Day(
                (Local::now() + Duration::days(10)).date_naive(),
            )),
            location: "Town hall".into(),
            more_events: 2,
            attendees: Vec::new(),
            ..event("fair@example.org", "Book fair", &jo)
        },
    );

    let mut all = vec![planning, review, dinner, answered, website, fair];
    let me = demo_account();
    for found in &mut all {
        mark_cards(&mut found.messages, &me);
    }
    all
}

impl Demo {
    pub fn new() -> Demo {
        let ana = person("Ana Lopez", "ana@example.org");
        let ben = person("Ben Okafor", "ben@example.net");
        let mira = person("Mira Hoffmann", "mira@example.de");
        let lisa = person("Lisa Chen", "billing@cedarworks.example");
        let club = person("Priya Nair", "priya@example.org");
        let outfitter = person("Fernweh Outfitters", "news@fernweh.example");
        let garden = person("Lindenmoor Garden Centre", "hello@lindenmoor.example");
        let mason = person("Harrowgate Masonry", "office@harrowgate-masonry.example");
        let parcel = person(
            "Tidewell\u{200b} Parcel Desk",
            "desk@tidewell-parcel.example",
        );
        let statement = person("notices@glenmoor-pay.example", "mail@quillmoor.example");
        let freight = person("Corin Vale", "corin@vale-freight.example");
        let prize = person("Prize Desk", "winner@prize-desk.example");
        let conversations = vec![
            conversation(
                "hike",
                "Saturday hike",
                vec![ana.clone(), ben.clone()],
                vec![
                    line(
                        ana.clone(),
                        at(0, 8, 12),
                        "Forecast says clear skies Saturday. Still on for the ridge trail?",
                    ),
                    line(me(), at(0, 8, 30), "Yes! I can drive. Trailhead at 7:30?"),
                    line(
                        ben.clone(),
                        at(0, 9, 2),
                        "7:30 works. I'll bring the coffee and the good map.",
                    ),
                    Line {
                        seen: false,
                        ..line(
                            ana.clone(),
                            at(0, 9, 41),
                            "Perfect. Sending the route so nobody gets lost this time.",
                        )
                    },
                    Line {
                        attachments: &["ridge-loop.gpx"],
                        seen: false,
                        ..line(
                            ana.clone(),
                            at(0, 9, 42),
                            "Eleven kilometres, mostly shade.",
                        )
                    },
                ],
            ),
            conversation(
                "invoice",
                "Invoice 2026-114",
                vec![lisa.clone()],
                vec![
                    Line {
                        attachments: &["invoice-2026-114.pdf"],
                        ..line(
                            lisa.clone(),
                            at(1, 15, 5),
                            "Hello Sam, the invoice for the October work is attached. Payment is due on the 30th.",
                        )
                    },
                    line(
                        me(),
                        at(1, 16, 20),
                        "Thanks Lisa, it's with accounts and will go out this week.",
                    ),
                ],
            ),
            conversation(
                "visit",
                "Visiting Munich",
                vec![mira.clone()],
                vec![
                    line(
                        mira.clone(),
                        at(3, 19, 45),
                        "We fixed the dates: the 12th to the 19th of December. Does the guest room still work for you?",
                    ),
                    line(
                        me(),
                        at(3, 20, 10),
                        "It does, and the Christmas market is a ten minute walk.",
                    ),
                    Line {
                        attachments: &["Voice message.wav"],
                        ..line(
                            mira.clone(),
                            at(2, 7, 55),
                            "Wonderful. I'll bring Lebkuchen.",
                        )
                    },
                ],
            ),
            conversation(
                "trail-notes",
                NEWSLETTER,
                vec![outfitter.clone()],
                vec![Line {
                    seen: false,
                    ..line(
                        outfitter.clone(),
                        at(1, 6, 30),
                        "Winter routes, a pack that carries a week, and a free waxing evening at the shop on the 14th.",
                    )
                }],
            ),
            conversation(
                "spring-offers",
                LINKS,
                vec![garden.clone()],
                vec![Line {
                    attachments: &[QR_ATTACHMENT],
                    seen: false,
                    ..line(
                        garden.clone(),
                        at(1, 9, 10),
                        "Spring offers, a seed list, and a short survey on what you grow.",
                    )
                }],
            ),
            conversation(
                "wall-quote",
                "Re: Quote for the garden wall",
                vec![mason.clone()],
                vec![Line {
                    seen: false,
                    ..line(
                        mason.clone(),
                        at(2, 11, 15),
                        "Thanks for confirming the quote. To hold the stone for you, please transfer the deposit by Friday. The account details are below.",
                    )
                }],
            ),
            conversation(
                "missed-delivery",
                "Delivery attempt missed",
                vec![parcel.clone()],
                vec![Line {
                    seen: false,
                    ..line(
                        parcel.clone(),
                        at(2, 14, 40),
                        "We could not deliver your parcel today. Choose a new delivery day within three days or it goes back to the sender.",
                    )
                }],
            ),
            conversation(
                "statement",
                "Your statement is ready",
                vec![statement.clone()],
                vec![Line {
                    seen: false,
                    ..line(
                        statement.clone(),
                        at(3, 8, 5),
                        "Your November statement is ready to view. Sign in to see your balance and recent activity.",
                    )
                }],
            ),
            conversation(
                "files",
                FILES,
                vec![freight.clone()],
                vec![
                    Line {
                        attachments: &["setup.exe", "invoice.pdf.exe", "scan.pdf", "photos.zip"],
                        seen: false,
                        ..line(
                            freight.clone(),
                            at(0, 10, 4),
                            "Here is the installer for the new tracking app, the invoice, the scanned delivery note, and the photos from the depot.",
                        )
                    },
                    Line {
                        attachments: &["budget.xlsm", "statement.html", "menu.pdf"],
                        seen: false,
                        ..line(
                            freight.clone(),
                            at(0, 10, 6),
                            "And the budget, your account statement and Friday's lunch menu.",
                        )
                    },
                ],
            ),
            conversation(
                "prize",
                PRIZE,
                vec![prize.clone()],
                vec![Line {
                    seen: false,
                    ..line(
                        prize.clone(),
                        at(1, 16, 20),
                        "Congratulations, you are our lucky winner. Claim your prize today, this urgent offer ends soon.",
                    )
                }],
            ),
            archived(conversation(
                "books",
                "Book club: November",
                vec![club.clone(), ana.clone()],
                vec![
                    Line {
                        signature: Some("Priya Nair\nRiverside Book Club\nEvery last Tuesday"),
                        ..line(
                            club.clone(),
                            at(9, 18, 0),
                            "November's pick is The Overstory. We meet on the 24th at mine.",
                        )
                    },
                    line(
                        ana.clone(),
                        at(9, 18, 40),
                        "Finally. I've had it on the shelf for a year.",
                    ),
                ],
            )),
        ];
        let mut conversations = conversations;
        conversations.extend(meetings());
        if let Some(prize) = conversations.iter_mut().find(|c| c.key == "prize") {
            prize.messages[0].junk_tokens = junk_words();
        }
        if let Some(hike) = conversations.iter_mut().find(|c| c.key == "hike") {
            hike.messages[0].invite = Some(zirbe_store::Invite {
                method: zirbe_store::Method::Request,
                uid: "hike@example.com".into(),
                recurrence_id: None,
                stamp: None,
                summary: "Ridge trail hike".into(),
                start: Some(zirbe_store::Moment::At(at(-5, 7, 30))),
                end: Some(zirbe_store::Moment::At(at(-5, 13, 0))),
                location: "North trailhead car park".into(),
                organizer: Some(zirbe_store::Person {
                    name: Some("Ana Lopez".into()),
                    address: "ana@example.com".into(),
                    claimed: None,
                }),
                attendees: Vec::new(),
                join: None,
                sequence: 0,
                cancelled: false,
                more_events: 0,
                ics: "BEGIN:VCALENDAR\r\nEND:VCALENDAR\r\n".into(),
            });
            let mut thumbs_up = hike.messages[2].clone();
            thumbs_up.message_id = Some("<hike.reaction@example.com>".into());
            thumbs_up.in_reply_to = Some("<hike.1@example.com>".into());
            thumbs_up.reaction = Some("👍".into());
            thumbs_up.text = "Reacted 👍 to “Yes! I can drive.”".into();
            thumbs_up.html = false;
            hike.messages.push(thumbs_up);
            hike.messages.sort_by_key(|message| message.date);
            settle(hike);
        }
        Demo {
            conversations: Mutex::new(Arc::new(conversations)),
            account: Mutex::new(demo_account()),
            blocked: Mutex::new(Vec::new()),
            filter: Mutex::new(Arc::new(trained_filter())),
            #[cfg(test)]
            recalled: Mutex::default(),
        }
    }
}

impl MailSource for Demo {
    fn status(&self) -> Status {
        Status::Synced(Utc::now())
    }

    fn accounts(&self) -> Vec<Account> {
        vec![self.account.lock().expect("demo lock").clone()]
    }

    fn loaded(&self, _scope: &Scope) -> bool {
        true
    }

    fn locked(&self, _account: &str) -> bool {
        false
    }

    fn blocked(&self, _account: &str) -> Vec<String> {
        self.blocked.lock().expect("demo lock").clone()
    }

    fn update_account(&self, account: Account) {
        let mut known = self.account.lock().expect("demo lock");
        known.label = account.label;
        known.colour = account.colour;
    }

    fn block(&self, _account: &str, address: &str, on: bool) {
        let mut blocked = self.blocked.lock().expect("demo lock");
        blocked.retain(|known| known != address);
        if on {
            blocked.push(address.to_string());
        }
    }

    fn set_people(&self, _people: HashSet<String>) {}

    fn conversations(&self) -> Arc<Vec<Conversation>> {
        Arc::clone(&self.conversations.lock().expect("demo lock"))
    }

    fn junk_filter(&self) -> Arc<Filter> {
        Arc::clone(&self.filter.lock().expect("demo lock"))
    }

    fn written_to(&self) -> Arc<HashSet<String>> {
        Arc::clone(&WRITTEN_TO)
    }

    fn folders(&self, _account: &str) -> Vec<FolderInfo> {
        let unread = self
            .conversations()
            .iter()
            .flat_map(|conversation| &conversation.messages)
            .filter(|message| message.in_inbox() && !message.seen)
            .count() as u32;
        vec![
            folder("INBOX", 0, Some(Role::Inbox), unread),
            folder("Drafts", 0, Some(Role::Drafts), 0),
            folder("Sent", 0, Some(Role::Sent), 0),
            folder("Archive", 0, Some(Role::Archive), 0),
            folder("Junk", 0, Some(Role::Junk), 0),
            folder("Trash", 0, Some(Role::Trash), 0),
            folder("Projects", 0, None, 0),
            folder("Projects/Zirbe", 1, None, 0),
        ]
    }

    fn open(&self, _scope: &Scope) {}

    fn send(&self, draft: Draft) -> Reply {
        let mut guard = self.conversations.lock().expect("demo lock");
        let mut conversations: Vec<Conversation> = guard.as_ref().clone();
        let key = draft
            .in_reply_to
            .as_deref()
            .and_then(|parent| {
                conversations.iter().find(|conversation| {
                    conversation
                        .messages
                        .iter()
                        .any(|message| message.message_id.as_deref() == Some(parent))
                })
            })
            .map(|conversation| conversation.key.clone());
        let message = Message {
            junk_tokens: Vec::new(),
            receipt: None,
            arrived: None,
            mailbox: "Sent".into(),
            uid: 0,
            message_id: Some(format!(
                "<{}@example.com>",
                Utc::now().timestamp_nanos_opt().unwrap_or_default()
            )),
            in_reply_to: draft.in_reply_to.clone(),
            references: draft.references.clone(),
            from: Some(me()),
            to: draft.to.clone(),
            cc: draft.cc.clone(),
            reply_to: Vec::new(),
            subject: draft.subject.clone(),
            date: Utc::now(),
            text: draft.body.clone(),
            quoted: false,
            signature: None,
            transcript: None,
            attachment_types: Vec::new(),
            calendar_files: Vec::new(),
            attachments: draft
                .attachments
                .iter()
                .map(|file| file.name.clone())
                .collect(),
            seen: true,
            partial: false,
            html: false,
            list: false,
            designed: false,
            mailing_list: None,
            flagged: false,
            reaction: draft.reaction.clone(),
            invite: None,
            waiting: false,
            card: None,
            in_drafts: false,
            in_sent: true,
            warnings: Vec::new(),
            first_from: false,
            kinds: Vec::new(),
        };
        match key.and_then(|key| conversations.iter_mut().find(|c| c.key == key)) {
            Some(conversation) => {
                conversation.messages.push(message);
                settle(conversation);
            }
            None => {
                let members = draft.to.iter().chain(&draft.cc).cloned().collect();
                let mut started = conversation(&draft.subject, &draft.subject, members, Vec::new());
                started.messages.push(message);
                started.in_inbox = true;
                settle(&mut started);
                conversations.push(started);
            }
        }
        conversations.sort_by_key(|conversation| std::cmp::Reverse(conversation.latest()));
        *guard = Arc::new(conversations);
        let (sender, receiver) = mpsc::channel();
        let _ = sender.send(Ok(()));
        receiver
    }

    fn mark_read(&self, conversation: &Conversation) {
        self.change(
            std::slice::from_ref(conversation),
            &Scope::AllInboxes,
            Change::Read(true),
        );
    }

    fn change(&self, chosen: &[Conversation], scope: &Scope, change: Change) {
        let mut guard = self.conversations.lock().expect("demo lock");
        let mut conversations: Vec<Conversation> = guard.as_ref().clone();
        for conversation in conversations
            .iter_mut()
            .filter(|conversation| chosen.iter().any(|c| c.key == conversation.key))
        {
            let destination = match &change {
                Change::Archive => Some("Archive".to_string()),
                Change::Trash => Some("Trash".to_string()),
                Change::Junk => Some("Junk".to_string()),
                Change::Move(name) => Some(name.clone()),
                _ => None,
            };
            if change == Change::NotJunk {
                for message in conversation
                    .messages
                    .iter_mut()
                    .filter(|message| scope.shows(&message.mailbox))
                {
                    message.mailbox = "INBOX".to_string();
                    let mut filter = self.filter.lock().expect("demo lock");
                    Arc::make_mut(&mut filter).train(
                        &message.junk_key(),
                        &message.junk_tokens,
                        Class::Good,
                    );
                }
            }
            let latest_received = conversation
                .messages
                .iter()
                .rposition(|message| message.from.as_ref().is_some_and(|from| !from.is(ME)));
            match &change {
                Change::Flag(on) => {
                    if let Some(last) = conversation.messages.last_mut() {
                        last.flagged = *on;
                    }
                    if !on {
                        conversation
                            .messages
                            .iter_mut()
                            .for_each(|m| m.flagged = false);
                    }
                }
                Change::Read(true) => conversation.messages.iter_mut().for_each(|m| m.seen = true),
                Change::Read(false) => {
                    if let Some(index) = latest_received {
                        conversation.messages[index].seen = false;
                    }
                }
                Change::Pin(on) => conversation.pinned = *on,
                Change::Alert(alert) => conversation.alert = *alert,
                Change::Delete => conversation
                    .messages
                    .retain(|message| !scope.shows(&message.mailbox)),
                _ => {}
            }
            if let Some(destination) = destination {
                for message in &mut conversation.messages {
                    if scope.shows(&message.mailbox) {
                        message.mailbox = destination.clone();
                    }
                }
                conversation.in_inbox = false;
            }
            settle(conversation);
        }
        conversations.retain(|conversation| !conversation.messages.is_empty());
        conversations.sort_by_key(|conversation| {
            (
                !conversation.pinned,
                std::cmp::Reverse(conversation.latest()),
            )
        });
        *guard = Arc::new(conversations);
    }

    fn empty(&self, _account: &str, mailbox: &str) {
        let mut guard = self.conversations.lock().expect("demo lock");
        let mut conversations: Vec<Conversation> = guard.as_ref().clone();
        for conversation in &mut conversations {
            conversation
                .messages
                .retain(|message| message.mailbox != mailbox);
            settle(conversation);
        }
        conversations.retain(|conversation| !conversation.messages.is_empty());
        *guard = Arc::new(conversations);
    }

    fn refresh(&self) {}

    fn transcribed(&self, _account: &str, message: &Message, text: String) {
        let mut guard = self.conversations.lock().expect("demo lock");
        let mut conversations: Vec<Conversation> = guard.as_ref().clone();
        for copy in conversations.iter_mut().flat_map(|c| c.messages.iter_mut()) {
            if copy.message_id == message.message_id {
                copy.transcript = Some(text.clone());
            }
        }
        *guard = Arc::new(conversations);
    }

    fn arrivals(&self) -> Vec<Arrival> {
        Vec::new()
    }

    fn notices(&self) -> Vec<String> {
        Vec::new()
    }

    fn original(&self, _account: &str, message: &Message) -> Reply<zirbe_store::Original> {
        let (reply, receiver) = mpsc::channel();
        let _ = reply.send(Ok(zirbe_store::Original {
            text: format!(
                "{}\n\nOn an earlier day, someone wrote:\n> An earlier message.",
                message.text
            ),
            attachments: Vec::new(),
            unsubscribe: Vec::new(),
        }));
        receiver
    }

    fn save_draft(&self, _draft: Draft) -> Reply {
        let (reply, receiver) = mpsc::channel();
        let _ = reply.send(Ok(()));
        receiver
    }

    fn search_server(&self, _scope: &Scope, _text: &str) -> Reply<usize> {
        let (reply, receiver) = mpsc::channel();
        let _ = reply.send(Ok(0));
        receiver
    }

    fn has_older(&self, _scope: &Scope) -> bool {
        false
    }

    #[cfg_attr(not(test), expect(unused_variables))]
    fn recall(&self, _scope: &Scope, wanted: Recall) -> Reply<usize> {
        #[cfg(test)]
        self.recalled.lock().expect("recalled lock").push(wanted);
        let (reply, receiver) = mpsc::channel();
        let _ = reply.send(Ok(0));
        receiver
    }

    fn attachment(&self, _account: &str, message: &Message, index: usize) -> Reply<Vec<u8>> {
        let name = message.attachments.get(index).cloned().unwrap_or_default();
        let bytes = if name.ends_with(".wav") {
            chime()
        } else if name == QR_ATTACHMENT {
            DEMO_QR_PNG.to_vec()
        } else if let Some(bytes) = sample_file(&name) {
            bytes
        } else {
            format!("A sample attachment named {name}.\n").into_bytes()
        };
        let (reply, receiver) = mpsc::channel();
        let _ = reply.send(Ok(bytes));
        receiver
    }

    fn prefetch(&self, _account: &str, _message: &Message) {}

    fn email(&self, _account: &str, message: &Message) -> Reply<String> {
        if message.subject == NEWSLETTER {
            let (reply, receiver) = mpsc::channel();
            let _ = reply.send(Ok(newsletter()));
            return receiver;
        }
        if message.subject == LINKS {
            let (reply, receiver) = mpsc::channel();
            let _ = reply.send(Ok(links()));
            return receiver;
        }
        let sender = message.from.as_ref().map_or(String::new(), Person::display);
        let paragraphs: String = message
            .text
            .split("\n\n")
            .map(|paragraph| format!("<p>{}</p>", paragraph.replace('\n', "<br>")))
            .collect();
        let html = format!(
            "<body style=\"margin:0;background:#f4f1ea;font:16px/1.5 sans-serif;color:#222\">\
             <div style=\"max-width:600px;margin:32px auto;background:#fff;border-radius:8px;padding:32px\">\
             <h2 style=\"margin-top:0;color:#2b674d\">{}</h2>{paragraphs}\
             <p style=\"color:#777;font-size:13px\">{sender}</p></div></body>",
            message.subject
        );
        let (reply, receiver) = mpsc::channel();
        let _ = reply.send(Ok(html));
        receiver
    }
}

const PRIZE: &str = "You have won a prize";
const TRAINED_EACH: u32 = 20;
const NEWSLETTER: &str = "Trail notes: December";
const BUTTON_PNG: &str = "iVBORw0KGgoAAAANSUhEUgAAAGAAAAAcCAIAAAARGi3VAAAAQElEQVR42u3QMQ0AAAgDsPlBCzrw7wAHPLxNqqCpaQ5RIEiQIEGCBAkShCBBggQJEiRIEIIECRIkSJAgQQgS9LPgVyYIBm+ZEAAAAABJRU5ErkJggg==";
const LINKS: &str = "Spring offers at Lindenmoor";
const QR_ATTACHMENT: &str = "pre-order-qr.png";
const FILES: &str = "Files for Friday";
const PROGRAM: &[u8] = b"MZ\x90\x00\x03\x00\x00\x00This sample stands in for a Windows program.\n";
const STATEMENT_PAGE: &str = "<!DOCTYPE html><html><body style=\"margin:0;background:#eef1f5;font:16px/1.5 sans-serif;color:#1d2733\">\
     <div style=\"max-width:420px;margin:48px auto;background:#ffffff;border-radius:8px;padding:32px\">\
     <h2 style=\"margin:0 0 4px;color:#123c69\">Glenmoor Pay</h2>\
     <p style=\"margin:0 0 24px;color:#5b6773\">Your November statement is ready.</p>\
     <p style=\"margin:0 0 4px\">Email address</p>\
     <div style=\"border:1px solid #c3ccd6;border-radius:4px;height:36px;margin-bottom:16px\"></div>\
     <p style=\"margin:0 0 4px\">Password</p>\
     <div style=\"border:1px solid #c3ccd6;border-radius:4px;height:36px;margin-bottom:24px\"></div>\
     <a href=\"https://glenmoor-pay.account-check.example/signin\" style=\"display:block;background:#123c69;color:#ffffff;\
     text-align:center;text-decoration:none;padding:12px;border-radius:4px\">Sign in to view your statement</a>\
     </div></body></html>";

const ATTACHMENT_TYPES: &[(&str, &str)] = &[
    ("Voice message.wav", "audio/wav"),
    ("agenda.pdf", "application/pdf"),
    ("attachment", "text/calendar"),
    (
        "budget.xlsm",
        "application/vnd.ms-excel.sheet.macroEnabled.12",
    ),
    ("invite.ics", "text/calendar"),
    ("invoice-2026-114.pdf", "application/pdf"),
    ("invoice.pdf.exe", "application/pdf"),
    ("menu.pdf", "application/pdf"),
    ("photos.zip", "application/zip"),
    ("ridge-loop.gpx", "application/gpx+xml"),
    ("scan.pdf", "application/pdf"),
    ("setup.exe", "application/x-msdownload"),
    ("statement.html", "text/html"),
    (QR_ATTACHMENT, "image/png"),
];

fn attachment_type(name: &str) -> &'static str {
    ATTACHMENT_TYPES
        .iter()
        .find(|(known, _)| *known == name)
        .map_or("", |(_, mime)| mime)
}

fn sample_file(name: &str) -> Option<Vec<u8>> {
    Some(match name {
        "setup.exe" | "invoice.pdf.exe" | "scan.pdf" => PROGRAM.to_vec(),
        "photos.zip" => zip(&[
            ("depot/loading-bay.jpg", b"\xFF\xD8\xFF\xE0 a sample photo"),
            ("depot/forklift.jpg", b"\xFF\xD8\xFF\xE0 a sample photo"),
            ("setup.scr", PROGRAM),
        ]),
        "budget.xlsm" => zip(&[
            (
                "[Content_Types].xml",
                b"<?xml version=\"1.0\"?><Types xmlns=\"http://schemas.openxmlformats.org/package/2006/content-types\"/>",
            ),
            ("xl/workbook.xml", b"<workbook/>"),
            ("xl/vbaProject.bin", b"a sample macro project"),
        ]),
        "statement.html" => STATEMENT_PAGE.as_bytes().to_vec(),
        _ => return None,
    })
}

fn zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    const VERSION: u16 = 20;
    const FIRST_DAY: u16 = 0x21;
    let mut bytes = Vec::new();
    let mut directory = Vec::new();
    for (name, data) in entries {
        let offset = bytes.len() as u32;
        let fields = |record: &mut Vec<u8>| {
            record.extend_from_slice(&0u16.to_le_bytes());
            record.extend_from_slice(&0u16.to_le_bytes());
            record.extend_from_slice(&0u16.to_le_bytes());
            record.extend_from_slice(&FIRST_DAY.to_le_bytes());
            record.extend_from_slice(&crc32(data).to_le_bytes());
            record.extend_from_slice(&(data.len() as u32).to_le_bytes());
            record.extend_from_slice(&(data.len() as u32).to_le_bytes());
            record.extend_from_slice(&(name.len() as u16).to_le_bytes());
            record.extend_from_slice(&0u16.to_le_bytes());
        };
        bytes.extend_from_slice(b"PK\x03\x04");
        bytes.extend_from_slice(&VERSION.to_le_bytes());
        fields(&mut bytes);
        bytes.extend_from_slice(name.as_bytes());
        bytes.extend_from_slice(data);
        directory.extend_from_slice(b"PK\x01\x02");
        directory.extend_from_slice(&VERSION.to_le_bytes());
        directory.extend_from_slice(&VERSION.to_le_bytes());
        fields(&mut directory);
        directory.extend_from_slice(&[0; 10]);
        directory.extend_from_slice(&offset.to_le_bytes());
        directory.extend_from_slice(name.as_bytes());
    }
    let start = bytes.len() as u32;
    let count = entries.len() as u16;
    bytes.extend_from_slice(&directory);
    bytes.extend_from_slice(b"PK\x05\x06");
    bytes.extend_from_slice(&[0; 4]);
    bytes.extend_from_slice(&count.to_le_bytes());
    bytes.extend_from_slice(&count.to_le_bytes());
    bytes.extend_from_slice(&(directory.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&start.to_le_bytes());
    bytes.extend_from_slice(&0u16.to_le_bytes());
    bytes
}

fn crc32(bytes: &[u8]) -> u32 {
    !bytes.iter().fold(!0u32, |crc, &byte| {
        (0..8).fold(crc ^ u32::from(byte), |crc, _| {
            if crc & 1 == 0 {
                crc >> 1
            } else {
                (crc >> 1) ^ 0xEDB8_8320
            }
        })
    })
}

pub(crate) const DEMO_QR_PNG: &[u8] = &[
    0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0x00, 0x00, 0x00, 0x0d, 0x49, 0x48, 0x44, 0x52,
    0x00, 0x00, 0x00, 0xde, 0x00, 0x00, 0x00, 0xde, 0x08, 0x00, 0x00, 0x00, 0x00, 0x77, 0x0c, 0xe1,
    0x6b, 0x00, 0x00, 0x02, 0x0e, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0xed, 0xdb, 0x41, 0x92, 0xc2,
    0x30, 0x0c, 0x04, 0xc0, 0xfc, 0xff, 0xd3, 0xbb, 0x0f, 0xa0, 0xa0, 0x46, 0xb2, 0x1d, 0x1b, 0xd2,
    0x3e, 0xed, 0x81, 0x4d, 0xd4, 0x5c, 0x3c, 0x25, 0x89, 0xeb, 0xef, 0xa7, 0xcf, 0x85, 0x87, 0x87,
    0x87, 0x87, 0x87, 0x87, 0x87, 0x87, 0x87, 0x87, 0x87, 0x87, 0x87, 0x87, 0x87, 0x87, 0x87, 0x87,
    0xf7, 0x60, 0xde, 0x15, 0x9f, 0xe8, 0x35, 0x2f, 0x9f, 0x4c, 0x9e, 0x36, 0x5e, 0x03, 0x1e, 0x1e,
    0x1e, 0xde, 0xfd, 0xbc, 0x6a, 0xd1, 0xaf, 0x65, 0xbd, 0x2b, 0xf4, 0xf3, 0x27, 0xc7, 0x6b, 0xc0,
    0xc3, 0xc3, 0xc3, 0xdb, 0xcb, 0xfb, 0x5c, 0x5c, 0xf5, 0xbf, 0xde, 0xc1, 0x66, 0xd5, 0x80, 0x87,
    0x87, 0x87, 0xf7, 0xbd, 0xbc, 0x5e, 0x74, 0xc6, 0xc3, 0xc3, 0xc3, 0x7b, 0x1a, 0x2f, 0x89, 0xd4,
    0xbd, 0xb8, 0x8c, 0x87, 0x87, 0x87, 0xf7, 0x5d, 0xbc, 0xfc, 0xf5, 0x49, 0x71, 0x49, 0xe3, 0xf8,
    0xb8, 0x5e, 0x0b, 0x1e, 0x1e, 0x1e, 0xde, 0x82, 0x01, 0xd8, 0xba, 0xbf, 0x8f, 0x98, 0xef, 0xe1,
    0xe1, 0xe1, 0xe1, 0x05, 0xbc, 0xde, 0xa9, 0x0e, 0xb4, 0xf2, 0xe5, 0x83, 0x66, 0x3d, 0x78, 0x78,
    0x78, 0x78, 0x37, 0xf2, 0xaa, 0x11, 0x39, 0x0f, 0xd0, 0x49, 0x0b, 0xa3, 0x1a, 0xac, 0xf1, 0xf0,
    0xf0, 0xf0, 0xce, 0xe1, 0xe5, 0x61, 0x3a, 0xc1, 0xf4, 0xd6, 0x05, 0xf2, 0x2f, 0x1d, 0x0f, 0x0f,
    0x0f, 0x6f, 0x2f, 0xaf, 0xd7, 0x1a, 0x48, 0x4a, 0xac, 0x16, 0x3a, 0xf2, 0x33, 0x03, 0x3c, 0x3c,
    0x3c, 0xbc, 0x3b, 0x79, 0x85, 0x47, 0x14, 0x97, 0xa8, 0xf2, 0x2b, 0xe4, 0x73, 0x7c, 0xc7, 0xc3,
    0xc3, 0xc3, 0x3b, 0x99, 0x97, 0x2f, 0x57, 0xf5, 0x5a, 0x0f, 0xf9, 0x7b, 0xcb, 0x01, 0x1d, 0x0f,
    0x0f, 0x0f, 0xef, 0x46, 0x5e, 0xfe, 0xb8, 0x3c, 0x5e, 0xe7, 0x17, 0xc0, 0xf2, 0x36, 0x2e, 0x1e,
    0x1e, 0x1e, 0xde, 0xe2, 0x09, 0x51, 0xaf, 0xb8, 0xea, 0xa0, 0x2b, 0x8f, 0xe9, 0x93, 0x77, 0xca,
    0xf0, 0xf0, 0xf0, 0xf0, 0x16, 0xec, 0x73, 0x96, 0x1f, 0x5a, 0x1c, 0x9b, 0xf5, 0xbe, 0xb2, 0x09,
    0x5d, 0x6a, 0x3c, 0x3c, 0x3c, 0xbc, 0xa9, 0xbc, 0x6a, 0xf0, 0xed, 0x5d, 0x1b, 0x49, 0x8b, 0xb6,
    0xba, 0xbc, 0x85, 0x87, 0x87, 0x87, 0xb7, 0x8b, 0x37, 0xd2, 0x2c, 0x98, 0xb5, 0x56, 0x35, 0xe1,
    0x5d, 0x78, 0x78, 0x78, 0x78, 0x37, 0xf2, 0x56, 0x2c, 0x4e, 0x55, 0x9f, 0x90, 0x5c, 0x42, 0x78,
    0x78, 0x78, 0x78, 0xe7, 0xf0, 0xc6, 0xc7, 0x60, 0x79, 0xd1, 0x23, 0x91, 0x1a, 0x0f, 0x0f, 0x0f,
    0xef, 0x1c, 0xde, 0x8a, 0xb0, 0x9b, 0x7c, 0xbe, 0xfa, 0x43, 0x82, 0x09, 0xbd, 0x16, 0x3c, 0x3c,
    0x3c, 0xbc, 0x49, 0xbc, 0xea, 0x49, 0x46, 0x59, 0x55, 0x46, 0x2f, 0x6a, 0xe3, 0xe1, 0xe1, 0xe1,
    0xed, 0xe2, 0x5d, 0xf1, 0x49, 0x62, 0xee, 0xc8, 0xd8, 0xac, 0xd7, 0xc0, 0xc5, 0xc3, 0xc3, 0xc3,
    0xdb, 0xc5, 0xab, 0x36, 0x29, 0xc6, 0xe3, 0x75, 0xbe, 0xe4, 0x8a, 0x87, 0x87, 0x87, 0x77, 0x32,
    0xaf, 0xda, 0x14, 0xe8, 0x5d, 0x1b, 0xc9, 0x85, 0xb4, 0xe4, 0x62, 0xc0, 0xc3, 0xc3, 0xc3, 0xdb,
    0xc4, 0xcb, 0xc3, 0x74, 0x5e, 0xee, 0x78, 0x4b, 0x17, 0x0f, 0x0f, 0x0f, 0xef, 0x64, 0x5e, 0x75,
    0x84, 0x96, 0x87, 0xf5, 0xa1, 0x1a, 0xf0, 0xf0, 0xf0, 0xf0, 0x36, 0xf1, 0x46, 0x8a, 0xa8, 0xae,
    0xb4, 0x8e, 0xaf, 0xc0, 0xe2, 0xe1, 0xe1, 0xe1, 0xed, 0xe5, 0xf5, 0x16, 0xa1, 0xf2, 0x0b, 0x20,
    0x2f, 0x7a, 0xf3, 0x7c, 0x0f, 0x0f, 0x0f, 0x0f, 0x2f, 0xe0, 0xfd, 0xc6, 0xc1, 0xc3, 0xc3, 0xc3,
    0xc3, 0xc3, 0xc3, 0xc3, 0xc3, 0xc3, 0xc3, 0xc3, 0xc3, 0xc3, 0xc3, 0xc3, 0xc3, 0xc3, 0xc3, 0x7b,
    0x00, 0xef, 0x1f, 0x0d, 0x96, 0xf6, 0x49, 0xdf, 0xa9, 0x29, 0x91, 0x00, 0x00, 0x00, 0x00, 0x49,
    0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

pub fn settings() -> Settings {
    let mut settings = Settings::ephemeral();
    settings.setup_done = true;
    settings
        .approve("fernweh.example")
        .expect("the demo's site is narrow");
    settings
}

fn links() -> String {
    let qr = base64::engine::general_purpose::STANDARD.encode(DEMO_QR_PNG);
    format!(
        "<html><body style=\"margin:0;background:#ece8df;font:16px/1.6 sans-serif;color:#2c2c2c\">\
         <div style=\"max-width:560px;margin:24px auto;background:#ffffff;padding:32px\">\
         <h2 style=\"margin-top:0;color:#2b674d\">Spring offers at Lindenmoor</h2>\
         <p>Our winter trail friends at <a href=\"https://fernweh.example/winter\">Fernweh Outfitters</a> \
         have a route guide, and our own seed list is at \
         <a href=\"https://lindenmoor-offers.example/spring\">the spring offers page</a>.</p>\
         <p>Questions about an order? See \
         <a href=\"https://claims-desk.example/refund\">lindenmoor.example/orders</a>.</p>\
         <p>Last year's planting calendar is still \
         <a href=\"https://allotment-notes.example/wp-content/uploads/calendar.html\">on the old club site</a>.</p>\
         <p>Tell us what you grow in \
         <a href=\"https://docs.google.com/forms/d/e/demo/viewform\">our short survey</a>.</p>\
         <a href=\"https://pay-portal.example/q\"><img src=\"data:image/png;base64,{BUTTON_PNG}\" width=\"96\" height=\"28\"></a>\
         <p>Scan to pay for a pre-order:</p>\
         <img src=\"data:image/png;base64,{qr}\" width=\"222\" height=\"222\">\
         </div></body></html>"
    )
}

fn newsletter() -> String {
    let section = |title: &str, text: &str, colour: &str| {
        format!(
            "<tr><td style=\"padding:28px 40px 0\">\
             <div style=\"height:140px;background:{colour};border-radius:6px\"></div>\
             <h2 style=\"font:bold 20px sans-serif;color:#1f3b2c;margin:18px 0 8px\">{title}</h2>\
             <p style=\"font:15px/1.6 sans-serif;color:#3c3c3c;margin:0\">{text}</p></td></tr>"
        )
    };
    let sections = [
        section(
            "Winter routes worth the early start",
            "Three loops that stay below the snow line until February, with the huts that keep their stoves going and where to leave the car when the upper lot closes.",
            "#9cb8a5",
        ),
        section(
            "A pack that carries a week",
            "We spent October loading the new 55-litre pack until it complained. It never did. Notes on the frame, the hip belt and the one pocket we would move.",
            "#c9a77c",
        ),
        section(
            "Waxing evening at the shop",
            "Bring your skis on the 14th from six. We supply the wax, the irons and the mulled cider; you leave with bases that glide.",
            "#8fa6c4",
        ),
    ]
    .concat();
    format!(
        "<html><body style=\"margin:0;background:#ece8df\">\
         <table width=\"100%\" cellpadding=\"0\" cellspacing=\"0\" style=\"background:#ece8df\"><tr><td align=\"center\" style=\"padding:24px 0\">\
         <table width=\"600\" cellpadding=\"0\" cellspacing=\"0\" style=\"width:600px;background:#ffffff\">\
         <tr><td style=\"background:#1f3b2c;padding:22px 40px;font:bold 22px sans-serif;color:#f4efe2\">Fernweh Outfitters\
         <span style=\"float:right;font:13px sans-serif;color:#b9cbbd;padding-top:6px\">Trail notes \u{b7} December</span></td></tr>\
         {sections}\
         <tr><td align=\"center\" style=\"padding:32px 40px\">\
         <a href=\"https://fernweh.example/winter\" style=\"display:inline-block;background:#d0632f;color:#ffffff;\
         font:bold 15px sans-serif;text-decoration:none;padding:14px 32px;border-radius:4px\">See the winter routes</a></td></tr>\
         <tr><td style=\"background:#f4f1ea;padding:24px 40px;font:12px/1.6 sans-serif;color:#7a7a7a\">\
         You are receiving this because you joined the Fernweh trail list. \
         Fernweh Outfitters, 12 Example Lane, Sampletown. Unsubscribe or change how often we write.</td></tr>\
         <tr><td style=\"height:0\">\
         <img src=\"https://pixel.fernweh.example/open.gif\" width=\"1\" height=\"1\">\
         <img src=\"https://img.fernweh.example/seen.png\" style=\"display:none\">\
         <img src=\"https://img.fernweh.example/banner.png?to={ME}\" width=\"600\" height=\"80\"></td></tr>\
         </table></td></tr></table></body></html>"
    )
}

fn chime() -> Vec<u8> {
    const RATE: u32 = 16_000;
    let samples: Vec<i16> = (0..RATE * 4)
        .map(|n| {
            let t = n as f32 / RATE as f32;
            let pitch = if t % 1.0 < 0.5 { 523.25 } else { 659.25 };
            let fade = 1.0 - (t % 0.5) * 2.0;
            ((t * pitch * std::f32::consts::TAU).sin() * fade * 3000.0) as i16
        })
        .collect();
    let data = (samples.len() * 2) as u32;
    let mut wav = Vec::with_capacity(44 + data as usize);
    wav.extend_from_slice(b"RIFF");
    wav.extend_from_slice(&(36 + data).to_le_bytes());
    wav.extend_from_slice(b"WAVEfmt ");
    wav.extend_from_slice(&16u32.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&1u16.to_le_bytes());
    wav.extend_from_slice(&RATE.to_le_bytes());
    wav.extend_from_slice(&(RATE * 2).to_le_bytes());
    wav.extend_from_slice(&2u16.to_le_bytes());
    wav.extend_from_slice(&16u16.to_le_bytes());
    wav.extend_from_slice(b"data");
    wav.extend_from_slice(&data.to_le_bytes());
    for sample in samples {
        wav.extend_from_slice(&sample.to_le_bytes());
    }
    wav
}

#[cfg(test)]
mod tests {
    use zirbe_store::{Group, Warning};

    use super::*;
    use crate::filter::Filter;
    use crate::trust::{Trust, judge};

    fn judged() -> Vec<Conversation> {
        let demo = Demo::new();
        let mut trust = Trust::new(&Settings::default(), &[]);
        judge(
            &demo.conversations(),
            &mut trust,
            &demo.accounts(),
            &zirbe_store::Filter::default(),
            &HashSet::new(),
        )
    }

    fn warnings_of(judged: &[Conversation], key: &str) -> Vec<Warning> {
        judged
            .iter()
            .find(|conversation| conversation.key == key)
            .expect("a demo conversation")
            .messages
            .iter()
            .flat_map(|message| message.warnings.clone())
            .collect()
    }

    #[test]
    fn only_the_prize_conversation_is_likely_junk_and_not_junk_clears_it() {
        let demo = Demo::new();
        let judged = |demo: &Demo| {
            let mut trust = Trust::new(&Settings::default(), &[]);
            judge(
                &demo.conversations(),
                &mut trust,
                &demo.accounts(),
                &demo.junk_filter(),
                &demo.written_to(),
            )
        };
        let marked: Vec<String> = judged(&demo)
            .into_iter()
            .filter(|conversation| conversation.likely_junk)
            .map(|conversation| conversation.key)
            .collect();
        assert_eq!(marked, ["prize"]);
        let prize: Vec<Conversation> = demo
            .conversations()
            .iter()
            .filter(|conversation| conversation.key == "prize")
            .cloned()
            .collect();
        demo.change(&prize, &Scope::AllInboxes, Change::NotJunk);
        assert!(judged(&demo).iter().all(|c| !c.likely_junk));
    }

    #[test]
    fn every_demo_message_has_kinds_and_text_messages_admits_conversations() {
        let demo = Demo::new();
        let conversations = demo.conversations();
        assert!(
            conversations
                .iter()
                .flat_map(|conversation| &conversation.messages)
                .all(|message| !message.kinds.is_empty())
        );
        let text = Filter {
            text: true,
            ..Filter::default()
        };
        assert!(
            conversations
                .iter()
                .any(|conversation| text.admits(conversation))
        );
    }

    #[test]
    fn the_demo_holds_a_link_of_every_kind() {
        let demo = Demo::new();
        let conversations = demo.conversations();
        let message = &conversations
            .iter()
            .find(|conversation| conversation.title == LINKS)
            .expect("the links sample")
            .messages[0];
        assert!(message.designed);
        let html = demo
            .email(ME, message)
            .recv()
            .unwrap()
            .expect("the links email");
        let settings = settings();
        assert!(
            settings
                .approved_sites
                .contains(&"fernweh.example".to_string())
        );
        assert!(
            !settings
                .approved_sites
                .contains(&"harrowgate-masonry.example".to_string())
        );
        assert!(html.contains("href=\"https://fernweh.example/winter\""));
        assert!(html.contains("href=\"https://lindenmoor-offers.example/spring\""));
        assert!(
            html.contains(
                "href=\"https://claims-desk.example/refund\">lindenmoor.example/orders</a>"
            )
        );
        assert!(
            html.contains(
                "href=\"https://allotment-notes.example/wp-content/uploads/calendar.html\""
            )
        );
        assert!(html.contains("href=\"https://docs.google.com/forms/d/e/demo/viewform\""));
        assert!(zirbe_store::SHARED_HOSTS.contains(&"docs.google.com"));
        let button = format!(
            "<a href=\"https://pay-portal.example/q\"><img src=\"data:image/png;base64,{BUTTON_PNG}\""
        );
        assert!(html.contains(&button));
        let encoded = base64::engine::general_purpose::STANDARD.encode(DEMO_QR_PNG);
        let qr_image = format!("<img src=\"data:image/png;base64,{encoded}\"");
        assert!(html.contains(&format!("<p>Scan to pay for a pre-order:</p>{qr_image}")));
        assert_eq!(
            crate::qr::links(DEMO_QR_PNG),
            ["https://pay-portal.example/q"]
        );
        assert_ne!(BUTTON_PNG, encoded);
        let decoded = image::load_from_memory_with_format(DEMO_QR_PNG, image::ImageFormat::Png)
            .expect("the QR PNG decodes");
        assert!(decoded.width() > 100 && decoded.width() == decoded.height());
    }

    #[test]
    fn the_demo_files_sort_into_each_group_by_their_bytes() {
        let demo = Demo::new();
        let conversations = demo.conversations();
        let files = conversations
            .iter()
            .find(|conversation| conversation.title == FILES)
            .expect("the files sample");
        let sorted: Vec<(String, Group, Group, Option<String>)> = files
            .messages
            .iter()
            .flat_map(|message| (0..message.attachments.len()).map(move |index| (message, index)))
            .map(|(message, index)| {
                let name = message.attachments[index].clone();
                let mime = message.attachment_type(index);
                let bytes = demo
                    .attachment(ME, message, index)
                    .recv()
                    .unwrap()
                    .expect("the sample's bytes");
                let found = zirbe_store::by_bytes(&name, mime, &bytes);
                (
                    name.clone(),
                    zirbe_store::by_name(&name, mime).group,
                    found.group,
                    found.inside,
                )
            })
            .collect();
        assert_eq!(
            sorted,
            [
                ("setup.exe".into(), Group::Program, Group::Program, None),
                (
                    "invoice.pdf.exe".into(),
                    Group::Program,
                    Group::Program,
                    None
                ),
                ("scan.pdf".into(), Group::Ordinary, Group::Program, None),
                (
                    "photos.zip".into(),
                    Group::Risky,
                    Group::Program,
                    Some("setup.scr".into())
                ),
                ("budget.xlsm".into(), Group::Risky, Group::Risky, None),
                (
                    "statement.html".into(),
                    Group::WebPage,
                    Group::WebPage,
                    None
                ),
                ("menu.pdf".into(), Group::Ordinary, Group::Ordinary, None),
            ]
        );
    }

    #[test]
    fn the_unknown_senders_carry_their_warnings() {
        let judged = judged();
        assert_eq!(warnings_of(&judged, "wall-quote"), [Warning::FakeReply]);
        assert_eq!(
            warnings_of(&judged, "missed-delivery"),
            [Warning::Invisible]
        );
        assert_eq!(
            warnings_of(&judged, "statement"),
            [Warning::AddressInName {
                domain: "glenmoor-pay.example".into()
            }]
        );
    }

    #[test]
    fn a_conversation_the_user_wrote_in_is_known_and_the_rest_are_not() {
        let judged = judged();
        let known = |key: &str| {
            judged
                .iter()
                .find(|conversation| conversation.key == key)
                .expect("a demo conversation")
                .known
        };
        assert!(known("hike"));
        assert!(known("invoice"));
        assert!(!known("wall-quote"));
        assert!(!known("missed-delivery"));
        assert!(!known("statement"));
    }

    #[test]
    fn only_the_sample_senders_trip_warnings() {
        let samples = ["wall-quote", "missed-delivery", "statement"];
        for conversation in judged()
            .iter()
            .filter(|conversation| !samples.contains(&conversation.key.as_str()))
        {
            assert!(
                warnings_of(std::slice::from_ref(conversation), &conversation.key).is_empty(),
                "{}",
                conversation.title
            );
        }
    }
}
