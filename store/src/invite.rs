// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use crate::model::{Attendee, Invite, Method, Person};
use crate::zone::{Moment, Zones, resolve};

const MEETINGS: [&str; 6] = [
    "teams.microsoft.com",
    "teams.live.com",
    "meet.google.com",
    "zoom.us",
    "webex.com",
    "gotomeeting.com",
];

fn unfold(ics: &str) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for line in ics.lines() {
        match (line.strip_prefix([' ', '\t']), lines.last_mut()) {
            (Some(rest), Some(last)) => last.push_str(rest),
            _ => lines.push(line.to_string()),
        }
    }
    lines
}

fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next() {
            Some('n' | 'N') => out.push('\n'),
            Some(other) => out.push(other),
            None => {}
        }
    }
    out
}

struct Line<'a> {
    name: String,
    params: Vec<(String, &'a str)>,
    value: &'a str,
}

fn split(line: &str) -> Option<Line<'_>> {
    let mut quoted = false;
    let colon = line.char_indices().find_map(|(at, c)| {
        if c == '"' {
            quoted = !quoted;
        }
        (c == ':' && !quoted).then_some(at)
    })?;
    let (head, value) = (&line[..colon], &line[colon + 1..]);
    let mut quoted = false;
    let mut parts = head.split(|c| {
        if c == '"' {
            quoted = !quoted;
        }
        c == ';' && !quoted
    });
    let name = parts.next()?.to_ascii_uppercase();
    let params = parts
        .filter_map(|part| part.split_once('='))
        .map(|(key, value)| (key.to_ascii_uppercase(), value.trim_matches('"')))
        .collect();
    Some(Line {
        name,
        params,
        value,
    })
}

fn param<'a>(line: &Line<'a>, key: &str) -> Option<&'a str> {
    line.params
        .iter()
        .find(|(name, _)| name == key)
        .map(|(_, value)| *value)
}

fn meeting_link(text: &str) -> Option<String> {
    text.split(|c: char| c.is_whitespace() || matches!(c, '<' | '>' | '"' | '(' | ')'))
        .filter(|word| word.starts_with("https://"))
        .find(|word| MEETINGS.iter().any(|host| word.contains(host)))
        .map(|word| word.trim_end_matches(['.', ',', ';']).to_string())
}

fn person(line: &Line<'_>) -> (String, Option<String>) {
    let address = param(line, "EMAIL")
        .map(str::trim)
        .filter(|email| !email.is_empty())
        .unwrap_or_else(|| line.value.trim());
    let address = address
        .get(..7)
        .filter(|prefix| prefix.eq_ignore_ascii_case("mailto:"))
        .map_or(address, |_| &address[7..]);
    (
        address.trim().to_ascii_lowercase(),
        param(line, "CN").map(str::to_string),
    )
}

fn moment(line: &Line<'_>, zones: &Zones) -> Option<Moment> {
    let date = param(line, "VALUE").is_some_and(|kind| kind.eq_ignore_ascii_case("DATE"))
        || line.value.trim().len() == 8;
    resolve(line.value, param(line, "TZID"), date, zones)
}

fn method(text: Option<&str>) -> Method {
    match text.map(|text| text.trim().to_ascii_uppercase()).as_deref() {
        None | Some("PUBLISH") => Method::Publish,
        Some("CANCEL") => Method::Cancel,
        Some("REPLY") => Method::Reply,
        Some("COUNTER") => Method::Counter,
        Some(_) => Method::Request,
    }
}

fn read_event(lines: &[String], zones: &Zones, invite: &mut Invite) {
    let mut link_sources = Vec::new();
    for raw in lines {
        let Some(line) = split(raw) else {
            continue;
        };
        match (line.name.as_str(), line.value) {
            ("UID", value) => invite.uid = value.trim().to_string(),
            ("RECURRENCE-ID", _) => invite.recurrence_id = moment(&line, zones),
            ("DTSTAMP", _) => {
                invite.stamp = match resolve(line.value, None, false, zones) {
                    Some(Moment::At(at)) => Some(at),
                    _ => None,
                }
            }
            ("SUMMARY", value) => invite.summary = unescape(value),
            ("LOCATION", value) => {
                invite.location = unescape(value);
                link_sources.push(invite.location.clone());
            }
            ("DESCRIPTION", value) => link_sources.push(unescape(value)),
            ("URL" | "X-MICROSOFT-SKYPETEAMSMEETINGURL" | "X-GOOGLE-CONFERENCE", value) => {
                link_sources.insert(0, unescape(value))
            }
            ("DTSTART", _) => invite.start = moment(&line, zones),
            ("DTEND", _) => invite.end = moment(&line, zones),
            ("ORGANIZER", _) => {
                let (address, name) = person(&line);
                invite.organizer = Some(Person {
                    name,
                    address,
                    claimed: None,
                });
            }
            ("SEQUENCE", value) => invite.sequence = value.trim().parse().unwrap_or(0),
            ("STATUS", value) => invite.cancelled |= value.trim().eq_ignore_ascii_case("CANCELLED"),
            ("ATTENDEE", _) => {
                let (address, name) = person(&line);
                invite.attendees.push(Attendee {
                    address,
                    name,
                    answer: param(&line, "PARTSTAT").map(str::to_ascii_uppercase),
                    claimed: None,
                });
            }
            _ => {}
        }
    }
    invite.join = link_sources.iter().find_map(|text| meeting_link(text));
}

