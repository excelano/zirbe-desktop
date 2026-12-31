// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::collections::{BTreeSet, HashMap, HashSet};

use crate::calendar;
use crate::host::{address_domain, shown_host};
use crate::model::{Account, Alert, Conversation, Copy, Invite, List, Message, Method, Person};
use crate::subject;
use crate::warnings::{Folded, Warning, address_draws_warning, brand_names, name_warnings};

const ORPHAN_WINDOW_DAYS: i64 = 30;

pub(crate) fn conversations(
    me: &Account,
    started: &BTreeSet<String>,
    people: &HashSet<String>,
    mut messages: Vec<Message>,
) -> Vec<Conversation> {
    let all: HashSet<String> = messages
        .iter()
        .filter_map(|message| message.message_id.clone())
        .collect();
    messages.retain(|message| {
        message.reaction.is_none()
            || message
                .in_reply_to
                .as_ref()
                .is_some_and(|id| all.contains(id))
    });
    let sent = clear_lists_of_the_users_messages(me, &mut messages);
    refuse_posting_addresses_of_people(people, &sent, &mut messages);
    let posts: HashMap<String, String> = messages
        .iter()
        .filter_map(|message| message.mailing_list.as_ref())
        .filter_map(|list| Some((list.post.clone()?, list.id.clone())))
        .collect();
    let direct_list_of = |message: &Message| -> Option<String> {
        if let Some(list) = &message.mailing_list {
            return Some(list.id.clone());
        }
        message
            .to
            .iter()
            .chain(&message.cc)
            .find_map(|person| posts.get(&person.address.to_lowercase()).cloned())
    };
    let events = events(&messages);
    let mut event_lists: HashMap<&str, (&Message, String)> = HashMap::new();
    for (message, event) in messages.iter().zip(&events) {
        let (Some(event), Some(list)) = (event, direct_list_of(message)) else {
            continue;
        };
        let known = event_lists
            .entry(event.as_str())
            .or_insert((message, list.clone()));
        if earlier(message, known.0) {
            *known = (message, list);
        }
    }
    let event_lists: HashMap<String, String> = event_lists
        .into_iter()
        .map(|(event, (_, list))| (event.to_string(), list))
        .collect();
    let mut placed: Vec<Option<String>> = messages
        .iter()
        .zip(&events)
        .map(|(message, event)| {
            direct_list_of(message).or_else(|| {
                event
                    .as_ref()
                    .and_then(|event| event_lists.get(event).cloned())
            })
        })
        .collect();
    let sent_placed: HashMap<String, Option<String>> = messages
        .iter()
        .zip(&placed)
        .filter(|(message, _)| message.in_sent)
        .filter_map(|(message, list)| {
            let id = message.message_id.clone()?;
            sent.contains(&id).then(|| (id, list.clone()))
        })
        .collect();
    for (message, list) in messages.iter().zip(placed.iter_mut()) {
        if let Some(sent_list) = message
            .message_id
            .as_ref()
            .and_then(|id| sent_placed.get(id))
        {
            *list = sent_list.clone();
        }
    }
    let listed: HashMap<String, String> = messages
        .iter()
        .zip(&placed)
        .filter_map(|(message, list)| Some((message.message_id.clone()?, list.clone()?)))
        .collect();
    for (message, list) in messages.iter().zip(placed.iter_mut()) {
        if list.is_none() && message.reaction.is_some() {
            *list = message
                .in_reply_to
                .as_ref()
                .and_then(|id| listed.get(id).cloned());
        }
    }
    let mut lists: HashMap<String, Vec<Message>> = HashMap::new();
    let mut rest = Vec::new();
    let mut rest_events = Vec::new();
    for ((message, event), list) in messages.into_iter().zip(events).zip(placed) {
        match list {
            Some(id) => lists.entry(id).or_default().push(message),
            None => {
                rest.push(message);
                rest_events.push(event);
            }
        }
    }
    let mut posted: HashMap<String, Message> = HashMap::new();
    for message in lists.values().flatten() {
        if let Some(id) = &message.message_id
            && !posted.get(id).is_some_and(|kept| kept.in_sent)
        {
            posted.insert(id.clone(), message.clone());
        }
    }
    let held: HashSet<String> = rest
        .iter()
        .chain(lists.values().flatten())
        .filter_map(|message| message.message_id.clone())
        .collect();
    let mut found: Vec<Conversation> =
        join_orphans(threads(me, started, &posted, rest, &rest_events), &held, me)
            .into_iter()
            .map(|mut conversation| {
                if !conversation.starts_with_context
                    && let Some(first) = conversation.messages.first()
                    && let Some(answered) = first
                        .in_reply_to
                        .iter()
                        .chain(first.references.iter().rev())
                        .find_map(|id| posted.get(id))
                {
                    conversation.messages.insert(0, answered.clone());
                    conversation.starts_with_context = true;
                }
                conversation
            })
            .chain(
                lists
                    .into_iter()
                    .map(|(id, copies)| list_conversation(me, started, &id, copies)),
            )
            .collect();
    found.sort_by(|a, b| b.latest().cmp(&a.latest()).then_with(|| a.key.cmp(&b.key)));
    found
}

fn clear_lists_of_the_users_messages(me: &Account, messages: &mut [Message]) -> HashSet<String> {
    let sent: HashSet<String> = messages
        .iter()
        .filter(|message| {
            message.in_sent
                && message
                    .from
                    .as_ref()
                    .is_some_and(|from| me.owns(&from.address))
        })
        .filter_map(|message| message.message_id.clone())
        .collect();
    for message in messages.iter_mut() {
        if message
            .message_id
            .as_ref()
            .is_some_and(|id| sent.contains(id))
        {
            message.mailing_list = None;
        }
    }
    sent
}

fn refuse_posting_addresses_of_people(
    people: &HashSet<String>,
    sent: &HashSet<String>,
    messages: &mut [Message],
) {
    let listed: HashSet<&String> = messages
        .iter()
        .filter(|message| message.mailing_list.is_some())
        .filter_map(|message| message.message_id.as_ref())
        .collect();
    let writers: HashSet<String> = messages
        .iter()
        .filter(|message| message.mailing_list.is_none())
        .filter(|message| {
            message
                .message_id
                .as_ref()
                .is_none_or(|id| !sent.contains(id) && !listed.contains(id))
        })
        .filter_map(|message| Some(message.from.as_ref()?.address.trim().to_lowercase()))
        .collect();
    for list in messages
        .iter_mut()
        .filter_map(|message| message.mailing_list.as_mut())
    {
        if list.post.as_ref().is_some_and(|post| {
            let post = post.trim().to_lowercase();
            people.contains(&post) || writers.contains(&post)
        }) {
            list.post = None;
        }
    }
}

fn join_orphans(
    mut found: Vec<Conversation>,
    held: &HashSet<String>,
    me: &Account,
) -> Vec<Conversation> {
    let people = |conversation: &Conversation| -> BTreeSet<String> {
        conversation
            .members
            .iter()
            .map(|person| person.address.to_lowercase())
            .collect()
    };
    while let Some((orphan, target)) = (0..found.len()).find_map(|index| {
        let orphan = &found[index];
        let first = orphan.messages.first()?;
        let name = subject::normalize(&first.subject);
        let lost = !orphan.starts_with_context
            && subject::is_reply(&first.subject)
            && !name.is_empty()
            && first
                .in_reply_to
                .iter()
                .chain(&first.references)
                .all(|id| !held.contains(id));
        if !lost {
            return None;
        }
        let since = first.date - chrono::Duration::days(ORPHAN_WINDOW_DAYS);
        (0..found.len())
            .filter(|&other| other != index)
            .filter(|&other| found[other].title.eq_ignore_ascii_case(&name))
            .filter(|&other| people(&found[other]) == people(orphan))
            .filter_map(|other| {
                let newest = found[other]
                    .messages
                    .iter()
                    .map(|message| message.date)
                    .filter(|date| *date >= since && *date <= first.date)
                    .max()?;
                Some((newest, other))
            })
            .max()
            .map(|(_, other)| (index, other))
    }) {
        let joined = found.remove(orphan);
        let target = if target > orphan { target - 1 } else { target };
        let into = &mut found[target];
        let skip = usize::from(into.starts_with_context);
        into.messages.extend(joined.messages);
        into.messages[skip..].sort_by_key(|message| message.date);
        calendar::mark(&mut into.messages[skip..], me);
        into.copies.extend(joined.copies);
        into.unread += joined.unread;
        into.flagged |= joined.flagged;
        into.in_inbox |= joined.in_inbox;
    }
    found
}

