use std::collections::BTreeMap;

use chrono::{Datelike, Duration, NaiveDate, Weekday};

use super::entry::{Entry, EntryList, SKIP, UNKNOWN, YES_MANUAL};
use super::habit::TargetType;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TruncateField {
    Day,
    Week,
    Month,
    Quarter,
    Year,
}

impl TruncateField {
    pub fn from_bucket(bucket: &str) -> Self {
        match bucket {
            "day" => Self::Day,
            "week" => Self::Week,
            "month" => Self::Month,
            "quarter" => Self::Quarter,
            "year" => Self::Year,
            _ => Self::Week,
        }
    }
}

/// Truncates a date to the start of its day, week, month, quarter, or year.
pub fn truncate_date(date: NaiveDate, field: TruncateField, first_weekday: u8) -> NaiveDate {
    match field {
        TruncateField::Day => date,
        TruncateField::Week => {
            let dow = date.weekday().num_days_from_sunday() as i64;
            let first = i64::from(first_weekday % 7);
            let delta = (dow - first).rem_euclid(7);
            date - Duration::days(delta)
        }
        TruncateField::Month => {
            NaiveDate::from_ymd_opt(date.year(), date.month(), 1).expect("valid month")
        }
        TruncateField::Quarter => {
            let month = ((date.month() - 1) / 3) * 3 + 1;
            NaiveDate::from_ymd_opt(date.year(), month, 1).expect("valid quarter")
        }
        TruncateField::Year => NaiveDate::from_ymd_opt(date.year(), 1, 1).expect("valid year"),
    }
}

/// Sums entries in buckets, newest bucket first.
///
/// Numerical habits keep positive values and treat SKIP as zero. Boolean habits
/// count manual checkmarks as 1000 so bars can share the same numeric scale.
pub fn grouped_sum(
    entries: &[Entry],
    field: TruncateField,
    first_weekday: u8,
    is_numerical: bool,
) -> Vec<Entry> {
    let mut sums: BTreeMap<NaiveDate, i32> = BTreeMap::new();
    for entry in entries {
        let value = if is_numerical {
            if entry.value == SKIP {
                0
            } else {
                entry.value.max(0)
            }
        } else if entry.value == YES_MANUAL {
            1000
        } else {
            0
        };
        let key = truncate_date(entry.date, field, first_weekday);
        *sums.entry(key).or_insert(0) += value;
    }
    sums.into_iter()
        .rev()
        .map(|(date, value)| Entry::new(date, value, ""))
        .collect()
}

/// Counts SKIP entries in buckets, newest bucket first.
pub fn count_skipped_days(
    entries: &[Entry],
    field: TruncateField,
    first_weekday: u8,
) -> Vec<Entry> {
    let mut sums: BTreeMap<NaiveDate, i32> = BTreeMap::new();
    for entry in entries {
        let value = i32::from(entry.value == SKIP);
        let key = truncate_date(entry.date, field, first_weekday);
        *sums.entry(key).or_insert(0) += value;
    }
    sums.into_iter()
        .rev()
        .map(|(date, value)| Entry::new(date, value, ""))
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ScorePoint {
    pub date: NaiveDate,
    pub value: f64,
}

/// Averages daily scores in buckets over an inclusive range, oldest first.
pub fn bucket_scores(
    scores: &BTreeMap<NaiveDate, f64>,
    from: NaiveDate,
    to: NaiveDate,
    field: TruncateField,
    first_weekday: u8,
) -> Vec<ScorePoint> {
    if from > to {
        return Vec::new();
    }
    let mut buckets: BTreeMap<NaiveDate, (f64, usize)> = BTreeMap::new();
    let mut current = from;
    while current <= to {
        let value = scores.get(&current).copied().unwrap_or(0.0);
        let key = truncate_date(current, field, first_weekday);
        let slot = buckets.entry(key).or_insert((0.0, 0));
        slot.0 += value;
        slot.1 += 1;
        current += Duration::days(1);
    }
    buckets
        .into_iter()
        .map(|(date, (sum, count))| ScorePoint {
            date,
            value: sum / count as f64,
        })
        .collect()
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Streak {
    pub start: NaiveDate,
    pub end: NaiveDate,
}

impl Streak {
    pub fn length(self) -> i64 {
        (self.end - self.start).num_days() + 1
    }

    pub fn contains(self, date: NaiveDate) -> bool {
        date >= self.start && date <= self.end
    }
}

/// Computes streaks from computed entries. Dates are newest first.
pub fn compute_streaks(
    computed: &EntryList,
    from: NaiveDate,
    to: NaiveDate,
    is_numerical: bool,
    target_value: f64,
    target_type: TargetType,
) -> Vec<Streak> {
    let dates: Vec<NaiveDate> = computed
        .get_by_interval(from, to)
        .into_iter()
        .filter(|entry| {
            let value = entry.value;
            if is_numerical {
                match target_type {
                    TargetType::AtLeast => value as f64 / 1000.0 >= target_value,
                    TargetType::AtMost => value != UNKNOWN && value as f64 / 1000.0 <= target_value,
                }
            } else {
                value > 0
            }
        })
        .map(|entry| entry.date)
        .collect();

    let Some(&first) = dates.first() else {
        return Vec::new();
    };
    let mut streaks = Vec::new();
    let mut begin = first;
    let mut end = first;
    for &current in &dates[1..] {
        if current == begin - Duration::days(1) {
            begin = current;
        } else {
            streaks.push(Streak { start: begin, end });
            begin = current;
            end = current;
        }
    }
    streaks.push(Streak { start: begin, end });
    streaks
}

/// Selects the longest streaks, newest first among ties, then orders the
/// selected streaks from newest to oldest, matching Loop's "Best streaks" card.
pub fn best_streaks(streaks: &[Streak], limit: usize) -> Vec<Streak> {
    let mut sorted = streaks.to_vec();
    sorted.sort_by(|a, b| b.length().cmp(&a.length()).then_with(|| b.end.cmp(&a.end)));
    sorted.truncate(limit);
    sorted.sort_by_key(|streak| std::cmp::Reverse(streak.end));
    sorted
}

pub fn weekday_name(weekday: Weekday) -> &'static str {
    match weekday {
        Weekday::Mon => "Mon",
        Weekday::Tue => "Tue",
        Weekday::Wed => "Wed",
        Weekday::Thu => "Thu",
        Weekday::Fri => "Fri",
        Weekday::Sat => "Sat",
        Weekday::Sun => "Sun",
    }
}

pub fn weekday_long_name(weekday: Weekday) -> &'static str {
    match weekday {
        Weekday::Mon => "Monday",
        Weekday::Tue => "Tuesday",
        Weekday::Wed => "Wednesday",
        Weekday::Thu => "Thursday",
        Weekday::Fri => "Friday",
        Weekday::Sat => "Saturday",
        Weekday::Sun => "Sunday",
    }
}