pub(crate) fn parse(ics: &str) -> Option<Invite> {
    let mut method_text = None;
    let mut zone_lines: Vec<String> = Vec::new();
    let mut events: Vec<Vec<String>> = Vec::new();
    let mut in_zone = false;
    let mut event: Option<Vec<String>> = None;
    let mut nested = 0usize;
    for raw in unfold(ics) {
        let Some(line) = split(&raw) else {
            continue;
        };
        match (
            line.name.as_str(),
            line.value.trim().to_ascii_uppercase().as_str(),
        ) {
            ("BEGIN", "VEVENT") if event.is_none() => event = Some(Vec::new()),
            ("END", "VEVENT") if nested == 0 => events.extend(event.take()),
            ("BEGIN", _) if event.is_some() => nested += 1,
            ("END", _) if event.is_some() => nested = nested.saturating_sub(1),
            _ if nested > 0 => {}
            ("BEGIN", "VTIMEZONE") if event.is_none() => {
                in_zone = true;
                zone_lines.push(raw);
            }
            ("END", "VTIMEZONE") if in_zone => {
                in_zone = false;
                zone_lines.push(raw);
            }
            _ if in_zone => zone_lines.push(raw),
            ("METHOD", _) if event.is_none() => method_text = Some(line.value.to_string()),
            _ => {
                if let Some(event) = &mut event {
                    event.push(raw);
                }
            }
        }
    }
    let at = events
        .iter()
        .position(|lines| {
            !lines
                .iter()
                .any(|raw| split(raw).is_some_and(|line| line.name == "RECURRENCE-ID"))
        })
        .unwrap_or(0);
    let master = events.get(at)?;
    let zones = Zones::read(&zone_lines);
    let mut invite = Invite {
        method: method(method_text.as_deref()),
        ics: ics.to_string(),
        ..Invite::default()
    };
    read_event(master, &zones, &mut invite);
    invite.cancelled |= invite.method == Method::Cancel;
    let mut uids: Vec<&str> = events
        .iter()
        .map(|lines| {
            lines
                .iter()
                .filter_map(|raw| split(raw))
                .find(|line| line.name == "UID")
                .map_or("", |line| line.value.trim())
        })
        .collect();
    uids.sort_unstable();
    uids.dedup();
    invite.more_events = uids.len().saturating_sub(1);
    Some(invite)
}

#[cfg(test)]
mod tests {
    use chrono::{TimeZone, Utc};

    use super::parse;
    use crate::model::Method;
    use crate::zone::Moment;

    const REQUEST: &str = "BEGIN:VCALENDAR\r\nMETHOD:REQUEST\r\nBEGIN:VTIMEZONE\r\nTZID:Central Standard Time\r\nBEGIN:STANDARD\r\nDTSTART:16010101T020000\r\nTZOFFSETFROM:-0500\r\nTZOFFSETTO:-0600\r\nRRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=1SU;BYMONTH=11\r\nEND:STANDARD\r\nBEGIN:DAYLIGHT\r\nDTSTART:16010101T020000\r\nTZOFFSETFROM:-0600\r\nTZOFFSETTO:-0500\r\nRRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=2SU;BYMONTH=3\r\nEND:DAYLIGHT\r\nEND:VTIMEZONE\r\nBEGIN:VEVENT\r\nUID:troop-1\r\nDTSTAMP:20261101T120000Z\r\nSUMMARY:Troop committee\\, November\r\nDTSTART;TZID=Central Standard Time:20261115T190000\r\nDTEND;TZID=Central Standard Time:20261115T200000\r\nORGANIZER;CN=\"Harris, J.R.\":mailto:JR@example.com\r\nATTENDEE;CN=Ana Lopez;PARTSTAT=NEEDS-ACTION:mailto:Ana@Example.com\r\nATTENDEE:mailto:bo@example.com\r\nLOCATION:Room 4\r\nDESCRIPTION:Join here: https://teams.microsoft.com/l/meetup-join/abc\r\n 123 or call in.\r\nSEQUENCE:1\r\nEND:VEVENT\r\nEND:VCALENDAR\r\n";

