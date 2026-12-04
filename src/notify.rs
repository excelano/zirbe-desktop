// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use std::sync::mpsc::{self, Receiver};

use eframe::egui;
use zirbe_store::Arrival;

const SUMMARY_PAST: usize = 3;

pub struct Notifier {
    clicks: Receiver<Option<String>>,
    #[cfg(target_os = "linux")]
    desktop: Option<linux::Desktop>,
    #[cfg(target_os = "windows")]
    desktop: Option<windows::Desktop>,
    badge: Option<u32>,
}

impl Notifier {
    pub fn new(ctx: &egui::Context) -> Notifier {
        let (sender, clicks) = mpsc::channel();
        #[cfg(target_os = "linux")]
        let desktop = linux::Desktop::connect(sender, ctx.clone());
        #[cfg(target_os = "windows")]
        let desktop = windows::Desktop::connect(sender, ctx.clone());
        #[cfg(not(any(target_os = "linux", target_os = "windows")))]
        let _ = (sender, ctx);
        Notifier {
            clicks,
            #[cfg(any(target_os = "linux", target_os = "windows"))]
            desktop,
            badge: None,
        }
    }

    pub fn post(&mut self, arrivals: &[Arrival]) {
        let notes: Vec<(String, String, Option<String>)> = if arrivals.len() > SUMMARY_PAST {
            let senders: Vec<&str> = arrivals.iter().map(|a| a.sender.as_str()).collect();
            vec![(
                format!("{} new messages", arrivals.len()),
                format!("From {}", senders.join(", ")),
                None,
            )]
        } else {
            arrivals
                .iter()
                .map(|arrival| {
                    let text = arrival
                        .text
                        .split_whitespace()
                        .collect::<Vec<_>>()
                        .join(" ");
                    (
                        arrival.sender.clone(),
                        format!("{}\n{text}", arrival.subject),
                        arrival.message_id.clone(),
                    )
                })
                .collect()
        };
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        if let Some(desktop) = &mut self.desktop {
            desktop.notify(notes);
        }
        #[cfg(not(any(target_os = "linux", target_os = "windows")))]
        let _ = notes;
    }

    pub fn clicked(&self) -> Option<Option<String>> {
        self.clicks.try_recv().ok()
    }

    pub fn badge(&mut self, count: u32) {
        if self.badge == Some(count) {
            return;
        }
        self.badge = Some(count);
        #[cfg(any(target_os = "linux", target_os = "windows"))]
        if let Some(desktop) = &self.desktop {
            desktop.badge(count);
        }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    use std::collections::HashMap;
    use std::sync::{Arc, Mutex, mpsc::Sender};

    use eframe::egui;
    use zbus::blocking::{Connection, MessageIterator};
    use zbus::zvariant::Value;
    use zbus::{MatchRule, message};

    const SERVICE: &str = "org.freedesktop.Notifications";
    const PATH: &str = "/org/freedesktop/Notifications";
    const LAUNCHER: &str = "/com/canonical/unity/launcherentry/zirbe";

    pub struct Desktop {
        connection: Connection,
        posted: Arc<Mutex<HashMap<u32, Option<String>>>>,
    }

    impl Desktop {
        pub fn connect(clicks: Sender<Option<String>>, ctx: egui::Context) -> Option<Desktop> {
            let connection = Connection::session().ok()?;
            let posted: Arc<Mutex<HashMap<u32, Option<String>>>> = Arc::default();
            let rule = MatchRule::builder()
                .msg_type(message::Type::Signal)
                .interface(SERVICE)
                .ok()?
                .member("ActionInvoked")
                .ok()?
                .build();
            let listener = connection.clone();
            let known = Arc::clone(&posted);
            std::thread::Builder::new()
                .name("notification clicks".into())
                .spawn(move || {
                    let Ok(signals) = MessageIterator::for_match_rule(rule, &listener, None) else {
                        return;
                    };
                    for signal in signals.flatten() {
                        let Ok((id, action)) = signal.body().deserialize::<(u32, String)>() else {
                            continue;
                        };
                        let target = known
                            .lock()
                            .ok()
                            .and_then(|posted| posted.get(&id).cloned());
                        if action == "default"
                            && let Some(target) = target
                        {
                            if clicks.send(target).is_err() {
                                return;
                            }
                            ctx.request_repaint();
                        }
                    }
                })
                .ok()?;
            Some(Desktop { connection, posted })
        }

        /// Posts each note, on a thread of its own since every post waits for
        /// the notification server's answer.
        pub fn notify(&self, notes: Vec<(String, String, Option<String>)>) {
            let connection = self.connection.clone();
            let posted = Arc::clone(&self.posted);
            let _ = std::thread::Builder::new()
                .name("notifications".into())
                .spawn(move || {
                    for (summary, body, message_id) in notes {
                        let hints: HashMap<&str, Value<'_>> = HashMap::from([
                            ("desktop-entry", Value::from("zirbe")),
                            ("category", Value::from("email.arrived")),
                        ]);
                        let sent = connection.call_method(
                            Some(SERVICE),
                            PATH,
                            Some(SERVICE),
                            "Notify",
                            &(
                                "Zirbe",
                                0u32,
                                "zirbe",
                                summary.as_str(),
                                body.as_str(),
                                vec!["default", "Open"],
                                hints,
                                -1i32,
                            ),
                        );
                        if let Ok(reply) = sent
                            && let Ok(id) = reply.body().deserialize::<u32>()
                            && let Ok(mut posted) = posted.lock()
                        {
                            posted.insert(id, message_id);
                        }
                    }
                });
        }

