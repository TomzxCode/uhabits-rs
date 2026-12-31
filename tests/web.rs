use axum::body::Body;
use axum::http::{header, HeaderMap, Method, Request, StatusCode};
use axum::Router;
use chrono::{Datelike, NaiveDate};
use http_body_util::BodyExt;
use tower::ServiceExt;
use uhabits_rs::domain::{HabitType, TargetType, NO, SKIP, YES_MANUAL};
use uhabits_rs::settings::{Settings, SortOrder, Theme};
use uhabits_rs::store::{ImportSummary, Store};
use uhabits_rs::web::{app, AppState};

const TODAY: &str = "2026-12-31";

fn today() -> NaiveDate {
    NaiveDate::from_ymd_opt(2026, 12, 31).unwrap()
}

fn test_app(seed_demo: bool) -> (AppState, Router) {
    let state = AppState::open_in_memory(Settings::default(), today()).unwrap();
    if seed_demo {
        state.store().seed_demo(today()).unwrap();
    }
    let router = app(state.clone());
    (state, router)
}

async fn send_raw(
    app: &Router,
    method: Method,
    uri: &str,
    body: Vec<u8>,
    content_type: Option<&str>,
    extra_headers: &[(&str, &str)],
) -> (StatusCode, HeaderMap, Vec<u8>) {
    let mut builder = Request::builder()
        .method(method)
        .uri(uri)
        .header(header::HOST, "127.0.0.1:3000");
    if let Some(content_type) = content_type {
        builder = builder.header(header::CONTENT_TYPE, content_type);
    }
    for (name, value) in extra_headers {
        builder = builder.header(*name, *value);
    }
    let request = builder.body(Body::from(body)).unwrap();
    let response = app.clone().oneshot(request).await.unwrap();
    let status = response.status();
    let headers = response.headers().clone();
    let bytes = response
        .into_body()
        .collect()
        .await
        .unwrap()
        .to_bytes()
        .to_vec();
    (status, headers, bytes)
}

async fn send(
    app: &Router,
    method: Method,
    uri: &str,
    body: Option<String>,
    content_type: Option<&str>,
    extra_headers: &[(&str, &str)],
) -> (StatusCode, HeaderMap, Vec<u8>) {
    send_raw(
        app,
        method,
        uri,
        body.unwrap_or_default().into_bytes(),
        content_type,
        extra_headers,
    )
    .await
}

fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(bytes).to_string()
}

async fn get(app: &Router, uri: &str) -> (StatusCode, String) {
    let (status, _headers, bytes) = send(app, Method::GET, uri, None, None, &[]).await;
    (status, text(&bytes))
}

async fn post_form(app: &Router, uri: &str, fields: &[(&str, &str)]) -> (StatusCode, String) {
    let body = form_urlencoded::Serializer::new(String::new())
        .extend_pairs(fields)
        .finish();
    let (status, headers, _bytes) = send(
        app,
        Method::POST,
        uri,
        Some(body),
        Some("application/x-www-form-urlencoded"),
        &[],
    )
    .await;
    let location = headers
        .get(header::LOCATION)
        .and_then(|value| value.to_str().ok())
        .unwrap_or("")
        .to_string();
    (status, location)
}

async fn post_json(
    app: &Router,
    uri: &str,
    body: serde_json::Value,
) -> (StatusCode, serde_json::Value) {
    let (status, _headers, bytes) = send(
        app,
        Method::POST,
        uri,
        Some(body.to_string()),
        Some("application/json"),
        &[],
    )
    .await;
    let json = serde_json::from_slice(&bytes).unwrap_or(serde_json::Value::Null);
    (status, json)
}

fn habit_id_by_name(state: &AppState, name: &str) -> i64 {
    state
        .store()
        .load_habits()
        .unwrap()
        .into_iter()
        .find(|habit| habit.name == name)
        .unwrap_or_else(|| panic!("habit {name} not found"))
        .id
}

#[tokio::test]
async fn empty_database_shows_onboarding_and_empty_habit_has_no_rows() {
    let (_state, app) = test_app(false);
    let (status, body) = get(&app, "/").await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("Build habits that last"));
    assert!(body.contains("Load example habits"));
    assert!(!body.contains("class=\"habit-row"));

    let (status, _) = post_form(&app, "/api/demo", &[]).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let (_status, body) = get(&app, "/").await;
    assert_eq!(body.matches("class=\"habit-row").count(), 11);
    assert!(body.contains("Wake up early"));
    assert!(body.contains("Run"));
    assert!(body.contains("Call a friend"));
}

