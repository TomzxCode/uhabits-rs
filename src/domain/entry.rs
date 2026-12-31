use std::collections::BTreeMap;

use chrono::{Datelike, Duration, NaiveDate};
use serde::{Deserialize, Serialize};

/// The habit was performed and the user recorded it.
pub const YES_MANUAL: i32 = 2;
/// The habit was not explicitly recorded, but the schedule considered it done.
pub const YES_AUTO: i32 = 1;
/// The user recorded a lapse.
pub const NO: i32 = 0;
/// The day does not count toward the score or streak.
pub const SKIP: i32 = 3;
/// No data exists for the day.
pub const UNKNOWN: i32 = -1;

const MILLIS_PER_DAY: i64 = 86_400_000;
const EPOCH_1970: i64 = 0;

/// Loop Habit Tracker stores dates as UTC midnight timestamps in milliseconds.
pub fn to_unix_ms(date: NaiveDate) -> i64 {
    let days = (date - NaiveDate::from_ymd_opt(1970, 1, 1).expect("valid epoch")).num_days();
    EPOCH_1970 + days * MILLIS_PER_DAY
}

pub fn from_unix_ms(millis: i64) -> NaiveDate {
    let days = millis.div_euclid(MILLIS_PER_DAY);
    NaiveDate::from_ymd_opt(1970, 1, 1).expect("valid epoch") + Duration::days(days)
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub date: NaiveDate,
    pub value: i32,
    pub notes: String,
}

impl Entry {
    pub fn new(date: NaiveDate, value: i32, notes: impl Into<String>) -> Self {
        Self {
            date,
            value,
            notes: notes.into(),
        }
    }

    pub fn unknown(date: NaiveDate) -> Self {
        Self::new(date, UNKNOWN, "")
    }

