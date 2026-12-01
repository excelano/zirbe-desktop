// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::path::Path;

use super::fake::{DRAFTS, Fake, SENT, TRASH};
use super::harness::Harness;
use super::worker::{ME, signed_in};
use crate::{Card, CardState, INBOX, MailSource, Moment, MyAnswer, Scope};

fn fixture(name: &str) -> String {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("src/tests/invitations")
        .join(name);
    std::fs::read_to_string(&path).unwrap_or_else(|error| panic!("{}: {error}", path.display()))
}

fn delivered(mail: &[(&str, &str)]) -> Harness<Fake> {
    signed_in(|fake| {
        for (folder, name) in mail {
            fake.deliver(folder, &fixture(name));
        }
    })
}

struct Shown {
    conversation: String,
    card: Card,
    start: Option<Moment>,
    organizer: Option<String>,
}

fn shown(harness: &Harness<Fake>, message_id: &str) -> Shown {
    harness
        .held(&Scope::AllInboxes)
        .into_iter()
        .find_map(|conversation| {
            let message = conversation
                .messages
                .iter()
                .find(|message| message.message_id.as_deref() == Some(message_id))?;
            let invite = message.invite.as_ref();
            Some(Shown {
                conversation: conversation.key.clone(),
                card: message.card.clone().expect("a card"),
                start: invite.and_then(|invite| invite.start.clone()),
                organizer: invite
                    .and_then(|invite| invite.organizer.as_ref())
                    .map(|organizer| organizer.address.clone()),
            })
        })
        .unwrap_or_else(|| panic!("{message_id} held in the inbox"))
}

fn at(instant: &str) -> Option<Moment> {
    Some(Moment::At(instant.parse().expect("an instant")))
}

#[test]
fn google_keeps_an_event_moved_to_another_calendar_apart_from_its_invitation() {
    let harness = delivered(&[
        (INBOX, "google-invitation.eml"),
        (INBOX, "google-moved-update.eml"),
        (INBOX, "google-moved-cancellation.eml"),
    ]);
    let invitation = shown(&harness, "<xd580987913b21652@example.com>");
    let update = shown(&harness, "<x01b86228942a33d0@example.com>");
    let cancellation = shown(&harness, "<xf95dfe0cf04376cc@example.com>");
    for shown in [&invitation, &update, &cancellation] {
        assert_eq!(shown.card.title, "Unitempo move test google (delete me)");
        assert_eq!(shown.start, at("2026-12-20T15:00:00Z"));
        assert_eq!(shown.card.mine, None);
    }
    assert_eq!(invitation.card.state, CardState::Live);
    assert_eq!(update.card.state, CardState::Live);
    assert_eq!(cancellation.card.state, CardState::Live);
    assert_ne!(invitation.conversation, update.conversation);
    assert_ne!(invitation.conversation, cancellation.conversation);
    assert_ne!(update.conversation, cancellation.conversation);
}

#[test]
fn a_google_web_invitation_starts_at_noon_in_chicago() {
    let harness = delivered(&[(INBOX, "google-web-invitation.eml")]);
    let invitation = shown(&harness, "<x6f407ef3f1dd4310@example.com>");
    assert_eq!(invitation.card.title, "Test from gmail");
    assert_eq!(invitation.start, at("2026-12-01T18:00:00Z"));
    assert_eq!(
        invitation.organizer.as_deref(),
        Some("organizer-google-web@example.com")
    );
    assert_eq!(invitation.card.state, CardState::Live);
    assert_eq!(invitation.card.mine, None);
    assert_eq!(invitation.card.invited_as, None);
}

#[test]
fn an_exchange_invitation_in_utc() {
    let harness = delivered(&[(INBOX, "exchange-invitation.eml")]);
    let invitation = shown(&harness, "<x02483b783cd3abb0@example.com>");
    assert_eq!(invitation.card.title, "Unitempo M11 from Microsoft");
    assert_eq!(invitation.start, at("2026-12-11T16:00:00Z"));
    assert_eq!(invitation.card.state, CardState::Live);
    assert_eq!(invitation.card.mine, None);
}

#[test]
fn an_exchange_series_stays_live_beside_its_cancelled_occurrence() {
    let harness = delivered(&[
        (INBOX, "exchange-weekly.eml"),
        (INBOX, "exchange-cancelled-occurrence.eml"),
    ]);
    let series = shown(&harness, "<x141ae22c9bfd8430@example.com>");
    let occurrence = shown(&harness, "<xb601ad919599669d@example.com>");
    assert_eq!(series.conversation, occurrence.conversation);
    assert_eq!(series.card.title, "Unitempo Zirbe weekly");
    assert_eq!(series.start, at("2026-12-11T16:00:00Z"));
    assert_eq!(series.card.state, CardState::Live);
    assert_eq!(occurrence.card.title, "Unitempo Zirbe weekly");
    assert_eq!(occurrence.start, at("2026-12-18T16:00:00Z"));
    assert_eq!(occurrence.card.state, CardState::Live);
}

#[test]
fn an_exchange_reply_without_its_invitation_is_titled_by_its_meeting() {
    let harness = delivered(&[(INBOX, "exchange-reply.eml")]);
    let reply = shown(&harness, "<x49c322684a463aa2@example.com>");
    assert_eq!(reply.card.title, "Unitempo M15 Windows invite");
    assert_eq!(reply.start, at("2026-12-03T15:00:00Z"));
    assert_eq!(reply.card.state, CardState::Live);
    assert_eq!(reply.card.mine, None);
}

