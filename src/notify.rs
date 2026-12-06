use std::path::Path;

use gtk4 as gtk;
use gtk::gio;
use gtk::prelude::*;

const MAX_REASON: usize = 120;
const STARTUP_SECS: u64 = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Level {
    Info,
    Error,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub body: String,
    pub level: Level,
}

impl Notice {
    fn new(title: &str, body: String, level: Level) -> Self {
        Self {
            title: title.to_owned(),
            body,
            level,
        }
    }
}

pub fn send(app: &gtk::Application, id: &str, notice: &Notice) {
    let notification = gio::Notification::new(&notice.title);
    notification.set_body(Some(&notice.body));
    notification.set_priority(match notice.level {
        Level::Info => gio::NotificationPriority::Normal,
        Level::Error => gio::NotificationPriority::High,
    });
    app.send_notification(Some(id), &notification);
}

fn clip(text: &str) -> String {
    if text.chars().count() <= MAX_REASON {
        return text.to_owned();
    }
    let head: String = text.chars().take(MAX_REASON).collect();
    format!("{}…", head.trim_end())
}

fn disk_sizes(text: &str) -> Option<(String, String)> {
    let (left, right) = text.split_once(" < ")?;
    let free = left.trim_end().strip_suffix("GiB")?.trim_end().rsplit(' ').next()?;
    let need = right.trim_start().split(' ').next()?;
    free.parse::<f64>().ok()?;
    need.parse::<f64>().ok()?;
    Some((free.to_owned(), need.to_owned()))
}

pub fn describe_error(message: &str) -> String {
    let text = message
        .trim()
        .trim_start_matches(|c: char| c == '-' || c.is_whitespace());
    let lower = text.to_lowercase();
    if lower.contains("disk space") {
        return match disk_sizes(text) {
            Some((free, need)) => {
                format!("Insufficient disk space. {free} GiB free, {need} GiB required.")
            }
            None => "Insufficient disk space.".to_owned(),
        };
    }
    if lower.contains("no space left") {
        return "Insufficient disk space.".to_owned();
    }
    if lower.contains("no write access") || lower.contains("permission denied") {
        return "No write access to the install folder.".to_owned();
    }
    if lower.contains("make sure all necessary mounts") {
        return "Install folder unavailable.".to_owned();
    }
    if lower.starts_with("legendary is not installed") {
        return "Legendary is not installed.".to_owned();
    }
    if lower.contains("login failed")
        || lower.contains("not logged in")
        || lower.contains("no saved credentials")
    {
        return "Epic login required.".to_owned();
    }
    let network = ["connection", "timed out", "timeout", "network", "resolve"];
    if network.iter().any(|word| lower.contains(word)) {
        return "Network error. Check the connection.".to_owned();
    }
    clip(text)
}

pub fn download_done(game: &str, update: bool) -> Notice {
    if update {
        Notice::new("Update complete", format!("{game} is up to date."), Level::Info)
    } else {
        Notice::new("Download complete", format!("{game} is ready to play."), Level::Info)
    }
}

pub fn download_failed(game: &str, update: bool, message: &str) -> Notice {
    let title = if update { "Update failed" } else { "Download failed" };
    Notice::new(title, format!("{game}: {}", describe_error(message)), Level::Error)
}

pub fn launch_failed(game: &str, message: &str) -> Notice {
    Notice::new("Launch failed", format!("{game}: {}", describe_error(message)), Level::Error)
}

pub fn save_failed(game: &str, message: &str) -> Notice {
    Notice::new("Cloud save failed", format!("{game}: {}", describe_error(message)), Level::Error)
}

pub fn exit_notice(
    game: &str,
    secs: u64,
    code: Option<i32>,
    stopped: bool,
    log: &str,
) -> Option<Notice> {
    if stopped || code == Some(0) {
        return None;
    }
    if secs < STARTUP_SECS {
        return Some(Notice::new(
            "Launch failed",
            format!("{game} closed on startup. Log: {log}"),
            Level::Error,
        ));
    }
    let body = match code {
        Some(code) => format!("{game} exited with code {code}. Log: {log}"),
        None => format!("{game} was terminated. Log: {log}"),
    };
    Some(Notice::new("Game closed unexpectedly", body, Level::Error))
}

