use std::collections::HashMap;

use axum::extract::{Multipart, Query, State};
use axum::http::{header, HeaderMap, HeaderValue, StatusCode};
use axum::response::{IntoResponse, Redirect, Response};
use axum::Json;
use maud::{html, Html};
use serde::Deserialize;

use super::icons::{brand_mark, icon};
use super::render::{notice_banner, page, simple_topbar, PageOptions};
use super::AppState;
use crate::settings::{Settings, SortOrder, Theme};
use crate::store::PALETTE_NAMES;

const MAX_IMPORT_BYTES: usize = 64 * 1024 * 1024;

#[derive(Debug, Default, Deserialize)]
pub struct SettingsForm {
    pub theme: Option<String>,
    pub first_weekday: Option<String>,
    pub default_color: Option<String>,
    pub score_range: Option<String>,
    pub history_range: Option<String>,
    pub skip_enabled: Option<String>,
    pub unknown_enabled: Option<String>,
    pub show_archived: Option<String>,
    pub hide_completed: Option<String>,
    pub disable_animations: Option<String>,
    pub notifications_enabled: Option<String>,
}

#[derive(Debug, Default, Deserialize)]
pub struct SortForm {
    pub sort_key: Option<String>,
    pub direction: Option<String>,
    pub show_archived: Option<String>,
    pub hide_completed: Option<String>,
}

#[derive(Debug, Deserialize)]
pub struct ToggleThemeRequest {
    #[serde(default)]
    pub dark: Option<bool>,
}

fn weekday_long(index: u8) -> &'static str {
    match index % 7 {
        0 => "Sunday",
        1 => "Monday",
        2 => "Tuesday",
        3 => "Wednesday",
        4 => "Thursday",
        5 => "Friday",
        _ => "Saturday",
    }
}

pub async fn settings_page(
    State(state): State<AppState>,
    Query(query): Query<HashMap<String, String>>,
) -> Html {
    let settings = state.settings();
    let notice = super::notice_from(&query);
    let db_path = state.db_path().display().to_string();
    let body = settings_body(&settings, notice, &db_path);
    page(
        "Settings",
        &settings,
        body,
        PageOptions {
            notice: None,
            dialog: false,
        },
    )
}

