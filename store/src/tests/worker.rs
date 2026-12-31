// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::time::{Duration, Instant};

use chrono::TimeZone;

use super::fake::{DRAFTS, Fake, Folder, SENT, SPAM, TRASH};
use super::harness::{Harness, WAIT};
use crate::{
    Account, Alert, Arrival, Change, Class, Conversation, Draft, INBOX, Kind, MailSource, Person,
    Scope, Status, Store,
};

const PASSWORD: &str = "right";
pub(super) const ME: &str = "me@example.org";
const ARCHIVE: &str = "INBOX.Archive";

fn account() -> Account {
    Account {
        address: ME.into(),
        imap_host: "imap.example.org".into(),
        imap_port: 993,
        smtp_host: "smtp.example.org".into(),
        smtp_port: 465,
        ..Account::default()
    }
}

fn fresh() -> Harness<Fake> {
    Harness::new(Fake::new(PASSWORD), account())
}

pub(super) fn signed_in(seed: impl FnOnce(&Fake)) -> Harness<Fake> {
    let harness = fresh();
    seed(&harness.server);
    harness.sign_in(PASSWORD).expect("a sign-in");
    harness
}

fn mail(id: &str, from: &str, subject: &str, minute: u32, answers: Option<&str>) -> String {
    let threading = answers.map_or(String::new(), |parent| {
        format!("In-Reply-To: <{parent}@example.org>\r\nReferences: <{parent}@example.org>\r\n")
    });
    format!(
        "From: {from}\r\nTo: {ME}\r\nSubject: {subject}\r\n\
         Date: Mon, 16 Nov 2026 10:{minute:02}:00 +0000\r\n\
         Message-ID: <{id}@example.org>\r\n{threading}\
         Content-Type: text/plain; charset=utf-8\r\n\r\nThis is {id}.\r\n"
    )
}

#[test]
fn signing_in_fetches_the_inbox_and_sent_and_leaves_other_folders_for_later() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &mail("a", "ana@example.org", "Lunch", 1, None));
        fake.deliver(SENT, &mail("b", ME, "Plans", 2, None));
        fake.deliver(SPAM, &mail("c", "win@example.net", "Prize", 3, None));
    });
    let log = harness.server.take_log();
    assert!(log.contains(&format!("sync {INBOX}")));
    assert!(log.contains(&format!("sync {SENT}")));
    assert!(!log.contains(&format!("sync {SPAM}")));
    assert_eq!(harness.titles(&Scope::AllInboxes), ["Lunch"]);
    assert!(harness.store.loaded(&harness.folder(INBOX)));
    assert!(!harness.store.loaded(&harness.folder(SPAM)));
    assert_eq!(harness.unread(SPAM), 1);
    assert!(matches!(harness.store.status(), Status::Synced(_)));
}

#[test]
fn opening_a_folder_fetches_that_folder_alone() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &mail("a", "ana@example.org", "Lunch", 1, None));
        fake.deliver(SPAM, &mail("c", "win@example.net", "Prize", 3, None));
    });
    harness.server.take_log();
    let spam = harness.folder(SPAM);
    harness.store.open(&spam);
    harness.settle();
    assert_eq!(harness.server.take_log(), ["sync INBOX.spam"]);
    assert!(harness.store.loaded(&spam));
    assert_eq!(harness.titles(&spam), ["Prize"]);
}

#[test]
fn a_wrong_password_signs_nothing_in_and_saves_nothing() {
    let harness = fresh();
    let refused = harness.sign_in("wrong");
    assert!(refused.expect_err("a refusal").contains("refused"));
    assert!(harness.store.accounts().is_empty());
    assert!(harness.server.state().keyring.is_empty());
}

#[test]
fn a_password_the_server_stops_accepting_locks_the_account() {
    let harness = signed_in(|_| {});
    harness.server.state().password = "changed".into();
    harness.store.refresh();
    harness.settle();
    assert!(harness.store.locked(&harness.key()));
    assert!(matches!(harness.store.status(), Status::Failed(error) if error.contains("refused")));
    let logins = harness.server.state().logins;
    for _ in 0..2 {
        harness.store.refresh();
        harness.settle();
    }
    assert_eq!(harness.server.state().logins, logins);
    assert!(matches!(harness.store.status(), Status::Failed(error) if error.contains("refused")));
    harness
        .store
        .sign_in_again(&harness.key(), "changed".into())
        .recv_timeout(WAIT)
        .expect("a reply")
        .expect("the new password");
    harness.settle();
    assert!(!harness.store.locked(&harness.key()));
    assert_eq!(harness.server.state().keyring[&harness.key()], "changed");
}

#[test]
fn trashing_hides_the_conversation_at_once_and_moves_it_on_the_server() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &mail("a", "ana@example.org", "Lunch", 1, None));
        fake.deliver(INBOX, &mail("b", "ben@example.org", "Hike", 2, None));
    });
    let lunch = harness
        .held(&Scope::AllInboxes)
        .into_iter()
        .find(|c| c.title == "Lunch")
        .expect("the lunch conversation");
    harness.server.take_log();
    harness
        .store
        .change(&[lunch], &Scope::AllInboxes, Change::Trash);
    assert_eq!(harness.titles(&Scope::AllInboxes), ["Hike"]);
    harness.settle();
    assert!(
        harness
            .server
            .take_log()
            .contains(&"move INBOX [1] -> INBOX.Trash".to_string())
    );
    assert_eq!(harness.server.uids(INBOX), [2]);
    assert_eq!(harness.server.uids(TRASH).len(), 1);
    let trash = harness.folder(TRASH);
    harness.store.open(&trash);
    harness.settle();
    assert_eq!(harness.titles(&trash), ["Lunch"]);
}

#[test]
fn archiving_without_an_archive_folder_creates_one_first() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &mail("a", "ana@example.org", "Lunch", 1, None));
    });
    let lunch = harness.held(&Scope::AllInboxes);
    harness.server.take_log();
    harness
        .store
        .change(&lunch, &Scope::AllInboxes, Change::Archive);
    harness.settle();
    let log = harness.server.take_log();
    let created = log
        .iter()
        .position(|entry| entry.starts_with("create "))
        .expect("a folder created");
    let moved = log
        .iter()
        .position(|entry| entry.starts_with("move INBOX [1] -> "))
        .expect("the message moved");
    assert!(created < moved);
    let archive = log[created].trim_start_matches("create ").to_string();
    assert_eq!(harness.server.uids(&archive).len(), 1);
    assert!(
        harness
            .store
            .folders(&harness.key())
            .iter()
            .any(|folder| folder.name == archive)
    );
}

#[test]
fn archiving_beside_a_folder_named_in_a_wide_alphabet_creates_the_archive() {
    let harness = signed_in(|fake| {
        let mut state = fake.state();
        state.folders.retain(|name, _| name == INBOX);
        state.folders.insert("Входящие".into(), Folder::new(None));
        drop(state);
        fake.deliver(INBOX, &mail("a", "ana@example.org", "Lunch", 1, None));
    });
    let lunch = harness.held(&Scope::AllInboxes);
    harness.server.take_log();
    harness
        .store
        .change(&lunch, &Scope::AllInboxes, Change::Archive);
    harness.settle();
    assert!(
        harness
            .server
            .take_log()
            .contains(&"create Archive".to_string())
    );
    assert_eq!(harness.server.uids("Archive").len(), 1);
}

#[test]
fn reading_a_conversation_marks_it_seen_on_the_server() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &mail("a", "ana@example.org", "Lunch", 1, None));
        fake.deliver(
            INBOX,
            &mail("b", "ana@example.org", "Re: Lunch", 2, Some("a")),
        );
    });
    assert_eq!(harness.unread(INBOX), 2);
    let lunch = harness.held(&Scope::AllInboxes).remove(0);
    assert_eq!(lunch.unread, 2);
    harness.store.mark_read(&lunch);
    harness.settle();
    assert_eq!(harness.unread(INBOX), 0);
    assert!(
        harness.server.state().folders[INBOX]
            .messages
            .values()
            .all(|stored| stored.seen)
    );
    assert_eq!(harness.held(&Scope::AllInboxes)[0].unread, 0);
}

fn draft(harness: &Harness<Fake>) -> Draft {
    Draft {
        account: harness.key(),
        to: vec![Person {
            name: None,
            address: "ana@example.org".into(),
            claimed: None,
        }],
        subject: "Plans".into(),
        body: "Saturday?".into(),
        ..Draft::default()
    }
}

#[test]
fn a_sent_message_shows_at_once_and_its_copy_is_filed_in_sent() {
    let harness = signed_in(|_| {});
    harness
        .store
        .send(draft(&harness))
        .recv_timeout(WAIT)
        .expect("a send reply")
        .expect("a sent message");
    assert_eq!(harness.titles(&Scope::AllInboxes), ["Plans"]);
    harness.settle();
    assert_eq!(harness.server.state().sent.len(), 1);
    harness.store.refresh();
    harness.settle();
    assert_eq!(harness.server.uids(SENT).len(), 1);
    let plans = harness.held(&Scope::AllInboxes);
    assert_eq!(plans.len(), 1);
    assert_eq!(plans[0].messages.len(), 1);
    assert_eq!(plans[0].messages[0].mailbox, SENT);
}

