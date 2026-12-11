use crate::shortcut::Shortcut;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{self, Write},
    path::Path,
    time::Duration,
};

pub const MIN_INTERVAL: i32 = 5;
pub const MAX_INTERVAL: i32 = 120;
pub const INTERVAL_STEP: i32 = 5;
pub const MIN_DISTANCE: i32 = 1;
pub const MAX_DISTANCE: i32 = 50;
pub const DEFAULT_IDLE_DELAY: i32 = 60;
pub const MIN_IDLE_DELAY: i32 = 5;
pub const MAX_IDLE_DELAY: i32 = 300;
pub const IDLE_DELAY_STEP: i32 = 5;

#[derive(Clone, Copy, Debug, Default, Deserialize, Eq, PartialEq, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum MovementMode {
    #[default]
    Micro,
    BackAndForth,
    Circle,
}

impl MovementMode {
    pub fn from_ui(index: i32) -> Self {
        match index {
            1 => Self::BackAndForth,
            2 => Self::Circle,
            _ => Self::Micro,
        }
    }

    pub fn ui_index(self) -> i32 {
        match self {
            Self::Micro => 0,
            Self::BackAndForth => 1,
            Self::Circle => 2,
        }
    }
}

#[derive(Clone, Copy, Debug, Deserialize, Eq, PartialEq, Serialize)]
#[serde(default)]
pub struct Settings {
    pub mode: MovementMode,
    pub interval_s: i32,
    pub distance_px: i32,
    pub pause_on_activity: bool,
    pub idle_delay_s: i32,
    pub show_tray_notice: bool,
    pub shortcut: Shortcut,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            mode: MovementMode::Micro,
            interval_s: 30,
            distance_px: 2,
            pause_on_activity: true,
            idle_delay_s: DEFAULT_IDLE_DELAY,
            show_tray_notice: true,
            shortcut: Shortcut::default(),
        }
    }
}

impl Settings {
    pub fn normalized(self) -> Self {
        Self {
            interval_s: snap_seconds(self.interval_s, MIN_INTERVAL, MAX_INTERVAL, INTERVAL_STEP),
            distance_px: self.distance_px.clamp(MIN_DISTANCE, MAX_DISTANCE),
            idle_delay_s: snap_seconds(
                self.idle_delay_s,
                MIN_IDLE_DELAY,
                MAX_IDLE_DELAY,
                IDLE_DELAY_STEP,
            ),
            ..self
        }
    }

    pub fn interval(self) -> Duration {
        Duration::from_secs(self.interval_s as u64)
    }

    pub fn idle_delay(self) -> Duration {
        Duration::from_secs(self.idle_delay_s as u64)
    }
}

fn snap_seconds(value: i32, minimum: i32, maximum: i32, step: i32) -> i32 {
    let seconds = value.clamp(minimum, maximum);
    minimum + (seconds - minimum + step / 2) / step * step
}

pub fn load(path: &Path) -> io::Result<Settings> {
    match fs::read_to_string(path) {
        Ok(text) => Ok(toml::from_str::<Settings>(&text)
            .unwrap_or_default()
            .normalized()),
        Err(error)
            if matches!(
                error.kind(),
                io::ErrorKind::NotFound | io::ErrorKind::InvalidData
            ) =>
        {
            Ok(Settings::default())
        }
        Err(error) => Err(error),
    }
}

pub fn save(path: &Path, settings: Settings) -> io::Result<()> {
    let parent = path
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let text = toml::to_string_pretty(&settings.normalized()).map_err(io::Error::other)?;
    fs::create_dir_all(parent)?;
    let mut pending = tempfile::NamedTempFile::new_in(parent)?;
    pending.write_all(text.as_bytes())?;
    pending.as_file().sync_all()?;
    pending.persist(path).map_err(|error| error.error)?;
    Ok(())
}