#[tokio::test]
async fn toggle_and_entry_api_manage_checkmarks() {
    let (state, app) = test_app(true);
    let wake_id = habit_id_by_name(&state, "Wake up early");
    let run_id = habit_id_by_name(&state, "Run");

    // Demo data marks Wake up early done today. With skip disabled the next value is NO.
    let (status, json) = post_json(
        &app,
        "/api/toggle",
        serde_json::json!({ "habit_id": wake_id, "date": TODAY }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let row = json["row"].as_str().unwrap();
    assert!(row.contains("data-habit-id=\""));
    assert!(row.contains("data-value=\"0\""));
    assert_eq!(json["reload"], false);
    let entries = state.store().load_original_entries(wake_id).unwrap();
    assert_eq!(entries.get(today()).value, NO);

    // Toggle again: NO -> YES_MANUAL.
    let (_status, _json) = post_json(
        &app,
        "/api/toggle",
        serde_json::json!({ "habit_id": wake_id, "date": TODAY }),
    )
    .await;
    let entries = state.store().load_original_entries(wake_id).unwrap();
    assert_eq!(entries.get(today()).value, YES_MANUAL);

    // Exact entry with a note and a skip value.
    let (status, json) = post_json(
        &app,
        "/api/entry",
        serde_json::json!({
            "habit_id": wake_id,
            "date": TODAY,
            "value": SKIP,
            "notes": "Rest day",
            "context": "list"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert!(json["row"]
        .as_str()
        .unwrap()
        .contains("data-notes=\"Rest day\""));
    let entries = state.store().load_original_entries(wake_id).unwrap();
    assert_eq!(entries.get(today()).value, SKIP);
    assert_eq!(entries.get(today()).notes, "Rest day");

    // Numerical entry: 2.5 miles becomes 2500 thousandths.
    let (status, _json) = post_json(
        &app,
        "/api/entry",
        serde_json::json!({
            "habit_id": run_id,
            "date": TODAY,
            "number": 2.5,
            "notes": "Long run",
            "context": "detail"
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let entries = state.store().load_original_entries(run_id).unwrap();
    assert_eq!(entries.get(today()).value, 2500);
    assert_eq!(entries.get(today()).notes, "Long run");

    // Blank numeric value clears the day to UNKNOWN.
    let (status, _json) = post_json(
        &app,
        "/api/entry",
        serde_json::json!({
            "habit_id": run_id,
            "date": TODAY,
            "number": null,
            "notes": ""
        }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    let entries = state.store().load_original_entries(run_id).unwrap();
    assert_eq!(entries.get(today()).value, -1);

    // Missing habit is a JSON 404.
    let (status, json) = post_json(
        &app,
        "/api/toggle",
        serde_json::json!({ "habit_id": 99999, "date": TODAY }),
    )
    .await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(json["error"].is_string());
}

#[tokio::test]
async fn habit_lifecycle_through_forms() {
    let (state, app) = test_app(false);

    let (status, location) = post_form(
        &app,
        "/habits/new",
        &[
            ("name", "Read daily"),
            ("question", "Did you read today?"),
            ("description", "At least one chapter."),
            ("kind", "yes_no"),
            ("color", "8"),
            ("freq_mode", "per_week"),
            ("per_week", "3"),
            ("reminder_on", "1"),
            ("reminder_time", "20:30"),
            ("rday_2", "1"),
            ("rday_4", "1"),
            ("rday_6", "1"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(location, "/?notice=created");

    let habits = state.store().load_habits().unwrap();
    assert_eq!(habits.len(), 1);
    let habit = &habits[0];
    assert_eq!(habit.name, "Read daily");
    assert_eq!(habit.frequency.numerator, 3);
    assert_eq!(habit.frequency.denominator, 7);
    assert_eq!(habit.color, 8);
    let reminder = habit.reminder.unwrap();
    assert_eq!((reminder.hour, reminder.minute), (20, 30));
    assert_eq!(reminder.days, (1 << 2) | (1 << 4) | (1 << 6));
    let id = habit.id;

    let (status, body) = get(&app, &format!("/habits/{id}")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("Read daily"));
    assert!(body.contains("3 times per week"));
    assert!(body.contains("Mon, Wed, Fri at 8:30 PM"));

    let (status, location) = post_form(
        &app,
        &format!("/habits/{id}/edit"),
        &[
            ("name", "Read books"),
            ("question", "How many pages did you read?"),
            ("kind", "numerical"),
            ("color", "2"),
            ("num_freq_mode", "weekly"),
            ("target_value", "50"),
            ("target_type", "at_least"),
            ("unit", "pages"),
            ("uuid", &habit.uuid),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(location, format!("/habits/{id}"));
    let updated = state.store().get_habit(id).unwrap().unwrap();
    assert_eq!(updated.name, "Read books");
    assert_eq!(updated.habit_type, HabitType::Numerical);
    assert_eq!(updated.frequency.numerator, 1);
    assert_eq!(updated.frequency.denominator, 7);
    assert_eq!(updated.target_value, 50.0);
    assert_eq!(updated.target_type, TargetType::AtLeast);
    assert!(updated.reminder.is_none());

    // Invalid form keeps the form with an error and does not change the habit.
    let (status, _location) = post_form(
        &app,
        &format!("/habits/{id}/edit"),
        &[("name", " "), ("kind", "yes_no")],
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    let (status, body) = get(&app, &format!("/habits/{id}/edit")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("Read books"));
    let (status, body) = get(&app, &format!("/habits/{id}")).await;
    assert_eq!(status, StatusCode::OK);
    assert!(body.contains("Target"));
    assert!(body.contains("at least 50 pages") || body.contains("At least 50 pages"));
    assert!(body.contains("Below target"));

    // Archive hides the habit from the list, unarchive brings it back.
    let (status, location) = post_form(&app, &format!("/habits/{id}/archive"), &[]).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(location, "/?notice=archived");
    let (_status, body) = get(&app, "/").await;
    assert!(!body.contains("class=\"habit-row"));
    assert!(body.contains("No habits to show"));

    let (status, location) = post_form(&app, &format!("/habits/{id}/archive"), &[]).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(location, "/?notice=unarchived");
    let (_status, body) = get(&app, "/").await;
    assert!(body.contains("Read books"));

    let (status, location) = post_form(&app, &format!("/habits/{id}/delete"), &[]).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(location, "/?notice=deleted");
    assert!(state.store().get_habit(id).unwrap().is_none());
    let (_status, body) = get(&app, "/").await;
    assert!(body.contains("Build habits that last"));
}

#[tokio::test]
async fn invalid_numerical_habit_is_rejected() {
    let (_state, app) = test_app(false);
    let (status, location) = post_form(
        &app,
        "/habits/new",
        &[
            ("name", "Run"),
            ("kind", "numerical"),
            ("target_value", "0"),
            ("unit", "miles"),
            ("color", "11"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
    assert_eq!(location, "");

    let (_status, body) = get(&app, "/").await;
    assert!(body.contains("Build habits that last"));
}

#[tokio::test]
async fn sort_filters_and_settings_persist() {
    let (state, app) = test_app(true);

    let (status, location) = post_form(
        &app,
        "/settings/sort",
        &[
            ("sort_key", "name"),
            ("direction", "desc"),
            ("show_archived", "1"),
            ("hide_completed", "1"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(location, "/");
    let settings = state.settings();
    assert_eq!(settings.sort_order, SortOrder::NameDesc);
    assert!(settings.show_archived);
    assert!(!settings.show_completed);

    let (status, location) = post_form(
        &app,
        "/settings",
        &[
            ("theme", "dark"),
            ("first_weekday", "1"),
            ("default_color", "15"),
            ("score_range", "month"),
            ("history_range", "quarter"),
            ("skip_enabled", "1"),
            ("unknown_enabled", "1"),
            ("show_archived", "1"),
            ("hide_completed", "1"),
            ("disable_animations", "1"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(location, "/settings?notice=saved");
    let settings = state.settings();
    assert_eq!(settings.theme, Theme::Dark);
    assert_eq!(settings.first_weekday, 1);
    assert_eq!(settings.default_color, 15);
    assert_eq!(settings.score_range, "month");
    assert_eq!(settings.history_range, "quarter");
    assert!(settings.skip_enabled);
    assert!(settings.unknown_enabled);
    assert!(settings.show_archived);
    assert!(!settings.show_completed);
    assert!(settings.disable_animations);

    let (_status, body) = get(&app, "/").await;
    assert!(body.contains("data-theme=\"dark\""));
    assert!(body.contains("data-notifications=\"false\""));
    assert!(body.contains("data-animations=\"off\""));
    // Hide completed is enabled, so completed demo habits are hidden.
    assert!(!body.contains("class=\"habit-row p-11\""));

    // With skip days enabled, toggling a done cell stores SKIP.
    let wake_id = habit_id_by_name(&state, "Wake up early");
    let (status, json) = post_json(
        &app,
        "/api/toggle",
        serde_json::json!({ "habit_id": wake_id, "date": TODAY }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    // The habit is hidden by the completed filter, so the API asks the page to reload.
    assert_eq!(json["reload"], true);
    assert_eq!(
        state
            .store()
            .load_original_entries(wake_id)
            .unwrap()
            .get(today())
            .value,
        SKIP
    );
}

#[tokio::test]
async fn theme_toggle_endpoint_saves_choice() {
    let (state, app) = test_app(false);
    let (status, json) = post_json(
        &app,
        "/api/theme/toggle",
        serde_json::json!({ "dark": true }),
    )
    .await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(json["theme"], "dark");
    assert_eq!(state.settings().theme, Theme::Dark);
    let (_status, body) = get(&app, "/").await;
    assert!(body.contains("data-theme=\"dark\""));

    let (_status, json) = post_json(
        &app,
        "/api/theme/toggle",
        serde_json::json!({ "dark": false }),
    )
    .await;
    assert_eq!(json["theme"], "light");
    assert_eq!(state.settings().theme, Theme::Light);
}

#[tokio::test]
async fn exports_round_trip_through_import_upload() {
    let (state, app) = test_app(true);

    let (status, headers, csv_zip) = send(&app, Method::GET, "/export/csv", None, None, &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers.get(header::CONTENT_TYPE).unwrap(),
        "application/zip"
    );
    assert!(csv_zip.starts_with(b"PK"));

    let (status, headers, db_bytes) = send(&app, Method::GET, "/export/db", None, None, &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert!(headers
        .get(header::CONTENT_DISPOSITION)
        .unwrap()
        .to_str()
        .unwrap()
        .contains("loop-habits-backup-"));
    assert!(db_bytes.starts_with(b"SQLite format 3\0"));

    let (status, _headers, json_bytes) =
        send(&app, Method::GET, "/export/json", None, None, &[]).await;
    assert_eq!(status, StatusCode::OK);
    let backup: serde_json::Value = serde_json::from_slice(&json_bytes).unwrap();
    assert_eq!(backup["version"], 1);
    assert_eq!(backup["habits"].as_array().unwrap().len(), 11);

    // Clear, then import the JSON backup through the multipart endpoint.
    let (status, location) = post_form(&app, "/api/clear", &[]).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(location, "/?notice=erased");
    assert_eq!(state.store().load_habits().unwrap().len(), 0);

    let boundary = "----uhabits-test-boundary";
    let mut body = Vec::new();
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        b"Content-Disposition: form-data; name=\"file\"; filename=\"backup.json\"\r\n",
    );
    body.extend_from_slice(b"Content-Type: application/json\r\n\r\n");
    body.extend_from_slice(&json_bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let content_type = format!("multipart/form-data; boundary={boundary}");
    let (status, headers, _bytes) = send(
        &app,
        Method::POST,
        "/import",
        Some(String::from_utf8(body).unwrap()),
        Some(&content_type),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let location = headers
        .get(header::LOCATION)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(
        location.starts_with("/settings?notice=imported&n=11&updated=0&entries="),
        "{location}"
    );
    assert_eq!(state.store().load_habits().unwrap().len(), 11);

    // Import the SQLite backup too; it updates the existing habits by UUID.
    let mut body = Vec::new();
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        b"Content-Disposition: form-data; name=\"file\"; filename=\"backup.db\"\r\n",
    );
    body.extend_from_slice(b"Content-Type: application/vnd.sqlite3\r\n\r\n");
    body.extend_from_slice(&db_bytes);
    body.extend_from_slice(format!("\r\n--{boundary}--\r\n").as_bytes());
    let (status, headers, _bytes) = send_raw(
        &app,
        Method::POST,
        "/import",
        body,
        Some(&content_type),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    let location = headers
        .get(header::LOCATION)
        .unwrap()
        .to_str()
        .unwrap()
        .to_string();
    assert!(
        location.starts_with("/settings?notice=imported&n=0&updated=11"),
        "{location}"
    );
    assert_eq!(state.store().load_habits().unwrap().len(), 11);
}

#[tokio::test]
async fn malformed_import_is_rejected() {
    let (state, app) = test_app(true);
    let boundary = "----uhabits-test-boundary";
    let mut body = Vec::new();
    body.extend_from_slice(format!("--{boundary}\r\n").as_bytes());
    body.extend_from_slice(
        b"Content-Disposition: form-data; name=\"file\"; filename=\"notes.txt\"\r\n",
    );
    body.extend_from_slice(b"Content-Type: text/plain\r\n\r\nhello\r\n");
    body.extend_from_slice(format!("--{boundary}--\r\n").as_bytes());
    let content_type = format!("multipart/form-data; boundary={boundary}");
    let (status, headers, _bytes) = send(
        &app,
        Method::POST,
        "/import",
        Some(String::from_utf8(body).unwrap()),
        Some(&content_type),
        &[],
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(
        headers.get(header::LOCATION).unwrap(),
        "/settings?notice=error&code=import_failed"
    );
    assert_eq!(state.store().load_habits().unwrap().len(), 11);
}

#[tokio::test]
async fn cross_origin_posts_are_blocked() {
    let (state, app) = test_app(true);
    let (_status, headers, _bytes) = send(
        &app,
        Method::POST,
        "/api/clear",
        None,
        None,
        &[
            ("origin", "https://evil.example"),
            ("host", "127.0.0.1:3000"),
        ],
    )
    .await;
    assert_eq!(_status, StatusCode::FORBIDDEN);
    assert!(headers.get(header::LOCATION).is_none());
    assert_eq!(state.store().load_habits().unwrap().len(), 11);

    // Same-origin form posts pass.
    let (status, headers, _bytes) = send(
        &app,
        Method::POST,
        "/api/clear",
        None,
        None,
        &[
            ("origin", "http://127.0.0.1:3000"),
            ("host", "127.0.0.1:3000"),
        ],
    )
    .await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(headers.get(header::LOCATION).unwrap(), "/?notice=erased");
    assert_eq!(state.store().load_habits().unwrap().len(), 0);
}

#[tokio::test]
async fn detail_unknown_habit_redirects_and_unknown_path_is_404() {
    let (_state, app) = test_app(false);
    let (status, headers, _bytes) =
        send(&app, Method::GET, "/habits/424242", None, None, &[]).await;
    assert_eq!(status, StatusCode::SEE_OTHER);
    assert_eq!(
        headers.get(header::LOCATION).unwrap(),
        "/?notice=error&code=not_found"
    );
    let (status, body) = get(&app, "/definitely-not-a-page").await;
    assert_eq!(status, StatusCode::NOT_FOUND);
    assert!(body.contains("This page does not exist"));
}

#[tokio::test]
async fn static_assets_and_manifest_are_served() {
    let (_state, app) = test_app(false);
    for (path, content_type) in [
        ("/static/app.css", "text/css; charset=utf-8"),
        ("/static/app.js", "text/javascript; charset=utf-8"),
        ("/static/icon.svg", "image/svg+xml"),
        ("/static/manifest.webmanifest", "application/manifest+json"),
        ("/sw.js", "text/javascript; charset=utf-8"),
        ("/static/icon-192.png", "image/png"),
    ] {
        let (status, headers, bytes) = send(&app, Method::GET, path, None, None, &[]).await;
        assert_eq!(status, StatusCode::OK, "{path}");
        assert_eq!(
            headers.get(header::CONTENT_TYPE).unwrap(),
            content_type,
            "{path}"
        );
        assert!(!bytes.is_empty(), "{path}");
    }
    let (status, _headers, _bytes) =
        send(&app, Method::GET, "/static/missing.txt", None, None, &[]).await;
    assert_eq!(status, StatusCode::NOT_FOUND);
}

#[tokio::test]
async fn csv_archive_can_be_read_and_contains_expected_files() {
    let (_state, app) = test_app(true);
    let (_status, _headers, bytes) = send(&app, Method::GET, "/export/csv", None, None, &[]).await;
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let names: Vec<String> = (0..archive.len())
        .map(|index| archive.by_index(index).unwrap().name().to_string())
        .collect();
    assert!(names.contains(&"Habits.csv".to_string()));
    assert!(names.contains(&"Checkmarks.csv".to_string()));
    assert!(names.contains(&"Scores.csv".to_string()));
    assert!(names.contains(&"001 Wake up early/Checkmarks.csv".to_string()));
    assert!(names.contains(&"001 Wake up early/Scores.csv".to_string()));
    assert_eq!(names.len(), 3 + 2 * 11);
}

#[tokio::test]
async fn single_habit_csv_export_keeps_all_habits_in_index_but_one_folder() {
    let (state, app) = test_app(true);
    let run_id = habit_id_by_name(&state, "Run");
    let (_status, _headers, bytes) = send(
        &app,
        Method::GET,
        &format!("/export/csv?habit={run_id}"),
        None,
        None,
        &[],
    )
    .await;
    let archive = zip::ZipArchive::new(std::io::Cursor::new(bytes)).unwrap();
    let names: Vec<String> = archive.file_names().map(str::to_string).collect();
    assert_eq!(names.len(), 5);
    assert!(
        names.iter().any(|name| name.starts_with("001 Run/")),
        "{names:?}"
    );
}

#[tokio::test]
async fn reminders_endpoint_is_empty_until_enabled() {
    let (state, app) = test_app(true);
    let (status, headers, bytes) =
        send(&app, Method::GET, "/api/reminders/due", None, None, &[]).await;
    assert_eq!(status, StatusCode::OK);
    assert!(headers
        .get(header::CONTENT_TYPE)
        .unwrap()
        .to_str()
        .unwrap()
        .starts_with("application/json"));
    let due: Vec<serde_json::Value> = serde_json::from_slice(&bytes).unwrap();
    assert!(due.is_empty());

    // Enabling reminders without a matching reminder time still returns a JSON array.
    state
        .update_settings(|settings| settings.notifications_enabled = true)
        .unwrap();
    let (status, _headers, bytes) =
        send(&app, Method::GET, "/api/reminders/due", None, None, &[]).await;
    assert_eq!(status, StatusCode::OK);
    let due: Vec<serde_json::Value> = serde_json::from_slice(&bytes).unwrap();
    assert!(due.len() <= 2);
}

#[tokio::test]
async fn loop_import_upserts_by_uuid_and_import_summary_helpers_exist() {
    let _summary = ImportSummary::default();
    let (state, _app) = test_app(false);
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("habits.db");
    let mut other = Store::open(&path).unwrap();
    let mut habit = uhabits_rs::domain::HabitDraft {
        name: "Stretch".to_string(),
        question: String::new(),
        description: String::new(),
        frequency: uhabits_rs::domain::Frequency::daily(),
        color: 4,
        archived: false,
        habit_type: HabitType::YesNo,
        target_type: TargetType::AtLeast,
        target_value: 0.0,
        unit: String::new(),
        reminder: None,
        uuid: "fixed-uuid".to_string(),
    };
    let created = other.insert_habit(habit.clone()).unwrap();
    other
        .set_entry(created.id, today(), YES_MANUAL, "first")
        .unwrap();
    habit.name = "Stretch daily".to_string();
    let summary = state.store().import_loop_db(&path).unwrap();
    assert_eq!(summary.imported, 1);
    assert_eq!(summary.entries, 1);
    let habits = state.store().load_habits().unwrap();
    assert_eq!(habits.len(), 1);
    assert_eq!(habits[0].uuid, "fixed-uuid");
    assert_eq!(habits[0].name, "Stretch");
    let entries = state.store().load_original_entries(habits[0].id).unwrap();
    assert_eq!(entries.get(today()).notes, "first");

    // A second import updates the same habit by UUID.
    let summary = state.store().import_loop_db(&path).unwrap();
    assert_eq!(summary.imported, 0);
    assert_eq!(summary.updated, 1);
    assert_eq!(state.store().load_habits().unwrap().len(), 1);
}

#[tokio::test]
async fn reminders_fire_in_window_for_incomplete_habits_only() {
    use uhabits_rs::domain::{HabitDraft, Reminder};
    use uhabits_rs::web::list::reminders_due_at;

    let state = AppState::open_in_memory(Settings::default(), today()).unwrap();
    let weekday_bit = 1u8 << uhabits_rs::domain::weekday_bit_index(today().weekday());
    let mut draft = HabitDraft {
        name: "Stretch".to_string(),
        question: "Did you stretch?".to_string(),
        description: String::new(),
        frequency: uhabits_rs::domain::Frequency::daily(),
        color: 4,
        archived: false,
        habit_type: HabitType::YesNo,
        target_type: TargetType::AtLeast,
        target_value: 0.0,
        unit: String::new(),
        reminder: Some(Reminder {
            hour: 8,
            minute: 0,
            days: weekday_bit,
        }),
        uuid: String::new(),
    };
    let habit = state.store().insert_habit(draft.clone()).unwrap();
    // A reminder on other weekdays only must not fire today.
    draft.name = "Weekend only".to_string();
    draft.reminder = Some(Reminder {
        hour: 8,
        minute: 0,
        days: 0x7f & !weekday_bit,
    });
    let other = state.store().insert_habit(draft).unwrap();

    let mut settings = state.settings();
    assert!(reminders_due_at(&state.store(), &settings, today(), 8 * 60).is_empty());

    settings.notifications_enabled = true;
    assert!(reminders_due_at(&state.store(), &settings, today(), 7 * 60 + 59).is_empty());
    let due = reminders_due_at(&state.store(), &settings, today(), 8 * 60);
    assert_eq!(due.len(), 1);
    assert_eq!(due[0].id, habit.id);
    assert_eq!(due[0].name, "Stretch");
    assert!(due.iter().all(|item| item.id != other.id));
    assert_eq!(due[0].url, format!("/habits/{}", habit.id));
    assert_eq!(due[0].key, format!("{}-2026-12-31-8-0", habit.id));
    assert_eq!(
        reminders_due_at(&state.store(), &settings, today(), 8 * 60 + 1).len(),
        1
    );
    assert!(reminders_due_at(&state.store(), &settings, today(), 8 * 60 + 2).is_empty());

    // Completing the habit removes it from the due list for the rest of the day.
    state
        .store()
        .set_entry(habit.id, today(), YES_MANUAL, "")
        .unwrap();
    assert!(reminders_due_at(&state.store(), &settings, today(), 8 * 60).is_empty());

    // Archiving also suppresses reminders.
    state.store().set_archived(habit.id, true).unwrap();
    state.store().delete_entry(habit.id, today()).unwrap();
    assert!(reminders_due_at(&state.store(), &settings, today(), 8 * 60).is_empty());
}

#[test]
fn demo_seed_has_expected_order_and_no_duplicates() {
    let state = AppState::open_in_memory(Settings::default(), today()).unwrap();
    assert_eq!(state.store().seed_demo(today()).unwrap(), 11);
    // Seeding a second time is a no-op.
    assert_eq!(state.store().seed_demo(today()).unwrap(), 0);
    let habits = state.store().load_habits().unwrap();
    let names: Vec<&str> = habits.iter().map(|habit| habit.name.as_str()).collect();
    assert_eq!(
        names,
        vec![
            "Wake up early",
            "Cook healthy dinner",
            "Write journal",
            "Track time",
            "Meditate",
            "Run",
            "Read books",
            "Learn French",
            "Play chess",
            "Practice guitar",
            "Call a friend",
        ]
    );
    assert_eq!(
        habits.iter().filter(|habit| habit.is_numerical()).count(),
        2
    );
    assert!(habits.iter().all(|habit| !habit.uuid.is_empty()));
    let run = habits.iter().find(|habit| habit.name == "Run").unwrap();
    let entries = state.store().load_original_entries(run.id).unwrap();
    assert_eq!(entries.len(), 151);
    assert_eq!(entries.get(today()).value, 900);
    let meditate = habits
        .iter()
        .find(|habit| habit.name == "Meditate")
        .unwrap();
    assert_eq!(
        state
            .store()
            .load_original_entries(meditate.id)
            .unwrap()
            .get(today())
            .value,
        YES_MANUAL
    );
    let score_before = {
        let original = state.store().load_original_entries(meditate.id).unwrap();
        uhabits_rs::domain::analyze(meditate, original, today())
    };
    assert!(uhabits_rs::domain::score_at(&score_before.scores, today()) > 0.7);
}
