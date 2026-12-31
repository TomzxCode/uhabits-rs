use std::collections::HashMap;

use axum::extract::{Path, Query, State};
use axum::response::{IntoResponse, Redirect, Response};
use chrono::{Datelike, Duration, NaiveDate, Weekday};
use maud::{html, Html};

use super::icons::icon;
use super::render::{
    format_long_date, format_short_date_year, format_streak_range, page, score_ring,
    weekday_name_long, weekday_name_short, PageOptions,
};
use super::AppState;
use crate::domain::{
    analyze, bucket_scores, count_skipped_days, days_label, format_number, frequency_label,
    grouped_sum, score_at, truncate_date, Analysis, Entry, Habit, HabitType, ScorePoint,
    TargetType, TruncateField, SKIP, UNKNOWN, YES_AUTO, YES_MANUAL,
};
use crate::settings::Settings;

const SCORE_BUCKETS: [&str; 5] = ["day", "week", "month", "quarter", "year"];
const BOOL_HISTORY_BUCKETS: [&str; 4] = ["week", "month", "quarter", "year"];
const NUM_HISTORY_BUCKETS: [&str; 5] = ["day", "week", "month", "quarter", "year"];
const CALENDAR_WEEKS: i64 = 22;

fn bucket_field(bucket: &str) -> TruncateField {
    match bucket {
        "day" => TruncateField::Day,
        "week" => TruncateField::Week,
        "month" => TruncateField::Month,
        "quarter" => TruncateField::Quarter,
        "year" => TruncateField::Year,
        _ => TruncateField::Week,
    }
}

fn bucket_label(bucket: &str) -> &'static str {
    match bucket {
        "day" => "Day",
        "week" => "Week",
        "month" => "Month",
        "quarter" => "Quarter",
        _ => "Year",
    }
}

fn weekday_from_index(index: u8) -> Weekday {
    match index % 7 {
        0 => Weekday::Sun,
        1 => Weekday::Mon,
        2 => Weekday::Tue,
        3 => Weekday::Wed,
        4 => Weekday::Thu,
        5 => Weekday::Fri,
        _ => Weekday::Sat,
    }
}

fn reminder_summary(reminder: crate::domain::Reminder) -> String {
    let days = days_label(reminder.days);
    let time = reminder.time_label();
    if days == "Every day" {
        format!("Every day at {time}")
    } else {
        format!("{days} at {time}")
    }
}

pub async fn detail_page(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Query(query): Query<HashMap<String, String>>,
) -> Response {
    let settings = state.settings();
    let today = state.today();
    let loaded = {
        let store = state.store();
        let Some(habit) = store.get_habit(id).ok().flatten() else {
            return Redirect::to("/?notice=error&code=not_found").into_response();
        };
        let original = match store.load_original_entries(id) {
            Ok(original) => original,
            Err(error) => {
                tracing::error!(%error, habit_id = id, "failed to load entries");
                return Redirect::to("/?notice=error&code=read").into_response();
            }
        };
        let analysis = analyze(&habit, original, today);
        (habit, analysis)
    };
    let (habit, analysis) = loaded;

    let score_bucket = query
        .get("score")
        .filter(|value| SCORE_BUCKETS.contains(&value.as_str()))
        .cloned()
        .unwrap_or_else(|| {
            if SCORE_BUCKETS.contains(&settings.score_range.as_str()) {
                settings.score_range.clone()
            } else {
                "week".to_string()
            }
        });
    let history_options: &[&str] = if habit.is_numerical() {
        &NUM_HISTORY_BUCKETS
    } else {
        &BOOL_HISTORY_BUCKETS
    };
    let history_bucket = query
        .get("history")
        .filter(|value| history_options.contains(&value.as_str()))
        .cloned()
        .unwrap_or_else(|| {
            if history_options.contains(&settings.history_range.as_str()) {
                settings.history_range.clone()
            } else {
                "week".to_string()
            }
        });

    if settings.score_range != score_bucket || settings.history_range != history_bucket {
        let _ = state.update_settings(|current| {
            current.score_range = score_bucket.clone();
            current.history_range = history_bucket.clone();
        });
    }

    let body = detail_body(
        &habit,
        &analysis,
        today,
        &settings,
        &score_bucket,
        &history_bucket,
    );
    page(
        &habit.name,
        &settings,
        body,
        PageOptions {
            notice: None,
            dialog: true,
        },
    )
    .into_response()
}