fn settings_body(
    settings: &Settings,
    notice: Option<super::render::Notice>,
    db_path: &str,
) -> Html {
    let theme_options = [
        (Theme::System, "System default", "theme-swatch-system"),
        (Theme::Light, "Light", "theme-swatch-light"),
        (Theme::Dark, "Dark", "theme-swatch-dark"),
        (Theme::Black, "Black (AMOLED)", "theme-swatch-black"),
    ];
    let range_options = [
        ("day", "Day"),
        ("week", "Week"),
        ("month", "Month"),
        ("quarter", "Quarter"),
        ("year", "Year"),
    ];
    html! {
        (simple_topbar(
            "Settings",
            "/",
            html! {
                button type="submit" form="settings-form" class="btn btn-small btn-on-color" { "Save" }
            },
            None,
        ))
        main class="settings-page" {
            @if let Some(notice) = &notice {
                (notice_banner(notice))
            }
            form id="settings-form" method="post" action="/settings" {
                section class="card" id="appearance" {
                    h2 class="card-title" { "Appearance" }
                    div class="field" {
                        span class="field-label" { "Theme" }
                        div class="theme-grid" role="radiogroup" aria-label="Theme" {
                            @for (theme, label, swatch_class) in theme_options {
                                label class="theme-option" {
                                    input type="radio" name="theme" value=(theme.key()) checked[settings.theme == theme];
                                    span class={ "theme-swatch " (swatch_class) } {}
                                    span { (label) }
                                }
                            }
                        }
                        p class="field-help" { "System default follows your operating system setting. Black uses pure black surfaces for OLED screens." }
                    }
                }

                section class="card" id="calendar" {
                    h2 class="card-title" { "Calendar and list" }
                    div class="field-row" {
                        label class="field" {
                            span class="field-label" { "First day of the week" }
                            div class="select-wrap select-full" {
                                select class="input select-input" name="first_weekday" {
                                    @for index in 0..7_u8 {
                                        option value=(index) selected[settings.first_weekday == index] { (weekday_long(index)) }
                                    }
                                }
                                span class="select-chevron" { (icon("chevron_down")) }
                            }
                        }
                        label class="field" {
                            span class="field-label" { "Default score range" }
                            div class="select-wrap select-full" {
                                select class="input select-input" name="score_range" {
                                    @for (value, label) in range_options {
                                        option value=(value) selected[settings.score_range == value] { (label) }
                                    }
                                }
                                span class="select-chevron" { (icon("chevron_down")) }
                            }
                        }
                        label class="field" {
                            span class="field-label" { "Default history range" }
                            div class="select-wrap select-full" {
                                select class="input select-input" name="history_range" {
                                    @for (value, label) in range_options {
                                        option value=(value) selected[settings.history_range == value] { (label) }
                                    }
                                }
                                span class="select-chevron" { (icon("chevron_down")) }
                            }
                        }
                    }
                    div class="field" {
                        span class="field-label" { "Default habit color" }
                        div class="color-grid color-grid-compact" role="radiogroup" aria-label="Default habit color" {
                            @for index in 0..20_i32 {
                                label class="swatch-label" title=(PALETTE_NAMES[index as usize]) {
                                    input type="radio" name="default_color" value=(index) checked[settings.default_color == index] aria-label=(PALETTE_NAMES[index as usize]);
                                    span class={ "swatch p-" (index) } {}
                                }
                            }
                        }
                        p class="field-help" { "Used for new habits. You can still pick a different color for each habit." }
                    }
                }

                section class="card" id="tracking" {
                    h2 class="card-title" { "Tracking" }
                    (settings_switch("show_archived", "Show archived habits", "Keep archived habits visible in the main list.", settings.show_archived))
                    (settings_switch("hide_completed", "Hide completed habits", "Hide a habit from the list once it is completed for today.", !settings.show_completed))
                    (settings_switch("skip_enabled", "Enable skip days", "A second click on a completed day marks it as skipped. Skips keep your score unchanged and do not break a streak.", settings.skip_enabled))
                    (settings_switch("unknown_enabled", "Show question marks for missing data", "Distinguish days without data from actual lapses. A second click on a missed day marks it as unknown.", settings.unknown_enabled))
                    (settings_switch("disable_animations", "Disable animations", "Turn off the checkmark burst and other decorative motion.", settings.disable_animations))
                }

                section class="card" id="reminders" {
                    h2 class="card-title" { "Reminders" }
                    (settings_switch("notifications_enabled", "Enable reminder notifications", "Check reminders while the app is open and show a notification when a habit is due.", settings.notifications_enabled))
                    div class="notification-row" {
                        p class="field-help" id="notification-status" data-permission="unknown" {
                            "Browser notifications are checked when the app loads. Reminders only fire while Loop Habit Tracker is open."
                        }
                        button type="button" class="btn btn-secondary btn-small" data-action="enable-notifications" { "Allow browser notifications" }
                    }
                }

                div class="save-bar save-bar-inline" {
                    a class="btn btn-secondary" href="/" { "Cancel" }
                    button type="submit" class="btn btn-filled" { "Save changes" }
                }
            }

            section class="card" id="data" {
                h2 class="card-title" { "Data" }
                p class="muted" {
                    "Habits and checkmarks live in a local SQLite database on this device. Nothing is sent to a server."
                }
                p class="db-path" { span class="field-label" { "Database" } code { (db_path) } }

                h3 class="subheading" { "Export" }
                div class="data-actions" {
                    a class="btn btn-secondary" href="/export/csv" { (icon("download")) span { "CSV archive" } }
                    a class="btn btn-secondary" href="/export/db" { (icon("download")) span { "SQLite backup" } }
                    a class="btn btn-secondary" href="/export/json" { (icon("download")) span { "JSON backup" } }
                }
                p class="field-help" {
                    "The SQLite backup uses Loop Habit Tracker's schema, so it can be imported back into Loop. The CSV archive contains Habits.csv, Checkmarks.csv, Scores.csv, and one folder per habit."
                }

                h3 class="subheading" id="import" { "Import" }
                p class="field-help" {
                    "Import a Loop Habit Tracker SQLite backup or a JSON backup from this app. Existing habits are matched by UUID and updated; new habits are added. Up to 64 MB."
                }
                form method="post" action="/import" enctype="multipart/form-data" class="import-form" {
                    input type="file" name="file" accept=".db,.sqlite,.sqlite3,.json,application/json,application/vnd.sqlite3,application/x-sqlite3" required aria-label="Backup file";
                    button type="submit" class="btn btn-filled" { (icon("upload")) span { "Import file" } }
                }

                h3 class="subheading" { "Example data and reset" }
                div class="data-actions" {
                    form method="post" action="/api/demo" {
                        button type="submit" class="btn btn-secondary" { "Load example habits" }
                    }
                    form method="post" action="/api/clear" data-confirm="Delete every habit and checkmark? This cannot be undone." {
                        button type="submit" class="btn btn-danger-ghost" { "Delete all habits" }
                    }
                }
                p class="field-help" {
                    "Example habits are added only when the database is empty. Deleting all habits cannot be undone."
                }
            }

            section class="card" id="about-settings" {
                h2 class="card-title" { "About" }
                div class="about-row" {
                    div {
                        p class="about-name" { "Loop Habit Tracker for web and desktop" }
                        p class="muted" { "Version " (env!("CARGO_PKG_VERSION")) ", ported to Rust from uHabits. Licensed under GPL-3.0." }
                    }
                    a class="btn btn-secondary btn-small" href="/about" { "Details" }
                }
            }
        }
    }
}

