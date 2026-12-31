use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::Stdio;

use tokio::process::{Child, Command};

/// How the desktop window was opened.
pub enum Launch {
    /// A Chromium-based app window. The server stays up until it closes.
    AppWindow(Child),
    /// The default browser was asked to open the URL.
    Browser,
}

fn executable_exists(path: &Path) -> bool {
    path.is_file()
}

fn find_in_path(name: &str) -> Option<PathBuf> {
    let paths = std::env::var_os("PATH")?;
    let extensions = if cfg!(windows) {
        vec![".exe", ".cmd", ".bat", ""]
    } else {
        vec![""]
    };
    for directory in std::env::split_paths(&paths) {
        for extension in &extensions {
            let mut file_name = OsString::from(name);
            file_name.push(extension);
            let candidate = directory.join(&file_name);
            if executable_exists(&candidate) {
                return Some(candidate);
            }
        }
    }
    None
}

fn playwright_browsers() -> Vec<PathBuf> {
    let mut found = Vec::new();
    let Some(home) = dirs::home_dir() else {
        return found;
    };
    let cache = home.join(".cache").join("ms-playwright");
    let Ok(entries) = std::fs::read_dir(cache) else {
        return found;
    };
    let mut directories: Vec<PathBuf> = entries
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .map(|name| name.starts_with("chromium-"))
                .unwrap_or(false)
        })
        .collect();
    directories.sort();
    directories.reverse();
    for directory in directories {
        for relative in [
            "chrome-linux64/chrome",
            "chrome-linux/chrome",
            "chrome-mac/Chromium.app/Contents/MacOS/Chromium",
            "chrome-win/chrome.exe",
        ] {
            let candidate = directory.join(relative);
            if executable_exists(&candidate) {
                found.push(candidate);
            }
        }
    }
    found
}

/// Finds a Chromium-based browser suitable for an app window.
pub fn find_app_browser() -> Option<PathBuf> {
    if let Some(explicit) = std::env::var_os("UHABITS_BROWSER") {
        let path = PathBuf::from(explicit);
        if executable_exists(&path) {
            return Some(path);
        }
        if let Some(found) = find_in_path(&path.to_string_lossy()) {
            return Some(found);
        }
    }
    for name in [
        "chromium",
        "chromium-browser",
        "google-chrome",
        "google-chrome-stable",
        "brave-browser",
        "microsoft-edge",
        "microsoft-edge-stable",
        "vivaldi-stable",
    ] {
        if let Some(path) = find_in_path(name) {
            return Some(path);
        }
    }
    let absolute_candidates = [
        "/usr/bin/chromium",
        "/usr/bin/chromium-browser",
        "/usr/bin/google-chrome",
        "/usr/bin/google-chrome-stable",
        "/snap/bin/chromium",
        "/Applications/Chromium.app/Contents/MacOS/Chromium",
        "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
    ];
    for candidate in absolute_candidates {
        let path = PathBuf::from(candidate);
        if executable_exists(&path) {
            return Some(path);
        }
    }
    playwright_browsers().into_iter().next()
}

/// Opens the app in a dedicated Chromium window, or falls back to the system
/// browser when no Chromium-based browser is installed.
pub fn launch(url: &str, data_dir: &Path) -> std::io::Result<Launch> {
    if let Some(browser) = find_app_browser() {
        let profile = data_dir.join("browser-profile");
        std::fs::create_dir_all(&profile)?;
        let mut command = Command::new(&browser);
        command
            .arg(format!("--app={url}"))
            .arg(format!("--user-data-dir={}", profile.display()))
            .arg("--window-size=1180,900")
            .arg("--no-first-run")
            .arg("--no-default-browser-check")
            .arg("--disable-features=Translate")
            .arg("--class=uhabits-rs")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if std::env::var_os("UHABITS_BROWSER_HEADLESS").is_some() {
            command.arg("--headless=new");
        }
        if std::env::var_os("UHABITS_BROWSER_NO_SANDBOX").is_some() {
            command.arg("--no-sandbox");
        }
        match command.spawn() {
            Ok(child) => return Ok(Launch::AppWindow(child)),
            Err(error) => {
                tracing::warn!(%error, browser = %browser.display(), "could not start app window; falling back to browser");
            }
        }
    }
    open_default_browser(url);
    Ok(Launch::Browser)
}

pub fn open_default_browser(url: &str) {
    let candidates: &[(&str, &[&str])] = if cfg!(target_os = "macos") {
        &[("open", &[url])]
    } else if cfg!(target_os = "windows") {
        &[("cmd", &["/C", "start", "", url])]
    } else {
        &[
            ("xdg-open", &[url]),
            ("gio", &["open", url]),
            ("sensible-browser", &[url]),
            ("x-www-browser", &[url]),
        ]
    };
    for (program, args) in candidates {
        let Some(path) = find_in_path(program) else {
            continue;
        };
        let mut command = std::process::Command::new(path);
        command
            .args(*args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        if command.spawn().is_ok() {
            return;
        }
    }
    eprintln!("No browser was found. Open this address manually: {url}");
}
