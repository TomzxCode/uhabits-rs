use std::collections::HashMap;

use axum::extract::{Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::Json;
use chrono::{Datelike, Duration, Local, NaiveDate, Timelike};
use maud::{html, Html};
use serde::{Deserialize, Serialize};
use serde_json::json;

use super::icons::{brand_mark, icon};
use super::render::{
    format_long_date, notice_banner, page, score_ring, weekday_name_short, PageOptions,
};
use super::AppState;
use crate::domain::{
    analyze, next_toggle_value, score_at, Habit, HabitType, SKIP, UNKNOWN, YES_AUTO, YES_MANUAL,
};
use crate::settings::{Settings, SortOrder};

pub struct DayCell {
    pub date: NaiveDate,
    pub value: i32,
    pub notes: String,
}

pub struct HabitRowData {
    pub habit: Habit,
    pub score: f64,
    pub completed_today: bool,
    pub days: Vec<DayCell>,
}

/// Computes the view model for one habit row.
pub fn build_row_from_entries(
    habit: Habit,
    original: crate::domain::EntryList,
    today: NaiveDate,
) -> HabitRowData {
    let analysis = analyze(&habit, original, today);
    let score = score_at(&analysis.scores, today);
    let completed_today = analysis.completed_today(&habit, today);
    let mut days = Vec::with_capacity(5);
    for offset in 0..5 {
        let date = today - Duration::days(offset);
        let entry = analysis.computed.get(date);
        days.push(DayCell {
            date,
            value: entry.value,
            notes: entry.notes,
        });
    }
    HabitRowData {
        habit,
        score,
        completed_today,
        days,
    }
}

pub async fn list_page(
    State(state): State<AppState>,
    Query(query): Query<HashMap<String, String>>,
) -> Html {
    let settings = state.settings();
    let today = state.today();
    let notice = super::notice_from(&query);

    let (all_habits, mut rows) = {
        let store = state.store();
        let habits = store.load_habits().unwrap_or_default();
        let mut rows = Vec::new();
        for habit in &habits {
            if let Ok(original) = store.load_original_entries(habit.id) {
                rows.push(build_row_from_entries(habit.clone(), original, today));
            }
        }
        (habits, rows)
    };

    let total_habits = all_habits.len();
    rows.retain(|row| {
        if !settings.show_archived && row.habit.archived {
            return false;
        }
        if !settings.show_completed && row.completed_today {
            return false;
        }
        true
    });
    sort_rows(&mut rows, settings.sort_order);

    let body = html! {
        header class="topbar" {
            div class="topbar-inner" {
                a class="brand-link" href="/" aria-label="Habits home" {
                    span class="brand-icon" { (brand_mark("brand-mark-sm")) }
                    h1 { "Habits" }
                }
                div class="topbar-actions" {
                    a class="icon-btn" href="/habits/new" aria-label="New habit" title="New habit" {
                        (icon("plus"))
                    }
                    button type="button" class="icon-btn" data-open-dialog="sort-dialog" aria-label="Sort and filter" title="Sort and filter" {
                        (icon("sort"))
                    }
                    div class="menu-wrap" {
                        button type="button" class="icon-btn" data-menu-trigger="main-menu" aria-label="More options" aria-haspopup="menu" aria-expanded="false" title="More options" {
                            (icon("more"))
                        }
                        div class="menu" id="main-menu" role="menu" {
                            a href="/settings" role="menuitem" { (icon("settings")) span { "Settings" } }
                            button type="button" role="menuitem" data-action="toggle-theme" {
                                (icon("dark")) span { "Toggle dark theme" }
                            }
                            hr class="menu-divider";
                            a href="/export/csv" role="menuitem" { (icon("download")) span { "Export as CSV" } }
                            a href="/export/db" role="menuitem" { (icon("download")) span { "Export full backup" } }
                            a href="/settings#import" role="menuitem" { (icon("upload")) span { "Import data" } }
                            hr class="menu-divider";
                            a href="/about" role="menuitem" { (icon("info")) span { "About" } }
                        }
                    }
                }
            }
        }
        main class="list-page" {
            @if let Some(notice) = &notice {
                (notice_banner(notice))
            }
            @if total_habits == 0 {
                (onboarding_empty())
            } @else if rows.is_empty() {
                (filtered_empty(&settings))
            } @else {
                (date_strip(today))
                div class="habit-list" id="habit-list" {
                    @for row in &rows {
                        (habit_row(row, &settings, today))
                    }
                }
            }
        }
        @if total_habits > 0 {
            (sort_dialog(&settings))
        }
    };

    page(
        "Habits",
        &settings,
        body,
        PageOptions {
            notice: None,
            dialog: true,
        },
    )
}

fn sort_rows(rows: &mut [HabitRowData], order: SortOrder) {
    let name_key = |row: &HabitRowData| row.habit.name.to_lowercase();
    rows.sort_by(|a, b| match order {
        SortOrder::Position => a
            .habit
            .position
            .cmp(&b.habit.position)
            .then_with(|| a.habit.id.cmp(&b.habit.id)),
        SortOrder::NameAsc => name_key(a)
            .cmp(&name_key(b))
            .then_with(|| a.habit.id.cmp(&b.habit.id)),
        SortOrder::NameDesc => name_key(b)
            .cmp(&name_key(a))
            .then_with(|| a.habit.id.cmp(&b.habit.id)),
        SortOrder::ColorAsc => a
            .habit
            .color
            .cmp(&b.habit.color)
            .then_with(|| name_key(a).cmp(&name_key(b))),
        SortOrder::ColorDesc => b
            .habit
            .color
            .cmp(&a.habit.color)
            .then_with(|| name_key(a).cmp(&name_key(b))),
        SortOrder::ScoreDesc => b
            .score
            .partial_cmp(&a.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| name_key(a).cmp(&name_key(b))),
        SortOrder::ScoreAsc => a
            .score
            .partial_cmp(&b.score)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| name_key(a).cmp(&name_key(b))),
        SortOrder::StatusDesc => b
            .completed_today
            .cmp(&a.completed_today)
            .then_with(|| name_key(a).cmp(&name_key(b))),
        SortOrder::StatusAsc => a
            .completed_today
            .cmp(&b.completed_today)
            .then_with(|| name_key(a).cmp(&name_key(b))),
    });
}

