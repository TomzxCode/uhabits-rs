use chrono::{Duration, NaiveDate};

use crate::domain::{
    Entry, Frequency, HabitDraft, HabitType, Reminder, TargetType, NO, YES_MANUAL,
};
use crate::store::{Result, Store};

const HISTORY_DAYS: i64 = 150;

fn random(index: usize, offset: i64, salt: u64) -> f64 {
    let mut x = (index as u64).wrapping_mul(0x9E37_79B9_7F4A_7C15)
        ^ (offset as u64).wrapping_mul(0xBF58_476D_1CE4_E5B9)
        ^ salt.wrapping_mul(0x94D0_49BB_1331_11EB);
    x = x.wrapping_add(0x9E37_79B9_7F4A_7C15);
    x = (x ^ (x >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
    x = (x ^ (x >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
    x ^= x >> 31;
    ((x >> 11) as f64) / ((1u64 << 53) as f64)
}

struct BoolSpec {
    name: &'static str,
    question: &'static str,
    description: &'static str,
    color: i32,
    frequency: Frequency,
    reminder: Option<Reminder>,
    probability: f64,
    recent: [i32; 5],
}

struct NumberSpec {
    name: &'static str,
    question: &'static str,
    description: &'static str,
    color: i32,
    target_value: f64,
    unit: &'static str,
    reminder: Option<Reminder>,
    kind: NumberKind,
    recent: [i32; 5],
}

enum NumberKind {
    Run,
    Read,
}

fn reminder(hour: u8, minute: u8, days: u8) -> Option<Reminder> {
    Some(Reminder { hour, minute, days })
}

fn bool_specs() -> Vec<BoolSpec> {
    vec![
        BoolSpec {
            name: "Wake up early",
            question: "Did you wake up before 7:00 AM today?",
            description: "",
            color: 11,
            frequency: Frequency::daily(),
            reminder: reminder(6, 30, 127),
            probability: 0.84,
            recent: [YES_MANUAL, YES_MANUAL, NO, YES_MANUAL, NO],
        },
        BoolSpec {
            name: "Cook healthy dinner",
            question: "Did you cook a healthy dinner today?",
            description: "",
            color: 10,
            frequency: Frequency::daily(),
            reminder: reminder(18, 30, 127),
            probability: 0.78,
            recent: [YES_MANUAL, YES_MANUAL, NO, NO, NO],
        },
        BoolSpec {
            name: "Write journal",
            question: "Did you write in your journal today?",
            description: "",
            color: 11,
            frequency: Frequency::daily(),
            reminder: reminder(21, 30, 127),
            probability: 0.82,
            recent: [YES_MANUAL, NO, YES_MANUAL, YES_MANUAL, NO],
        },
        BoolSpec {
            name: "Track time",
            question: "Did you track your working time today?",
            description: "",
            color: 11,
            frequency: Frequency::daily(),
            reminder: reminder(17, 0, 0b1111100),
            probability: 0.9,
            recent: [YES_MANUAL, YES_MANUAL, YES_MANUAL, YES_MANUAL, YES_MANUAL],
        },
        BoolSpec {
            name: "Meditate",
            question: "Did you meditate for at least 10 minutes today?",
            description: "Ten quiet minutes before breakfast. Use the breath as an anchor.",
            color: 15,
            frequency: Frequency::daily(),
            reminder: reminder(7, 30, 127),
            probability: 0.86,
            recent: [YES_MANUAL, YES_MANUAL, YES_MANUAL, NO, YES_MANUAL],
        },
        BoolSpec {
            name: "Learn French",
            question: "Did you practice French today?",
            description: "",
            color: 2,
            frequency: Frequency::daily(),
            reminder: reminder(18, 0, 0b1111100),
            probability: 0.88,
            recent: [YES_MANUAL, YES_MANUAL, NO, YES_MANUAL, YES_MANUAL],
        },
        BoolSpec {
            name: "Play chess",
            question: "Did you play or study chess today?",
            description: "",
            color: 13,
            frequency: Frequency::new(3, 7),
            reminder: None,
            probability: 0.52,
            recent: [YES_MANUAL, YES_MANUAL, NO, NO, NO],
        },
        BoolSpec {
            name: "Practice guitar",
            question: "Did you practice guitar today?",
            description: "",
            color: 13,
            frequency: Frequency::new(3, 7),
            reminder: reminder(19, 0, 127),
            probability: 0.52,
            recent: [NO, NO, NO, YES_MANUAL, YES_MANUAL],
        },
        BoolSpec {
            name: "Call a friend",
            question: "Did you call a friend today?",
            description: "",
            color: 13,
            frequency: Frequency::new(1, 7),
            reminder: None,
            probability: 0.18,
            recent: [NO, YES_MANUAL, NO, NO, YES_MANUAL],
        },
    ]
}

fn number_specs() -> Vec<NumberSpec> {
    vec![
        NumberSpec {
            name: "Run",
            question: "How many miles did you run today?",
            description: "Easy pace, conversational effort.",
            color: 15,
            target_value: 1.0,
            unit: "miles",
            reminder: None,
            kind: NumberKind::Run,
            recent: [900, 1200, 1300, 0, 500],
        },
        NumberSpec {
            name: "Read books",
            question: "How many pages did you read today?",
            description: "A chapter before bed counts.",
            color: 2,
            target_value: 30.0,
            unit: "pages",
            reminder: reminder(20, 30, 127),
            kind: NumberKind::Read,
            recent: [50_000, 38_000, 65_000, 100_000, 10_000],
        },
    ]
}

impl Store {
    /// Seeds a set of realistic example habits when the database is empty.
    /// Returns the number of habits inserted.
    pub fn seed_demo(&mut self, today: NaiveDate) -> Result<usize> {
        if !self.load_habits()?.is_empty() {
            return Ok(0);
        }
        let mut count = 0;
        let bool_count = bool_specs().len();

        for (index, spec) in bool_specs().into_iter().enumerate() {
            let mut entries = Vec::new();
            for offset in 0..=HISTORY_DAYS {
                let date = today - Duration::days(offset);
                let value = if offset < 5 {
                    spec.recent[offset as usize]
                } else if random(index, offset, 17) < spec.probability {
                    YES_MANUAL
                } else {
                    NO
                };
                let notes = match (spec.name, offset) {
                    ("Wake up early", 0) => "Up before the alarm.",
                    ("Meditate", 1) => "Ten-minute breathing session.",
                    ("Write journal", 2) => "Wrote about the week ahead.",
                    _ => "",
                };
                entries.push(Entry::new(date, value, notes));
            }
            let draft = HabitDraft {
                name: spec.name.to_string(),
                question: spec.question.to_string(),
                description: spec.description.to_string(),
                frequency: spec.frequency,
                color: spec.color,
                archived: false,
                habit_type: HabitType::YesNo,
                target_type: TargetType::AtLeast,
                target_value: 0.0,
                unit: String::new(),
                reminder: spec.reminder,
                uuid: String::new(),
            };
            let habit = self.insert_habit(draft)?;
            self.replace_entries(habit.id, &entries)?;
            count += 1;
        }

        let number_offset = bool_count;
        for (local_index, spec) in number_specs().into_iter().enumerate() {
            let idx = number_offset + local_index;
            let mut entries = Vec::new();
            for offset in 0..=HISTORY_DAYS {
                let date = today - Duration::days(offset);
                let value = if offset < 5 {
                    spec.recent[offset as usize]
                } else {
                    match spec.kind {
                        NumberKind::Run => {
                            let roll = random(idx, offset, 31);
                            if roll < 0.22 {
                                0
                            } else {
                                let miles = 0.5 + random(idx, offset, 47) * 2.1;
                                (miles * 10.0).round() as i32 * 100
                            }
                        }
                        NumberKind::Read => {
                            let pages = 5.0 + random(idx, offset, 59) * 90.0;
                            let rounded = (pages / 5.0).round() * 5.0;
                            (rounded as i32) * 1000
                        }
                    }
                };
                let notes = match (spec.name, offset) {
                    ("Run", 1) => "Morning run in the park.",
                    ("Read books", 2) => "Finished a chapter before bed.",
                    _ => "",
                };
                entries.push(Entry::new(date, value, notes));
            }
            let draft = HabitDraft {
                name: spec.name.to_string(),
                question: spec.question.to_string(),
                description: spec.description.to_string(),
                frequency: Frequency::daily(),
                color: spec.color,
                archived: false,
                habit_type: HabitType::Numerical,
                target_type: TargetType::AtLeast,
                target_value: spec.target_value,
                unit: spec.unit.to_string(),
                reminder: spec.reminder,
                uuid: String::new(),
            };
            let habit = self.insert_habit(draft)?;
            self.replace_entries(habit.id, &entries)?;
            count += 1;
        }

        // Place numerical habits beside Meditate, matching Loop's sample layout.
        let habits = self.load_habits()?;
        let find = |name: &str| {
            habits
                .iter()
                .find(|habit| habit.name == name)
                .map(|habit| habit.id)
        };
        if let (Some(run), Some(learn)) = (find("Run"), find("Learn French")) {
            self.move_habit(run, learn)?;
        }
        let habits = self.load_habits()?;
        let find = |name: &str| {
            habits
                .iter()
                .find(|habit| habit.name == name)
                .map(|habit| habit.id)
        };
        if let (Some(read), Some(learn)) = (find("Read books"), find("Learn French")) {
            self.move_habit(read, learn)?;
        }
        Ok(count)
    }
}