fn settings_switch(name: &str, title: &str, description: &str, checked: bool) -> Html {
    html! {
        div class="switch-row" {
            div {
                div class="switch-title" { (title) }
                div class="switch-desc" { (description) }
            }
            label class="switch" {
                input type="checkbox" name=(name) value="1" checked[checked];
                span class="switch-track" {}
            }
        }
    }
}

pub async fn save_settings(
    State(state): State<AppState>,
    axum::Form(form): axum::Form<SettingsForm>,
) -> Response {
    let result = state.update_settings(|current| {
        if let Some(theme) = form.theme.as_deref().and_then(Theme::from_key) {
            current.theme = theme;
        }
        if let Some(weekday) = form
            .first_weekday
            .as_deref()
            .and_then(|value| value.parse::<u8>().ok())
        {
            current.first_weekday = weekday % 7;
        }
        if let Some(color) = form
            .default_color
            .as_deref()
            .and_then(|value| value.parse::<i32>().ok())
        {
            current.default_color = color.clamp(0, 19);
        }
        if let Some(range) = form.score_range.as_deref() {
            if matches!(range, "day" | "week" | "month" | "quarter" | "year") {
                current.score_range = range.to_string();
            }
        }
        if let Some(range) = form.history_range.as_deref() {
            if matches!(range, "day" | "week" | "month" | "quarter" | "year") {
                current.history_range = range.to_string();
            }
        }
        current.skip_enabled = form.skip_enabled.is_some();
        current.unknown_enabled = form.unknown_enabled.is_some();
        current.show_archived = form.show_archived.is_some();
        current.show_completed = form.hide_completed.is_none();
        current.disable_animations = form.disable_animations.is_some();
        current.notifications_enabled = form.notifications_enabled.is_some();
    });
    match result {
        Ok(_) => Redirect::to("/settings?notice=saved").into_response(),
        Err(error) => {
            tracing::error!(%error, "failed to save settings");
            Redirect::to("/settings?notice=error&code=invalid").into_response()
        }
    }
}

/// Persists the sort and filter choices from the main list dialog.
pub async fn save_sort(
    State(state): State<AppState>,
    axum::Form(form): axum::Form<SortForm>,
) -> Response {
    let key = form.sort_key.as_deref().unwrap_or("position");
    let descending = form.direction.as_deref() == Some("desc");
    let order = match (key, descending) {
        ("name", false) => SortOrder::NameAsc,
        ("name", true) => SortOrder::NameDesc,
        ("color", false) => SortOrder::ColorAsc,
        ("color", true) => SortOrder::ColorDesc,
        ("score", false) => SortOrder::ScoreAsc,
        ("score", true) => SortOrder::ScoreDesc,
        ("status", false) => SortOrder::StatusAsc,
        ("status", true) => SortOrder::StatusDesc,
        _ => SortOrder::Position,
    };
    let _ = state.update_settings(|current| {
        current.sort_order = order;
        current.show_archived = form.show_archived.is_some();
        current.show_completed = form.hide_completed.is_none();
    });
    Redirect::to("/").into_response()
}

