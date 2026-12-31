use axum::extract::{Form, Path, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Redirect, Response};
use maud::{html, Html};
use serde::Deserialize;

use super::icons::icon;
use super::render::{page, PageOptions};
use super::AppState;
use crate::domain::{format_number, Frequency, Habit, HabitDraft, HabitType, Reminder, TargetType};
use crate::settings::Settings;
use crate::store::PALETTE_NAMES;

#[derive(Debug, Default, Deserialize)]
pub struct HabitForm {
    pub name: Option<String>,
    pub question: Option<String>,
    pub description: Option<String>,
    pub kind: Option<String>,
    pub color: Option<String>,
    pub freq_mode: Option<String>,
    pub every_days: Option<String>,
    pub per_week: Option<String>,
    pub per_month: Option<String>,
    pub custom_num: Option<String>,
    pub custom_den: Option<String>,
    pub num_freq_mode: Option<String>,
    pub target_type: Option<String>,
    pub target_value: Option<String>,
    pub unit: Option<String>,
    pub reminder_on: Option<String>,
    pub reminder_time: Option<String>,
    pub rday_0: Option<String>,
    pub rday_1: Option<String>,
    pub rday_2: Option<String>,
    pub rday_3: Option<String>,
    pub rday_4: Option<String>,
    pub rday_5: Option<String>,
    pub rday_6: Option<String>,
    pub archived: Option<String>,
    pub uuid: Option<String>,
}

#[derive(Clone, Debug)]
pub struct HabitFormValues {
    pub id: Option<i64>,
    pub name: String,
    pub question: String,
    pub description: String,
    pub kind: HabitType,
    pub color: i32,
    pub freq_mode: String,
    pub every_days: String,
    pub per_week: String,
    pub per_month: String,
    pub custom_num: String,
    pub custom_den: String,
    pub num_freq_mode: String,
    pub target_type: TargetType,
    pub target_value: String,
    pub unit: String,
    pub reminder_on: bool,
    pub reminder_time: String,
    /// Indexed by Loop weekday bit: 0 Saturday, 1 Sunday, 2 Monday, ... 6 Friday.
    pub reminder_days: [bool; 7],
    pub archived: bool,
    pub uuid: String,
    pub error: Option<String>,
}

impl HabitFormValues {
    pub fn new(settings: &Settings) -> Self {
        Self {
            id: None,
            name: String::new(),
            question: String::new(),
            description: String::new(),
            kind: HabitType::YesNo,
            color: settings.default_color.clamp(0, 19),
            freq_mode: "daily".to_string(),
            every_days: "2".to_string(),
            per_week: "3".to_string(),
            per_month: "8".to_string(),
            custom_num: "3".to_string(),
            custom_den: "7".to_string(),
            num_freq_mode: "daily".to_string(),
            target_type: TargetType::AtLeast,
            target_value: "1".to_string(),
            unit: String::new(),
            reminder_on: false,
            reminder_time: "08:00".to_string(),
            reminder_days: [true; 7],
            archived: false,
            uuid: String::new(),
            error: None,
        }
    }

