use std::cmp::Ordering;
use std::collections::BTreeMap;
use std::fs::{self, File};
use std::io::Write;
use std::os::unix::fs::PermissionsExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::Duration;

use gtk4::glib;

use crate::model::{self, Game, GameKind};

#[derive(Debug, Clone)]
pub struct ProtonInstall {
    pub name: String,
    pub dir: PathBuf,
}

const MARKER: &str = "GLASSVEIL_GAME_ID";

const WINE_HELPERS: [&str; 9] = [
    "wineserver",
    "services.exe",
    "winedevice.exe",
    "plugplay.exe",
    "svchost.exe",
    "rpcss.exe",
    "explorer.exe",
    "conhost.exe",
    "steam.exe",
];

pub enum Event {
    Exited {
        game_id: String,
        game_name: String,
        started: i64,
        secs: u64,
        code: Option<i32>,
        log: PathBuf,
    },
}

fn steam_roots() -> Vec<PathBuf> {
    let home = glib::home_dir();
    vec![
        home.join(".local/share/Steam"),
        home.join(".steam/steam"),
        home.join(".steam/root"),
        home.join(".var/app/com.valvesoftware.Steam/data/Steam"),
    ]
}

fn steam_client_path() -> PathBuf {
    steam_roots()
        .into_iter()
        .find(|root| root.is_dir())
        .unwrap_or_else(|| {
            let fallback = model::tools_root();
            let _ = fs::create_dir_all(&fallback);
            fallback
        })
}

fn chunks(text: &str) -> Vec<(bool, String)> {
    let mut out: Vec<(bool, String)> = Vec::new();
    for c in text.chars() {
        let is_digit = c.is_ascii_digit();
        match out.last_mut() {
            Some((kind, chunk)) if *kind == is_digit => chunk.push(c),
            _ => out.push((is_digit, c.to_string())),
        }
    }
    out
}

pub fn natural_cmp(a: &str, b: &str) -> Ordering {
    let (ca, cb) = (chunks(a), chunks(b));
    for (x, y) in ca.iter().zip(cb.iter()) {
        let ord = if x.0 && y.0 {
            let nx = x.1.parse::<u64>().unwrap_or(0);
            let ny = y.1.parse::<u64>().unwrap_or(0);
            nx.cmp(&ny)
        } else {
            x.1.to_lowercase().cmp(&y.1.to_lowercase())
        };
        if ord != Ordering::Equal {
            return ord;
        }
    }
    ca.len().cmp(&cb.len())
}

pub fn find_protons() -> Vec<ProtonInstall> {
    let tools = model::tools_root();
    let _ = fs::create_dir_all(&tools);
    let mut dirs: Vec<PathBuf> = vec![tools];
    for root in steam_roots() {
        dirs.push(root.join("compatibilitytools.d"));
        dirs.push(root.join("steamapps/common"));
    }
    dirs.push(PathBuf::from("/usr/share/steam/compatibilitytools.d"));

    let mut found: BTreeMap<String, PathBuf> = BTreeMap::new();
    for base in dirs {
        let Ok(entries) = fs::read_dir(&base) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.join("proton").is_file() {
                let name = entry.file_name().to_string_lossy().into_owned();
                found.entry(name).or_insert(path);
            }
        }
    }
    let mut list: Vec<ProtonInstall> = found
        .into_iter()
        .map(|(name, dir)| ProtonInstall { name, dir })
        .collect();
    list.sort_by(|a, b| natural_cmp(&a.name, &b.name));
    list
}

pub fn pick_proton<'a>(
    list: &'a [ProtonInstall],
    wanted: &str,
    default: &str,
) -> Result<&'a ProtonInstall, String> {
    if !wanted.is_empty() {
        return list
            .iter()
            .find(|p| p.name == wanted)
            .ok_or_else(|| format!("Proton \"{wanted}\" is not installed."));
    }
    if !default.is_empty()
        && let Some(found) = list.iter().find(|p| p.name == default) {
            return Ok(found);
        }
    list.last()
        .ok_or_else(|| "No Proton installation found.".to_string())
}

fn is_env_assignment(token: &str) -> bool {
    match token.split_once('=') {
        Some((key, _)) => {
            let mut chars = key.chars();
            matches!(chars.next(), Some(c) if c.is_ascii_alphabetic() || c == '_')
                && chars.all(|c| c.is_ascii_alphanumeric() || c == '_')
        }
        None => false,
    }
}

