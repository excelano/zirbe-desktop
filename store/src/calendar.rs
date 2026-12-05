// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use chrono::{DateTime, Utc};

use crate::model::{Account, Card, CardState, Invite, Message, Method, MyAnswer};

const TITLE_PREFIXES: &[&str] = &[
    "Canceled: ",
    "Cancelled: ",
    "Accepted: ",
    "Declined: ",
    "Tentative: ",
    "Tentatively accepted: ",
];

type Newness = (u32, DateTime<Utc>, DateTime<Utc>);

pub fn mark(messages: &mut [Message], me: &Account) {
    let cards: Vec<Option<Card>> = (0..messages.len())
        .map(|index| card(messages, index, me))
        .collect();
    for (message, card) in messages.iter_mut().zip(cards) {
        message.card = card;
    }
}

fn card(messages: &[Message], index: usize, me: &Account) -> Option<Card> {
    let invite = messages[index].invite.as_ref()?;
    let held = invitation_held(messages, invite);
    let title = match (invite.method, held) {
        (Method::Cancel | Method::Reply, None) => without_prefix(&invite.summary),
        (Method::Cancel | Method::Reply | Method::Counter, Some(held)) => held.summary.clone(),
        _ => invite.summary.clone(),
    };
    if !takes_part(invite) {
        return Some(Card {
            title,
            state: CardState::Live,
            mine: None,
            invited_as: None,
            updated: false,
        });
    }
    let newest = &messages[newest_of_group(messages, invite)];
    let newest_invite = newest.invite.as_ref()?;
    let series_cancelled = messages
        .iter()
        .filter_map(|message| message.invite.as_ref().map(|other| (message, other)))
        .any(|(message, other)| {
            other.cancelled
                && other.recurrence_id.is_none()
                && other.uid == invite.uid
                && stamped(message) > stamped(newest)
        });
    let state = if series_cancelled {
        CardState::Cancelled
    } else if same_message(&messages[index], newest) {
        CardState::Live
    } else if newest_invite.cancelled {
        CardState::Cancelled
    } else {
        CardState::Replaced
    };
    let updated = invite.sequence > 0
        || messages.iter().any(|other| {
            other.invite.as_ref().is_some_and(|other_invite| {
                takes_part(other_invite) && in_group(other_invite, invite)
            }) && newness(other) < newness(&messages[index])
        });
    let mine = (state == CardState::Live)
        .then(|| my_answer(messages, newest, me))
        .flatten();
    Some(Card {
        title,
        state,
        mine,
        invited_as: invited_as(invite, me),
        updated,
    })
}

fn takes_part(invite: &Invite) -> bool {
    matches!(
        invite.method,
        Method::Request | Method::Cancel | Method::Publish
    )
}

fn in_group(a: &Invite, b: &Invite) -> bool {
    a.uid == b.uid && a.recurrence_id == b.recurrence_id
}

fn stamped(message: &Message) -> DateTime<Utc> {
    message
        .invite
        .as_ref()
        .and_then(|invite| invite.stamp)
        .unwrap_or(message.date)
}

fn newness(message: &Message) -> Newness {
    let invite = message.invite.as_ref();
    (
        invite.map_or(0, |invite| invite.sequence),
        stamped(message),
        message.date,
    )
}

fn same_message(a: &Message, b: &Message) -> bool {
    match (&a.message_id, &b.message_id) {
        (Some(a), Some(b)) => a == b,
        _ => std::ptr::eq(a, b),
    }
}

fn newest_of_group(messages: &[Message], invite: &Invite) -> usize {
    (0..messages.len())
        .filter(|&index| {
            messages[index]
                .invite
                .as_ref()
                .is_some_and(|other| takes_part(other) && in_group(other, invite))
        })
        .max_by_key(|&index| newness(&messages[index]))
        .expect("the message's own group holds it")
}