    pub fn from_habit(habit: &Habit) -> Self {
        let freq = habit.frequency;
        let (freq_mode, every_days, per_week, per_month, custom_num, custom_den) =
            if freq.numerator == 1 && freq.denominator == 1 {
                (
                    "daily".to_string(),
                    "2".to_string(),
                    "1".to_string(),
                    "1".to_string(),
                    "3".to_string(),
                    "7".to_string(),
                )
            } else if freq.numerator == 1 && (freq.denominator == 30 || freq.denominator == 31) {
                (
                    "per_month".to_string(),
                    "2".to_string(),
                    "1".to_string(),
                    "1".to_string(),
                    "3".to_string(),
                    "7".to_string(),
                )
            } else if freq.numerator == 1 && freq.denominator > 1 {
                (
                    "every_days".to_string(),
                    freq.denominator.to_string(),
                    "1".to_string(),
                    "1".to_string(),
                    "3".to_string(),
                    "7".to_string(),
                )
            } else if freq.denominator == 7 {
                (
                    "per_week".to_string(),
                    "2".to_string(),
                    freq.numerator.to_string(),
                    freq.denominator.to_string(),
                    "3".to_string(),
                    "7".to_string(),
                )
            } else if freq.denominator == 30 || freq.denominator == 31 {
                (
                    "per_month".to_string(),
                    "2".to_string(),
                    "3".to_string(),
                    freq.numerator.to_string(),
                    "3".to_string(),
                    "7".to_string(),
                )
            } else {
                (
                    "custom".to_string(),
                    "2".to_string(),
                    "3".to_string(),
                    "8".to_string(),
                    freq.numerator.to_string(),
                    freq.denominator.to_string(),
                )
            };
        let num_freq_mode = match freq.denominator {
            7 => "weekly",
            30 | 31 => "monthly",
            _ => "daily",
        }
        .to_string();
        let reminder = habit.reminder;
        let mut reminder_days = [false; 7];
        if let Some(reminder) = reminder {
            for (bit, selected) in reminder_days.iter_mut().enumerate() {
                *selected = reminder.days & (1 << bit) != 0;
            }
        } else {
            reminder_days = [true; 7];
        }
        let reminder_time = reminder
            .map(|r| format!("{:02}:{:02}", r.hour, r.minute))
            .unwrap_or_else(|| "08:00".to_string());
        Self {
            id: Some(habit.id),
            name: habit.name.clone(),
            question: habit.question.clone(),
            description: habit.description.clone(),
            kind: habit.habit_type,
            color: habit.color.clamp(0, 19),
            freq_mode,
            every_days,
            per_week,
            per_month,
            custom_num,
            custom_den,
            num_freq_mode,
            target_type: habit.target_type,
            target_value: format_number(habit.target_value),
            unit: habit.unit.clone(),
            reminder_on: reminder.is_some(),
            reminder_time,
            reminder_days,
            archived: habit.archived,
            uuid: habit.uuid.clone(),
            error: None,
        }
    }

    pub fn from_form(form: &HabitForm, settings: &Settings, existing: Option<&Habit>) -> Self {
        let default = existing
            .map(Self::from_habit)
            .unwrap_or_else(|| Self::new(settings));
        let color = form
            .color
            .as_deref()
            .and_then(|value| value.parse::<i32>().ok())
            .map(|value| value.clamp(0, 19))
            .unwrap_or(default.color);
        let kind = match form.kind.as_deref() {
            Some("numerical") => HabitType::Numerical,
            Some("yes_no") | Some("yesno") => HabitType::YesNo,
            _ => default.kind,
        };
        let target_type = match form.target_type.as_deref() {
            Some("at_most") => TargetType::AtMost,
            Some("at_least") => TargetType::AtLeast,
            _ => default.target_type,
        };
        let text = |value: &Option<String>, fallback: &str| {
            value.clone().unwrap_or_else(|| fallback.to_string())
        };
        let bits = |bit: usize| -> bool {
            let key = match bit {
                0 => form.rday_0.as_ref(),
                1 => form.rday_1.as_ref(),
                2 => form.rday_2.as_ref(),
                3 => form.rday_3.as_ref(),
                4 => form.rday_4.as_ref(),
                5 => form.rday_5.as_ref(),
                _ => form.rday_6.as_ref(),
            };
            key.is_some()
        };
        let reminder_days = [
            bits(0),
            bits(1),
            bits(2),
            bits(3),
            bits(4),
            bits(5),
            bits(6),
        ];
        Self {
            id: existing.map(|habit| habit.id),
            name: text(&form.name, ""),
            question: text(&form.question, ""),
            description: text(&form.description, ""),
            kind,
            color,
            freq_mode: text(&form.freq_mode, &default.freq_mode),
            every_days: text(&form.every_days, &default.every_days),
            per_week: text(&form.per_week, &default.per_week),
            per_month: text(&form.per_month, &default.per_month),
            custom_num: text(&form.custom_num, &default.custom_num),
            custom_den: text(&form.custom_den, &default.custom_den),
            num_freq_mode: text(&form.num_freq_mode, &default.num_freq_mode),
            target_type,
            target_value: text(&form.target_value, &default.target_value),
            unit: text(&form.unit, ""),
            reminder_on: form.reminder_on.is_some(),
            reminder_time: text(&form.reminder_time, &default.reminder_time),
            reminder_days,
            archived: form.archived.is_some(),
            uuid: existing
                .map(|habit| habit.uuid.clone())
                .unwrap_or_else(|| form.uuid.clone().unwrap_or_default()),
            error: None,
        }
    }

