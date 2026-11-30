use std::cmp::Reverse;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::{SystemTime, UNIX_EPOCH};

use gtk4::glib;
use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};

pub const APP_NAME: &str = "Glassveil Games Launcher";
const APP_DIR: &str = "glassveil-games-launcher";
const MAX_SESSIONS: usize = 300;
const MIN_LISTED_SESSION_SECS: u64 = 10;

pub fn config_path() -> PathBuf {
    glib::user_config_dir().join(APP_DIR).join("config.json")
}

pub fn library_path() -> PathBuf {
    glib::user_data_dir().join(APP_DIR).join("library.json")
}

pub fn prefix_root() -> PathBuf {
    glib::home_dir().join("GGL").join("prefixes")
}

pub fn prefix_path(game_id: &str) -> Option<PathBuf> {
    let plain = !game_id.is_empty()
        && game_id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_');
    plain.then(|| prefix_root().join(game_id))
}

pub fn legacy_prefix_root() -> PathBuf {
    glib::user_data_dir().join(APP_DIR).join("prefixes")
}

pub fn log_dir() -> PathBuf {
    glib::user_data_dir().join(APP_DIR).join("logs")
}

pub fn log_path(game_id: &str) -> PathBuf {
    log_dir().join(format!("{game_id}.log"))
}

pub fn now_unix() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

pub fn new_id() -> String {
    static COUNTER: AtomicU32 = AtomicU32::new(0);
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    format!("{:x}{:02x}", nanos, COUNTER.fetch_add(1, Ordering::Relaxed) % 256)
}

fn load_json<T: DeserializeOwned + Default>(path: &Path) -> T {
    let Ok(text) = fs::read_to_string(path) else {
        return T::default();
    };
    match serde_json::from_str(&text) {
        Ok(value) => value,
        Err(_) => {
            let _ = fs::copy(path, path.with_extension("json.broken"));
            T::default()
        }
    }
}