fn detail_body(
    habit: &Habit,
    analysis: &Analysis,
    today: NaiveDate,
    settings: &Settings,
    score_bucket: &str,
    history_bucket: &str,
) -> Html {
    let color = habit.color.clamp(0, 19);
    let history_options: &[&str] = if habit.is_numerical() {
        &NUM_HISTORY_BUCKETS
    } else {
        &BOOL_HISTORY_BUCKETS
    };
    html! {
        header class={ "topbar appbar p-" (color) } {
            div class="topbar-inner" {
                a class="icon-btn" href="/" aria-label="Back to habits" { (icon("back")) }
                div class="appbar-title" {
                    h1 { (habit.name) }
                    @if habit.archived {
                        span class="pill pill-on-color" { "Archived" }
                    }
                }
                div class="topbar-actions" {
                    a class="icon-btn" href=(format!("/habits/{}/edit", habit.id)) aria-label="Edit habit" title="Edit habit" {
                        (icon("edit"))
                    }
                    div class="menu-wrap" {
                        button type="button" class="icon-btn" data-menu-trigger="habit-menu" aria-label="Habit options" aria-haspopup="menu" aria-expanded="false" title="More options" {
                            (icon("more"))
                        }
                        div class="menu" id="habit-menu" role="menu" {
                            form method="post" action=(format!("/habits/{}/archive", habit.id)) {
                                button type="submit" role="menuitem" {
                                    (icon(if habit.archived { "unarchive" } else { "archive" }))
                                    span { (if habit.archived { "Unarchive" } else { "Archive" }) }
                                }
                            }
                            a href=(format!("/export/csv?habit={}", habit.id)) role="menuitem" {
                                (icon("download")) span { "Export as CSV" }
                            }
                            hr class="menu-divider";
                            form method="post" action=(format!("/habits/{}/delete", habit.id))
                                data-confirm=(format!("Delete \"{}\"? This permanently removes all of its checkmarks.", habit.name)) {
                                button type="submit" role="menuitem" class="menu-danger" {
                                    (icon("delete")) span { "Delete" }
                                }
                            }
                        }
                    }
                }
            }
        }
        main class={ "detail-page p-" (color) } {
            div class="detail-content" {
                section class="card subtitle-card" {
                    @if !habit.question.trim().is_empty() {
                        p class="subtitle-question" { (habit.question) }
                    }
                    div class="subtitle-meta" {
                        span class="meta-item" { (icon("calendar")) span { (frequency_label(habit.frequency)) } }
                        @if let Some(reminder) = habit.reminder {
                            span class="meta-item" { (icon("bell")) span { (reminder_summary(reminder)) } }
                        }
                    }
                }

                @if habit.habit_type == HabitType::Numerical {
                    (target_card(habit, analysis, today, settings))
                } @else {
                    (overview_card(habit, analysis, today))
                }

                (score_chart_card(habit, analysis, today, settings, score_bucket))
                (history_chart_card(habit, analysis, today, settings, history_bucket, history_options))
                (calendar_card(habit, analysis, today, settings))
                (streaks_card(habit, analysis, today))
                (weekday_card(habit, analysis, settings))

                @if !habit.description.trim().is_empty() {
                    section class="card" {
                        h2 class="card-title" { "Notes" }
                        p class="notes-text" { (habit.description) }
                    }
                }
            }
        }
    }
}

fn format_score_diff(diff: f64) -> String {
    let rounded = (diff * 100.0).round() as i32;
    if rounded > 0 {
        format!("+{rounded}%")
    } else {
        format!("{rounded}%")
    }
}

fn overview_card(habit: &Habit, analysis: &Analysis, today: NaiveDate) -> Html {
    let score_today = score_at(&analysis.scores, today);
    let score_month = score_at(&analysis.scores, today - Duration::days(30));
    let score_year = score_at(&analysis.scores, today - Duration::days(365));
    let total = analysis
        .original
        .get_known()
        .iter()
        .filter(|entry| entry.value == YES_MANUAL)
        .count();
    html! {
        section class="card overview-card" {
            h2 class="card-title" { "Overview" }
            div class="overview-grid" {
                (score_ring(score_today, "score-ring-lg", Some(&habit.name)))
                div class="overview-stats" {
                    div class="overview-stat" {
                        div class="stat-value" { (format!("{:.0}%", score_today * 100.0)) }
                        div class="stat-label" { "Score" }
                    }
                    div class="overview-stat" {
                        div class="stat-value" { (format_score_diff(score_today - score_month)) }
                        div class="stat-label" { "Month" }
                    }
                    div class="overview-stat" {
                        div class="stat-value" { (format_score_diff(score_today - score_year)) }
                        div class="stat-label" { "Year" }
                    }
                    div class="overview-stat" {
                        div class="stat-value" { (crate::web::render::thousands(total)) }
                        div class="stat-label" { "Total" }
                    }
                }
            }
        }
    }
}