/// Flips between the light and dark themes and returns the chosen theme.
pub async fn toggle_theme(
    State(state): State<AppState>,
    Json(payload): Json<ToggleThemeRequest>,
) -> Json<serde_json::Value> {
    let current = state.settings();
    let dark = payload.dark.unwrap_or(!current.theme.is_dark());
    let next = if dark { Theme::Dark } else { Theme::Light };
    let _ = state.update_settings(|settings| settings.theme = next);
    Json(serde_json::json!({ "ok": true, "theme": next.key() }))
}

pub async fn load_demo(State(state): State<AppState>) -> Response {
    let today = state.today();
    match state.store().seed_demo(today) {
        Ok(count) if count > 0 => Redirect::to("/?notice=demo").into_response(),
        Ok(_) => Redirect::to("/?notice=error&code=demo_not_empty").into_response(),
        Err(error) => {
            tracing::error!(%error, "failed to seed example habits");
            Redirect::to("/?notice=error&code=invalid").into_response()
        }
    }
}

pub async fn clear_data(State(state): State<AppState>) -> Response {
    match state.store().clear_all() {
        Ok(()) => Redirect::to("/?notice=erased").into_response(),
        Err(error) => {
            tracing::error!(%error, "failed to clear data");
            Redirect::to("/?notice=error&code=invalid").into_response()
        }
    }
}

fn attachment(bytes: Vec<u8>, content_type: &'static str, filename: &str) -> Response {
    let mut headers = HeaderMap::new();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static(content_type));
    let disposition = format!("attachment; filename=\"{filename}\"");
    if let Ok(value) = HeaderValue::from_str(&disposition) {
        headers.insert(header::CONTENT_DISPOSITION, value);
    }
    headers.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    (headers, bytes).into_response()
}

/// Exports all habits, or one habit when `?habit=<id>` is given, as a CSV zip.
pub async fn export_csv(
    State(state): State<AppState>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let today = state.today();
    let selected: Option<Vec<i64>> = query
        .get("habit")
        .and_then(|value| value.parse::<i64>().ok())
        .map(|id| vec![id]);
    let result = state.store().export_csv_zip(today, selected.as_deref());
    match result {
        Ok(bytes) => attachment(
            bytes,
            "application/zip",
            &format!("loop-habits-csv-{}.zip", today.format("%Y-%m-%d")),
        ),
        Err(error) => {
            tracing::error!(%error, "CSV export failed");
            (StatusCode::INTERNAL_SERVER_ERROR, "Could not export CSV").into_response()
        }
    }
}

pub async fn export_db(State(state): State<AppState>) -> Response {
    let today = state.today();
    match state.store().export_db_bytes() {
        Ok(bytes) => attachment(
            bytes,
            "application/vnd.sqlite3",
            &format!("loop-habits-backup-{}.db", today.format("%Y-%m-%d")),
        ),
        Err(error) => {
            tracing::error!(%error, "database export failed");
            (
                StatusCode::INTERNAL_SERVER_ERROR,
                "Could not export database",
            )
                .into_response()
        }
    }
}

pub async fn export_json(State(state): State<AppState>) -> Response {
    let today = state.today();
    match state.store().export_json(today) {
        Ok(json) => attachment(
            json.into_bytes(),
            "application/json",
            &format!("uhabits-backup-{}.json", today.format("%Y-%m-%d")),
        ),
        Err(error) => {
            tracing::error!(%error, "JSON export failed");
            (StatusCode::INTERNAL_SERVER_ERROR, "Could not export JSON").into_response()
        }
    }
}

