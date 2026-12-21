use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct SavedDownload {
    pub app_name: String,
    pub title: String,
    pub base_path: PathBuf,
    pub update: bool,
    pub repair: bool,
    pub skip_mib: Option<f64>,
    pub active: bool,
}

#[derive(Debug, Default, Serialize, Deserialize)]
#[serde(default)]
struct Store {
    downloads: Vec<SavedDownload>,
}

pub fn load(path: &Path) -> Vec<SavedDownload> {
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    match serde_json::from_str::<Store>(&text) {
        Ok(store) => store.downloads,
        Err(_) => {
            let _ = fs::copy(path, path.with_extension("json.broken"));
            Vec::new()
        }
    }
}

pub fn save(path: &Path, downloads: &[SavedDownload]) -> io::Result<()> {
    if downloads.is_empty() {
        return match fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound => Err(e),
            _ => Ok(()),
        };
    }
    if let Some(parent) = path.parent() {
        fs::create_dir_all(parent)?;
    }
    let store = Store {
        downloads: downloads.to_vec(),
    };
    let text = serde_json::to_string_pretty(&store).map_err(io::Error::other)?;
    let tmp = path.with_extension("json.tmp");
    fs::write(&tmp, text)?;
    fs::rename(tmp, path)
}

pub fn edit(path: &Path, change: impl FnOnce(&mut Vec<SavedDownload>)) -> io::Result<()> {
    let mut list = load(path);
    change(&mut list);
    save(path, &list)
}

pub fn upsert(list: &mut Vec<SavedDownload>, mut entry: SavedDownload) {
    match list.iter_mut().find(|d| d.app_name == entry.app_name) {
        Some(slot) => {
            let same_job = slot.base_path == entry.base_path && slot.update == entry.update && slot.repair == entry.repair;
            if entry.skip_mib.is_none() && same_job {
                entry.skip_mib = slot.skip_mib;
            }
            *slot = entry;
        }
        None => list.push(entry),
    }
}

pub fn remove(list: &mut Vec<SavedDownload>, app_name: &str) {
    list.retain(|d| d.app_name != app_name);
}

pub fn deactivate(list: &mut [SavedDownload], app_name: &str) {
    if let Some(entry) = list.iter_mut().find(|d| d.app_name == app_name) {
        entry.active = false;
    }
}

pub fn set_skip(list: &mut [SavedDownload], app_name: &str, skip_mib: f64) {
    if let Some(entry) = list.iter_mut().find(|d| d.app_name == app_name) {
        entry.skip_mib = Some(skip_mib);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(app: &str, active: bool) -> SavedDownload {
        SavedDownload {
            app_name: app.into(),
            title: format!("Title of {app}"),
            base_path: PathBuf::from("/games"),
            update: false,
            repair: false,
            skip_mib: None,
            active,
        }
    }

    fn temp_file(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ggl-dlstore-{tag}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        dir.join("downloads.json")
    }

    #[test]
    fn saves_and_loads_the_queue_in_order() {
        let path = temp_file("roundtrip");
        let mut first = entry("Alpha", true);
        first.skip_mib = Some(12.5);
        save(&path, &[first.clone(), entry("Beta", true)]).expect("save");
        let loaded = load(&path);
        assert_eq!(loaded.len(), 2);
        assert_eq!(loaded[0], first);
        assert_eq!(loaded[1].app_name, "Beta");
        let _ = fs::remove_dir_all(path.parent().expect("parent"));
    }

    #[test]
    fn missing_or_broken_files_read_as_empty() {
        let path = temp_file("broken");
        assert!(load(&path).is_empty());
        fs::create_dir_all(path.parent().expect("parent")).expect("dir");
        fs::write(&path, "{ this is not json").expect("write");
        assert!(load(&path).is_empty());
        assert!(path.with_extension("json.broken").is_file());
        let _ = fs::remove_dir_all(path.parent().expect("parent"));
    }

    #[test]
    fn an_empty_queue_removes_the_file() {
        let path = temp_file("empty");
        save(&path, &[entry("Alpha", true)]).expect("save");
        assert!(path.is_file());
        save(&path, &[]).expect("clear");
        assert!(!path.exists());
        save(&path, &[]).expect("clearing twice is fine");
    }

    #[test]
    fn upsert_keeps_the_position_and_the_baseline_of_the_same_job() {
        let mut list = vec![entry("Alpha", true), entry("Beta", true)];
        set_skip(&mut list, "Alpha", 300.0);
        deactivate(&mut list, "Alpha");
        upsert(&mut list, entry("Alpha", true));
        assert_eq!(list[0].app_name, "Alpha");
        assert_eq!(list[0].skip_mib, Some(300.0), "retry keeps the baseline");
        assert!(list[0].active);
        assert_eq!(list.len(), 2);
    }

    #[test]
    fn upsert_drops_the_baseline_of_a_different_job() {
        let mut list = vec![entry("Alpha", false)];
        set_skip(&mut list, "Alpha", 300.0);

        let mut elsewhere = entry("Alpha", true);
        elsewhere.base_path = PathBuf::from("/other/drive");
        upsert(&mut list, elsewhere);
        assert_eq!(list[0].skip_mib, None, "another folder starts from scratch");

        set_skip(&mut list, "Alpha", 50.0);
        let mut update = entry("Alpha", true);
        update.base_path = PathBuf::from("/other/drive");
        update.update = true;
        upsert(&mut list, update);
        assert_eq!(list[0].skip_mib, None, "an update is not the install");
    }

    #[test]
    fn remove_and_deactivate_only_touch_their_game() {
        let mut list = vec![entry("Alpha", true), entry("Beta", true)];
        deactivate(&mut list, "Beta");
        assert!(list[0].active);
        assert!(!list[1].active);
        remove(&mut list, "Alpha");
        assert_eq!(list.len(), 1);
        assert_eq!(list[0].app_name, "Beta");
        deactivate(&mut list, "Unknown");
        remove(&mut list, "Unknown");
        assert_eq!(list.len(), 1);
    }

    #[test]
    fn edit_applies_the_change_to_the_file() {
        let path = temp_file("edit");
        edit(&path, |list| upsert(list, entry("Alpha", true))).expect("edit");
        edit(&path, |list| set_skip(list, "Alpha", 7.0)).expect("edit");
        assert_eq!(load(&path)[0].skip_mib, Some(7.0));
        edit(&path, |list| remove(list, "Alpha")).expect("edit");
        assert!(!path.exists());
        let _ = fs::remove_dir_all(path.parent().expect("parent"));
    }
}
