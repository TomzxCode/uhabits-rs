//! Domain model for habit tracking.
//!
//! Scoring, entry interpolation, streaks, and frequency handling follow Loop
//! Habit Tracker's algorithms so that scores and schedules match the upstream
//! application for the same checkmarks.

pub mod analysis;
pub mod entry;
pub mod habit;
pub mod score;
pub mod stats;

pub use analysis::{analyze, Analysis};
pub use entry::{
    build_entries_from_interval, build_intervals, from_unix_ms, next_toggle_value,
    snap_intervals_together, to_unix_ms, Entry, EntryList, Frequency, Interval, NO, SKIP, UNKNOWN,
    YES_AUTO, YES_MANUAL,
};
pub use habit::{
    days_label, format_number, frequency_label, reminder_label, weekday_bit_index, Habit,
    HabitDraft, HabitType, Reminder, TargetType,
};
pub use score::{compute_score, compute_scores, score_at};
pub use stats::{
    bucket_scores, count_skipped_days, grouped_sum, month_short_name, truncate_date,
    weekday_long_name, weekday_name, ScorePoint, Streak, TruncateField,
};