    pub fn to_draft(&self) -> Result<HabitDraft, String> {
        let name = self.name.trim().to_string();
        if name.is_empty() {
            return Err("Name cannot be blank.".to_string());
        }
        let number =
            |value: &str, fallback: i32| -> i32 { value.trim().parse::<i32>().unwrap_or(fallback) };
        let (frequency, habit_type, target_type, target_value, unit) = match self.kind {
            HabitType::YesNo => {
                let frequency = match self.freq_mode.as_str() {
                    "every_days" => {
                        let days = number(&self.every_days, 2).clamp(1, 365);
                        if days <= 1 {
                            Frequency::daily()
                        } else {
                            Frequency::new(1, days)
                        }
                    }
                    "per_week" => {
                        let times = number(&self.per_week, 3).clamp(1, 6);
                        Frequency::new(times, 7)
                    }
                    "per_month" => {
                        let times = number(&self.per_month, 8).clamp(1, 29);
                        Frequency::new(times, 30)
                    }
                    "custom" => {
                        let num = number(&self.custom_num, 3);
                        let den = number(&self.custom_den, 7);
                        Frequency::sanitized(num, den)
                    }
                    _ => Frequency::daily(),
                };
                (
                    frequency,
                    HabitType::YesNo,
                    TargetType::AtLeast,
                    0.0,
                    String::new(),
                )
            }
            HabitType::Numerical => {
                let frequency = match self.num_freq_mode.as_str() {
                    "weekly" => Frequency::new(1, 7),
                    "monthly" => Frequency::new(1, 30),
                    _ => Frequency::daily(),
                };
                let target_text = self.target_value.trim().replace(',', ".");
                let target_value: f64 = target_text
                    .parse()
                    .map_err(|_| "Target must be a number greater than 0.".to_string())?;
                if !target_value.is_finite() || target_value <= 0.0 {
                    return Err("Target must be a number greater than 0.".to_string());
                }
                (
                    frequency,
                    HabitType::Numerical,
                    self.target_type,
                    target_value,
                    self.unit.trim().to_string(),
                )
            }
        };

        let reminder = if self.reminder_on {
            let mut parts = self.reminder_time.trim().split(':');
            let hour: u8 = parts
                .next()
                .and_then(|v| v.parse().ok())
                .filter(|h| *h < 24)
                .ok_or_else(|| "Enter a valid reminder time.".to_string())?;
            let minute: u8 = parts
                .next()
                .and_then(|v| v.parse().ok())
                .filter(|m| *m < 60)
                .ok_or_else(|| "Enter a valid reminder time.".to_string())?;
            let mut mask = 0u8;
            for (bit, selected) in self.reminder_days.iter().enumerate() {
                if *selected {
                    mask |= 1 << bit;
                }
            }
            if mask == 0 {
                mask = 127;
            }
            Some(Reminder {
                hour,
                minute,
                days: mask,
            })
        } else {
            None
        };

        Ok(HabitDraft {
            name,
            question: self.question.trim().to_string(),
            description: self.description.trim().to_string(),
            frequency,
            color: self.color.clamp(0, 19),
            archived: self.archived,
            habit_type,
            target_type,
            target_value,
            unit,
            reminder,
            uuid: self.uuid.clone(),
        })
    }
}

