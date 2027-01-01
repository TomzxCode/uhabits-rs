//! Native desktop shell, built with `--features desktop`.
//!
//! The desktop window is a thin webview around the same local Axum server the
//! web version uses. The server binds an ephemeral loopback port and the window
//! loads that address, so both builds share every route, API and asset.

use std::net::SocketAddr;
use std::sync::mpsc;
use std::time::Duration;

use tauri::{WebviewUrl, WebviewWindowBuilder};

use crate::web::{app, AppState};

pub fn run(state: AppState) -> Result<(), Box<dyn std::error::Error>> {
    let (tx, rx) = mpsc::channel::<SocketAddr>();

    std::thread::spawn(move || {
        let runtime = match tokio::runtime::Builder::new_multi_thread()
            .enable_all()
            .build()
        {
            Ok(runtime) => runtime,
            Err(error) => {
                eprintln!("could not start the local server runtime: {error}");
                return;
            }
        };
        runtime.block_on(async move {
            let listener = match tokio::net::TcpListener::bind(("127.0.0.1", 0)).await {
                Ok(listener) => listener,
                Err(error) => {
                    eprintln!("could not bind the local server: {error}");
                    return;
                }
            };
            let addr = match listener.local_addr() {
                Ok(addr) => addr,
                Err(error) => {
                    eprintln!("could not read the local server address: {error}");
                    return;
                }
            };
            if tx.send(addr).is_err() {
                return;
            }
            tracing::info!("local server listening on http://{addr}");
            if let Err(error) = axum::serve(listener, app(state)).await {
                eprintln!("local server stopped: {error}");
            }
        });
    });

    let addr = rx.recv_timeout(Duration::from_secs(15))?;
    let url: tauri::Url = format!("http://{addr}").parse()?;

    tauri::Builder::default()
        .setup(move |app| {
            WebviewWindowBuilder::new(app, "main", WebviewUrl::External(url))
                .title("Loop Habit Tracker")
                .inner_size(1180.0, 900.0)
                .min_inner_size(380.0, 600.0)
                .build()?;
            Ok(())
        })
        .run(tauri::generate_context!())?;
    Ok(())
}