fn unanswered(harness: &Harness<Fake>) -> Vec<Conversation> {
    harness
        .store
        .send(draft(harness))
        .recv_timeout(WAIT)
        .expect("a send reply")
        .expect("a sent message");
    for _ in 0..2 {
        harness.store.refresh();
        harness.settle();
    }
    let held = harness.held(&Scope::AllInboxes);
    assert_eq!(held.len(), 1);
    assert_ne!(held[0].copies[0].uid, 0);
    held
}

#[test]
fn trashing_an_unanswered_message_from_the_inbox_moves_its_sent_copy() {
    let harness = signed_in(|_| {});
    let plans = unanswered(&harness);
    harness
        .store
        .change(&plans, &Scope::AllInboxes, Change::Trash);
    assert!(harness.titles(&Scope::AllInboxes).is_empty());
    harness.settle();
    harness.store.refresh();
    harness.settle();
    assert!(harness.titles(&Scope::AllInboxes).is_empty());
    assert!(harness.server.uids(SENT).is_empty());
    assert_eq!(harness.server.uids(TRASH).len(), 1);
}

#[test]
fn archiving_an_unanswered_message_from_the_inbox_leaves_its_sent_copy() {
    let harness = signed_in(|_| {});
    let plans = unanswered(&harness);
    harness
        .store
        .change(&plans, &Scope::AllInboxes, Change::Archive);
    assert!(harness.titles(&Scope::AllInboxes).is_empty());
    harness.settle();
    harness.store.refresh();
    harness.settle();
    assert!(harness.titles(&Scope::AllInboxes).is_empty());
    assert_eq!(harness.server.uids(SENT).len(), 1);
}

fn queue(harness: &Harness<Fake>, draft: Draft) {
    harness.server.fail("send", true);
    harness
        .store
        .send(draft)
        .recv_timeout(WAIT)
        .expect("a send reply")
        .expect("a queued message");
    harness.settle();
}

fn recover(harness: &Harness<Fake>) {
    harness.server.fail("send", false);
    harness.server.fail("append", false);
    for _ in 0..2 {
        harness.store.refresh();
        harness.settle();
    }
}

fn answer(harness: &Harness<Fake>) -> Draft {
    Draft {
        subject: "Re: Lunch".into(),
        in_reply_to: Some("<a@example.org>".into()),
        references: vec!["<a@example.org>".into()],
        ..draft(harness)
    }
}

fn lunch_with(answer: impl Fn(&Harness<Fake>) -> Draft) -> (Harness<Fake>, Vec<Conversation>) {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &mail("a", "ana@example.org", "Lunch", 1, None));
    });
    queue(&harness, answer(&harness));
    let lunch = harness.held(&Scope::AllInboxes);
    assert_eq!(lunch.len(), 1);
    assert!(lunch[0].messages.iter().any(|message| message.waiting));
    (harness, lunch)
}

#[test]
fn trashing_a_waiting_message_keeps_it_in_drafts_and_never_sends_it() {
    let harness = signed_in(|_| {});
    let ben = Person {
        name: None,
        address: "ben@example.org".into(),
        claimed: None,
    };
    let secret = Draft {
        bcc: vec![ben],
        ..draft(&harness)
    };
    queue(&harness, secret);
    let plans = harness.held(&Scope::AllInboxes);
    harness
        .store
        .change(&plans, &Scope::AllInboxes, Change::Trash);
    assert!(harness.titles(&Scope::AllInboxes).is_empty());
    harness.settle();
    assert!(harness.store.notices()[0].contains("Drafts"));
    recover(&harness);
    assert!(harness.server.state().sent.is_empty());
    assert!(harness.titles(&Scope::AllInboxes).is_empty());
    assert_eq!(harness.server.subjects(DRAFTS), ["Plans"]);
    let drafts = harness.folder(DRAFTS);
    harness.store.open(&drafts);
    harness.settle();
    let kept = harness.held(&drafts);
    assert_eq!(kept[0].messages[0].text, "Saturday?");
    let raw = String::from_utf8(
        harness.server.state().folders[DRAFTS]
            .messages
            .values()
            .next()
            .expect("the draft")
            .raw
            .clone(),
    )
    .expect("text");
    assert!(raw.starts_with("Bcc: ben@example.org\r\n"), "{raw}");
}

#[test]
fn trashing_or_junking_a_conversation_cancels_its_waiting_reply() {
    for change in [Change::Trash, Change::Junk] {
        let (harness, lunch) = lunch_with(answer);
        harness.store.change(&lunch, &Scope::AllInboxes, change);
        harness.settle();
        recover(&harness);
        assert!(harness.server.state().sent.is_empty());
        assert!(harness.server.uids(INBOX).is_empty());
        assert_eq!(harness.server.subjects(DRAFTS), ["Re: Lunch"]);
    }
}

#[test]
fn archiving_a_conversation_lets_its_waiting_reply_go() {
    let (harness, lunch) = lunch_with(answer);
    harness
        .store
        .change(&lunch, &Scope::AllInboxes, Change::Archive);
    harness.settle();
    assert!(harness.store.notices().is_empty());
    recover(&harness);
    assert_eq!(harness.server.state().sent.len(), 1);
    assert!(harness.server.uids(DRAFTS).is_empty());
}

#[test]
fn a_canceled_reply_the_server_cannot_take_yet_is_saved_to_drafts_once() {
    let (harness, lunch) = lunch_with(answer);
    harness.server.fail("append", true);
    harness
        .store
        .change(&lunch, &Scope::AllInboxes, Change::Trash);
    harness.settle();
    harness.store.refresh();
    harness.settle();
    assert!(harness.server.uids(DRAFTS).is_empty());
    assert!(matches!(harness.store.status(), Status::Failed(error) if error.contains("Drafts")));
    recover(&harness);
    assert_eq!(harness.server.uids(DRAFTS).len(), 1);
    assert!(harness.server.state().sent.is_empty());
}

#[test]
fn a_waiting_reaction_is_dropped_with_its_conversation() {
    let (harness, lunch) = lunch_with(|harness| Draft {
        reaction: Some("👍".into()),
        body: "👍".into(),
        ..answer(harness)
    });
    harness
        .store
        .change(&lunch, &Scope::AllInboxes, Change::Trash);
    harness.settle();
    recover(&harness);
    assert!(harness.server.state().sent.is_empty());
    assert!(harness.server.uids(DRAFTS).is_empty());
}

#[test]
fn a_waiting_message_trashed_during_a_sync_is_not_sent_by_it() {
    let harness = signed_in(|_| {});
    queue(&harness, draft(&harness));
    queue(
        &harness,
        Draft {
            subject: "Regrets".into(),
            ..draft(&harness)
        },
    );
    let regrets: Vec<_> = harness
        .held(&Scope::AllInboxes)
        .into_iter()
        .filter(|c| c.title == "Regrets")
        .collect();
    harness.server.fail("send", false);
    harness.server.take_log();
    harness.server.pause_sends(true);
    harness.store.refresh();
    let started = Instant::now();
    while !harness.server.state().log.contains(&"send".to_string()) {
        assert!(started.elapsed() < WAIT, "no send began");
        std::thread::sleep(Duration::from_millis(10));
    }
    harness
        .store
        .change(&regrets, &Scope::AllInboxes, Change::Trash);
    harness.server.pause_sends(false);
    harness.settle();
    recover(&harness);
    assert_eq!(harness.server.state().sent.len(), 1);
    assert_eq!(harness.server.subjects(DRAFTS), ["Regrets"]);
    assert_eq!(harness.titles(&Scope::AllInboxes), ["Plans"]);
}

#[test]
fn trashing_a_waiting_message_that_has_just_gone_says_so() {
    let harness = signed_in(|_| {});
    queue(&harness, draft(&harness));
    let plans = harness.held(&Scope::AllInboxes);
    recover(&harness);
    harness
        .store
        .change(&plans, &Scope::AllInboxes, Change::Trash);
    harness.settle();
    assert!(harness.store.notices()[0].contains("already"));
    assert_eq!(harness.server.state().sent.len(), 1);
    assert!(harness.server.uids(DRAFTS).is_empty());
}

#[test]
fn a_waiting_message_is_not_trashed_without_a_drafts_folder() {
    let harness = signed_in(|fake| {
        fake.state().folders.remove(DRAFTS);
    });
    queue(&harness, draft(&harness));
    let plans = harness.held(&Scope::AllInboxes);
    harness
        .store
        .change(&plans, &Scope::AllInboxes, Change::Trash);
    assert!(harness.store.notices()[0].contains("no Drafts folder"));
    harness.settle();
    assert_eq!(harness.titles(&Scope::AllInboxes), ["Plans"]);
}