fn list_conversation(
    me: &Account,
    started: &BTreeSet<String>,
    id: &str,
    copies: Vec<Message>,
) -> Conversation {
    let held: Vec<&Message> = copies.iter().collect();
    let mut thread = without_duplicates(&held);
    thread.sort_by_key(|message| message.date);
    let listed: Vec<&Message> = held
        .iter()
        .copied()
        .filter(|message| message.mailing_list.is_some())
        .collect();
    let deciding = listed.iter().copied().max_by_key(|message| message.date);
    let list = deciding
        .and_then(|message| message.mailing_list.clone())
        .unwrap_or_else(|| List {
            id: id.to_string(),
            name: id.to_string(),
            post: None,
        });
    let in_inbox = held.iter().any(|message| {
        message.in_inbox()
            || message
                .message_id
                .as_ref()
                .is_some_and(|id| started.contains(id))
    });
    let mut found = conversation(
        format!("{}\u{1F}list\u{1F}{id}", me.key()),
        me,
        None,
        thread,
        in_inbox,
    );
    if let Some(post) = &list.post {
        found.members.retain(|member| !member.is(post));
    }
    found.title = list_title(&list, deciding, &listed);
    found.list = Some(list);
    found.flagged = held.iter().any(|message| message.flagged);
    found.copies = held.into_iter().map(Copy::of).collect();
    found
}

pub fn list_title(list: &List, deciding: Option<&Message>, listed: &[&Message]) -> String {
    if list.name == list.id {
        return shown_host(&list.id);
    }
    let Some(deciding) = deciding else {
        return list.name.clone();
    };
    let Some(sender) = deciding
        .from
        .as_ref()
        .map(|from| from.address.as_str())
        .filter(|address| address.contains('@'))
    else {
        return shown_host(&list.id);
    };
    let named = Folded::new(&list.name);
    let sender_domain = address_domain(sender);
    let brands_posted = !address_draws_warning(sender)
        && brand_names()
            .iter()
            .filter(|(brand, _, name)| !brand.owns(&sender_domain) && named.names(name))
            .all(|(brand, _, _)| {
                listed.iter().any(|message| {
                    message
                        .from
                        .as_ref()
                        .is_some_and(|from| brand.owns(&address_domain(&from.address)))
                })
            });
    let claimed = name_warnings(&list.name, sender)
        .iter()
        .any(|warning| !(brands_posted && matches!(warning, Warning::Brand { .. })));
    if claimed {
        shown_host(&address_domain(sender))
    } else {
        list.name.clone()
    }
}

fn threads(
    me: &Account,
    started: &BTreeSet<String>,
    posted: &HashMap<String, Message>,
    messages: Vec<Message>,
    events: &[Option<String>],
) -> Vec<Conversation> {
    let mut parent: Vec<usize> = (0..messages.len()).collect();
    let mut owner: HashMap<&str, usize> = HashMap::new();
    for (index, message) in messages.iter().enumerate() {
        let event = events[index].as_deref();
        for id in ids(message, posted).chain(event) {
            match owner.get(id) {
                Some(&other) => union(&mut parent, index, other),
                None => {
                    owner.insert(id, index);
                }
            }
        }
    }
    let mut groups: HashMap<usize, Vec<usize>> = HashMap::new();
    for index in 0..messages.len() {
        let root = find(&mut parent, index);
        groups.entry(root).or_default().push(index);
    }
    groups
        .into_values()
        .flat_map(|members| {
            let copies: Vec<&Message> = members.iter().map(|&i| &messages[i]).collect();
            let mut thread = without_duplicates(&copies);
            thread.sort_by_key(|message| message.date);
            branches(me, started, posted, thread, &copies)
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq)]
enum Branch {
    Main,
    From(usize),
}

fn branches(
    me: &Account,
    started: &BTreeSet<String>,
    posted: &HashMap<String, Message>,
    thread: Vec<Message>,
    copies: &[&Message],
) -> Vec<Conversation> {
    let position: HashMap<&str, usize> = thread
        .iter()
        .enumerate()
        .filter_map(|(index, message)| Some((message.message_id.as_deref()?, index)))
        .collect();
    let parents: Vec<Option<usize>> = thread
        .iter()
        .enumerate()
        .map(|(index, message)| {
            message
                .in_reply_to
                .iter()
                .chain(message.references.iter().rev())
                .filter_map(|id| position.get(id.as_str()).copied())
                .find(|&parent| parent != index)
        })
        .collect();
    let mut resolved: Vec<Option<Branch>> = vec![None; thread.len()];
    for index in 0..thread.len() {
        resolve(index, &thread, &parents, me, &mut resolved, &mut Vec::new());
    }
    let anchor_message = (0..thread.len())
        .find(|&index| resolved[index] == Some(Branch::Main))
        .map_or(&thread[0], |index| &thread[index]);
    let anchor = off_list_ancestry(anchor_message, posted)
        .next()
        .or(anchor_message.message_id.as_deref())
        .map(str::to_string)
        .unwrap_or_else(|| format!("{}:{}", anchor_message.mailbox, anchor_message.uid));
    let main_key = format!("{}\u{1F}{anchor}", me.key());
    let mut order: Vec<Branch> = Vec::new();
    for branch in resolved.iter().flatten() {
        if !order.contains(branch) {
            order.push(*branch);
        }
    }
    order
        .into_iter()
        .map(|branch| {
            let own: Vec<usize> = (0..thread.len())
                .filter(|&index| resolved[index] == Some(branch))
                .collect();
            let held: Vec<&Message> = copies
                .iter()
                .copied()
                .filter(|copy| {
                    own.iter().any(|&index| {
                        let message = &thread[index];
                        match (&copy.message_id, &message.message_id) {
                            (Some(a), Some(b)) => a == b,
                            (None, None) => {
                                copy.mailbox == message.mailbox && copy.uid == message.uid
                            }
                            _ => false,
                        }
                    })
                })
                .collect();
            let in_inbox = held.iter().any(|message| {
                message.in_inbox()
                    || message
                        .message_id
                        .as_ref()
                        .is_some_and(|id| started.contains(id))
            });
            let (key, context) = match branch {
                Branch::Main => (main_key.clone(), None),
                Branch::From(start) => {
                    let id = thread[start].message_id.clone().unwrap_or_default();
                    (
                        format!("{main_key}\u{1F}{id}"),
                        parents[start].map(|parent| thread[parent].clone()),
                    )
                }
            };
            let mut found = conversation(
                key,
                me,
                context,
                own.iter().map(|&index| thread[index].clone()).collect(),
                in_inbox,
            );
            found.flagged = held.iter().any(|message| message.flagged);
            found.copies = held.into_iter().map(Copy::of).collect();
            found
        })
        .collect()
}

fn resolve(
    index: usize,
    thread: &[Message],
    parents: &[Option<usize>],
    me: &Account,
    resolved: &mut [Option<Branch>],
    visiting: &mut Vec<usize>,
) -> Branch {
    if let Some(branch) = resolved[index] {
        return branch;
    }
    let branch = match parents[index] {
        Some(parent) if !visiting.contains(&parent) => {
            if splits_off(&thread[index], &thread[parent], me) {
                Branch::From(index)
            } else {
                visiting.push(index);
                let branch = resolve(parent, thread, parents, me, resolved, visiting);
                visiting.pop();
                branch
            }
        }
        _ => Branch::Main,
    };
    resolved[index] = Some(branch);
    branch
}

fn splits_off(reply: &Message, parent: &Message, me: &Account) -> bool {
    if reply.reaction.is_some() || reply.invite.as_ref().is_some_and(Invite::is_answer) {
        return false;
    }
    let reply = audience(reply, me);
    let parent = audience(parent, me);
    !reply.is_empty() && (reply.is_disjoint(&parent) || (reply.len() == 1 && parent.len() > 1))
}

fn audience(message: &Message, me: &Account) -> BTreeSet<String> {
    message
        .from
        .iter()
        .chain(&message.to)
        .chain(&message.cc)
        .filter(|person| !me.owns(&person.address))
        .map(|person| person.address.to_lowercase())
        .collect()
}

fn without_duplicates(copies: &[&Message]) -> Vec<Message> {
    let mut seen = HashSet::new();
    let mut ordered: Vec<&Message> = copies.to_vec();
    ordered.sort_by_key(|message| (!message.in_sent, !message.in_inbox()));
    ordered
        .into_iter()
        .filter(|message| {
            message
                .message_id
                .as_ref()
                .is_none_or(|id| seen.insert(id.clone()))
        })
        .cloned()
        .collect()
}

fn earlier(a: &Message, b: &Message) -> bool {
    let key = |message: &Message| {
        (
            message.date,
            message.message_id.clone(),
            message.mailbox.clone(),
            message.uid,
        )
    };
    key(a) < key(b)
}

fn events(messages: &[Message]) -> Vec<Option<String>> {
    let mut earliest: HashMap<&str, &Message> = HashMap::new();
    for message in messages {
        let Some(invite) = message
            .invite
            .as_ref()
            .filter(|invite| !invite.uid.is_empty())
        else {
            continue;
        };
        let known = earliest.entry(invite.uid.as_str()).or_insert(message);
        if earlier(message, known) {
            *known = message;
        }
    }
    messages
        .iter()
        .map(|message| {
            let invite = message.invite.as_ref()?;
            let first = earliest.get(invite.uid.as_str())?.invite.as_ref()?;
            let same_organizer = match (&first.organizer, &invite.organizer) {
                (Some(event), Some(own)) => event.address.eq_ignore_ascii_case(&own.address),
                _ => false,
            };
            let qualifies = match invite.method {
                Method::Reply | Method::Counter => {
                    let organizers_agree = match (&first.organizer, &invite.organizer) {
                        (Some(_), Some(_)) => same_organizer,
                        _ => true,
                    };
                    organizers_agree
                        && message.from.as_ref().is_some_and(|from| {
                            first.attendees.iter().any(|attendee| {
                                attendee.address.eq_ignore_ascii_case(&from.address)
                            })
                        })
                }
                _ => same_organizer,
            };
            qualifies.then(|| format!("calendar:{}", invite.uid))
        })
        .collect()
}

fn ids<'a>(
    message: &'a Message,
    posted: &'a HashMap<String, Message>,
) -> impl Iterator<Item = &'a str> {
    message
        .message_id
        .as_deref()
        .into_iter()
        .chain(off_list_ancestry(message, posted))
        .filter(|id| id.len() > 2)
}

