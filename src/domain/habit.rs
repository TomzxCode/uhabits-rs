use chrono::Weekday;
use serde::{Deserialize, Serialize};

use super::entry::Frequency;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum HabitType {
    #[default]
    YesNo,
    Numerical,
}

impl HabitType {
    pub fn as_i32(self) -> i32 {
        match self {
            Self::YesNo => 0,
            Self::Numerical => 1,
        }
    }

    pub fn from_i32(value: i32) -> Self {
        match value {
            1 => Self::Numerical,
            _ => Self::YesNo,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TargetType {
    #[default]
    AtLeast,
    AtMost,
}

impl TargetType {
    pub fn as_i32(self) -> i32 {
        match self {
            Self::AtLeast => 0,
            Self::AtMost => 1,
        }
    }

    pub fn from_i32(value: i32) -> Self {
        match value {
            1 => Self::AtMost,
            _ => Self::AtLeast,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::AtLeast => "At least",
            Self::AtMost => "At most",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Reminder {
    pub hour: u8,
    pub minute: u8,
    /// Bitmask in Loop's order: bit 0 Saturday, 1 Sunday, 2 Monday, ... 6 Friday.
    pub days: u8,
}

/// Maps a weekday to Loop Habit Tracker's weekday bit position.
pub fn weekday_bit_index(weekday: Weekday) -> u8 {
    ((weekday.num_days_from_sunday() + 1) % 7) as u8
}

pub fn weekday_is_selected(mask: u8, weekday: Weekday) -> bool {
    mask & (1 << weekday_bit_index(weekday)) != 0
}

impl Reminder {
    pub fn fires_on(self, weekday: Weekday) -> bool {
        weekday_is_selected(self.days, weekday)
    }

    pub fn time_label(self) -> String {
        format_time(self.hour, self.minute)
    }
}

pub fn format_time(hour: u8, minute: u8) -> String {
    let suffix = if hour < 12 { "AM" } else { "PM" };
    let display_hour = match hour % 12 {
        0 => 12,
        other => other,
    };
    format!("{}:{:02} {}", display_hour, minute, suffix)
}

/// Returns a human readable weekday list for a Loop weekday mask.
pub fn days_label(mask: u8) -> String {
    let mask = mask & 0x7f;
    if mask == 0 {
        return "No days".to_string();
    }
    if mask == 0x7f {
        return "Every day".to_string();
    }
    // Monday first, matching how the editor presents the days.
    const DAYS: [(u8, &str, &str); 7] = [
        (2, "Mon", "Monday"),
        (3, "Tue", "Tuesday"),
        (4, "Wed", "Wednesday"),
        (5, "Thu", "Thursday"),
        (6, "Fri", "Friday"),
        (0, "Sat", "Saturday"),
        (1, "Sun", "Sunday"),
    ];
    let selected: Vec<(u8, &str, &str)> = DAYS
        .iter()
        .copied()
        .filter(|(bit, _, _)| mask & (1 << bit) != 0)
        .collect();
    if selected.len() == 1 {
        return selected[0].2.to_string();
    }
    if selected.len() == 5 && mask & 0b11 == 0 {
        return "Weekdays".to_string();
    }
    if selected.len() == 2 && mask & 0b11 == 0b11 {
        return "Weekends".to_string();
    }
    selected
        .iter()
        .map(|(_, short, _)| *short)
        .collect::<Vec<_>>()
        .join(", ")
}

pub fn format_number(value: f64) -> String {
    if !value.is_finite() {
        return "0".to_string();
    }
    let mut text = format!("{:.2}", value);
    if text.contains('.') {
        while text.ends_with('0') {
            text.pop();
        }
        if text.ends_with('.') {
            text.pop();
        }
    }
    if text == "-0" {
        "0".to_string()
    } else {
        text
    }
}

/// Formats a frequency the same way Loop Habit Tracker does.
pub fn frequency_label(freq: Frequency) -> String {
    let num = freq.numerator;
    let den = freq.denominator;
    if num == 1 && (den == 30 || den == 31) {
        "Every month".to_string()
    } else if den == 30 || den == 31 {
        format!("{num} times per month")
    } else if num == 1 && den == 1 {
        "Every day".to_string()
    } else if num == 1 && den == 7 {
        "Every week".to_string()
    } else if num == 1 && den > 1 {
        format!("Every {den} days")
    } else if den == 7 {
        format!("{num} times per week")
    } else {
        format!("{num} times in {den} days")
    }
}

pub fn reminder_label(reminder: Reminder) -> String {
    format!("{}, {}", days_label(reminder.days), reminder.time_label())
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Habit {
    pub id: i64,
    pub name: String,
    pub question: String,
    pub description: String,
    pub frequency: Frequency,
    pub color: i32,
    pub position: i32,
    pub archived: bool,
    #[serde(rename = "type")]
    pub habit_type: HabitType,
    pub target_type: TargetType,
    pub target_value: f64,
    pub unit: String,
    pub reminder: Option<Reminder>,
    pub uuid: String,
}

impl Habit {
    pub fn is_numerical(&self) -> bool {
        self.habit_type == HabitType::Numerical
    }

    pub fn is_completed(&self, value: i32) -> bool {
        if self.is_numerical() {
            let actual = value as f64 / 1000.0;
            match self.target_type {
                TargetType::AtLeast => {
                    value != super::entry::UNKNOWN && actual >= self.target_value
                }
                TargetType::AtMost => {
                    value != super::entry::UNKNOWN
                        && value != super::entry::SKIP
                        && actual <= self.target_value
                }
            }
        } else {
            value != super::entry::NO && value != super::entry::UNKNOWN
        }
    }

    pub fn target_summary(&self) -> String {
        if !self.is_numerical() {
            return String::new();
        }
        let unit = if self.unit.trim().is_empty() {
            String::new()
        } else {
            format!(" {}", self.unit.trim())
        };
        format!(
            "{} {}{}",
            self.target_type.label(),
            format_number(self.target_value),
            unit
        )
    }
}

/// Fields accepted from the editor when creating or updating a habit.
#[derive(Clone, Debug, PartialEq)]
pub struct HabitDraft {
    pub name: String,
    pub question: String,
    pub description: String,
    pub frequency: Frequency,
    pub color: i32,
    pub archived: bool,
    pub habit_type: HabitType,
    pub target_type: TargetType,
    pub target_value: f64,
    pub unit: String,
    pub reminder: Option<Reminder>,
    pub uuid: String,
}

impl HabitDraft {
    pub fn into_habit(self, id: i64, position: i32) -> Habit {
        Habit {
            id,
            name: self.name,
            question: self.question,
            description: self.description,
            frequency: self.frequency,
            color: self.color,
            position,
            archived: self.archived,
            habit_type: self.habit_type,
            target_type: self.target_type,
            target_value: self.target_value,
            unit: self.unit,
            reminder: self.reminder,
            uuid: self.uuid,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn weekday_bits_match_loop() {
        assert_eq!(weekday_bit_index(Weekday::Sat), 0);
        assert_eq!(weekday_bit_index(Weekday::Sun), 1);
        assert_eq!(weekday_bit_index(Weekday::Mon), 2);
        assert_eq!(weekday_bit_index(Weekday::Fri), 6);
        assert!(weekday_is_selected(0b1111100, Weekday::Wed));
        assert!(!weekday_is_selected(0b1111100, Weekday::Sun));
    }

    #[test]
    fn labels_days_and_times() {
        assert_eq!(days_label(127), "Every day");
        assert_eq!(days_label(0b1111100), "Weekdays");
        assert_eq!(days_label(0b0000011), "Weekends");
        assert_eq!(days_label(1 << 2), "Monday");
        assert_eq!(format_time(7, 30), "7:30 AM");
        assert_eq!(format_time(0, 5), "12:05 AM");
        assert_eq!(format_time(12, 0), "12:00 PM");
        assert_eq!(format_time(19, 45), "7:45 PM");
    }

    #[test]
    fn formats_frequencies() {
        assert_eq!(frequency_label(Frequency::new(1, 1)), "Every day");
        assert_eq!(frequency_label(Frequency::new(1, 7)), "Every week");
        assert_eq!(frequency_label(Frequency::new(3, 7)), "3 times per week");
        assert_eq!(frequency_label(Frequency::new(1, 30)), "Every month");
        assert_eq!(frequency_label(Frequency::new(2, 30)), "2 times per month");
        assert_eq!(frequency_label(Frequency::new(1, 2)), "Every 2 days");
        assert_eq!(frequency_label(Frequency::new(2, 5)), "2 times in 5 days");
    }

    #[test]
    fn formats_numbers() {
        assert_eq!(format_number(8.0), "8");
        assert_eq!(format_number(0.9), "0.9");
        assert_eq!(format_number(10.25), "10.25");
        assert_eq!(format_number(-0.0), "0");
    }
}