pub fn parse_extra(input: &str) -> Result<(Vec<(String, String)>, Vec<String>), String> {
    let tokens = shell_words::split(input).map_err(|e| e.to_string())?;
    let mut vars = Vec::new();
    let mut prefix = Vec::new();
    for token in tokens {
        if prefix.is_empty() && is_env_assignment(&token) {
            if let Some((key, value)) = token.split_once('=') {
                vars.push((key.to_owned(), value.to_owned()));
            }
        } else {
            prefix.push(token);
        }
    }
    Ok((vars, prefix))
}

fn tweak_vars(game: &Game) -> Vec<(String, String)> {
    if game.kind != GameKind::Windows {
        return Vec::new();
    }
    let wayland = match game.display.as_str() {
        "wayland" => Some("1"),
        "xwayland" => Some("0"),
        _ => None,
    };
    [
        ("PROTON_ENABLE_WAYLAND", wayland),
        ("PROTON_HUD", game.hud.then_some("2")),
        ("PROTON_USE_WINED3D", game.wined3d.then_some("1")),
        ("PROTON_LOG", game.proton_log.then_some("1")),
    ]
    .into_iter()
    .filter_map(|(key, value)| value.map(|v| (key.to_owned(), v.to_owned())))
    .collect()
}

fn with_wrappers(game: &Game, prefix: Vec<String>) -> Vec<String> {
    let mut argv: Vec<String> = [(game.gamemode, "gamemoderun"), (game.mangohud, "mangohud")]
        .into_iter()
        .filter(|(enabled, program)| {
            *enabled
                && !prefix.iter().any(|token| token == program)
                && glib::find_program_in_path(program).is_some()
        })
        .map(|(_, program)| program.to_owned())
        .collect();
    argv.extend(prefix);
    argv
}

fn legacy_prefixes(game_id: &str) -> Vec<PathBuf> {
    if model::prefix_path(game_id).is_none() {
        return Vec::new();
    }
    let suffix = format!("-{game_id}");
    let Ok(entries) = fs::read_dir(model::legacy_prefix_root()) else {
        return Vec::new();
    };
    entries
        .flatten()
        .filter(|entry| entry.file_name().to_string_lossy().ends_with(&suffix))
        .map(|entry| entry.path())
        .collect()
}

fn migrate_legacy_prefix(game_id: &str, target: &Path) {
    if target.exists() {
        return;
    }
    if let Some(parent) = target.parent() {
        let _ = fs::create_dir_all(parent);
    }
    for old in legacy_prefixes(game_id) {
        if fs::rename(&old, target).is_ok() {
            return;
        }
    }
}

pub fn remove_prefix(game_id: &str) {
    let Some(path) = model::prefix_path(game_id) else {
        return;
    };
    let _ = fs::remove_dir_all(path);
    for old in legacy_prefixes(game_id) {
        let _ = fs::remove_dir_all(old);
    }
}

fn windows_runtime(
    game: &Game,
    protons: &[ProtonInstall],
    default_proton: &str,
) -> Result<(String, Vec<(String, String)>), String> {
    let proton = pick_proton(protons, &game.proton, default_proton)?;
    let data = model::prefix_path(&game.id).ok_or("This game has an invalid id.")?;
    migrate_legacy_prefix(&game.id, &data);
    fs::create_dir_all(&data).map_err(|e| format!("Cannot create Wine prefix: {e}"))?;
    let envs = vec![
        (
            "STEAM_COMPAT_DATA_PATH".to_owned(),
            data.to_string_lossy().into_owned(),
        ),
        (
            "STEAM_COMPAT_CLIENT_INSTALL_PATH".to_owned(),
            steam_client_path().to_string_lossy().into_owned(),
        ),
        (
            "PROTON_LOG_DIR".to_owned(),
            model::log_dir().to_string_lossy().into_owned(),
        ),
    ];
    Ok((proton.dir.join("proton").to_string_lossy().into_owned(), envs))
}

fn open_log(path: &Path, argv: &[String]) -> (Stdio, Stdio) {
    let _ = fs::create_dir_all(model::log_dir());
    match File::create(path) {
        Ok(mut file) => {
            let _ = writeln!(file, "$ {}", shell_words::join(argv));
            match file.try_clone() {
                Ok(copy) => (Stdio::from(file), Stdio::from(copy)),
                Err(_) => (Stdio::from(file), Stdio::null()),
            }
        }
        Err(_) => (Stdio::null(), Stdio::null()),
    }
}

