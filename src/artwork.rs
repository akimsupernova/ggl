use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

use crate::model;

const SEARCH_URL: &str = "https://store.steampowered.com/api/storesearch/";
const CDN: [&str; 2] = [
    "https://cdn.cloudflare.steamstatic.com/steam/apps",
    "https://shared.cloudflare.steamstatic.com/store_item_assets/steam/apps",
];
const COVER_FILES: [&str; 2] = ["library_600x900.jpg", "header.jpg"];
const BACKGROUND_FILES: [&str; 1] = ["library_hero.jpg"];

pub struct Request<'a> {
    pub game_id: &'a str,
    pub name: &'a str,
    pub want_cover: bool,
    pub want_background: bool,
    pub cover_urls: &'a [String],
    pub background_urls: &'a [String],
}

#[derive(Debug, Default)]
pub struct Artwork {
    pub cover: Option<PathBuf>,
    pub background: Option<PathBuf>,
    pub complete: bool,
}

#[derive(Clone, Copy)]
enum Lookup {
    Found(u64),
    NoMatch,
    Offline,
}

pub fn fetch(req: &Request) -> Artwork {
    let dir = model::artwork_dir();
    let mut art = Artwork {
        complete: true,
        ..Default::default()
    };
    let mut steam: Option<Lookup> = None;

    if req.want_cover {
        art.cover = pick(req, &dir, "cover", req.cover_urls, &COVER_FILES, &mut steam, &mut art.complete);
    }
    if req.want_background {
        art.background = pick(
            req,
            &dir,
            "background",
            req.background_urls,
            &BACKGROUND_FILES,
            &mut steam,
            &mut art.complete,
        );
    }
    art
}

fn pick(
    req: &Request,
    dir: &Path,
    kind: &str,
    urls: &[String],
    steam_files: &[&str],
    steam: &mut Option<Lookup>,
    complete: &mut bool,
) -> Option<PathBuf> {
    for url in urls {
        if let Some(path) = save(url, dir, req.game_id, kind) {
            return Some(path);
        }
    }
    let lookup = *steam.get_or_insert_with(|| find_steam_app(req.name));
    match lookup {
        Lookup::Offline => {
            *complete = false;
            None
        }
        Lookup::NoMatch => None,
        Lookup::Found(app) => steam_files
            .iter()
            .find_map(|file| steam_image(app, file, dir, req.game_id, kind)),
    }
}

pub fn remove(game_id: &str) {
    if model::prefix_path(game_id).is_none() {
        return;
    }
    let prefix = format!("{game_id}-");
    let Ok(entries) = fs::read_dir(model::artwork_dir()) else {
        return;
    };
    for entry in entries.flatten() {
        if entry.file_name().to_string_lossy().starts_with(&prefix) {
            let _ = fs::remove_file(entry.path());
        }
    }
}

fn steam_image(app: u64, file: &str, dir: &Path, game_id: &str, kind: &str) -> Option<PathBuf> {
    CDN.iter()
        .find_map(|base| save(&format!("{base}/{app}/{file}"), dir, game_id, kind))
}

fn save(url: &str, dir: &Path, game_id: &str, kind: &str) -> Option<PathBuf> {
    let dest = dir.join(format!("{game_id}-{kind}.{}", extension(url)));
    download(url, &dest).then_some(dest)
}

fn extension(url: &str) -> &'static str {
    let path = url.split(['?', '#']).next().unwrap_or(url).to_lowercase();
    if path.ends_with(".png") {
        "png"
    } else {
        "jpg"
    }
}

fn download(url: &str, dest: &Path) -> bool {
    if let Some(parent) = dest.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let part = dest.with_extension("part");
    let fetched = Command::new("curl")
        .args(["-fsSL", "--connect-timeout", "5", "--max-time", "30", "--proto", "=https", "-o"])
        .arg(&part)
        .arg(url)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|status| status.success());
    if fetched && looks_like_image(&part) && fs::rename(&part, dest).is_ok() {
        return true;
    }
    let _ = fs::remove_file(&part);
    false
}

fn looks_like_image(path: &Path) -> bool {
    let mut head = [0u8; 4];
    let read = fs::File::open(path).and_then(|mut file| file.read_exact(&mut head));
    read.is_ok() && (head[..3] == [0xFF, 0xD8, 0xFF] || head == [0x89, b'P', b'N', b'G'])
}