fn date_strip(today: NaiveDate) -> Html {
    html! {
        div class="date-strip" aria-label="Recent days" {
            div class="date-spacer" aria-hidden="true" {}
            @for offset in 0..5 {
                @let date = today - Duration::days(offset);
                div class={ "date-head" (if offset == 0 { " today" } else { "" }) } {
                    time datetime=(date.format("%Y-%m-%d")) title=(format_long_date(date)) {
                        span class="dow" { (weekday_name_short(date.weekday())) }
                        span class="dom" { (date.day()) }
                    }
                }
            }
        }
    }
}

fn bool_value_label(value: i32, unknown_enabled: bool) -> &'static str {
    match value {
        YES_MANUAL => "Done",
        YES_AUTO => "Done automatically",
        SKIP => "Skipped",
        UNKNOWN => {
            if unknown_enabled {
                "No data"
            } else {
                "Missed"
            }
        }
        _ => "Missed",
    }
}

/// Renders one habit row. Also used by the toggle and entry APIs when they
/// return an updated row fragment.
pub fn habit_row(row: &HabitRowData, settings: &Settings, _today: NaiveDate) -> Html {
    let habit = &row.habit;
    let color = habit.color.clamp(0, 19);
    let manual_order = settings.sort_order == SortOrder::Position;
    html! {
        article class={ "habit-row p-" (color) (if habit.archived { " is-archived" } else { "" }) }
            data-habit-id=(habit.id) data-habit-name=(habit.name) {
            @if manual_order {
                button type="button" class="drag-handle" draggable="true" aria-label=(format!("Drag {} to reorder", habit.name)) title="Drag to reorder" {
                    (icon("drag"))
                }
            }
            a class="habit-link" href=(format!("/habits/{}", habit.id)) aria-label=(format!("Open {}", habit.name)) {
                (score_ring(row.score, "habit-ring", Some(&habit.name)))
                span class="habit-name" { (habit.name) }
                @if habit.archived {
                    span class="pill pill-archived" { "Archived" }
                }
            }
            div class="habit-days" role="group" aria-label=(format!("Recent entries for {}", habit.name)) {
                @for day in &row.days {
                    (day_cell(habit, day, settings))
                }
            }
        }
    }
}