#[test]
fn an_outlook_invitation_shows_the_answer_sent_from_another_app() {
    let harness = delivered(&[
        (INBOX, "outlook-invitation.eml"),
        (SENT, "outlook-sent-answer.eml"),
    ]);
    let invitation = shown(&harness, "<x0ed7e7f708593139@example.com>");
    let answer = shown(&harness, "<answer-outlook-invitation@example.org>");
    assert_eq!(invitation.conversation, answer.conversation);
    assert_eq!(
        invitation.card.title,
        "Test from Zirbe Test (outlook.com personal)"
    );
    assert_eq!(invitation.start, at("2026-12-01T17:00:00Z"));
    assert_eq!(invitation.card.state, CardState::Live);
    assert_eq!(
        invitation.card.mine,
        Some(MyAnswer {
            answer: "ACCEPTED".into(),
            address: ME.into(),
        })
    );
    assert_eq!(answer.card.title, invitation.card.title);
    assert_eq!(answer.card.mine, None);
}

#[test]
fn cpanel_invitations_name_their_organizer_only_in_the_calendar_part() {
    let harness = delivered(&[
        (INBOX, "cpanel-invitation.eml"),
        (INBOX, "cpanel-weekly.eml"),
    ]);
    let single = shown(&harness, "<E1xYR75-00000004KE3-09Jo@example.com>");
    let weekly = shown(&harness, "<E1xYRId-00000004cNK-3I9c@example.com>");
    assert_ne!(single.conversation, weekly.conversation);
    for shown in [&single, &weekly] {
        assert_eq!(
            shown.organizer.as_deref(),
            Some("organizer-cpanel@example.com")
        );
        assert_eq!(shown.card.mine, None);
        assert_eq!(shown.card.invited_as, None);
    }
    assert_eq!(single.card.title, "Zirbe probe cpanel single");
    assert_eq!(single.start, at("2026-12-15T17:00:00Z"));
    assert_eq!(single.card.state, CardState::Live);
    assert_eq!(weekly.card.title, "Zirbe probe cpanel weekly");
    assert_eq!(weekly.start, at("2026-12-16T16:00:00Z"));
    assert_eq!(weekly.card.state, CardState::Live);
}

#[test]
fn a_proton_invitation_in_chicago_time() {
    let harness = delivered(&[(INBOX, "proton-invitation.eml")]);
    let invitation = shown(&harness, "<proton-invitation@example.com>");
    assert_eq!(invitation.card.title, "Test invitation from Proton");
    assert_eq!(invitation.start, at("2026-12-01T20:00:00Z"));
    assert_eq!(
        invitation.organizer.as_deref(),
        Some("organizer-proton@example.com")
    );
    assert_eq!(invitation.card.state, CardState::Live);
    assert_eq!(invitation.card.mine, None);
    assert_eq!(invitation.card.invited_as, None);
}

#[test]
fn an_icloud_cancellation_joins_its_invitation_through_the_organizers_email() {
    let harness = delivered(&[
        (INBOX, "icloud-invitation.eml"),
        (INBOX, "icloud-cancellation.eml"),
    ]);
    let invitation = shown(&harness, "<67714195.197024209.1796150593275@example.com>");
    let cancellation = shown(&harness, "<1043545010.196156976.1796150896103@example.com>");
    assert_eq!(invitation.conversation, cancellation.conversation);
    for shown in [&invitation, &cancellation] {
        assert_eq!(shown.card.title, "Zirbe probe icloud mail");
        assert_eq!(shown.start, at("2026-12-17T16:00:00Z"));
        assert_eq!(
            shown.organizer.as_deref(),
            Some("organizer-icloud@example.com")
        );
        assert_eq!(shown.card.mine, None);
    }
    assert_eq!(invitation.card.state, CardState::Cancelled);
    assert_eq!(cancellation.card.state, CardState::Live);
}

#[test]
fn a_published_sign_up_slot_shows_as_a_live_card() {
    let harness = delivered(&[(INBOX, "publish-signup.eml")]);
    let slot = shown(&harness, "<signup-confirmation-4821@example.com>");
    assert_eq!(slot.card.title, "Pancake breakfast: Kitchen helper");
    assert_eq!(slot.start, at("2027-01-09T13:30:00Z"));
    assert_eq!(slot.card.state, CardState::Live);
    assert_eq!(slot.card.mine, None);
}

#[test]
fn an_answer_counts_once_a_copy_is_filed_outside_drafts() {
    let harness = delivered(&[
        (INBOX, "outlook-invitation.eml"),
        (DRAFTS, "outlook-sent-answer.eml"),
    ]);
    let drafts = harness.folder(DRAFTS);
    harness.store.open(&drafts);
    harness.settle();
    let answered = "<x0ed7e7f708593139@example.com>";
    assert_eq!(shown(&harness, answered).card.mine, None);

    harness
        .server
        .deliver(TRASH, &fixture("outlook-sent-answer.eml"));
    let trash = harness.folder(TRASH);
    harness.store.open(&trash);
    harness.settle();
    assert_eq!(
        shown(&harness, answered).card.mine,
        Some(MyAnswer {
            answer: "ACCEPTED".into(),
            address: ME.into(),
        })
    );
}
