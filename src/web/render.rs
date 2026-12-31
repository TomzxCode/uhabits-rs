use std::collections::HashMap;
use std::f64::consts::TAU;

use chrono::{Datelike, NaiveDate};
use maud::{html, Html, DOCTYPE};

use super::icons::{brand_mark, icon};
use crate::domain::{month_short_name, weekday_long_name, weekday_name, Streak};
use crate::settings::Settings;

#[derive(Clone, Debug)]
pub struct Notice {
    pub kind: &'static str,
    pub message: String,
}

impl Notice {
    pub fn success(message: impl Into<String>) -> Self {
        Self {
            kind: "success",
            message: message.into(),
        }
    }

    pub fn error(message: impl Into<String>) -> Self {
        Self {
            kind: "error",
            message: message.into(),
        }
    }
}

#[derive(Default)]
pub struct PageOptions {
    pub notice: Option<Notice>,
    pub dialog: bool,
}

pub fn notice_from_query(query: &HashMap<String, String>) -> Option<Notice> {
    let get = |key: &str| query.get(key).map(String::as_str);
    match get("notice")? {
        "saved" => Some(Notice::success("Settings saved.")),
        "created" => Some(Notice::success("Habit created.")),
        "sort" => None,
        "demo" => Some(Notice::success("Example habits loaded.")),
        "deleted" => Some(Notice::success("Habit deleted.")),
        "archived" => Some(Notice::success("Habit archived.")),
        "unarchived" => Some(Notice::success("Habit unarchived.")),
        "erased" => Some(Notice::success("All habits deleted.")),
        "imported" => {
            let imported = get("n").and_then(|v| v.parse::<usize>().ok()).unwrap_or(0);
            let updated = get("updated")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(0);
            let entries = get("entries")
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(0);
            Some(Notice::success(format!(
                "Import finished: {imported} new habits, {updated} updated, {entries} entries."
            )))
        }
        "error" => {
            let message = match get("code").unwrap_or("") {
                "import_failed" => "That file could not be imported. Use a Loop SQLite backup, a JSON backup from this app, or a CSV zip exported here.",
                "import_empty" => "Choose a file to import.",
                "demo_not_empty" => "Example habits can only be loaded when the database is empty.",
                "not_found" => "That habit no longer exists.",
                "invalid" => "Check the form and try again.",
                "read" => "That file could not be read.",
                "limit" => "That file is too large (the limit is 64 MB).",
                _ => "Something went wrong. Try again.",
            };
            Some(Notice::error(message))
        }
        _ => None,
    }
}

pub fn page(title: &str, settings: &Settings, body: Html, options: PageOptions) -> Html {
    let full_title = if title == "Habits" {
        "Habits · Loop Habit Tracker".to_string()
    } else {
        format!("{title} · Loop Habit Tracker")
    };
    let theme = settings.theme.key();
    let theme_color = if settings.theme.is_dark() {
        "#111214"
    } else {
        "#2b2d30"
    };
    html! {
        (DOCTYPE)
        html lang="en" data-theme=(theme) data-notifications=(if settings.notifications_enabled { "true" } else { "false" }) data-animations=(if settings.disable_animations { "off" } else { "on" }) {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1, viewport-fit=cover";
                meta name="description" content="A private, local-first habit tracker in Rust, ported from Loop Habit Tracker.";
                meta name="theme-color" content=(theme_color);
                meta name="color-scheme" content="light dark";
                title { (full_title) }
                link rel="manifest" href="/static/manifest.webmanifest";
                link rel="icon" type="image/svg+xml" href="/static/icon.svg";
                link rel="apple-touch-icon" href="/static/icon-192.png";
                script {
                    "if(document.documentElement.dataset.theme==='system'){document.documentElement.dataset.theme=matchMedia('(prefers-color-scheme: dark)').matches?'dark':'light';}"
                }
                link rel="stylesheet" href="/static/app.css";
                script src="/static/app.js" defer {}
            }
            body class=(if settings.theme.is_dark() { "theme-dark" } else { "theme-light" }) {
                (body)
                @if options.dialog {
                    (entry_dialog())
                }
                (toast_markup())
            }
        }
    }
}

pub fn notice_banner(notice: &Notice) -> Html {
    let icon_name = if notice.kind == "error" {
        "info"
    } else {
        "check"
    };
    html! {
        div class={ "banner banner-" (notice.kind) } role="status" {
            span class="banner-icon" { (icon(icon_name)) }
            span class="banner-text" { (notice.message) }
            button type="button" class="banner-close icon-btn icon-btn-small" aria-label="Dismiss" {
                (icon("close"))
            }
        }
    }
}

pub fn toast_markup() -> Html {
    html! {
        div id="toast" class="toast" role="status" aria-live="polite" {}
    }
}