fn day_cell(habit: &Habit, day: &DayCell, settings: &Settings) -> Html {
    let date_iso = day.date.format("%Y-%m-%d").to_string();
    let date_label = format_long_date(day.date);
    let note_dot = !day.notes.is_empty();
    let note_title = if note_dot {
        format!("Note: {}", day.notes)
    } else {
        String::new()
    };
    match habit.habit_type {
        HabitType::Numerical => {
            let value = if day.value == UNKNOWN { 0 } else { day.value };
            let met = habit.is_completed(day.value);
            let shown = crate::domain::format_number(value as f64 / 1000.0);
            let aria = format!(
                "{}, {}: {} {}. Click to edit.",
                habit.name, date_label, shown, habit.unit
            );
            html! {
                button type="button"
                    class={ "day-cell num" (if met { " met" } else { "" }) }
                    data-entry-trigger
                    data-habit-id=(habit.id) data-habit-name=(habit.name) data-kind="numerical"
                    data-date=(date_iso) data-date-label=(date_label) data-value=(day.value)
                    data-notes=(day.notes) data-context="list"
                    data-target-type=(match habit.target_type { crate::domain::TargetType::AtLeast => "at_least", _ => "at_most" })
                    data-target-value=(habit.target_value) data-unit=(habit.unit)
                    aria-label=(aria) title=(if note_title.is_empty() { aria.clone() } else { note_title.clone() }) {
                    span class="num-val" { (shown) }
                    span class="num-unit" { (habit.unit) }
                    @if note_dot { span class="cell-note-dot" {} }
                }
            }
        }
        HabitType::YesNo => {
            let (icon_name, state_class) = match day.value {
                YES_MANUAL => ("check", "done"),
                YES_AUTO => ("check", "auto"),
                SKIP => ("skip", "skip"),
                UNKNOWN if settings.unknown_enabled => ("question", "unknown"),
                _ => ("close", "missed"),
            };
            let value_label = bool_value_label(day.value, settings.unknown_enabled);
            let aria = format!(
                "{}, {}: {}. Click to toggle, right-click to add a note.",
                habit.name, date_label, value_label
            );
            let title = if note_dot {
                format!("{value_label}. Note: {}", day.notes)
            } else {
                aria.clone()
            };
            html! {
                button type="button"
                    class={ "day-cell bool " (state_class) }
                    data-toggle-cell
                    data-entry-trigger
                    data-habit-id=(habit.id) data-habit-name=(habit.name) data-kind="yesno"
                    data-date=(date_iso) data-date-label=(date_label) data-value=(day.value)
                    data-notes=(day.notes) data-context="list"
                    aria-label=(aria) title=(title) {
                    (icon(icon_name))
                    @if note_dot { span class="cell-note-dot" {} }
                }
            }
        }
    }
}

fn onboarding_empty() -> Html {
    html! {
        section class="empty-state card" {
            div class="empty-art" { (brand_mark("brand-mark-lg")) }
            h2 { "Build habits that last" }
            p class="empty-lead" {
                "Track a habit each day, keep your streaks alive, and watch your score grow. "
                "Everything stays on this device."
            }
            div class="empty-actions" {
                a class="btn btn-filled" href="/habits/new" { (icon("plus")) span { "Create a habit" } }
                form method="post" action="/api/demo" {
                    button type="submit" class="btn btn-secondary" { "Load example habits" }
                }
            }
            p class="empty-hint" {
                "Example habits recreate the Loop Habit Tracker screenshots so you can explore right away."
            }
        }
    }
}

fn filtered_empty(settings: &Settings) -> Html {
    html! {
        section class="card empty-inline" {
            h2 { "No habits to show" }
            p class="muted" {
                @if !settings.show_completed && !settings.show_archived {
                    "Every active habit is completed today or archived. Adjust the filters to see them."
                } @else if !settings.show_completed {
                    "Every active habit is completed today. Adjust the filters to see them."
                } @else {
                    "All matching habits are archived. Adjust the filters to see them."
                }
            }
            button type="button" class="btn btn-secondary" data-open-dialog="sort-dialog" { "Adjust filters" }
        }
    }
}