fn target_card(habit: &Habit, analysis: &Analysis, today: NaiveDate, settings: &Settings) -> Html {
    let oldest = analysis.computed.oldest_date().unwrap_or(today);
    let entries = analysis.computed.get_by_interval(oldest, today);
    let fw = settings.first_weekday;
    let sum = |field: TruncateField| {
        grouped_sum(&entries, field, fw, true)
            .first()
            .map(|entry| entry.value)
            .unwrap_or(0)
    };
    let skipped = |field: TruncateField| {
        count_skipped_days(&entries, field, fw)
            .first()
            .map(|entry| entry.value)
            .unwrap_or(0)
    };
    let value_today = sum(TruncateField::Day);
    let value_week = sum(TruncateField::Week);
    let value_month = sum(TruncateField::Month);
    let value_quarter = sum(TruncateField::Quarter);
    let value_year = sum(TruncateField::Year);
    let skip_today = skipped(TruncateField::Day);
    let skip_week = skipped(TruncateField::Week);
    let skip_month = skipped(TruncateField::Month);
    let skip_quarter = skipped(TruncateField::Quarter);
    let skip_year = skipped(TruncateField::Year);

    let denominator = habit.frequency.denominator.max(1) as f64;
    let daily_target = habit.target_value / denominator;
    let days_in_month = days_in_month(today) as f64;
    let days_in_year = if is_leap_year(today.year()) {
        366.0
    } else {
        365.0
    };
    let mut target_today = daily_target;
    let mut target_week = if habit.frequency.denominator == 7 {
        habit.target_value
    } else {
        daily_target * 7.0
    };
    let mut target_month = match habit.frequency.denominator {
        30 | 31 => habit.target_value,
        7 => habit.target_value * (days_in_month / 7.0).floor(),
        _ => daily_target * days_in_month,
    };
    let mut target_quarter = match habit.frequency.denominator {
        30 | 31 => habit.target_value * 3.0,
        7 => habit.target_value * 13.0,
        _ => daily_target * 91.0,
    };
    let mut target_year = match habit.frequency.denominator {
        30 | 31 => habit.target_value * 12.0,
        7 => habit.target_value * 52.0,
        _ => daily_target * days_in_year,
    };
    target_today = (target_today - daily_target * skip_today as f64).max(0.0);
    target_week = (target_week - daily_target * skip_week as f64).max(0.0);
    target_month = (target_month - daily_target * skip_month as f64).max(0.0);
    target_quarter = (target_quarter - daily_target * skip_quarter as f64).max(0.0);
    target_year = (target_year - daily_target * skip_year as f64).max(0.0);

    let mut rows: Vec<(&str, f64, f64)> = Vec::new();
    if habit.frequency.denominator <= 1 {
        rows.push(("Today", value_today as f64 / 1000.0, target_today));
    }
    if habit.frequency.denominator <= 7 {
        rows.push(("This week", value_week as f64 / 1000.0, target_week));
    }
    rows.push(("This month", value_month as f64 / 1000.0, target_month));
    rows.push((
        "This quarter",
        value_quarter as f64 / 1000.0,
        target_quarter,
    ));
    rows.push(("This year", value_year as f64 / 1000.0, target_year));

    html! {
        section class="card" {
            div class="card-head" {
                h2 class="card-title" { "Target" }
                span class="card-note" { (habit.target_summary()) " · " (frequency_label(habit.frequency)) }
            }
            div class="target-list" {
                @for (label, actual, target) in rows {
                    (target_row(label, actual, target, habit))
                }
            }
        }
    }
}

