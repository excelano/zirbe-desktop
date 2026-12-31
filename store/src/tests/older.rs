// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::path::PathBuf;

use super::fake::{Fake, Folder, SENT, SPAM};
use super::harness::{Harness, WAIT};
use super::worker::{ME, PASSWORD, mail, signed_in};
use crate::{Change, Conversation, INBOX, MailSource, Recall, Scope, archive, cache};

const CLIENTS: &str = "INBOX.Clients";

fn small_window(seed: impl FnOnce(&Fake)) -> Harness<Fake> {
    let harness = signed_in(|fake| {
        fake.state().window = Some(2);
        seed(fake);
    });
    kept(&harness);
    harness
}

fn kept(harness: &Harness<Fake>) {
    harness.store.refresh();
    harness.settle();
    harness.learned();
    harness.settle();
}

fn six(fake: &Fake) {
    for (index, subject) in ["Café", "Hike", "Lunch", "Boat", "Train", "Snow"]
        .iter()
        .enumerate()
    {
        fake.deliver(
            INBOX,
            &mail(
                &format!("m{index}"),
                "ana@example.org",
                subject,
                index as u32,
                None,
            ),
        );
    }
}

fn recall(harness: &Harness<Fake>, scope: &Scope, wanted: Recall) -> usize {
    harness
        .store
        .recall(scope, wanted)
        .recv_timeout(WAIT)
        .expect("a reply")
        .expect("a recall")
}

fn matching(text: &str) -> Recall {
    Recall::Matching(text.into())
}

fn named(harness: &Harness<Fake>, title: &str) -> Conversation {
    harness
        .held(&Scope::AllInboxes)
        .into_iter()
        .find(|found| found.title == title)
        .expect("the conversation")
}

fn database(harness: &Harness<Fake>) -> PathBuf {
    archive::path_of(&json(harness))
}

fn json(harness: &Harness<Fake>) -> PathBuf {
    harness
        .dir
        .join("cache")
        .join(cache::file_name(&harness.key()))
}

#[test]
fn older_mail_is_kept_and_joins_the_list_when_asked_for() {
    let harness = small_window(six);
    assert_eq!(harness.titles(&Scope::AllInboxes), ["Snow", "Train"]);
    assert!(harness.store.has_older(&Scope::AllInboxes));
    assert_eq!(recall(&harness, &Scope::AllInboxes, Recall::Older), 4);
    assert_eq!(harness.titles(&Scope::AllInboxes).len(), 6);
    assert!(!harness.store.has_older(&Scope::AllInboxes));
    kept(&harness);
    assert_eq!(harness.titles(&Scope::AllInboxes).len(), 6);
    let saved = std::fs::read_to_string(json(&harness)).expect("the saved data");
    assert!(saved.contains("Snow"));
    assert!(!saved.contains("Lunch"));
}

#[test]
fn searching_finds_older_mail_by_the_start_of_its_words_without_the_server() {
    let harness = small_window(six);
    harness.server.fail("connect", true);
    harness.server.take_log();
    assert_eq!(recall(&harness, &Scope::AllInboxes, matching("CAF")), 1);
    assert_eq!(
        harness.titles(&Scope::AllInboxes),
        ["Snow", "Train", "Café"]
    );
    assert_eq!(recall(&harness, &Scope::AllInboxes, matching("afe")), 0);
    assert_eq!(
        recall(&harness, &Scope::AllInboxes, matching("\"* NOT(")),
        0
    );
    assert!(harness.server.take_log().is_empty());
}