fn invitation_held<'a>(messages: &'a [Message], invite: &Invite) -> Option<&'a Invite> {
    messages
        .iter()
        .filter_map(|message| message.invite.as_ref().map(|other| (message, other)))
        .filter(|(_, other)| {
            matches!(other.method, Method::Request | Method::Publish)
                && other.uid == invite.uid
                && !other.summary.trim().is_empty()
        })
        .max_by_key(|(message, other)| (in_group(other, invite), newness(message)))
        .map(|(_, other)| other)
}

fn without_prefix(summary: &str) -> String {
    let summary = summary.trim();
    TITLE_PREFIXES
        .iter()
        .find_map(|prefix| {
            summary
                .get(..prefix.len())
                .filter(|start| start.eq_ignore_ascii_case(prefix))
                .map(|_| summary[prefix.len()..].trim().to_string())
        })
        .unwrap_or_else(|| summary.to_string())
}

fn my_answer(messages: &[Message], live: &Message, me: &Account) -> Option<MyAnswer> {
    let live_invite = live.invite.as_ref()?;
    messages
        .iter()
        .filter_map(|message| {
            let invite = message.invite.as_ref()?;
            let from = message
                .from
                .as_ref()
                .filter(|from| me.owns(&from.address))?;
            if message.in_drafts
                || !matches!(invite.method, Method::Reply | Method::Counter)
                || !in_group(invite, live_invite)
                || (invite.sequence < live_invite.sequence && message.date <= live.date)
            {
                return None;
            }
            let answering = || {
                invite
                    .attendees
                    .iter()
                    .filter(|attendee| attendee.answer.is_some())
            };
            let attendee = answering()
                .find(|attendee| me.owns(&attendee.address))
                .or_else(|| answering().next().filter(|_| answering().count() == 1))?;
            let address = if me.owns(&attendee.address) {
                attendee.address.as_str()
            } else {
                from.address.as_str()
            };
            Some((
                message.date,
                MyAnswer {
                    answer: attendee.answer.clone()?,
                    address: address.trim().to_lowercase(),
                },
            ))
        })
        .max_by_key(|(date, _)| *date)
        .map(|(_, answer)| answer)
}

