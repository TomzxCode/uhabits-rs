use axum::http::{header, StatusCode};
use axum::response::{IntoResponse, Response};

const APP_CSS: &str = include_str!("../../static/app.css");
const APP_JS: &str = include_str!("../../static/app.js");
const ICON_SVG: &str = include_str!("../../static/icon.svg");
const MANIFEST: &str = include_str!("../../static/manifest.webmanifest");
const SERVICE_WORKER: &str = include_str!("../../static/sw.js");
const ICON_192: &[u8] = include_bytes!("../../static/icon-192.png");
const ICON_512: &[u8] = include_bytes!("../../static/icon-512.png");

fn text(body: &'static str, content_type: &'static str) -> Response {
    ([(header::CONTENT_TYPE, content_type)], body).into_response()
}

fn bytes(body: &'static [u8], content_type: &'static str) -> Response {
    ([(header::CONTENT_TYPE, content_type)], body).into_response()
}

/// Serves the embedded web assets. Unknown paths return 404.
pub async fn static_file(path: axum::extract::Path<String>) -> Response {
    match path.as_str() {
        "app.css" => text(APP_CSS, "text/css; charset=utf-8"),
        "app.js" => text(APP_JS, "text/javascript; charset=utf-8"),
        "icon.svg" => text(ICON_SVG, "image/svg+xml"),
        "manifest.webmanifest" => text(MANIFEST, "application/manifest+json"),
        "sw.js" => text(SERVICE_WORKER, "text/javascript; charset=utf-8"),
        "icon-192.png" => bytes(ICON_192, "image/png"),
        "icon-512.png" => bytes(ICON_512, "image/png"),
        _ => (StatusCode::NOT_FOUND, "Not found").into_response(),
    }
}

pub async fn service_worker() -> Response {
    text(SERVICE_WORKER, "text/javascript; charset=utf-8")
}

pub async fn favicon() -> Response {
    text(ICON_SVG, "image/svg+xml")
}