fn render_edit(values: &HabitFormValues, settings: &Settings) -> Html {
    let color = values.color.clamp(0, 19);
    let editing = values.id.is_some();
    let title = if editing { "Edit habit" } else { "New habit" };
    let back_href = values
        .id
        .map(|id| format!("/habits/{id}"))
        .unwrap_or_else(|| "/".to_string());
    let action = values
        .id
        .map(|id| format!("/habits/{id}/edit"))
        .unwrap_or_else(|| "/habits/new".to_string());
    let question_placeholder = if values.kind == HabitType::Numerical {
        "e.g. How many miles did you run today?"
    } else {
        "e.g. Did you meditate for at least 10 minutes today?"
    };
    let name_placeholder = if values.kind == HabitType::Numerical {
        "e.g. Run"
    } else {
        "e.g. Meditate"
    };
    let reminder_hidden = !values.reminder_on;
    let day_order: [(usize, &str); 7] = [
        (2, "Mon"),
        (3, "Tue"),
        (4, "Wed"),
        (5, "Thu"),
        (6, "Fri"),
        (0, "Sat"),
        (1, "Sun"),
    ];

    let body = html! {
        header class={ "topbar p-" (color) } {
            div class="topbar-inner" {
                a class="icon-btn" href=(back_href) aria-label="Cancel" { (icon("back")) }
                h1 { (title) }
                div class="topbar-actions" {
                    button type="submit" form="habit-form" class="btn btn-small btn-on-color" { "Save" }
                }
            }
        }
        main class={ "edit-page p-" (color) } {
            form id="habit-form" method="post" action=(action) novalidate {
                input type="hidden" name="uuid" value=(values.uuid);
                @if let Some(error) = &values.error {
                    div class="form-error" role="alert" { (error) }
                }

                section class="form-card card" {
                    div class="form-card-title" { (if editing { "Habit details" } else { "What do you want to track?" }) }
                    label class="field" {
                        span class="field-label" { "Name" }
                        input class="input" type="text" name="name" value=(values.name) placeholder=(name_placeholder) maxlength="120" autocomplete="off" autofocus required;
                    }
                    label class="field" {
                        span class="field-label" { "Question" }
                        input class="input" type="text" name="question" value=(values.question) placeholder=(question_placeholder) maxlength="240" autocomplete="off";
                        span class="field-help" { "Shown at the top of the habit screen. Optional." }
                    }
                    label class="field" {
                        span class="field-label" { "Notes" }
                        textarea class="input" name="description" rows="3" maxlength="4000" placeholder="Optional details, cues, or reasons for this habit" { (values.description) }
                    }
                }

                section class="form-card card" {
                    div class="form-card-title" { "Type and goal" }
                    div class="field" {
                        span class="field-label" { "Habit type" }
                        div class="segmented segmented-wide" role="radiogroup" aria-label="Habit type" {
                            label {
                                input type="radio" name="kind" value="yes_no" checked[values.kind == HabitType::YesNo];
                                span { (icon("check")) " Yes or no" }
                            }
                            label {
                                input type="radio" name="kind" value="numerical" checked[values.kind == HabitType::Numerical];
                                span { (icon("target")) " Measurable" }
                            }
                        }
                        p class="field-help" { "Yes or no habits are checked off once per schedule. Measurable habits record a number, such as pages or miles." }
                    }

                    div id="boolean-fields" class="conditional" hidden[values.kind == HabitType::Numerical] {
                        div class="field" {
                            span class="field-label" { "Frequency" }
                            div class="freq-list" {
                                label class="freq-option" {
                                    input type="radio" name="freq_mode" value="daily" checked[values.freq_mode == "daily"];
                                    span class="freq-main" { "Every day" }
                                }
                                label class="freq-option" {
                                    input type="radio" name="freq_mode" value="every_days" checked[values.freq_mode == "every_days"];
                                    span class="freq-main" { "Every" }
                                    input class="input inline-input" type="number" name="every_days" value=(values.every_days) min="2" max="365" inputmode="numeric" aria-label="Number of days";
                                    span class="freq-main" { "days" }
                                }
                                label class="freq-option" {
                                    input type="radio" name="freq_mode" value="per_week" checked[values.freq_mode == "per_week"];
                                    input class="input inline-input" type="number" name="per_week" value=(values.per_week) min="1" max="6" inputmode="numeric" aria-label="Times per week";
                                    span class="freq-main" { "times per week" }
                                }
                                label class="freq-option" {
                                    input type="radio" name="freq_mode" value="per_month" checked[values.freq_mode == "per_month"];
                                    input class="input inline-input" type="number" name="per_month" value=(values.per_month) min="1" max="29" inputmode="numeric" aria-label="Times per month";
                                    span class="freq-main" { "times per month" }
                                }
                                label class="freq-option" {
                                    input type="radio" name="freq_mode" value="custom" checked[values.freq_mode == "custom"];
                                    input class="input inline-input" type="number" name="custom_num" value=(values.custom_num) min="1" max="364" inputmode="numeric" aria-label="Times per custom period";
                                    span class="freq-main" { "times in" }
                                    input class="input inline-input" type="number" name="custom_den" value=(values.custom_den) min="2" max="365" inputmode="numeric" aria-label="Custom period in days";
                                    span class="freq-main" { "days" }
                                }
                            }
                            p class="field-help" { "Missing a non-daily habit lowers your score more gently. Automatic checkmarks fill the gaps between repetitions." }
                        }
                    }

                    div id="numerical-fields" class="conditional" hidden[values.kind == HabitType::YesNo] {
                        div class="field" {
                            span class="field-label" { "Frequency" }
                            div class="segmented segmented-wide" role="radiogroup" aria-label="Measurable habit frequency" {
                                label { input type="radio" name="num_freq_mode" value="daily" checked[values.num_freq_mode == "daily"]; span { "Every day" } }
                                label { input type="radio" name="num_freq_mode" value="weekly" checked[values.num_freq_mode == "weekly"]; span { "Every week" } }
                                label { input type="radio" name="num_freq_mode" value="monthly" checked[values.num_freq_mode == "monthly"]; span { "Every month" } }
                            }
                        }
                        div class="field-row" {
                            label class="field" {
                                span class="field-label" { "Target" }
                                input class="input" type="number" name="target_value" value=(values.target_value) min="0" step="any" inputmode="decimal" placeholder="e.g. 30" required;
                            }
                            label class="field" {
                                span class="field-label" { "Unit" }
                                input class="input" type="text" name="unit" value=(values.unit) placeholder="e.g. pages, miles, minutes" maxlength="40" autocomplete="off";
                            }
                        }
                        div class="field" {
                            span class="field-label" { "Goal" }
                            div class="segmented segmented-wide" role="radiogroup" aria-label="Target type" {
                                label { input type="radio" name="target_type" value="at_least" checked[values.target_type == TargetType::AtLeast]; span { "At least" } }
                                label { input type="radio" name="target_type" value="at_most" checked[values.target_type == TargetType::AtMost]; span { "At most" } }
                            }
                            p class="field-help" { "At least habits are met when you reach the target. At most habits are met when you stay at or below it." }
                        }
                    }
                }

                section class="form-card card" {
                    div class="form-card-title" { "Color" }
                    div class="color-grid" role="radiogroup" aria-label="Habit color" {
                        @for index in 0..20_i32 {
                            label class="swatch-label" title=(PALETTE_NAMES[index as usize]) {
                                input type="radio" name="color" value=(index) checked[values.color == index] aria-label=(PALETTE_NAMES[index as usize]);
                                span class={ "swatch p-" (index) } {}
                            }
                        }
                    }
                }

                section class="form-card card" {
                    div class="form-card-title" { "Reminder" }
                    div class="switch-row" {
                        div {
                            div class="switch-title" { "Remind me" }
                            div class="switch-desc" { "Set a time and the days this habit should appear as a reminder." }
                        }
                        label class="switch" {
                            input type="checkbox" name="reminder_on" value="1" checked[values.reminder_on] data-reminder-toggle;
                            span class="switch-track" {}
                        }
                    }
                    div id="reminder-details" class="reminder-details conditional" hidden[reminder_hidden] {
                        label class="field field-narrow" {
                            span class="field-label" { "Time" }
                            input class="input" type="time" name="reminder_time" value=(values.reminder_time);
                        }
                        div class="field" {
                            span class="field-label" { "Days" }
                            div class="reminder-days" {
                                @for (bit, label) in day_order {
                                    label class="day-chip" {
                                        input type="checkbox" name=(format!("rday_{bit}")) value="1" checked[values.reminder_days[bit]] data-day-bit=(bit);
                                        span { (label) }
                                    }
                                }
                            }
                            div class="day-presets" {
                                button type="button" class="btn btn-text btn-small" data-day-preset="all" { "Every day" }
                                button type="button" class="btn btn-text btn-small" data-day-preset="weekdays" { "Weekdays" }
                                button type="button" class="btn btn-text btn-small" data-day-preset="weekends" { "Weekends" }
                            }
                        }
                        p class="field-help" { "Reminders fire while the app is open in a browser or desktop window. Enable browser notifications in Settings to see them outside the app." }
                    }
                }

                @if editing {
                    section class="form-card card" {
                        div class="switch-row" {
                            div {
                                div class="switch-title" { "Archived" }
                                div class="switch-desc" { "Archived habits are hidden from the main list unless you show them." }
                            }
                            label class="switch" {
                                input type="checkbox" name="archived" value="1" checked[values.archived];
                                span class="switch-track" {}
                            }
                        }
                    }
                }

                div class="save-bar" {
                    a class="btn btn-secondary" href=(back_href) { "Cancel" }
                    button type="submit" class="btn btn-filled" { (if editing { "Save changes" } else { "Create habit" }) }
                }
            }
        }
    };
    page(
        title,
        settings,
        body,
        PageOptions {
            notice: None,
            dialog: false,
        },
    )
}