fn invited_as(invite: &Invite, me: &Account) -> Option<String> {
    if !takes_part(invite) {
        return None;
    }
    let mut owned = invite
        .attendees
        .iter()
        .map(|attendee| attendee.address.as_str())
        .filter(|address| me.owns(address));
    let first = owned.next()?;
    let own_address = |address: &str| address.eq_ignore_ascii_case(me.address.trim());
    (!own_address(first) && !owned.any(own_address)).then(|| first.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::{Attendee, CardState, Invite, Method, MyAnswer, Person};
    use crate::thread::tests::{ME, account, message};
    use chrono::{TimeZone, Utc};

    const ALIAS: &str = "alias@example.org";

    fn account_with_alias() -> Account {
        Account {
            aliases: vec![ALIAS.into()],
            ..account()
        }
    }

    fn mail(id: &str, from: &str, minute: u32, method: Method, sequence: u32) -> Message {
        let mut mail = message(id, &[], from, minute);
        mail.subject = "Invitation: Lunch".into();
        mail.invite = Some(Invite {
            method,
            uid: "lunch@x".into(),
            summary: "Lunch".into(),
            sequence,
            cancelled: method == Method::Cancel,
            organizer: Some(Person {
                name: None,
                address: "ana@example.com".into(),
                claimed: None,
            }),
            ..Invite::default()
        });
        mail
    }

    fn invitation(id: &str, minute: u32, sequence: u32) -> Message {
        mail(id, "ana@example.com", minute, Method::Request, sequence)
    }

    fn answer(id: &str, from: &str, minute: u32, sequence: u32, partstat: &str) -> Message {
        let mut mail = mail(id, from, minute, Method::Reply, sequence);
        mail.invite.as_mut().unwrap().attendees = vec![Attendee {
            address: from.into(),
            name: None,
            answer: Some(partstat.into()),
            claimed: None,
        }];
        mail
    }

    fn marked(mut messages: Vec<Message>) -> Vec<Message> {
        mark(&mut messages, &account_with_alias());
        messages
    }

    fn state(message: &Message) -> CardState {
        message.card.as_ref().expect("a card").state
    }

    #[test]
    fn the_newest_update_is_live() {
        let found = marked(vec![invitation("a", 1, 0), invitation("b", 2, 1)]);
        assert_eq!(state(&found[0]), CardState::Replaced);
        assert_eq!(state(&found[1]), CardState::Live);
    }

    #[test]
    fn equal_sequence_goes_by_stamp() {
        let mut first = invitation("a", 1, 1);
        let mut second = invitation("b", 2, 1);
        first.invite.as_mut().unwrap().stamp =
            Some(Utc.with_ymd_and_hms(2026, 11, 2, 0, 0, 0).unwrap());
        second.invite.as_mut().unwrap().stamp =
            Some(Utc.with_ymd_and_hms(2026, 11, 1, 0, 0, 0).unwrap());
        let found = marked(vec![first, second]);
        assert_eq!(state(&found[0]), CardState::Live);
        assert_eq!(state(&found[1]), CardState::Replaced);
    }

    #[test]
    fn a_cancellation_makes_earlier_cards_cancelled() {
        let found = marked(vec![
            invitation("a", 1, 0),
            mail("b", "ana@example.com", 2, Method::Cancel, 1),
        ]);
        assert_eq!(state(&found[0]), CardState::Cancelled);
        assert_eq!(state(&found[1]), CardState::Live);
    }

    #[test]
    fn a_cancelled_occurrence_leaves_the_series_live() {
        let mut cancel = mail("b", "ana@example.com", 2, Method::Cancel, 1);
        cancel.invite.as_mut().unwrap().recurrence_id = Some(crate::Moment::At(
            Utc.with_ymd_and_hms(2026, 11, 16, 12, 0, 0).unwrap(),
        ));
        let found = marked(vec![invitation("a", 1, 0), cancel]);
        assert_eq!(state(&found[0]), CardState::Live);
        assert_eq!(state(&found[1]), CardState::Live);
    }

    #[test]
    fn cancelling_the_series_cancels_its_occurrences() {
        let mut occurrence = invitation("b", 2, 0);
        occurrence.invite.as_mut().unwrap().recurrence_id = Some(crate::Moment::At(
            Utc.with_ymd_and_hms(2026, 11, 16, 12, 0, 0).unwrap(),
        ));
        let found = marked(vec![
            invitation("a", 1, 0),
            occurrence,
            mail("c", "ana@example.com", 3, Method::Cancel, 1),
        ]);
        assert_eq!(state(&found[0]), CardState::Cancelled);
        assert_eq!(state(&found[1]), CardState::Cancelled);
        assert_eq!(state(&found[2]), CardState::Live);
    }

    #[test]
    fn a_copy_in_two_folders_is_not_its_own_update() {
        let inbox = invitation("a", 1, 0);
        let mut trash = inbox.clone();
        trash.mailbox = "Trash".into();
        trash.uid = 9;
        let found = marked(vec![inbox, trash]);
        assert_eq!(state(&found[0]), CardState::Live);
        assert_eq!(state(&found[1]), CardState::Live);
    }

    #[test]
    fn my_answer_in_sent_is_shown() {
        let found = marked(vec![
            invitation("a", 1, 0),
            answer("b", ME, 2, 0, "ACCEPTED"),
        ]);
        assert_eq!(
            found[0].card.as_ref().unwrap().mine,
            Some(MyAnswer {
                answer: "ACCEPTED".into(),
                address: ME.into()
            })
        );
        assert_eq!(state(&found[1]), CardState::Live);
        assert_eq!(found[1].card.as_ref().unwrap().mine, None);
    }

    #[test]
    fn an_answer_from_an_alias_names_the_alias() {
        let found = marked(vec![
            invitation("a", 1, 0),
            answer("b", ALIAS, 2, 0, "DECLINED"),
        ]);
        assert_eq!(
            found[0].card.as_ref().unwrap().mine,
            Some(MyAnswer {
                answer: "DECLINED".into(),
                address: ALIAS.into()
            })
        );
    }

    #[test]
    fn an_answer_from_someone_else_is_not_mine() {
        let found = marked(vec![
            invitation("a", 1, 0),
            answer("b", "ben@example.com", 2, 0, "ACCEPTED"),
        ]);
        assert_eq!(found[0].card.as_ref().unwrap().mine, None);
    }

    #[test]
    fn an_answer_to_an_older_sequence_is_not_shown() {
        let found = marked(vec![
            invitation("a", 1, 0),
            answer("b", ME, 2, 0, "ACCEPTED"),
            invitation("c", 3, 1),
        ]);
        assert_eq!(found[2].card.as_ref().unwrap().mine, None);
        assert_eq!(state(&found[0]), CardState::Replaced);
        assert_eq!(found[0].card.as_ref().unwrap().mine, None);
    }

    #[test]
    fn a_counter_from_someone_else_listing_me_is_not_my_answer() {
        let mut counter = mail("b", "ben@example.com", 2, Method::Counter, 0);
        counter.invite.as_mut().unwrap().attendees = vec![
            Attendee {
                address: "ben@example.com".into(),
                name: None,
                answer: None,
                claimed: None,
            },
            Attendee {
                address: ME.into(),
                name: None,
                answer: Some("ACCEPTED".into()),
                claimed: None,
            },
        ];
        let found = marked(vec![invitation("a", 1, 0), counter]);
        assert_eq!(found[0].card.as_ref().unwrap().mine, None);
    }

    #[test]
    fn an_answer_held_only_in_drafts_is_not_mine() {
        let mut reply = answer("b", ME, 2, 0, "ACCEPTED");
        reply.in_drafts = true;
        let found = marked(vec![invitation("a", 1, 0), reply]);
        assert_eq!(found[0].card.as_ref().unwrap().mine, None);
    }

    #[test]
    fn a_series_cancellation_is_compared_by_stamp_not_sequence() {
        let mut occurrence = invitation("a", 1, 2);
        occurrence.invite.as_mut().unwrap().recurrence_id = Some(crate::Moment::At(
            Utc.with_ymd_and_hms(2026, 11, 16, 12, 0, 0).unwrap(),
        ));
        let found = marked(vec![
            occurrence,
            mail("b", "ana@example.com", 2, Method::Cancel, 1),
        ]);
        assert_eq!(state(&found[0]), CardState::Cancelled);
    }

    #[test]
    fn a_missing_stamp_reads_as_the_message_date() {
        let mut stamped = invitation("a", 1, 1);
        stamped.invite.as_mut().unwrap().stamp =
            Some(Utc.with_ymd_and_hms(2000, 1, 1, 0, 0, 0).unwrap());
        let unstamped = invitation("b", 2, 1);
        let found = marked(vec![stamped, unstamped]);
        assert_eq!(state(&found[0]), CardState::Replaced);
        assert_eq!(state(&found[1]), CardState::Live);
    }

    #[test]
    fn the_newest_of_my_answers_wins() {
        let found = marked(vec![
            invitation("a", 1, 0),
            answer("b", ME, 2, 0, "ACCEPTED"),
            answer("c", ME, 3, 0, "TENTATIVE"),
        ]);
        assert_eq!(
            found[0]
                .card
                .as_ref()
                .unwrap()
                .mine
                .as_ref()
                .unwrap()
                .answer,
            "TENTATIVE"
        );
    }

    #[test]
    fn invited_as_names_the_alias() {
        let mut aliased = invitation("a", 1, 0);
        aliased.invite.as_mut().unwrap().attendees = vec![Attendee {
            address: ALIAS.into(),
            name: None,
            answer: None,
            claimed: None,
        }];
        let mut direct = invitation("b", 2, 1);
        direct.invite.as_mut().unwrap().attendees = vec![Attendee {
            address: ME.into(),
            name: None,
            answer: None,
            claimed: None,
        }];
        let found = marked(vec![aliased, direct]);
        assert_eq!(
            found[0].card.as_ref().unwrap().invited_as.as_deref(),
            Some(ALIAS)
        );
        assert_eq!(found[1].card.as_ref().unwrap().invited_as, None);
    }

    #[test]
    fn exchange_prefixes_are_dropped() {
        let mut cancel = mail("b", "ana@example.com", 2, Method::Cancel, 1);
        cancel.invite.as_mut().unwrap().summary = "Canceled: Lunch".into();
        let found = marked(vec![invitation("a", 1, 0), cancel.clone()]);
        assert_eq!(found[1].card.as_ref().unwrap().title, "Lunch");

        let prefixes = [
            ("Canceled: ", Method::Cancel),
            ("Cancelled: ", Method::Cancel),
            ("Accepted: ", Method::Reply),
            ("Declined: ", Method::Reply),
            ("Tentative: ", Method::Reply),
            ("Tentatively accepted: ", Method::Reply),
        ];
        for (prefix, method) in prefixes {
            let mut alone = mail("x", "ana@example.com", 1, method, 0);
            alone.invite.as_mut().unwrap().summary = format!("{prefix}Dinner");
            let found = marked(vec![alone]);
            assert_eq!(found[0].card.as_ref().unwrap().title, "Dinner", "{prefix}");
        }

        let mut request = invitation("y", 1, 0);
        request.invite.as_mut().unwrap().summary = "Canceled: a policy".into();
        let found = marked(vec![request]);
        assert_eq!(found[0].card.as_ref().unwrap().title, "Canceled: a policy");
    }

    #[test]
    fn a_cancelled_series_request_cancels_its_occurrences() {
        let mut series = invitation("a", 2, 1);
        series.invite.as_mut().unwrap().cancelled = true;
        let mut occurrence = invitation("b", 1, 0);
        occurrence.invite.as_mut().unwrap().recurrence_id = Some(crate::Moment::At(
            Utc.with_ymd_and_hms(2026, 11, 16, 12, 0, 0).unwrap(),
        ));
        let found = marked(vec![occurrence, series]);
        assert_eq!(state(&found[0]), CardState::Cancelled);
        assert_eq!(state(&found[1]), CardState::Live);
    }

    #[test]
    fn my_answer_is_found_among_several_attendees() {
        let mut reply = answer("b", ME, 2, 0, "ACCEPTED");
        let listed = &mut reply.invite.as_mut().unwrap().attendees;
        listed.insert(
            0,
            Attendee {
                address: "ben@example.com".into(),
                name: None,
                answer: Some("DECLINED".into()),
                claimed: None,
            },
        );
        listed[1].address = "Me@Example.org".into();
        let found = marked(vec![invitation("a", 1, 0), reply]);
        assert_eq!(
            found[0].card.as_ref().unwrap().mine,
            Some(MyAnswer {
                answer: "ACCEPTED".into(),
                address: ME.into()
            })
        );
    }

    #[test]
    fn someone_elses_answer_in_a_reply_from_me_is_not_mine() {
        let mut reply = answer("b", ME, 2, 0, "ACCEPTED");
        let listed = &mut reply.invite.as_mut().unwrap().attendees;
        listed[0].address = "ben@example.com".into();
        listed.push(Attendee {
            address: "cy@example.com".into(),
            name: None,
            answer: Some("DECLINED".into()),
            claimed: None,
        });
        let found = marked(vec![invitation("a", 1, 0), reply]);
        assert_eq!(found[0].card.as_ref().unwrap().mine, None);
    }

    #[test]
    fn a_later_answer_without_a_sequence_counts() {
        let found = marked(vec![
            answer("early", ME, 1, 0, "DECLINED"),
            invitation("a", 2, 2),
            answer("late", ME, 3, 0, "ACCEPTED"),
        ]);
        assert_eq!(
            found[1]
                .card
                .as_ref()
                .unwrap()
                .mine
                .as_ref()
                .unwrap()
                .answer,
            "ACCEPTED"
        );
        let found = marked(vec![
            answer("early", ME, 1, 0, "DECLINED"),
            invitation("a", 2, 2),
        ]);
        assert_eq!(found[1].card.as_ref().unwrap().mine, None);
    }

    #[test]
    fn a_message_without_an_invite_has_no_card() {
        let found = marked(vec![message("a", &[], "ana@example.com", 1)]);
        assert!(found[0].card.is_none());
    }
}
