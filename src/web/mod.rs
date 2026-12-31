pub mod assets;
pub mod detail;
pub mod edit;
pub mod icons;
pub mod list;
pub mod render;
pub mod settings_page;

use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, RwLock};

use axum::extract::{DefaultBodyLimit, Request, State};
use axum::http::StatusCode;
use axum::middleware::{self, Next};
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post};
use axum::Router;
use chrono::{Local, NaiveDate};

use crate::settings::{settings_path_for, Settings};
use crate::store::Store;

use self::render::{page, PageOptions};

#[derive(Clone)]
pub struct AppState {
    inner: Arc<AppStateInner>,
}

pub struct AppStateInner {
    pub store: Mutex<Store>,
    pub settings: RwLock<Settings>,
    pub settings_path: Option<PathBuf>,
    pub data_dir: PathBuf,
    pub db_path: PathBuf,
    pub today_override: Option<NaiveDate>,
}

impl AppState {
    pub fn open(
        db_path: PathBuf,
        data_dir: PathBuf,
        today_override: Option<NaiveDate>,
    ) -> Result<Self, String> {
        std::fs::create_dir_all(&data_dir)
            .map_err(|error| format!("Could not create data directory: {error}"))?;
        if let Some(parent) = db_path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)
                    .map_err(|error| format!("Could not create database directory: {error}"))?;
            }
        }
        let store =
            Store::open(&db_path).map_err(|error| format!("Could not open database: {error}"))?;
        let settings_path = settings_path_for(&db_path);
        let settings = settings_path
            .as_deref()
            .map(Settings::load)
            .unwrap_or_default()
            .sanitized();
        Ok(Self::from_parts(
            store,
            settings,
            settings_path,
            data_dir,
            db_path,
            today_override,
        ))
    }

    pub fn from_parts(
        store: Store,
        settings: Settings,
        settings_path: Option<PathBuf>,
        data_dir: PathBuf,
        db_path: PathBuf,
        today_override: Option<NaiveDate>,
    ) -> Self {
        Self {
            inner: Arc::new(AppStateInner {
                store: Mutex::new(store),
                settings: RwLock::new(settings.sanitized()),
                settings_path,
                data_dir,
                db_path,
                today_override,
            }),
        }
    }

    pub fn open_in_memory(settings: Settings, today_override: NaiveDate) -> Result<Self, String> {
        let store =
            Store::open_in_memory().map_err(|error| format!("Could not open database: {error}"))?;
        Ok(Self::from_parts(
            store,
            settings,
            None,
            PathBuf::from("."),
            PathBuf::from(":memory:"),
            Some(today_override),
        ))
    }

    pub fn today(&self) -> NaiveDate {
        self.inner
            .today_override
            .unwrap_or_else(|| Local::now().date_naive())
    }

    pub fn settings(&self) -> Settings {
        self.inner
            .settings
            .read()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub fn update_settings<F>(&self, update: F) -> Result<Settings, String>
    where
        F: FnOnce(&mut Settings),
    {
        let mut next = self.settings();
        update(&mut next);
        let next = next.sanitized();
        if let Some(path) = &self.inner.settings_path {
            next.save(path)
                .map_err(|error| format!("Could not save settings: {error}"))?;
        }
        *self
            .inner
            .settings
            .write()
            .unwrap_or_else(|poisoned| poisoned.into_inner()) = next.clone();
        Ok(next)
    }

    pub fn store(&self) -> MutexGuard<'_, Store> {
        self.inner
            .store
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    pub fn db_path(&self) -> &Path {
        &self.inner.db_path
    }

    pub fn data_dir(&self) -> &Path {
        &self.inner.data_dir
    }
}

pub fn app(state: AppState) -> Router {
    Router::new()
        .route("/", get(list::list_page))
        .route("/habits/new", get(edit::new_page).post(edit::create))
        .route("/habits/{id}", get(detail::detail_page))
        .route("/habits/{id}/edit", get(edit::edit_page).post(edit::save))
        .route("/habits/{id}/archive", post(edit::toggle_archive))
        .route("/habits/{id}/delete", post(edit::delete))
        .route(
            "/settings",
            get(settings_page::settings_page).post(settings_page::save_settings),
        )
        .route("/settings/sort", post(settings_page::save_sort))
        .route("/about", get(settings_page::about_page))
        .route("/api/toggle", post(list::api_toggle))
        .route("/api/entry", post(list::api_entry))
        .route("/api/reorder", post(list::api_reorder))
        .route("/api/reminders/due", get(list::api_reminders_due))
        .route("/api/theme/toggle", post(settings_page::toggle_theme))
        .route("/api/demo", post(settings_page::load_demo))
        .route("/api/clear", post(settings_page::clear_data))
        .route("/export/csv", get(settings_page::export_csv))
        .route("/export/db", get(settings_page::export_db))
        .route("/export/json", get(settings_page::export_json))
        .route("/import", post(settings_page::import_data))
        .route("/static/{*path}", get(assets::static_file))
        .route("/sw.js", get(assets::service_worker))
        .route("/favicon.ico", get(assets::favicon))
        .layer(DefaultBodyLimit::max(65 * 1024 * 1024))
        .layer(middleware::from_fn(same_origin_guard))
        .fallback(not_found)
        .with_state(state)
}

/// Blocks cross-site browser writes to the local server. Requests without an
/// Origin header (curl, tests, native form posts from older clients) pass.
async fn same_origin_guard(request: Request, next: Next) -> Response {
    let method = request.method();
    if matches!(method.as_str(), "POST" | "PUT" | "PATCH" | "DELETE") {
        if let Some(site) = request
            .headers()
            .get("sec-fetch-site")
            .and_then(|value| value.to_str().ok())
        {
            if site == "cross-site" {
                return (StatusCode::FORBIDDEN, "Cross-site request blocked").into_response();
            }
        }
        if let Some(origin) = request
            .headers()
            .get("origin")
            .and_then(|value| value.to_str().ok())
        {
            let host = request
                .headers()
                .get("host")
                .and_then(|value| value.to_str().ok())
                .unwrap_or("");
            let origin_host = origin.split("://").nth(1).unwrap_or("");
            if origin_host.is_empty() || origin_host != host {
                return (StatusCode::FORBIDDEN, "Cross-origin request blocked").into_response();
            }
        }
    }
    next.run(request).await
}

async fn not_found(State(state): State<AppState>) -> Response {
    let settings = state.settings();
    let body = maud::html! {
        header class="topbar" {
            div class="topbar-inner" {
                a class="icon-btn" href="/" aria-label="Back to habits" { (icons::icon("back")) }
                h1 { "Page not found" }
            }
        }
        main class="settings-page" {
            section class="card" {
                h2 class="card-title" { "This page does not exist" }
                p class="muted" { "The habit may have been deleted, or the address is wrong." }
                p { a class="btn btn-filled" href="/" { "Back to habits" } }
            }
        }
    };
    (
        StatusCode::NOT_FOUND,
        page(
            "Not found",
            &settings,
            body,
            PageOptions {
                notice: Some(render::Notice::error("That page was not found.")),
                dialog: false,
            },
        ),
    )
        .into_response()
}

/// Helper for rendering a notice from a query map.
pub fn notice_from(query: &std::collections::HashMap<String, String>) -> Option<render::Notice> {
    render::notice_from_query(query)
}
