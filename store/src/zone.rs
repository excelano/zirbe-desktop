// Author: David M. Anderson
// Built with AI assistance (Claude, Anthropic)

use chrono::{
    DateTime, Datelike, Days, Duration, LocalResult, NaiveDate, NaiveDateTime, Offset, TimeZone,
    Utc, Weekday,
};
use chrono_tz::Tz;
use serde::{Deserialize, Serialize};

use crate::windows_zones::WINDOWS_ZONES;

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Moment {
    At(DateTime<Utc>),
    Day(NaiveDate),
    Floating(NaiveDateTime),
}

struct Rule {
    month: u32,
    ordinal: i32,
    weekday: Weekday,
    month_days: Vec<i32>,
    until: Option<NaiveDateTime>,
}

struct Observance {
    start: NaiveDateTime,
    offset_from: i32,
    offset_to: i32,
    rule: Option<Rule>,
}

impl Observance {
    fn onsets(&self, year: i32) -> Vec<NaiveDateTime> {
        let mut onsets = vec![self.start];
        if let Some(rule) = &self.rule {
            for year in [year - 1, year] {
                if let Some(day) = rule.day_in(year) {
                    let onset = day.and_time(self.start.time());
                    if onset > self.start && rule.until.is_none_or(|until| onset <= until) {
                        onsets.push(onset);
                    }
                }
            }
        }
        onsets
    }
}

impl Rule {
    /// The day the rule falls on in `year`. With BYMONTHDAY, the older way to
    /// write "the second Sunday", it is the first of those days that falls on
    /// the weekday; counted from the month's end when negative.
    fn day_in(&self, year: i32) -> Option<NaiveDate> {
        if !self.month_days.is_empty() {
            let first = NaiveDate::from_ymd_opt(year, self.month, 1)?;
            let length = first
                .checked_add_months(chrono::Months::new(1))
                .and_then(|next| next.pred_opt())?
                .day();
            let mut days: Vec<u32> = self
                .month_days
                .iter()
                .filter_map(|&day| match day {
                    1.. => u32::try_from(day).ok(),
                    ..0 => u32::try_from(i64::from(length) + i64::from(day) + 1).ok(),
                    0 => None,
                })
                .filter(|day| (1..=length).contains(day))
                .collect();
            days.sort_unstable();
            return days
                .into_iter()
                .filter_map(|day| NaiveDate::from_ymd_opt(year, self.month, day))
                .find(|date| date.weekday() == self.weekday);
        }
        if self.ordinal > 0 {
            let first = NaiveDate::from_ymd_opt(year, self.month, 1)?;
            let ahead = (self.weekday.num_days_from_monday() + 7
                - first.weekday().num_days_from_monday())
                % 7;
            let day = first
                .checked_add_days(Days::new(u64::from(ahead) + 7 * (self.ordinal as u64 - 1)))?;
            (day.month() == self.month).then_some(day)
        } else {
            let next = if self.month == 12 {
                NaiveDate::from_ymd_opt(year + 1, 1, 1)?
            } else {
                NaiveDate::from_ymd_opt(year, self.month + 1, 1)?
            };
            let last = next.pred_opt()?;
            let back = (last.weekday().num_days_from_monday() + 7
                - self.weekday.num_days_from_monday())
                % 7;
            last.checked_sub_days(Days::new(
                u64::from(back) + 7 * (self.ordinal.unsigned_abs() as u64 - 1),
            ))
        }
    }

    fn parse(value: &str) -> Option<Rule> {
        let mut month = None;
        let mut month_days = Vec::new();
        let mut by_day = None;
        let mut until = None;
        for part in value.split(';') {
            let Some(pair) = part.split_once('=') else {
                continue;
            };
            match pair {
                ("BYMONTH", number) => month = number.parse().ok(),
                ("BYDAY", day) => by_day = Some(day),
                ("BYMONTHDAY", days) => {
                    month_days = days.split(',').filter_map(|day| day.parse().ok()).collect();
                }
                ("UNTIL", end) => {
                    until = parse_wall(end.trim_end_matches('Z')).or_else(|| {
                        NaiveDate::parse_from_str(end, "%Y%m%d")
                            .ok()?
                            .and_hms_opt(23, 59, 59)
                    })
                }
                _ => {}
            }
        }
        let by_day = by_day?;
        let split = by_day.len().checked_sub(2)?;
        let (ordinal, weekday) = by_day.split_at_checked(split)?;
        let ordinal = if ordinal.is_empty() {
            1
        } else {
            ordinal.parse().ok().filter(|n| *n != 0)?
        };
        Some(Rule {
            month: month?,
            ordinal,
            weekday: match weekday {
                "MO" => Weekday::Mon,
                "TU" => Weekday::Tue,
                "WE" => Weekday::Wed,
                "TH" => Weekday::Thu,
                "FR" => Weekday::Fri,
                "SA" => Weekday::Sat,
                "SU" => Weekday::Sun,
                _ => return None,
            },
            month_days,
            until,
        })
    }
}