#[test]
fn a_new_reply_brings_back_the_whole_conversation() {
    let harness = small_window(|fake| {
        fake.deliver(INBOX, &mail("a", "ana@example.org", "Plans", 1, None));
        let answer = mail("b", ME, "Re: Plans", 2, Some("a"));
        fake.deliver(
            SENT,
            &answer.replace(&format!("To: {ME}"), "To: ana@example.org"),
        );
        for id in ["x", "y", "z"] {
            fake.deliver(SENT, &mail(id, ME, id, 3, None));
            fake.deliver(
                INBOX,
                &mail(&format!("{id}2"), "ben@example.org", id, 3, None),
            );
        }
    });
    assert!(!harness.titles(&Scope::AllInboxes).contains(&"Plans".into()));
    harness.server.deliver(
        INBOX,
        &mail("c", "ana@example.org", "Re: Plans", 9, Some("b")),
    );
    kept(&harness);
    assert_eq!(named(&harness, "Plans").messages.len(), 3);
}

#[test]
fn a_deleted_older_message_does_not_come_back() {
    let harness = small_window(six);
    recall(&harness, &Scope::AllInboxes, matching("hike"));
    let hike = named(&harness, "Hike");
    harness.server.fail("connect", true);
    harness
        .store
        .change(&[hike], &Scope::AllInboxes, Change::Trash);
    harness.settle();
    assert_eq!(recall(&harness, &Scope::AllInboxes, matching("hike")), 0);
    recall(&harness, &Scope::AllInboxes, Recall::Older);
    assert!(!harness.titles(&Scope::AllInboxes).contains(&"Hike".into()));
    harness.server.fail("connect", false);
    kept(&harness);
    kept(&harness);
    assert!(!harness.server.subjects(INBOX).contains(&"Hike".into()));
    assert!(!harness.titles(&Scope::AllInboxes).contains(&"Hike".into()));
}

#[test]
fn older_mail_follows_what_other_programs_do_to_it() {
    let harness = small_window(six);
    recall(&harness, &Scope::AllInboxes, Recall::Older);
    assert_eq!(named(&harness, "Hike").unread, 1);
    {
        let mut state = harness.server.state();
        let inbox = state.folders.get_mut(INBOX).expect("the inbox");
        inbox.messages.get_mut(&2).expect("the hike").seen = true;
        inbox.messages.remove(&3);
    }
    kept(&harness);
    assert_eq!(named(&harness, "Hike").unread, 0);
    assert!(!harness.titles(&Scope::AllInboxes).contains(&"Lunch".into()));
}

#[test]
fn reading_an_older_message_here_is_kept_through_a_restart() {
    let harness = small_window(six);
    recall(&harness, &Scope::AllInboxes, matching("hike"));
    harness.store.mark_read(&named(&harness, "Hike"));
    harness.settle();
    harness.learned();
    let reopened = harness.reopened();
    reopened
        .recall(&Scope::AllInboxes, matching("hike"))
        .recv_timeout(WAIT)
        .expect("a reply")
        .expect("a recall");
    let hike = reopened
        .conversations()
        .iter()
        .find(|found| found.title == "Hike")
        .cloned()
        .expect("the hike");
    assert_eq!(hike.unread, 0);
}

#[test]
fn junk_beyond_the_synced_window_is_not_kept() {
    let harness = small_window(|fake| {
        for index in 0..5 {
            fake.deliver(
                SPAM,
                &mail(
                    &format!("s{index}"),
                    "win@example.net",
                    "Prize",
                    index,
                    None,
                ),
            );
        }
    });
    let spam = harness.folder(SPAM);
    harness.store.open(&spam);
    harness.settle();
    kept(&harness);
    assert!(!harness.store.has_older(&spam));
    assert!(
        !harness
            .server
            .take_log()
            .iter()
            .any(|entry| entry.starts_with(&format!("older {SPAM}")))
    );
}

#[test]
fn a_renumbered_folder_is_kept_again_from_the_start() {
    let harness = small_window(six);
    harness.server.renumber(INBOX);
    kept(&harness);
    kept(&harness);
    recall(&harness, &Scope::AllInboxes, Recall::Older);
    let mut titles = harness.titles(&Scope::AllInboxes);
    titles.sort();
    assert_eq!(titles, ["Boat", "Café", "Hike", "Lunch", "Snow", "Train"]);
}