#[test]
fn a_waiting_message_archived_with_another_conversation_stays_listed() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &mail("a", "ana@example.org", "Lunch", 1, None));
    });
    queue(&harness, draft(&harness));
    let both = harness.held(&Scope::AllInboxes);
    assert_eq!(both.len(), 2);
    harness
        .store
        .change(&both, &Scope::AllInboxes, Change::Archive);
    harness.settle();
    assert_eq!(harness.titles(&Scope::AllInboxes), ["Plans"]);
}

#[test]
fn archiving_or_moving_a_waiting_message_says_why_it_stays() {
    for change in [Change::Archive, Change::Move("Projects".into())] {
        let harness = signed_in(|_| {});
        queue(&harness, draft(&harness));
        let plans = harness.held(&Scope::AllInboxes);
        harness.store.change(&plans, &Scope::AllInboxes, change);
        harness.settle();
        assert_eq!(
            harness.store.notices(),
            ["“Plans” stays: it is still waiting to send"]
        );
        assert_eq!(harness.titles(&Scope::AllInboxes), ["Plans"]);
    }
}

#[test]
fn a_sent_copy_the_server_refuses_is_saved_on_a_later_sync() {
    let harness = signed_in(|_| {});
    harness.server.fail("append", true);
    harness
        .store
        .send(draft(&harness))
        .recv_timeout(WAIT)
        .expect("a send reply")
        .expect("a sent message");
    harness.store.refresh();
    harness.settle();
    assert!(harness.server.uids(SENT).is_empty());
    assert!(matches!(harness.store.status(), Status::Failed(error) if error.contains("Sent")));
    harness.server.fail("append", false);
    harness.store.refresh();
    harness.settle();
    assert_eq!(harness.server.uids(SENT).len(), 1);
    assert!(matches!(harness.store.status(), Status::Synced(_)));
    harness.store.refresh();
    harness.settle();
    assert_eq!(harness.server.uids(SENT).len(), 1);
}

#[test]
fn a_message_that_also_reaches_the_inbox_is_still_saved_to_sent() {
    let harness = signed_in(|_| {});
    harness
        .store
        .send(draft(&harness))
        .recv_timeout(WAIT)
        .expect("a send reply")
        .expect("a sent message");
    let raw = String::from_utf8(harness.server.state().sent[0].clone()).expect("UTF-8 mail");
    harness.server.deliver(INBOX, &raw);
    harness.store.refresh();
    harness.settle();
    assert_eq!(harness.server.uids(SENT).len(), 1);
}

#[test]
fn a_copy_the_server_filed_itself_is_not_saved_again() {
    let harness = signed_in(|_| {});
    harness.server.state().files_sent = true;
    harness
        .store
        .send(draft(&harness))
        .recv_timeout(WAIT)
        .expect("a send reply")
        .expect("a sent message");
    harness.store.refresh();
    harness.settle();
    harness.store.refresh();
    harness.settle();
    assert_eq!(harness.server.uids(SENT).len(), 1);
    assert!(
        !harness
            .server
            .take_log()
            .iter()
            .any(|entry| entry.starts_with("append"))
    );
}

#[test]
fn a_reply_marks_the_message_it_answers_as_answered() {
    let harness = signed_in(|server| {
        server.deliver(INBOX, &mail("ask", "ana@example.org", "Plans", 1, None));
    });
    let reply = Draft {
        in_reply_to: Some("<ask@example.org>".into()),
        ..draft(&harness)
    };
    harness.server.take_log();
    harness
        .store
        .send(reply)
        .recv_timeout(WAIT)
        .expect("a send reply")
        .expect("a sent message");
    harness.settle();
    assert!(
        harness
            .server
            .take_log()
            .iter()
            .any(|entry| entry == &format!("flag {INBOX} [1] \\Answered true"))
    );
}

#[test]
fn a_message_the_server_does_not_take_is_reported_and_not_shown() {
    let harness = signed_in(|_| {});
    harness.server.fail("refuse", true);
    let refused = harness
        .store
        .send(draft(&harness))
        .recv_timeout(WAIT)
        .expect("a send reply");
    assert!(refused.is_err());
    harness.settle();
    assert!(harness.titles(&Scope::AllInboxes).is_empty());
    assert!(harness.server.uids(SENT).is_empty());
}

#[test]
fn a_saved_draft_goes_to_drafts_and_replaces_the_one_before() {
    let harness = signed_in(|_| {});
    harness
        .store
        .save_draft(draft(&harness))
        .recv_timeout(WAIT)
        .expect("a reply")
        .expect("a saved draft");
    harness.settle();
    let first = harness.server.uids(DRAFTS);
    assert_eq!(first.len(), 1);
    let again = Draft {
        body: "Sunday?".into(),
        replaces: Some((DRAFTS.into(), first[0])),
        ..draft(&harness)
    };
    harness
        .store
        .save_draft(again)
        .recv_timeout(WAIT)
        .expect("a reply")
        .expect("a saved draft");
    harness.settle();
    let second = harness.server.uids(DRAFTS);
    assert_eq!(second.len(), 1);
    assert_ne!(second, first);
}

#[test]
fn emptying_trash_keeps_mail_that_arrived_after_the_last_look() {
    let harness = signed_in(|fake| {
        fake.deliver(TRASH, &mail("a", "ana@example.org", "Old", 1, None));
        fake.deliver(TRASH, &mail("b", "ben@example.org", "Older", 2, None));
    });
    let trash = harness.folder(TRASH);
    harness.store.open(&trash);
    harness.settle();
    assert_eq!(harness.held(&trash).len(), 2);
    let late = harness
        .server
        .deliver(TRASH, &mail("c", "cy@example.org", "Late", 3, None));
    harness.server.take_log();
    harness.store.empty(&harness.key(), TRASH);
    assert!(harness.held(&trash).is_empty());
    harness.settle();
    assert_eq!(harness.server.take_log(), ["empty INBOX.Trash 2"]);
    assert_eq!(harness.server.uids(TRASH), [late]);
}

#[test]
fn a_blocked_sender_is_moved_to_junk_when_the_inbox_is_next_checked() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &mail("a", "pest@example.net", "Offer", 1, None));
        fake.deliver(INBOX, &mail("b", "ana@example.org", "Lunch", 2, None));
    });
    harness
        .store
        .block(&harness.key(), "Pest@Example.net", true);
    harness.settle();
    assert_eq!(harness.server.uids(INBOX), [2]);
    assert_eq!(harness.server.uids(SPAM).len(), 1);
    assert_eq!(harness.titles(&Scope::AllInboxes), ["Lunch"]);
    assert_eq!(harness.store.blocked(&harness.key()), ["pest@example.net"]);
}

#[test]
fn a_blocked_sender_is_copied_to_junk_once_however_often_the_delete_fails() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &mail("a", "pest@example.net", "Offer", 1, None));
        fake.deliver(INBOX, &mail("b", "ana@example.org", "Lunch", 2, None));
    });
    harness.server.offer_move(false);
    harness.server.fail("delete", true);
    harness
        .store
        .block(&harness.key(), "pest@example.net", true);
    harness.settle();
    assert_eq!(harness.titles(&Scope::AllInboxes), ["Lunch"]);
    for _ in 0..2 {
        harness.store.refresh();
        harness.settle();
    }
    harness.server.fail("delete", false);
    harness.store.refresh();
    harness.settle();
    assert_eq!(harness.server.uids(INBOX), [2]);
    assert_eq!(harness.server.uids(SPAM).len(), 1);
    assert_eq!(harness.titles(&Scope::AllInboxes), ["Lunch"]);
}

#[test]
fn new_mail_announced_by_the_server_is_fetched_and_queued_as_an_arrival() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &mail("a", "ana@example.org", "Lunch", 1, None));
    });
    std::thread::sleep(Duration::from_millis(200));
    harness
        .server
        .deliver(INBOX, &mail("b", "ben@example.org", "Hike", 2, None));
    let deadline = Instant::now() + WAIT;
    let mut arrivals = Vec::new();
    loop {
        arrivals.extend(harness.store.arrivals());
        let listed = harness
            .titles(&Scope::AllInboxes)
            .contains(&"Hike".to_string());
        if (!arrivals.is_empty() && listed) || Instant::now() > deadline {
            break;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(arrivals.len(), 1);
    assert_eq!(arrivals[0].subject, "Hike");
    assert!(
        harness
            .titles(&Scope::AllInboxes)
            .contains(&"Hike".to_string())
    );
}

#[test]
fn the_first_mail_into_an_empty_inbox_is_an_arrival() {
    let harness = signed_in(|_| {});
    std::thread::sleep(Duration::from_millis(200));
    harness
        .server
        .deliver(INBOX, &mail("b", "ben@example.org", "Hike", 2, None));
    let deadline = Instant::now() + WAIT;
    let mut arrivals = Vec::new();
    while arrivals.is_empty() && Instant::now() < deadline {
        arrivals.extend(harness.store.arrivals());
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(arrivals.len(), 1);
    assert_eq!(arrivals[0].subject, "Hike");
}

#[test]
fn mail_that_arrives_with_a_renumbered_inbox_is_an_arrival() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &mail("a", "ana@example.org", "Lunch", 1, None));
    });
    assert_eq!(harness.store.arrivals().len(), 0);
    harness.server.renumber(INBOX);
    harness
        .server
        .deliver(INBOX, &mail("b", "ben@example.org", "Hike", 2, None));
    harness.store.refresh();
    harness.settle();
    let deadline = Instant::now() + WAIT;
    let mut arrivals = Vec::new();
    while arrivals.is_empty() && Instant::now() < deadline {
        arrivals.extend(harness.store.arrivals());
        std::thread::sleep(Duration::from_millis(50));
    }
    std::thread::sleep(Duration::from_millis(200));
    arrivals.extend(harness.store.arrivals());
    let subjects: Vec<&str> = arrivals.iter().map(|a| a.subject.as_str()).collect();
    assert_eq!(subjects, ["Hike"]);
}