pub fn launch(
    game: &Game,
    protons: &[ProtonInstall],
    default_proton: &str,
    tx: async_channel::Sender<Event>,
) -> Result<i64, String> {
    let exe = Path::new(&game.exe);
    if !exe.is_absolute() {
        return Err("Use the full path of the executable.".into());
    }
    if !exe.is_file() {
        return Err(format!("Executable not found: {}", game.exe));
    }
    let (user_vars, prefix) =
        parse_extra(&game.extra).map_err(|e| format!("Invalid command line: {e}"))?;

    let mut argv = with_wrappers(game, prefix);
    let mut envs = tweak_vars(game);

    match game.kind {
        GameKind::Windows => {
            let (proton, prefix_envs) = windows_runtime(game, protons, default_proton)?;
            argv.push(proton);
            argv.push("run".into());
            argv.push(game.exe.clone());
            envs.extend(prefix_envs);
        }
        GameKind::Native => {
            let mode = exe
                .metadata()
                .map_err(|e| format!("Cannot read the file: {e}"))?
                .permissions()
                .mode();
            if mode & 0o111 == 0 {
                return Err("The file is not executable. Run chmod +x on it first.".into());
            }
            argv.push(game.exe.clone());
        }
    }
    envs.extend(user_vars);
    envs.push((MARKER.into(), game.id.clone()));

    let log_path = model::log_path(&game.id);
    let (out, err) = open_log(&log_path, &argv);

    let mut command = Command::new(&argv[0]);
    command
        .args(&argv[1..])
        .envs(envs)
        .current_dir(exe.parent().unwrap_or(Path::new("/")))
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err)
        .process_group(0);

    let child = command
        .spawn()
        .map_err(|e| format!("Failed to start: {e}"))?;
    let started = model::now_unix();
    watch(
        game.id.clone(),
        game.name.clone(),
        started,
        Some(child),
        log_path,
        tx,
    );
    Ok(started)
}

pub fn run_in_prefix(
    game: &Game,
    exe: &str,
    protons: &[ProtonInstall],
    default_proton: &str,
) -> Result<(), String> {
    if game.kind != GameKind::Windows {
        return Err("Only Windows games have a Wine prefix.".into());
    }
    let target = Path::new(exe);
    if !target.is_absolute() {
        return Err("Use the full path of the executable.".into());
    }
    if !target.is_file() {
        return Err(format!("File not found: {exe}"));
    }
    let (user_vars, _command_prefix) =
        parse_extra(&game.extra).map_err(|e| format!("Invalid command line: {e}"))?;
    let (proton, mut envs) = windows_runtime(game, protons, default_proton)?;
    envs.extend(tweak_vars(game));
    envs.extend(user_vars);

    let argv = vec![proton, "run".to_owned(), exe.to_owned()];
    let log_path = model::log_dir().join(format!("{}-prefix-exe.log", game.id));
    let (out, err) = open_log(&log_path, &argv);

    let mut child = Command::new(&argv[0])
        .args(&argv[1..])
        .envs(envs)
        .current_dir(target.parent().unwrap_or(Path::new("/")))
        .stdin(Stdio::null())
        .stdout(out)
        .stderr(err)
        .process_group(0)
        .spawn()
        .map_err(|e| format!("Failed to start: {e}"))?;
    std::thread::spawn(move || {
        let _ = child.wait();
    });
    Ok(())
}

fn is_wine_helper(pid: u32) -> bool {
    let Ok(comm) = fs::read_to_string(format!("/proc/{pid}/comm")) else {
        return false;
    };
    let comm = comm.trim().to_lowercase();
    WINE_HELPERS.iter().any(|helper| comm == *helper)
}

fn marked_processes(game_id: &str, include_helpers: bool) -> Vec<u32> {
    let needle = format!("{MARKER}={game_id}");
    let me = std::process::id();
    let Ok(entries) = fs::read_dir("/proc") else {
        return Vec::new();
    };
    let mut found = Vec::new();
    for entry in entries.flatten() {
        let Some(pid) = entry.file_name().to_str().and_then(|n| n.parse::<u32>().ok()) else {
            continue;
        };
        if pid == me {
            continue;
        }
        let Ok(environ) = fs::read(format!("/proc/{pid}/environ")) else {
            continue;
        };
        if !environ.split(|b| *b == 0).any(|var| var == needle.as_bytes()) {
            continue;
        }
        if include_helpers || !is_wine_helper(pid) {
            found.push(pid);
        }
    }
    found
}