fn save_json<T: Serialize>(path: &Path, value: &T) -> io::Result<()> {
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let tmp = path.with_extension("json.tmp");
    let text = serde_json::to_string_pretty(value).map_err(io::Error::other)?;
    fs::write(&tmp, text)?;
    fs::rename(tmp, path)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum GameKind {
    #[default]
    Windows,
    Native,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Game {
    pub id: String,
    pub name: String,
    pub kind: GameKind,
    pub exe: String,
    pub proton: String,
    pub extra: String,
    pub cover: String,
    pub background: String,
    pub playtime_secs: u64,
    pub launches: u32,
    pub last_played: i64,
    pub session_start: i64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Session {
    pub game_id: String,
    pub game_name: String,
    pub started: i64,
    pub secs: u64,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Library {
    pub games: Vec<Game>,
    pub sessions: Vec<Session>,
}

impl Library {
    pub fn load() -> Self {
        load_json(&library_path())
    }

    pub fn save(&self) -> io::Result<()> {
        save_json(&library_path(), self)
    }

    pub fn game(&self, id: &str) -> Option<&Game> {
        self.games.iter().find(|g| g.id == id)
    }

    pub fn upsert(&mut self, game: Game) {
        match self.games.iter_mut().find(|g| g.id == game.id) {
            Some(slot) => *slot = game,
            None => self.games.push(game),
        }
    }

    pub fn remove(&mut self, id: &str) {
        self.games.retain(|g| g.id != id);
    }

    pub fn ordered_ids(&self, filter: &str) -> Vec<String> {
        let needle = filter.trim().to_lowercase();
        let mut games: Vec<&Game> = self
            .games
            .iter()
            .filter(|g| needle.is_empty() || g.name.to_lowercase().contains(&needle))
            .collect();
        games.sort_by_key(|g| Reverse(g.last_played));
        games.into_iter().map(|g| g.id.clone()).collect()
    }

    pub fn record_launch(&mut self, id: &str, now: i64) {
        if let Some(game) = self.games.iter_mut().find(|g| g.id == id) {
            game.launches += 1;
            game.last_played = now;
            game.session_start = now;
        }
    }

    pub fn set_session_start(&mut self, id: &str, ts: i64) {
        if let Some(game) = self.games.iter_mut().find(|g| g.id == id) {
            game.session_start = ts;
        }
    }

    pub fn record_session(&mut self, id: &str, name: &str, started: i64, secs: u64) {
        if let Some(game) = self.games.iter_mut().find(|g| g.id == id) {
            game.playtime_secs += secs;
        }
        if secs >= MIN_LISTED_SESSION_SECS {
            self.sessions.insert(
                0,
                Session {
                    game_id: id.to_owned(),
                    game_name: name.to_owned(),
                    started,
                    secs,
                },
            );
            self.sessions.truncate(MAX_SESSIONS);
        }
    }

    pub fn total_playtime(&self) -> u64 {
        self.games.iter().map(|g| g.playtime_secs).sum()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct Profile {
    pub name: String,
    pub tag: String,
    pub avatar: String,
}

impl Default for Profile {
    fn default() -> Self {
        Self {
            name: glib::user_name().to_string_lossy().into_owned(),
            tag: "PLAYER".into(),
            avatar: String::new(),
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub default_proton: String,
    pub fullscreen: bool,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub profile: Profile,
    pub settings: Settings,
}

impl Config {
    pub fn load() -> Self {
        load_json(&config_path())
    }

    pub fn save(&self) -> io::Result<()> {
        save_json(&config_path(), self)
    }
}

pub fn fmt_duration(secs: u64) -> String {
    match secs {
        0 => "0m".into(),
        1..=59 => "<1m".into(),
        s if s < 3600 => format!("{}m", s / 60),
        s => format!("{}h {}m", s / 3600, (s % 3600) / 60),
    }
}

pub fn fmt_when(ts: i64) -> String {
    if ts <= 0 {
        return "Never".into();
    }
    let (Ok(then), Ok(now)) = (glib::DateTime::from_unix_local(ts), glib::DateTime::now_local())
    else {
        return "-".into();
    };
    let clock = then
        .format("%H:%M")
        .map(|s| s.to_string())
        .unwrap_or_default();
    if then.ymd() == now.ymd() {
        return format!("Today, {clock}");
    }
    if let Ok(yesterday) = now.add_days(-1) {
        if then.ymd() == yesterday.ymd() {
            return format!("Yesterday, {clock}");
        }
    }
    then.format("%d %b %Y")
        .map(|s| s.to_string())
        .unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefix_path_only_accepts_plain_ids() {
        for bad in ["", ".", "..", "a/b", "../x", "x y", "a\\b"] {
            assert!(prefix_path(bad).is_none(), "{bad:?} must be rejected");
        }
        let path = prefix_path("18f3a-b_2").expect("plain id");
        assert_eq!(path.parent(), Some(prefix_root().as_path()));
        assert!(path.ends_with("GGL/prefixes/18f3a-b_2"));
    }

    fn game(id: &str, name: &str, last: i64) -> Game {
        Game {
            id: id.into(),
            name: name.into(),
            last_played: last,
            ..Default::default()
        }
    }

    #[test]
    fn duration_formats() {
        assert_eq!(fmt_duration(0), "0m");
        assert_eq!(fmt_duration(30), "<1m");
        assert_eq!(fmt_duration(61), "1m");
        assert_eq!(fmt_duration(3600), "1h 0m");
        assert_eq!(fmt_duration(10 * 3600 + 32 * 60 + 5), "10h 32m");
    }

    #[test]
    fn recent_games_come_first_and_filter_works() {
        let mut lib = Library::default();
        lib.upsert(game("a", "Avowed", 10));
        lib.upsert(game("b", "Starfield", 30));
        lib.upsert(game("c", "Redfall", 20));
        assert_eq!(lib.ordered_ids(""), vec!["b", "c", "a"]);
        assert_eq!(lib.ordered_ids("RED"), vec!["c"]);
    }

    #[test]
    fn sessions_update_playtime_and_history() {
        let mut lib = Library::default();
        lib.upsert(game("a", "Avowed", 0));
        lib.record_launch("a", 100);
        assert_eq!(lib.game("a").unwrap().session_start, 100);
        lib.set_session_start("a", 0);
        lib.record_session("a", "Avowed", 100, 3);
        lib.record_session("a", "Avowed", 200, 600);
        assert_eq!(lib.game("a").unwrap().playtime_secs, 603);
        assert_eq!(lib.game("a").unwrap().launches, 1);
        assert_eq!(lib.sessions.len(), 1, "short sessions are not listed");
        assert_eq!(lib.total_playtime(), 603);
    }

    #[test]
    fn upsert_replaces_and_remove_deletes() {
        let mut lib = Library::default();
        lib.upsert(game("a", "Old", 0));
        lib.upsert(game("a", "New", 0));
        assert_eq!(lib.games.len(), 1);
        assert_eq!(lib.game("a").unwrap().name, "New");
        lib.remove("a");
        assert!(lib.games.is_empty());
    }

    #[test]
    fn old_files_with_missing_fields_still_load() {
        let lib: Library = serde_json::from_str(r#"{"games":[{"id":"x","name":"N"}]}"#).unwrap();
        assert_eq!(lib.games[0].kind, GameKind::Windows);
    }
}
