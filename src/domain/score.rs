use std::collections::BTreeMap;

use chrono::{Duration, NaiveDate};

use super::entry::{EntryList, SKIP, YES_MANUAL};
use super::habit::{Habit, TargetType};

/// Loop Habit Tracker's habit strength update for one day.
pub fn compute_score(frequency: f64, previous_score: f64, checkmark_value: f64) -> f64 {
    let multiplier = 0.5_f64.powf(frequency.sqrt() / 13.0);
    previous_score * multiplier + checkmark_value * (1.0 - multiplier)
}

/// Computes daily scores from the oldest known entry through `today + 30 days`.
///
/// The formula mirrors `ScoreList.recompute` in Loop Habit Tracker, including
/// rolling windows for boolean and numerical habits and the doubled windows for
/// non-daily boolean habits.
pub fn compute_scores(
    habit: &Habit,
    computed: &EntryList,
    today: NaiveDate,
) -> BTreeMap<NaiveDate, f64> {
    let mut map = BTreeMap::new();
    if computed.is_empty() {
        return map;
    }
    let to = today + Duration::days(30);
    let oldest = computed.oldest_date().unwrap_or(today);
    let from = oldest.min(to);
    let values: Vec<i32> = computed
        .get_by_interval(from, to)
        .into_iter()
        .map(|entry| entry.value)
        .collect();

    let is_numerical = habit.is_numerical();
    let at_most = is_numerical && habit.target_type == TargetType::AtMost;
    let frequency = habit.frequency.to_f64();
    let mut numerator = habit.frequency.numerator as f64;
    let mut denominator = habit.frequency.denominator.max(1) as usize;
    if !is_numerical && frequency < 1.0 {
        numerator *= 2.0;
        denominator *= 2;
    }

    let mut rolling_sum = 0.0_f64;
    let mut previous_value = if at_most { 1.0 } else { 0.0 };

    for i in 0..values.len() {
        let offset = values.len() - i - 1;
        if is_numerical {
            rolling_sum += f64::from(values[offset].max(0));
            if offset + denominator < values.len() {
                rolling_sum -= f64::from(values[offset + denominator].max(0));
            }
            let normalized_rolling_sum = rolling_sum / 1000.0;
            if values[offset] != SKIP {
                let percentage_completed = if !at_most {
                    if habit.target_value > 0.0 {
                        (normalized_rolling_sum / habit.target_value).min(1.0)
                    } else {
                        1.0
                    }
                } else if habit.target_value > 0.0 {
                    (1.0 - (normalized_rolling_sum - habit.target_value) / habit.target_value)
                        .clamp(0.0, 1.0)
                } else if normalized_rolling_sum > 0.0 {
                    0.0
                } else {
                    1.0
                };
                previous_value = compute_score(frequency, previous_value, percentage_completed);
            }
        } else {
            if values[offset] == YES_MANUAL {
                rolling_sum += 1.0;
            }
            if offset + denominator < values.len() && values[offset + denominator] == YES_MANUAL {
                rolling_sum -= 1.0;
            }
            if values[offset] != SKIP {
                let percentage_completed = (rolling_sum / numerator).min(1.0);
                previous_value = compute_score(frequency, previous_value, percentage_completed);
            }
        }
        let date = from + Duration::days(i as i64);
        map.insert(date, previous_value);
    }
    map
}

