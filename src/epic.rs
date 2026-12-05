use std::io::{BufRead, BufReader};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use serde_json::Value;

pub const LOGIN_URL: &str = "https://legendary.gl/epiclogin";
pub const NOT_INSTALLED: &str =
    "Legendary is not installed. Install the legendary package to use Epic Games.";

const COVER_TYPES: [&str; 3] = ["DieselGameBoxTall", "DieselStoreFrontTall", "OfferImageTall"];
const BACKGROUND_TYPES: [&str; 3] = ["DieselGameBox", "DieselStoreFrontWide", "OfferImageWide"];
const COVER_WIDTH: u64 = 440;
const BACKGROUND_WIDTH: u64 = 1280;

#[derive(Debug, Clone)]
pub struct EpicGame {
    pub app_name: String,
    pub title: String,
    pub cover_urls: Vec<String>,
    pub background_urls: Vec<String>,
}

#[derive(Debug, Clone)]
pub struct InstalledEpic {
    pub app_name: String,
    pub exe: PathBuf,
    pub install_path: PathBuf,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Update {
    Progress { percent: f64, eta: String },
    Speed(String),
    SizeMib(f64),
}

fn spawn_error(err: std::io::Error) -> String {
    if err.kind() == std::io::ErrorKind::NotFound {
        NOT_INSTALLED.to_owned()
    } else {
        format!("Could not run Legendary: {err}")
    }
}

fn clean_error_line(line: &str) -> String {
    for marker in ["ERROR: ", "CRITICAL: "] {
        if let Some((_, rest)) = line.split_once(marker) {
            return rest.trim().to_owned();
        }
    }
    line.trim().to_owned()
}

fn failure_message(stderr: &[u8]) -> String {
    let text = String::from_utf8_lossy(stderr);
    let lines: Vec<&str> = text.lines().map(str::trim).filter(|l| !l.is_empty()).collect();
    let line = lines
        .iter()
        .rev()
        .find(|l| l.contains("ERROR") || l.contains("CRITICAL"))
        .or(lines.last());
    match line {
        Some(line) => clean_error_line(line),
        None => "Legendary reported an error.".to_owned(),
    }
}

fn run(args: &[&str]) -> Result<String, String> {
    let output = Command::new("legendary")
        .args(args)
        .stdin(Stdio::null())
        .output()
        .map_err(spawn_error)?;
    if output.status.success() {
        Ok(String::from_utf8_lossy(&output.stdout).into_owned())
    } else {
        Err(failure_message(&output.stderr))
    }
}

fn json_slice(text: &str, open: char, close: char) -> Option<&str> {
    let start = text.find(open)?;
    let end = text.rfind(close)?;
    (end > start).then(|| &text[start..=end])
}

fn parse_array(text: &str) -> Result<Vec<Value>, String> {
    let unexpected = || "Unexpected answer from Legendary.".to_owned();
    let json = json_slice(text, '[', ']').ok_or_else(unexpected)?;
    serde_json::from_str(json).map_err(|_| unexpected())
}

pub fn account() -> Result<Option<String>, String> {
    let text = run(&["status", "--offline", "--json"])?;
    parse_account(&text)
}

fn parse_account(text: &str) -> Result<Option<String>, String> {
    let json = json_slice(text, '{', '}').ok_or("Unexpected answer from Legendary.")?;
    let value: Value =
        serde_json::from_str(json).map_err(|_| "Unexpected answer from Legendary.".to_owned())?;
    let name = value
        .get("account")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    if name.is_empty() || name == "<not logged in>" {
        Ok(None)
    } else {
        Ok(Some(name.to_owned()))
    }
}

pub fn extract_code(input: &str) -> String {
    let text = input.trim();
    if let Some(json) = json_slice(text, '{', '}') {
        if let Ok(value) = serde_json::from_str::<Value>(json) {
            if let Some(code) = value.get("authorizationCode").and_then(Value::as_str) {
                return code.trim().to_owned();
            }
        }
    }
    text.trim_matches(|c: char| c == '"' || c == '\'' || c.is_whitespace())
        .to_owned()
}

pub fn login(input: &str) -> Result<(), String> {
    let code = extract_code(input);
    if code.is_empty() {
        return Err("Paste the authorization code first.".to_owned());
    }
    let arg = format!("--code={code}");
    run(&["auth", arg.as_str()]).map(|_| ())
}

pub fn logout() -> Result<(), String> {
    run(&["-y", "auth", "--delete"]).map(|_| ())
}

pub fn uninstall(app_name: &str) -> Result<(), String> {
    run(&["-y", "uninstall", app_name]).map(|_| ())
}

pub fn launch_args(app_name: &str) -> Result<Vec<String>, String> {
    let online = [
        "launch",
        app_name,
        "--json",
        "--no-wine",
        "--skip-version-check",
    ];
    match run(&online).and_then(|text| parse_launch_args(&text)) {
        Ok(args) => Ok(args),
        Err(online_error) => {
            let offline = ["launch", app_name, "--json", "--no-wine", "--offline"];
            run(&offline)
                .and_then(|text| parse_launch_args(&text))
                .map_err(|_| online_error)
        }
    }
}

fn parse_launch_args(text: &str) -> Result<Vec<String>, String> {
    let unexpected = || "Unexpected answer from Legendary.".to_owned();
    let json = json_slice(text, '{', '}').ok_or_else(unexpected)?;
    let value: Value = serde_json::from_str(json).map_err(|_| unexpected())?;
    let mut args = Vec::new();
    for key in ["game_parameters", "user_parameters", "egl_parameters"] {
        if let Some(items) = value.get(key).and_then(Value::as_array) {
            args.extend(items.iter().filter_map(Value::as_str).map(str::to_owned));
        }
    }
    if args.is_empty() {
        return Err(unexpected());
    }
    Ok(args)
}

pub fn library() -> Result<Vec<EpicGame>, String> {
    let text = run(&["list", "--json"])?;
    parse_library(&text)
}

fn parse_library(text: &str) -> Result<Vec<EpicGame>, String> {
    let mut games: Vec<EpicGame> = parse_array(text)?
        .iter()
        .filter_map(game_from_value)
        .collect();
    games.sort_by_key(|g| g.title.to_lowercase());
    Ok(games)
}

fn game_from_value(value: &Value) -> Option<EpicGame> {
    let app_name = value.get("app_name")?.as_str()?.to_owned();
    let title = value
        .get("app_title")
        .and_then(Value::as_str)
        .unwrap_or(&app_name)
        .to_owned();
    let images = value
        .get("metadata")
        .and_then(|m| m.get("keyImages"))
        .and_then(Value::as_array);
    let (cover_urls, background_urls) = match images {
        Some(images) => (
            art_urls(images, &COVER_TYPES, COVER_WIDTH),
            art_urls(images, &BACKGROUND_TYPES, BACKGROUND_WIDTH),
        ),
        None => (Vec::new(), Vec::new()),
    };
    Some(EpicGame {
        app_name,
        title,
        cover_urls,
        background_urls,
    })
}

fn art_urls(images: &[Value], types: &[&str], width: u64) -> Vec<String> {
    for wanted in types {
        for image in images {
            if image.get("type").and_then(Value::as_str) != Some(*wanted) {
                continue;
            }
            let Some(url) = image.get("url").and_then(Value::as_str) else {
                continue;
            };
            let mut urls = Vec::new();
            if let Some(sized) = sized_url(url, image, width) {
                urls.push(sized);
            }
            urls.push(url.to_owned());
            return urls;
        }
    }
    Vec::new()
}

fn sized_url(url: &str, image: &Value, width: u64) -> Option<String> {
    if url.contains('?') {
        return None;
    }
    let full_width = image.get("width").and_then(Value::as_u64)?;
    let full_height = image.get("height").and_then(Value::as_u64)?;
    if full_width <= width || full_height == 0 {
        return None;
    }
    let height = (full_height * width + full_width / 2) / full_width;
    Some(format!("{url}?h={height}&resize=1&w={width}"))
}

pub fn installed() -> Result<Vec<InstalledEpic>, String> {
    let text = run(&["list-installed", "--json"])?;
    parse_installed(&text)
}

fn parse_installed(text: &str) -> Result<Vec<InstalledEpic>, String> {
    let items = parse_array(text)?;
    Ok(items
        .iter()
        .filter_map(|item| {
            if item.get("is_dlc").and_then(Value::as_bool) == Some(true) {
                return None;
            }
            let app_name = item.get("app_name")?.as_str()?.to_owned();
            let install_path = item.get("install_path")?.as_str()?;
            let executable = item.get("executable")?.as_str()?;
            Some(InstalledEpic {
                app_name,
                exe: join_exe(install_path, executable),
                install_path: PathBuf::from(install_path),
            })
        })
        .collect())
}

fn join_exe(install_path: &str, executable: &str) -> PathBuf {
    Path::new(install_path).join(executable.trim_start_matches('/'))
}

pub fn parse_line(line: &str) -> Option<Update> {
    if let Some((_, rest)) = line.split_once("= Progress:") {
        let percent: f64 = rest.trim_start().split('%').next()?.trim().parse().ok()?;
        let eta = rest
            .split_once("ETA:")
            .map(|(_, eta)| eta.trim().to_owned())
            .unwrap_or_default();
        return Some(Update::Progress { percent, eta });
    }
    if let Some((_, rest)) = line.split_once("+ Download") {
        let speed = rest
            .trim_start_matches(|c: char| c.is_whitespace() || c == '-')
            .split(" (")
            .next()?
            .trim();
        if speed.is_empty() {
            return None;
        }
        return Some(Update::Speed(speed.to_owned()));
    }
    if let Some((_, rest)) = line.split_once("Install size:") {
        let mib: f64 = rest.trim().trim_end_matches("MiB").trim().parse().ok()?;
        return Some(Update::SizeMib(mib));
    }
    None
}

pub fn install(
    app_name: &str,
    base_path: &Path,
    on_start: impl FnOnce(u32),
    mut on_update: impl FnMut(Update),
) -> Result<(), String> {
    let mut child = Command::new("legendary")
        .args(["install", app_name, "--platform", "Windows", "--base-path"])
        .arg(base_path)
        .args(["--skip-dlcs", "--skip-sdl", "-y"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .process_group(0)
        .spawn()
        .map_err(spawn_error)?;
    on_start(child.id());

    let mut last_error: Option<String> = None;
    if let Some(stderr) = child.stderr.take() {
        let mut reader = BufReader::new(stderr);
        let mut raw = Vec::new();
        loop {
            raw.clear();
            match reader.read_until(b'\n', &mut raw) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let text = String::from_utf8_lossy(&raw);
            let line = text.trim();
            if let Some(update) = parse_line(line) {
                on_update(update);
            } else if line.contains("ERROR") || line.contains("CRITICAL") {
                last_error = Some(clean_error_line(line));
            }
        }
        let _ = std::io::copy(&mut reader, &mut std::io::sink());
    }

    let status = child
        .wait()
        .map_err(|e| format!("Could not wait for Legendary: {e}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(last_error.unwrap_or_else(|| "The download did not finish.".to_owned()))
    }
}

pub fn stop(pid: u32) {
    unsafe {
        libc::killpg(pid as libc::pid_t, libc::SIGINT);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_progress_lines() {
        let line = "[DLManager] INFO: = Progress: 4.14% (3936/95027), Running for 00:02:08, ETA: 00:49:28";
        assert_eq!(
            parse_line(line),
            Some(Update::Progress {
                percent: 4.14,
                eta: "00:49:28".into()
            })
        );
        let speed = "[DLManager] INFO:  + Download\t- 23.39 MiB/s (raw) / 24.77 MiB/s (decompressed)";
        assert_eq!(parse_line(speed), Some(Update::Speed("23.39 MiB/s".into())));
        assert_eq!(
            parse_line("[cli] INFO: Install size: 88851.04 MiB"),
            Some(Update::SizeMib(88851.04))
        );
        assert_eq!(parse_line("[DLManager] INFO:  + Disk\t- 0.00 MiB/s (write) / 0.00 MiB/s (read)"), None);
        assert_eq!(parse_line("[Core] INFO: Parsing game manifest..."), None);
    }

    #[test]
    fn reads_the_account_name() {
        assert_eq!(
            parse_account(r#"{"account": "Player One", "games_available": 3}"#),
            Ok(Some("Player One".to_owned()))
        );
        assert_eq!(parse_account(r#"{"account": "<not logged in>"}"#), Ok(None));
        assert!(parse_account("no json here").is_err());
    }

    #[test]
    fn reads_launch_arguments_in_legendary_order() {
        let json = r#"{
            "game_parameters": ["-foo"],
            "game_executable": "Game/Game.exe",
            "game_directory": "/games/G",
            "egl_parameters": ["-AUTH_LOGIN=unused", "-AUTH_PASSWORD=tok", "-AUTH_TYPE=exchangecode",
                               "-epicapp=Kinglet", "-epicenv=Prod", "-EpicPortal"],
            "launch_command": [],
            "working_directory": "/games/G/Game",
            "user_parameters": ["-windowed"],
            "environment": {},
            "pre_launch_command": "",
            "pre_launch_wait": false
        }"#;
        let args = parse_launch_args(json).expect("valid json");
        assert_eq!(args[0], "-foo");
        assert_eq!(args[1], "-windowed");
        assert_eq!(args[2], "-AUTH_LOGIN=unused");
        assert!(args.contains(&"-AUTH_PASSWORD=tok".to_owned()));
        assert_eq!(args.last().map(String::as_str), Some("-EpicPortal"));
        assert!(parse_launch_args("[Core] ERROR: not logged in").is_err());
        assert!(parse_launch_args(r#"{"egl_parameters": []}"#).is_err());
    }

    #[test]
    fn extracts_the_authorization_code() {
        assert_eq!(extract_code("  abc123\n"), "abc123");
        assert_eq!(extract_code("\"abc123\""), "abc123");
        let page = r#"{"redirectUrl":"https://x","authorizationCode":"abc123","sid":null}"#;
        assert_eq!(extract_code(page), "abc123");
    }

    #[test]
    fn reads_installed_games_with_a_leading_slash() {
        let json = r#"[
            {"app_name": "Parakeet", "title": "Hyper Light Drifter",
             "executable": "/HyperLightDrifter.exe", "install_path": "/games/HLD"},
            {"app_name": "DlcOnly", "is_dlc": true,
             "executable": "x.exe", "install_path": "/games/x"}
        ]"#;
        let games = parse_installed(json).expect("valid json");
        assert_eq!(games.len(), 1);
        assert_eq!(games[0].app_name, "Parakeet");
        assert_eq!(games[0].exe, PathBuf::from("/games/HLD/HyperLightDrifter.exe"));
        assert_eq!(games[0].install_path, PathBuf::from("/games/HLD"));
    }

    #[test]
    fn reads_the_library_and_picks_art() {
        let json = r#"[
            {"app_name": "b", "app_title": "Beta", "metadata": {"keyImages": [
                {"type": "Thumbnail", "url": "https://cdn/t.jpg", "width": 100, "height": 100},
                {"type": "DieselGameBoxTall", "url": "https://cdn/tall.jpg", "width": 1200, "height": 1600},
                {"type": "DieselGameBox", "url": "https://cdn/wide.jpg", "width": 2560, "height": 1440}
            ]}},
            {"app_name": "a", "app_title": "alpha"}
        ]"#;
        let games = parse_library(json).expect("valid json");
        assert_eq!(games[0].title, "alpha");
        assert!(games[0].cover_urls.is_empty());
        assert_eq!(games[1].title, "Beta");
        assert_eq!(
            games[1].cover_urls,
            ["https://cdn/tall.jpg?h=587&resize=1&w=440", "https://cdn/tall.jpg"]
        );
        assert_eq!(
            games[1].background_urls,
            ["https://cdn/wide.jpg?h=720&resize=1&w=1280", "https://cdn/wide.jpg"]
        );
    }
}