        pub fn badge(&self, count: u32) {
            let properties: HashMap<&str, Value<'_>> = HashMap::from([
                ("count", Value::from(i64::from(count))),
                ("count-visible", Value::from(count > 0)),
            ]);
            let _ = self.connection.emit_signal(
                None::<&str>,
                LAUNCHER,
                "com.canonical.Unity.LauncherEntry",
                "Update",
                &("application://zirbe.desktop", properties),
            );
        }
    }
}

#[cfg(any(target_os = "windows", test))]
fn toast(summary: &str, body: &str) -> String {
    let lines: String = std::iter::once(summary)
        .chain(body.splitn(2, '\n'))
        .filter(|line| !line.is_empty())
        .map(|line| format!("<text>{}</text>", escaped(line)))
        .collect();
    format!(
        "<toast><visual><binding template=\"ToastGeneric\">{lines}</binding></visual><audio src=\"ms-winsoundevent:Notification.Mail\"/></toast>"
    )
}

#[cfg(any(target_os = "windows", test))]
fn escaped(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).fold(
        String::with_capacity(text.len()),
        |mut out, c| {
            match c {
                '&' => out.push_str("&amp;"),
                '<' => out.push_str("&lt;"),
                '>' => out.push_str("&gt;"),
                '"' => out.push_str("&quot;"),
                '\'' => out.push_str("&apos;"),
                c => out.push(c),
            }
            out
        },
    )
}

#[cfg(target_os = "windows")]
mod windows {
    use std::collections::VecDeque;
    use std::sync::mpsc::Sender;

    use eframe::egui;
    use windows::Data::Xml::Dom::XmlDocument;
    use windows::Foundation::TypedEventHandler;
    use windows::UI::Notifications::{
        BadgeNotification, BadgeUpdateManager, BadgeUpdater, ToastNotification,
        ToastNotificationManager, ToastNotifier,
    };
    use windows::core::HSTRING;

    const KEPT: usize = 32;

    pub struct Desktop {
        toasts: ToastNotifier,
        badges: BadgeUpdater,
        clicks: Sender<Option<String>>,
        ctx: egui::Context,
        posted: VecDeque<ToastNotification>,
    }

    impl Desktop {
        /// Toasts and badges belong to a package identity, so an executable
        /// run from outside its MSIX package gets neither.
        pub fn connect(clicks: Sender<Option<String>>, ctx: egui::Context) -> Option<Desktop> {
            Some(Desktop {
                toasts: ToastNotificationManager::CreateToastNotifier().ok()?,
                badges: BadgeUpdateManager::CreateBadgeUpdaterForApplication().ok()?,
                clicks,
                ctx,
                posted: VecDeque::new(),
            })
        }

        pub fn notify(&mut self, notes: Vec<(String, String, Option<String>)>) {
            for (summary, body, message_id) in notes {
                if let Some(toast) = self.toast(&summary, &body, message_id) {
                    if self.posted.len() == KEPT {
                        self.posted.pop_front();
                    }
                    self.posted.push_back(toast);
                }
            }
        }

        /// The toast is kept so its click handler outlives the popup and
        /// still answers a click from the notification centre.
        fn toast(
            &self,
            summary: &str,
            body: &str,
            message_id: Option<String>,
        ) -> Option<ToastNotification> {
            let xml = XmlDocument::new().ok()?;
            xml.LoadXml(&HSTRING::from(super::toast(summary, body)))
                .ok()?;
            let toast = ToastNotification::CreateToastNotification(&xml).ok()?;
            let clicks = self.clicks.clone();
            let ctx = self.ctx.clone();
            toast
                .Activated(&TypedEventHandler::new(move |_, _| {
                    let _ = clicks.send(message_id.clone());
                    ctx.request_repaint();
                    Ok(())
                }))
                .ok()?;
            self.toasts.Show(&toast).ok()?;
            Some(toast)
        }

        pub fn badge(&self, count: u32) {
            if count == 0 {
                let _ = self.badges.Clear();
                return;
            }
            let Ok(xml) = XmlDocument::new() else {
                return;
            };
            if xml
                .LoadXml(&HSTRING::from(format!("<badge value=\"{count}\"/>")))
                .is_ok()
                && let Ok(badge) = BadgeNotification::CreateBadgeNotification(&xml)
            {
                let _ = self.badges.Update(&badge);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::toast;

    #[test]
    fn a_toast_puts_the_sender_the_subject_and_the_text_on_lines_of_their_own() {
        assert_eq!(
            toast(
                "Ana <ana@example.com>",
                "Lunch & \"plans\"\nSee you at 12\u{7}"
            ),
            "<toast><visual><binding template=\"ToastGeneric\">\
             <text>Ana &lt;ana@example.com&gt;</text>\
             <text>Lunch &amp; &quot;plans&quot;</text>\
             <text>See you at 12</text>\
             </binding></visual><audio src=\"ms-winsoundevent:Notification.Mail\"/></toast>"
        );
    }

    #[test]
    fn a_summary_with_one_line_of_body_makes_two_lines() {
        assert_eq!(
            toast("4 new messages", "From Ana, Ben"),
            "<toast><visual><binding template=\"ToastGeneric\">\
             <text>4 new messages</text><text>From Ana, Ben</text>\
             </binding></visual><audio src=\"ms-winsoundevent:Notification.Mail\"/></toast>"
        );
    }
}