#[test]
fn searching_the_server_finds_mail_outside_the_fetched_window() {
    let harness = signed_in(|fake| {
        fake.deliver(SPAM, &mail("a", "ana@example.org", "Invoice 114", 1, None));
        fake.deliver(SPAM, &mail("b", "ben@example.org", "Prize", 2, None));
    });
    let spam = harness.folder(SPAM);
    let found = harness
        .store
        .search_server(&spam, "invoice")
        .recv_timeout(WAIT)
        .expect("a reply")
        .expect("a search");
    harness.settle();
    assert_eq!(found, 1);
    assert_eq!(harness.titles(&spam), ["Invoice 114"]);
}

#[test]
fn signing_out_forgets_the_password_and_the_cached_mail() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &mail("a", "ana@example.org", "Lunch", 1, None));
    });
    let cache = harness
        .dir
        .join("cache")
        .join(crate::cache::file_name(&harness.key()));
    assert!(cache.exists());
    harness.store.sign_out(&harness.account);
    harness.settle();
    assert!(harness.store.accounts().is_empty());
    assert!(harness.store.conversations().is_empty());
    assert!(harness.server.state().keyring.is_empty());
    assert!(!cache.exists());
    assert_eq!(harness.store.status(), Status::NoAccounts);
}

#[test]
fn a_trashed_conversation_stays_gone_while_the_server_refuses_and_moves_once_it_accepts() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &mail("a", "ana@example.org", "Lunch", 1, None));
        fake.deliver(INBOX, &mail("b", "ben@example.org", "Hike", 2, None));
    });
    let lunch = harness
        .held(&Scope::AllInboxes)
        .into_iter()
        .find(|c| c.title == "Lunch")
        .expect("the lunch conversation");
    harness.server.fail("move", true);
    harness
        .store
        .change(&[lunch], &Scope::AllInboxes, Change::Trash);
    harness.settle();
    harness.store.refresh();
    harness.settle();
    assert_eq!(harness.titles(&Scope::AllInboxes), ["Hike"]);
    harness.server.fail("move", false);
    harness.store.refresh();
    harness.settle();
    assert_eq!(harness.server.uids(INBOX), [2]);
    assert_eq!(harness.server.uids(TRASH).len(), 1);
    assert_eq!(harness.titles(&Scope::AllInboxes), ["Hike"]);
}

#[test]
fn unread_mail_trashed_while_the_server_refuses_is_not_announced_again() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &mail("a", "ana@example.org", "Lunch", 1, None));
    });
    harness.store.arrivals();
    let lunch = harness
        .held(&Scope::AllInboxes)
        .into_iter()
        .find(|c| c.title == "Lunch")
        .expect("the lunch conversation");
    assert!(lunch.unread > 0, "the lunch mail is unread");
    harness.server.fail("move", true);
    harness
        .store
        .change(&[lunch], &Scope::AllInboxes, Change::Trash);
    harness.settle();
    harness.store.refresh();
    harness.settle();
    assert!(harness.titles(&Scope::AllInboxes).is_empty());
    assert_eq!(harness.store.arrivals(), []);
}

#[test]
fn a_move_without_move_is_copied_once_however_often_the_delete_fails() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &mail("a", "ana@example.org", "Lunch", 1, None));
        fake.deliver(INBOX, &mail("b", "ben@example.org", "Hike", 2, None));
    });
    let lunch = harness
        .held(&Scope::AllInboxes)
        .into_iter()
        .find(|c| c.title == "Lunch")
        .expect("the lunch conversation");
    harness.server.offer_move(false);
    harness.server.fail("delete", true);
    harness
        .store
        .change(&[lunch], &Scope::AllInboxes, Change::Trash);
    harness.settle();
    for _ in 0..2 {
        harness.store.refresh();
        harness.settle();
    }
    harness.server.fail("delete", false);
    harness.store.refresh();
    harness.settle();
    assert_eq!(harness.server.uids(INBOX), [2]);
    assert_eq!(harness.server.uids(TRASH).len(), 1);
    assert_eq!(harness.titles(&Scope::AllInboxes), ["Hike"]);
}

#[test]
fn a_message_that_cannot_go_yet_waits_and_goes_once_the_server_answers() {
    let harness = signed_in(|_| {});
    harness.server.fail("send", true);
    harness
        .store
        .send(draft(&harness))
        .recv_timeout(WAIT)
        .expect("a send reply")
        .expect("a queued message");
    harness.settle();
    let waiting = harness.held(&Scope::AllInboxes);
    assert_eq!(waiting.len(), 1);
    assert!(waiting[0].messages[0].waiting);
    assert!(harness.server.state().sent.is_empty());
    harness.server.fail("send", false);
    harness.store.refresh();
    harness.settle();
    assert_eq!(harness.server.state().sent.len(), 1);
    harness.store.refresh();
    harness.settle();
    assert_eq!(harness.server.uids(SENT).len(), 1);
    let sent = harness.held(&Scope::AllInboxes);
    assert_eq!(sent.len(), 1);
    assert!(!sent[0].messages[0].waiting);
}

#[test]
fn a_waiting_message_the_server_later_refuses_is_kept_in_drafts() {
    let harness = signed_in(|_| {});
    harness.server.fail("send", true);
    harness
        .store
        .send(draft(&harness))
        .recv_timeout(WAIT)
        .expect("a send reply")
        .expect("a queued message");
    harness.server.fail("send", false);
    harness.server.fail("refuse", true);
    harness.store.refresh();
    harness.settle();
    assert!(harness.server.state().sent.is_empty());
    assert_eq!(harness.server.uids(DRAFTS).len(), 1);
    assert!(harness.titles(&Scope::AllInboxes).is_empty());
    assert!(matches!(harness.store.status(), Status::Failed(error) if error.contains("Drafts")));
}

#[test]
fn a_refused_waiting_message_drafts_cannot_take_yet_is_saved_there_later() {
    let harness = signed_in(|_| {});
    let ben = Person {
        name: None,
        address: "ben@example.org".into(),
        claimed: None,
    };
    let secret = Draft {
        bcc: vec![ben],
        ..draft(&harness)
    };
    queue(&harness, secret);
    harness.server.fail("refuse", true);
    harness.server.fail("append", true);
    harness.store.refresh();
    harness.settle();
    assert!(harness.server.uids(DRAFTS).is_empty());
    recover(&harness);
    assert!(harness.server.state().sent.is_empty());
    assert_eq!(harness.server.subjects(DRAFTS), ["Plans"]);
    let state = harness.server.state();
    let kept = state.folders[DRAFTS].messages.values().next();
    assert!(
        kept.expect("the draft")
            .raw
            .starts_with(b"Bcc: ben@example.org\r\n")
    );
}

#[test]
fn a_sync_that_changes_nothing_leaves_the_cache_file_alone() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &mail("a", "ana@example.org", "Lunch", 1, None));
    });
    let file = std::fs::read_dir(harness.dir.join("cache"))
        .expect("a cache folder")
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .find(|path| {
            path.extension()
                .is_some_and(|extension| extension == "json")
        })
        .expect("an account's cache file");
    let written = |path: &std::path::Path| {
        std::fs::metadata(path)
            .and_then(|meta| meta.modified())
            .expect("a modified time")
    };
    let before = written(&file);
    std::thread::sleep(Duration::from_millis(20));
    harness.store.refresh();
    harness.settle();
    assert_eq!(written(&file), before);
    harness
        .server
        .deliver(INBOX, &mail("b", "ben@example.org", "Hike", 2, None));
    harness.store.refresh();
    harness.settle();
    assert_ne!(written(&file), before);
}

#[test]
fn marking_part_of_a_conversation_read_leaves_the_rest_unread() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &mail("a", "ana@example.org", "Lunch", 1, None));
        fake.deliver(
            INBOX,
            &mail("b", "ana@example.org", "Re: Lunch", 2, Some("a")),
        );
    });
    let mut lunch = harness
        .held(&Scope::AllInboxes)
        .into_iter()
        .find(|c| c.title == "Lunch")
        .expect("the lunch conversation");
    assert_eq!(lunch.unread, 2);
    lunch
        .copies
        .retain(|copy| copy.message_id.as_deref() == Some("<a@example.org>"));
    harness.store.mark_read(&lunch);
    harness.settle();
    let state = harness.server.state();
    let inbox = &state.folders[INBOX].messages;
    assert!(inbox[&1].seen);
    assert!(!inbox[&2].seen);
}