fn target_row(label: &str, actual: f64, target: f64, habit: &Habit) -> Html {
    let ratio = if target > 0.0 {
        actual / target
    } else if actual > 0.0 {
        1.0
    } else {
        0.0
    };
    let width = (ratio.clamp(0.0, 1.0) * 100.0).max(if actual > 0.0 { 2.0 } else { 0.0 });
    let at_most = habit.target_type == TargetType::AtMost;
    let met = if at_most {
        actual <= target
    } else {
        actual >= target
    };
    let over = at_most && actual > target;
    let status = if at_most {
        if over {
            format!("Over by {} {}", format_number(actual - target), habit.unit)
        } else if met {
            "Within target".to_string()
        } else {
            format!(
                "{} {} remaining",
                format_number(target - actual),
                habit.unit
            )
        }
    } else if met {
        "Target met".to_string()
    } else {
        format!("{} {} to go", format_number(target - actual), habit.unit)
    };
    let unit = if habit.unit.trim().is_empty() {
        String::new()
    } else {
        format!(" {}", habit.unit.trim())
    };
    html! {
        div class="target-row" {
            div class="target-row-head" {
                span class="target-label" { (label) }
                span class="target-values" { (format_number(actual)) (unit) " / " (format_number(target)) (unit) }
            }
            div class={"progress" (if over { " over" } else if met { " met" } else { "" })} role="progressbar"
                aria-label=(label) aria-valuemin="0" aria-valuemax=(format!("{:.2}", target.max(0.0)))
                aria-valuenow=(format!("{:.2}", actual)) {
                span class="progress-fill" style=(format!("width: {width:.1}%")) {}
            }
            div class="target-status" { (status) }
        }
    }
}

