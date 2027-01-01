// Hide the console window when the desktop app starts on Windows.
#![cfg_attr(
    all(windows, not(debug_assertions), feature = "desktop"),
    windows_subsystem = "windows"
)]

use std::net::{IpAddr, Ipv4Addr, SocketAddr};
use std::path::PathBuf;

use clap::Parser;
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

use uhabits_rs::settings::{settings_path_for, Settings};
use uhabits_rs::store::Store;
use uhabits_rs::web::{app, AppState};

#[cfg(feature = "desktop")]
use uhabits_rs::desktop;

#[derive(Parser, Debug)]
#[command(
    name = "uhabits-rs",
    version,
    about = "Loop Habit Tracker (uHabits) ported to Rust as a web and desktop application"
)]
struct Cli {
    /// Run the local web server instead of the desktop window (desktop builds).
    #[arg(long)]
    web: bool,

    /// SQLite database file. Defaults to <data-dir>/habits.db or UHABITS_DB.
    #[arg(long)]
    db: Option<PathBuf>,

    /// Directory for the database and settings.
    #[arg(long)]
    data_dir: Option<PathBuf>,

    /// Load example habits when the database is empty.
    #[arg(long)]
    demo: bool,

    /// Port for the web server. Defaults to 3000 or UHABITS_PORT.
    #[arg(long)]
    port: Option<u16>,

    /// Address for the web server to listen on. Defaults to 127.0.0.1 or UHABITS_HOST.
    #[arg(long, alias = "bind")]
    host: Option<IpAddr>,
}

fn default_data_dir() -> PathBuf {
    if let Some(value) = std::env::var_os("UHABITS_DATA_DIR") {
        return PathBuf::from(value);
    }
    dirs::data_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("uhabits-rs")
}

fn today_override() -> Option<chrono::NaiveDate> {
    let value = std::env::var("UHABITS_TODAY").ok()?;
    match chrono::NaiveDate::parse_from_str(&value, "%Y-%m-%d") {
        Ok(date) => Some(date),
        Err(error) => {
            eprintln!("Ignoring invalid UHABITS_TODAY={value}: {error}");
            None
        }
    }
}

fn resolve_host(cli_host: Option<IpAddr>) -> Result<IpAddr, String> {
    if let Some(host) = cli_host {
        return Ok(host);
    }
    match std::env::var("UHABITS_HOST") {
        Ok(value) => value
            .parse()
            .map_err(|_| format!("UHABITS_HOST is not a valid IP address: {value}")),
        Err(_) => Ok(IpAddr::V4(Ipv4Addr::LOCALHOST)),
    }
}

fn resolve_port(cli_port: Option<u16>) -> Result<u16, String> {
    if let Some(port) = cli_port {
        return Ok(port);
    }
    match std::env::var("UHABITS_PORT") {
        Ok(value) => value
            .parse()
            .map_err(|_| format!("UHABITS_PORT is not a valid port: {value}")),
        Err(_) => Ok(3000),
    }
}

fn build_state(cli: &Cli) -> Result<AppState, Box<dyn std::error::Error>> {
    let data_dir = cli.data_dir.clone().unwrap_or_else(default_data_dir);
    std::fs::create_dir_all(&data_dir)?;
    let db_path = cli.db.clone().unwrap_or_else(|| {
        std::env::var_os("UHABITS_DB")
            .map(PathBuf::from)
            .unwrap_or_else(|| data_dir.join("habits.db"))
    });
    let state = if db_path.as_os_str() == ":memory:" {
        AppState::from_parts(
            Store::open_in_memory()?,
            Settings::default(),
            None,
            data_dir,
            db_path,
            today_override(),
        )
    } else {
        let store = Store::open(&db_path)?;
        let settings_path = settings_path_for(&db_path);
        let settings = settings_path
            .as_deref()
            .map(Settings::load)
            .unwrap_or_default();
        AppState::from_parts(
            store,
            settings,
            settings_path,
            data_dir,
            db_path,
            today_override(),
        )
    };
    if cli.demo {
        let count = state.store().seed_demo(state.today())?;
        if count > 0 {
            tracing::info!(count, "loaded example habits");
        }
    }
    Ok(state)
}

async fn shutdown_signal() {
    let ctrl_c = async {
        let _ = tokio::signal::ctrl_c().await;
    };
    #[cfg(unix)]
    let terminate = async {
        match tokio::signal::unix::signal(tokio::signal::unix::SignalKind::terminate()) {
            Ok(mut signal) => {
                signal.recv().await;
            }
            Err(_) => std::future::pending::<()>().await,
        }
    };
    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();
    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}

fn run_web(state: AppState, host: IpAddr, port: u16) -> Result<(), Box<dyn std::error::Error>> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()?;
    runtime.block_on(async move {
        let listener = TcpListener::bind(SocketAddr::new(host, port)).await?;
        let address = listener.local_addr()?;
        println!("Loop Habit Tracker is running at http://{address}");
        println!("Press Ctrl+C to stop.");
        axum::serve(listener, app(state))
            .with_graceful_shutdown(shutdown_signal())
            .await?;
        Ok::<(), Box<dyn std::error::Error>>(())
    })
}

fn main() {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("uhabits_rs=info")),
        )
        .with_target(false)
        .init();

    let cli = Cli::parse();
    let state = match build_state(&cli) {
        Ok(state) => state,
        Err(error) => {
            eprintln!("could not open the database: {error}");
            std::process::exit(1);
        }
    };

    #[cfg(feature = "desktop")]
    {
        if !cli.web {
            if let Err(error) = desktop::run(state) {
                eprintln!("desktop mode failed to start: {error}");
                std::process::exit(1);
            }
            return;
        }
    }

    let host = match resolve_host(cli.host) {
        Ok(host) => host,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    };
    let port = match resolve_port(cli.port) {
        Ok(port) => port,
        Err(message) => {
            eprintln!("{message}");
            std::process::exit(2);
        }
    };
    if let Err(error) = run_web(state, host, port) {
        eprintln!("error: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn defaults_to_window_mode_without_subcommands() {
        let cli = Cli::try_parse_from(["uhabits-rs"]).unwrap();
        assert!(!cli.web);
        assert!(!cli.demo);
        assert!(cli.db.is_none());
        assert!(cli.host.is_none());
        assert!(cli.port.is_none());
    }

    #[test]
    fn accepts_web_mode_and_connection_options() {
        let cli = Cli::try_parse_from([
            "uhabits-rs",
            "--web",
            "--demo",
            "--host",
            "0.0.0.0",
            "--port",
            "8080",
            "--data-dir",
            "/tmp/uhabits",
        ])
        .unwrap();
        assert!(cli.web);
        assert!(cli.demo);
        assert_eq!(cli.host.unwrap().to_string(), "0.0.0.0");
        assert_eq!(cli.port, Some(8080));
        assert_eq!(cli.data_dir.unwrap(), PathBuf::from("/tmp/uhabits"));
    }

    #[test]
    fn old_desktop_subcommand_is_not_accepted() {
        assert!(Cli::try_parse_from(["uhabits-rs", "desktop"]).is_err());
    }
}
