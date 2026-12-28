use std::path::Path;

use gtk4 as gtk;
use gtk::gio;
use gtk::prelude::*;

const MAX_REASON: usize = 120;
const STARTUP_SECS: u64 = 8;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    pub title: String,
    pub body: String,
}

impl Notice {
    fn new(title: &str, body: String) -> Self {
        Self {
            title: title.to_owned(),
            body,
        }
    }
}

pub fn send(app: &gtk::Application, id: &str, notice: &Notice) {
    let notification = gio::Notification::new(&notice.title);
    notification.set_body(Some(&notice.body));
    notification.set_priority(gio::NotificationPriority::High);
    app.send_notification(Some(id), &notification);
}

fn clip(text: &str) -> String {
    if text.chars().count() <= MAX_REASON {
        return text.to_owned();
    }
    let head: String = text.chars().take(MAX_REASON).collect();
    format!("{}…", head.trim_end())
}

pub fn describe_error(message: &str) -> String {
    let text = message.trim();
    let lower = text.to_lowercase();
    if lower.contains("no space left") {
        return "Insufficient disk space.".to_owned();
    }
    if lower.contains("permission denied") {
        return "Permission denied.".to_owned();
    }
    clip(text)
}

pub fn data_damaged(label: &str, backup: &str) -> Notice {
    Notice::new(
        "Damaged file",
        format!("{label} file was damaged and has been reset. Backup: {backup}"),
    )
}

pub fn launch_failed(game: &str, message: &str) -> Notice {
    Notice::new("Launch failed", format!("{game}: {}", describe_error(message)))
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
            format!("{game} closed on startup. Log: {log}")
        ));
    }
    let body = match code {
        Some(code) => format!("{game} exited with code {code}. Log: {log}"),
        None => format!("{game} was terminated. Log: {log}"),
    };
    Some(Notice::new("Game closed unexpectedly", body))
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
    fn explains_common_failures_briefly() {
        assert_eq!(
            describe_error("Cannot create Wine prefix: No space left on device (os error 28)"),
            "Insufficient disk space."
        );
        assert_eq!(
            describe_error("Failed to start: Permission denied (os error 13)"),
            "Permission denied."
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