pub fn is_running(game_id: &str) -> bool {
    !marked_processes(game_id, false).is_empty()
}

pub fn stop(game_id: &str) {
    let initial = marked_processes(game_id, true);
    for pid in &initial {
        unsafe {
            libc::kill(*pid as libc::pid_t, libc::SIGTERM);
        }
    }
    let id = game_id.to_owned();
    std::thread::spawn(move || {
        std::thread::sleep(Duration::from_secs(5));
        for pid in marked_processes(&id, true) {
            if initial.contains(&pid) {
                unsafe {
                    libc::kill(pid as libc::pid_t, libc::SIGKILL);
                }
            }
        }
    });
}

pub fn notify_shell(action: &str, game_id: &str) {
    let _ = Command::new("qs")
        .args(["ipc", "call", "gamemode", action, game_id])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status();
}

pub fn watch(
    game_id: String,
    game_name: String,
    started: i64,
    mut child: Option<Child>,
    log: PathBuf,
    tx: async_channel::Sender<Event>,
) {
    std::thread::spawn(move || {
        notify_shell("started", &game_id);
        let mut code = None;
        let mut last_alive = model::now_unix();
        let mut quiet_polls = 0;
        loop {
            let mut alive = false;
            if let Some(c) = child.as_mut() {
                match c.try_wait() {
                    Ok(None) => alive = true,
                    Ok(Some(status)) => {
                        code = status.code();
                        child = None;
                    }
                    Err(_) => child = None,
                }
            }
            if alive || is_running(&game_id) {
                quiet_polls = 0;
                last_alive = model::now_unix();
            } else {
                quiet_polls += 1;
                if quiet_polls >= 2 {
                    break;
                }
            }
            std::thread::sleep(Duration::from_secs(1));
        }
        notify_shell("stopped", &game_id);
        let _ = tx.send_blocking(Event::Exited {
            game_id,
            game_name,
            started,
            secs: (last_alive - started).max(0) as u64,
            code,
            log,
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn installs(names: &[&str]) -> Vec<ProtonInstall> {
        names
            .iter()
            .map(|n| ProtonInstall {
                name: (*n).into(),
                dir: PathBuf::from(format!("/p/{n}")),
            })
            .collect()
    }

    #[test]
    fn parses_dll_override_with_quotes() {
        let (vars, prefix) = parse_extra(r#"WINEDLLOVERRIDES="dinput8=n,b""#).unwrap();
        assert_eq!(vars, vec![("WINEDLLOVERRIDES".into(), "dinput8=n,b".into())]);
        assert!(prefix.is_empty());
    }

    #[test]
    fn splits_env_and_prefix() {
        let (vars, prefix) =
            parse_extra(r#"A=1 WINEDLLOVERRIDES="dinput8=n,b" gamemoderun mangohud"#).unwrap();
        assert_eq!(vars.len(), 2);
        assert_eq!(prefix, vec!["gamemoderun", "mangohud"]);
    }

    #[test]
    fn rejects_unbalanced_quotes() {
        assert!(parse_extra(r#"A="oops"#).is_err());
    }

    #[test]
    fn natural_order_handles_versions() {
        assert_eq!(natural_cmp("GE-Proton10-9", "GE-Proton10-10"), Ordering::Less);
        assert_eq!(natural_cmp("Proton 9.0", "Proton 10.0"), Ordering::Less);
        assert_eq!(natural_cmp("a", "a"), Ordering::Equal);
    }

    #[test]
    fn proton_choice_priority() {
        let list = installs(&["GE-Proton9-1", "GE-Proton10-2"]);
        assert_eq!(pick_proton(&list, "GE-Proton9-1", "").unwrap().name, "GE-Proton9-1");
        assert_eq!(pick_proton(&list, "", "GE-Proton9-1").unwrap().name, "GE-Proton9-1");
        assert_eq!(pick_proton(&list, "", "").unwrap().name, "GE-Proton10-2");
        assert!(pick_proton(&list, "Missing", "").is_err());
        assert!(pick_proton(&[], "", "").is_err());
    }
}