    fn event(lines: &str) -> String {
        format!("BEGIN:VCALENDAR\nMETHOD:REQUEST\n{lines}END:VCALENDAR\n")
    }

    #[test]
    fn a_quoted_name_keeps_its_semicolon() {
        let ics = REQUEST.replace(
            "ORGANIZER;CN=\"Harris, J.R.\":mailto:JR@example.com",
            "ORGANIZER;CN=\"Smith; John\";ROLE=CHAIR:mailto:jr@example.com",
        );
        assert_ne!(ics, REQUEST, "the fixture's organizer line");
        let organizer = parse(&ics)
            .and_then(|invite| invite.organizer)
            .expect("an organizer");
        assert_eq!(organizer.name.as_deref(), Some("Smith; John"));
        assert_eq!(organizer.address, "jr@example.com");
    }

    #[test]
    fn reads_an_invitation() {
        let invite = parse(REQUEST).expect("an invite");
        assert_eq!(invite.method, Method::Request);
        assert_eq!(invite.summary, "Troop committee, November");
        let organizer = invite.organizer.expect("an organizer");
        assert_eq!(organizer.name.as_deref(), Some("Harris, J.R."));
        assert_eq!(organizer.address, "jr@example.com");
        assert_eq!(invite.location, "Room 4");
        assert_eq!(
            invite.join.as_deref(),
            Some("https://teams.microsoft.com/l/meetup-join/abc123")
        );
        assert!(invite.start.is_some());
        assert_eq!(invite.sequence, 1);
        assert_eq!(
            invite.stamp,
            Some(Utc.with_ymd_and_hms(2026, 11, 1, 12, 0, 0).unwrap())
        );
        assert!(!invite.cancelled);
    }

    #[test]
    fn exchange_times_resolve_through_their_vtimezone() {
        let invite = parse(REQUEST).expect("an invite");
        assert_eq!(
            invite.start,
            Some(Moment::At(
                Utc.with_ymd_and_hms(2026, 11, 16, 1, 0, 0).unwrap()
            ))
        );
        assert_eq!(
            invite.end,
            Some(Moment::At(
                Utc.with_ymd_and_hms(2026, 11, 16, 2, 0, 0).unwrap()
            ))
        );
    }

    #[test]
    fn teams_personal_and_gotomeeting_links_are_join_links() {
        for link in [
            "https://teams.live.com/meet/9381234567890",
            "https://meet.gotomeeting.com/troop-meeting",
        ] {
            assert_eq!(
                super::meeting_link(&format!("Join here: {link}.")).as_deref(),
                Some(link)
            );
        }
    }

    #[test]
    fn uid_attendees_and_organizer_address() {
        let invite = parse(REQUEST).expect("an invite");
        assert_eq!(invite.uid, "troop-1");
        assert_eq!(invite.attendees.len(), 2);
        assert_eq!(invite.attendees[0].address, "ana@example.com");
        assert_eq!(invite.attendees[0].name.as_deref(), Some("Ana Lopez"));
        assert_eq!(invite.attendees[0].answer.as_deref(), Some("NEEDS-ACTION"));
        assert_eq!(invite.attendees[1].address, "bo@example.com");
        assert_eq!(invite.attendees[1].name, None);
        assert_eq!(invite.attendees[1].answer, None);
        assert!(invite.answer(None).is_none());
    }

    #[test]
    fn an_email_parameter_is_the_address_over_mailto() {
        let ics = event(
            "BEGIN:VEVENT\nUID:a\nORGANIZER;CN=Ana;EMAIL=Ana@Example.com:mailto:2_RELAY@imip.example.net\nATTENDEE;EMAIL=\"Bo@Example.com\";PARTSTAT=ACCEPTED:mailto:3_RELAY@imip.example.net\nATTENDEE;PARTSTAT=NEEDS-ACTION:mailto:Cy@Example.com\nATTENDEE;email=Di@Example.com:mailto:4_RELAY@imip.example.net\nEND:VEVENT\n",
        );
        let invite = parse(&ics).expect("an invite");
        let organizer = invite.organizer.expect("an organizer");
        assert_eq!(organizer.address, "ana@example.com");
        assert_eq!(organizer.name.as_deref(), Some("Ana"));
        assert_eq!(invite.attendees[0].address, "bo@example.com");
        assert_eq!(invite.attendees[1].address, "cy@example.com");
        assert_eq!(invite.attendees[2].address, "di@example.com");
    }