pub fn entry_dialog() -> Html {
    html! {
        dialog id="entry-dialog" class="dialog" aria-labelledby="entry-dialog-title" {
            form id="entry-form" method="dialog" novalidate {
                div class="dialog-head" {
                    h2 id="entry-dialog-title" { "Edit entry" }
                    p id="entry-dialog-sub" class="dialog-sub" {}
                    input type="hidden" id="entry-habit-id";
                    input type="hidden" id="entry-date";
                    input type="hidden" id="entry-context" value="list";
                }
                div class="dialog-body" {
                    div id="entry-bool-fields" class="entry-options" role="radiogroup" aria-label="Entry value" {
                        label class="entry-option" { input type="radio" name="entry_value" value="2"; span { "Done" } }
                        label class="entry-option" { input type="radio" name="entry_value" value="0"; span { "Missed" } }
                        label class="entry-option" { input type="radio" name="entry_value" value="3"; span { "Skipped" } }
                        label class="entry-option" { input type="radio" name="entry_value" value="-1"; span { "No data" } }
                    }
                    div id="entry-number-fields" hidden {
                        label class="field" {
                            span class="field-label" id="entry-number-label" { "Value" }
                            input class="input" id="entry-number" type="number" step="any" inputmode="decimal" autocomplete="off";
                        }
                    }
                    label class="field" {
                        span class="field-label" { "Note" }
                        textarea class="input" id="entry-notes" rows="2" placeholder="Optional note for this day" {}
                    }
                }
                div class="dialog-actions" {
                    button type="button" class="btn btn-text" data-close-dialog { "Cancel" }
                    button type="submit" class="btn btn-filled" id="entry-submit" { "Save" }
                }
            }
        }
    }
}

/// Circular score indicator used in habit rows and the overview card.
pub fn score_ring(score: f64, class: &str, label: Option<&str>) -> Html {
    let score = score.clamp(0.0, 1.0);
    let circumference = TAU * 13.0;
    let dash = score * circumference;
    let aria = label
        .map(|text| format!("Score {}: {:.0}%", text, score * 100.0))
        .unwrap_or_else(|| format!("Score {:.0}%", score * 100.0));
    html! {
        svg class={ "score-ring " (class) } viewBox="0 0 36 36" role="img" aria-label=(aria) {
            circle class="ring-track" cx="18" cy="18" r="13" fill="none" stroke-width="4.5" {}
            @if score > 0.004 {
                circle class="ring-value" cx="18" cy="18" r="13" fill="none" stroke-width="4.5"
                    stroke-linecap="round" stroke-dasharray=(format!("{:.2} {:.2}", dash, circumference))
                    transform="rotate(-90 18 18)" {}
            }
        }
    }
}

pub fn month_long_name(month: u32) -> &'static str {
    match month {
        1 => "January",
        2 => "February",
        3 => "March",
        4 => "April",
        5 => "May",
        6 => "June",
        7 => "July",
        8 => "August",
        9 => "September",
        10 => "October",
        11 => "November",
        _ => "December",
    }
}

pub fn format_long_date(date: NaiveDate) -> String {
    format!(
        "{}, {} {}, {}",
        weekday_long_name(date.weekday()),
        month_long_name(date.month()),
        date.day(),
        date.year()
    )
}

pub fn format_short_date(date: NaiveDate) -> String {
    format!("{} {}", month_short_name(date.month()), date.day())
}

pub fn format_short_date_year(date: NaiveDate) -> String {
    format!(
        "{} {}, {}",
        month_short_name(date.month()),
        date.day(),
        date.year()
    )
}

pub fn format_streak_range(streak: Streak) -> String {
    if streak.start == streak.end {
        format_short_date_year(streak.start)
    } else if streak.start.year() == streak.end.year() {
        format!(
            "{} to {}, {}",
            format_short_date(streak.start),
            format_short_date(streak.end),
            streak.end.year()
        )
    } else {
        format!(
            "{} to {}",
            format_short_date_year(streak.start),
            format_short_date_year(streak.end)
        )
    }
}

/// Reusable page header used by settings, edit, and about pages.
pub fn simple_topbar(title: &str, back_href: &str, trailing: Html, color: Option<i32>) -> Html {
    let color_class = color
        .map(|index| format!("p-{}", index.clamp(0, 19)))
        .unwrap_or_default();
    html! {
        header class={ "topbar " (color_class) } {
            div class="topbar-inner" {
                a class="icon-btn" href=(back_href) aria-label="Back" { (icon("back")) }
                h1 { (title) }
                div class="topbar-actions" { (trailing) }
            }
        }
    }
}

pub fn brand_icon() -> Html {
    html! {
        span class="brand-icon" { (brand_mark("brand-mark-sm")) }
    }
}

pub fn weekday_name_long(weekday: chrono::Weekday) -> &'static str {
    weekday_long_name(weekday)
}

pub fn weekday_name_short(weekday: chrono::Weekday) -> &'static str {
    weekday_name(weekday)
}

/// Formats an integer with thousands separators for plain display.
pub fn thousands(value: usize) -> String {
    let digits = value.to_string();
    let mut result = String::new();
    for (index, ch) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index).is_multiple_of(3) {
            result.push(',');
        }
        result.push(ch);
    }
    result
}