fn days_in_month(date: NaiveDate) -> u32 {
    let (year, month) = (date.year(), date.month());
    let next = if month == 12 {
        NaiveDate::from_ymd_opt(year + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(year, month + 1, 1)
    }
    .expect("valid month");
    (next - Duration::days(1)).day()
}

fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn range_selector(
    habit_id: i64,
    select_name: &str,
    current: &str,
    options: &[&str],
    other_name: &str,
    other_value: &str,
) -> Html {
    html! {
        form method="get" action=(format!("/habits/{habit_id}")) class="range-form" {
            input type="hidden" name=(other_name) value=(other_value);
            div class="select-wrap" {
                select class="select-inline" name=(select_name) aria-label=(format!("{} range", if select_name == "score" { "Score" } else { "History" })) data-auto-submit {
                    @for option in options {
                        option value=(option) selected[ *option == current ] { (bucket_label(option)) }
                    }
                }
                span class="select-chevron" { (icon("chevron_down")) }
            }
            noscript { button type="submit" class="btn btn-text btn-small" { "Update" } }
        }
    }
}

fn score_chart_card(
    habit: &Habit,
    analysis: &Analysis,
    today: NaiveDate,
    settings: &Settings,
    bucket: &str,
) -> Html {
    let oldest = analysis.computed.oldest_date().unwrap_or(today);
    let field = bucket_field(bucket);
    let points = bucket_scores(
        &analysis.scores,
        oldest,
        today,
        field,
        settings.first_weekday,
    );
    let has_data = !analysis.original.is_empty();
    html! {
        section class="card" {
            div class="card-head" {
                h2 class="card-title" { "Score" }
                (range_selector(habit.id, "score", bucket, &SCORE_BUCKETS, "history", &settings.history_range))
            }
            @if has_data {
                (render_score_chart(&points, field))
            } @else {
                div class="chart-empty" {
                    (icon("trend"))
                    div { "No score history yet" }
                    p { "Add a checkmark and your habit strength will start to grow." }
                }
            }
        }
    }
}

fn history_chart_card(
    habit: &Habit,
    analysis: &Analysis,
    today: NaiveDate,
    settings: &Settings,
    bucket: &str,
    options: &[&str],
) -> Html {
    let oldest = analysis.computed.oldest_date().unwrap_or(today);
    let field = bucket_field(bucket);
    let entries = analysis.computed.get_by_interval(oldest, today);
    let mut sums = grouped_sum(
        &entries,
        field,
        settings.first_weekday,
        habit.is_numerical(),
    );
    sums.reverse();
    if sums.len() > 18 {
        sums = sums.split_off(sums.len() - 18);
    }
    let has_data = !analysis.original.is_empty();
    html! {
        section class="card" {
            div class="card-head" {
                h2 class="card-title" { "History" }
                (range_selector(habit.id, "history", bucket, options, "score", &settings.score_range))
            }
            @if has_data {
                (render_history_chart(&sums, field, habit))
            } @else {
                div class="chart-empty" {
                    (icon("history"))
                    div { "No history yet" }
                    p { "Completed days will appear here as bars." }
                }
            }
        }
    }
}

fn score_axis_label(date: NaiveDate, field: TruncateField, first: bool) -> String {
    let month = crate::domain::month_short_name(date.month());
    match field {
        TruncateField::Day | TruncateField::Week => format!("{month} {}", date.day()),
        TruncateField::Month => {
            if first || date.month() == 1 {
                format!("{month} '{}", date.year().rem_euclid(100))
            } else {
                month.to_string()
            }
        }
        TruncateField::Quarter => format!(
            "Q{} '{}",
            (date.month() - 1) / 3 + 1,
            date.year().rem_euclid(100)
        ),
        TruncateField::Year => date.year().to_string(),
    }
}

fn bar_axis_label(date: NaiveDate, field: TruncateField) -> String {
    let month = crate::domain::month_short_name(date.month());
    match field {
        TruncateField::Day | TruncateField::Week => format!("{month} {}", date.day()),
        TruncateField::Month => {
            if date.month() == 1 {
                format!("{month} '{}", date.year().rem_euclid(100))
            } else {
                month.to_string()
            }
        }
        TruncateField::Quarter => format!(
            "Q{} '{}",
            (date.month() - 1) / 3 + 1,
            date.year().rem_euclid(100)
        ),
        TruncateField::Year => date.year().to_string(),
    }
}

fn render_score_chart(points: &[ScorePoint], field: TruncateField) -> Html {
    const WIDTH: f64 = 820.0;
    const HEIGHT: f64 = 236.0;
    const LEFT: f64 = 44.0;
    const RIGHT: f64 = 28.0;
    const TOP: f64 = 14.0;
    const BOTTOM: f64 = 36.0;
    let plot_w = WIDTH - LEFT - RIGHT;
    let plot_h = HEIGHT - TOP - BOTTOM;
    let n = points.len();
    if n == 0 {
        return html! { div class="chart-empty" { "No scores to chart." } };
    }
    let x_at = |index: usize| -> f64 {
        if n == 1 {
            LEFT + plot_w / 2.0
        } else {
            LEFT + index as f64 * plot_w / (n - 1) as f64
        }
    };
    let y_at = |value: f64| -> f64 { TOP + (1.0 - value.clamp(0.0, 1.0)) * plot_h };

    let grid_lines: Vec<(f64, String)> = [0.0_f64, 0.2, 0.4, 0.6, 0.8, 1.0]
        .iter()
        .map(|fraction| {
            let y = TOP + (1.0 - fraction) * plot_h;
            (y, format!("{:.0}%", fraction * 100.0))
        })
        .collect();

    let polyline: String = points
        .iter()
        .enumerate()
        .map(|(index, point)| format!("{:.1},{:.1}", x_at(index), y_at(point.value)))
        .collect::<Vec<_>>()
        .join(" ");

    // Show at most six x-axis labels, always including both ends.
    let label_indices: Vec<usize> = if n <= 6 {
        (0..n).collect()
    } else {
        let mut indices: Vec<usize> = (0..6)
            .map(|k| ((n - 1) as f64 * k as f64 / 5.0).round() as usize)
            .collect();
        indices.dedup();
        indices
    };
    let dot_step = (n as f64 / 30.0).ceil().max(1.0) as usize;

    html! {
        div class="chart-wrap" {
            svg class="chart-svg" viewBox=(format!("0 0 {WIDTH:.0} {HEIGHT:.0}")) role="img" aria-label="Habit score over time" {
                @for (y, label) in &grid_lines {
                    line class="chart-grid" x1=(format!("{LEFT:.1}")) y1=(format!("{y:.1}")) x2=(format!("{:.1}", WIDTH - RIGHT)) y2=(format!("{y:.1}")) {}
                    text x=(format!("{:.1}", LEFT - 8.0)) y=(format!("{:.1}", y + 3.5)) text-anchor="end" { (label) }
                }
                @if n > 1 {
                    polyline class="chart-line" points=(polyline) {}
                }
                @for (index, point) in points.iter().enumerate() {
                    @if n == 1 || index % dot_step == 0 || index == n - 1 {
                        circle class="chart-dot" cx=(format!("{:.1}", x_at(index))) cy=(format!("{:.1}", y_at(point.value))) r="4" {
                            title { (format!("{}: {:.0}%", format_short_date_year(point.date), point.value * 100.0)) }
                        }
                    }
                }
                @for index in label_indices {
                    @let point = &points[index];
                    text x=(format!("{:.1}", x_at(index))) y=(format!("{:.0}", HEIGHT - 12.0)) text-anchor="middle" {
                        (score_axis_label(point.date, field, index == 0))
                    }
                }
            }
        }
    }
}

fn render_history_chart(entries: &[Entry], field: TruncateField, habit: &Habit) -> Html {
    const WIDTH: f64 = 820.0;
    const HEIGHT: f64 = 230.0;
    const LEFT: f64 = 14.0;
    const RIGHT: f64 = 14.0;
    const TOP: f64 = 24.0;
    const BOTTOM: f64 = 36.0;
    let plot_w = WIDTH - LEFT - RIGHT;
    let plot_h = HEIGHT - TOP - BOTTOM;
    let baseline = TOP + plot_h;
    if entries.is_empty() {
        return html! { div class="chart-empty" { "No entries to chart." } };
    }
    let max_value = entries
        .iter()
        .map(|entry| entry.value as f64 / 1000.0)
        .fold(0.0_f64, f64::max);
    if max_value <= 0.0 {
        return html! {
            div class="chart-empty" {
                (icon("history"))
                div { "Nothing completed in this range yet" }
                p { "Checkmarks you add will show up as bars." }
            }
        };
    }
    let y_max = max_value * 1.15;
    let slot = plot_w / entries.len() as f64;
    let bar_width = (slot * 0.58).min(34.0);
    let grid_lines: Vec<f64> = (0..=4)
        .map(|i| TOP + plot_h - plot_h * i as f64 / 4.0)
        .collect();
    html! {
        div class="chart-wrap" {
            svg class="chart-svg" viewBox=(format!("0 0 {WIDTH:.0} {HEIGHT:.0}")) role="img" aria-label="Habit history" {
                @for y in &grid_lines {
                    line class="chart-grid" x1=(format!("{LEFT:.1}")) y1=(format!("{y:.1}")) x2=(format!("{:.1}", WIDTH - RIGHT)) y2=(format!("{y:.1}")) {}
                }
                @for (index, entry) in entries.iter().enumerate() {
                    @let value = entry.value as f64 / 1000.0;
                    @let height = if value > 0.0 { (value / y_max * plot_h).max(3.0) } else { 0.0 };
                    @let x = LEFT + slot * index as f64 + (slot - bar_width) / 2.0;
                    @let y = baseline - height;
                    @let display = if habit.is_numerical() { format_number(value) } else { format!("{value:.0}") };
                    @let title = if habit.is_numerical() {
                        format!("{}: {} {}", bar_axis_label(entry.date, field), format_number(value), habit.unit)
                    } else {
                        format!("{}: {value:.0} completed", bar_axis_label(entry.date, field))
                    };
                    @if height > 0.0 {
                        rect class="chart-bar" x=(format!("{x:.1}")) y=(format!("{y:.1}")) width=(format!("{bar_width:.1}")) height=(format!("{height:.1}")) rx="3" {
                            title { (title) }
                        }
                    }
                    text class={ "chart-value-label" (if value <= 0.0 { " zero" } else { "" }) }
                        x=(format!("{:.1}", x + bar_width / 2.0)) y=(format!("{:.1}", (y - 7.0).max(12.0))) text-anchor="middle" {
                        (display)
                    }
                    text x=(format!("{:.1}", x + bar_width / 2.0)) y=(format!("{:.0}", HEIGHT - 12.0)) text-anchor="middle" {
                        (bar_axis_label(entry.date, field))
                    }
                }
            }
        }
    }
}

fn calendar_day_classes(habit: &Habit, value: i32, unknown_enabled: bool) -> &'static str {
    if habit.is_numerical() {
        if value == UNKNOWN {
            "unknown"
        } else if value == SKIP {
            "skip"
        } else if habit.is_completed(value) {
            "on"
        } else {
            "grey"
        }
    } else {
        match value {
            YES_MANUAL => "on",
            YES_AUTO => "auto",
            SKIP => "skip",
            UNKNOWN if unknown_enabled => "unknown",
            _ => "off",
        }
    }
}

