# uhabits-rs

[![CI](https://github.com/TomzxCode/uhabits-rs/actions/workflows/ci.yml/badge.svg)](https://github.com/TomzxCode/uhabits-rs/actions/workflows/ci.yml)
[![License: GPL-3.0](https://img.shields.io/badge/license-GPL--3.0-blue.svg)](LICENSE)

A Rust port of [Loop Habit Tracker](https://github.com/iSoron/uhabits) (uHabits) that runs as a native desktop app or a local web app from the same binary. It keeps Loop's habit score, flexible schedules, streaks, and backup formats in one Rust binary with an embedded SQLite database and a Tauri 2 webview.

![Habit list in the light theme](docs/screenshots/list-light.png)

## Screenshots

| Habit detail | Measurable habit |
| --- | --- |
| ![Meditate detail page](docs/screenshots/detail-light.png) | ![Run detail page](docs/screenshots/detail-measurable.png) |

| New habit form | Settings |
| --- | --- |
| ![New habit form](docs/screenshots/new-habit.png) | ![Settings page](docs/screenshots/settings.png) |

| Dark habit list | Dark habit detail |
| --- | --- |
| ![Habit list in the dark theme](docs/screenshots/list-dark.png) | ![Meditate detail in the dark theme](docs/screenshots/detail-dark.png) |

| Mobile habit list | Mobile habit detail |
| --- | --- |
| ![Habit list on a phone](docs/screenshots/mobile-list.png) | ![Meditate detail on a phone](docs/screenshots/mobile-detail.png) |

| First run | About |
| --- | --- |
| ![First run onboarding](docs/screenshots/onboarding.png) | ![About page](docs/screenshots/about.png) |

## Features

- **Habit list:** five recent days per habit, score rings, notes indicators, one-click checkmark toggling, right-click entry editing, and drag reordering with manual sort.
- **Habit types:** yes or no habits and measurable habits with a numeric target, unit, and an at least or at most goal.
- **Schedules:** every day, every N days, N times per week, N times per month, N times in M days, plus daily, weekly, and monthly measurable habits. Automatic checkmarks fill the gaps between repetitions.
- **Loop scoring:** the original habit strength formula, rolling windows for non-daily habits, skip days, question marks for missing data, and automatic checkmarks.
- **Detail pages:** overview score, month and year change, total checkmarks, target progress, score line chart, history bar chart, 22-week calendar, top 10 streaks, weekday rhythm, and notes.
- **Editing:** name, question, notes, color palette with Loop's 20 colors, frequency, goal, reminder time and weekdays, and archive state.
- **Themes:** light, dark, AMOLED black, and system default. The layout works on desktop and phone widths.
- **Reminders:** optional browser notifications while the app is open in a browser or desktop window.
- **Data:** SQLite backups using Loop's schema version 25, CSV archives with Loop's file layout, and JSON backups. Import Loop SQLite backups or JSON backups from this app.
- **Desktop and web:** the default binary opens a native Tauri 2 desktop window around the local server. Pass `--web` to run the same binary as a server-only web app, which is also installable as a PWA.

## Run it

```bash
cargo run --release -- --demo
```

This opens Loop Habit Tracker in a native desktop window. `--demo` adds eleven example habits only when the database is empty, so you can explore the charts and calendar right away.

Run the same binary as a local web server instead:

```bash
cargo run --release -- --web --demo
```

Open <http://127.0.0.1:3000>. In web mode the UI is installable as a PWA from the browser's install option.

The desktop build starts the local server on a random loopback port and loads it in a Tauri 2 webview. The window uses the system webview runtime: WebKitGTK on Linux, WebView2 on Windows, and WKWebView on macOS. On Debian and Ubuntu, building the desktop app needs:

```bash
sudo apt-get install libwebkit2gtk-4.1-dev libgtk-3-dev libayatana-appindicator3-dev librsvg2-dev patchelf pkg-config
```

The default database is `<data-dir>/habits.db`. The data directory defaults to `UHABITS_DATA_DIR`, or the platform data directory (`~/.local/share/uhabits-rs` on Linux, `~/Library/Application Support/uhabits-rs` on macOS, `%APPDATA%\uhabits-rs` on Windows). Settings live beside the database in `habits.db.settings.json`.

### Options

| Option | Environment | Default | Purpose |
| --- | --- | --- | --- |
| `--web` | | off | Run as a server-only web app instead of opening the desktop window |
| `--data-dir` | `UHABITS_DATA_DIR` | platform data directory | Database and settings directory |
| `--db` | `UHABITS_DB` | `<data-dir>/habits.db` | SQLite database path |
| `--port` | `UHABITS_PORT` | `3000` | Web server port |
| `--host` | `UHABITS_HOST` | `127.0.0.1` | Web server bind address |
| `--demo` | | off | Seed example habits when the database is empty |
| | `UHABITS_TODAY` | today | Freeze the date used by the app (`YYYY-MM-DD`) |

## Data and Loop compatibility

The SQLite file uses Loop Habit Tracker's `Habits`, `Repetitions`, and `Events` tables with `user_version = 25`. The app adds no tables to that schema.

- **Export full backup** downloads a SQLite file that can be imported into Loop Habit Tracker.
- **Export as CSV** downloads a zip with `Habits.csv`, `Checkmarks.csv`, `Scores.csv`, and one folder per habit. Like Loop's CSV export, this archive is for spreadsheets and cannot be imported back.
- **Export JSON** downloads all habits and entries. Import it to restore or merge data.
- **Import data** accepts a Loop SQLite backup or a JSON backup from this app. Habits are matched by UUID, existing habits are updated, and new habits are added.

Reminders appear through the browser Notification API only while the app is open. Enable them in Settings, allow notifications in the browser, and keep the app running at the reminder time.

## Differences from the Android app

- Reminders need the app to be open. There is no background daemon or push service.
- Home screen widgets, Android intents, Tasker automation, and Crowdin translations are not included.
- The interface is in English.

## Development

```bash
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

The code is split into `src/domain` (scoring, entry interpolation, streaks, grouping), `src/store` (SQLite persistence, imports, exports, example data), `src/web` (Axum handlers and Maud templates), and `static/` (CSS, JavaScript, icons, service worker). `tests/web.rs` drives the HTTP routes, and the domain tests include test vectors from Loop Habit Tracker for score, interval, and grouping behavior.

## Releasing

Push a version tag to build the release binary for Linux, macOS, and Windows and publish a GitHub release:

```bash
git tag v0.1.0
git push origin v0.1.0
```

The Release workflow can also be run manually with an existing tag. It attaches one raw binary per platform for Linux x86_64, macOS arm64, and Windows x86_64, named `uhabits-rs-<tag>-<platform>` (`.exe` on Windows). Each binary includes both the desktop window and the `--web` server mode.

## Credits and license

uhabits-rs is licensed under the GNU General Public License v3.0, the same license as Loop Habit Tracker. Loop Habit Tracker (uHabits) was created by Álinson Santos Xavier and contributors. See [NOTICE.md](NOTICE.md) for attribution details.
