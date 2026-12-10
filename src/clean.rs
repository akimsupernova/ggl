use std::collections::HashSet;
use std::fs;
use std::path::{Path, PathBuf};

use crate::model::{self, Library};

#[derive(Debug, Default, PartialEq, Eq)]
pub struct Report {
    pub files: usize,
    pub bytes: u64,
}

impl Report {
    pub fn summary(&self) -> String {
        if self.files == 0 {
            return "Nothing to clean.".into();
        }
        format!("Cleaned {} file(s), freed {}.", self.files, fmt_size(self.bytes))
    }
}

fn fmt_size(bytes: u64) -> String {
    const KIB: f64 = 1024.0;
    let value = bytes as f64;
    if value >= KIB * KIB * KIB {
        format!("{:.1} GiB", value / (KIB * KIB * KIB))
    } else if value >= KIB * KIB {
        format!("{:.1} MiB", value / (KIB * KIB))
    } else {
        format!("{:.0} KiB", (value / KIB).max(1.0))
    }
}

fn is_busy(name: &str, busy: &HashSet<String>) -> bool {
    busy.iter()
        .any(|id| name.starts_with(&format!("{id}.")) || name.starts_with(&format!("{id}-")))
}

fn is_leftover(path: &Path) -> bool {
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    name.ends_with(".json.tmp") || name.ends_with(".json.broken") || name.ends_with(".part")
}

fn sweep(dir: &Path, removable: impl Fn(&Path) -> bool, busy: &HashSet<String>, report: &mut Report) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(meta) = fs::symlink_metadata(&path) else {
            continue;
        };
        if meta.is_dir() {
            continue;
        }
        let name = entry.file_name().to_string_lossy().into_owned();
        if is_busy(&name, busy) || !removable(&path) {
            continue;
        }
        if fs::remove_file(&path).is_ok() {
            report.files += 1;
            report.bytes += meta.len();
        }
    }
}

fn clean_in(
    library: &Library,
    busy: &HashSet<String>,
    logs: &Path,
    artwork: &Path,
    config: &Path,
    data: &Path,
) -> Report {
    let used: HashSet<PathBuf> = library
        .games
        .iter()
        .flat_map(|game| [&game.cover, &game.background])
        .filter(|path| !path.is_empty())
        .map(PathBuf::from)
        .collect();

    let mut report = Report::default();
    sweep(logs, |_| true, busy, &mut report);
    sweep(artwork, |path| !used.contains(path), busy, &mut report);
    sweep(config, is_leftover, busy, &mut report);
    sweep(data, is_leftover, busy, &mut report);
    report
}

pub fn run(library: &Library, busy: &HashSet<String>) -> Report {
    clean_in(
        library,
        busy,
        &model::log_dir(),
        &model::artwork_dir(),
        &model::app_config_dir(),
        &model::app_data_dir(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::Game;

    fn touch(path: &Path, size: usize) {
        fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        fs::write(path, vec![b'x'; size]).expect("write");
    }

    #[test]
    fn removes_logs_unused_artwork_and_leftovers_only() {
        let root = std::env::temp_dir().join(format!("ggl-clean-test-{}", std::process::id()));
        let (logs, art) = (root.join("logs"), root.join("art"));
        let (config, data) = (root.join("config"), root.join("data"));

        touch(&logs.join("a.log"), 10);
        touch(&logs.join("a-prefix-exe.log"), 10);
        touch(&logs.join("steam-default.log"), 10);
        touch(&logs.join("live.log"), 10);
        touch(&art.join("a-cover.jpg"), 10);
        touch(&art.join("a-background.jpg"), 10);
        touch(&art.join("gone-cover.jpg"), 10);
        touch(&art.join("gone-cover.part"), 10);
        touch(&config.join("config.json"), 10);
        touch(&config.join("config.json.broken"), 10);
        touch(&data.join("library.json"), 10);
        touch(&data.join("library.json.tmp"), 10);

        let game = Game {
            id: "a".into(),
            cover: art.join("a-cover.jpg").to_string_lossy().into_owned(),
            background: art.join("a-background.jpg").to_string_lossy().into_owned(),
            ..Default::default()
        };
        let library = Library {
            games: vec![game],
            ..Default::default()
        };
        let busy: HashSet<String> = ["live".to_owned()].into();

        let report = clean_in(&library, &busy, &logs, &art, &config, &data);

        assert_eq!(report, Report { files: 7, bytes: 70 });
        assert!(!logs.join("a.log").exists());
        assert!(!logs.join("a-prefix-exe.log").exists());
        assert!(!logs.join("steam-default.log").exists());
        assert!(logs.join("live.log").exists());
        assert!(art.join("a-cover.jpg").exists());
        assert!(art.join("a-background.jpg").exists());
        assert!(!art.join("gone-cover.jpg").exists());
        assert!(!art.join("gone-cover.part").exists());
        assert!(config.join("config.json").exists());
        assert!(!config.join("config.json.broken").exists());
        assert!(data.join("library.json").exists());
        assert!(!data.join("library.json.tmp").exists());

        assert_eq!(clean_in(&library, &busy, &logs, &art, &config, &data), Report::default());
        let _ = fs::remove_dir_all(&root);
    }

    #[test]
    fn formats_sizes() {
        assert_eq!(fmt_size(10), "1 KiB");
        assert_eq!(fmt_size(5 * 1024 * 1024), "5.0 MiB");
        assert_eq!(Report::default().summary(), "Nothing to clean.");
    }
}