/// Imports an uploaded Loop SQLite backup or a JSON backup.
pub async fn import_data(State(state): State<AppState>, mut multipart: Multipart) -> Response {
    let mut data: Vec<u8> = Vec::new();
    let mut found = false;
    loop {
        match multipart.next_field().await {
            Ok(Some(field)) => {
                let name = field.name().unwrap_or("").to_string();
                let is_file = field.file_name().is_some();
                if name == "file" || (is_file && !found) {
                    let mut field = field;
                    let mut too_large = false;
                    loop {
                        match field.chunk().await {
                            Ok(Some(chunk)) => {
                                if data.len() + chunk.len() > MAX_IMPORT_BYTES {
                                    too_large = true;
                                    break;
                                }
                                data.extend_from_slice(&chunk);
                            }
                            Ok(None) => break,
                            Err(error) => {
                                tracing::warn!(%error, "failed to read import upload");
                                return Redirect::to("/settings?notice=error&code=import_failed")
                                    .into_response();
                            }
                        }
                    }
                    if too_large {
                        return Redirect::to("/settings?notice=error&code=limit").into_response();
                    }
                    found = true;
                    if name == "file" {
                        break;
                    }
                }
            }
            Ok(None) => break,
            Err(error) => {
                tracing::warn!(%error, "invalid import upload");
                return Redirect::to("/settings?notice=error&code=import_failed").into_response();
            }
        }
    }
    if !found || data.is_empty() {
        return Redirect::to("/settings?notice=error&code=import_empty").into_response();
    }

    let result = if data.starts_with(b"SQLite format 3\0") {
        let dir = match tempfile::tempdir() {
            Ok(dir) => dir,
            Err(_) => {
                return Redirect::to("/settings?notice=error&code=import_failed").into_response()
            }
        };
        let path = dir.path().join("import.db");
        if std::fs::write(&path, &data).is_err() {
            return Redirect::to("/settings?notice=error&code=import_failed").into_response();
        }
        state.store().import_loop_db(&path)
    } else if data.iter().find(|byte| !byte.is_ascii_whitespace()) == Some(&b'{') {
        match std::str::from_utf8(&data) {
            Ok(text) => state.store().import_json(text),
            Err(_) => {
                return Redirect::to("/settings?notice=error&code=import_failed").into_response()
            }
        }
    } else {
        return Redirect::to("/settings?notice=error&code=import_failed").into_response();
    };

    match result {
        Ok(summary) => Redirect::to(&format!(
            "/settings?notice=imported&n={}&updated={}&entries={}#import",
            summary.imported, summary.updated, summary.entries
        ))
        .into_response(),
        Err(error) => {
            tracing::warn!(%error, "import failed");
            Redirect::to("/settings?notice=error&code=import_failed").into_response()
        }
    }
}

pub async fn about_page(State(state): State<AppState>) -> Html {
    let settings = state.settings();
    let body = html! {
        (simple_topbar("About", "/", html! {}, None))
        main class="settings-page" {
            section class="card about-hero" {
                div class="empty-art" { (brand_mark("brand-mark-xl")) }
                h2 { "Loop Habit Tracker" }
                p class="about-version" { "Version " (env!("CARGO_PKG_VERSION")) " · Rust port" }
                p class="empty-lead" {
                    "A private habit tracker for the web and desktop. It follows Loop Habit Tracker's "
                    "habit score, flexible schedules, measurable habits, streaks, and backup formats."
                }
            }
            section class="card" {
                h2 class="card-title" { "What it does" }
                ul class="about-list" {
                    li { strong { "Habit score. " } "Every checkmark strengthens a habit and every missed day weakens it. A few missed days after a long streak do not erase your progress." }
                    li { strong { "Flexible schedules. " } "Track habits daily, every few days, a number of times per week or month, or in a custom period." }
                    li { strong { "Measurable habits. " } "Record a number such as pages, miles, or minutes, with an at least or at most target." }
                    li { strong { "History. " } "Daily, weekly, monthly, quarterly, and yearly charts show score and completion history, alongside a calendar and best streaks." }
                    li { strong { "Own your data. " } "SQLite backups use Loop's schema, CSV archives open in spreadsheets, and JSON backups round-trip every habit and entry." }
                }
            }
            section class="card" {
                h2 class="card-title" { "Credits and license" }
                p {
                    "Loop Habit Tracker (uHabits) was created by Álinson Santos Xavier and contributors at "
                    a href="https://github.com/iSoron/uhabits" target="_blank" rel="noopener noreferrer" { "github.com/iSoron/uhabits" }
                    "."
                }
                p {
                    "This Rust port is licensed under the GNU General Public License v3.0, the same license as the original. "
                    "The source code lives at "
                    a href="https://github.com/TomzxCode/uhabits-rs" target="_blank" rel="noopener noreferrer" { "github.com/TomzxCode/uhabits-rs" }
                    "."
                }
                p class="muted" {
                    "Built with Rust, Axum, Maud, SQLite, and vanilla JavaScript. No accounts, telemetry, or network calls."
                }
            }
        }
    };
    page(
        "About",
        &settings,
        body,
        PageOptions {
            notice: None,
            dialog: false,
        },
    )
}