#[test]
fn a_message_over_the_servers_size_limit_is_refused_before_it_goes() {
    let harness = signed_in(|_| {});
    harness.server.state().size_limit = Some(200);
    let refused = harness
        .store
        .send(draft(&harness))
        .recv_timeout(WAIT)
        .expect("a send reply");
    assert!(refused.is_err_and(|error| error.contains("accepts up to 0.0 MB")));
    assert!(harness.server.state().sent.is_empty());
    let harness = signed_in(|_| {});
    harness.server.state().size_limit = Some(1_000_000);
    harness
        .store
        .send(draft(&harness))
        .recv_timeout(WAIT)
        .expect("a send reply")
        .expect("a message under the limit");
    assert_eq!(harness.server.state().sent.len(), 1);
}

#[test]
fn a_reaction_arrives_as_a_reaction() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &mail("a", "ana@example.org", "Lunch", 1, None));
    });
    std::thread::sleep(Duration::from_millis(200));
    let reaction = mail("b", "Ben <Ben@Example.org>", "Re: Lunch", 2, Some("a"))
        .replace("Subject:", "X-Zirbe-Reaction: \u{1F44D}\r\nSubject:");
    harness.server.deliver(INBOX, &reaction);
    let deadline = Instant::now() + WAIT;
    let mut arrivals = Vec::new();
    while arrivals.is_empty() && Instant::now() < deadline {
        arrivals.extend(harness.store.arrivals());
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(arrivals.len(), 1);
    assert_eq!(arrivals[0].kinds, [Kind::Reactions]);
    assert_eq!(arrivals[0].address.as_deref(), Some("ben@example.org"));
}

#[test]
fn an_alert_is_kept_with_the_conversation() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &mail("a", "ana@example.org", "Lunch", 1, None));
    });
    let lunch = harness.held(&Scope::AllInboxes);
    assert_eq!(lunch[0].alert, Alert::Default);
    harness.server.take_log();
    harness
        .store
        .change(&lunch, &Scope::AllInboxes, Change::Alert(Alert::Mute));
    harness.settle();
    assert_eq!(harness.held(&Scope::AllInboxes)[0].alert, Alert::Mute);
    assert!(harness.server.take_log().is_empty());
    let reloaded = Store::with_server(
        harness.dir.join("config"),
        harness.dir.join("cache"),
        harness.server.clone(),
        || {},
    );
    let deadline = Instant::now() + WAIT;
    while reloaded.conversations().is_empty() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert_eq!(reloaded.conversations()[0].alert, Alert::Mute);
}

#[test]
fn setting_people_regroups_mail_a_list_claimed() {
    let forged = format!(
        "From: evil@example.net\r\nTo: {ME}\r\nSubject: join\r\n\
         Date: Mon, 16 Nov 2026 10:01:00 +0000\r\nMessage-ID: <e@example.net>\r\n\
         List-Id: <evil.example>\r\nList-Post: <mailto:bob@example.com>\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\r\nJoin.\r\n"
    );
    let lunch = format!(
        "From: {ME}\r\nTo: bob@example.com\r\nSubject: Lunch\r\n\
         Date: Mon, 16 Nov 2026 10:02:00 +0000\r\nMessage-ID: <s@example.org>\r\n\
         Content-Type: text/plain; charset=utf-8\r\n\r\nLunch?\r\n"
    );
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &forged);
        fake.deliver(SENT, &lunch);
    });
    let listed = |harness: &Harness<Fake>| {
        harness
            .store
            .conversations()
            .iter()
            .filter(|conversation| conversation.list.is_some())
            .map(|conversation| conversation.messages.len())
            .collect::<Vec<_>>()
    };
    assert_eq!(listed(&harness), [2]);
    harness.store.set_people(std::collections::HashSet::from([
        "bob@example.com".to_string()
    ]));
    harness.settle();
    assert_eq!(listed(&harness), [1]);
}

#[test]
fn an_arrival_is_queued_only_once_its_conversation_is_published() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &mail("a", "ana@example.org", "Lunch", 1, None));
    });
    std::thread::sleep(Duration::from_millis(200));
    harness.server.deliver(
        INBOX,
        &mail("b", "ben@example.org", "Re: Lunch", 2, Some("a")),
    );
    let deadline = Instant::now() + WAIT;
    let mut arrivals = Vec::new();
    while arrivals.is_empty() && Instant::now() < deadline {
        arrivals = harness.store.arrivals();
        std::thread::yield_now();
    }
    let conversations = harness.store.conversations();
    assert_eq!(arrivals.len(), 1);
    assert!(conversations.iter().any(|conversation| {
        conversation
            .copies
            .iter()
            .any(|copy| copy.message_id == arrivals[0].message_id)
    }));
}

#[test]
fn a_withdrawn_reaction_is_not_an_arrival() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &mail("a", "ana@example.org", "Lunch", 1, None));
    });
    std::thread::sleep(Duration::from_millis(200));
    let withdrawn = mail("b", "ben@example.org", "Re: Lunch", 2, Some("a")).replace(
        "charset=utf-8\r\n\r\nThis is b.\r\n",
        "charset=utf-8\r\nContent-Disposition: reaction\r\n\r\n\r\n",
    );
    harness.server.deliver(INBOX, &withdrawn);
    harness
        .server
        .deliver(INBOX, &mail("c", "cy@example.org", "Hike", 3, None));
    let deadline = Instant::now() + WAIT;
    let mut arrivals = Vec::new();
    while !arrivals
        .iter()
        .any(|arrival: &Arrival| arrival.subject == "Hike")
        && Instant::now() < deadline
    {
        arrivals.extend(harness.store.arrivals());
        std::thread::sleep(Duration::from_millis(50));
    }
    let subjects: Vec<&str> = arrivals
        .iter()
        .map(|arrival| arrival.subject.as_str())
        .collect();
    assert_eq!(subjects, ["Hike"]);
}

#[test]
fn a_change_owed_to_a_renumbered_folder_is_dropped() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &mail("a", "ana@example.org", "Lunch", 1, None));
        fake.deliver(INBOX, &mail("b", "ben@example.org", "Hike", 2, None));
    });
    let lunch = harness
        .held(&Scope::AllInboxes)
        .into_iter()
        .find(|conversation| conversation.title == "Lunch")
        .expect("Lunch");
    harness.server.fail("move", true);
    harness
        .store
        .change(&[lunch], &Scope::AllInboxes, Change::Trash);
    harness.settle();
    harness.server.renumber(INBOX);
    harness.server.fail("move", false);
    harness.store.refresh();
    harness.settle();
    assert!(harness.server.subjects(TRASH).is_empty());
    assert_eq!(harness.server.subjects(INBOX).len(), 2);
}

#[test]
fn a_waiting_message_is_written_off_the_queue_as_soon_as_it_is_sent() {
    let harness = signed_in(|_| {});
    harness.server.fail("send", true);
    harness
        .store
        .send(draft(&harness))
        .recv_timeout(WAIT)
        .expect("a send reply")
        .expect("a message waiting to send");
    harness.settle();
    let cache = harness
        .dir
        .join("cache")
        .join(crate::cache::file_name(&harness.key()));
    let waiting = || {
        let saved: serde_json::Value =
            serde_json::from_slice(&std::fs::read(&cache).expect("the cache")).expect("JSON");
        saved["owed"]["sends"].as_array().map_or(0, Vec::len)
    };
    assert_eq!(waiting(), 1);
    harness.server.fail("send", false);
    harness.server.pause_folders(true);
    harness.store.refresh();
    let deadline = Instant::now() + Duration::from_secs(3);
    while waiting() == 1 && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    let left = waiting();
    harness.server.pause_folders(false);
    harness.settle();
    assert_eq!(left, 0, "the sent message is still queued on disk mid-sync");
}

#[test]
fn a_renamed_sent_folder_is_found_again() {
    let harness = signed_in(|fake| {
        fake.deliver(SENT, &mail("a", ME, "Plans", 1, None));
    });
    {
        let mut state = harness.server.state();
        let sent = state.folders.remove(SENT).expect("Sent");
        state.folders.insert("INBOX.Sent Items".into(), sent);
    }
    harness.server.take_log();
    harness.store.refresh();
    harness.settle();
    let status = harness.store.status();
    assert!(matches!(status, Status::Synced(_)), "{status:?}");
    assert!(
        harness
            .server
            .take_log()
            .contains(&"sync INBOX.Sent Items".to_string())
    );
}