pub(crate) struct Zones(Vec<(String, Vec<Observance>)>);

impl Zones {
    pub(crate) fn read(lines: &[String]) -> Zones {
        let mut zones: Vec<(String, Vec<Observance>)> = Vec::new();
        let mut tzid = None;
        let mut observances = Vec::new();
        let mut current: Option<Observance> = None;
        for line in lines {
            let Some((name, value)) = line.split_once(':') else {
                continue;
            };
            let name = name.split(';').next().unwrap_or(name).to_ascii_uppercase();
            let value = value.trim();
            match (name.as_str(), value.to_ascii_uppercase().as_str()) {
                ("BEGIN", "VTIMEZONE") => {
                    tzid = None;
                    observances = Vec::new();
                }
                ("END", "VTIMEZONE") => {
                    if let Some(tzid) = tzid.take() {
                        zones.push((tzid, std::mem::take(&mut observances)));
                    }
                }
                ("BEGIN", "STANDARD" | "DAYLIGHT") => {
                    current = Some(Observance {
                        start: NaiveDateTime::MIN,
                        offset_from: 0,
                        offset_to: 0,
                        rule: None,
                    });
                }
                ("END", "STANDARD" | "DAYLIGHT") => observances.extend(current.take()),
                ("TZID", _) if current.is_none() => tzid = Some(value.to_string()),
                ("DTSTART", _) => {
                    if let (Some(observance), Some(start)) = (&mut current, parse_wall(value)) {
                        observance.start = start;
                    }
                }
                ("TZOFFSETFROM", _) => {
                    if let (Some(observance), Some(offset)) = (&mut current, parse_offset(value)) {
                        observance.offset_from = offset;
                    }
                }
                ("TZOFFSETTO", _) => {
                    if let (Some(observance), Some(offset)) = (&mut current, parse_offset(value)) {
                        observance.offset_to = offset;
                    }
                }
                ("RRULE", _) => {
                    if let Some(observance) = &mut current {
                        observance.rule = Rule::parse(&value.to_ascii_uppercase());
                    }
                }
                _ => {}
            }
        }
        Zones(zones)
    }

    fn instant(&self, tzid: &str, wall: NaiveDateTime) -> Option<DateTime<Utc>> {
        let (_, observances) = self
            .0
            .iter()
            .find(|(name, _)| name.eq_ignore_ascii_case(tzid))?;
        let applying = observances
            .iter()
            .flat_map(|observance| {
                observance
                    .onsets(wall.year())
                    .into_iter()
                    .map(move |onset| {
                        let gap = (observance.offset_to - observance.offset_from).max(0);
                        (onset, gap, observance)
                    })
            })
            .filter(|(onset, gap, _)| wall >= *onset + Duration::seconds(i64::from(*gap)))
            .max_by_key(|(onset, ..)| *onset);
        let offset = match applying {
            Some((.., observance)) => observance.offset_to,
            None => observances.first()?.offset_from,
        };
        Some((wall - Duration::seconds(i64::from(offset))).and_utc())
    }
}

fn parse_wall(value: &str) -> Option<NaiveDateTime> {
    NaiveDateTime::parse_from_str(value, "%Y%m%dT%H%M%S").ok()
}

fn parse_offset(value: &str) -> Option<i32> {
    let sign = match value.chars().next()? {
        '+' => 1,
        '-' => -1,
        _ => return None,
    };
    let digits = &value[1..];
    if !matches!(digits.len(), 4 | 6) || !digits.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let part = |range: std::ops::Range<usize>| digits.get(range)?.parse::<i32>().ok();
    Some(sign * (part(0..2)? * 3600 + part(2..4)? * 60 + part(4..6).unwrap_or(0)))
}

fn iana_instant(zone: Tz, wall: NaiveDateTime) -> Option<DateTime<Utc>> {
    match zone.from_local_datetime(&wall) {
        LocalResult::Single(at) => Some(at.to_utc()),
        LocalResult::Ambiguous(first, _) => Some(first.to_utc()),
        LocalResult::None => {
            let before = zone
                .from_local_datetime(&(wall - Duration::days(1)))
                .earliest()?;
            Some(
                (wall - Duration::seconds(i64::from(before.offset().fix().local_minus_utc())))
                    .and_utc(),
            )
        }
    }
}

