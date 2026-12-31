// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use eframe::egui::{Button, RichText, Ui};
use zirbe_store::{Conversation, Kind, Message};

use crate::media;
use crate::palette::Palette;
use crate::settings::Settings;

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Seen {
    #[default]
    Any,
    Unread,
    Read,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Body {
    #[default]
    Any,
    Plain,
    Html,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum Sender {
    #[default]
    Any,
    People,
    Lists,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Filter {
    pub seen: Seen,
    pub body: Body,
    pub sender: Sender,
    pub flagged: bool,
    pub attachments: bool,
    pub text: bool,
    pub voice: bool,
    pub video: bool,
}

#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub enum View {
    #[default]
    Known,
    Unknown,
}

impl View {
    pub fn of(conversation: &Conversation) -> View {
        if conversation.known {
            View::Known
        } else {
            View::Unknown
        }
    }
}

pub fn shows(
    conversation: &Conversation,
    view: View,
    settings: &Settings,
    searching: bool,
) -> bool {
    settings.show_all_senders || searching || View::of(conversation) == view
}

fn is_text_message(message: &Message) -> bool {
    (message.kinds.contains(&Kind::PlainText) || message.kinds.contains(&Kind::FormattedText))
        && !message.designed
        && !message.list
}

impl Filter {
    pub fn active(&self) -> bool {
        *self != Filter::default()
    }

    pub fn only_unread(&self) -> bool {
        *self
            == Filter {
                seen: Seen::Unread,
                ..Filter::default()
            }
    }

    pub fn admits(&self, conversation: &Conversation) -> bool {
        let messages = conversation.own_messages();
        let any = |test: fn(&Message) -> bool| messages.iter().any(test);
        let seen = match self.seen {
            Seen::Any => true,
            Seen::Unread => conversation.unread > 0,
            Seen::Read => conversation.unread == 0,
        };
        let body = match self.body {
            Body::Any => true,
            Body::Plain => !any(|message| message.html),
            Body::Html => any(|message| message.html),
        };
        let sender = match self.sender {
            Sender::Any => true,
            Sender::People => !any(|message| message.list),
            Sender::Lists => any(|message| message.list),
        };
        seen && body
            && sender
            && (!self.flagged || conversation.flagged)
            && (!self.attachments || any(|message| !message.shown_attachments().is_empty()))
            && (!self.text || any(is_text_message))
            && (!self.voice || media::carries(conversation, media::is_audio))
            && (!self.video || media::carries(conversation, media::is_video))
    }

    pub fn empty_text(&self, known_view: bool, in_unknown: bool) -> String {
        let base = if self.only_unread() {
            "You're all caught up"
        } else if self.active() {
            "Nothing here matches the filter"
        } else if known_view {
            "No conversations from known senders"
        } else {
            "No conversations here"
        };
        if known_view && in_unknown {
            format!("{base}. Some are in Unknown.")
        } else {
            base.into()
        }
    }

    pub fn summary(&self) -> String {
        let mut parts = Vec::new();
        match self.seen {
            Seen::Any => {}
            Seen::Unread => parts.push("unread"),
            Seen::Read => parts.push("read"),
        }
        match self.body {
            Body::Any => {}
            Body::Plain => parts.push("plain text"),
            Body::Html => parts.push("HTML"),
        }
        match self.sender {
            Sender::Any => {}
            Sender::People => parts.push("from people"),
            Sender::Lists => parts.push("from mailing lists"),
        }
        if self.flagged {
            parts.push("flagged");
        }
        if self.attachments {
            parts.push("with attachments");
        }
        if self.text {
            parts.push("text messages");
        }
        if self.voice {
            parts.push("with voice messages");
        }
        if self.video {
            parts.push("with video");
        }
        if parts.is_empty() {
            "Filter the list".into()
        } else {
            format!("Showing {}", parts.join(", "))
        }
    }

    pub fn menu(&mut self, ui: &mut Ui, palette: &Palette) {
        ui.set_min_width(200.0);
        let heading = |ui: &mut Ui, text: &str| {
            ui.label(RichText::new(text).size(11.5).color(palette.secondary));
        };
        heading(ui, "Read");
        ui.radio_value(&mut self.seen, Seen::Any, "All");
        ui.radio_value(&mut self.seen, Seen::Unread, "Unread");
        ui.radio_value(&mut self.seen, Seen::Read, "Read");
        ui.separator();
        heading(ui, "Format");
        ui.radio_value(&mut self.body, Body::Any, "All");
        ui.radio_value(&mut self.body, Body::Plain, "Plain text");
        ui.radio_value(&mut self.body, Body::Html, "HTML");
        ui.separator();
        heading(ui, "Sender");
        ui.radio_value(&mut self.sender, Sender::Any, "All");
        ui.radio_value(&mut self.sender, Sender::People, "People");
        ui.radio_value(&mut self.sender, Sender::Lists, "Mailing lists");
        ui.separator();
        ui.checkbox(&mut self.flagged, "Flagged");
        ui.checkbox(&mut self.attachments, "Has attachments");
        ui.checkbox(&mut self.text, "Text messages");
        ui.checkbox(&mut self.voice, "Voice messages");
        ui.checkbox(&mut self.video, "Video messages");
        ui.separator();
        if ui
            .add_enabled(self.active(), Button::new("Clear Filter"))
            .clicked()
        {
            *self = Filter::default();
            ui.close();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Utc;
    use zirbe_store::{Alert, Kind, Person};

    fn message(from: &str, html: bool, list: bool) -> Message {
        Message {
            junk_tokens: Vec::new(),
            receipt: None,
            arrived: None,
            mailbox: "INBOX".into(),
            uid: 1,
            message_id: None,
            in_reply_to: None,
            references: Vec::new(),
            from: Some(Person {
                name: None,
                address: from.into(),
                claimed: None,
            }),
            to: Vec::new(),
            cc: Vec::new(),
            reply_to: Vec::new(),
            subject: "Hi".into(),
            date: Utc::now(),
            text: String::new(),
            quoted: false,
            signature: None,
            transcript: None,
            attachments: Vec::new(),
            attachment_types: Vec::new(),
            calendar_files: Vec::new(),
            seen: true,
            partial: false,
            html,
            list,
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

    fn conversation(messages: Vec<Message>, unread: usize) -> Conversation {
        Conversation {
            key: "key".into(),
            account: "me@example.com".into(),
            title: "Hi".into(),
            list: None,
            members: Vec::new(),
            messages,
            starts_with_context: false,
            unread,
            in_inbox: true,
            flagged: false,
            pinned: false,
            alert: Alert::Default,
            known: false,
            likely_junk: false,
            copies: Vec::new(),
        }
    }

    #[test]
    fn an_empty_known_view_says_why_and_points_to_unknown() {
        let unread = Filter {
            seen: Seen::Unread,
            ..Filter::default()
        };
        let flagged = Filter {
            flagged: true,
            ..Filter::default()
        };
        let none = Filter::default();
        assert_eq!(
            unread.empty_text(true, true),
            "You're all caught up. Some are in Unknown."
        );
        assert_eq!(
            flagged.empty_text(true, true),
            "Nothing here matches the filter. Some are in Unknown."
        );
        assert_eq!(
            none.empty_text(true, true),
            "No conversations from known senders. Some are in Unknown."
        );
        assert_eq!(
            none.empty_text(true, false),
            "No conversations from known senders"
        );
        assert_eq!(none.empty_text(false, false), "No conversations here");
        assert_eq!(unread.empty_text(false, false), "You're all caught up");
    }

    #[test]
    fn known_shows_known_conversations_and_unknown_the_rest() {
        let settings = Settings::default();
        let mut known = conversation(vec![message("ana@example.com", false, false)], 0);
        known.known = true;
        let stranger = conversation(vec![message("bo@example.com", false, false)], 1);
        assert!(shows(&known, View::Known, &settings, false));
        assert!(!shows(&known, View::Unknown, &settings, false));
        assert!(shows(&stranger, View::Unknown, &settings, false));
        assert!(!shows(&stranger, View::Known, &settings, false));
    }

    #[test]
    fn all_senders_together_or_a_search_shows_everything_in_both_views() {
        let together = Settings {
            show_all_senders: true,
            ..Settings::default()
        };
        let mut known = conversation(vec![message("ana@example.com", false, false)], 0);
        known.known = true;
        let stranger = conversation(vec![message("bo@example.com", false, false)], 1);
        for view in [View::Known, View::Unknown] {
            for conversation in [&known, &stranger] {
                assert!(shows(conversation, view, &together, false));
                assert!(shows(conversation, view, &Settings::default(), true));
            }
        }
    }

    #[test]
    fn a_private_reply_is_judged_without_the_list_post_above_it() {
        let mut private = conversation(
            vec![
                message("list@example.com", true, true),
                message("ana@example.com", false, false),
            ],
            0,
        );
        private.starts_with_context = true;
        let people = Filter {
            sender: Sender::People,
            ..Filter::default()
        };
        let plain = Filter {
            body: Body::Plain,
            ..Filter::default()
        };
        assert!(people.admits(&private));
        assert!(plain.admits(&private));
    }

    #[test]
    fn an_empty_filter_admits_everything() {
        let filter = Filter::default();
        assert!(!filter.active());
        assert!(filter.admits(&conversation(vec![message("a@example.com", true, true)], 0)));
    }

    #[test]
    fn plain_text_means_no_message_has_html() {
        let plain = Filter {
            body: Body::Plain,
            ..Filter::default()
        };
        let mixed = conversation(
            vec![
                message("a@example.com", false, false),
                message("b@example.com", true, false),
            ],
            0,
        );
        assert!(!plain.admits(&mixed));
        assert!(plain.admits(&conversation(
            vec![message("a@example.com", false, false)],
            0
        )));
    }

    #[test]
    fn has_attachments_ignores_a_meetings_calendar_file() {
        let mut meeting = message("a@example.com", false, false);
        meeting.invite = Some(zirbe_store::Invite::default());
        meeting.attachments = vec!["invite.ics".into()];
        meeting.calendar_files = vec![0];
        let files = Filter {
            attachments: true,
            ..Filter::default()
        };
        assert!(!files.admits(&conversation(vec![meeting.clone()], 0)));
        meeting.attachments.push("agenda.pdf".into());
        assert!(files.admits(&conversation(vec![meeting], 0)));
    }

    #[test]
    fn voice_and_video_look_at_the_attachments() {
        let mut memo = message("a@example.com", false, false);
        memo.attachments = vec!["Voice message.m4a".into()];
        let mut clip = message("b@example.com", false, false);
        clip.attachments = vec!["IMG_0042.MOV".into()];
        let voice = Filter {
            voice: true,
            ..Filter::default()
        };
        let video = Filter {
            video: true,
            ..Filter::default()
        };
        assert!(voice.admits(&conversation(vec![memo.clone()], 0)));
        assert!(!voice.admits(&conversation(vec![clip.clone()], 0)));
        assert!(video.admits(&conversation(vec![clip], 0)));
        assert!(!video.admits(&conversation(vec![memo], 0)));
    }

    #[test]
    fn criteria_combine() {
        let filter = Filter {
            seen: Seen::Unread,
            sender: Sender::Lists,
            ..Filter::default()
        };
        let news = vec![message("news@example.com", true, true)];
        assert!(filter.admits(&conversation(news.clone(), 1)));
        assert!(!filter.admits(&conversation(news, 0)));
        assert!(!filter.admits(&conversation(
            vec![message("a@example.com", false, false)],
            1
        )));
    }

    #[test]
    fn text_messages_are_written_text_from_people() {
        let text = Filter {
            text: true,
            ..Filter::default()
        };
        let mut note = message("ana@example.com", true, false);
        note.kinds = vec![Kind::FormattedText];
        let mut plain = message("bo@example.com", false, false);
        plain.kinds = vec![Kind::PlainText, Kind::Audio];
        let mut newsletter = message("news@example.com", true, true);
        newsletter.kinds = vec![Kind::FormattedText];
        let mut designed = message("shop@example.com", true, false);
        designed.kinds = vec![Kind::FormattedText];
        designed.designed = true;
        let mut memo = message("cy@example.com", false, false);
        memo.kinds = vec![Kind::Audio];
        assert!(text.admits(&conversation(vec![note], 0)));
        assert!(text.admits(&conversation(vec![plain], 0)));
        assert!(!text.admits(&conversation(vec![newsletter], 0)));
        assert!(!text.admits(&conversation(vec![designed], 0)));
        assert!(!text.admits(&conversation(vec![memo], 0)));
        assert!(text.active());
        assert_eq!(text.summary(), "Showing text messages");
    }
}