pub fn month_short_name(month: u32) -> &'static str {
    match month {
        1 => "Jan",
        2 => "Feb",
        3 => "Mar",
        4 => "Apr",
        5 => "May",
        6 => "Jun",
        7 => "Jul",
        8 => "Aug",
        9 => "Sep",
        10 => "Oct",
        11 => "Nov",
        _ => "Dec",
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::entry::{EntryList, YES_MANUAL};
    use crate::domain::habit::TargetType;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    #[test]
    fn groups_numerical_entries_like_upstream() {
        let offsets = [
            0, 5, 9, 15, 17, 21, 23, 27, 28, 35, 41, 45, 47, 53, 56, 62, 70, 73, 78, 83, 86, 94,
            101, 106, 113, 114, 120, 126, 130, 133, 141, 143, 148, 151, 157, 164, 166, 171, 173,
            176, 179, 183, 191, 259, 264, 268, 270, 275, 282, 284, 289, 295, 302, 306, 310, 315,
            323, 325, 328, 335, 343, 349, 351, 353, 357, 359, 360, 367, 372, 376, 380, 385, 393,
            400, 404, 412, 415, 418, 422, 425, 433, 437, 444, 449, 455, 460, 462, 465, 470, 471,
            479, 481, 485, 489, 494, 495, 500, 501, 503, 507,
        ];
        let values = [
            230, 306, 148, 281, 134, 285, 104, 158, 325, 236, 303, 210, 118, 124, 301, 201, 156,
            376, 347, 367, 396, 134, 160, 381, 155, 354, 231, 134, 164, 354, 236, 398, 199, 221,
            208, 397, 253, 276, 214, 341, 299, 221, 353, 250, 341, 168, 374, 205, 182, 217, 297,
            321, 104, 237, 294, 110, 136, 229, 102, 271, 250, 294, 158, 319, 379, 126, 282, 155,
            288, 159, 215, 247, 207, 226, 244, 158, 371, 219, 272, 228, 350, 153, 356, 279, 394,
            202, 213, 214, 112, 248, 139, 245, 165, 256, 370, 187, 208, 231, 341, 312,
        ];
        let reference = date(2014, 6, 1);
        let mut entries = EntryList::new();
        for (offset, value) in offsets.iter().zip(values.iter()) {
            entries.add(Entry::new(reference - Duration::days(*offset), *value, ""));
        }
        let known = entries.get_known();
        let by_month = grouped_sum(&known, TruncateField::Month, 0, true);
        assert_eq!(by_month.len(), 17);
        assert_eq!(by_month[0], Entry::new(date(2014, 6, 1), 230, ""));
        assert_eq!(by_month[6], Entry::new(date(2013, 12, 1), 1988, ""));
        assert_eq!(by_month[12], Entry::new(date(2013, 5, 1), 1271, ""));
        let by_quarter = grouped_sum(&known, TruncateField::Quarter, 0, true);
        assert_eq!(by_quarter[0].value, 3263);
        assert_eq!(by_quarter[3].value, 3838);
        assert_eq!(by_quarter[5].value, 4975);
        let by_year = grouped_sum(&known, TruncateField::Year, 0, true);
        assert_eq!(by_year[0].value, 8227);
        assert_eq!(by_year[1].value, 16172);
    }

    #[test]
    fn streaks_ignore_lapses_and_count_auto_days() {
        let today = date(2026, 12, 31);
        let mut original = EntryList::new();
        original.add(Entry::new(today, YES_MANUAL, ""));
        original.add(Entry::new(today - Duration::days(1), YES_MANUAL, ""));
        original.add(Entry::new(today - Duration::days(2), 0, ""));
        original.add(Entry::new(today - Duration::days(3), YES_MANUAL, ""));
        let computed = EntryList::from_entries([
            Entry::new(today, 2, ""),
            Entry::new(today - Duration::days(1), 2, ""),
            Entry::new(today - Duration::days(2), 0, ""),
            Entry::new(today - Duration::days(3), 2, ""),
        ]);
        let streaks = compute_streaks(
            &computed,
            today - Duration::days(5),
            today,
            false,
            0.0,
            TargetType::AtLeast,
        );
        assert_eq!(
            streaks,
            vec![
                Streak {
                    start: today - Duration::days(1),
                    end: today
                },
                Streak {
                    start: today - Duration::days(3),
                    end: today - Duration::days(3)
                },
            ]
        );
        let best = best_streaks(&streaks, 2);
        assert_eq!(best[0].length(), 2);
        assert_eq!(best[1].length(), 1);
    }
}