fn get_text(url: &str) -> Option<String> {
    let output = Command::new("curl")
        .args(["-fsSL", "--connect-timeout", "5", "--max-time", "15", "--proto", "=https"])
        .arg(url)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    output
        .status
        .success()
        .then(|| String::from_utf8_lossy(&output.stdout).into_owned())
}

fn find_steam_app(name: &str) -> Lookup {
    let term = clean_term(name);
    if term.is_empty() {
        return Lookup::NoMatch;
    }
    let url = format!("{SEARCH_URL}?term={}&l=english&cc=US", encode(&term));
    let Some(body) = get_text(&url) else {
        return Lookup::Offline;
    };
    let Ok(value) = serde_json::from_str::<Value>(&body) else {
        return Lookup::Offline;
    };
    let items = value
        .get("items")
        .and_then(Value::as_array)
        .map(Vec::as_slice)
        .unwrap_or(&[]);
    match pick_app(&term, items) {
        Some(id) => Lookup::Found(id),
        None => Lookup::NoMatch,
    }
}

fn clean_term(name: &str) -> String {
    name.chars()
        .filter(|c| !matches!(c, '®' | '™' | '©'))
        .collect::<String>()
        .trim()
        .to_owned()
}

fn normalize(text: &str) -> String {
    text.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(char::to_lowercase)
        .collect()
}

fn pick_app(term: &str, items: &[Value]) -> Option<u64> {
    let wanted = normalize(term);
    if wanted.is_empty() {
        return None;
    }
    let candidates: Vec<(String, u64)> = items
        .iter()
        .filter_map(|item| {
            if item.get("type").and_then(Value::as_str).is_some_and(|t| t != "app") {
                return None;
            }
            let id = item.get("id")?.as_u64()?;
            let name = normalize(item.get("name")?.as_str()?);
            Some((name, id))
        })
        .collect();
    if let Some((_, id)) = candidates.iter().find(|(name, _)| *name == wanted) {
        return Some(*id);
    }
    candidates
        .iter()
        .filter(|(name, _)| {
            name.starts_with(&wanted) || (wanted.starts_with(name.as_str()) && name.len() * 2 >= wanted.len())
        })
        .min_by_key(|(name, _)| name.len())
        .map(|(_, id)| *id)
}

fn encode(text: &str) -> String {
    let mut out = String::new();
    for byte in text.bytes() {
        match byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(char::from(byte));
            }
            _ => out.push_str(&format!("%{byte:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn item(kind: &str, id: u64, name: &str) -> Value {
        serde_json::json!({ "type": kind, "id": id, "name": name })
    }

    #[test]
    fn encodes_a_search_term() {
        assert_eq!(encode("Elden Ring: Nightreign"), "Elden%20Ring%3A%20Nightreign");
        assert_eq!(encode("a-b_c.d~e"), "a-b_c.d~e");
    }

    #[test]
    fn normalizes_names() {
        assert_eq!(normalize("The Witcher® 3: Wild Hunt"), "thewitcher3wildhunt");
        assert_eq!(clean_term("  DOOM™ "), "DOOM");
    }

    #[test]
    fn prefers_an_exact_name() {
        let items = vec![
            item("app", 1, "Hollow Knight: Silksong"),
            item("app", 2, "Hollow Knight"),
            item("app", 3, "Hollow Knight Soundtrack"),
        ];
        assert_eq!(pick_app("hollow knight", &items), Some(2));
    }

    #[test]
    fn accepts_a_close_name_but_not_a_random_one() {
        let items = vec![item("app", 7, "Cyberpunk 2077"), item("sub", 8, "Cyberpunk Bundle")];
        assert_eq!(pick_app("Cyberpunk", &items), Some(7));
        assert_eq!(pick_app("Totally Different Game", &items), None);
    }

    #[test]
    fn detects_image_files() {
        let dir = std::env::temp_dir().join(format!("ggl-art-test-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("temp dir");
        let jpeg = dir.join("a.jpg");
        let html = dir.join("b.jpg");
        fs::write(&jpeg, [0xFF, 0xD8, 0xFF, 0xE0, 0, 0]).expect("write");
        fs::write(&html, b"<html>").expect("write");
        assert!(looks_like_image(&jpeg));
        assert!(!looks_like_image(&html));
        let _ = fs::remove_dir_all(&dir);
    }
}
