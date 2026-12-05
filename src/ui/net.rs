use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gtk4::glib;

use super::App;
use crate::artwork;
use crate::epic::{self, EpicGame, InstalledEpic, Update};
use crate::model::{self, Game, GameKind};

pub enum NetEvent {
    EpicStatus(Result<Option<String>, String>),
    EpicLogin(Result<Option<String>, String>),
    EpicLogout(Result<(), String>),
    EpicLibrary(Result<Vec<EpicGame>, String>),
    EpicLaunchArgs {
        game_id: String,
        result: Result<Vec<String>, String>,
    },
    DownloadStarted {
        app_name: String,
        pid: u32,
    },
    DownloadUpdate {
        app_name: String,
        update: Update,
    },
    DownloadFinished {
        app_name: String,
        result: Result<(), String>,
    },
    EpicInstalled {
        app_name: String,
        result: Result<Option<InstalledEpic>, String>,
    },
    Artwork {
        id: String,
        cover: Option<String>,
        background: Option<String>,
        complete: bool,
    },
}

#[derive(Debug, Clone, PartialEq)]
pub enum EpicState {
    Unknown,
    Checking,
    LoggedOut,
    LoggedIn(String),
    Unavailable(String),
}

#[derive(Debug, Clone, PartialEq)]
pub enum DlStatus {
    Queued,
    Running,
    Done,
    Failed(String),
    Cancelled,
}

#[derive(Debug, Clone)]
pub struct Download {
    pub app_name: String,
    pub title: String,
    pub status: DlStatus,
    pub percent: f64,
    pub eta: String,
    pub speed: String,
    pub size_mib: f64,
    pub pid: Option<u32>,
    pub cancel_requested: bool,
    pub base_path: PathBuf,
}

impl Download {
    fn new(app_name: &str, title: &str, base_path: PathBuf) -> Self {
        Self {
            app_name: app_name.to_owned(),
            title: title.to_owned(),
            status: DlStatus::Queued,
            percent: 0.0,
            eta: String::new(),
            speed: String::new(),
            size_mib: 0.0,
            pid: None,
            cancel_requested: false,
            base_path,
        }
    }

    pub fn is_active(&self) -> bool {
        matches!(self.status, DlStatus::Queued | DlStatus::Running)
    }
}

struct ArtJob {
    id: String,
    name: String,
    want_cover: bool,
    want_background: bool,
    cover_urls: Vec<String>,
    background_urls: Vec<String>,
}

fn fmt_mib(mib: f64) -> String {
    if mib >= 1024.0 {
        format!("{:.1} GiB", mib / 1024.0)
    } else {
        format!("{mib:.0} MiB")
    }
}

pub fn download_detail(dl: &Download) -> String {
    match &dl.status {
        DlStatus::Queued => "Waiting in the queue".to_owned(),
        DlStatus::Running if dl.cancel_requested => "Stopping...".to_owned(),
        DlStatus::Running => {
            let mut parts = vec![format!("{:.1}%", dl.percent)];
            if !dl.speed.is_empty() {
                parts.push(dl.speed.clone());
            }
            if !dl.eta.is_empty() && dl.percent > 0.0 {
                parts.push(format!("ETA {}", dl.eta));
            }
            if dl.size_mib > 0.0 {
                parts.push(fmt_mib(dl.size_mib));
            }
            parts.join(" · ")
        }
        DlStatus::Done => "Installed, ready to play".to_owned(),
        DlStatus::Failed(message) => format!("Failed: {message}"),
        DlStatus::Cancelled => "Cancelled".to_owned(),
    }
}

fn same_dir(a: &Path, b: &Path) -> bool {
    let a = std::fs::canonicalize(a).unwrap_or_else(|_| a.to_path_buf());
    let b = std::fs::canonicalize(b).unwrap_or_else(|_| b.to_path_buf());
    a == b
}

fn release_old_install(app_name: &str, base: &Path) -> Result<(), String> {
    let list = epic::installed().unwrap_or_default();
    let Some(old) = list.into_iter().find(|g| g.app_name == app_name) else {
        return Ok(());
    };
    let already_there = old
        .install_path
        .parent()
        .is_some_and(|parent| same_dir(parent, base));
    if already_there {
        return Ok(());
    }
    epic::uninstall(app_name)
}

fn path_text(path: PathBuf) -> String {
    path.to_string_lossy().into_owned()
}

