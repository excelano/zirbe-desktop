// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::ops::Range;

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

use crate::model::{Conversation, Message, Person};

pub fn fold(text: &str) -> String {
    text.nfd()
        .filter(|c| !is_combining_mark(*c))
        .flat_map(char::to_lowercase)
        .collect()
}

fn words(text: &str) -> impl Iterator<Item = &str> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|word| !word.is_empty())
}

pub struct Query {
    terms: Vec<String>,
}

impl Query {
    pub fn new(text: &str) -> Query {
        let folded = fold(text);
        Query {
            terms: words(&folded).map(str::to_string).collect(),
        }
    }

    pub fn is_empty(&self) -> bool {
        self.terms.is_empty()
    }

    /// The query as the index of older mail reads it, over text `indexed` made.
    pub(crate) fn expression(&self) -> String {
        self.terms
            .iter()
            .map(|term| format!("\"{term}\"*"))
            .collect::<Vec<_>>()
            .join(" ")
    }

    /// Where the words of a text that begin with one of the terms are, in bytes.
    pub fn places(&self, text: &str) -> Vec<Range<usize>> {
        let in_word = |c: char| c.is_alphanumeric() || is_combining_mark(c);
        let mut places = Vec::new();
        let mut rest = 0;
        while let Some(start) = text[rest..].find(in_word).map(|at| rest + at) {
            let end = text[start..]
                .find(|c| !in_word(c))
                .map_or(text.len(), |length| start + length);
            let word = fold(&text[start..end]);
            if self.terms.iter().any(|term| word.starts_with(term)) {
                places.push(start..end);
            }
            rest = end;
        }
        places
    }

    pub fn matches_text(&self, text: &str) -> bool {
        let folded = fold(text);
        let found: Vec<&str> = words(&folded).collect();
        self.terms
            .iter()
            .all(|term| found.iter().any(|word| word.starts_with(term.as_str())))
    }

    pub fn matches_message(&self, message: &Message) -> bool {
        self.matches_text(&searchable(message))
    }

    pub fn matches_page(&self, message: &Message, page: &str) -> bool {
        self.matches_text(&format!("{} {page}", searchable(message)))
    }

    pub fn matches(&self, conversation: &Conversation) -> bool {
        let mut text = conversation.title.clone();
        for person in &conversation.members {
            push_person(&mut text, person);
        }
        for message in conversation.own_messages() {
            text.push(' ');
            text.push_str(&searchable(message));
        }
        self.matches_text(&text)
    }
}

pub(crate) fn indexed(message: &Message) -> String {
    let mut text = searchable(message);
    for person in message.to.iter().chain(&message.cc) {
        push_person(&mut text, person);
    }
    words(&fold(&text)).collect::<Vec<_>>().join(" ")
}

fn searchable(message: &Message) -> String {
    let mut text = message.subject.clone();
    if let Some(from) = &message.from {
        push_person(&mut text, from);
    }
    text.push(' ');
    text.push_str(&message.text);
    if let Some(transcript) = &message.transcript {
        text.push(' ');
        text.push_str(transcript);
    }
    for name in &message.attachments {
        text.push(' ');
        text.push_str(name);
    }
    text
}

fn push_person(text: &mut String, person: &Person) {
    for part in [&person.name, &person.claimed].into_iter().flatten() {
        text.push(' ');
        text.push_str(part);
    }
    text.push(' ');
    text.push_str(&person.address);
}

#[cfg(test)]
mod tests {
    use super::Query;
    use crate::thread::tests::{account, message};
    use std::collections::{BTreeSet, HashSet};

    #[test]
    fn a_private_reply_is_searched_without_the_message_above_it() {
        let mut post = message("a", &[], "ana@example.com", 1);
        post.to.push(crate::model::Person {
            name: None,
            address: "ben@example.com".into(),
            claimed: None,
        });
        post.text = "Fondue on Friday".into();
        let mut answer = message("b", &["a"], "ben@example.com", 2);
        answer.text = "Picnic instead".into();
        let found = crate::thread::conversations(
            &account(),
            &BTreeSet::new(),
            &HashSet::new(),
            vec![post, answer],
        );
        let private = found
            .iter()
            .find(|c| c.starts_with_context)
            .expect("a private reply");
        assert!(Query::new("picnic").matches(private));
        assert!(!Query::new("fondue").matches(private));
    }

    #[test]
    fn a_sender_is_found_by_the_name_it_gives() {
        let mut post = message("a", &[], "docs.signing@gmail.com", 1);
        if let Some(from) = &mut post.from {
            from.claimed = Some("DocuSign".into());
        }
        let mut found =
            crate::thread::conversations(&account(), &BTreeSet::new(), &HashSet::new(), vec![post]);
        assert!(Query::new("docusign").matches_message(&found[0].messages[0]));
        found[0].messages[0].from.as_mut().unwrap().claimed = None;
        for member in &mut found[0].members {
            member.claimed = Some("DocuSign".into());
        }
        assert!(Query::new("docusign").matches(&found[0]));
    }

    #[test]
    fn places_the_words_that_begin_with_a_term() {
        let text = "Snow, snowfall and cafe\u{301}s; unsnowed.";
        let found: Vec<&str> = Query::new("snow café")
            .places(text)
            .into_iter()
            .map(|place| &text[place])
            .collect();
        assert_eq!(found, ["Snow", "snowfall", "cafe\u{301}s"]);
        assert!(Query::new("").places(text).is_empty());
    }

    #[test]
    fn matches_whole_words_and_word_starts_ignoring_case_and_accents() {
        let text = "Thanks, Zoë: the Café menu for Grüße is attached.";
        assert!(Query::new("zoe").matches_text(text));
        assert!(Query::new("CAFE men").matches_text(text));
        assert!(!Query::new("grusse").matches_text(text));
        assert!(Query::new("gru").matches_text(text));
        assert!(!Query::new("enu").matches_text(text));
        assert!(!Query::new("menu invoice").matches_text(text));
    }
}