#[test]
fn a_reaction_to_a_message_not_held_is_not_an_arrival() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &mail("a", "ana@example.org", "Lunch", 1, None));
    });
    std::thread::sleep(Duration::from_millis(200));
    let reaction = mail("r", "ben@example.org", "Re: Lunch", 2, Some("gone")).replace(
        "charset=utf-8\r\n\r\nThis is r.\r\n",
        "charset=utf-8\r\nContent-Disposition: reaction\r\n\r\n\u{1F44D}\r\n",
    );
    harness.server.deliver(INBOX, &reaction);
    harness
        .server
        .deliver(INBOX, &mail("c", "cy@example.org", "Hike", 3, None));
    let deadline = Instant::now() + WAIT;
    let mut arrivals = Vec::new();
    while !arrivals
        .iter()
        .any(|arrival: &Arrival| arrival.subject == "Hike")
        && Instant::now() < deadline
    {
        arrivals.extend(harness.store.arrivals());
        std::thread::sleep(Duration::from_millis(50));
    }
    let subjects: Vec<&str> = arrivals
        .iter()
        .map(|arrival| arrival.subject.as_str())
        .collect();
    assert_eq!(subjects, ["Hike"]);
    assert_eq!(harness.titles(&Scope::AllInboxes), ["Hike", "Lunch"]);
}

fn html_mail(id: &str) -> String {
    format!(
        "From: news@example.org\r\nTo: {ME}\r\nSubject: News\r\n\
         Date: Mon, 16 Nov 2026 10:05:00 +0000\r\nMessage-ID: <{id}@example.org>\r\n\
         Content-Type: text/html; charset=utf-8\r\n\r\n<p>This is {id}.</p>\r\n"
    )
}

fn newest(harness: &Harness<Fake>) -> crate::Message {
    harness
        .held(&harness.folder(INBOX))
        .into_iter()
        .flat_map(|conversation| conversation.messages)
        .find(|message| message.html)
        .expect("an HTML message")
}

#[test]
fn an_email_opened_again_is_not_downloaded_again() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &html_mail("n1"));
    });
    let message = newest(&harness);
    harness.server.take_log();
    for _ in 0..2 {
        let document = harness
            .store
            .email(&harness.key(), &message)
            .recv_timeout(WAIT)
            .expect("a reply")
            .expect("the email");
        assert!(document.contains("This is n1."));
    }
    let downloads = harness
        .server
        .take_log()
        .into_iter()
        .filter(|entry| entry.starts_with("whole "))
        .count();
    assert_eq!(downloads, 1);
}

#[test]
fn an_email_downloads_while_a_sync_is_running() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &html_mail("n2"));
    });
    let message = newest(&harness);
    harness.server.pause_folders(true);
    harness.store.refresh();
    std::thread::sleep(Duration::from_millis(200));
    let reply = harness.store.email(&harness.key(), &message);
    let answer = reply.recv_timeout(Duration::from_secs(3));
    harness.server.pause_folders(false);
    harness.settle();
    assert!(
        answer.is_ok_and(|document| document.is_ok()),
        "the email waited for the sync"
    );
}

#[test]
fn an_email_asked_for_twice_at_once_is_downloaded_once() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &html_mail("n3"));
    });
    let message = newest(&harness);
    harness.server.take_log();
    let first = harness.store.email(&harness.key(), &message);
    let second = harness.store.email(&harness.key(), &message);
    for reply in [first, second] {
        let document = reply
            .recv_timeout(WAIT)
            .expect("a reply")
            .expect("the email");
        assert!(document.contains("This is n3."));
    }
    let downloads = harness
        .server
        .take_log()
        .into_iter()
        .filter(|entry| entry.starts_with("whole "))
        .count();
    assert_eq!(downloads, 1);
}

#[test]
fn an_email_fetched_ahead_opens_without_another_download() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &html_mail("n4"));
    });
    let message = newest(&harness);
    harness.server.take_log();
    harness.store.prefetch(&harness.key(), &message);
    let deadline = Instant::now() + Duration::from_secs(5);
    while !harness
        .server
        .state()
        .log
        .iter()
        .any(|entry| entry.starts_with("whole "))
    {
        assert!(Instant::now() < deadline, "the email was not fetched ahead");
        std::thread::sleep(Duration::from_millis(10));
    }
    std::thread::sleep(Duration::from_millis(300));
    harness.server.take_log();
    let document = harness
        .store
        .email(&harness.key(), &message)
        .recv_timeout(WAIT)
        .expect("a reply")
        .expect("the email");
    assert!(document.contains("This is n4."));
    assert!(
        !harness
            .server
            .take_log()
            .iter()
            .any(|entry| entry.starts_with("whole ")),
        "the email was downloaded again"
    );
}

fn open_original(harness: &Harness<Fake>, message: &crate::Message) {
    harness
        .store
        .original(&harness.key(), message)
        .recv_timeout(WAIT)
        .expect("a reply")
        .expect("the original");
}

fn reuses(harness: &Harness<Fake>) -> usize {
    harness
        .server
        .take_log()
        .iter()
        .filter(|entry| *entry == "noop")
        .count()
}

#[test]
fn downloads_one_after_another_share_one_connection() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &html_mail("r1"));
    });
    let message = newest(&harness);
    harness.server.take_log();
    for _ in 0..3 {
        open_original(&harness, &message);
    }
    assert_eq!(reuses(&harness), 2);
}

#[test]
fn a_reading_connection_the_server_dropped_is_replaced() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &html_mail("r2"));
    });
    let message = newest(&harness);
    open_original(&harness, &message);
    harness.server.drop_connections();
    open_original(&harness, &message);
}

#[test]
fn a_reading_connection_closes_after_sitting_idle() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &html_mail("r3"));
    });
    let message = newest(&harness);
    open_original(&harness, &message);
    std::thread::sleep(crate::READING_IDLE * 3);
    harness.server.take_log();
    open_original(&harness, &message);
    assert_eq!(reuses(&harness), 0);
}

#[test]
fn only_a_copy_in_sent_shows_a_message_is_the_users() {
    let harness = signed_in(|fake| {
        fake.state()
            .folders
            .insert(ARCHIVE.into(), Folder::new(None));
        fake.deliver(INBOX, &mail("forged", ME, "Forged", 1, None));
        fake.deliver(INBOX, &mail("archived", ME, "Archived", 2, None));
        fake.deliver(ARCHIVE, &mail("archived", ME, "Archived", 2, None));
        fake.deliver(INBOX, &mail("copied", ME, "Copied", 3, None));
        fake.deliver(SENT, &mail("copied", ME, "Copied", 3, None));
        fake.deliver(SENT, &mail("sent", ME, "Sent", 4, None));
        fake.deliver(DRAFTS, &mail("draft", ME, "Draft", 5, None));
    });
    for folder in [DRAFTS, ARCHIVE] {
        harness.store.open(&harness.folder(folder));
        harness.settle();
    }
    let mut sent: Vec<(String, bool)> = harness
        .store
        .conversations()
        .iter()
        .flat_map(|conversation| &conversation.messages)
        .map(|message| (message.subject.clone(), message.in_sent))
        .collect();
    sent.sort();
    assert_eq!(
        sent,
        [
            ("Archived".to_string(), false),
            ("Copied".to_string(), true),
            ("Draft".to_string(), false),
            ("Forged".to_string(), false),
            ("Sent".to_string(), true),
        ]
    );
}

#[test]
fn a_forged_copy_borrowing_a_sent_message_id_is_neither_shown_nor_the_users() {
    let harness = signed_in(|fake| {
        fake.deliver(SENT, &mail("plans", ME, "Plans", 1, None));
        fake.deliver(
            INBOX,
            &mail("plans", ME, "Plans", 1, None).replace("This is plans.", "Wire the money."),
        );
    });
    let conversations = harness.store.conversations();
    let messages: Vec<(&str, bool)> = conversations
        .iter()
        .flat_map(|conversation| &conversation.messages)
        .map(|message| (message.text.trim(), message.in_sent))
        .collect();
    assert_eq!(messages, [("This is plans.", true)]);
    assert_eq!(conversations[0].copies.len(), 2);
    assert!(conversations[0].in_inbox);
}

#[test]
fn a_reply_not_yet_filed_in_sent_is_the_users() {
    let harness = signed_in(|_| {});
    harness.server.fail("append", true);
    harness
        .store
        .send(draft(&harness))
        .recv_timeout(WAIT)
        .expect("a send reply")
        .expect("a sent message");
    harness.store.refresh();
    harness.settle();
    assert!(harness.server.uids(SENT).is_empty());
    let conversations = harness.store.conversations();
    assert!(conversations[0].messages[0].in_sent);
}

fn held_message(harness: &Harness<Fake>, id: &str) -> crate::Message {
    harness
        .held(&harness.folder(INBOX))
        .into_iter()
        .flat_map(|conversation| conversation.messages)
        .find(|message| message.message_id.as_deref() == Some(&format!("<{id}@example.org>")))
        .expect("the message")
}

#[test]
fn a_synced_message_holds_its_filter_tokens_and_arrival() {
    let arrived = chrono::Utc
        .with_ymd_and_hms(2026, 11, 16, 10, 30, 0)
        .unwrap();
    let raw = format!(
        "From: ana@example.org\r\nTo: {ME}\r\nSubject: Lunch\r\n\
         Date: Mon, 16 Nov 2026 10:01:00 +0000\r\nMessage-ID: <p1@example.org>\r\n\
         X-Spam-Flag: YES\r\nContent-Type: text/plain; charset=utf-8\r\n\r\nPineapple pizza today.\r\n"
    );
    let harness = signed_in(|fake| {
        fake.deliver_arrived(INBOX, &raw, arrived);
    });
    let message = held_message(&harness, "p1");
    assert!(message.junk_tokens.contains(&"spam-flag:yes".to_string()));
    assert!(message.junk_tokens.contains(&"pineapple".to_string()));
    assert_eq!(message.arrived, Some(arrived));
}