impl App {
    pub fn handle_net(self: &Rc<Self>, event: NetEvent) {
        match event {
            NetEvent::EpicStatus(result) => {
                let state = match result {
                    Ok(Some(name)) => EpicState::LoggedIn(name),
                    Ok(None) => EpicState::LoggedOut,
                    Err(message) => EpicState::Unavailable(message),
                };
                let logged_in = matches!(state, EpicState::LoggedIn(_));
                *self.epic_state.borrow_mut() = state;
                if !logged_in {
                    self.forget_uninstalled_epic();
                }
                self.refresh_epic_views();
                if logged_in {
                    self.epic_sync();
                }
            }
            NetEvent::EpicLogin(result) => {
                self.set_epic_work("");
                match result {
                    Ok(Some(name)) => {
                        self.toast(&format!("Signed in to Epic Games as {name}."));
                        *self.epic_state.borrow_mut() = EpicState::LoggedIn(name);
                        self.refresh_epic_views();
                        self.epic_sync();
                    }
                    Ok(None) => {
                        *self.epic_state.borrow_mut() = EpicState::LoggedOut;
                        self.toast("The Epic login did not finish. Try again.");
                        self.refresh_epic_views();
                    }
                    Err(message) => {
                        self.toast(&message);
                        if message == epic::NOT_INSTALLED {
                            *self.epic_state.borrow_mut() = EpicState::Unavailable(message);
                        }
                        self.refresh_epic_views();
                    }
                }
            }
            NetEvent::EpicLogout(result) => {
                self.set_epic_work("");
                match result {
                    Ok(()) => {
                        *self.epic_state.borrow_mut() = EpicState::LoggedOut;
                        self.epic_library.borrow_mut().clear();
                        self.forget_uninstalled_epic();
                        self.toast("Signed out of Epic Games.");
                    }
                    Err(message) => self.toast(&message),
                }
                self.refresh_epic_views();
            }
            NetEvent::EpicLibrary(result) => {
                self.set_epic_work("");
                match result {
                    Ok(games) => self.apply_epic_library(games),
                    Err(message) => {
                        self.toast(&message);
                        self.refresh_epic_views();
                    }
                }
            }
            NetEvent::DownloadStarted { app_name, pid } => {
                let stop_now = {
                    let mut downloads = self.downloads.borrow_mut();
                    match downloads.iter_mut().find(|d| d.app_name == app_name) {
                        Some(dl) => {
                            dl.pid = Some(pid);
                            dl.cancel_requested
                        }
                        None => false,
                    }
                };
                if stop_now {
                    epic::stop(pid);
                }
            }
            NetEvent::DownloadUpdate { app_name, update } => {
                {
                    let mut downloads = self.downloads.borrow_mut();
                    let Some(dl) = downloads.iter_mut().find(|d| d.app_name == app_name) else {
                        return;
                    };
                    match update {
                        Update::Progress { percent, eta } => {
                            dl.percent = percent;
                            dl.eta = eta;
                        }
                        Update::Speed(speed) => dl.speed = speed,
                        Update::SizeMib(mib) => dl.size_mib = mib,
                    }
                }
                self.update_download_row(&app_name);
                let selected_is_it = self
                    .selected_game()
                    .is_some_and(|g| g.epic_app == app_name);
                if selected_is_it {
                    self.update_info();
                }
            }
            NetEvent::DownloadFinished { app_name, result } => {
                let mut finished = false;
                let mut failure = None;
                {
                    let mut downloads = self.downloads.borrow_mut();
                    if let Some(dl) = downloads.iter_mut().find(|d| d.app_name == app_name) {
                        dl.pid = None;
                        if dl.cancel_requested {
                            dl.status = DlStatus::Cancelled;
                        } else {
                            match &result {
                                Ok(()) => {
                                    dl.percent = 100.0;
                                    dl.status = DlStatus::Done;
                                    finished = true;
                                }
                                Err(message) => {
                                    dl.status = DlStatus::Failed(message.clone());
                                    failure = Some(format!("{}: {message}", dl.title));
                                }
                            }
                        }
                    }
                }
                if finished {
                    self.link_epic_install(&app_name);
                }
                if let Some(message) = failure {
                    self.toast(&message);
                }
                self.after_download_change();
                self.start_next_download();
            }
            NetEvent::EpicLaunchArgs { game_id, result } => {
                self.epic_launch_ready(&game_id, result);
            }
            NetEvent::EpicInstalled { app_name, result } => match result {
                Ok(Some(installed)) => self.set_epic_exe(&app_name, &installed),
                Ok(None) => self.toast("The download finished, but Legendary does not list the game."),
                Err(message) => self.toast(&message),
            },
            NetEvent::Artwork {
                id,
                cover,
                background,
                complete,
            } => self.apply_artwork(&id, cover, background, complete),
        }
    }