fn calendar_card(
    habit: &Habit,
    analysis: &Analysis,
    today: NaiveDate,
    settings: &Settings,
) -> Html {
    let fw = settings.first_weekday % 7;
    let current_week = truncate_date(today, TruncateField::Week, fw);
    let start_week = current_week - Duration::days((CALENDAR_WEEKS - 1) * 7);

    // Month header runs.
    struct MonthRun {
        start_col: usize,
        span: usize,
        label: String,
    }
    let mut runs: Vec<MonthRun> = Vec::new();
    for week in 0..CALENDAR_WEEKS {
        let date = start_week + Duration::days(week * 7);
        let label_key = (date.year(), date.month());
        let extend = runs
            .last()
            .map(|run| {
                let last_week = run.start_col - 1 + run.span - 1;
                let last_date = start_week + Duration::days(last_week as i64 * 7);
                (last_date.year(), last_date.month()) == label_key
            })
            .unwrap_or(false);
        if extend {
            if let Some(run) = runs.last_mut() {
                run.span += 1;
            }
        } else {
            let run_index = runs.len();
            let month = crate::domain::month_short_name(date.month());
            let label = if run_index == 0 || date.month() == 1 {
                format!("{month} {}", date.year())
            } else {
                month.to_string()
            };
            runs.push(MonthRun {
                start_col: week as usize + 1,
                span: 1,
                label,
            });
        }
    }

    html! {
        section class="card" {
            h2 class="card-title" { "Calendar" }
            div class="calendar-scroll" {
                div class="calendar-grid" style=(format!("grid-template-columns: repeat({CALENDAR_WEEKS}, 28px) 38px;")) {
                    @for run in &runs {
                        div class="cal-month" style=(format!("grid-column: {} / span {}; grid-row: 1;", run.start_col, run.span)) {
                            (run.label)
                        }
                    }
                    @for week in 0..CALENDAR_WEEKS {
                        @for row in 0..7_i64 {
                            @let date = start_week + Duration::days(week * 7 + row);
                            @let col = week as usize + 1;
                            @let grid_row = row as usize + 2;
                            @if date > today {
                                span class="cal-day future" style=(format!("grid-column: {col}; grid-row: {grid_row};")) aria-hidden="true" {}
                            } @else {
                                @let entry = analysis.computed.get(date);
                                @let state_class = calendar_day_classes(habit, entry.value, settings.unknown_enabled);
                                @let value_label = calendar_value_label(habit, entry.value);
                                @let aria = format!(
                                    "{}, {}: {}{}",
                                    habit.name,
                                    format_long_date(date),
                                    value_label,
                                    if entry.notes.is_empty() { String::new() } else { format!(". Note: {}", entry.notes) }
                                );
                                button type="button"
                                    class={ "cal-day " (state_class) (if date == today { " today" } else { "" }) }
                                    style=(format!("grid-column: {col}; grid-row: {grid_row};"))
                                    data-entry-trigger
                                    data-habit-id=(habit.id) data-habit-name=(habit.name)
                                    data-kind=(if habit.is_numerical() { "numerical" } else { "yesno" })
                                    data-date=(date.format("%Y-%m-%d")) data-date-label=(format_long_date(date))
                                    data-value=(entry.value) data-notes=(entry.notes) data-context="detail"
                                    data-target-type=(match habit.target_type { TargetType::AtLeast => "at_least", TargetType::AtMost => "at_most" })
                                    data-target-value=(habit.target_value) data-unit=(habit.unit)
                                    aria-label=(aria) title=(aria) {
                                    (date.day())
                                    @if !entry.notes.is_empty() { span class="cal-note-dot" {} }
                                }
                            }
                        }
                    }
                    @for row in 0..7_i64 {
                        @let date = start_week + Duration::days(row);
                        div class="cal-weekday" style=(format!("grid-column: {}; grid-row: {};", CALENDAR_WEEKS + 1, row + 2)) {
                            (weekday_name_short(date.weekday()))
                        }
                    }
                }
            }
            div class="calendar-footer" {
                div class="legend" aria-label="Calendar legend" {
                    span class="legend-item" { span class="legend-swatch on" {} span { "Done" } }
                    @if habit.habit_type == HabitType::YesNo {
                        span class="legend-item" { span class="legend-swatch auto" {} span { "Automatic" } }
                    } @else {
                        span class="legend-item" { span class="legend-swatch grey" {} span { "Below target" } }
                    }
                    span class="legend-item" { span class="legend-swatch skip" {} span { "Skipped" } }
                    @if habit.habit_type == HabitType::Numerical || settings.unknown_enabled {
                        span class="legend-item" { span class="legend-swatch unknown" {} span { "No data" } }
                    } @else {
                        span class="legend-item" { span class="legend-swatch off" {} span { "Missed" } }
                    }
                }
                span class="calendar-hint" { "Click a day to edit it. Today is outlined." }
            }
        }
    }
}

