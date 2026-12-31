use std::collections::{HashMap, HashSet};
use std::fmt;
use std::path::Path;
use std::time::Duration;

use chrono::NaiveDate;
use rusqlite::{params, Connection, OpenFlags, OptionalExtension, Row};
use uuid::Uuid;

use crate::domain::{
    from_unix_ms, to_unix_ms, Entry, EntryList, Frequency, Habit, HabitDraft, HabitType, Reminder,
    TargetType,
};

mod demo;
mod export;
pub use export::{Backup, BackupEntry, BackupHabit, ImportSummary, LIGHT_PALETTE, PALETTE_NAMES};

#[derive(Debug)]
pub enum StoreError {
    Sql(rusqlite::Error),
    Io(std::io::Error),
    Json(serde_json::Error),
    Zip(zip::result::ZipError),
    Invalid(String),
}

impl fmt::Display for StoreError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Sql(error) => write!(f, "database error: {error}"),
            Self::Io(error) => write!(f, "I/O error: {error}"),
            Self::Json(error) => write!(f, "JSON error: {error}"),
            Self::Zip(error) => write!(f, "ZIP error: {error}"),
            Self::Invalid(message) => write!(f, "{message}"),
        }
    }
}

impl std::error::Error for StoreError {}

impl From<rusqlite::Error> for StoreError {
    fn from(value: rusqlite::Error) -> Self {
        Self::Sql(value)
    }
}

impl From<std::io::Error> for StoreError {
    fn from(value: std::io::Error) -> Self {
        Self::Io(value)
    }
}

impl From<serde_json::Error> for StoreError {
    fn from(value: serde_json::Error) -> Self {
        Self::Json(value)
    }
}

impl From<zip::result::ZipError> for StoreError {
    fn from(value: zip::result::ZipError) -> Self {
        Self::Zip(value)
    }
}

pub type Result<T> = std::result::Result<T, StoreError>;

const SCHEMA: &str = r#"
PRAGMA foreign_keys = ON;

CREATE TABLE IF NOT EXISTS Habits (
    id integer primary key autoincrement,
    archived integer,
    color integer,
    description text,
    freq_den integer,
    freq_num integer,
    highlight integer,
    name text,
    position integer,
    reminder_hour integer,
    reminder_min integer,
    reminder_days integer not null default 127,
    type integer not null default 0,
    target_type integer not null default 0,
    target_value real not null default 0,
    unit text not null default '',
    question text,
    uuid text
);

CREATE TABLE IF NOT EXISTS Repetitions (
    id integer primary key autoincrement,
    habit integer not null references Habits(id),
    timestamp integer not null,
    value integer not null,
    notes text
);

CREATE UNIQUE INDEX IF NOT EXISTS idx_repetitions_habit_timestamp
    ON Repetitions(habit, timestamp);

CREATE TABLE IF NOT EXISTS Events (
    id integer primary key autoincrement,
    timestamp integer,
    message text,
    server_id integer
);

PRAGMA user_version = 25;
"#;

const HABIT_COLUMNS: &str = "id, name, COALESCE(question, '') AS question, COALESCE(description, '') AS description, \
    COALESCE(freq_num, 1) AS freq_num, COALESCE(freq_den, 1) AS freq_den, COALESCE(color, 0) AS color, \
    COALESCE(position, 0) AS position, COALESCE(archived, 0) AS archived, COALESCE(type, 0) AS type, \
    COALESCE(target_type, 0) AS target_type, COALESCE(target_value, 0) AS target_value, \
    COALESCE(unit, '') AS unit, reminder_hour, reminder_min, COALESCE(reminder_days, 127) AS reminder_days, \
    COALESCE(uuid, '') AS uuid";

pub struct Store {
    conn: Connection,
}

