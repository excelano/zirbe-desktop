// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use chrono::Utc;
use rusqlite::{Connection, ErrorCode, OptionalExtension, Result, Row, Transaction, params};

use crate::cache::{FORMAT, Listing, Mailbox};
use crate::model::Message;
use crate::search::{Query, indexed};

const SCHEMA: &str = "
CREATE TABLE mailbox (
  name TEXT PRIMARY KEY, validity INTEGER NOT NULL, listing TEXT
);
CREATE TABLE message (
  id INTEGER PRIMARY KEY, mailbox TEXT NOT NULL, uid INTEGER NOT NULL, message_id TEXT,
  seen INTEGER NOT NULL, flagged INTEGER NOT NULL, touched INTEGER NOT NULL,
  transcript TEXT, body TEXT NOT NULL, UNIQUE (mailbox, uid)
);
CREATE INDEX message_by_id ON message (message_id);
CREATE TABLE named (
  name TEXT NOT NULL, message INTEGER NOT NULL REFERENCES message (id) ON DELETE CASCADE
);
CREATE INDEX named_by_name ON named (name);
CREATE INDEX named_by_message ON named (message);
CREATE TABLE gone (
  mailbox TEXT NOT NULL, uid INTEGER NOT NULL, at INTEGER NOT NULL, PRIMARY KEY (mailbox, uid)
);
CREATE VIRTUAL TABLE words USING fts5 (
  text, content='', contentless_delete=1, tokenize='unicode61 remove_diacritics 0'
);
CREATE TRIGGER unindexed AFTER DELETE ON message BEGIN
  DELETE FROM words WHERE rowid = old.id;
END;
";
const COLUMNS: &str = "message.body, message.seen, message.flagged";
const GONE_FOR: i64 = 24 * 60 * 60 * 1000;
const RELATED_MOST: usize = 1000;

pub(crate) type Flags = (u32, bool, bool);

/// Older mail than the account's data holds in memory: a row per message and an
/// index of their words. It only repeats what the server holds, so it can be
/// deleted at any time and fills again.
pub(crate) struct Archive {
    db: Connection,
}

pub(crate) fn now() -> i64 {
    Utc::now().timestamp_millis()
}

pub(crate) fn path_of(data: &Path) -> PathBuf {
    data.with_extension("mail.db")
}

pub(crate) fn delete(path: &Path) {
    for ending in ["", "-wal", "-shm"] {
        let mut name = path.as_os_str().to_owned();
        name.push(ending);
        let _ = fs::remove_file(PathBuf::from(name));
    }
}

pub(crate) fn unreadable(error: &rusqlite::Error) -> bool {
    matches!(
        error.sqlite_error_code(),
        Some(ErrorCode::DatabaseCorrupt | ErrorCode::NotADatabase)
    )
}

fn connect(path: &Path) -> Result<Connection> {
    let db = Connection::open(path)?;
    db.pragma_update(None, "journal_mode", "WAL")?;
    db.pragma_update(None, "synchronous", "NORMAL")?;
    db.set_prepared_statement_cache_capacity(32);
    Ok(db)
}

fn message_of(row: &Row<'_>) -> Result<Option<Message>> {
    let body: String = row.get(0)?;
    let Ok(mut message) = serde_json::from_str::<Message>(&body) else {
        return Ok(None);
    };
    message.seen = row.get(1)?;
    message.flagged = row.get(2)?;
    Ok(Some(message))
}

fn insert(transaction: &Transaction<'_>, message: &Message) -> Result<()> {
    let body = serde_json::to_string(message)
        .map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
    transaction
        .prepare_cached("DELETE FROM message WHERE mailbox = ?1 AND uid = ?2")?
        .execute(params![message.mailbox, message.uid])?;
    transaction
        .prepare_cached(
            "INSERT INTO message (mailbox, uid, message_id, seen, flagged, touched, transcript, body)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)",
        )?
        .execute(params![
            message.mailbox,
            message.uid,
            message.message_id,
            message.seen,
            message.flagged,
            now(),
            message.transcript,
            body
        ])?;
    let id = transaction.last_insert_rowid();
    let names: BTreeSet<&String> = message
        .in_reply_to
        .iter()
        .chain(&message.references)
        .collect();
    for name in names {
        transaction
            .prepare_cached("INSERT INTO named (name, message) VALUES (?1, ?2)")?
            .execute(params![name, id])?;
    }
    transaction
        .prepare_cached("INSERT INTO words (rowid, text) VALUES (?1, ?2)")?
        .execute(params![id, indexed(message)])?;
    Ok(())
}