fn calendar_value_label(habit: &Habit, value: i32) -> String {
    if habit.is_numerical() {
        if value == UNKNOWN {
            "No data".to_string()
        } else if value == SKIP {
            "Skipped".to_string()
        } else {
            let shown = format_number(value as f64 / 1000.0);
            if habit.is_completed(value) {
                format!("{shown} {} (target met)", habit.unit)
            } else {
                format!("{shown} {}", habit.unit)
            }
        }
    } else {
        match value {
            YES_MANUAL => "Done".to_string(),
            YES_AUTO => "Done automatically".to_string(),
            SKIP => "Skipped".to_string(),
            UNKNOWN => "No data".to_string(),
            _ => "Missed".to_string(),
        }
    }
}

fn streaks_card(habit: &Habit, analysis: &Analysis, today: NaiveDate) -> Html {
    let current = analysis.current_streak(today);
    html! {
        section class="card" {
            div class="card-head" {
                h2 class="card-title" { "Best streaks" }
                @if let Some(streak) = current {
                    span class="pill pill-current" { (icon("flame")) " Current: " (streak.length()) " " (if streak.length() == 1 { "day" } else { "days" }) }
                } @else {
                    span class="card-note" { "No active streak today" }
                }
            }
            @if analysis.best_streaks.is_empty() {
                div class="chart-empty small" {
                    (icon("flame"))
                    div { "No streaks yet" }
                    p { "Check off " (habit.name) " to start one." }
                }
            } @else {
                div class="streak-list" {
                    @for (index, streak) in analysis.best_streaks.iter().take(10).enumerate() {
                        div class="streak-item" {
                            span class="streak-rank" { (index + 1) }
                            span class="streak-flame" { (icon("flame")) }
                            div class="streak-text" {
                                div class="streak-length" { (streak.length()) " " (if streak.length() == 1 { "day" } else { "days" }) }
                                div class="streak-range" { (format_streak_range(*streak)) }
                            }
                            @if streak.end == today {
                                span class="pill pill-current" { "Current" }
                            }
                        }
                    }
                }
            }
        }
    }
}