pub(crate) fn resolve(
    value: &str,
    tzid: Option<&str>,
    date: bool,
    zones: &Zones,
) -> Option<Moment> {
    let value = value.trim();
    if let Some(utc) = value.strip_suffix(['Z', 'z']) {
        return Some(Moment::At(parse_wall(utc)?.and_utc()));
    }
    if date {
        return NaiveDate::parse_from_str(value, "%Y%m%d")
            .ok()
            .map(Moment::Day);
    }
    let wall = parse_wall(value)?;
    let Some(tzid) = tzid.map(str::trim).filter(|tzid| !tzid.is_empty()) else {
        return Some(Moment::Floating(wall));
    };
    let windows = strip_prefix_ignoring_case(tzid, "tzone://Microsoft/").unwrap_or(tzid);
    let instant = Tz::from_str_insensitive(tzid)
        .ok()
        .and_then(|zone| iana_instant(zone, wall))
        .or_else(|| {
            let (_, iana) = WINDOWS_ZONES
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(windows))?;
            iana_instant(iana.parse().ok()?, wall)
        })
        .or_else(|| zones.instant(tzid, wall));
    Some(instant.map_or(Moment::Floating(wall), Moment::At))
}

fn strip_prefix_ignoring_case<'a>(text: &'a str, prefix: &str) -> Option<&'a str> {
    let head = text.get(..prefix.len())?;
    head.eq_ignore_ascii_case(prefix)
        .then(|| &text[prefix.len()..])
}

#[cfg(test)]
mod tests {
    use super::*;

    fn utc(text: &str) -> Moment {
        Moment::At(
            NaiveDateTime::parse_from_str(text, "%Y-%m-%dT%H:%M")
                .unwrap()
                .and_utc(),
        )
    }

    fn lines(text: &str) -> Vec<String> {
        text.lines().map(str::to_string).collect()
    }

    fn zoned(value: &str, tzid: &str) -> Option<Moment> {
        resolve(value, Some(tzid), false, &Zones::read(&[]))
    }

    #[test]
    fn utc_is_as_written() {
        let zones = Zones::read(&[]);
        assert_eq!(
            resolve("20261203T160000Z", None, false, &zones),
            Some(utc("2026-12-03T16:00"))
        );
    }

    #[test]
    fn iana_zone() {
        assert_eq!(
            zoned("20261202T130000", "America/Chicago"),
            Some(utc("2026-12-02T19:00"))
        );
    }

    #[test]
    fn windows_zone_without_vtimezone() {
        let cases = [
            (
                "Central Standard Time",
                "20261202T130000",
                "2026-12-02T19:00",
            ),
            (
                "Central Standard Time",
                "20260715T090000",
                "2026-07-15T14:00",
            ),
            (
                "W. Europe Standard Time",
                "20260715T090000",
                "2026-07-15T07:00",
            ),
            ("India Standard Time", "20260225T210000", "2026-02-25T15:30"),
            (
                "tzone://Microsoft/Utc",
                "20261214T170000",
                "2026-12-14T17:00",
            ),
            (
                "central standard time",
                "20261202T130000",
                "2026-12-02T19:00",
            ),
        ];
        for (tzid, value, expected) in cases {
            assert_eq!(zoned(value, tzid), Some(utc(expected)), "{tzid} {value}");
        }
    }

    #[test]
    fn other_zone_follows_its_vtimezone() {
        let zones = Zones::read(&lines(
            "BEGIN:VTIMEZONE
TZID:Fixed
BEGIN:STANDARD
DTSTART:16010101T000000
TZOFFSETFROM:+0530
TZOFFSETTO:+0530
END:STANDARD
END:VTIMEZONE
BEGIN:VTIMEZONE
TZID:Custom
BEGIN:STANDARD
DTSTART:16010101T020000
TZOFFSETFROM:-0500
TZOFFSETTO:-0600
RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=1SU;BYMONTH=11
END:STANDARD
BEGIN:DAYLIGHT
DTSTART:16010101T020000
TZOFFSETFROM:-0600
TZOFFSETTO:-0500
RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=2SU;BYMONTH=3
END:DAYLIGHT
END:VTIMEZONE
BEGIN:VTIMEZONE
TZID:Europe Custom
BEGIN:STANDARD
DTSTART:16010101T030000
TZOFFSETFROM:+0200
TZOFFSETTO:+0100
RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=10
END:STANDARD
BEGIN:DAYLIGHT
DTSTART:16010101T020000
TZOFFSETFROM:+0100
TZOFFSETTO:+0200
RRULE:FREQ=YEARLY;INTERVAL=1;BYDAY=-1SU;BYMONTH=3
END:DAYLIGHT
END:VTIMEZONE",
        ));
        let at = |tzid, value| resolve(value, Some(tzid), false, &zones);
        assert_eq!(
            at("Fixed", "20261201T120000"),
            Some(utc("2026-12-01T06:30"))
        );
        assert_eq!(
            at("Custom", "20260308T120000"),
            Some(utc("2026-03-08T17:00"))
        );
        assert_eq!(
            at("Custom", "20260307T120000"),
            Some(utc("2026-03-07T18:00"))
        );
        assert_eq!(
            at("Custom", "20261101T013000"),
            Some(utc("2026-11-01T06:30"))
        );
        assert_eq!(
            at("Custom", "20261101T120000"),
            Some(utc("2026-11-01T18:00"))
        );
        assert_eq!(
            at("Custom", "20260308T023000"),
            Some(utc("2026-03-08T08:30"))
        );
        assert_eq!(
            at("Europe Custom", "20260329T120000"),
            Some(utc("2026-03-29T10:00"))
        );
        assert_eq!(
            at("Europe Custom", "20261025T120000"),
            Some(utc("2026-10-25T11:00"))
        );
    }