/// A message's ancestors newer than the last mailing-list message it names: an
/// answer sent off the list is private to the post it answers, so the list's own
/// thread never joins it to other off-list answers.
fn off_list_ancestry<'a>(
    message: &'a Message,
    posted: &'a HashMap<String, Message>,
) -> impl Iterator<Item = &'a str> {
    let after = message
        .references
        .iter()
        .rposition(|id| posted.contains_key(id))
        .map_or(0, |index| index + 1);
    message.references[after..]
        .iter()
        .chain(
            message
                .in_reply_to
                .iter()
                .filter(|id| !posted.contains_key(*id)),
        )
        .map(String::as_str)
}

fn find(parent: &mut [usize], index: usize) -> usize {
    let mut root = index;
    while parent[root] != root {
        root = parent[root];
    }
    let mut at = index;
    while parent[at] != root {
        let next = parent[at];
        parent[at] = root;
        at = next;
    }
    root
}

fn union(parent: &mut [usize], a: usize, b: usize) {
    let (a, b) = (find(parent, a), find(parent, b));
    if a != b {
        parent[a.max(b)] = a.min(b);
    }
}

fn conversation(
    key: String,
    me: &Account,
    context: Option<Message>,
    own: Vec<Message>,
    in_inbox: bool,
) -> Conversation {
    let title = own
        .iter()
        .chain(&context)
        .map(|message| subject::normalize(&message.subject))
        .find(|title| !title.is_empty())
        .unwrap_or_default();
    let mut members: Vec<Person> = Vec::new();
    for message in &own {
        for person in message.from.iter().chain(&message.to).chain(&message.cc) {
            if me.owns(&person.address) {
                continue;
            }
            match members.iter_mut().find(|known| known.is(&person.address)) {
                Some(known) if known.name.is_none() => known.name = person.name.clone(),
                Some(_) => {}
                None => members.push(person.clone()),
            }
        }
    }
    let unread = own.iter().filter(|message| !message.seen).count();
    let starts_with_context = context.is_some();
    let mut own = own;
    calendar::mark(&mut own, me);
    let messages: Vec<Message> = context.into_iter().chain(own).collect();
    Conversation {
        key,
        account: me.key(),
        title,
        list: None,
        members,
        messages,
        starts_with_context,
        unread,
        in_inbox,
        flagged: false,
        pinned: false,
        alert: Alert::Default,
        known: false,
        likely_junk: false,
        copies: Vec::new(),
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use crate::model::{Attendee, Invite, Scope};
    use chrono::{TimeZone, Utc};

    pub(crate) const ME: &str = "me@example.org";

    pub(crate) fn account() -> Account {
        Account {
            address: ME.into(),
            ..Account::default()
        }
    }

    pub(crate) fn message(id: &str, refs: &[&str], from: &str, minute: u32) -> Message {
        Message {
            junk_tokens: Vec::new(),
            receipt: None,
            arrived: None,
            mailbox: "INBOX".into(),
            uid: minute,
            message_id: Some(format!("<{id}>")),
            in_reply_to: refs.last().map(|r| format!("<{r}>")),
            references: refs.iter().map(|r| format!("<{r}>")).collect(),
            from: Some(Person {
                name: None,
                address: from.to_string(),
                claimed: None,
            }),
            to: vec![Person {
                name: None,
                address: "me@example.org".into(),
                claimed: None,
            }],
            cc: Vec::new(),
            reply_to: Vec::new(),
            subject: if refs.is_empty() {
                "Lunch".into()
            } else {
                "Re: Lunch".into()
            },
            date: Utc.with_ymd_and_hms(2026, 11, 9, 12, minute, 0).unwrap(),
            text: String::new(),
            quoted: false,
            signature: None,
            transcript: None,
            attachments: Vec::new(),
            attachment_types: Vec::new(),
            calendar_files: Vec::new(),
            seen: false,
            partial: false,
            html: false,
            list: false,
            designed: false,
            mailing_list: None,
            flagged: false,
            reaction: None,
            invite: None,
            waiting: false,
            card: None,
            in_drafts: false,
            in_sent: false,
            warnings: Vec::new(),
            first_from: false,
            kinds: Vec::new(),
        }
    }

    #[test]
    fn orders_conversations_sent_at_the_same_minute_by_their_key() {
        let messages = (0..40)
            .rev()
            .map(|n| message(&format!("{n:02}"), &[], "ana@example.org", 5))
            .collect();
        let keys: Vec<String> =
            conversations(&account(), &BTreeSet::new(), &HashSet::new(), messages)
                .into_iter()
                .map(|conversation| conversation.key)
                .collect();
        let mut sorted = keys.clone();
        sorted.sort();
        assert_eq!(keys, sorted);
    }

    #[test]
    fn groups_by_references_and_orders_oldest_first() {
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![
                addressed(
                    message("c", &["a", "b"], "ana@example.com", 3),
                    &[ME, "ben@example.com"],
                    &[],
                ),
                addressed(
                    message("a", &[], "ana@example.com", 1),
                    &[ME, "ben@example.com"],
                    &[],
                ),
                message("x", &[], "ben@example.com", 5),
                addressed(
                    message("b", &["a"], "ben@example.com", 2),
                    &[ME, "ana@example.com"],
                    &[],
                ),
            ],
        );
        assert_eq!(found.len(), 2);
        assert_eq!(found[0].messages.len(), 1);
        let lunch = &found[1];
        let order: Vec<_> = lunch.messages.iter().map(|m| m.uid).collect();
        assert_eq!(order, [1, 2, 3]);
        assert_eq!(lunch.title, "Lunch");
        assert_eq!(lunch.members.len(), 2);
        assert_eq!(lunch.unread, 3);
    }

    #[test]
    fn joins_replies_whose_root_never_arrived() {
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![
                message("b", &["root"], "ana@example.com", 2),
                addressed(
                    message("c", &["root", "b"], "ben@example.com", 3),
                    &[ME, "ana@example.com"],
                    &[],
                ),
            ],
        );
        assert_eq!(found.len(), 1);
        assert!(found[0].key.ends_with("<root>"));
    }

    #[test]
    fn keeps_one_copy_of_a_message_in_both_folders_and_keeps_sent_only_threads_out_of_the_inbox() {
        let mut sent = message("a", &[], "me@example.org", 1);
        sent.mailbox = "Sent".into();
        let mut lonely = message("z", &[], "me@example.org", 9);
        lonely.mailbox = "Sent".into();
        let inbox = message("a", &[], "me@example.org", 1);
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![sent, inbox, lonely],
        );
        assert_eq!(found.len(), 2);
        let lunch = found.iter().find(|c| c.in_inbox).expect("the inbox thread");
        assert_eq!(lunch.messages.len(), 1);
        assert!(lunch.messages[0].in_inbox());
        let sent_only = found
            .iter()
            .find(|c| !c.in_inbox)
            .expect("the sent-only thread");
        assert!(
            Scope::Mailbox {
                account: "me@example.org".into(),
                name: "Sent".into()
            }
            .holds(sent_only)
        );
        assert!(!Scope::AllInboxes.holds(sent_only));
    }

    #[test]
    fn keeps_a_conversation_started_here_in_the_inbox_before_anyone_answers() {
        let mut opened = message("new", &[], "me@example.org", 1);
        opened.mailbox = "Sent".into();
        let started = BTreeSet::from(["<new>".to_string()]);
        let found = conversations(&account(), &started, &HashSet::new(), vec![opened]);
        assert!(found[0].in_inbox);
    }

    #[test]
    fn a_message_filed_twice_shows_once_but_belongs_to_both_folders() {
        let mut sent = message("a", &[], "me@example.org", 1);
        sent.mailbox = "INBOX.Sent".into();
        let mut archived = message("a", &[], "me@example.org", 1);
        archived.mailbox = "INBOX.Archive".into();
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![sent, archived],
        );
        assert_eq!(found[0].messages.len(), 1);
        let archive = Scope::Mailbox {
            account: "me@example.org".into(),
            name: "INBOX.Archive".into(),
        };
        assert!(archive.holds(&found[0]));
        assert!(!found[0].in_inbox);
    }

    fn addressed(mut message: Message, to: &[&str], cc: &[&str]) -> Message {
        let people = |addresses: &[&str]| {
            addresses
                .iter()
                .map(|address| Person {
                    name: None,
                    address: address.to_string(),
                    claimed: None,
                })
                .collect()
        };
        message.to = people(to);
        message.cc = people(cc);
        message
    }

    fn keys_and_uids(found: &[Conversation]) -> Vec<Vec<u32>> {
        let mut shapes: Vec<Vec<u32>> = found
            .iter()
            .map(|conversation| conversation.messages.iter().map(|m| m.uid).collect())
            .collect();
        shapes.sort();
        shapes
    }

    #[test]
    fn private_replies_to_a_blind_copied_message_become_their_own_conversations() {
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![
                addressed(message("root", &[], "relay@example.net", 1), &[ME], &[]),
                message("peter", &["root"], "peter@example.com", 2),
                message("joel", &["root"], "joel@example.com", 3),
                addressed(
                    message("to-joel", &["root", "joel"], ME, 4),
                    &["joel@example.com"],
                    &[],
                ),
                addressed(
                    message("to-peter", &["root", "peter"], ME, 5),
                    &["peter@example.com"],
                    &[],
                ),
            ],
        );
        assert_eq!(
            keys_and_uids(&found),
            [vec![1], vec![1, 2, 5], vec![1, 3, 4]]
        );
        let peter = found
            .iter()
            .find(|c| c.messages.iter().any(|m| m.uid == 2))
            .expect("Peter's conversation");
        assert!(peter.starts_with_context);
        assert_eq!(peter.unread, 2);
        assert_eq!(peter.members.len(), 1);
        assert!(peter.members[0].is("peter@example.com"));
        assert!(peter.copies.iter().all(|copy| copy.uid != 1));
        let root = found
            .iter()
            .find(|c| c.messages.len() == 1)
            .expect("the original");
        assert!(!root.starts_with_context);
        assert!(peter.key.starts_with(&root.key));
    }

    #[test]
    fn replies_to_everyone_stay_one_conversation_even_when_they_cross() {
        let group = ["ana@example.com", "ben@example.com"];
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![
                addressed(
                    message("a", &[], "ana@example.com", 1),
                    &[ME, group[1]],
                    &[],
                ),
                addressed(
                    message("b", &["a"], "ben@example.com", 2),
                    &[ME, group[0]],
                    &[],
                ),
                addressed(message("c", &["a"], ME, 3), &group, &[]),
                addressed(
                    message("d", &["a", "b"], "ana@example.com", 4),
                    &[ME, group[1]],
                    &["cy@example.com"],
                ),
                addressed(
                    message("e", &["a", "b", "d"], "cy@example.com", 5),
                    &[ME],
                    &["ana@example.com"],
                ),
            ],
        );
        assert_eq!(keys_and_uids(&found), [vec![1, 2, 3, 4, 5]]);
    }

    #[test]
    fn a_private_reply_from_a_group_starts_a_side_conversation() {
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![
                addressed(
                    message("a", &[], "ana@example.com", 1),
                    &[ME, "ben@example.com", "cy@example.com"],
                    &[],
                ),
                addressed(
                    message("b", &["a"], "ben@example.com", 2),
                    &[ME, "ana@example.com", "cy@example.com"],
                    &[],
                ),
                message("c", &["a"], "cy@example.com", 3),
                addressed(message("d", &["a", "c"], ME, 4), &["cy@example.com"], &[]),
            ],
        );
        assert_eq!(keys_and_uids(&found), [vec![1, 2], vec![1, 3, 4]]);
    }

    #[test]
    fn a_reaction_stays_with_the_message_it_answers() {
        let mut reaction = message("r", &["root"], "peter@example.com", 2);
        reaction.reaction = Some("👍".into());
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![
                addressed(message("root", &[], "relay@example.net", 1), &[ME], &[]),
                reaction,
            ],
        );
        assert_eq!(keys_and_uids(&found), [vec![1, 2]]);
    }

    #[test]
    fn a_reaction_to_a_message_not_held_makes_no_conversation() {
        let mut reaction = message("r", &["gone"], "peter@example.com", 2);
        reaction.reaction = Some("👍".into());
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![message("x", &[], "ana@example.com", 1), reaction],
        );
        assert_eq!(keys_and_uids(&found), [vec![1]]);
    }

    #[test]
    fn an_answer_to_a_meeting_stays_with_the_invitation() {
        let mut answer = message("yes", &["invite"], "ana@example.com", 2);
        answer.invite = Some(Invite {
            method: Method::Reply,
            ..Default::default()
        });
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![
                addressed(
                    message("invite", &[], ME, 1),
                    &["ana@example.com", "ben@example.com"],
                    &[],
                ),
                answer,
            ],
        );
        assert_eq!(keys_and_uids(&found), [vec![1, 2]]);
    }

    #[test]
    fn an_address_of_mine_is_not_someone_a_reply_can_leave_out() {
        let shared = "hello@example.org";
        let thread = vec![
            addressed(message("a", &[], "ilyas@example.com", 1), &[shared], &[]),
            addressed(
                message("b", &["a"], ME, 2),
                &["ilyas@example.com"],
                &[shared],
            ),
            message("c", &["a", "b"], "ilyas@example.com", 3),
        ];
        let mine = Account {
            aliases: vec![shared.into()],
            ..account()
        };
        assert_eq!(
            keys_and_uids(&conversations(
                &mine,
                &BTreeSet::new(),
                &HashSet::new(),
                thread.clone()
            )),
            [vec![1, 2, 3]]
        );
        assert_eq!(
            keys_and_uids(&conversations(
                &account(),
                &BTreeSet::new(),
                &HashSet::new(),
                thread
            )),
            [vec![1, 2], vec![2, 3]]
        );
    }

    fn listed(mut message: Message) -> Message {
        message.mailing_list = Some(List {
            id: "hiking.example.org".into(),
            name: "Hiking Club".into(),
            post: Some("hiking@example.org".into()),
        });
        message
    }

    #[test]
    fn a_mailing_list_reads_as_one_conversation_named_for_the_list() {
        let first = addressed(
            listed(message("a", &[], "ana@example.com", 1)),
            &["hiking@example.org"],
            &[],
        );
        let unrelated = addressed(
            listed(message("b", &[], "ben@example.com", 2)),
            &["hiking@example.org"],
            &[],
        );
        let mut mine = addressed(message("c", &["a"], ME, 3), &["hiking@example.org"], &[]);
        mine.mailbox = "INBOX.Sent".into();
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![first, unrelated, mine],
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].title, "Hiking Club");
        assert_eq!(found[0].messages.len(), 3);
        assert!(found[0].list.is_some());
        assert!(
            !found[0]
                .members
                .iter()
                .any(|member| member.is("hiking@example.org"))
        );
    }

    fn list_title(from: &str, name: &str, id: &str) -> String {
        let mut message = message("a", &[], from, 1);
        message.mailing_list = Some(List {
            id: id.into(),
            name: name.into(),
            post: None,
        });
        conversations(&account(), &BTreeSet::new(), &HashSet::new(), vec![message])
            .remove(0)
            .title
    }

    #[test]
    fn a_list_calling_itself_a_brand_is_titled_by_its_sender_s_domain() {
        assert_eq!(
            list_title(
                "alerts@mail.evil.example",
                "DocuSign",
                "alerts.evil.example"
            ),
            "evil.example"
        );
        assert_eq!(
            list_title("alerts@evil.example", "DocuSign", "docusign.com"),
            "evil.example"
        );
        assert_eq!(
            list_title("alerts@xn--bcher-kva.example", "DocuSign", "docusign.com"),
            "b\u{FC}cher.example"
        );
        assert_eq!(
            list_title("news@docusign.com", "DocuSign", "news.docusign.com"),
            "DocuSign"
        );
    }

    #[test]
    fn a_list_without_a_name_is_titled_by_its_id_shown_readable() {
        assert_eq!(
            list_title(
                "news@xn--bcher-kva.example",
                "news.xn--bcher-kva.example",
                "news.xn--bcher-kva.example"
            ),
            "news.b\u{FC}cher.example"
        );
    }

    fn posted(id: &str, from: &str, minute: u32, name: &str, list_id: &str) -> Message {
        let mut message = message(id, &[], from, minute);
        message.mailing_list = Some(List {
            id: list_id.into(),
            name: name.into(),
            post: Some(format!("list@{list_id}")),
        });
        message
    }

    #[test]
    fn a_brand_named_list_is_judged_by_its_newest_poster_other_than_the_user() {
        let other = posted(
            "a",
            "ana@contoso.example",
            1,
            "Outlook Users",
            "outlook.groups.example",
        );
        let mut sent = addressed(
            message("b", &[], ME, 2),
            &["list@outlook.groups.example"],
            &[],
        );
        sent.mailbox = "INBOX.Sent".into();
        sent.in_sent = true;
        let delivered = Message {
            mailbox: "INBOX".into(),
            in_sent: false,
            ..posted("b", ME, 2, "Outlook Users", "outlook.groups.example")
        };
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![other, sent, delivered],
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].title, "contoso.example");
    }

    #[test]
    fn a_brand_named_list_keeps_its_name_once_the_brand_posted_to_it() {
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![
                posted(
                    "a",
                    "news@microsoft.com",
                    1,
                    "Outlook Users",
                    "outlook.groups.example",
                ),
                posted(
                    "b",
                    "ana@gmail.com",
                    2,
                    "Outlook Users",
                    "outlook.groups.example",
                ),
            ],
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].title, "Outlook Users");
    }

    #[test]
    fn a_list_naming_two_brands_keeps_its_name_only_once_both_posted_to_it() {
        let poster = |id: &str, from: &str, minute: u32| {
            posted(id, from, minute, "Microsoft PayPal", "deals.groups.example")
        };
        let one = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![
                poster("a", "news@microsoft.com", 1),
                poster("b", "ana@gmail.com", 2),
            ],
        );
        assert_eq!(one[0].title, "gmail.com");
        let both = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![
                poster("a", "news@microsoft.com", 1),
                poster("b", "service@paypal.com", 2),
                poster("c", "ana@gmail.com", 3),
            ],
        );
        assert_eq!(both[0].title, "Microsoft PayPal");
        let own = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![
                poster("a", "news@microsoft.com", 1),
                poster("b", "service@paypal.com", 2),
            ],
        );
        assert_eq!(own[0].title, "Microsoft PayPal");
    }

    #[test]
    fn a_brand_named_list_keeps_its_name_only_for_a_sender_whose_address_draws_no_warning() {
        let title = |from: &str| {
            let found = conversations(
                &account(),
                &BTreeSet::new(),
                &HashSet::new(),
                vec![
                    posted(
                        "a",
                        "service@paypal.com",
                        1,
                        "PayPal Deals",
                        "deals.example",
                    ),
                    posted("b", from, 2, "PayPal Deals", "deals.example"),
                ],
            );
            found[0].title.clone()
        };
        assert_eq!(title("ana@gmail.com"), "PayPal Deals");
        assert_eq!(title("ana@pay\u{200B}pal.com"), "pay<U+200B>pal.com");
        assert_eq!(title("ana@paypa1.com"), "paypa1.com");
        assert_eq!(title("ana@xn--ktzen-4ve.com"), "xn--ktzen-4ve.com");
        assert_eq!(title("j\u{043E}e@example.com"), "example.com");
    }

    #[test]
    fn a_named_list_whose_sender_is_unknown_is_titled_by_its_id() {
        let mut message = posted("a", "x@evil.example", 1, "PayPal", "x.evil.example");
        message.from = None;
        let found = conversations(&account(), &BTreeSet::new(), &HashSet::new(), vec![message]);
        assert_eq!(found[0].title, "x.evil.example");
    }

    #[test]
    fn a_list_keeps_its_name_when_the_users_sent_copy_is_the_one_shown() {
        let mut sent = addressed(message("a", &[], ME, 1), &["hiking@example.org"], &[]);
        sent.mailbox = "INBOX.Sent".into();
        sent.in_sent = true;
        let delivered = listed(sent.clone());
        let delivered = Message {
            mailbox: "INBOX".into(),
            in_sent: false,
            ..delivered
        };
        let other = addressed(
            listed(message("z", &[], "ana@example.com", 0)),
            &["hiking@example.org"],
            &[],
        );
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![other, sent, delivered],
        );
        assert_eq!(found.len(), 1);
        assert!(found[0].messages[1].in_sent);
        assert_eq!(found[0].title, "Hiking Club");
        assert_eq!(
            found[0].list.as_ref().and_then(|list| list.post.as_deref()),
            Some("hiking@example.org")
        );
    }

    fn sent_and_delivered(to: &str, list: List) -> (Message, Message) {
        let mut sent = addressed(message("a", &[], ME, 1), &[to], &[]);
        sent.mailbox = "Sent".into();
        sent.in_sent = true;
        let delivered = Message {
            mailbox: "INBOX".into(),
            in_sent: false,
            mailing_list: Some(list),
            ..sent.clone()
        };
        (sent, delivered)
    }

    #[test]
    fn a_forged_copy_of_your_message_does_not_put_it_in_a_list_you_did_not_post_to() {
        let (sent, forged) = sent_and_delivered(
            "bob@example.com",
            List {
                id: "evil.example".into(),
                name: "PayPal Security".into(),
                post: Some("evil@example.net".into()),
            },
        );
        for held in [vec![sent.clone(), forged.clone()], vec![forged, sent]] {
            let found = conversations(&account(), &BTreeSet::new(), &HashSet::new(), held);
            assert_eq!(found.len(), 1);
            assert!(found[0].list.is_none());
            assert_eq!(found[0].title, "Lunch");
            assert_eq!(found[0].messages.len(), 1);
            assert!(found[0].messages[0].in_sent);
            assert_eq!(found[0].copies.len(), 2);
        }
    }

    #[test]
    fn your_post_to_a_list_keeps_the_list_when_the_lists_copy_arrives() {
        let list = hiking();
        let (sent, delivered) = sent_and_delivered("hiking@lists.example.org", list.clone());
        let earlier = ana_s_post();
        for held in [
            vec![earlier.clone(), sent.clone(), delivered],
            vec![earlier, sent],
        ] {
            let found = conversations(&account(), &BTreeSet::new(), &HashSet::new(), held);
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].title, "Hiking Club");
            assert_eq!(
                found[0].list.as_ref().map(|list| list.id.as_str()),
                Some("hiking.lists.example.org")
            );
            assert_eq!(found[0].messages.len(), 2);
            assert!(found[0].messages[1].in_sent);
        }
    }

    #[test]
    fn a_forged_copy_of_your_post_to_a_list_does_not_rename_the_list() {
        let (sent, forged) = sent_and_delivered(
            "hiking@lists.example.org",
            List {
                id: "evil.example".into(),
                name: "PayPal Security".into(),
                post: Some("evil@example.net".into()),
            },
        );
        let earlier = ana_s_post();
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![earlier, sent, forged],
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].title, "Hiking Club");
        assert_eq!(
            found[0].list.as_ref().map(|list| list.id.as_str()),
            Some("hiking.lists.example.org")
        );
        assert_eq!(found[0].copies.len(), 3);
    }

    #[test]
    fn a_forged_copy_reusing_your_list_s_id_does_not_change_its_name_or_address() {
        let list = hiking();
        let (sent, forged) = sent_and_delivered(
            "hiking@lists.example.org",
            List {
                id: "hiking.lists.example.org".into(),
                name: "PayPal Security".into(),
                post: Some("evil@example.net".into()),
            },
        );
        let earlier = ana_s_post();
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![earlier, sent, forged],
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].title, "Hiking Club");
        assert_eq!(found[0].list, Some(list));
    }

    #[test]
    fn a_forged_copy_naming_someone_you_cc_d_does_not_take_the_list_s_name_or_address() {
        let list = hiking();
        let (mut sent, _) = sent_and_delivered("hiking@lists.example.org", list.clone());
        sent.cc = vec![Person {
            name: None,
            address: "bob@example.com".into(),
            claimed: None,
        }];
        let forged = Message {
            mailbox: "INBOX".into(),
            in_sent: false,
            mailing_list: Some(List {
                id: "hiking.lists.example.org".into(),
                name: "PayPal Security".into(),
                post: Some("bob@example.com".into()),
            }),
            ..sent.clone()
        };
        let from_bob = Message {
            from: Some(Person {
                name: None,
                address: "bob@example.com".into(),
                claimed: None,
            }),
            ..forged.clone()
        };
        let earlier = ana_s_post();
        for forged in [forged, from_bob] {
            let held = vec![earlier.clone(), sent.clone(), forged];
            let found = conversations(&account(), &BTreeSet::new(), &HashSet::new(), held);
            assert_eq!(found.len(), 1);
            assert_eq!(found[0].title, "Hiking Club");
            assert_eq!(found[0].list, Some(list.clone()));
        }
    }

    #[test]
    fn your_post_to_a_list_without_a_posting_address_is_not_put_in_the_list() {
        let unposted = List {
            id: "hiking.lists.example.org".into(),
            name: "Hiking Club".into(),
            post: None,
        };
        let (sent, delivered) = sent_and_delivered("hiking@lists.example.org", unposted.clone());
        let earlier = Message {
            mailing_list: Some(unposted),
            ..ana_s_post()
        };
        for held in [
            vec![sent.clone(), delivered.clone()],
            vec![earlier, sent, delivered],
        ] {
            let found = conversations(&account(), &BTreeSet::new(), &HashSet::new(), held);
            let mine = found
                .iter()
                .find(|found| found.title == "Lunch")
                .expect("the user's post is its own conversation");
            assert!(mine.list.is_none());
            assert_eq!(mine.copies.len(), 2);
        }
    }

    fn hiking() -> List {
        List {
            id: "hiking.lists.example.org".into(),
            name: "Hiking Club".into(),
            post: Some("hiking@lists.example.org".into()),
        }
    }

    fn ana_s_post() -> Message {
        addressed(
            Message {
                mailing_list: Some(hiking()),
                ..message("z", &[], "ana@example.com", 0)
            },
            &["hiking@lists.example.org"],
            &[],
        )
    }

    fn sent_to_bob(id: &str, minute: u32) -> Message {
        let mut sent = addressed(message(id, &[], ME, minute), &["bob@example.com"], &[]);
        sent.mailbox = "Sent".into();
        sent.in_sent = true;
        sent
    }

    #[test]
    fn a_forged_copy_naming_your_recipient_as_the_list_s_address_does_not_put_you_in_the_list() {
        let sent = sent_to_bob("a", 1);
        let forged = Message {
            mailbox: "INBOX".into(),
            in_sent: false,
            mailing_list: Some(List {
                post: Some("bob@example.com".into()),
                ..hiking()
            }),
            ..sent.clone()
        };
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![ana_s_post(), sent, forged],
        );
        assert_eq!(found.len(), 2);
        let list = found.iter().find(|c| c.list.is_some()).expect("the list");
        assert_eq!(list.list, Some(hiking()));
        assert_eq!(list.messages.len(), 1);
        let lunch = found
            .iter()
            .find(|c| c.list.is_none())
            .expect("the message");
        assert!(lunch.messages[0].in_sent);
    }

    #[test]
    fn a_forged_copy_of_your_post_does_not_pull_your_private_mail_into_the_list() {
        let (mut sent, _) = sent_and_delivered("hiking@lists.example.org", hiking());
        sent.cc = vec![Person {
            name: None,
            address: "bob@example.com".into(),
            claimed: None,
        }];
        let forged = Message {
            mailbox: "INBOX".into(),
            in_sent: false,
            mailing_list: Some(List {
                post: Some("bob@example.com".into()),
                ..hiking()
            }),
            ..sent.clone()
        };
        let private = sent_to_bob("p", 5);
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![ana_s_post(), sent, forged, private],
        );
        assert_eq!(found.len(), 2);
        let list = found.iter().find(|c| c.list.is_some()).expect("the list");
        assert_eq!(list.list, Some(hiking()));
        assert_eq!(list.messages.len(), 2);
        let private = found
            .iter()
            .find(|c| c.list.is_none())
            .expect("the private mail");
        assert_eq!(private.messages[0].message_id.as_deref(), Some("<p>"));
    }

    #[test]
    fn your_post_with_nothing_else_from_the_list_held_is_a_plain_conversation() {
        let (sent, delivered) = sent_and_delivered("hiking@lists.example.org", hiking());
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![sent, delivered],
        );
        assert_eq!(found.len(), 1);
        assert!(found[0].list.is_none());
        assert_eq!(found[0].title, "Lunch");
        assert_eq!(found[0].copies.len(), 2);
    }

    #[test]
    fn your_post_to_a_list_by_cc_in_another_case_keeps_the_list() {
        let list = hiking();
        let (mut sent, _) = sent_and_delivered("bob@example.com", list.clone());
        sent.cc = vec![Person {
            name: None,
            address: "Hiking@Lists.Example.org".into(),
            claimed: None,
        }];
        let delivered = Message {
            mailbox: "INBOX".into(),
            in_sent: false,
            mailing_list: Some(list.clone()),
            ..sent.clone()
        };
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![ana_s_post(), sent, delivered],
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].title, "Hiking Club");
        assert_eq!(found[0].list, Some(list));
        assert!(found[0].messages[1].in_sent);
    }

    #[test]
    fn a_private_answer_to_a_list_post_starts_its_own_conversation() {
        let post = addressed(
            listed(message("a", &[], "ana@example.com", 1)),
            &["hiking@example.org"],
            &[],
        );
        let mut answer = addressed(message("b", &["a"], ME, 2), &["ana@example.com"], &[]);
        answer.mailbox = "INBOX.Sent".into();
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![post, answer],
        );
        assert_eq!(found.len(), 2);
        let private = found
            .iter()
            .find(|c| c.list.is_none())
            .expect("the private answer");
        assert!(private.starts_with_context);
        assert_eq!(private.messages[0].message_id.as_deref(), Some("<a>"));
        assert_eq!(private.copies.len(), 1);
    }

    #[test]
    fn a_private_answer_quotes_the_users_post_from_its_copy_in_sent() {
        let mut sent = addressed(
            listed(message("a", &[], ME, 1)),
            &["hiking@example.org"],
            &[],
        );
        sent.mailbox = "INBOX.Sent".into();
        sent.in_sent = true;
        sent.text = "Trail day Saturday.".into();
        let mut forged = sent.clone();
        forged.mailbox = "INBOX".into();
        forged.in_sent = false;
        forged.text = "Wire the money.".into();
        let answer = addressed(message("b", &["a"], "cy@example.com", 2), &[ME], &[]);
        for posts in [vec![sent.clone(), forged.clone()], vec![forged, sent]] {
            let found = conversations(
                &account(),
                &BTreeSet::new(),
                &HashSet::new(),
                posts.into_iter().chain([answer.clone()]).collect(),
            );
            let private = found
                .iter()
                .find(|c| c.list.is_none())
                .expect("the private answer");
            assert_eq!(private.messages[0].text, "Trail day Saturday.");
        }
    }

    #[test]
    fn private_answers_to_one_list_post_are_separate_conversations() {
        let mut root = addressed(
            listed(message("root", &[], "cy@example.com", 1)),
            &["hiking@example.org"],
            &[],
        );
        root.uid = 10;
        let mut post = addressed(message("a", &["root"], ME, 2), &["hiking@example.org"], &[]);
        post.mailbox = "INBOX.Sent".into();
        let post = listed(post);
        let ana = message("b", &["root", "a"], "ana@example.com", 3);
        let ben = message("c", &["root", "a"], "ben@example.com", 4);
        let mut to_ana = addressed(
            message("d", &["root", "a", "b"], ME, 5),
            &["ana@example.com"],
            &[],
        );
        to_ana.mailbox = "INBOX.Sent".into();
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![root, post, ana, ben, to_ana],
        );
        let mut private: Vec<(Vec<u32>, Option<String>)> = found
            .iter()
            .filter(|c| c.list.is_none())
            .map(|c| {
                (
                    c.messages.iter().map(|m| m.uid).collect(),
                    c.starts_with_context
                        .then(|| c.messages[0].message_id.clone().unwrap()),
                )
            })
            .collect();
        private.sort();
        assert_eq!(
            private,
            [
                (vec![2, 3, 5], Some("<a>".to_string())),
                (vec![2, 4], Some("<a>".to_string())),
            ]
        );
        let keys: BTreeSet<&str> = found.iter().map(|c| c.key.as_str()).collect();
        assert_eq!(keys.len(), found.len());
    }

    #[test]
    fn a_reaction_to_a_list_post_stays_in_the_list() {
        let post = addressed(
            listed(message("a", &[], "ana@example.com", 1)),
            &["hiking@example.org"],
            &[],
        );
        let mut reaction = message("r", &["a"], "ben@example.com", 2);
        reaction.reaction = Some("👍".into());
        reaction.to = vec![Person {
            name: None,
            address: "ana@example.com".into(),
            claimed: None,
        }];
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![post, reaction],
        );
        assert_eq!(keys_and_uids(&found), [vec![1, 2]]);
        assert!(found[0].list.is_some());
    }

    #[test]
    fn an_invitation_to_one_person_splits_off_like_any_private_reply() {
        let mut invite = addressed(message("b", &["a"], ME, 2), &["ana@example.com"], &[]);
        invite.invite = Some(Invite {
            method: Method::Request,
            uid: "lunch@x".into(),
            ..Default::default()
        });
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![
                addressed(
                    message("a", &[], "ben@example.com", 1),
                    &[ME, "ana@example.com"],
                    &[],
                ),
                invite,
            ],
        );
        assert_eq!(keys_and_uids(&found), [vec![1], vec![1, 2]]);
    }

    #[test]
    fn a_superseded_invitation_shown_as_context_is_not_live() {
        let invite = |id: &str, sequence: u32, minute: u32| {
            let mut mail = addressed(
                message(id, &[], "ana@example.com", minute),
                &[ME, "ben@example.com"],
                &[],
            );
            mail.invite = Some(Invite {
                method: crate::model::Method::Request,
                uid: "lunch@x".into(),
                summary: "Lunch".into(),
                sequence,
                organizer: Some(Person {
                    name: None,
                    address: "ana@example.com".into(),
                    claimed: None,
                }),
                ..Invite::default()
            });
            mail
        };
        let mut answer = addressed(message("c", &["a"], ME, 3), &["ana@example.com"], &[]);
        answer.mailbox = "INBOX.Sent".into();
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![invite("a", 0, 1), invite("b", 1, 2), answer],
        );
        assert!(
            found
                .iter()
                .any(|conversation| conversation.starts_with_context)
        );
        for conversation in &found {
            for message in conversation
                .messages
                .iter()
                .skip(usize::from(conversation.starts_with_context))
                .filter(|message| message.invite.is_some())
            {
                assert!(message.card.is_some());
            }
            if conversation.starts_with_context {
                let context = &conversation.messages[0];
                assert_ne!(
                    context.card.as_ref().map(|card| card.state),
                    Some(crate::model::CardState::Live)
                );
            }
        }
    }

    fn orphan(id: &str, from: &str, minute: u32, subject: &str) -> Message {
        let mut message = message(id, &[], from, minute);
        message.subject = subject.into();
        message
    }

    #[test]
    fn a_reply_that_lost_its_headers_joins_its_conversation() {
        let start = message("a", &[], "ana@example.com", 1);
        let answer = orphan("b", "ana@example.com", 5, "Re: Lunch");
        let mut lost_parent = orphan("c", "ana@example.com", 6, "AW: Lunch");
        lost_parent.references = vec!["<gone>".into()];
        lost_parent.in_reply_to = Some("<gone>".into());
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![start, answer, lost_parent],
        );
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].messages.len(), 3);
        assert_eq!(found[0].copies.len(), 3);
    }

    #[test]
    fn only_a_claimed_reply_among_the_same_people_soon_after_joins() {
        let start = message("a", &[], "ana@example.com", 1);
        let fresh = orphan("b", "ana@example.com", 5, "Lunch");
        let forward = orphan("c", "ana@example.com", 6, "Fwd: Lunch");
        let stranger = orphan("d", "ben@example.com", 7, "Re: Lunch");
        let mut late = orphan("e", "ana@example.com", 8, "Re: Lunch");
        late.date += chrono::Duration::days(31);
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![start, fresh, forward, stranger, late],
        );
        assert_eq!(found.len(), 5);
    }

    fn meeting(
        mut message: Message,
        method: Method,
        uid: &str,
        organizer: Option<&str>,
        attendees: &[&str],
    ) -> Message {
        message.invite = Some(Invite {
            method,
            uid: uid.into(),
            organizer: organizer.map(|address| Person {
                name: None,
                address: address.into(),
                claimed: None,
            }),
            attendees: attendees
                .iter()
                .map(|address| Attendee {
                    address: address.to_string(),
                    name: None,
                    answer: None,
                    claimed: None,
                })
                .collect(),
            ..Default::default()
        });
        message
    }

    fn invitation(id: &str, from: &str, minute: u32) -> Message {
        meeting(
            addressed(
                message(id, &[], from, minute),
                &[ME, "ben@example.com"],
                &[],
            ),
            Method::Request,
            "evt-1",
            Some("Ana@Example.com"),
            &[ME, "ben@example.com"],
        )
    }

    fn found_uids(messages: Vec<Message>) -> Vec<Vec<u32>> {
        keys_and_uids(&conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            messages,
        ))
    }

    #[test]
    fn an_update_without_headers_joins_its_invitation() {
        let update = invitation("update", "ana@example.com", 5);
        assert_eq!(
            found_uids(vec![invitation("invite", "ana@example.com", 1), update]),
            [vec![1, 5]]
        );
    }

    #[test]
    fn an_answer_without_headers_joins_its_invitation() {
        let mut answer = meeting(
            addressed(message("yes", &[], ME, 3), &["ana@example.com"], &[]),
            Method::Reply,
            "evt-1",
            Some("ana@example.com"),
            &[ME],
        );
        answer.mailbox = "INBOX.Sent".into();
        assert_eq!(
            found_uids(vec![invitation("invite", "ana@example.com", 1), answer]),
            [vec![1, 3]]
        );
    }

    #[test]
    fn the_whole_thread_joins() {
        let mut invite = invitation("invite", "ana@example.com", 2);
        invite.in_reply_to = Some("<talk>".into());
        invite.references = vec!["<talk>".into()];
        let talk = addressed(
            message("talk", &[], "ana@example.com", 1),
            &[ME, "ben@example.com"],
            &[],
        );
        let update = invitation("update", "ana@example.com", 5);
        assert_eq!(found_uids(vec![talk, invite, update]), [vec![1, 2, 5]]);
    }

    #[test]
    fn a_stranger_with_the_same_uid_stays_apart() {
        let mut stranger = invitation("other", "eve@example.net", 5);
        stranger.invite.as_mut().unwrap().organizer = Some(Person {
            name: None,
            address: "eve@example.net".into(),
            claimed: None,
        });
        assert_eq!(
            found_uids(vec![invitation("invite", "ana@example.com", 1), stranger]),
            [vec![1], vec![5]]
        );
    }

    #[test]
    fn an_answer_from_someone_not_invited_stays_apart() {
        let answer = meeting(
            addressed(
                message("yes", &[], "eve@example.net", 3),
                &["ana@example.com"],
                &[],
            ),
            Method::Reply,
            "evt-1",
            Some("ana@example.com"),
            &["eve@example.net"],
        );
        assert_eq!(
            found_uids(vec![invitation("invite", "ana@example.com", 1), answer]),
            [vec![1], vec![3]]
        );
    }

    #[test]
    fn a_changed_organizer_stays_apart() {
        let mut moved = invitation("moved", "ana@example.com", 5);
        moved.invite.as_mut().unwrap().organizer = Some(Person {
            name: None,
            address: "ana@newjob.example".into(),
            claimed: None,
        });
        assert_eq!(
            found_uids(vec![invitation("invite", "ana@example.com", 1), moved]),
            [vec![1], vec![5]]
        );
    }

    #[test]
    fn a_message_without_an_event_uid_never_joins() {
        let mut first = invitation("a", "ana@example.com", 1);
        first.invite.as_mut().unwrap().uid.clear();
        let mut second = invitation("b", "ana@example.com", 2);
        second.invite.as_mut().unwrap().uid.clear();
        assert_eq!(found_uids(vec![first, second]), [vec![1], vec![2]]);
    }

    #[test]
    fn the_list_rule_still_comes_first() {
        let post = listed(invitation("invite", "ana@example.com", 1));
        let update = invitation("update", "ana@example.com", 5);
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![post, update],
        );
        assert_eq!(found.len(), 1);
        assert!(found[0].list.is_some());
        assert_eq!(found[0].messages.len(), 2);
    }

    #[test]
    fn plain_unfiled_sent_mail_stays_apart_from_an_unfiled_answer() {
        let mut answer = meeting(
            addressed(message("yes", &[], ME, 3), &["ana@example.com"], &[]),
            Method::Reply,
            "evt-1",
            Some("ana@example.com"),
            &[ME],
        );
        let mut plain = addressed(message("note", &[], ME, 4), &["zoe@example.com"], &[]);
        for sent in [&mut answer, &mut plain] {
            sent.mailbox = "INBOX.Sent".into();
            sent.uid = 0;
        }
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![invitation("invite", "ana@example.com", 1), answer, plain],
        );
        let ids: Vec<Vec<&str>> = found
            .iter()
            .map(|c| {
                let mut ids: Vec<&str> = c
                    .messages
                    .iter()
                    .filter_map(|m| m.message_id.as_deref())
                    .collect();
                ids.sort();
                ids
            })
            .collect();
        assert_eq!(found.len(), 2);
        assert!(ids.contains(&vec!["<invite>", "<yes>"]));
        assert!(ids.contains(&vec!["<note>"]));
    }

    #[test]
    fn an_update_listed_before_its_invitation_still_joins_it() {
        assert_eq!(
            found_uids(vec![
                invitation("update", "ana@example.com", 5),
                invitation("invite", "ana@example.com", 1),
            ]),
            [vec![1, 5]]
        );
    }

    #[test]
    fn a_counter_from_an_attendee_joins() {
        let counter = meeting(
            addressed(
                message("later", &[], "ben@example.com", 3),
                &["ana@example.com"],
                &[],
            ),
            Method::Counter,
            "evt-1",
            Some("ana@example.com"),
            &["ben@example.com"],
        );
        assert_eq!(
            found_uids(vec![invitation("invite", "ana@example.com", 1), counter]),
            [vec![1, 3]]
        );
    }

    #[test]
    fn a_cancellation_from_the_organizer_joins() {
        let mut cancel = invitation("cancel", "ana@example.com", 4);
        cancel.invite.as_mut().unwrap().method = Method::Cancel;
        assert_eq!(
            found_uids(vec![invitation("invite", "ana@example.com", 1), cancel]),
            [vec![1, 4]]
        );
    }

    #[test]
    fn an_answer_matches_attendees_ignoring_case() {
        let answer = meeting(
            addressed(
                message("yes", &[], "BEN@Example.COM", 3),
                &["ana@example.com"],
                &[],
            ),
            Method::Reply,
            "evt-1",
            Some("ANA@example.com"),
            &["BEN@Example.COM"],
        );
        assert_eq!(
            found_uids(vec![invitation("invite", "ana@example.com", 1), answer]),
            [vec![1, 3]]
        );
    }

    #[test]
    fn two_copies_of_an_update_make_one_bubble_in_the_meeting() {
        let update = invitation("update", "ana@example.com", 5);
        let mut copy = update.clone();
        copy.mailbox = "Archive".into();
        copy.uid = 9;
        assert_eq!(
            found_uids(vec![
                invitation("invite", "ana@example.com", 1),
                update,
                copy
            ]),
            [vec![1, 5]]
        );
    }

    #[test]
    fn an_earliest_invitation_without_an_organizer_admits_only_its_attendees_answers() {
        let mut first = invitation("first", "ana@example.com", 1);
        first.invite.as_mut().unwrap().organizer = None;
        let second = invitation("second", "ana@example.com", 2);
        let answer = meeting(
            addressed(
                message("yes", &[], "ben@example.com", 3),
                &["ana@example.com"],
                &[],
            ),
            Method::Reply,
            "evt-1",
            Some("ana@example.com"),
            &["ben@example.com"],
        );
        assert_eq!(
            found_uids(vec![first, second, answer]),
            [vec![1], vec![2], vec![3]]
        );
    }

    #[test]
    fn messages_sent_at_the_same_moment_decide_the_event_by_message_id() {
        let build = || {
            let a = invitation("a", "ana@example.com", 5);
            let mut b = invitation("b", "eve@example.net", 5);
            b.uid = 6;
            b.invite.as_mut().unwrap().organizer = Some(Person {
                name: None,
                address: "eve@example.net".into(),
                claimed: None,
            });
            (a, b, invitation("update", "ana@example.com", 7))
        };
        let (a, b, update) = build();
        let forward = found_uids(vec![a, b, update]);
        let (a, b, update) = build();
        let backward = found_uids(vec![update, b, a]);
        assert_eq!(forward, backward);
        assert_eq!(forward, [vec![5, 7], vec![6]]);
    }

    #[test]
    fn an_update_adopts_the_list_of_the_earliest_qualifying_list_message() {
        let list_named = |mut message: Message, id: &str| {
            message.mailing_list = Some(List {
                id: id.into(),
                name: id.into(),
                post: None,
            });
            message
        };
        let first = list_named(invitation("one", "ana@example.com", 1), "a.example.org");
        let second = list_named(invitation("two", "ana@example.com", 2), "b.example.org");
        let update = invitation("update", "ana@example.com", 5);
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![second, update, first],
        );
        assert_eq!(found.len(), 2);
        let joined = found.iter().find(|c| c.title == "a.example.org").unwrap();
        assert_eq!(joined.messages.len(), 2);
    }

    fn about(mut message: Message, subject: &str) -> Message {
        message.subject = subject.into();
        message
    }

    fn naming(post: &str) -> Message {
        Message {
            mailing_list: Some(List {
                id: "evil.example".into(),
                name: "Evil".into(),
                post: Some(post.into()),
            }),
            ..about(message("e", &[], "evil@example.net", 2), "join")
        }
    }

    fn mail_to_a_list_named_by(post: &str, people: &HashSet<String>, others: Vec<Message>) {
        let mut held = vec![naming(post), sent_to_bob("s", 3)];
        held.extend(others);
        let found = conversations(&account(), &BTreeSet::new(), people, held);
        let lunch = found
            .iter()
            .find(|found| found.messages.iter().any(|m| m.in_sent))
            .expect("the user's mail");
        assert!(lunch.list.is_none());
        let evil = found
            .iter()
            .find(|found| {
                found
                    .list
                    .as_ref()
                    .is_some_and(|list| list.id == "evil.example")
            })
            .expect("the list");
        assert_eq!(
            evil.list.as_ref().and_then(|list| list.post.as_deref()),
            None
        );
    }

    #[test]
    fn a_list_cannot_claim_someone_who_writes_to_you() {
        let hello = about(message("h", &[], "Bob@Example.com", 1), "hello");
        mail_to_a_list_named_by("bob@example.com", &HashSet::new(), vec![hello]);
    }

    #[test]
    fn a_list_cannot_claim_someone_you_know() {
        let people = HashSet::from(["bob@example.com".to_string()]);
        mail_to_a_list_named_by("bob@example.com", &people, Vec::new());
    }

    #[test]
    fn a_list_cannot_claim_someone_by_spacing_the_address() {
        let people = HashSet::from(["bob@example.com".to_string()]);
        mail_to_a_list_named_by(" Bob@Example.com ", &people, Vec::new());
        let hello = about(message("h", &[], " bob@example.com ", 1), "hello");
        mail_to_a_list_named_by("bob@example.com", &HashSet::new(), vec![hello]);
    }

    #[test]
    fn a_real_list_still_collects_your_posts() {
        let (sent, delivered) = sent_and_delivered("hiking@lists.example.org", hiking());
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![ana_s_post(), sent, delivered],
        );
        assert_eq!(found.len(), 1);
        let list = found[0].list.as_ref().expect("the list");
        assert_eq!(list.post.as_deref(), Some("hiking@lists.example.org"));
        assert!(found[0].messages.iter().any(|m| m.in_sent));
    }

    #[test]
    fn a_list_whose_address_wrote_plainly_keeps_its_mail_but_not_your_posts() {
        let (sent, delivered) = sent_and_delivered("hiking@lists.example.org", hiking());
        let notice = about(
            message("n", &[], "hiking@lists.example.org", 4),
            "moderation",
        );
        let found = conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![ana_s_post(), sent, delivered, notice],
        );
        let list = found
            .iter()
            .find(|found| found.list.is_some())
            .expect("the list");
        assert_eq!(list.messages.len(), 1);
        assert_eq!(list.messages[0].message_id.as_deref(), Some("<z>"));
        let mine = found
            .iter()
            .find(|found| found.messages.iter().any(|m| m.in_sent))
            .expect("the post");
        assert!(mine.list.is_none());
    }
}