    pub fn formatted_value(&self) -> String {
        match self.value {
            YES_MANUAL => "YES_MANUAL".to_string(),
            YES_AUTO => "YES_AUTO".to_string(),
            NO => "NO".to_string(),
            SKIP => "SKIP".to_string(),
            UNKNOWN => "UNKNOWN".to_string(),
            other => other.to_string(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Frequency {
    pub numerator: i32,
    pub denominator: i32,
}

impl Default for Frequency {
    fn default() -> Self {
        Self::daily()
    }
}

impl Frequency {
    pub fn new(numerator: i32, denominator: i32) -> Self {
        let mut frequency = Self {
            numerator,
            denominator,
        };
        if frequency.numerator == frequency.denominator {
            frequency.denominator = 1;
            frequency.numerator = 1;
        }
        frequency
    }

    pub fn daily() -> Self {
        Self::new(1, 1)
    }

    pub fn to_f64(self) -> f64 {
        self.numerator as f64 / self.denominator as f64
    }

    /// Normalizes user-entered frequencies. Invalid values become daily.
    pub fn sanitized(numerator: i32, denominator: i32) -> Self {
        if denominator <= 0 || numerator <= 0 || numerator >= denominator {
            return Self::daily();
        }
        Self::new(numerator, denominator)
    }
}

/// Applies Loop's entry interpolation rules.
pub fn next_toggle_value(value: i32, skip_enabled: bool, unknown_enabled: bool) -> i32 {
    match value {
        YES_AUTO => YES_MANUAL,
        YES_MANUAL => {
            if skip_enabled {
                SKIP
            } else {
                NO
            }
        }
        SKIP => NO,
        NO => {
            if unknown_enabled {
                UNKNOWN
            } else {
                YES_MANUAL
            }
        }
        UNKNOWN => YES_MANUAL,
        _ => YES_MANUAL,
    }
}

/// A set of entries keyed by date.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct EntryList {
    entries: BTreeMap<NaiveDate, Entry>,
}

impl EntryList {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn from_entries<I: IntoIterator<Item = Entry>>(entries: I) -> Self {
        let mut list = Self::new();
        for entry in entries {
            list.add(entry);
        }
        list
    }

    pub fn get(&self, date: NaiveDate) -> Entry {
        self.entries
            .get(&date)
            .cloned()
            .unwrap_or_else(|| Entry::unknown(date))
    }

    /// Returns entries from newest to oldest, including gaps as UNKNOWN.
    pub fn get_by_interval(&self, from: NaiveDate, to: NaiveDate) -> Vec<Entry> {
        if from > to {
            return Vec::new();
        }
        let mut result = Vec::new();
        let mut current = to;
        loop {
            result.push(self.get(current));
            if current == from {
                break;
            }
            current -= Duration::days(1);
        }
        result
    }

    /// Returns all stored entries, newest first.
    pub fn get_known(&self) -> Vec<Entry> {
        self.entries.values().rev().cloned().collect()
    }

    pub fn add(&mut self, entry: Entry) {
        self.entries.insert(entry.date, entry);
    }

    pub fn contains(&self, date: NaiveDate) -> bool {
        self.entries.contains_key(&date)
    }

    pub fn clear(&mut self) {
        self.entries.clear();
    }

    pub fn len(&self) -> usize {
        self.entries.len()
    }

    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    pub fn oldest_date(&self) -> Option<NaiveDate> {
        self.entries.keys().next().copied()
    }

    pub fn newest_date(&self) -> Option<NaiveDate> {
        self.entries.keys().next_back().copied()
    }

    /// Computes the entries shown in the UI and used by scores and streaks.
    ///
    /// Boolean habits receive automatic checkmarks between manual checkmarks
    /// according to their frequency. Numerical habits are copied verbatim.
    pub fn recompute_from(
        original: &EntryList,
        frequency: Frequency,
        is_numerical: bool,
    ) -> EntryList {
        let entries = original.get_known();
        let mut computed = EntryList::new();
        if is_numerical {
            for entry in entries {
                computed.add(entry);
            }
            return computed;
        }
        let mut intervals = build_intervals(frequency, &entries);
        snap_intervals_together(&mut intervals);
        for entry in build_entries_from_interval(&entries, &intervals) {
            if entry.value != UNKNOWN || !entry.notes.is_empty() {
                computed.add(entry);
            }
        }
        computed
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Interval {
    pub begin: NaiveDate,
    pub center: NaiveDate,
    pub end: NaiveDate,
}

impl Interval {
    pub fn length(self) -> i64 {
        (self.end - self.begin).num_days() + 1
    }
}

fn days_in_month(date: NaiveDate) -> i64 {
    let (year, month) = (date.year(), date.month());
    let next = if month == 12 {
        NaiveDate::from_ymd_opt(year + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(year, month + 1, 1)
    }
    .expect("valid month start");
    (next - Duration::days(1)).day() as i64
}

/// Creates schedule intervals for boolean habits. Entries must be newest first.
pub fn build_intervals(freq: Frequency, entries: &[Entry]) -> Vec<Interval> {
    let filtered: Vec<&Entry> = entries
        .iter()
        .filter(|entry| entry.value == YES_MANUAL)
        .collect();
    let num = freq.numerator.max(1) as usize;
    let den = freq.denominator.max(1);
    let mut intervals = Vec::new();
    if filtered.len() < num {
        return intervals;
    }
    for i in (num - 1)..filtered.len() {
        let begin = filtered[i].date;
        let center = filtered[(i + 1) - num].date;
        let mut size = den as i64;
        if den == 30 || den == 31 {
            size = if begin.day() as i64 == days_in_month(begin) {
                days_in_month(begin + Duration::days(1))
            } else {
                days_in_month(begin)
            };
        }
        if (center - begin).num_days() < size {
            let end = begin + Duration::days(size - 1);
            intervals.push(Interval { begin, center, end });
        }
    }
    intervals
}

/// Slides older intervals backward so that gaps disappear and streaks extend.
/// Intervals must be sorted newest first.
pub fn snap_intervals_together(intervals: &mut [Interval]) {
    for i in 1..intervals.len() {
        let curr = intervals[i];
        let next = intervals[i - 1];
        let gap_next_to_current = (curr.end - next.begin).num_days();
        let gap_center_to_end = (curr.end - curr.center).num_days();
        if gap_next_to_current >= 0 {
            let shift = gap_center_to_end.min(gap_next_to_current + 1).max(0);
            intervals[i] = Interval {
                begin: curr.begin - Duration::days(shift),
                center: curr.center,
                end: curr.end - Duration::days(shift),
            };
        }
    }
}

/// Builds entries for the given intervals. The result is newest first.
pub fn build_entries_from_interval(original: &[Entry], intervals: &[Interval]) -> Vec<Entry> {
    let Some(first) = original.first() else {
        return Vec::new();
    };
    let mut from = first.date;
    let mut to = first.date;
    for entry in original {
        if entry.date < from {
            from = entry.date;
        }
        if entry.date > to {
            to = entry.date;
        }
    }
    for interval in intervals {
        if interval.begin < from {
            from = interval.begin;
        }
        if interval.end > to {
            to = interval.end;
        }
    }

    let days = (to - from).num_days() as usize + 1;
    let mut result: Vec<Entry> = (0..days)
        .map(|offset| {
            let date = to - Duration::days(offset as i64);
            Entry::unknown(date)
        })
        .collect();

    for interval in intervals {
        let mut current = interval.end;
        while current >= interval.begin {
            let offset = (to - current).num_days() as usize;
            result[offset] = Entry::new(current, YES_AUTO, "");
            if current == interval.begin {
                break;
            }
            current -= Duration::days(1);
        }
    }

    for entry in original {
        let offset = (to - entry.date).num_days() as usize;
        let value = if result[offset].value == UNKNOWN
            || entry.value == SKIP
            || entry.value == YES_MANUAL
        {
            entry.value
        } else {
            YES_AUTO
        };
        result[offset] = Entry::new(entry.date, value, entry.notes.clone());
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    #[test]
    fn unix_round_trip() {
        let d = date(2026, 12, 31);
        assert_eq!(from_unix_ms(to_unix_ms(d)), d);
        assert_eq!(to_unix_ms(date(2000, 1, 1)), 946_684_800_000);
    }

    #[test]
    fn computes_boolean_entries_like_upstream() {
        let today = date(2015, 1, 25);
        let original = EntryList::from_entries([
            Entry::new(today - Duration::days(4), YES_MANUAL, ""),
            Entry::new(today - Duration::days(9), YES_MANUAL, ""),
            Entry::new(today - Duration::days(10), YES_MANUAL, ""),
        ]);
        let computed = EntryList::recompute_from(&original, Frequency::new(1, 3), false);
        let expected = vec![
            Entry::new(today - Duration::days(2), YES_AUTO, ""),
            Entry::new(today - Duration::days(3), YES_AUTO, ""),
            Entry::new(today - Duration::days(4), YES_MANUAL, ""),
            Entry::new(today - Duration::days(7), YES_AUTO, ""),
            Entry::new(today - Duration::days(8), YES_AUTO, ""),
            Entry::new(today - Duration::days(9), YES_MANUAL, ""),
            Entry::new(today - Duration::days(10), YES_MANUAL, ""),
            Entry::new(today - Duration::days(11), YES_AUTO, ""),
            Entry::new(today - Duration::days(12), YES_AUTO, ""),
        ];
        assert_eq!(computed.get_known(), expected);

        let empty = EntryList::recompute_from(&EntryList::new(), Frequency::new(1, 3), false);
        assert!(empty.get_known().is_empty());
    }

    #[test]
    fn computes_numerical_entries_like_upstream() {
        let today = date(2015, 1, 25);
        let original = EntryList::from_entries([
            Entry::new(today - Duration::days(4), 100, ""),
            Entry::new(today - Duration::days(9), 200, ""),
            Entry::new(today - Duration::days(10), 300, ""),
        ]);
        let computed = EntryList::recompute_from(&original, Frequency::daily(), true);
        assert_eq!(computed.get_known(), original.get_known());
    }

    fn day(offset: i64) -> NaiveDate {
        date(2015, 1, 25) - Duration::days(offset)
    }

    #[test]
    fn snaps_intervals_like_upstream() {
        let mut intervals = vec![
            Interval {
                begin: day(8),
                center: day(8),
                end: day(2),
            },
            Interval {
                begin: day(12),
                center: day(12),
                end: day(6),
            },
            Interval {
                begin: day(20),
                center: day(20),
                end: day(14),
            },
            Interval {
                begin: day(27),
                center: day(27),
                end: day(21),
            },
        ];
        snap_intervals_together(&mut intervals);
        assert_eq!(
            intervals,
            vec![
                Interval {
                    begin: day(8),
                    center: day(8),
                    end: day(2)
                },
                Interval {
                    begin: day(15),
                    center: day(12),
                    end: day(9)
                },
                Interval {
                    begin: day(22),
                    center: day(20),
                    end: day(16)
                },
                Interval {
                    begin: day(29),
                    center: day(27),
                    end: day(23)
                },
            ]
        );
    }

    #[test]
    fn builds_entries_from_intervals_like_upstream() {
        let entries = vec![
            Entry::new(day(1), YES_MANUAL, ""),
            Entry::new(day(2), NO, "Test"),
            Entry::new(day(4), NO, ""),
            Entry::new(day(5), YES_MANUAL, ""),
            Entry::new(day(10), YES_MANUAL, ""),
            Entry::new(day(11), NO, ""),
        ];
        let intervals = vec![
            Interval {
                begin: day(2),
                center: day(2),
                end: day(1),
            },
            Interval {
                begin: day(6),
                center: day(5),
                end: day(4),
            },
            Interval {
                begin: day(10),
                center: day(8),
                end: day(8),
            },
        ];
        let expected = vec![
            Entry::new(day(1), YES_MANUAL, ""),
            Entry::new(day(2), YES_AUTO, "Test"),
            Entry::new(day(3), UNKNOWN, ""),
            Entry::new(day(4), YES_AUTO, ""),
            Entry::new(day(5), YES_MANUAL, ""),
            Entry::new(day(6), YES_AUTO, ""),
            Entry::new(day(7), UNKNOWN, ""),
            Entry::new(day(8), YES_AUTO, ""),
            Entry::new(day(9), YES_AUTO, ""),
            Entry::new(day(10), YES_MANUAL, ""),
            Entry::new(day(11), NO, ""),
        ];
        assert_eq!(build_entries_from_interval(&entries, &intervals), expected);
    }

    #[test]
    fn builds_intervals_like_upstream() {
        let entries = vec![
            Entry::new(day(8), YES_MANUAL, ""),
            Entry::new(day(18), YES_MANUAL, ""),
            Entry::new(day(23), YES_MANUAL, ""),
        ];
        let expected = vec![
            Interval {
                begin: day(8),
                center: day(8),
                end: day(2),
            },
            Interval {
                begin: day(18),
                center: day(18),
                end: day(12),
            },
            Interval {
                begin: day(23),
                center: day(23),
                end: day(17),
            },
        ];
        assert_eq!(build_intervals(Frequency::new(1, 7), &entries), expected);
    }

    #[test]
    fn toggles_values_in_order() {
        assert_eq!(next_toggle_value(YES_AUTO, false, false), YES_MANUAL);
        assert_eq!(next_toggle_value(YES_MANUAL, true, false), SKIP);
        assert_eq!(next_toggle_value(YES_MANUAL, false, false), NO);
        assert_eq!(next_toggle_value(SKIP, true, false), NO);
        assert_eq!(next_toggle_value(NO, false, true), UNKNOWN);
        assert_eq!(next_toggle_value(NO, false, false), YES_MANUAL);
        assert_eq!(next_toggle_value(UNKNOWN, true, true), YES_MANUAL);
    }
}