    pub fn epic_working(&self) -> String {
        self.epic_work.borrow().clone()
    }

    pub fn download_for(&self, app_name: &str) -> Option<Download> {
        self.downloads
            .borrow()
            .iter()
            .find(|d| d.app_name == app_name && d.is_active())
            .cloned()
    }

    pub fn download_active(&self, app_name: &str) -> bool {
        self.download_for(app_name).is_some()
    }

    fn set_epic_work(self: &Rc<Self>, text: &str) {
        *self.epic_work.borrow_mut() = text.to_owned();
        self.refresh_epic_views();
    }

    pub fn refresh_epic_views(self: &Rc<Self>) {
        self.rebuild_profile();
        self.rebuild_downloads();
    }

    fn forget_uninstalled_epic(self: &Rc<Self>) {
        let changed = {
            let mut st = self.state.borrow_mut();
            let changed = st.library.drop_uninstalled_epic();
            if changed {
                let _ = st.library.save();
            }
            changed
        };
        if changed {
            self.refresh_shelf();
        }
    }

    pub fn ensure_epic_status(self: &Rc<Self>) {
        if *self.epic_state.borrow() != EpicState::Unknown {
            return;
        }
        *self.epic_state.borrow_mut() = EpicState::Checking;
        let net = self.net.clone();
        std::thread::spawn(move || {
            let _ = net.send_blocking(NetEvent::EpicStatus(epic::account()));
        });
    }

    pub fn epic_login(self: &Rc<Self>, input: &str) {
        if !self.epic_working().is_empty() {
            return;
        }
        self.set_epic_work("Signing in...");
        let net = self.net.clone();
        let input = input.to_owned();
        std::thread::spawn(move || {
            let result = epic::login(&input).and_then(|()| epic::account());
            let _ = net.send_blocking(NetEvent::EpicLogin(result));
        });
    }

    pub fn epic_logout(self: &Rc<Self>) {
        if !self.epic_working().is_empty() {
            return;
        }
        self.set_epic_work("Signing out...");
        let net = self.net.clone();
        std::thread::spawn(move || {
            let _ = net.send_blocking(NetEvent::EpicLogout(epic::logout()));
        });
    }

    pub fn epic_sync(self: &Rc<Self>) {
        if !self.epic_working().is_empty() {
            return;
        }
        if !matches!(*self.epic_state.borrow(), EpicState::LoggedIn(_)) {
            return;
        }
        self.set_epic_work("Syncing your Epic library...");
        let net = self.net.clone();
        std::thread::spawn(move || {
            let _ = net.send_blocking(NetEvent::EpicLibrary(epic::library()));
        });
    }

    fn apply_epic_library(self: &Rc<Self>, games: Vec<EpicGame>) {
        let owned: Vec<(String, String)> = games
            .iter()
            .map(|g| (g.app_name.clone(), g.title.clone()))
            .collect();
        *self.epic_library.borrow_mut() = games;
        let added = {
            let mut st = self.state.borrow_mut();
            let added = st.library.sync_epic(&owned);
            let _ = st.library.save();
            added
        };
        self.refresh_shelf();
        self.refresh_epic_views();
        if !added.is_empty() {
            self.toast(&format!("{} Epic games added to your library.", added.len()));
        }
        self.autofill_missing_artwork();
    }

    pub fn epic_install(self: &Rc<Self>, app_name: &str, title: &str) {
        super::install_dialog::open(self, app_name, title);
    }

    pub fn epic_install_to(self: &Rc<Self>, app_name: &str, title: &str, base: PathBuf) {
        {
            let mut downloads = self.downloads.borrow_mut();
            if downloads.iter().any(|d| d.app_name == app_name && d.is_active()) {
                drop(downloads);
                self.toast(&format!("{title} is already downloading."));
                return;
            }
            downloads.retain(|d| d.app_name != app_name);
            downloads.push(Download::new(app_name, title, base));
        }
        self.toast(&format!("Downloading {title}..."));
        self.after_download_change();
        self.start_next_download();
    }