pub fn short_path(path: &Path, home: &Path) -> String {
    match path.strip_prefix(home) {
        Ok(rest) => format!("~/{}", rest.display()),
        Err(_) => path.display().to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    #[test]
    fn explains_a_full_disk_with_the_sizes() {
        let line = "- Not enough available disk space! 2.10 GiB < 18.20 GiB";
        assert_eq!(
            describe_error(line),
            "Insufficient disk space. 2.10 GiB free, 18.20 GiB required."
        );
        assert_eq!(
            describe_error("Not enough available disk space!"),
            "Insufficient disk space."
        );
        assert_eq!(
            describe_error("Could not use /games: No space left on device (os error 28)"),
            "Insufficient disk space."
        );
    }

    #[test]
    fn explains_common_failures_briefly() {
        assert_eq!(
            describe_error("No write access to \"/mnt/games\""),
            "No write access to the install folder."
        );
        assert_eq!(
            describe_error("Could not use /x: Permission denied (os error 13)"),
            "No write access to the install folder."
        );
        assert_eq!(
            describe_error("Install path \"/g\" does not exist, make sure all necessary mounts are available."),
            "Install folder unavailable."
        );
        assert_eq!(
            describe_error("Legendary is not installed. Install the legendary package to use Epic Games."),
            "Legendary is not installed."
        );
        assert_eq!(
            describe_error("Login failed! Cannot continue with download process."),
            "Epic login required."
        );
        assert_eq!(
            describe_error("HTTPSConnectionPool: Max retries exceeded, Connection reset"),
            "Network error. Check the connection."
        );
    }

    #[test]
    fn keeps_unknown_errors_short() {
        assert_eq!(describe_error("Something odd"), "Something odd");
        let long = "x".repeat(300);
        let text = describe_error(&long);
        assert_eq!(text.chars().count(), MAX_REASON + 1);
        assert!(text.ends_with('…'));
    }

    #[test]
    fn download_notices_use_short_corporate_wording() {
        assert_eq!(
            download_failed("Hades", false, "- Not enough available disk space! 1.00 GiB < 9.00 GiB"),
            Notice {
                title: "Download failed".into(),
                body: "Hades: Insufficient disk space. 1.00 GiB free, 9.00 GiB required.".into(),
                level: Level::Error,
            }
        );
        assert_eq!(download_failed("Hades", true, "x").title, "Update failed");
        assert_eq!(download_done("Hades", false).title, "Download complete");
        assert_eq!(download_done("Hades", true).body, "Hades is up to date.");
        assert_eq!(download_done("Hades", true).level, Level::Info);
    }

    #[test]
    fn reports_game_exits() {
        let log = "~/logs/x.log";
        assert_eq!(exit_notice("Hades", 600, Some(0), false, log), None);
        assert_eq!(exit_notice("Hades", 600, Some(1), true, log), None);
        assert_eq!(exit_notice("Hades", 600, None, true, log), None);
        let early = exit_notice("Hades", 3, Some(1), false, log).expect("notice");
        assert_eq!(early.title, "Launch failed");
        assert_eq!(early.body, "Hades closed on startup. Log: ~/logs/x.log");
        let crash = exit_notice("Hades", 600, Some(139), false, log).expect("notice");
        assert_eq!(crash.title, "Game closed unexpectedly");
        assert_eq!(crash.body, "Hades exited with code 139. Log: ~/logs/x.log");
        let killed = exit_notice("Hades", 600, None, false, log).expect("notice");
        assert_eq!(killed.body, "Hades was terminated. Log: ~/logs/x.log");
    }

    #[test]
    fn shortens_paths_under_home() {
        let home = PathBuf::from("/home/akim");
        assert_eq!(
            short_path(&PathBuf::from("/home/akim/.local/share/x.log"), &home),
            "~/.local/share/x.log"
        );
        assert_eq!(short_path(&PathBuf::from("/tmp/x.log"), &home), "/tmp/x.log");
    }
}
