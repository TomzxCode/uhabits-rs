use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
    Black,
}

impl Theme {
    pub fn key(self) -> &'static str {
        match self {
            Self::System => "system",
            Self::Light => "light",
            Self::Dark => "dark",
            Self::Black => "black",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::System => "System default",
            Self::Light => "Light",
            Self::Dark => "Dark",
            Self::Black => "Black (AMOLED)",
        }
    }

    pub fn from_key(value: &str) -> Option<Self> {
        match value {
            "system" => Some(Self::System),
            "light" => Some(Self::Light),
            "dark" => Some(Self::Dark),
            "black" => Some(Self::Black),
            _ => None,
        }
    }

    pub fn is_dark(self) -> bool {
        matches!(self, Self::Dark | Self::Black)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum SortOrder {
    #[default]
    Position,
    NameAsc,
    NameDesc,
    ColorAsc,
    ColorDesc,
    ScoreDesc,
    ScoreAsc,
    StatusDesc,
    StatusAsc,
}

impl SortOrder {
    pub fn key(self) -> &'static str {
        match self {
            Self::Position => "position",
            Self::NameAsc => "name_asc",
            Self::NameDesc => "name_desc",
            Self::ColorAsc => "color_asc",
            Self::ColorDesc => "color_desc",
            Self::ScoreDesc => "score_desc",
            Self::ScoreAsc => "score_asc",
            Self::StatusDesc => "status_desc",
            Self::StatusAsc => "status_asc",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Position => "Manual",
            Self::NameAsc | Self::NameDesc => "Name",
            Self::ColorAsc | Self::ColorDesc => "Color",
            Self::ScoreDesc | Self::ScoreAsc => "Score",
            Self::StatusDesc | Self::StatusAsc => "Status",
        }
    }

    pub fn from_key(value: &str) -> Option<Self> {
        match value {
            "position" => Some(Self::Position),
            "name_asc" => Some(Self::NameAsc),
            "name_desc" => Some(Self::NameDesc),
            "color_asc" => Some(Self::ColorAsc),
            "color_desc" => Some(Self::ColorDesc),
            "score_desc" => Some(Self::ScoreDesc),
            "score_asc" => Some(Self::ScoreAsc),
            "status_desc" => Some(Self::StatusDesc),
            "status_asc" => Some(Self::StatusAsc),
            _ => None,
        }
    }

    pub fn is_descending(self) -> bool {
        matches!(
            self,
            Self::NameDesc | Self::ColorDesc | Self::ScoreDesc | Self::StatusDesc
        )
    }

    /// Flips the sort direction for the same key.
    pub fn flipped(self) -> Self {
        match self {
            Self::Position => Self::Position,
            Self::NameAsc => Self::NameDesc,
            Self::NameDesc => Self::NameAsc,
            Self::ColorAsc => Self::ColorDesc,
            Self::ColorDesc => Self::ColorAsc,
            Self::ScoreDesc => Self::ScoreAsc,
            Self::ScoreAsc => Self::ScoreDesc,
            Self::StatusDesc => Self::StatusAsc,
            Self::StatusAsc => Self::StatusDesc,
        }
    }
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub theme: Theme,
    /// 0 = Sunday, 1 = Monday, ... 6 = Saturday.
    pub first_weekday: u8,
    pub skip_enabled: bool,
    pub unknown_enabled: bool,
    pub show_archived: bool,
    pub show_completed: bool,
    pub sort_order: SortOrder,
    pub default_color: i32,
    pub disable_animations: bool,
    pub notifications_enabled: bool,
    pub score_range: String,
    pub history_range: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: Theme::System,
            first_weekday: 0,
            skip_enabled: false,
            unknown_enabled: false,
            show_archived: false,
            show_completed: true,
            sort_order: SortOrder::Position,
            default_color: 11,
            disable_animations: false,
            notifications_enabled: false,
            score_range: "week".to_string(),
            history_range: "week".to_string(),
        }
    }
}

impl Settings {
    pub fn load(path: &Path) -> Self {
        match std::fs::read_to_string(path) {
            Ok(contents) => match serde_json::from_str::<Settings>(&contents) {
                Ok(settings) => settings.sanitized(),
                Err(error) => {
                    tracing::warn!(path = %path.display(), %error, "ignoring invalid settings file");
                    Self::default()
                }
            },
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Self::default(),
            Err(error) => {
                tracing::warn!(path = %path.display(), %error, "could not read settings file");
                Self::default()
            }
        }
    }

    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        if let Some(parent) = path.parent() {
            if !parent.as_os_str().is_empty() {
                std::fs::create_dir_all(parent)?;
            }
        }
        let json = serde_json::to_string_pretty(self).map_err(std::io::Error::other)?;
        let tmp = path.with_extension("json.tmp");
        std::fs::write(&tmp, json)?;
        std::fs::rename(tmp, path)
    }

    pub fn sanitized(mut self) -> Self {
        self.first_weekday %= 7;
        self.default_color = self.default_color.clamp(0, 19);
        if !matches!(
            self.score_range.as_str(),
            "day" | "week" | "month" | "quarter" | "year"
        ) {
            self.score_range = "week".to_string();
        }
        if !matches!(
            self.history_range.as_str(),
            "day" | "week" | "month" | "quarter" | "year"
        ) {
            self.history_range = "week".to_string();
        }
        self
    }
}

/// Settings live beside the database file as `<database>.settings.json`.
pub fn settings_path_for(db_path: &Path) -> Option<PathBuf> {
    if db_path.as_os_str() == ":memory:" {
        return None;
    }
    let file_name = db_path.file_name()?.to_string_lossy();
    Some(db_path.with_file_name(format!("{file_name}.settings.json")))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip_and_sanitize() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("habits.db.settings.json");
        let settings = Settings {
            theme: Theme::Dark,
            first_weekday: 9,
            sort_order: SortOrder::ScoreDesc,
            ..Default::default()
        };
        settings.save(&path).unwrap();
        let loaded = Settings::load(&path);
        assert_eq!(loaded.theme, Theme::Dark);
        assert_eq!(loaded.first_weekday, 2);
        assert_eq!(loaded.sort_order, SortOrder::ScoreDesc);
    }

    #[test]
    fn settings_path_is_beside_database() {
        assert_eq!(
            settings_path_for(Path::new("/data/habits.db")),
            Some(PathBuf::from("/data/habits.db.settings.json"))
        );
        assert_eq!(settings_path_for(Path::new(":memory:")), None);
    }
}