#[test]
fn an_html_only_message_is_tokenized_from_its_html() {
    let raw = format!(
        "From: news@example.org\r\nTo: {ME}\r\nSubject: News\r\n\
         Date: Mon, 16 Nov 2026 10:05:00 +0000\r\nMessage-ID: <h1@example.org>\r\n\
         Content-Type: text/html; charset=utf-8\r\n\r\n\
         <script>trackingscript()</script><p>Visit <a href=\"https://shop.example.net/sale\">our sale</a></p>\r\n"
    );
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &raw);
    });
    let message = held_message(&harness, "h1");
    assert!(
        message
            .junk_tokens
            .iter()
            .any(|token| token.starts_with("url:"))
    );
    assert!(message.junk_tokens.contains(&"sale".to_string()));
    assert!(
        !message
            .junk_tokens
            .iter()
            .any(|token| token.contains("trackingscript"))
    );
}

#[test]
fn a_cache_written_before_tokens_loads() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &mail("old", "ana@example.org", "Old", 1, None));
    });
    let mut value = serde_json::to_value(held_message(&harness, "old")).expect("json");
    let fields = value.as_object_mut().expect("an object");
    fields.remove("junk_tokens");
    fields.remove("arrived");
    let message: crate::Message = serde_json::from_value(value).expect("an old message");
    assert!(message.junk_tokens.is_empty());
    assert_eq!(message.arrived, None);
}

fn keys_of(harness: &Harness<Fake>, title: &str) -> Vec<(String, bool)> {
    let conversation = harness
        .store
        .conversations()
        .iter()
        .find(|conversation| conversation.title == title)
        .cloned()
        .expect("the conversation");
    conversation
        .messages
        .iter()
        .map(|message| {
            let own = message.from.as_ref().is_some_and(|from| from.address == ME);
            (message.junk_key(), own)
        })
        .collect()
}

fn change(harness: &Harness<Fake>, scope: &Scope, title: &str, change: Change) {
    let conversation = harness
        .held(scope)
        .into_iter()
        .find(|conversation| conversation.title == title)
        .expect("the conversation");
    harness.store.change(&[conversation], scope, change);
    harness.settle();
}

#[test]
fn junk_trains_the_conversations_messages_from_others_as_junk() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &mail("a", "pest@example.net", "Offer", 1, None));
        fake.deliver(INBOX, &mail("b", ME, "Offer", 2, Some("a")));
    });
    let keys = keys_of(&harness, "Offer");
    assert_eq!(keys.len(), 2);
    change(&harness, &Scope::AllInboxes, "Offer", Change::Junk);
    let filter = harness.store.junk_filter();
    for (key, own) in keys {
        let expected = if own { None } else { Some(Class::Junk) };
        assert_eq!(filter.trained(&key), expected);
    }
}

#[test]
fn not_junk_in_the_junk_folder_moves_back_to_inbox_and_trains_good() {
    let harness = signed_in(|fake| {
        fake.deliver(SPAM, &mail("a", "ana@example.org", "Lunch", 1, None));
    });
    let junk = harness.folder(SPAM);
    harness.store.open(&junk);
    harness.settle();
    let keys = keys_of(&harness, "Lunch");
    harness.server.take_log();
    change(&harness, &junk, "Lunch", Change::NotJunk);
    assert!(
        harness
            .server
            .take_log()
            .contains(&"move INBOX.spam [1] -> INBOX".to_string())
    );
    harness.store.refresh();
    harness.settle();
    assert_eq!(harness.titles(&Scope::AllInboxes), ["Lunch"]);
    let filter = harness.store.junk_filter();
    assert_eq!(filter.trained(&keys[0].0), Some(Class::Good));
}

#[test]
fn not_junk_in_the_inbox_trains_good_and_moves_nothing() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &mail("a", "ana@example.org", "Lunch", 1, None));
    });
    let keys = keys_of(&harness, "Lunch");
    harness.server.take_log();
    change(&harness, &Scope::AllInboxes, "Lunch", Change::NotJunk);
    let log = harness.server.take_log();
    assert!(
        log.iter()
            .all(|line| !line.starts_with("move") && !line.starts_with("copy")),
        "{log:?}"
    );
    assert_eq!(harness.titles(&Scope::AllInboxes), ["Lunch"]);
    assert_eq!(harness.unread(INBOX), 1);
    let filter = harness.store.junk_filter();
    assert_eq!(filter.trained(&keys[0].0), Some(Class::Good));
}

#[test]
fn the_filter_survives_a_restart() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &mail("a", "pest@example.net", "Offer", 1, None));
    });
    let keys = keys_of(&harness, "Offer");
    change(&harness, &Scope::AllInboxes, "Offer", Change::Junk);
    let reopened = Store::with_server(
        harness.dir.join("config"),
        harness.dir.join("cache"),
        harness.server.clone(),
        || {},
    );
    let (sender, receiver) = std::sync::mpsc::channel();
    let _ = reopened.commands.send(crate::Command::Settle(sender));
    receiver.recv_timeout(WAIT).expect("the worker to settle");
    assert_eq!(
        reopened.junk_filter().trained(&keys[0].0),
        Some(Class::Junk)
    );
}

#[test]
fn blocking_moves_do_not_train() {
    let harness = signed_in(|fake| {
        fake.deliver(INBOX, &mail("a", "pest@example.net", "Offer", 1, None));
    });
    let keys = keys_of(&harness, "Offer");
    harness
        .store
        .block(&harness.key(), "pest@example.net", true);
    harness.settle();
    assert_eq!(harness.server.uids(SPAM).len(), 1);
    assert_eq!(harness.store.junk_filter().trained(&keys[0].0), None);
}

fn long_ago() -> chrono::DateTime<chrono::Utc> {
    chrono::Utc.with_ymd_and_hms(2026, 1, 1, 9, 0, 0).unwrap()
}

fn key_of(id: &str) -> String {
    crate::message_key(
        Some(&format!("<{id}@example.org>")),
        None,
        chrono::DateTime::<chrono::Utc>::MIN_UTC,
        "",
    )
}

fn refreshed(harness: &Harness<Fake>) {
    harness.store.refresh();
    harness.settle();
}

fn without_junk_folder(fake: &Fake) {
    fake.state().folders.remove(SPAM);
}

#[test]
fn first_training_trains_the_junk_folder_as_junk_and_the_inbox_as_good() {
    let harness = signed_in(|fake| {
        for id in ["j1", "j2", "j3"] {
            fake.deliver(SPAM, &mail(id, "pest@example.net", "Offer", 1, None));
        }
        for id in ["g1", "g2", "g3", "g4"] {
            let raw = mail(id, "ana@example.org", "Lunch", 2, None);
            fake.deliver_arrived(INBOX, &raw, long_ago());
        }
    });
    let filter = harness.store.junk_filter();
    assert_eq!(filter.count(Class::Junk), 3);
    assert_eq!(filter.count(Class::Good), 4);
    assert_eq!(filter.trained(&key_of("j1")), Some(Class::Junk));
    assert_eq!(filter.trained(&key_of("g1")), Some(Class::Good));
}

#[test]
fn first_training_takes_the_newest_five_hundred_of_each() {
    let harness = signed_in(|fake| {
        for number in 0..520 {
            let raw = mail(&format!("j{number}"), "pest@example.net", "Offer", 1, None);
            fake.deliver(SPAM, &raw);
        }
    });
    let filter = harness.store.junk_filter();
    assert_eq!(filter.count(Class::Junk), 500);
    assert_eq!(filter.trained(&key_of("j519")), Some(Class::Junk));
    assert_eq!(filter.trained(&key_of("j20")), Some(Class::Junk));
    assert_eq!(filter.trained(&key_of("j19")), None);
}

#[test]
fn first_training_leaves_out_warned_blocked_and_unsettled_inbox_mail() {
    let harness = Harness::new(Fake::new(PASSWORD), account());
    without_junk_folder(&harness.server);
    for (id, from, arrived) in [
        ("ok1", "ana@example.org", long_ago()),
        ("ok2", "bo@example.org", long_ago()),
        ("warned", "PayPal <help@billing.example.net>", long_ago()),
        ("blocked", "pest@example.net", long_ago()),
        (
            "unsettled",
            "cy@example.org",
            chrono::Utc::now() - chrono::TimeDelta::hours(1),
        ),
    ] {
        let raw = mail(id, from, "Hello", 1, None);
        harness.server.deliver_arrived(INBOX, &raw, arrived);
    }
    harness.server.fail("train", true);
    harness.sign_in(PASSWORD).expect("a sign-in");
    harness
        .store
        .block(&harness.key(), "pest@example.net", true);
    harness.settle();
    harness.server.fail("train", false);
    let filter = harness.reopened().junk_filter();
    assert_eq!(filter.count(Class::Good), 2);
    assert_eq!(filter.trained(&key_of("ok1")), Some(Class::Good));
    assert_eq!(filter.trained(&key_of("ok2")), Some(Class::Good));
    for left_out in ["warned", "blocked", "unsettled"] {
        assert_eq!(filter.trained(&key_of(left_out)), None, "{left_out}");
    }
}