    #[test]
    fn a_retired_rule_stops_at_its_until() {
        let zones = Zones::read(&lines(
            "BEGIN:VTIMEZONE
TZID:Old US
BEGIN:STANDARD
DTSTART:16010101T020000
TZOFFSETFROM:-0500
TZOFFSETTO:-0600
RRULE:FREQ=YEARLY;BYDAY=-1SU;BYMONTH=10;UNTIL=20061029T070000Z
END:STANDARD
BEGIN:STANDARD
DTSTART:20071104T020000
TZOFFSETFROM:-0500
TZOFFSETTO:-0600
RRULE:FREQ=YEARLY;BYDAY=1SU;BYMONTH=11;
END:STANDARD
BEGIN:DAYLIGHT
DTSTART:16010101T020000
TZOFFSETFROM:-0600
TZOFFSETTO:-0500
RRULE:FREQ=YEARLY;BYDAY=1SU;BYMONTH=4;UNTIL=20060402T080000Z
END:DAYLIGHT
BEGIN:DAYLIGHT
DTSTART:20070311T020000
TZOFFSETFROM:-0600
TZOFFSETTO:-0500
RRULE:FREQ=YEARLY;BYDAY=2SU;BYMONTH=3
END:DAYLIGHT
END:VTIMEZONE",
        ));
        assert_eq!(
            resolve("20261028T120000", Some("Old US"), false, &zones),
            Some(utc("2026-10-28T17:00"))
        );
    }

    #[test]
    fn iana_name_ignores_case() {
        assert_eq!(
            zoned("20261202T130000", "america/chicago"),
            Some(utc("2026-12-02T19:00"))
        );
    }

    #[test]
    fn a_rule_with_month_days_picks_the_weekday_among_them() {
        let second =
            Rule::parse("FREQ=YEARLY;BYMONTH=3;BYDAY=SU;BYMONTHDAY=8,9,10,11,12,13,14").unwrap();
        assert_eq!(second.day_in(2026), NaiveDate::from_ymd_opt(2026, 3, 8));
        let last =
            Rule::parse("FREQ=YEARLY;BYMONTH=10;BYDAY=SU;BYMONTHDAY=-7,-6,-5,-4,-3,-2,-1").unwrap();
        assert_eq!(last.day_in(2026), NaiveDate::from_ymd_opt(2026, 10, 25));
    }

    #[test]
    fn an_ordinal_past_the_month_has_no_day() {
        let rule = Rule::parse("FREQ=YEARLY;BYMONTH=2;BYDAY=5SU").unwrap();
        assert_eq!(rule.day_in(2026), None);
        let rule = Rule::parse("FREQ=YEARLY;BYMONTH=11;BYDAY=5SU").unwrap();
        assert_eq!(rule.day_in(2026), NaiveDate::from_ymd_opt(2026, 11, 29));
    }

    #[test]
    fn unknown_zone_is_local_wall_clock() {
        let wall = NaiveDateTime::parse_from_str("2026-12-01T12:00", "%Y-%m-%dT%H:%M").unwrap();
        assert_eq!(
            zoned("20261201T120000", "Mars/Olympus_Mons"),
            Some(Moment::Floating(wall))
        );
    }

    #[test]
    fn no_tzid_is_floating() {
        let wall = NaiveDateTime::parse_from_str("2026-12-01T12:00", "%Y-%m-%dT%H:%M").unwrap();
        assert_eq!(
            resolve("20261201T120000", None, false, &Zones::read(&[])),
            Some(Moment::Floating(wall))
        );
    }

    #[test]
    fn date_value_is_a_day() {
        assert_eq!(
            resolve("20261126", None, true, &Zones::read(&[])),
            Some(Moment::Day(NaiveDate::from_ymd_opt(2026, 11, 26).unwrap()))
        );
    }

    #[test]
    fn malformed_value_is_none() {
        let zones = Zones::read(&[]);
        assert_eq!(resolve("tomorrow", None, false, &zones), None);
        assert_eq!(
            resolve("20261301T000000", Some("America/Chicago"), false, &zones),
            None
        );
        assert_eq!(resolve("2026-11-26", None, true, &zones), None);
    }
}