    pub fn cancel_download(self: &Rc<Self>, app_name: &str) {
        let pid = {
            let mut downloads = self.downloads.borrow_mut();
            let Some(index) = downloads.iter().position(|d| d.app_name == app_name) else {
                return;
            };
            let status = downloads[index].status.clone();
            match status {
                DlStatus::Queued => {
                    downloads.remove(index);
                    None
                }
                DlStatus::Running => {
                    downloads[index].cancel_requested = true;
                    downloads[index].pid
                }
                _ => None,
            }
        };
        if let Some(pid) = pid {
            epic::stop(pid);
        }
        self.after_download_change();
    }

    pub fn dismiss_download(self: &Rc<Self>, app_name: &str) {
        self.downloads
            .borrow_mut()
            .retain(|d| !(d.app_name == app_name && !d.is_active()));
        self.rebuild_downloads();
    }

    fn after_download_change(self: &Rc<Self>) {
        self.rebuild_downloads();
        self.refresh_shelf();
    }

    fn start_next_download(self: &Rc<Self>) {
        let (app_name, base) = {
            let mut downloads = self.downloads.borrow_mut();
            if downloads.iter().any(|d| d.status == DlStatus::Running) {
                return;
            }
            let Some(next) = downloads.iter_mut().find(|d| d.status == DlStatus::Queued) else {
                return;
            };
            next.status = DlStatus::Running;
            (next.app_name.clone(), next.base_path.clone())
        };
        self.after_download_change();

        let net = self.net.clone();
        std::thread::spawn(move || {
            let prepared = std::fs::create_dir_all(&base)
                .map_err(|e| format!("Could not use {}: {e}", base.display()))
                .and_then(|()| release_old_install(&app_name, &base));
            let result = match prepared {
                Ok(()) => epic::install(
                    &app_name,
                    &base,
                    |pid| {
                        let _ = net.send_blocking(NetEvent::DownloadStarted {
                            app_name: app_name.clone(),
                            pid,
                        });
                    },
                    |update| {
                        let _ = net.send_blocking(NetEvent::DownloadUpdate {
                            app_name: app_name.clone(),
                            update,
                        });
                    },
                ),
                Err(message) => Err(message),
            };
            let _ = net.send_blocking(NetEvent::DownloadFinished { app_name, result });
        });
    }

    fn link_epic_install(self: &Rc<Self>, app_name: &str) {
        let net = self.net.clone();
        let name = app_name.to_owned();
        std::thread::spawn(move || {
            let result = epic::installed().map(|list| list.into_iter().find(|g| g.app_name == name));
            let _ = net.send_blocking(NetEvent::EpicInstalled {
                app_name: name,
                result,
            });
        });
    }

    fn set_epic_exe(self: &Rc<Self>, app_name: &str, installed: &InstalledEpic) {
        let exe = installed.exe.to_string_lossy().into_owned();
        let title = {
            let mut st = self.state.borrow_mut();
            let linked = match st.library.games.iter_mut().find(|g| g.epic_app == app_name) {
                Some(game) => {
                    game.exe = exe.clone();
                    true
                }
                None => false,
            };
            if !linked {
                st.library.games.push(Game {
                    id: model::new_id(),
                    name: app_name.to_owned(),
                    kind: GameKind::Windows,
                    exe: exe.clone(),
                    epic_app: app_name.to_owned(),
                    ..Default::default()
                });
            }
            let _ = st.library.save();
            let name = st
                .library
                .games
                .iter()
                .find(|g| g.epic_app == app_name)
                .map(|g| g.name.clone())
                .unwrap_or_default();
            name
        };
        if !std::path::Path::new(&exe).is_file() {
            self.toast(&format!("{title} is installed, but its executable was not found."));
        } else {
            self.toast(&format!("{title} is ready to play."));
        }
        self.refresh_shelf();
    }

    pub fn autofill_artwork(self: &Rc<Self>, id: &str) {
        self.spawn_artwork(vec![id.to_owned()]);
    }

    pub fn autofill_missing_artwork(self: &Rc<Self>) {
        let ids: Vec<String> = self
            .state
            .borrow()
            .library
            .games
            .iter()
            .filter(|g| !g.art_checked)
            .map(|g| g.id.clone())
            .collect();
        self.spawn_artwork(ids);
    }

