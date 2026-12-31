use std::collections::BTreeMap;

use chrono::{Duration, NaiveDate};

use super::entry::EntryList;
use super::habit::{Habit, TargetType};
use super::score::compute_scores;
use super::stats::{best_streaks, compute_streaks, Streak};

/// All derived data for a habit on a reference day.
#[derive(Clone, Debug)]
pub struct Analysis {
    pub original: EntryList,
    pub computed: EntryList,
    pub scores: BTreeMap<NaiveDate, f64>,
    pub streaks: Vec<Streak>,
    pub best_streaks: Vec<Streak>,
}

pub fn analyze(habit: &Habit, original: EntryList, today: NaiveDate) -> Analysis {
    let computed = EntryList::recompute_from(&original, habit.frequency, habit.is_numerical());
    let scores = compute_scores(habit, &computed, today);
    let to = today + Duration::days(30);
    let oldest = computed.oldest_date().unwrap_or(today);
    let from = oldest.min(to);
    let streaks = compute_streaks(
        &computed,
        from,
        to,
        habit.is_numerical(),
        habit.target_value,
        habit.target_type,
    );
    let best_streaks = best_streaks(&streaks, 10);
    Analysis {
        original,
        computed,
        scores,
        streaks,
        best_streaks,
    }
}

impl Analysis {
    pub fn completed_today(&self, habit: &Habit, today: NaiveDate) -> bool {
        habit.is_completed(self.computed.get(today).value)
    }

    pub fn current_streak(&self, today: NaiveDate) -> Option<Streak> {
        self.streaks
            .iter()
            .copied()
            .find(|streak| streak.end == today)
    }

    pub fn is_at_most_target(&self, habit: &Habit) -> bool {
        habit.target_type == TargetType::AtMost
    }
}