#[test]
fn a_damaged_archive_is_replaced_and_fills_again() {
    let harness = small_window(six);
    let path = database(&harness);
    archive::delete(&path);
    std::fs::write(&path, vec![7; 8192]).expect("a damaged file");
    let reopened = harness.reopened();
    reopened.refresh();
    super::harness::settle(&reopened);
    super::harness::learned(&reopened);
    let count = reopened
        .recall(&Scope::AllInboxes, Recall::Older)
        .recv_timeout(WAIT)
        .expect("a reply")
        .expect("a recall");
    assert_eq!(count, 4);
}

#[test]
fn an_interrupted_download_of_older_mail_goes_on_at_the_next_sync() {
    let harness = signed_in(|fake| {
        fake.state().window = Some(2);
        fake.fail("older", true);
        six(fake);
    });
    kept(&harness);
    assert!(!harness.store.has_older(&Scope::AllInboxes));
    harness.server.fail("older", false);
    kept(&harness);
    assert!(harness.store.has_older(&Scope::AllInboxes));
}

#[test]
fn signing_out_deletes_the_older_mail() {
    let harness = small_window(six);
    let path = database(&harness);
    assert!(path.exists());
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        for entry in std::fs::read_dir(harness.dir.join("cache")).expect("the cache") {
            let entry = entry.expect("a file");
            let mode = entry.metadata().expect("its details").permissions().mode();
            assert_eq!(mode & 0o077, 0, "{:?}", entry.path());
        }
    }
    harness.store.sign_out(&harness.account);
    harness.settle();
    let left: Vec<_> = std::fs::read_dir(harness.dir.join("cache"))
        .expect("the cache")
        .filter_map(|entry| Some(entry.ok()?.file_name()))
        .filter(|name| name.to_string_lossy().contains("mail.db"))
        .collect();
    assert!(left.is_empty(), "{left:?}");
    let again = harness.sign_in(PASSWORD);
    assert!(again.is_ok());
}

#[test]
fn a_recalled_message_that_the_sync_reaches_again_belongs_to_the_folder() {
    let harness = small_window(six);
    recall(&harness, &Scope::AllInboxes, matching("boat"));
    let snow = named(&harness, "Snow");
    harness
        .store
        .change(&[snow], &Scope::AllInboxes, Change::Trash);
    kept(&harness);
    let saved = std::fs::read_to_string(json(&harness)).expect("the saved data");
    assert!(saved.contains("Boat"));
}

#[test]
fn a_folder_cached_before_the_archive_existed_is_kept_without_opening_it() {
    let harness = signed_in(|fake| {
        fake.state().window = Some(2);
        fake.state()
            .folders
            .insert(CLIENTS.into(), Folder::new(None));
        for index in 0..5 {
            fake.deliver(
                CLIENTS,
                &mail(
                    &format!("c{index}"),
                    "ana@example.org",
                    "Offer",
                    index,
                    None,
                ),
            );
        }
    });
    let clients = harness.folder(CLIENTS);
    harness.store.open(&clients);
    harness.settle();
    harness.learned();
    harness.store.open(&Scope::AllInboxes);
    harness.settle();
    archive::delete(&database(&harness));
    let reopened = harness.reopened();
    reopened.refresh();
    super::harness::settle(&reopened);
    super::harness::learned(&reopened);
    super::harness::settle(&reopened);
    assert!(reopened.has_older(&clients));
}

#[test]
fn mail_shows_at_the_first_restart_after_signing_in_without_the_server() {
    let harness = small_window(six);
    harness.server.fail("connect", true);
    let reopened = harness.reopened();
    super::harness::settle(&reopened);
    assert_eq!(reopened.conversations().len(), 2);
    assert!(reopened.has_older(&Scope::AllInboxes));
}