fn sort_dialog(settings: &Settings) -> Html {
    let current_key = match settings.sort_order {
        SortOrder::Position => "position",
        SortOrder::NameAsc | SortOrder::NameDesc => "name",
        SortOrder::ColorAsc | SortOrder::ColorDesc => "color",
        SortOrder::ScoreAsc | SortOrder::ScoreDesc => "score",
        SortOrder::StatusAsc | SortOrder::StatusDesc => "status",
    };
    let descending = settings.sort_order.is_descending();
    let options = [
        (
            "position",
            "Manual",
            "Drag habits on the list to set the order",
        ),
        ("name", "Name", "Alphabetical order"),
        ("color", "Color", "Group habits by their palette color"),
        ("score", "Score", "Habit strength today"),
        ("status", "Status", "Completed habits first or last"),
    ];
    html! {
        dialog id="sort-dialog" class="dialog" aria-labelledby="sort-dialog-title" {
            form method="post" action="/settings/sort" {
                div class="dialog-head" {
                    h2 id="sort-dialog-title" { "Sort and filter" }
                    p class="dialog-sub" { "Choose how habits appear on the main screen." }
                }
                div class="dialog-body" {
                    fieldset class="fieldset" {
                        legend class="field-label" { "Sort by" }
                        div class="radio-list" {
                            @for (key, label, description) in options {
                                label class="radio-row" {
                                    input type="radio" name="sort_key" value=(key) checked[ current_key == key ];
                                    span class="radio-text" {
                                        span class="radio-title" { (label) }
                                        span class="radio-desc" { (description) }
                                    }
                                }
                            }
                        }
                    }
                    fieldset class="fieldset" {
                        legend class="field-label" { "Direction" }
                        div class="segmented" {
                            label { input type="radio" name="direction" value="asc" checked[!descending || current_key == "position" ]; span { "Ascending" } }
                            label { input type="radio" name="direction" value="desc" checked[descending && current_key != "position" ]; span { "Descending" } }
                        }
                        p class="field-help" { "Manual order ignores direction." }
                    }
                    div class="switch-row" {
                        div {
                            div class="switch-title" { "Show archived habits" }
                            div class="switch-desc" { "Keep archived habits visible in the list." }
                        }
                        label class="switch" {
                            input type="checkbox" name="show_archived" value="1" checked[settings.show_archived];
                            span class="switch-track" {}
                        }
                    }
                    div class="switch-row" {
                        div {
                            div class="switch-title" { "Hide completed habits" }
                            div class="switch-desc" { "Hide habits once they are completed for today." }
                        }
                        label class="switch" {
                            input type="checkbox" name="hide_completed" value="1" checked[!settings.show_completed];
                            span class="switch-track" {}
                        }
                    }
                }
                div class="dialog-actions" {
                    button type="button" class="btn btn-text" data-close-dialog { "Cancel" }
                    button type="submit" class="btn btn-filled" { "Apply" }
                }
            }
        }
    }
}

#[derive(Deserialize)]
pub struct ToggleRequest {
    pub habit_id: i64,
    pub date: NaiveDate,
}

#[derive(Serialize)]
pub struct RowResponse {
    pub row: String,
    pub reload: bool,
}

pub fn json_error(status: StatusCode, message: &str) -> Response {
    (status, Json(json!({ "error": message }))).into_response()
}

fn needs_reload(settings: &Settings) -> bool {
    !settings.show_completed
        || matches!(
            settings.sort_order,
            SortOrder::ScoreAsc
                | SortOrder::ScoreDesc
                | SortOrder::StatusAsc
                | SortOrder::StatusDesc
        )
}

/// Cycles a boolean checkmark using Loop's toggle sequence.
pub async fn api_toggle(
    State(state): State<AppState>,
    Json(payload): Json<ToggleRequest>,
) -> Response {
    let settings = state.settings();
    let today = state.today();
    let result = {
        let mut store = state.store();
        let Some(habit) = store.get_habit(payload.habit_id).ok().flatten() else {
            return json_error(StatusCode::NOT_FOUND, "Habit not found");
        };
        let original = match store.load_original_entries(habit.id) {
            Ok(original) => original,
            Err(error) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, &error.to_string()),
        };
        let analysis = analyze(&habit, original, today);
        let current = analysis.computed.get(payload.date);
        let next = next_toggle_value(
            current.value,
            settings.skip_enabled,
            settings.unknown_enabled,
        );
        if let Err(error) = store.set_entry(habit.id, payload.date, next, &current.notes) {
            return json_error(StatusCode::INTERNAL_SERVER_ERROR, &error.to_string());
        }
        let original = match store.load_original_entries(habit.id) {
            Ok(original) => original,
            Err(error) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, &error.to_string()),
        };
        build_row_from_entries(habit, original, today)
    };
    let row = habit_row(&result, &settings, today).into_string();
    Json(RowResponse {
        row,
        reload: needs_reload(&settings),
    })
    .into_response()
}

#[derive(Deserialize)]
pub struct EntryRequest {
    pub habit_id: i64,
    pub date: NaiveDate,
    #[serde(default)]
    pub value: Option<i32>,
    #[serde(default)]
    pub number: Option<f64>,
    #[serde(default)]
    pub notes: Option<String>,
    #[serde(default)]
    pub context: Option<String>,
}