impl Store {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let conn = Connection::open(path)?;
        conn.busy_timeout(Duration::from_secs(5))?;
        let store = Self { conn };
        store.init()?;
        Ok(store)
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        let store = Self { conn };
        store.init()?;
        Ok(store)
    }

    fn init(&self) -> Result<()> {
        self.conn.execute_batch(SCHEMA)?;
        Ok(())
    }

    fn row_to_habit(row: &Row<'_>) -> rusqlite::Result<Habit> {
        let hour: Option<i64> = row.get("reminder_hour")?;
        let minute: Option<i64> = row.get("reminder_min")?;
        let days: i64 = row.get("reminder_days")?;
        let reminder = match (hour, minute) {
            (Some(hour), Some(minute)) => Some(Reminder {
                hour: hour.clamp(0, 23) as u8,
                minute: minute.clamp(0, 59) as u8,
                days: days.clamp(0, 127) as u8,
            }),
            _ => None,
        };
        let habit_type = HabitType::from_i32(row.get("type")?);
        let target_type = TargetType::from_i32(row.get("target_type")?);
        Ok(Habit {
            id: row.get("id")?,
            name: row.get("name")?,
            question: row.get("question")?,
            description: row.get("description")?,
            frequency: Frequency::new(row.get("freq_num")?, row.get("freq_den")?),
            color: row.get("color")?,
            position: row.get("position")?,
            archived: row.get::<_, i64>("archived")? != 0,
            habit_type,
            target_type,
            target_value: row.get("target_value")?,
            unit: row.get("unit")?,
            reminder,
            uuid: row.get("uuid")?,
        })
    }

    pub fn load_habits(&self) -> Result<Vec<Habit>> {
        let sql = format!("SELECT {HABIT_COLUMNS} FROM Habits ORDER BY position ASC, id ASC");
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map([], Self::row_to_habit)?;
        let mut habits = Vec::new();
        for row in rows {
            habits.push(row?);
        }
        Ok(habits)
    }

    pub fn get_habit(&self, id: i64) -> Result<Option<Habit>> {
        let sql = format!("SELECT {HABIT_COLUMNS} FROM Habits WHERE id = ?1");
        let habit = self
            .conn
            .query_row(&sql, params![id], Self::row_to_habit)
            .optional()?;
        Ok(habit)
    }

    pub fn get_habit_by_uuid(&self, uuid: &str) -> Result<Option<Habit>> {
        let sql = format!("SELECT {HABIT_COLUMNS} FROM Habits WHERE uuid = ?1");
        let habit = self
            .conn
            .query_row(&sql, params![uuid], Self::row_to_habit)
            .optional()?;
        Ok(habit)
    }

    pub fn insert_habit(&mut self, draft: HabitDraft) -> Result<Habit> {
        let position: i32 = self.conn.query_row(
            "SELECT COALESCE(MAX(position) + 1, 0) FROM Habits",
            [],
            |row| row.get(0),
        )?;
        let uuid = if draft.uuid.trim().is_empty() {
            Uuid::new_v4().simple().to_string()
        } else {
            draft.uuid
        };
        let draft = HabitDraft { uuid, ..draft };
        self.conn.execute(
            "INSERT INTO Habits (archived, color, description, freq_den, freq_num, highlight, name, position, \
             reminder_hour, reminder_min, reminder_days, type, target_type, target_value, unit, question, uuid) \
             VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16)",
            params![
                i64::from(draft.archived),
                draft.color,
                draft.description,
                draft.frequency.denominator,
                draft.frequency.numerator,
                draft.name,
                position,
                draft.reminder.map(|r| i64::from(r.hour)),
                draft.reminder.map(|r| i64::from(r.minute)),
                draft.reminder.map(|r| i64::from(r.days)).unwrap_or(127),
                draft.habit_type.as_i32(),
                draft.target_type.as_i32(),
                draft.target_value,
                draft.unit,
                draft.question,
                draft.uuid,
            ],
        )?;
        let id = self.conn.last_insert_rowid();
        Ok(draft.into_habit(id, position))
    }

    pub fn update_habit(&mut self, id: i64, draft: HabitDraft) -> Result<Habit> {
        let existing = self
            .get_habit(id)?
            .ok_or_else(|| StoreError::Invalid(format!("Habit {id} was not found")))?;
        let uuid = if draft.uuid.trim().is_empty() {
            existing.uuid
        } else {
            draft.uuid
        };
        let draft = HabitDraft { uuid, ..draft };
        let changed = self.conn.execute(
            "UPDATE Habits SET archived = ?1, color = ?2, description = ?3, freq_den = ?4, freq_num = ?5, \
             name = ?6, reminder_hour = ?7, reminder_min = ?8, reminder_days = ?9, type = ?10, \
             target_type = ?11, target_value = ?12, unit = ?13, question = ?14, uuid = ?15 WHERE id = ?16",
            params![
                i64::from(draft.archived),
                draft.color,
                draft.description,
                draft.frequency.denominator,
                draft.frequency.numerator,
                draft.name,
                draft.reminder.map(|r| i64::from(r.hour)),
                draft.reminder.map(|r| i64::from(r.minute)),
                draft.reminder.map(|r| i64::from(r.days)).unwrap_or(127),
                draft.habit_type.as_i32(),
                draft.target_type.as_i32(),
                draft.target_value,
                draft.unit,
                draft.question,
                draft.uuid,
                id,
            ],
        )?;
        if changed == 0 {
            return Err(StoreError::Invalid(format!("Habit {id} was not found")));
        }
        let mut habit = draft.into_habit(id, existing.position);
        self.renumber_positions()?;
        if let Some(current) = self.get_habit(id)? {
            habit.position = current.position;
        }
        Ok(habit)
    }

    pub fn set_archived(&mut self, id: i64, archived: bool) -> Result<()> {
        self.conn.execute(
            "UPDATE Habits SET archived = ?1 WHERE id = ?2",
            params![i64::from(archived), id],
        )?;
        Ok(())
    }

    pub fn delete_habit(&mut self, id: i64) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM Repetitions WHERE habit = ?1", params![id])?;
        tx.execute("DELETE FROM Habits WHERE id = ?1", params![id])?;
        tx.commit()?;
        self.renumber_positions()?;
        Ok(())
    }

    /// Moves a habit into the position currently occupied by `target_id`.
    pub fn move_habit(&mut self, habit_id: i64, target_id: i64) -> Result<()> {
        if habit_id == target_id {
            return Ok(());
        }
        let mut habits = self.load_habits()?;
        let from = habits.iter().position(|habit| habit.id == habit_id);
        let to = habits.iter().position(|habit| habit.id == target_id);
        let (Some(from), Some(to)) = (from, to) else {
            return Err(StoreError::Invalid("Habit not found".to_string()));
        };
        let moved = habits.remove(from);
        habits.insert(to, moved);
        let tx = self.conn.transaction()?;
        for (position, habit) in habits.iter().enumerate() {
            tx.execute(
                "UPDATE Habits SET position = ?1 WHERE id = ?2",
                params![position as i32, habit.id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    fn renumber_positions(&mut self) -> Result<()> {
        let habits = self.load_habits()?;
        let tx = self.conn.transaction()?;
        for (position, habit) in habits.iter().enumerate() {
            if habit.position != position as i32 {
                tx.execute(
                    "UPDATE Habits SET position = ?1 WHERE id = ?2",
                    params![position as i32, habit.id],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn load_original_entries(&self, habit_id: i64) -> Result<EntryList> {
        let mut stmt = self.conn.prepare(
            "SELECT timestamp, value, COALESCE(notes, '') FROM Repetitions \
             WHERE habit = ?1 ORDER BY timestamp DESC",
        )?;
        let rows = stmt.query_map(params![habit_id], |row| {
            let timestamp: i64 = row.get(0)?;
            let value: i32 = row.get(1)?;
            let notes: String = row.get(2)?;
            Ok(Entry::new(from_unix_ms(timestamp), value, notes))
        })?;
        let mut list = EntryList::new();
        for row in rows {
            list.add(row?);
        }
        Ok(list)
    }

    pub fn set_entry(
        &mut self,
        habit_id: i64,
        date: NaiveDate,
        value: i32,
        notes: &str,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO Repetitions (habit, timestamp, value, notes) VALUES (?1, ?2, ?3, ?4) \
             ON CONFLICT(habit, timestamp) DO UPDATE SET value = excluded.value, notes = excluded.notes",
            params![habit_id, to_unix_ms(date), value, notes],
        )?;
        Ok(())
    }

    pub fn delete_entry(&mut self, habit_id: i64, date: NaiveDate) -> Result<()> {
        self.conn.execute(
            "DELETE FROM Repetitions WHERE habit = ?1 AND timestamp = ?2",
            params![habit_id, to_unix_ms(date)],
        )?;
        Ok(())
    }

    pub fn replace_entries(&mut self, habit_id: i64, entries: &[Entry]) -> Result<usize> {
        let tx = self.conn.transaction()?;
        tx.execute(
            "DELETE FROM Repetitions WHERE habit = ?1",
            params![habit_id],
        )?;
        {
            let mut stmt = tx.prepare(
                "INSERT OR REPLACE INTO Repetitions (habit, timestamp, value, notes) VALUES (?1, ?2, ?3, ?4)",
            )?;
            for entry in entries {
                stmt.execute(params![
                    habit_id,
                    to_unix_ms(entry.date),
                    entry.value,
                    entry.notes
                ])?;
            }
        }
        tx.commit()?;
        Ok(entries.len())
    }

    pub fn clear_all(&mut self) -> Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM Repetitions", [])?;
        tx.execute("DELETE FROM Habits", [])?;
        tx.commit()?;
        Ok(())
    }

    pub fn vacuum_into(&self, path: &Path) -> Result<()> {
        let escaped = path.to_string_lossy().replace('\'', "''");
        self.conn
            .execute_batch(&format!("VACUUM INTO '{escaped}'"))?;
        Ok(())
    }

    /// Imports a Loop Habit Tracker SQLite database, upserting habits by UUID.
    ///
    /// Current Loop backups use schema version 25. Missing optional columns from
    /// older schemas are tolerated, while newer schemas are rejected.
    pub fn import_loop_db(&mut self, path: &Path) -> Result<ImportSummary> {
        let source = Connection::open_with_flags(
            path,
            OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
        )?;
        let version: i64 = source.query_row("PRAGMA user_version", [], |row| row.get(0))?;
        if version > 25 {
            return Err(StoreError::Invalid(format!(
                "This database uses Loop schema version {version}, but this app supports up to version 25."
            )));
        }
        let table_count: i64 = source.query_row(
            "SELECT count(*) FROM sqlite_master WHERE type = 'table' AND name IN ('Habits', 'Repetitions')",
            [],
            |row| row.get(0),
        )?;
        if table_count != 2 {
            return Err(StoreError::Invalid(
                "This file is not a Loop Habit Tracker database.".to_string(),
            ));
        }

        let habit_columns = table_columns(&source, "Habits")?;
        let repetition_columns = table_columns(&source, "Repetitions")?;
        let habits = read_imported_habits(&source, &habit_columns)?;
        let source_entries = read_imported_entries(&source, &repetition_columns)?;

        let mut summary = ImportSummary::default();
        let tx = self.conn.transaction()?;
        let mut max_position: i32 = tx.query_row(
            "SELECT COALESCE(MAX(position), -1) FROM Habits",
            [],
            |row| row.get(0),
        )?;
        for (source_id, imported) in habits {
            let imported_entries = source_entries
                .get(&source_id)
                .map(Vec::as_slice)
                .unwrap_or(&[]);
            let existing_id: Option<i64> = tx
                .query_row(
                    "SELECT id FROM Habits WHERE uuid = ?1",
                    params![imported.uuid],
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
                        i64::from(imported.archived),
                        imported.color,
                        imported.description,
                        imported.frequency.denominator,
                        imported.frequency.numerator,
                        imported.name,
                        imported.reminder.map(|r| i64::from(r.hour)),
                        imported.reminder.map(|r| i64::from(r.minute)),
                        imported.reminder.map(|r| i64::from(r.days)).unwrap_or(127),
                        imported.habit_type.as_i32(),
                        imported.target_type.as_i32(),
                        imported.target_value,
                        imported.unit,
                        imported.question,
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
                        i64::from(imported.archived),
                        imported.color,
                        imported.description,
                        imported.frequency.denominator,
                        imported.frequency.numerator,
                        imported.name,
                        max_position,
                        imported.reminder.map(|r| i64::from(r.hour)),
                        imported.reminder.map(|r| i64::from(r.minute)),
                        imported.reminder.map(|r| i64::from(r.days)).unwrap_or(127),
                        imported.habit_type.as_i32(),
                        imported.target_type.as_i32(),
                        imported.target_value,
                        imported.unit,
                        imported.question,
                        imported.uuid,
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
                for entry in imported_entries {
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
}

fn table_columns(conn: &Connection, table: &str) -> Result<HashSet<String>> {
    let mut stmt = conn.prepare(&format!("PRAGMA table_info({table})"))?;
    let columns = stmt
        .query_map([], |row| row.get::<_, String>(1))?
        .collect::<rusqlite::Result<HashSet<_>>>()?;
    Ok(columns)
}

fn column_or(columns: &HashSet<String>, name: &str, fallback: &str) -> String {
    if columns.contains(name) {
        format!("COALESCE({name}, {fallback})")
    } else {
        fallback.to_string()
    }
}

fn column_or_null(columns: &HashSet<String>, name: &str) -> String {
    if columns.contains(name) {
        name.to_string()
    } else {
        "NULL".to_string()
    }
}

fn read_imported_habits(conn: &Connection, columns: &HashSet<String>) -> Result<Vec<(i64, Habit)>> {
    let sql = format!(
        "SELECT id, COALESCE(name, ''), {question}, {description}, {freq_num}, {freq_den}, {color}, \
         {position}, {reminder_hour}, {reminder_min}, {reminder_days}, {archived}, {habit_type}, \
         {target_type}, {target_value}, {unit}, {uuid} FROM Habits ORDER BY position ASC, id ASC",
        question = column_or(columns, "question", "''"),
        description = column_or(columns, "description", "''"),
        freq_num = column_or(columns, "freq_num", "1"),
        freq_den = column_or(columns, "freq_den", "1"),
        color = column_or(columns, "color", "0"),
        position = column_or(columns, "position", "0"),
        reminder_hour = column_or_null(columns, "reminder_hour"),
        reminder_min = column_or_null(columns, "reminder_min"),
        reminder_days = column_or(columns, "reminder_days", "127"),
        archived = column_or(columns, "archived", "0"),
        habit_type = column_or(columns, "type", "0"),
        target_type = column_or(columns, "target_type", "0"),
        target_value = column_or(columns, "target_value", "0"),
        unit = column_or(columns, "unit", "''"),
        uuid = column_or(columns, "uuid", "''"),
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |row| {
        let source_id: i64 = row.get(0)?;
        let hour: Option<i64> = row.get(8)?;
        let minute: Option<i64> = row.get(9)?;
        let days: i64 = row.get(10)?;
        let reminder = match (hour, minute) {
            (Some(hour), Some(minute)) => Some(Reminder {
                hour: hour.clamp(0, 23) as u8,
                minute: minute.clamp(0, 59) as u8,
                days: days.clamp(0, 127) as u8,
            }),
            _ => None,
        };
        let mut uuid: String = row.get(16)?;
        if uuid.trim().is_empty() {
            uuid = Uuid::new_v4().simple().to_string();
        }
        let habit = Habit {
            id: 0,
            name: row.get(1)?,
            question: row.get(2)?,
            description: row.get(3)?,
            frequency: Frequency::new(row.get(4)?, row.get(5)?),
            color: row.get(6)?,
            position: row.get(7)?,
            archived: row.get::<_, i64>(11)? != 0,
            habit_type: HabitType::from_i32(row.get(12)?),
            target_type: TargetType::from_i32(row.get(13)?),
            target_value: row.get(14)?,
            unit: row.get(15)?,
            reminder,
            uuid,
        };
        Ok((source_id, habit))
    })?;
    let mut habits = Vec::new();
    for row in rows {
        habits.push(row?);
    }
    Ok(habits)
}

fn read_imported_entries(
    conn: &Connection,
    columns: &HashSet<String>,
) -> Result<HashMap<i64, Vec<Entry>>> {
    let value_expr = column_or(columns, "value", "2");
    let notes_expr = column_or(columns, "notes", "''");
    let sql = format!(
        "SELECT habit, timestamp, {value_expr}, {notes_expr} FROM Repetitions ORDER BY habit ASC, timestamp DESC"
    );
    let mut stmt = conn.prepare(&sql)?;
    let rows = stmt.query_map([], |row| {
        let habit: i64 = row.get(0)?;
        let timestamp: i64 = row.get(1)?;
        let value: i32 = row.get(2)?;
        let notes: String = row.get(3)?;
        Ok((habit, Entry::new(from_unix_ms(timestamp), value, notes)))
    })?;
    let mut map: HashMap<i64, Vec<Entry>> = HashMap::new();
    for row in rows {
        let (habit, entry) = row?;
        map.entry(habit).or_default().push(entry);
    }
    Ok(map)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::domain::{NO, YES_MANUAL};
    use chrono::NaiveDate;

    fn temp_db() -> (tempfile::TempDir, Store) {
        let dir = tempfile::tempdir().unwrap();
        let store = Store::open(dir.path().join("habits.db")).unwrap();
        (dir, store)
    }

    fn draft(name: &str) -> HabitDraft {
        HabitDraft {
            name: name.to_string(),
            question: format!("Did you {name} today?"),
            description: String::new(),
            frequency: Frequency::daily(),
            color: 11,
            archived: false,
            habit_type: HabitType::YesNo,
            target_type: TargetType::AtLeast,
            target_value: 0.0,
            unit: String::new(),
            reminder: None,
            uuid: String::new(),
        }
    }

    fn date(year: i32, month: u32, day: u32) -> NaiveDate {
        NaiveDate::from_ymd_opt(year, month, day).unwrap()
    }

    #[test]
    fn creates_updates_deletes_and_persists_habits() {
        let (dir, mut store) = temp_db();
        let habit = store.insert_habit(draft("Meditate")).unwrap();
        assert_eq!(habit.position, 0);
        assert!(!habit.uuid.is_empty());

        let mut changed = draft("Meditate daily");
        changed.color = 15;
        changed.reminder = Some(Reminder {
            hour: 7,
            minute: 30,
            days: 127,
        });
        let updated = store.update_habit(habit.id, changed).unwrap();
        assert_eq!(updated.name, "Meditate daily");
        assert_eq!(updated.reminder.unwrap().hour, 7);

        let second = store.insert_habit(draft("Run")).unwrap();
        assert_eq!(second.position, 1);
        store
            .set_entry(habit.id, date(2026, 12, 31), YES_MANUAL, "Felt great")
            .unwrap();
        store
            .set_entry(habit.id, date(2026, 12, 30), NO, "")
            .unwrap();
        let entries = store.load_original_entries(habit.id).unwrap();
        assert_eq!(entries.get(date(2026, 12, 31)).notes, "Felt great");
        assert_eq!(entries.len(), 2);

        drop(store);
        let reopened = Store::open(dir.path().join("habits.db")).unwrap();
        assert_eq!(reopened.load_habits().unwrap().len(), 2);
        let version: i64 = reopened
            .conn
            .query_row("PRAGMA user_version", [], |row| row.get(0))
            .unwrap();
        assert_eq!(version, 25);
    }

    #[test]
    fn reorders_habits() {
        let (_dir, mut store) = temp_db();
        let first = store.insert_habit(draft("First")).unwrap();
        let second = store.insert_habit(draft("Second")).unwrap();
        let third = store.insert_habit(draft("Third")).unwrap();
        store.move_habit(first.id, third.id).unwrap();
        let names: Vec<String> = store
            .load_habits()
            .unwrap()
            .into_iter()
            .map(|h| h.name)
            .collect();
        assert_eq!(names, vec!["Second", "Third", "First"]);
        store.move_habit(third.id, second.id).unwrap();
        let names: Vec<String> = store
            .load_habits()
            .unwrap()
            .into_iter()
            .map(|h| h.name)
            .collect();
        assert_eq!(names, vec!["Third", "Second", "First"]);
    }
}
