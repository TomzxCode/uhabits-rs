use std::net::{IpAddr, SocketAddr};
use std::path::PathBuf;

use clap::{Parser, Subcommand};
use tokio::net::TcpListener;
use tracing_subscriber::EnvFilter;

use uhabits_rs::desktop::{self, Launch};
use uhabits_rs::settings::{settings_path_for, Settings};
use uhabits_rs::store::Store;
use uhabits_rs::web::{app, AppState};

#[derive(Parser, Debug)]
#[command(
    name = "uhabits-rs",
    version,
    about = "Loop Habit Tracker (uHabits) ported to Rust as a web and desktop application"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Command>,

    /// SQLite database file. Defaults to <data-dir>/habits.db or UHABITS_DB.
    #[arg(long, global = true)]
    db: Option<PathBuf>,

    /// Directory for the database, settings, and desktop profile.
    #[arg(long, global = true)]
    data_dir: Option<PathBuf>,

    /// Load example habits when the database is empty.
    #[arg(long, global = true)]
    demo: bool,

    /// Port for the web server (serve mode). Defaults to 3000 or UHABITS_PORT.
    #[arg(long, global = true)]
    port: Option<u16>,

    /// Address to bind in serve mode.
    #[arg(long, global = true)]
    bind: Option<IpAddr>,
}

#[derive(Subcommand, Debug)]
enum Command {
    /// Run the local web server (default).
    Serve,
    /// Start the server and open it in a standalone desktop window.
    Desktop,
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

#[tokio::main]
async fn main() -> Result<(), Box<dyn std::error::Error>> {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("uhabits_rs=info")),
        )
        .with_target(false)
        .init();

    let cli = Cli::parse();
    let state = build_state(&cli)?;
    let command = cli.command.unwrap_or(Command::Serve);

    match command {
        Command::Serve => {
            let port = cli
                .port
                .or_else(|| {
                    std::env::var("UHABITS_PORT")
                        .ok()
                        .and_then(|value| value.parse().ok())
                })
                .unwrap_or(3000);
            let bind = cli
                .bind
                .unwrap_or(IpAddr::V4(std::net::Ipv4Addr::LOCALHOST));
            let listener = TcpListener::bind(SocketAddr::new(bind, port)).await?;
            let address = listener.local_addr()?;
            println!("Loop Habit Tracker is running at http://{address}");
            println!("Press Ctrl+C to stop.");
            axum::serve(listener, app(state))
                .with_graceful_shutdown(shutdown_signal())
                .await?;
        }
        Command::Desktop => {
            let listener = TcpListener::bind(SocketAddr::new(
                IpAddr::V4(std::net::Ipv4Addr::LOCALHOST),
                0,
            ))
            .await?;
            let address = listener.local_addr()?;
            let url = format!("http://{address}");
            let data_dir = state.data_dir().to_path_buf();
            println!("Loop Habit Tracker desktop is running at {url}");
            let server = tokio::spawn(async move {
                if let Err(error) = axum::serve(listener, app(state)).await {
                    tracing::error!(%error, "desktop server stopped");
                }
            });
            match desktop::launch(&url, &data_dir)? {
                Launch::AppWindow(mut child) => {
                    let status = child.wait().await;
                    if matches!(status, Ok(status) if !status.success()) {
                        tracing::warn!("the desktop browser exited with an error; falling back to the default browser");
                        println!("The app window could not start. Open {url} in a browser, or set UHABITS_BROWSER to a working Chromium browser.");
                        desktop::open_default_browser(&url);
                        shutdown_signal().await;
                    }
                    server.abort();
                }
                Launch::Browser => {
                    shutdown_signal().await;
                    server.abort();
                }
            }
        }
    }
    Ok(())
}