    #[test]
    fn master_is_the_vevent_without_recurrence_id() {
        let ics = event(
            "BEGIN:VEVENT\nUID:a\nRECURRENCE-ID:20261201T100000Z\nSUMMARY:Moved one\nDTSTART:20261201T110000Z\nEND:VEVENT\nBEGIN:VEVENT\nUID:a\nSUMMARY:The series\nDTSTART:20261124T100000Z\nEND:VEVENT\n",
        );
        let invite = parse(&ics).expect("an invite");
        assert_eq!(invite.summary, "The series");
        assert_eq!(invite.recurrence_id, None);
        assert_eq!(invite.more_events, 0);
    }

    #[test]
    fn first_event_is_the_master_when_all_are_overrides() {
        let ics = event(
            "BEGIN:VEVENT\nUID:a\nRECURRENCE-ID:20261201T100000Z\nSUMMARY:One\nEND:VEVENT\nBEGIN:VEVENT\nUID:a\nRECURRENCE-ID:20261208T100000Z\nSUMMARY:Two\nEND:VEVENT\n",
        );
        assert_eq!(parse(&ics).expect("an invite").summary, "One");
    }

    #[test]
    fn cancelled_occurrence_carries_its_recurrence_id() {
        let ics = "BEGIN:VCALENDAR\nMETHOD:CANCEL\nBEGIN:VEVENT\nUID:a\nRECURRENCE-ID:20261201T100000Z\nSTATUS:CANCELLED\nSUMMARY:Weekly\nEND:VEVENT\nEND:VCALENDAR\n";
        let invite = parse(ics).expect("a cancellation");
        assert!(invite.cancelled);
        assert_eq!(invite.method, Method::Cancel);
        assert_eq!(
            invite.recurrence_id,
            Some(Moment::At(
                Utc.with_ymd_and_hms(2026, 12, 1, 10, 0, 0).unwrap()
            ))
        );
    }

    #[test]
    fn an_alarm_inside_the_event_adds_nothing() {
        let ics = event(
            "BEGIN:VEVENT\nUID:a\nSUMMARY:Real\nATTENDEE:mailto:ana@example.com\nBEGIN:VALARM\nACTION:EMAIL\nSUMMARY:Reminder\nATTENDEE:mailto:alarm@example.com\nEND:VALARM\nLOCATION:Room 4\nEND:VEVENT\n",
        );
        let invite = parse(&ics).expect("an invite");
        assert_eq!(invite.summary, "Real");
        assert_eq!(invite.attendees.len(), 1);
        assert_eq!(invite.location, "Room 4");
    }

    #[test]
    fn publish_and_missing_method_are_events() {
        let body = "BEGIN:VEVENT\nUID:a\nSUMMARY:Fair\nEND:VEVENT\n";
        let publish = format!("BEGIN:VCALENDAR\nMETHOD:PUBLISH\n{body}END:VCALENDAR\n");
        assert_eq!(parse(&publish).expect("an event").method, Method::Publish);
        let none = format!("BEGIN:VCALENDAR\n{body}END:VCALENDAR\n");
        assert_eq!(parse(&none).expect("an event").method, Method::Publish);
        let odd = format!("BEGIN:VCALENDAR\nMETHOD:REFRESH\n{body}END:VCALENDAR\n");
        assert_eq!(parse(&odd).expect("an event").method, Method::Request);
    }

    #[test]
    fn shared_file_counts_its_other_events() {
        let ics = event(
            "BEGIN:VEVENT\nUID:a\nSUMMARY:One\nEND:VEVENT\nBEGIN:VEVENT\nUID:b\nSUMMARY:Two\nEND:VEVENT\nBEGIN:VEVENT\nUID:c\nSUMMARY:Three\nEND:VEVENT\n",
        );
        let invite = parse(&ics).expect("an invite");
        assert_eq!(invite.summary, "One");
        assert_eq!(invite.more_events, 2);
    }

    #[test]
    fn reads_a_reply_and_a_cancellation() {
        let reply = "BEGIN:VCALENDAR\nMETHOD:REPLY\nBEGIN:VEVENT\nATTENDEE;PARTSTAT=ACCEPTED;CN=Ana Lopez:mailto:ana@example.com\nSUMMARY:Lunch\nDTSTART:20261116T170000Z\nEND:VEVENT\nEND:VCALENDAR\n";
        let invite = parse(reply).expect("a reply");
        let answer = invite.answer(None).expect("an answer");
        assert_eq!(answer.name.as_deref(), Some("Ana Lopez"));
        assert_eq!(answer.answer.as_deref(), Some("ACCEPTED"));
        let cancel = reply.replace("METHOD:REPLY", "METHOD:CANCEL");
        assert!(parse(&cancel).expect("a cancellation").cancelled);
    }
}