pub async fn new_page(State(state): State<AppState>) -> Html {
    let settings = state.settings();
    let values = HabitFormValues::new(&settings);
    render_edit(&values, &settings)
}

pub async fn edit_page(State(state): State<AppState>, Path(id): Path<i64>) -> Response {
    let settings = state.settings();
    let habit = state.store().get_habit(id).ok().flatten();
    match habit {
        Some(habit) => render_edit(&HabitFormValues::from_habit(&habit), &settings).into_response(),
        None => Redirect::to("/?notice=error&code=not_found").into_response(),
    }
}

pub async fn create(State(state): State<AppState>, Form(form): Form<HabitForm>) -> Response {
    let settings = state.settings();
    let values = HabitFormValues::from_form(&form, &settings, None);
    match values.to_draft() {
        Ok(draft) => {
            let result = state.store().insert_habit(draft);
            match result {
                Ok(_) => Redirect::to("/?notice=created").into_response(),
                Err(error) => {
                    tracing::error!(%error, "failed to create habit");
                    let mut values = values;
                    values.error = Some(format!("Could not create habit: {error}"));
                    (
                        StatusCode::INTERNAL_SERVER_ERROR,
                        render_edit(&values, &settings),
                    )
                        .into_response()
                }
            }
        }
        Err(message) => {
            let mut values = values;
            values.error = Some(message);
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                render_edit(&values, &settings),
            )
                .into_response()
        }
    }
}