impl Archive {
    pub(crate) fn open(path: &Path) -> Result<Archive, String> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir).map_err(|error| error.to_string())?;
        }
        let version =
            || connect(path)?.query_row("PRAGMA user_version", [], |row| row.get::<_, u32>(0));
        match version() {
            Ok(FORMAT) => {}
            Ok(_) => delete(path),
            Err(error) if unreadable(&error) => delete(path),
            Err(error) => return Err(error.to_string()),
        }
        let mut options = fs::OpenOptions::new();
        options.write(true).create(true).truncate(false);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        options.open(path).map_err(|error| error.to_string())?;
        let mut archive = Archive {
            db: connect(path).map_err(|error| error.to_string())?,
        };
        archive.prepare().map_err(|error| error.to_string())?;
        Ok(archive)
    }

    fn prepare(&mut self) -> Result<()> {
        let version: u32 = self
            .db
            .query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if version == FORMAT {
            return Ok(());
        }
        let transaction = self.db.transaction()?;
        transaction.execute_batch(SCHEMA)?;
        transaction.pragma_update(None, "user_version", FORMAT)?;
        transaction.commit()
    }

    pub(crate) fn validity(&self, mailbox: &str) -> Result<Option<u32>> {
        self.db
            .query_row(
                "SELECT validity FROM mailbox WHERE name = ?1",
                [mailbox],
                |row| row.get(0),
            )
            .optional()
    }

    /// Follows a mailbox that was just synced. A shallow one keeps no message
    /// the mailbox itself does not hold.
    pub(crate) fn mirror(&mut self, mailbox: &Mailbox, deep: bool) -> Result<()> {
        if mailbox.uid_validity == 0 {
            return Ok(());
        }
        let known = self.validity(&mailbox.name)?;
        let transaction = self.db.transaction()?;
        if known != Some(mailbox.uid_validity) {
            for table in ["message", "gone"] {
                transaction.execute(
                    &format!("DELETE FROM {table} WHERE mailbox = ?1"),
                    [&mailbox.name],
                )?;
            }
            transaction.execute(
                "INSERT OR REPLACE INTO mailbox (name, validity) VALUES (?1, ?2)",
                params![mailbox.name, mailbox.uid_validity],
            )?;
        }
        let window: BTreeMap<u32, &Message> = mailbox
            .messages
            .iter()
            .filter(|(uid, _)| !mailbox.found.contains(uid) && !mailbox.recalled.contains(uid))
            .map(|(uid, message)| (*uid, message))
            .collect();
        let low = match window.keys().next() {
            Some(uid) if deep => *uid,
            _ => 0,
        };
        let held: HashMap<u32, (bool, bool, bool)> = transaction
            .prepare_cached(
                "SELECT uid, seen, flagged, transcript IS NOT NULL FROM message
                 WHERE mailbox = ?1 AND uid >= ?2",
            )?
            .query_map(params![mailbox.name, low], |row| {
                Ok((row.get(0)?, (row.get(1)?, row.get(2)?, row.get(3)?)))
            })?
            .collect::<Result<_>>()?;
        for uid in held
            .keys()
            .filter(|uid| !mailbox.messages.contains_key(uid))
        {
            transaction
                .prepare_cached("DELETE FROM message WHERE mailbox = ?1 AND uid = ?2")?
                .execute(params![mailbox.name, uid])?;
        }
        for (uid, message) in window {
            match held.get(&uid) {
                Some((seen, flagged, transcribed))
                    if *transcribed == message.transcript.is_some() =>
                {
                    if (*seen, *flagged) != (message.seen, message.flagged) {
                        transaction
                            .prepare_cached(
                                "UPDATE message SET seen = ?3, flagged = ?4, touched = ?5
                                 WHERE mailbox = ?1 AND uid = ?2",
                            )?
                            .execute(params![
                                mailbox.name,
                                uid,
                                message.seen,
                                message.flagged,
                                now()
                            ])?;
                    }
                }
                _ => {
                    insert(&transaction, message)?;
                    transaction
                        .prepare_cached("DELETE FROM gone WHERE mailbox = ?1 AND uid = ?2")?
                        .execute(params![mailbox.name, uid])?;
                }
            }
        }
        transaction.commit()
    }

    /// Follows the server's list of a mailbox's newest messages, taken after
    /// `since`, and returns the ones the archive lacks, newest first.
    pub(crate) fn reconcile(
        &mut self,
        mailbox: &str,
        validity: u32,
        listed: &[Flags],
        since: i64,
    ) -> Result<Vec<u32>> {
        if self.validity(mailbox)? != Some(validity) {
            return Ok(Vec::new());
        }
        let on_server: HashMap<u32, (bool, bool)> = listed
            .iter()
            .map(|(uid, seen, flagged)| (*uid, (*seen, *flagged)))
            .collect();
        let highest = on_server.keys().copied().max().unwrap_or(0);
        let transaction = self.db.transaction()?;
        let held: HashMap<u32, (bool, bool, i64)> = transaction
            .prepare_cached("SELECT uid, seen, flagged, touched FROM message WHERE mailbox = ?1")?
            .query_map([mailbox], |row| {
                Ok((row.get(0)?, (row.get(1)?, row.get(2)?, row.get(3)?)))
            })?
            .collect::<Result<_>>()?;
        for (uid, (seen, flagged, touched)) in &held {
            if *touched >= since || *uid > highest {
                continue;
            }
            match on_server.get(uid) {
                None => {
                    transaction
                        .prepare_cached("DELETE FROM message WHERE mailbox = ?1 AND uid = ?2")?
                        .execute(params![mailbox, uid])?;
                }
                Some(now) if *now != (*seen, *flagged) => {
                    transaction
                        .prepare_cached(
                            "UPDATE message SET seen = ?3, flagged = ?4
                             WHERE mailbox = ?1 AND uid = ?2",
                        )?
                        .execute(params![mailbox, uid, now.0, now.1])?;
                }
                Some(_) => {}
            }
        }
        transaction.execute(
            "DELETE FROM gone WHERE mailbox = ?1 AND at < ?2",
            params![mailbox, since - GONE_FOR],
        )?;
        let gone: HashSet<u32> = transaction
            .prepare_cached("SELECT uid FROM gone WHERE mailbox = ?1")?
            .query_map([mailbox], |row| row.get(0))?
            .collect::<Result<_>>()?;
        transaction.commit()?;
        let mut missing: Vec<u32> = on_server
            .into_keys()
            .filter(|uid| !held.contains_key(uid) && !gone.contains(uid))
            .collect();
        missing.sort_unstable_by(|a, b| b.cmp(a));
        Ok(missing)
    }

    /// Adds fetched messages, except any removed here since they were listed.
    pub(crate) fn keep<'a>(
        &mut self,
        mailbox: &str,
        validity: u32,
        messages: impl IntoIterator<Item = &'a Message>,
    ) -> Result<()> {
        if self.validity(mailbox)? != Some(validity) {
            return Ok(());
        }
        let transaction = self.db.transaction()?;
        for message in messages {
            let known = transaction
                .prepare_cached(
                    "SELECT 1 FROM gone WHERE mailbox = ?1 AND uid = ?2
                     UNION SELECT 1 FROM message WHERE mailbox = ?1 AND uid = ?2",
                )?
                .exists(params![mailbox, message.uid])?;
            if !known {
                insert(&transaction, message)?;
            }
        }
        transaction.commit()
    }

    pub(crate) fn flag(
        &mut self,
        mailbox: &str,
        uids: &[u32],
        seen: Option<bool>,
        flagged: Option<bool>,
    ) -> Result<()> {
        let transaction = self.db.transaction()?;
        for uid in uids {
            transaction
                .prepare_cached(
                    "UPDATE message SET seen = ifnull(?3, seen), flagged = ifnull(?4, flagged),
                     touched = ?5 WHERE mailbox = ?1 AND uid = ?2",
                )?
                .execute(params![mailbox, uid, seen, flagged, now()])?;
        }
        transaction.commit()
    }

    pub(crate) fn remove(&mut self, mailbox: &str, uids: &[u32]) -> Result<()> {
        let transaction = self.db.transaction()?;
        for uid in uids {
            transaction
                .prepare_cached("DELETE FROM message WHERE mailbox = ?1 AND uid = ?2")?
                .execute(params![mailbox, uid])?;
            transaction
                .prepare_cached(
                    "INSERT OR REPLACE INTO gone (mailbox, uid, at) VALUES (?1, ?2, ?3)",
                )?
                .execute(params![mailbox, uid, now()])?;
        }
        transaction.commit()
    }

    pub(crate) fn remove_up_to(&mut self, mailbox: &str, highest: u32) -> Result<()> {
        let uids: Vec<u32> = self
            .uids(mailbox)?
            .into_iter()
            .filter(|uid| *uid <= highest)
            .collect();
        self.remove(mailbox, &uids)
    }

    pub(crate) fn keep_only_folders(&mut self, names: &BTreeSet<&str>) -> Result<()> {
        let held: Vec<String> = self
            .db
            .prepare_cached("SELECT name FROM mailbox")?
            .query_map([], |row| row.get(0))?
            .collect::<Result<_>>()?;
        for name in held.iter().filter(|name| !names.contains(name.as_str())) {
            for (table, column) in [
                ("message", "mailbox"),
                ("gone", "mailbox"),
                ("mailbox", "name"),
            ] {
                self.db
                    .execute(&format!("DELETE FROM {table} WHERE {column} = ?1"), [name])?;
            }
        }
        Ok(())
    }

    /// Files transcripts under the messages they belong to, so search finds
    /// them.
    pub(crate) fn transcribe(&mut self, transcripts: &BTreeMap<String, String>) -> Result<()> {
        let transaction = self.db.transaction()?;
        for (message_id, text) in transcripts {
            let untranscribed: Vec<Message> = transaction
                .prepare_cached(&format!(
                    "SELECT {COLUMNS} FROM message WHERE message_id = ?1 AND transcript IS NULL"
                ))?
                .query_map([message_id], message_of)?
                .filter_map(Result::transpose)
                .collect::<Result<_>>()?;
            for mut message in untranscribed {
                message.transcript = Some(text.clone());
                insert(&transaction, &message)?;
            }
        }
        transaction.commit()
    }

    pub(crate) fn listing(&self, mailbox: &str) -> Result<Option<Listing>> {
        let text: Option<Option<String>> = self
            .db
            .query_row(
                "SELECT listing FROM mailbox WHERE name = ?1",
                [mailbox],
                |row| row.get(0),
            )
            .optional()?;
        Ok(text
            .flatten()
            .and_then(|text| serde_json::from_str(&text).ok()))
    }

    /// Records that the archive holds everything a listing named.
    pub(crate) fn listed(&mut self, mailbox: &str, listing: Listing) -> Result<()> {
        let text = serde_json::to_string(&listing)
            .map_err(|error| rusqlite::Error::ToSqlConversionFailure(error.into()))?;
        self.db.execute(
            "UPDATE mailbox SET listing = ?2 WHERE name = ?1",
            params![mailbox, text],
        )?;
        Ok(())
    }

    fn uids(&self, mailbox: &str) -> Result<Vec<u32>> {
        self.db
            .prepare_cached("SELECT uid FROM message WHERE mailbox = ?1 ORDER BY uid DESC")?
            .query_map([mailbox], |row| row.get(0))?
            .collect()
    }

    pub(crate) fn has_older(&self, mailbox: &Mailbox) -> Result<bool> {
        let mut statement = self
            .db
            .prepare_cached("SELECT uid FROM message WHERE mailbox = ?1 ORDER BY uid DESC")?;
        let mut rows = statement.query([&mailbox.name])?;
        while let Some(row) = rows.next()? {
            if !mailbox.messages.contains_key(&row.get(0)?) {
                return Ok(true);
            }
        }
        Ok(false)
    }

    pub(crate) fn older(&self, mailbox: &Mailbox, most: usize) -> Result<Vec<Message>> {
        self.unheld(mailbox, self.uids(&mailbox.name)?, most)
    }

    /// The newest matches the mailbox does not hold.
    pub(crate) fn matching(
        &self,
        mailbox: &Mailbox,
        query: &Query,
        most: usize,
    ) -> Result<Vec<Message>> {
        if query.is_empty() {
            return Ok(Vec::new());
        }
        let uids = self
            .db
            .prepare_cached(
                "SELECT message.uid FROM words JOIN message ON message.id = words.rowid
                 WHERE words MATCH ?1 AND message.mailbox = ?2 ORDER BY message.uid DESC",
            )?
            .query_map(params![query.expression(), mailbox.name], |row| row.get(0))?
            .collect::<Result<_>>()?;
        self.unheld(mailbox, uids, most)
    }

    fn unheld(&self, mailbox: &Mailbox, uids: Vec<u32>, most: usize) -> Result<Vec<Message>> {
        let mut found = Vec::new();
        for uid in uids
            .into_iter()
            .filter(|uid| !mailbox.messages.contains_key(uid))
            .take(most)
        {
            found.extend(
                self.db
                    .prepare_cached(&format!(
                        "SELECT {COLUMNS} FROM message WHERE mailbox = ?1 AND uid = ?2"
                    ))?
                    .query_row(params![mailbox.name, uid], message_of)?,
            );
        }
        Ok(found)
    }

    /// The messages in the same threads as those given and not among them. A
    /// mailing list's posts make one conversation whatever they answer, so
    /// nothing is followed from them.
    pub(crate) fn related<'a>(
        &self,
        held: impl IntoIterator<Item = &'a Message>,
    ) -> Result<Vec<Message>> {
        let mut places: HashSet<(String, u32)> = HashSet::new();
        let mut asked: HashSet<String> = HashSet::new();
        let mut waiting: Vec<String> = Vec::new();
        for message in held {
            places.insert((message.mailbox.clone(), message.uid));
            waiting.extend(threading(message));
        }
        let mut found = Vec::new();
        while let Some(id) = waiting.pop() {
            if found.len() >= RELATED_MOST {
                break;
            }
            if !asked.insert(id.clone()) {
                continue;
            }
            let related: Vec<Message> = self
                .db
                .prepare_cached(&format!(
                    "SELECT {COLUMNS} FROM message WHERE message_id = ?1
                     UNION ALL
                     SELECT {COLUMNS} FROM named JOIN message ON message.id = named.message
                     WHERE named.name = ?1"
                ))?
                .query_map([&id], message_of)?
                .filter_map(Result::transpose)
                .collect::<Result<_>>()?;
            for message in related {
                if places.insert((message.mailbox.clone(), message.uid)) {
                    waiting.extend(threading(&message));
                    found.push(message);
                }
            }
        }
        Ok(found)
    }

    pub(crate) fn flags(&self, mailbox: &str, uids: &BTreeSet<u32>) -> Result<Vec<Flags>> {
        let mut found = Vec::new();
        for uid in uids {
            found.extend(
                self.db
                    .prepare_cached(
                        "SELECT uid, seen, flagged FROM message WHERE mailbox = ?1 AND uid = ?2",
                    )?
                    .query_row(params![mailbox, uid], |row| {
                        Ok((row.get(0)?, row.get(1)?, row.get(2)?))
                    })
                    .optional()?,
            );
        }
        Ok(found)
    }
}

fn threading(message: &Message) -> Vec<String> {
    if message.mailing_list.is_some() {
        return Vec::new();
    }
    message
        .message_id
        .iter()
        .chain(&message.in_reply_to)
        .chain(&message.references)
        .filter(|id| id.len() > 2)
        .cloned()
        .collect()
}