fn weekday_card(habit: &Habit, analysis: &Analysis, settings: &Settings) -> Html {
    let mut counts = [0usize; 7];
    for entry in analysis.original.get_known() {
        let counted = match habit.habit_type {
            HabitType::YesNo => entry.value == YES_MANUAL,
            HabitType::Numerical => entry.value != UNKNOWN && habit.is_completed(entry.value),
        };
        if counted {
            counts[entry.date.weekday().num_days_from_sunday() as usize] += 1;
        }
    }
    let max = counts.iter().copied().max().unwrap_or(0);
    let columns: Vec<Html> = (0..7_u8)
        .map(|offset| {
            let weekday = weekday_from_index((settings.first_weekday + offset) % 7);
            let count = counts[weekday.num_days_from_sunday() as usize];
            let percent = if max > 0 {
                (count as f64 / max as f64 * 100.0).max(if count > 0 { 8.0 } else { 0.0 })
            } else {
                0.0
            };
            html! {
                div class="rhythm-col" title=(format!("{}: {} completed {}", weekday_name_long(weekday), count, if count == 1 { "day" } else { "days" })) {
                    span class="rhythm-count" { (count) }
                    div class="rhythm-bar-wrap" {
                        div class="rhythm-bar" style=(format!("height: {percent:.1}%")) {}
                    }
                    span class="rhythm-day" { (weekday_name_short(weekday)) }
                }
            }
        })
        .collect();
    html! {
        section class="card" {
            div class="card-head" {
                h2 class="card-title" { "Weekday rhythm" }
                span class="card-note" { "Completed days by weekday, all time" }
            }
            div class="rhythm" role="img" aria-label="Completed days by weekday" {
                @for column in columns {
                    (column)
                }
            }
        }
    }
}