pub async fn save(
    State(state): State<AppState>,
    Path(id): Path<i64>,
    Form(form): Form<HabitForm>,
) -> Response {
    let settings = state.settings();
    let existing = state.store().get_habit(id).ok().flatten();
    let Some(existing) = existing else {
        return Redirect::to("/?notice=error&code=not_found").into_response();
    };
    let values = HabitFormValues::from_form(&form, &settings, Some(&existing));
    match values.to_draft() {
        Ok(draft) => match state.store().update_habit(id, draft) {
            Ok(_) => Redirect::to(&format!("/habits/{id}")).into_response(),
            Err(error) => {
                tracing::error!(%error, habit_id = id, "failed to update habit");
                let mut values = values;
                values.error = Some(format!("Could not save habit: {error}"));
                (
                    StatusCode::INTERNAL_SERVER_ERROR,
                    render_edit(&values, &settings),
                )
                    .into_response()
            }
        },
        Err(message) => {
            let mut values = values;
            values.error = Some(message);
            (
                StatusCode::UNPROCESSABLE_ENTITY,
                render_edit(&values, &settings),
            )
                .into_response()
        }
    }
}

pub async fn toggle_archive(State(state): State<AppState>, Path(id): Path<i64>) -> Response {
    let mut store = state.store();
    let Some(habit) = store.get_habit(id).ok().flatten() else {
        return Redirect::to("/?notice=error&code=not_found").into_response();
    };
    let archived = !habit.archived;
    if let Err(error) = store.set_archived(id, archived) {
        tracing::error!(%error, habit_id = id, "failed to toggle archive");
        return Redirect::to("/?notice=error&code=invalid").into_response();
    }
    let notice = if archived { "archived" } else { "unarchived" };
    Redirect::to(&format!("/?notice={notice}")).into_response()
}

pub async fn delete(State(state): State<AppState>, Path(id): Path<i64>) -> Response {
    if let Err(error) = state.store().delete_habit(id) {
        tracing::error!(%error, habit_id = id, "failed to delete habit");
        return Redirect::to("/?notice=error&code=invalid").into_response();
    }
    Redirect::to("/?notice=deleted").into_response()
}