    fn spawn_artwork(self: &Rc<Self>, ids: Vec<String>) {
        let jobs: Vec<ArtJob> = {
            let st = self.state.borrow();
            if st.config.settings.artwork_off {
                return;
            }
            let epic_games = self.epic_library.borrow();
            let inflight = self.art_inflight.borrow();
            let found: Vec<ArtJob> = ids
                .iter()
                .filter(|id| !inflight.contains(*id))
                .filter_map(|id| st.library.game(id))
                .filter(|g| !g.art_checked && (g.cover.is_empty() || g.background.is_empty()))
                .map(|g| {
                    let epic = epic_games
                        .iter()
                        .find(|e| g.is_epic() && e.app_name == g.epic_app);
                    ArtJob {
                        id: g.id.clone(),
                        name: g.name.clone(),
                        want_cover: g.cover.is_empty(),
                        want_background: g.background.is_empty(),
                        cover_urls: epic.map(|e| e.cover_urls.clone()).unwrap_or_default(),
                        background_urls: epic.map(|e| e.background_urls.clone()).unwrap_or_default(),
                    }
                })
                .collect();
            found
        };
        if jobs.is_empty() {
            return;
        }
        self.art_inflight
            .borrow_mut()
            .extend(jobs.iter().map(|job| job.id.clone()));

        let net = self.net.clone();
        std::thread::spawn(move || {
            for job in jobs {
                let art = artwork::fetch(&artwork::Request {
                    game_id: &job.id,
                    name: &job.name,
                    want_cover: job.want_cover,
                    want_background: job.want_background,
                    cover_urls: &job.cover_urls,
                    background_urls: &job.background_urls,
                });
                let _ = net.send_blocking(NetEvent::Artwork {
                    id: job.id,
                    cover: art.cover.map(path_text),
                    background: art.background.map(path_text),
                    complete: art.complete,
                });
            }
        });
    }

    fn apply_artwork(
        self: &Rc<Self>,
        id: &str,
        cover: Option<String>,
        background: Option<String>,
        complete: bool,
    ) {
        self.art_inflight.borrow_mut().remove(id);
        let mut stale = Vec::new();
        let changed = {
            let mut st = self.state.borrow_mut();
            let Some(game) = st.library.games.iter_mut().find(|g| g.id == id) else {
                return;
            };
            let mut changed = false;
            if game.cover.is_empty() {
                if let Some(path) = cover {
                    stale.push(path.clone());
                    game.cover = path;
                    changed = true;
                }
            }
            if game.background.is_empty() {
                if let Some(path) = background {
                    stale.push(path.clone());
                    game.background = path;
                    changed = true;
                }
            }
            if complete && !game.art_checked {
                game.art_checked = true;
                changed = true;
            }
            if changed {
                let _ = st.library.save();
            }
            changed
        };
        if changed {
            for path in &stale {
                self.forget_texture(path);
            }
            self.schedule_art_refresh();
        }
    }

    fn schedule_art_refresh(self: &Rc<Self>) {
        if self.art_refresh_pending.replace(true) {
            return;
        }
        let app = Rc::clone(self);
        glib::timeout_add_local_once(Duration::from_millis(1500), move || app.run_art_refresh());
    }

    fn run_art_refresh(self: &Rc<Self>) {
        if self.shelf_motion.borrow().running {
            let app = Rc::clone(self);
            glib::timeout_add_local_once(Duration::from_millis(600), move || app.run_art_refresh());
            return;
        }
        self.art_refresh_pending.set(false);
        self.bg_current.borrow_mut().clear();
        self.refresh_shelf();
        self.rebuild_recent();
    }

    pub fn start_background_work(self: &Rc<Self>) {
        let has_epic = self.state.borrow().library.games.iter().any(Game::is_epic);
        if has_epic {
            self.ensure_epic_status();
        }
        self.autofill_missing_artwork();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn same_dir_follows_symlinks_and_trailing_slashes() {
        let root = std::env::temp_dir().join(format!("ggl-same-dir-{}", std::process::id()));
        let real = root.join("games");
        let link = root.join("link");
        std::fs::create_dir_all(&real).expect("create dir");
        std::os::unix::fs::symlink(&real, &link).expect("create symlink");
        assert!(same_dir(&real, &link));
        assert!(same_dir(&real, &real.join("")));
        assert!(!same_dir(&real, &root));
        assert!(!same_dir(&real, &root.join("missing")));
        let _ = std::fs::remove_dir_all(&root);
    }
}