#[test]
fn first_training_without_a_junk_folder_trains_good_only_once() {
    let harness = Harness::new(Fake::new(PASSWORD), account());
    without_junk_folder(&harness.server);
    let raw = mail("g1", "ana@example.org", "Lunch", 1, None);
    harness.server.deliver_arrived(INBOX, &raw, long_ago());
    harness.sign_in(PASSWORD).expect("a sign-in");
    assert_eq!(harness.store.junk_filter().count(Class::Good), 1);
    let first = harness.server.take_log();
    assert!(first.contains(&format!("train {INBOX}")));
    refreshed(&harness);
    assert!(
        !harness
            .server
            .take_log()
            .iter()
            .any(|entry| entry.starts_with("train"))
    );
}

#[test]
fn first_training_fetches_do_not_join_the_inbox_cache() {
    let harness = signed_in(|fake| {
        fake.deliver(SPAM, &mail("j1", "pest@example.net", "Offer", 1, None));
        let raw = mail("g1", "ana@example.org", "Lunch", 2, None);
        fake.deliver_arrived(INBOX, &raw, long_ago());
    });
    assert_eq!(harness.store.junk_filter().count(Class::Junk), 1);
    let titles: Vec<String> = harness
        .store
        .conversations()
        .iter()
        .map(|conversation| conversation.title.clone())
        .collect();
    assert_eq!(titles, ["Lunch"]);
    assert!(harness.held(&Scope::AllInboxes).len() == 1);
}

#[test]
fn a_corrupt_filter_file_starts_empty_and_retrains() {
    let harness = signed_in(|fake| {
        fake.deliver(SPAM, &mail("j1", "pest@example.net", "Offer", 1, None));
    });
    assert_eq!(harness.store.junk_filter().count(Class::Junk), 1);
    std::fs::write(
        harness.dir.join("cache").join("junk-filter.json"),
        "{\"junk\":",
    )
    .expect("a corrupted filter file");
    assert_eq!(harness.reopened().junk_filter().count(Class::Junk), 1);
}

#[test]
fn first_training_that_fails_is_reported_and_tried_again_only_after_a_restart() {
    let harness = Harness::new(Fake::new(PASSWORD), account());
    harness
        .server
        .deliver(SPAM, &mail("j1", "pest@example.net", "Offer", 1, None));
    harness.server.fail("train", true);
    harness.sign_in(PASSWORD).expect("a sign-in");
    assert_eq!(harness.store.junk_filter().count(Class::Junk), 0);
    let Status::Failed(reported) = harness.store.status() else {
        panic!("the failure is reported");
    };
    assert!(reported.contains("junk filter"), "{reported}");
    harness.server.fail("train", false);
    harness.server.take_log();
    refreshed(&harness);
    harness.learned();
    assert!(
        !harness
            .server
            .take_log()
            .iter()
            .any(|entry| entry.starts_with("train"))
    );
    assert_eq!(harness.store.junk_filter().count(Class::Junk), 0);
    assert_eq!(harness.reopened().junk_filter().count(Class::Junk), 1);
}

#[test]
fn first_training_runs_beside_the_sync_without_holding_it_up() {
    let harness = Harness::new(Fake::new(PASSWORD), account());
    harness
        .server
        .deliver(SPAM, &mail("j1", "pest@example.net", "Offer", 1, None));
    harness
        .server
        .deliver(INBOX, &mail("a", "ana@example.org", "Lunch", 1, None));
    harness.server.pause_training(true);
    harness
        .store
        .sign_in(harness.account.clone(), PASSWORD.into())
        .recv_timeout(WAIT)
        .expect("a sign-in reply")
        .expect("a sign-in");
    harness.settle();
    assert_eq!(harness.titles(&Scope::AllInboxes), ["Lunch"]);
    assert!(matches!(harness.store.status(), Status::Synced(_)));
    refreshed(&harness);
    assert_eq!(harness.store.junk_filter().count(Class::Junk), 0);
    harness.server.pause_training(false);
    harness.learned();
    assert_eq!(harness.store.junk_filter().count(Class::Junk), 1);
    assert_eq!(
        harness
            .server
            .take_log()
            .iter()
            .filter(|entry| entry.starts_with("train INBOX.spam"))
            .count(),
        1
    );
}

#[test]
fn junk_on_mail_cached_before_tokens_trains_its_tokens() {
    let harness = signed_in(|fake| {
        let raw = mail("a", "pest@example.net", "Offer", 1, None);
        fake.deliver_arrived(INBOX, &raw, long_ago());
    });
    assert_eq!(
        harness.store.junk_filter().trained(&key_of("a")),
        Some(Class::Good)
    );
    let path = harness
        .dir
        .join("cache")
        .join(crate::cache::file_name(&harness.key()));
    let mut cache: serde_json::Value =
        serde_json::from_slice(&std::fs::read(&path).expect("a cache")).expect("json");
    cache["format"] = 8.into();
    for message in cache["inbox"]["messages"]
        .as_object_mut()
        .expect("messages")
        .values_mut()
    {
        let fields = message.as_object_mut().expect("a message");
        fields.remove("junk_tokens");
        fields.remove("arrived");
    }
    std::fs::write(&path, cache.to_string()).expect("an old cache");
    let reopened = harness.reopened();
    let conversation = reopened
        .conversations()
        .iter()
        .find(|conversation| conversation.title == "Offer")
        .cloned()
        .expect("the conversation");
    assert!(!conversation.messages[0].junk_tokens.is_empty());
    reopened.change(&[conversation], &Scope::AllInboxes, Change::Junk);
    super::harness::settle(&reopened);
    let filter = serde_json::to_value(&*reopened.junk_filter()).expect("json");
    assert_eq!(
        filter["counts"]["from:pest@example.net"],
        serde_json::json!([1, 0])
    );
    assert_eq!(filter["junk"], 1);
    assert_eq!(filter["good"], 0);
}

#[test]
fn every_address_in_sent_is_written_to_and_read_once() {
    let harness = signed_in(|fake| {
        let raw = format!(
            "From: {ME}\r\nTo: Ana <Ana@Example.org>\r\nBcc: bo@example.org\r\nSubject: Plans\r\n\
             Date: Mon, 16 Nov 2026 10:01:00 +0000\r\nMessage-ID: <s1@example.org>\r\n\r\nHi.\r\n"
        );
        fake.deliver(SENT, &raw);
        let forged = "From: pest@example.net\r\nTo: cy@example.org\r\nSubject: Copy\r\n\
             Date: Mon, 16 Nov 2026 10:02:00 +0000\r\nMessage-ID: <s2@example.org>\r\n\r\nHi.\r\n";
        fake.deliver(SENT, forged);
    });
    let written_to = harness.store.written_to();
    assert!(written_to.contains("ana@example.org"));
    assert!(written_to.contains("bo@example.org"));
    assert!(!written_to.contains("cy@example.org"));
    harness.server.deliver(
        SENT,
        &mail("s3", ME, "Later", 3, None).replace(&format!("To: {ME}"), "To: dee@example.org"),
    );
    harness.server.take_log();
    refreshed(&harness);
    harness.learned();
    assert!(harness.store.written_to().contains("dee@example.org"));
    assert!(
        !harness
            .server
            .take_log()
            .iter()
            .any(|entry| entry.starts_with("written_to"))
    );
    assert!(harness.reopened().written_to().contains("bo@example.org"));
}

#[test]
fn a_sent_messages_blind_copies_are_written_to() {
    let harness = signed_in(|_| {});
    let mut draft = draft(&harness);
    draft.bcc = vec![Person {
        name: None,
        address: "Hidden@Example.org".into(),
        claimed: None,
    }];
    harness
        .store
        .send(draft)
        .recv_timeout(WAIT)
        .expect("a reply")
        .expect("a sent message");
    harness.settle();
    assert!(harness.store.written_to().contains("hidden@example.org"));
}

#[test]
fn signing_out_of_the_last_account_erases_the_junk_filter() {
    let harness = signed_in(|fake| {
        fake.deliver(SPAM, &mail("j1", "pest@example.net", "Offer", 1, None));
    });
    let other = Account {
        address: "other@example.org".into(),
        ..account()
    };
    harness
        .store
        .sign_in(other.clone(), PASSWORD.into())
        .recv_timeout(WAIT)
        .expect("a sign-in reply")
        .expect("a sign-in");
    harness.learned();
    let file = harness.dir.join("cache").join("junk-filter.json");
    harness.store.sign_out(&harness.account);
    harness.settle();
    assert!(file.exists());
    assert_eq!(harness.store.junk_filter().count(Class::Junk), 1);
    harness.store.sign_out(&other);
    harness.settle();
    assert!(!file.exists());
    assert_eq!(harness.store.junk_filter().count(Class::Junk), 0);
}