/// Sets an exact entry value and note, used by the entry dialog.
pub async fn api_entry(
    State(state): State<AppState>,
    Json(payload): Json<EntryRequest>,
) -> Response {
    let settings = state.settings();
    let today = state.today();
    let notes: String = payload
        .notes
        .unwrap_or_default()
        .chars()
        .take(2000)
        .collect();
    let result = {
        let mut store = state.store();
        let Some(habit) = store.get_habit(payload.habit_id).ok().flatten() else {
            return json_error(StatusCode::NOT_FOUND, "Habit not found");
        };
        if payload.date > today + Duration::days(1) {
            return json_error(StatusCode::BAD_REQUEST, "Future dates cannot be edited");
        }
        let value = if habit.is_numerical() {
            match payload.number {
                Some(number) if number.is_finite() => {
                    (number.clamp(-1_000_000.0, 1_000_000.0) * 1000.0).round() as i32
                }
                _ => UNKNOWN,
            }
        } else {
            match payload.value.unwrap_or(YES_MANUAL) {
                YES_MANUAL => YES_MANUAL,
                SKIP => SKIP,
                UNKNOWN => UNKNOWN,
                _ => 0,
            }
        };
        if let Err(error) = store.set_entry(habit.id, payload.date, value, &notes) {
            return json_error(StatusCode::INTERNAL_SERVER_ERROR, &error.to_string());
        }
        let original = match store.load_original_entries(habit.id) {
            Ok(original) => original,
            Err(error) => return json_error(StatusCode::INTERNAL_SERVER_ERROR, &error.to_string()),
        };
        build_row_from_entries(habit, original, today)
    };
    let detail = payload.context.as_deref() == Some("detail");
    let reload = detail || needs_reload(&settings);
    let row = if detail {
        String::new()
    } else {
        habit_row(&result, &settings, today).into_string()
    };
    Json(RowResponse { row, reload }).into_response()
}

#[derive(Deserialize)]
pub struct ReorderRequest {
    pub habit_id: i64,
    pub target_id: i64,
}

/// Moves a habit to the target habit's position when manual sorting is active.
pub async fn api_reorder(
    State(state): State<AppState>,
    Json(payload): Json<ReorderRequest>,
) -> Response {
    let settings = state.settings();
    if settings.sort_order != SortOrder::Position {
        return json_error(
            StatusCode::CONFLICT,
            "Switch to manual sorting before reordering habits",
        );
    }
    let mut store = state.store();
    match store.move_habit(payload.habit_id, payload.target_id) {
        Ok(()) => Json(json!({ "ok": true })).into_response(),
        Err(error) => json_error(StatusCode::BAD_REQUEST, &error.to_string()),
    }
}

#[derive(Serialize)]
pub struct ReminderDue {
    pub id: i64,
    pub name: String,
    pub question: String,
    pub color: i32,
    pub hour: u8,
    pub minute: u8,
    pub key: String,
    pub url: String,
}

/// Returns habits whose reminder falls in the two-minute window starting at
/// `now_minutes` (minutes since local midnight) and that are still incomplete.
pub fn reminders_due_at(
    store: &crate::store::Store,
    settings: &Settings,
    today: NaiveDate,
    now_minutes: i64,
) -> Vec<ReminderDue> {
    if !settings.notifications_enabled {
        return Vec::new();
    }
    let mut due = Vec::new();
    let habits = store.load_habits().unwrap_or_default();
    for habit in habits {
        if habit.archived {
            continue;
        }
        let Some(reminder) = habit.reminder else {
            continue;
        };
        if !reminder.fires_on(today.weekday()) {
            continue;
        }
        let reminder_minutes = i64::from(reminder.hour) * 60 + i64::from(reminder.minute);
        if now_minutes < reminder_minutes || now_minutes >= reminder_minutes + 2 {
            continue;
        }
        let Ok(original) = store.load_original_entries(habit.id) else {
            continue;
        };
        let analysis = analyze(&habit, original, today);
        if analysis.completed_today(&habit, today) {
            continue;
        }
        due.push(ReminderDue {
            id: habit.id,
            name: habit.name.clone(),
            question: habit.question.clone(),
            color: habit.color,
            hour: reminder.hour,
            minute: reminder.minute,
            key: format!(
                "{}-{}-{}-{}",
                habit.id,
                today.format("%Y-%m-%d"),
                reminder.hour,
                reminder.minute
            ),
            url: format!("/habits/{}", habit.id),
        });
    }
    due
}

/// The browser polls this endpoint while open to show due reminders.
pub async fn api_reminders_due(State(state): State<AppState>) -> Json<Vec<ReminderDue>> {
    let settings = state.settings();
    let today = state.today();
    let now = Local::now();
    let now_minutes = now.hour() as i64 * 60 + now.minute() as i64;
    let store = state.store();
    Json(reminders_due_at(&store, &settings, today, now_minutes))
}
