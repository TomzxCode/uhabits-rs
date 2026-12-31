use std::collections::HashMap;
use std::io::{Cursor, Write};

use chrono::{Duration, NaiveDate};
use rusqlite::{params, OptionalExtension};
use serde::{Deserialize, Serialize};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

use super::{Result, Store, StoreError};
use crate::domain::{
    analyze, frequency_label, to_unix_ms, Entry, EntryList, Frequency, Habit, HabitDraft,
    HabitType, Reminder, TargetType,
};

pub const LIGHT_PALETTE: [&str; 20] = [
    "#D32F2F", "#E64A19", "#F57C00", "#FF8F00", "#F9A825", "#AFB42B", "#7CB342", "#388E3C",
    "#00897B", "#00ACC1", "#039BE5", "#1976D2", "#303F9F", "#5E35B1", "#8E24AA", "#D81B60",
    "#5D4037", "#303030", "#757575", "#aaaaaa",
];

pub const PALETTE_NAMES: [&str; 20] = [
    "Red",
    "Deep orange",
    "Orange",
    "Amber",
    "Yellow",
    "Lime",
    "Light green",
    "Green",
    "Teal",
    "Cyan",
    "Light blue",
    "Blue",
    "Indigo",
    "Deep purple",
    "Purple",
    "Pink",
    "Brown",
    "Dark grey",
    "Grey",
    "Light grey",
];

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ImportSummary {
    pub imported: usize,
    pub updated: usize,
    pub entries: usize,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Backup {
    pub version: u32,
    pub exported_at: String,
    pub habits: Vec<BackupHabit>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BackupHabit {
    pub uuid: String,
    pub name: String,
    #[serde(default)]
    pub question: String,
    #[serde(default)]
    pub description: String,
    pub frequency_numerator: i32,
    pub frequency_denominator: i32,
    pub color: i32,
    #[serde(default)]
    pub archived: bool,
    #[serde(rename = "type", default)]
    pub habit_type: HabitType,
    #[serde(default)]
    pub target_type: TargetType,
    #[serde(default)]
    pub target_value: f64,
    #[serde(default)]
    pub unit: String,
    #[serde(default)]
    pub reminder_hour: Option<u8>,
    #[serde(default)]
    pub reminder_minute: Option<u8>,
    #[serde(default = "default_reminder_days")]
    pub reminder_days: u8,
    #[serde(default)]
    pub entries: Vec<BackupEntry>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct BackupEntry {
    pub date: NaiveDate,
    pub value: i32,
    #[serde(default)]
    pub notes: String,
}

fn default_reminder_days() -> u8 {
    127
}

fn csv_escape(field: &str) -> String {
    if field.contains(',') || field.contains('"') || field.contains('\n') || field.contains('\r') {
        format!("\"{}\"", field.replace('"', "\"\""))
    } else {
        field.to_string()
    }
}

fn csv_line(fields: &[String]) -> String {
    let mut line = fields
        .iter()
        .map(|field| csv_escape(field))
        .collect::<Vec<_>>()
        .join(",");
    line.push('\n');
    line
}

fn sanitize_filename(name: &str) -> String {
    let clean: String = name
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '.' | '_' | '-'))
        .take(100)
        .collect();
    let trimmed = clean.trim();
    if trimmed.is_empty() {
        "Habit".to_string()
    } else {
        trimmed.to_string()
    }
}

fn dates_desc(from: NaiveDate, to: NaiveDate) -> Vec<NaiveDate> {
    let mut dates = Vec::new();
    if from > to {
        return dates;
    }
    let mut current = to;
    loop {
        dates.push(current);
        if current == from {
            break;
        }
        current -= Duration::days(1);
    }
    dates
}

fn csv_bool(value: bool) -> String {
    if value { "true" } else { "false" }.to_string()
}

impl Store {
    pub fn habit_names_by_id(&self) -> Result<HashMap<i64, String>> {
        Ok(self
            .load_habits()?
            .into_iter()
            .map(|habit| (habit.id, habit.name))
            .collect())
    }

    /// Builds a JSON backup containing every habit and its original entries.
    pub fn export_json(&self, today: NaiveDate) -> Result<String> {
        let mut habits = Vec::new();
        for habit in self.load_habits()? {
            let entries = self
                .load_original_entries(habit.id)?
                .get_known()
                .into_iter()
                .map(|entry| BackupEntry {
                    date: entry.date,
                    value: entry.value,
                    notes: entry.notes,
                })
                .collect();
            habits.push(BackupHabit {
                uuid: habit.uuid,
                name: habit.name,
                question: habit.question,
                description: habit.description,
                frequency_numerator: habit.frequency.numerator,
                frequency_denominator: habit.frequency.denominator,
                color: habit.color,
                archived: habit.archived,
                habit_type: habit.habit_type,
                target_type: habit.target_type,
                target_value: habit.target_value,
                unit: habit.unit,
                reminder_hour: habit.reminder.map(|r| r.hour),
                reminder_minute: habit.reminder.map(|r| r.minute),
                reminder_days: habit.reminder.map(|r| r.days).unwrap_or(127),
                entries,
            });
        }
        let backup = Backup {
            version: 1,
            exported_at: format!(
                "{}",
                today.and_hms_opt(0, 0, 0).expect("midnight").and_utc()
            ),
            habits,
        };
        Ok(serde_json::to_string_pretty(&backup)?)
    }

    /// Imports a JSON backup created by `export_json`, upserting by UUID.
    pub fn import_json(&mut self, data: &str) -> Result<ImportSummary> {
        let backup: Backup = serde_json::from_str(data)?;
        if backup.version != 1 {
            return Err(StoreError::Invalid(format!(
                "Unsupported backup version {}.",
                backup.version
            )));
        }
        let mut summary = ImportSummary::default();
        let tx = self.conn.transaction()?;
        let mut max_position: i32 = tx.query_row(
            "SELECT COALESCE(MAX(position), -1) FROM Habits",
            [],
            |row| row.get(0),
        )?;
        for item in backup.habits {
            if item.name.trim().is_empty() {
                continue;
            }
            let uuid = if item.uuid.trim().is_empty() {
                uuid::Uuid::new_v4().simple().to_string()
            } else {
                item.uuid.clone()
            };
            let reminder = match (item.reminder_hour, item.reminder_minute) {
                (Some(hour), Some(minute)) => Some(Reminder {
                    hour: hour.min(23),
                    minute: minute.min(59),
                    days: item.reminder_days & 0x7f,
                }),
                _ => None,
            };
            let frequency = Frequency::new(
                item.frequency_numerator.max(1),
                item.frequency_denominator.max(1),
            );
            let existing_id: Option<i64> = tx
                .query_row(
                    "SELECT id FROM Habits WHERE uuid = ?1",
                    params![uuid],
                    |row| row.get(0),
                )
                .optional()?;
            let (habit_id, was_existing) = if let Some(id) = existing_id {
                tx.execute(
                    "UPDATE Habits SET archived = ?1, color = ?2, description = ?3, freq_den = ?4, \
                     freq_num = ?5, name = ?6, reminder_hour = ?7, reminder_min = ?8, reminder_days = ?9, \
                     type = ?10, target_type = ?11, target_value = ?12, unit = ?13, question = ?14 \
                     WHERE id = ?15",
                    params![
                        i64::from(item.archived),
                        item.color.clamp(0, 19),
                        item.description,
                        frequency.denominator,
                        frequency.numerator,
                        item.name.trim(),
                        reminder.map(|r| i64::from(r.hour)),
                        reminder.map(|r| i64::from(r.minute)),
                        reminder.map(|r| i64::from(r.days)).unwrap_or(127),
                        item.habit_type.as_i32(),
                        item.target_type.as_i32(),
                        item.target_value,
                        item.unit,
                        item.question,
                        id,
                    ],
                )?;
                (id, true)
            } else {
                max_position += 1;
                tx.execute(
                    "INSERT INTO Habits (archived, color, description, freq_den, freq_num, highlight, name, position, \
                     reminder_hour, reminder_min, reminder_days, type, target_type, target_value, unit, question, uuid) \
                     VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
                    params![
                        i64::from(item.archived),
                        item.color.clamp(0, 19),
                        item.description,
                        frequency.denominator,
                        frequency.numerator,
                        item.name.trim(),
                        max_position,
                        reminder.map(|r| i64::from(r.hour)),
                        reminder.map(|r| i64::from(r.minute)),
                        reminder.map(|r| i64::from(r.days)).unwrap_or(127),
                        item.habit_type.as_i32(),
                        item.target_type.as_i32(),
                        item.target_value,
                        item.unit,
                        item.question,
                        uuid,
                    ],
                )?;
                (tx.last_insert_rowid(), false)
            };
            tx.execute(
                "DELETE FROM Repetitions WHERE habit = ?1",
                params![habit_id],
            )?;
            {
                let mut stmt = tx.prepare(
                    "INSERT OR REPLACE INTO Repetitions (habit, timestamp, value, notes) VALUES (?1, ?2, ?3, ?4)",
                )?;
                for entry in &item.entries {
                    stmt.execute(params![
                        habit_id,
                        to_unix_ms(entry.date),
                        entry.value,
                        &entry.notes
                    ])?;
                    summary.entries += 1;
                }
            }
            if was_existing {
                summary.updated += 1;
            } else {
                summary.imported += 1;
            }
        }
        tx.commit()?;
        Ok(summary)
    }

    /// Exports habits in Loop Habit Tracker's CSV zip layout.
    pub fn export_csv_zip(
        &self,
        today: NaiveDate,
        selected_ids: Option<&[i64]>,
    ) -> Result<Vec<u8>> {
        let all_habits = self.load_habits()?;
        let selected: Vec<Habit> = match selected_ids {
            Some(ids) => all_habits
                .iter()
                .filter(|habit| ids.contains(&habit.id))
                .cloned()
                .collect(),
            None => all_habits.clone(),
        };
        let mut entries_by_habit: HashMap<i64, EntryList> = HashMap::new();
        let mut analyses = HashMap::new();
        for habit in &selected {
            let original = self.load_original_entries(habit.id)?;
            analyses.insert(habit.id, analyze(habit, original.clone(), today));
            entries_by_habit.insert(habit.id, original);
        }

        let oldest = selected
            .iter()
            .filter_map(|habit| entries_by_habit[&habit.id].oldest_date())
            .min()
            .unwrap_or(today);

        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);

        // Habits.csv
        let mut habits_csv = csv_line(&[
            "Position".into(),
            "Name".into(),
            "Type".into(),
            "Question".into(),
            "Description".into(),
            "FrequencyNumerator".into(),
            "FrequencyDenominator".into(),
            "Color".into(),
            "Unit".into(),
            "Target Type".into(),
            "Target Value".into(),
            "Archived?".into(),
        ]);
        for (index, habit) in all_habits.iter().enumerate() {
            let color = LIGHT_PALETTE[habit.color.clamp(0, 19) as usize];
            let columns = vec![
                format!("{:03}", index + 1),
                habit.name.clone(),
                match habit.habit_type {
                    HabitType::YesNo => "YES_NO".to_string(),
                    HabitType::Numerical => "NUMERICAL".to_string(),
                },
                habit.question.clone(),
                habit.description.clone(),
                habit.frequency.numerator.to_string(),
                habit.frequency.denominator.to_string(),
                color.to_string(),
                if habit.is_numerical() {
                    habit.unit.clone()
                } else {
                    String::new()
                },
                if habit.is_numerical() {
                    match habit.target_type {
                        TargetType::AtLeast => "AT_LEAST".to_string(),
                        TargetType::AtMost => "AT_MOST".to_string(),
                    }
                } else {
                    String::new()
                },
                if habit.is_numerical() {
                    format!("{:.1}", habit.target_value)
                } else {
                    String::new()
                },
                csv_bool(habit.archived),
            ];
            habits_csv.push_str(&csv_line(&columns));
        }
        zip.start_file("Habits.csv", options)?;
        zip.write_all(habits_csv.as_bytes())?;

        // Per-habit files.
        for (index, habit) in selected.iter().enumerate() {
            let dir = format!("{:03} {}/", index + 1, sanitize_filename(&habit.name));
            let analysis = &analyses[&habit.id];
            let computed_oldest = analysis.computed.oldest_date().unwrap_or(today);

            let mut scores_csv = csv_line(&["Date".into(), "Score".into()]);
            for score in analysis.scores.range(computed_oldest..=today).rev() {
                scores_csv.push_str(&csv_line(&[
                    score.0.format("%Y-%m-%d").to_string(),
                    format!("{:.4}", score.1),
                ]));
            }
            zip.start_file(format!("{dir}Scores.csv"), options)?;
            zip.write_all(scores_csv.as_bytes())?;

            let mut checkmarks_csv = csv_line(&["Date".into(), "Value".into(), "Notes".into()]);
            for entry in analysis.computed.get_known() {
                checkmarks_csv.push_str(&csv_line(&[
                    entry.date.format("%Y-%m-%d").to_string(),
                    entry.formatted_value(),
                    entry.notes.clone(),
                ]));
            }
            zip.start_file(format!("{dir}Checkmarks.csv"), options)?;
            zip.write_all(checkmarks_csv.as_bytes())?;
        }

        // Combined Checkmarks.csv
        let mut combined_checkmarks = csv_line(
            &std::iter::once("Date".to_string())
                .chain(selected.iter().map(|habit| habit.name.clone()))
                .collect::<Vec<_>>(),
        );
        for date in dates_desc(oldest, today) {
            let mut fields = vec![date.format("%Y-%m-%d").to_string()];
            for habit in &selected {
                let entry = analyses[&habit.id].computed.get(date);
                fields.push(entry.formatted_value());
            }
            combined_checkmarks.push_str(&csv_line(&fields));
        }
        zip.start_file("Checkmarks.csv", options)?;
        zip.write_all(combined_checkmarks.as_bytes())?;

        // Combined Scores.csv
        let mut combined_scores = csv_line(
            &std::iter::once("Date".to_string())
                .chain(selected.iter().map(|habit| habit.name.clone()))
                .collect::<Vec<_>>(),
        );
        for date in dates_desc(oldest, today) {
            let mut fields = vec![date.format("%Y-%m-%d").to_string()];
            for habit in &selected {
                let score = analyses[&habit.id]
                    .scores
                    .get(&date)
                    .copied()
                    .unwrap_or(0.0);
                fields.push(format!("{:.4}", score));
            }
            combined_scores.push_str(&csv_line(&fields));
        }
        zip.start_file("Scores.csv", options)?;
        zip.write_all(combined_scores.as_bytes())?;

        let cursor = zip.finish()?;
        Ok(cursor.into_inner())
    }

    /// Produces a consistent SQLite backup of the database.
    pub fn export_db_bytes(&self) -> Result<Vec<u8>> {
        let dir = tempfile::tempdir()?;
        let path = dir.path().join("uhabits-backup.db");
        self.vacuum_into(&path)?;
        Ok(std::fs::read(path)?)
    }

    pub fn seed_habit_with_entries(
        &mut self,
        draft: HabitDraft,
        entries: &[(NaiveDate, i32, &str)],
    ) -> Result<Habit> {
        let habit = self.insert_habit(draft)?;
        let entries: Vec<Entry> = entries
            .iter()
            .map(|(date, value, notes)| Entry::new(*date, *value, *notes))
            .collect();
        self.replace_entries(habit.id, &entries)?;
        Ok(habit)
    }

    pub fn describe_habit(habit: &Habit) -> String {
        format!("{} ({})", habit.name, frequency_label(habit.frequency))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{NO, YES_MANUAL};
    use chrono::Duration;

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    fn draft(name: &str) -> HabitDraft {
        HabitDraft {
            name: name.to_string(),
            question: "Did you do it?".to_string(),
            description: "Some notes".to_string(),
            frequency: Frequency::daily(),
            color: 11,
            archived: false,
            habit_type: HabitType::YesNo,
            target_type: TargetType::AtLeast,
            target_value: 0.0,
            unit: String::new(),
            reminder: Some(Reminder {
                hour: 8,
                minute: 0,
                days: 127,
            }),
            uuid: String::new(),
        }
    }

    #[test]
    fn json_backup_round_trips() {
        let mut store = Store::open_in_memory().unwrap();
        let today = date(2026, 12, 31);
        let habit = store.insert_habit(draft("Meditate")).unwrap();
        store
            .set_entry(habit.id, today, YES_MANUAL, "Good session")
            .unwrap();
        store
            .set_entry(habit.id, today - Duration::days(1), NO, "")
            .unwrap();
        let json = store.export_json(today).unwrap();

        let mut other = Store::open_in_memory().unwrap();
        let summary = other.import_json(&json).unwrap();
        assert_eq!(summary.imported, 1);
        assert_eq!(summary.entries, 2);
        let habits = other.load_habits().unwrap();
        assert_eq!(habits[0].name, "Meditate");
        assert_eq!(habits[0].reminder.unwrap().hour, 8);
        let entries = other.load_original_entries(habits[0].id).unwrap();
        assert_eq!(entries.get(today).notes, "Good session");
        assert_eq!(entries.get(today - Duration::days(1)).value, NO);

        let again = other.import_json(&json).unwrap();
        assert_eq!(again.updated, 1);
        assert_eq!(again.imported, 0);
    }

    #[test]
    fn csv_export_contains_upstream_files() {
        let mut store = Store::open_in_memory().unwrap();
        let today = date(2026, 12, 31);
        let habit = store.insert_habit(draft("Meditate")).unwrap();
        for i in 0..5 {
            store
                .set_entry(habit.id, today - Duration::days(i), YES_MANUAL, "")
                .unwrap();
        }
        let bytes = store.export_csv_zip(today, None).unwrap();
        let mut archive = zip::ZipArchive::new(Cursor::new(bytes)).unwrap();
        let names: Vec<String> = (0..archive.len())
            .map(|i| archive.by_index(i).unwrap().name().to_string())
            .collect();
        assert!(names.contains(&"Habits.csv".to_string()));
        assert!(names.contains(&"Checkmarks.csv".to_string()));
        assert!(names.contains(&"Scores.csv".to_string()));
        assert!(names.contains(&"001 Meditate/Checkmarks.csv".to_string()));
        assert!(names.contains(&"001 Meditate/Scores.csv".to_string()));
    }

    #[test]
    fn loop_database_import_round_trips() {
        let today = date(2026, 12, 31);
        let source_dir = tempfile::tempdir().unwrap();
        let mut source = Store::open(source_dir.path().join("source.db")).unwrap();
        let habit = source.insert_habit(draft("Meditate")).unwrap();
        source
            .set_entry(habit.id, today, YES_MANUAL, "Note")
            .unwrap();
        let db_bytes = source.export_db_bytes().unwrap();

        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("loop.db");
        std::fs::write(&path, db_bytes).unwrap();
        let mut target = Store::open_in_memory().unwrap();
        let summary = target.import_loop_db(&path).unwrap();
        assert_eq!(summary.imported, 1);
        assert_eq!(summary.entries, 1);
        let habits = target.load_habits().unwrap();
        assert_eq!(habits[0].name, "Meditate");
        assert_eq!(habits[0].uuid, habit.uuid);
        let entries = target.load_original_entries(habits[0].id).unwrap();
        assert_eq!(entries.get(today).value, YES_MANUAL);
        assert_eq!(entries.get(today).notes, "Note");

        let summary = target.import_loop_db(&path).unwrap();
        assert_eq!(summary.updated, 1);
        assert_eq!(target.load_habits().unwrap().len(), 1);
    }
}