pub fn score_at(scores: &BTreeMap<NaiveDate, f64>, date: NaiveDate) -> f64 {
    scores.get(&date).copied().unwrap_or(0.0)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::entry::{Entry, EntryList, Frequency, NO, SKIP, YES_MANUAL};
    use crate::domain::habit::{Habit, HabitType, Reminder, TargetType};
    use chrono::{Duration, NaiveDate};

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    fn habit(habit_type: HabitType, frequency: Frequency) -> Habit {
        Habit {
            id: 1,
            name: "Test".to_string(),
            question: String::new(),
            description: String::new(),
            frequency,
            color: 11,
            position: 0,
            archived: false,
            habit_type,
            target_type: TargetType::AtLeast,
            target_value: if habit_type == HabitType::Numerical {
                2.0
            } else {
                0.0
            },
            unit: if habit_type == HabitType::Numerical {
                "x".to_string()
            } else {
                String::new()
            },
            reminder: None::<Reminder>,
            uuid: "test".to_string(),
        }
    }

    fn scores_for(
        habit: &Habit,
        original: EntryList,
        today: NaiveDate,
    ) -> BTreeMap<NaiveDate, f64> {
        let computed = EntryList::recompute_from(&original, habit.frequency, habit.is_numerical());
        compute_scores(habit, &computed, today)
    }

    fn assert_close(expected: f64, actual: f64) {
        assert!(
            (expected - actual).abs() <= 1e-6,
            "expected {expected}, got {actual}"
        );
    }

    #[test]
    fn daily_boolean_scores_match_upstream() {
        let today = date(2026, 12, 31);
        let mut original = EntryList::new();
        for i in 0..20 {
            original.add(Entry::new(today - Duration::days(i), YES_MANUAL, ""));
        }
        let h = habit(HabitType::YesNo, Frequency::daily());
        let scores = scores_for(&h, original, today);
        let expected = [
            0.655747, 0.636894, 0.617008, 0.596033, 0.573910, 0.550574, 0.525961, 0.500000,
            0.472617, 0.443734, 0.413270, 0.381137, 0.347244, 0.311495, 0.273788, 0.234017,
            0.192067, 0.147820, 0.101149, 0.051922, 0.000000,
        ];
        for (i, value) in expected.iter().enumerate() {
            assert_close(*value, score_at(&scores, today - Duration::days(i as i64)));
        }
    }

    #[test]
    fn skips_do_not_change_boolean_score() {
        let today = date(2026, 12, 31);
        let mut original = EntryList::new();
        for i in 0..20 {
            original.add(Entry::new(today - Duration::days(i), YES_MANUAL, ""));
        }
        for day in [5, 10, 11] {
            original.add(Entry::new(today - Duration::days(day), SKIP, ""));
        }
        let h = habit(HabitType::YesNo, Frequency::daily());
        let scores = scores_for(&h, original, today);
        let expected = [
            0.596033, 0.573910, 0.550574, 0.525961, 0.500000, 0.472617, 0.472617, 0.443734,
            0.413270, 0.381137, 0.347244, 0.347244, 0.347244, 0.311495, 0.273788, 0.234017,
            0.192067, 0.147820, 0.101149, 0.051922, 0.000000,
        ];
        for (i, value) in expected.iter().enumerate() {
            assert_close(*value, score_at(&scores, today - Duration::days(i as i64)));
        }
    }

    #[test]
    fn non_daily_boolean_scores_converge_like_upstream() {
        let today = date(2026, 12, 31);
        let mut original = EntryList::new();
        let pattern = [YES_MANUAL, YES_MANUAL, NO, NO, NO, NO, NO];
        for week in 0..100 {
            for (day, value) in pattern.iter().enumerate() {
                let offset = week * 7 + day;
                original.add(Entry::new(
                    today - Duration::days(offset as i64),
                    *value,
                    "",
                ));
            }
        }
        let mut h = habit(HabitType::YesNo, Frequency::new(3, 7));
        let scores = scores_for(&h, original.clone(), today);
        assert_close(2.0 / 3.0, score_at(&scores, today));

        h.frequency = Frequency::new(4, 7);
        let scores = scores_for(&h, original, today);
        assert_close(0.5, score_at(&scores, today));
    }

    #[test]
    fn irregular_weekly_habit_reaches_full_score() {
        let today = date(2026, 12, 31);
        let mut original = EntryList::new();
        for k in 0..100 {
            let recent = k * 14;
            let older = k * 14 + 13;
            original.add(Entry::new(today - Duration::days(recent), YES_MANUAL, ""));
            original.add(Entry::new(today - Duration::days(older), YES_MANUAL, ""));
        }
        let h = habit(HabitType::YesNo, Frequency::new(1, 7));
        let scores = scores_for(&h, original, today);
        assert!(score_at(&scores, today) > 0.999);
    }

    #[test]
    fn daily_habit_reaches_high_score_in_three_months() {
        let today = date(2026, 12, 31);
        let mut original = EntryList::new();
        for i in 0..90 {
            original.add(Entry::new(today - Duration::days(i), YES_MANUAL, ""));
        }
        let h = habit(HabitType::YesNo, Frequency::daily());
        let scores = scores_for(&h, original, today);
        assert!(score_at(&scores, today) > 0.99);
    }

    #[test]
    fn numerical_at_least_scores_match_upstream() {
        let today = date(2026, 12, 31);
        let mut original = EntryList::new();
        for i in 0..20 {
            original.add(Entry::new(today - Duration::days(i), 2000, ""));
        }
        let h = habit(HabitType::Numerical, Frequency::daily());
        let scores = scores_for(&h, original, today);
        assert_close(0.655747, score_at(&scores, today));
        assert_close(0.051922, score_at(&scores, today - Duration::days(19)));
    }

    #[test]
    fn numerical_at_least_matches_progress() {
        let today = date(2026, 12, 31);
        let mut original = EntryList::new();
        for i in 0..500 {
            original.add(Entry::new(today - Duration::days(i), 1000, ""));
        }
        let h = habit(HabitType::Numerical, Frequency::daily());
        let scores = scores_for(&h, original, today);
        assert_close(0.5, score_at(&scores, today));
    }

    #[test]
    fn numerical_at_most_scores_match_upstream() {
        let today = date(2026, 12, 31);
        let mut original = EntryList::new();
        original.add(Entry::new(today - Duration::days(20), 1000, ""));
        for i in 0..20 {
            original.add(Entry::new(today - Duration::days(i), 5000, ""));
        }
        let mut h = habit(HabitType::Numerical, Frequency::daily());
        h.target_type = TargetType::AtMost;
        let scores = scores_for(&h, original, today);
        assert_close(0.344253, score_at(&scores, today));
        assert_close(0.948078, score_at(&scores, today - Duration::days(19)));
        assert_close(1.0, score_at(&scores, today - Duration::days(20)));
    }

    #[test]
    fn frequency_change_affects_score() {
        let today = date(2026, 12, 31);
        let mut original = EntryList::new();
        for i in 0..20 {
            original.add(Entry::new(today - Duration::days(i), 2000, ""));
        }
        let mut h = habit(HabitType::Numerical, Frequency::daily());
        let scores = scores_for(&h, original.clone(), today);
        assert_close(0.655747, score_at(&scores, today));

        let original2 = EntryList::from_entries(
            (0..2).map(|i| Entry::new(today - Duration::days(i), 2000, "")),
        );
        let scores = scores_for(&h, original2.clone(), today);
        assert_close(0.101149, score_at(&scores, today));
        h.frequency = Frequency::new(1, 2);
        let scores = scores_for(&h, original2, today);
        assert_close(0.072631, score_at(&scores, today));
    }
}
