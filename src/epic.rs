use std::io::{BufRead, BufReader, Read, Write};
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

pub const LOGIN_URL: &str = "https://legendary.gl/epiclogin";
pub const NOT_INSTALLED: &str = "Legendary is not installed. Install the legendary package to use Epic Games.";

const COVER_TYPES: [&str; 3] = ["DieselGameBoxTall", "DieselStoreFrontTall", "OfferImageTall"];
const BACKGROUND_TYPES: [&str; 3] = ["DieselGameBox", "DieselStoreFrontWide", "OfferImageWide"];
const COVER_WIDTH: u64 = 440;
const BACKGROUND_WIDTH: u64 = 1280;
const OWNER_ENV: &str = "GLASSVEIL_DL_OWNER";
pub const GUARD_ARG: &str = "--dl-guard";
const STOP_GRACE: Duration = Duration::from_secs(20);
const STOP_POLL: Duration = Duration::from_millis(100);
const LOCK_MESSAGE: &str = "Another Legendary download is still running. Close it and try again.";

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
pub struct GameUpdate {
    pub app_name: String,
    pub installed: String,
    pub available: String,
    pub install_path: PathBuf,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveMode {
    Both,
    DownloadOnly,
    UploadOnly,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SaveSync {
    Downloaded,
    Uploaded,
    UpToDate,
    NoSaves,
    NeedsPrefix,
    Unsupported,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Update {
    Progress { percent: f64, eta: String },
    Speed(String),
    SizeMib(f64),
    SkippedMib(f64),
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

fn run_both(args: &[&str], envs: &[(&str, &str)]) -> Result<(String, String), String> {
    let output = Command::new("legendary")
        .args(args)
        .envs(envs.iter().copied())
        .stdin(Stdio::null())
        .output()
        .map_err(spawn_error)?;
    if output.status.success() {
        Ok((
            String::from_utf8_lossy(&output.stdout).into_owned(),
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ))
    } else if String::from_utf8_lossy(&output.stderr).contains("No saved credentials") {
        Err("You are not logged in to Epic Games.".to_owned())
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

pub fn check_updates() -> Result<Vec<GameUpdate>, String> {
    let (stdout, stderr) = run_both(&["list-installed", "--check-updates", "--tsv"], &[])?;
    if stderr.contains("Login failed") {
        return Err("Could not check for updates because the Epic login failed".to_owned());
    }
    Ok(parse_updates(&stdout))
}

fn parse_tsv(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '"' if quoted => {
                if chars.peek() == Some(&'"') {
                    chars.next();
                    field.push('"');
                } else {
                    quoted = false;
                }
            }
            '"' if field.is_empty() => quoted = true,
            '\t' if !quoted => row.push(std::mem::take(&mut field)),
            '\n' if !quoted => {
                row.push(std::mem::take(&mut field));
                rows.push(std::mem::take(&mut row));
            }
            '\r' if !quoted => {}
            _ => field.push(c),
        }
    }
    if !field.is_empty() || !row.is_empty() {
        row.push(field);
        rows.push(row);
    }
    rows
}

fn parse_updates(text: &str) -> Vec<GameUpdate> {
    let mut rows = parse_tsv(text).into_iter();
    let Some(header) = rows.next() else {
        return Vec::new();
    };
    let column = |name: &str| header.iter().position(|c| c == name);
    let (Some(app_col), Some(installed_col), Some(available_col)) = (
        column("App name"),
        column("Installed version"),
        column("Available version"),
    ) else {
        return Vec::new();
    };
    let path_col = column("Install path");
    rows.filter_map(|row| {
        let app_name = row.get(app_col)?.trim().to_owned();
        let installed = row.get(installed_col)?.trim().to_owned();
        let available = row.get(available_col)?.trim().to_owned();
        if app_name.is_empty() || available.is_empty() || available == installed {
            return None;
        }
        let install_path = path_col
            .and_then(|i| row.get(i))
            .map(PathBuf::from)
            .unwrap_or_default();
        Some(GameUpdate {
            app_name,
            installed,
            available,
            install_path,
        })
    })
    .collect()
}

fn sync_args(app_name: &str, mode: SaveMode) -> Vec<&str> {
    let mut args = vec!["-y", "sync-saves", app_name, "--accept-path"];
    match mode {
        SaveMode::Both => {}
        SaveMode::DownloadOnly => args.push("--skip-upload"),
        SaveMode::UploadOnly => args.push("--skip-download"),
    }
    args
}

fn parse_save_output(log: &str) -> SaveSync {
    if log.contains("Downloading remote savegame") {
        SaveSync::Downloaded
    } else if log.contains("Uploading local savegame") {
        SaveSync::Uploaded
    } else if log.contains("is up to date") {
        SaveSync::UpToDate
    } else if log.contains("No cloud or local savegame found") {
        SaveSync::NoSaves
    } else if log.contains("unprocessed variables") || log.contains("has not been set") {
        SaveSync::NeedsPrefix
    } else {
        SaveSync::Unsupported
    }
}

pub fn sync_saves(app_name: &str, prefix: &Path, mode: SaveMode) -> Result<SaveSync, String> {
    if !prefix.join("pfx").is_dir() {
        return Ok(SaveSync::NeedsPrefix);
    }
    let prefix_text = prefix.to_string_lossy().into_owned();
    let envs = [("STEAM_COMPAT_DATA_PATH", prefix_text.as_str())];
    let (_, log) = run_both(&sync_args(app_name, mode), &envs)?;
    Ok(parse_save_output(&log))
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
    if let Some((_, rest)) = line.split_once("Reusable size:") {
        let (_, skipped) = rest.split_once(") / ")?;
        let mib: f64 = skipped.split_whitespace().next()?.parse().ok()?;
        return Some(Update::SkippedMib(mib));
    }
    None
}

fn owner_of(pid: u32) -> Option<u32> {
    let data = std::fs::read(format!("/proc/{pid}/environ")).ok()?;
    let prefix = format!("{OWNER_ENV}=");
    data.split(|b| *b == 0).find_map(|entry| {
        std::str::from_utf8(entry)
            .ok()?
            .strip_prefix(prefix.as_str())?
            .parse()
            .ok()
    })
}

fn process_running(pid: u32) -> bool {
    let Ok(stat) = std::fs::read_to_string(format!("/proc/{pid}/stat")) else {
        return false;
    };
    match stat.rsplit_once(')') {
        Some((_, rest)) => !rest.trim_start().starts_with('Z'),
        None => false,
    }
}

fn marked_processes(wanted: impl Fn(u32) -> bool) -> Vec<u32> {
    let me = std::process::id();
    let Ok(entries) = std::fs::read_dir("/proc") else {
        return Vec::new();
    };
    entries
        .filter_map(|entry| entry.ok()?.file_name().to_str()?.parse::<u32>().ok())
        .filter(|pid| *pid != me && process_running(*pid))
        .filter(|pid| owner_of(*pid).is_some_and(&wanted))
        .collect()
}

fn terminate(pids: &[u32]) {
    for pid in pids {
        unsafe {
            libc::kill(*pid as libc::pid_t, libc::SIGINT);
        }
    }
    let deadline = Instant::now() + STOP_GRACE;
    while Instant::now() < deadline && pids.iter().any(|pid| process_running(*pid)) {
        std::thread::sleep(STOP_POLL);
    }
    for pid in pids {
        if process_running(*pid) && owner_of(*pid).is_some() {
            unsafe {
                libc::kill(*pid as libc::pid_t, libc::SIGKILL);
            }
        }
    }
}

pub fn reap_orphans() -> bool {
    let me = std::process::id();
    let pids = marked_processes(|owner| owner != me && !process_running(owner));
    if pids.is_empty() {
        return false;
    }
    terminate(&pids);
    true
}

fn watch_launcher(mut pipe: impl Read, owner: u32) {
    let mut byte = [0u8; 1];
    loop {
        match pipe.read(&mut byte) {
            Ok(0) => break,
            Ok(_) => return,
            Err(e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => break,
        }
    }
    terminate(&marked_processes(|o| o == owner));
}

pub fn run_guard(owner: u32) {
    unsafe {
        libc::signal(libc::SIGHUP, libc::SIG_IGN);
        libc::signal(libc::SIGINT, libc::SIG_IGN);
    }
    watch_launcher(std::io::stdin().lock(), owner);
}

fn spawn_guard() -> Option<Child> {
    Command::new("/proc/self/exe")
        .arg(GUARD_ARG)
        .arg(std::process::id().to_string())
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .process_group(0)
        .spawn()
        .ok()
}

fn disarm_guard(mut guard: Child) {
    if let Some(mut stdin) = guard.stdin.take() {
        let _ = stdin.write_all(b"x");
    }
    let _ = guard.wait();
}

fn detach(command: &mut Command) -> &mut Command {
    unsafe {
        command.pre_exec(|| {
            libc::signal(libc::SIGINT, libc::SIG_DFL);
            Ok(())
        });
    }
    command.process_group(0)
}

fn read_record(reader: &mut impl BufRead, buf: &mut Vec<u8>) -> std::io::Result<usize> {
    let mut total = 0;
    loop {
        let available = reader.fill_buf()?;
        if available.is_empty() {
            return Ok(total);
        }
        let found = available.iter().position(|&b| b == b'\n' || b == b'\r');
        let take = found.map_or(available.len(), |i| i + 1);
        buf.extend_from_slice(&available[..take]);
        reader.consume(take);
        total += take;
        if found.is_some() {
            return Ok(total);
        }
    }
}

fn install_failure(line: &str) -> Option<&'static str> {
    if line.contains("Failed to acquire installed data lock") {
        Some(LOCK_MESSAGE)
    } else if line.contains("Installation failed after") {
        Some("The download failed. Press download again to resume it.")
    } else if line.contains("aborted via KeyboardInterrupt") {
        Some("The download was interrupted.")
    } else {
        None
    }
}

pub fn install(
    app_name: &str,
    base_path: &Path,
    update: bool,
    repair: bool,
    on_start: impl FnOnce(u32),
    mut on_update: impl FnMut(Update),
) -> Result<(), String> {
    reap_orphans();

    let guard = spawn_guard();
    let mut command = Command::new("legendary");
    command.args(["install", app_name, "--platform", "Windows"]);
    if update {
        command.arg("--update-only");
    } else {
        if !base_path.as_os_str().is_empty() {
            command.arg("--base-path").arg(base_path);
        }
        if repair {
            command.arg("--repair");
        }
    }
    command
        .args(["--skip-dlcs", "--skip-sdl", "-y"])
        .env(OWNER_ENV, std::process::id().to_string())
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped());
    let spawned = detach(&mut command).spawn();
    let mut child = match spawned {
        Ok(child) => child,
        Err(err) => {
            if let Some(guard) = guard {
                disarm_guard(guard);
            }
            return Err(spawn_error(err));
        }
    };
    on_start(child.id());

    let mut last_error: Option<String> = None;
    let mut failure: Option<&'static str> = None;
    if let Some(stderr) = child.stderr.take() {
        let mut reader = BufReader::new(stderr);
        let mut raw = Vec::new();
        loop {
            raw.clear();
            match read_record(&mut reader, &mut raw) {
                Ok(0) | Err(_) => break,
                Ok(_) => {}
            }
            let text = String::from_utf8_lossy(&raw);
            let line = text.trim();
            if let Some(update) = parse_line(line) {
                on_update(update);
            } else if let Some(message) = install_failure(line) {
                failure.get_or_insert(message);
            } else if line.contains("ERROR") || line.contains("CRITICAL") {
                last_error = Some(clean_error_line(line));
            }
        }
        let _ = std::io::copy(&mut reader, &mut std::io::sink());
    }

    let status = child
        .wait()
        .map_err(|e| format!("Could not wait for Legendary: {e}"));
    if let Some(guard) = guard {
        disarm_guard(guard);
    }
    let status = status?;

    if let Some(message) = failure {
        return Err(message.to_owned());
    }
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
        assert_eq!(
            parse_line("[cli] INFO: Reusable size: 12.50 MiB (chunks) / 40960.25 MiB (unchanged / skipped)"),
            Some(Update::SkippedMib(40960.25))
        );
        assert_eq!(
            parse_line("[cli] INFO: Reusable size: 0.00 MiB (chunks) / 0.00 MiB (unchanged / skipped)"),
            Some(Update::SkippedMib(0.0))
        );
        assert_eq!(parse_line("[cli] INFO: Reusable size: garbage"), None);
        assert_eq!(parse_line("[DLManager] INFO:  + Disk\t- 0.00 MiB/s (write) / 0.00 MiB/s (read)"), None);
        assert_eq!(parse_line("[Core] INFO: Parsing game manifest..."), None);
    }

    #[test]
    fn finds_games_with_an_update() {
        let tsv = "App name\tApp title\tInstalled version\tAvailable version\tUpdate available\tInstall size\tInstall path\tPlatform\n\
                   Parakeet\tHyper Light Drifter\t1.0\t1.1\tTrue\t100\t/games/HLD\tWindows\n\
                   Kinglet\t\"Say \"\"Hi\"\"\"\t2.0\t2.0\tFalse\t200\t/games/Kinglet\tWindows\n";
        let updates = parse_updates(tsv);
        assert_eq!(
            updates,
            vec![GameUpdate {
                app_name: "Parakeet".into(),
                installed: "1.0".into(),
                available: "1.1".into(),
                install_path: PathBuf::from("/games/HLD"),
            }]
        );
        assert!(parse_updates("").is_empty());
        assert!(parse_updates("nothing useful here\n").is_empty());
    }

    #[test]
    fn tsv_keeps_quoted_tabs_and_quotes() {
        let rows = parse_tsv("a\t\"b\tc\"\t\"d\"\"e\"\nx\ty\n");
        assert_eq!(rows[0], ["a", "b\tc", "d\"e"]);
        assert_eq!(rows[1], ["x", "y"]);
    }

    #[test]
    fn builds_the_save_sync_arguments() {
        assert_eq!(
            sync_args("Kinglet", SaveMode::Both),
            ["-y", "sync-saves", "Kinglet", "--accept-path"]
        );
        assert_eq!(
            sync_args("Kinglet", SaveMode::DownloadOnly).last(),
            Some(&"--skip-upload")
        );
        assert_eq!(
            sync_args("Kinglet", SaveMode::UploadOnly).last(),
            Some(&"--skip-download")
        );
    }

    #[test]
    fn reads_the_save_sync_result() {
        let log = |line: &str| format!("[cli] INFO: Got 1 remote save game(s)\n[cli] INFO: {line}\n");
        assert_eq!(parse_save_output(&log("Downloading remote savegame...")), SaveSync::Downloaded);
        assert_eq!(parse_save_output(&log("Uploading local savegame...")), SaveSync::Uploaded);
        assert_eq!(
            parse_save_output(&log("Save game for \"X\" is up to date, skipping...")),
            SaveSync::UpToDate
        );
        assert_eq!(parse_save_output(&log("No cloud or local savegame found.")), SaveSync::NoSaves);
        assert_eq!(
            parse_save_output(&log("Path contains unprocessed variables, please enter the correct path manually.")),
            SaveSync::NeedsPrefix
        );
        assert_eq!(
            parse_save_output("[cli] INFO: Got 0 remote save game(s)\n"),
            SaveSync::Unsupported
        );
    }

    #[test]
    fn sync_without_a_prefix_does_not_call_legendary() {
        let missing = std::env::temp_dir().join(format!("ggl-no-prefix-{}", std::process::id()));
        assert_eq!(
            sync_saves("Kinglet", &missing, SaveMode::Both),
            Ok(SaveSync::NeedsPrefix)
        );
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

    #[test]
    fn spots_installs_that_legendary_reports_as_success() {
        let lock = "[cli] CRITICAL: Failed to acquire installed data lock, only one instance of \
                    Legendary may install/import/move applications at a time.";
        assert_eq!(install_failure(lock), Some(LOCK_MESSAGE));
        assert!(install_failure("[cli] INFO: Installation failed after 3.20 seconds.").is_some());
        assert!(
            install_failure("[cli] INFO: Command was aborted via KeyboardInterrupt, cleaning up...")
                .is_some()
        );
        assert_eq!(install_failure("[cli] INFO: Finished installation process in 12.50 seconds."), None);
    }

    fn sleeper(owner: u32) -> std::process::Child {
        let child = Command::new("sleep")
            .arg("60")
            .env(OWNER_ENV, owner.to_string())
            .spawn()
            .expect("sleep starts");
        for _ in 0..200 {
            if owner_of(child.id()) == Some(owner) {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        child
    }

    #[test]
    fn stops_downloads_left_by_a_dead_launcher() {
        let mut gone = Command::new("true").spawn().expect("true starts");
        let dead_owner = gone.id();
        gone.wait().expect("true ends");
        let mut orphan = sleeper(dead_owner);
        assert!(reap_orphans());
        let status = orphan.wait().expect("orphan ends");
        assert!(!status.success());
    }

    #[test]
    fn keeps_downloads_of_a_live_launcher() {
        let mut mine = sleeper(std::process::id());
        let before = marked_processes(|owner| owner == std::process::id());
        assert!(before.contains(&mine.id()));
        let _ = reap_orphans();
        assert!(process_running(mine.id()));
        let _ = mine.kill();
        let _ = mine.wait();
    }

    #[test]
    fn guard_stops_downloads_when_the_pipe_closes() {
        use std::os::unix::net::UnixStream;
        let owner = 999_999_999;
        let mut download = sleeper(owner);
        let (reader, writer) = UnixStream::pair().expect("socket pair");
        drop(writer);
        watch_launcher(reader, owner);
        assert!(!download.wait().expect("download ends").success());
    }

    #[test]
    fn guard_leaves_downloads_alone_when_disarmed() {
        use std::os::unix::net::UnixStream;
        let owner = 999_999_998;
        let mut download = sleeper(owner);
        let (reader, mut writer) = UnixStream::pair().expect("socket pair");
        writer.write_all(b"x").expect("disarm");
        watch_launcher(reader, owner);
        assert!(process_running(download.id()));
        let _ = download.kill();
        let _ = download.wait();
    }

    #[test]
    fn downloads_still_stop_when_the_launcher_ignores_sigint() {
        let previous = unsafe { libc::signal(libc::SIGINT, libc::SIG_IGN) };
        let mut command = Command::new("sleep");
        command.arg("60");
        let spawned = detach(&mut command).spawn();
        unsafe {
            libc::signal(libc::SIGINT, previous);
        }
        let mut child = spawned.expect("sleep starts");
        stop(child.id());
        let status = child.wait().expect("sleep ends");
        assert!(!status.success());
    }
}
