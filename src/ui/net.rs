use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::time::Duration;

use gtk4::glib;
use gtk4::prelude::GtkWindowExt;

use super::App;
use crate::artwork;
use crate::dlstore::{self, SavedDownload};
use crate::epic::{self, EpicGame, GameUpdate, InstalledEpic, SaveMode, SaveSync, Update};
use crate::model::{self, Game, GameKind};
use crate::launcher;
use crate::notify::{self, Notice};
use crate::proton_dl;

pub enum NetEvent {
    EpicStatus(Result<Option<String>, String>),
    EpicLogin(Result<Option<String>, String>),
    EpicLogout(Result<(), String>),
    EpicLibrary(Result<(Vec<EpicGame>, Vec<InstalledEpic>), String>),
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
    ResumeDownloads {
        reaped: bool,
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
    EpicUpdates {
        manual: bool,
        result: Result<Vec<GameUpdate>, String>,
    },
    EpicSaves {
        game_id: String,
        title: String,
        phase: SavePhase,
        result: Result<SaveSync, String>,
    },
    ProtonInstallProgress(proton_dl::Progress),
    ProtonInstallDone(Result<String, String>),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SavePhase {
    Before,
    After,
    Manual,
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
    pub run_percent: f64,
    pub eta: String,
    pub speed: String,
    pub size_mib: f64,
    pub skipped_mib: f64,
    pub skip_base_mib: Option<f64>,
    pub done_mib: f64,
    pub total_mib: f64,
    pub pid: Option<u32>,
    pub cancel_requested: bool,
    pub base_path: PathBuf,
    pub update: bool,
    pub repair: bool,
}

impl Download {
    fn new(
        app_name: &str,
        title: &str,
        base_path: PathBuf,
        update: bool,
        repair: bool,
        saved_skip_mib: Option<f64>,
    ) -> Self {
        Self {
            app_name: app_name.to_owned(),
            title: title.to_owned(),
            status: DlStatus::Queued,
            percent: 0.0,
            run_percent: 0.0,
            eta: String::new(),
            speed: String::new(),
            size_mib: 0.0,
            skipped_mib: 0.0,
            skip_base_mib: if update || repair { saved_skip_mib } else { Some(0.0) },
            done_mib: 0.0,
            total_mib: 0.0,
            pid: None,
            cancel_requested: false,
            base_path,
            update,
            repair,
        }
    }

    pub fn refresh_progress(&mut self) {
        let run_fraction = (self.run_percent / 100.0).clamp(0.0, 1.0);
        let size = self.size_mib;
        let skipped = self.skipped_mib.clamp(0.0, size.max(0.0));
        let base = self.skip_base_mib.unwrap_or(skipped).clamp(0.0, skipped);
        let job_total = size - base;
        if size <= 0.0 || job_total <= 0.0 {
            self.percent = self.run_percent.clamp(0.0, 100.0);
            self.done_mib = 0.0;
            self.total_mib = 0.0;
            return;
        }
        let done = (skipped - base) + (size - skipped) * run_fraction;
        self.done_mib = done;
        self.total_mib = job_total;
        self.percent = (done / job_total * 100.0).clamp(0.0, 100.0);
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

pub fn proton_progress_view(progress: &proton_dl::Progress) -> (String, Option<f64>) {
    match progress {
        proton_dl::Progress::Checking => {
            ("Checking latest Proton Wineland release...".to_owned(), None)
        }
        proton_dl::Progress::Downloading { name, percent } => (
            format!("Downloading {name}... {percent:.1}%"),
            Some((*percent / 100.0).clamp(0.0, 1.0)),
        ),
        proton_dl::Progress::Verifying => ("Verifying SHA-512 checksum...".to_owned(), None),
        proton_dl::Progress::Extracting => ("Extracting to ~/GGL/tools/...".to_owned(), None),
    }
}

pub fn download_detail(dl: &Download) -> String {
    match &dl.status {
        DlStatus::Queued => "Waiting the queue".to_owned(),
        DlStatus::Running if dl.cancel_requested => "Stopping...".to_owned(),
        DlStatus::Running if dl.run_percent <= 0.0 && dl.total_mib <= 0.0 && dl.speed.is_empty() => {
            if dl.repair {
                "Verifying files...".to_owned()
            } else {
                "Preparing...".to_owned()
            }
        }
        DlStatus::Running => {
            let mut parts = vec![format!("{:.1}%", dl.percent)];
            if dl.total_mib > 0.0 {
                parts.push(format!("{} / {}", fmt_mib(dl.done_mib), fmt_mib(dl.total_mib)));
            }
            if !dl.speed.is_empty() {
                parts.push(dl.speed.clone());
            }
            if !dl.eta.is_empty() && dl.run_percent > 0.0 {
                parts.push(format!("ETA {}", dl.eta));
            }
            parts.join(" · ")
        }
        DlStatus::Done if dl.repair => "Verified, ready to play".to_owned(),
        DlStatus::Done if dl.update => "Updated, ready to play".to_owned(),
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

fn prepare_install(app_name: &str, base: &Path) -> Result<bool, String> {
    let list = epic::installed()?;
    let Some(old) = list.into_iter().find(|g| g.app_name == app_name) else {
        return Ok(false);
    };
    let already_there = old
        .install_path
        .parent()
        .is_some_and(|parent| same_dir(parent, base));
    if already_there {
        return Ok(true);
    }
    if old.install_path.exists() {
        return Err(format!(
            "Already installed at {}. Refresh your library to link it, or remove it before installing elsewhere.",
            old.install_path.display()
        ));
    }
    Ok(false)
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
                        self.toast("Epic login did not finish. Try again.");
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
                        self.epic_updates.borrow_mut().clear();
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
                    Ok((games, installed)) => self.apply_epic_library(games, installed),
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
                let mut new_baseline = None;
                {
                    let mut downloads = self.downloads.borrow_mut();
                    let Some(dl) = downloads.iter_mut().find(|d| d.app_name == app_name) else {
                        return;
                    };
                    match update {
                        Update::Progress { percent, eta } => {
                            dl.run_percent = percent;
                            dl.eta = eta;
                        }
                        Update::Speed(speed) => dl.speed = speed,
                        Update::SizeMib(mib) => dl.size_mib = mib,
                        Update::SkippedMib(mib) => {
                            dl.skipped_mib = mib;
                            if dl.skip_base_mib.is_none() {
                                dl.skip_base_mib = Some(mib);
                                new_baseline = Some(mib);
                            }
                        }
                    }
                    dl.refresh_progress();
                }
                if let Some(mib) = new_baseline {
                    self.persist_downloads(|list| dlstore::set_skip(list, &app_name, mib));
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
                let mut updated = false;
                let mut failure = None;
                let mut notice = None;
                {
                    let mut downloads = self.downloads.borrow_mut();
                    if let Some(dl) = downloads.iter_mut().find(|d| d.app_name == app_name) {
                        dl.pid = None;
                        if dl.cancel_requested {
                            dl.status = DlStatus::Cancelled;
                        } else {
                            match &result {
                                Ok(()) => {
                                    dl.run_percent = 100.0;
                                    dl.refresh_progress();
                                    dl.percent = 100.0;
                                    dl.status = DlStatus::Done;
                                    finished = true;
                                    updated = dl.update;
                                    notice = Some(notify::download_done(&dl.title, dl.update));
                                }
                                Err(message) => {
                                    dl.status = DlStatus::Failed(message.clone());
                                    failure = Some(format!("{}: {message}", dl.title));
                                    notice =
                                        Some(notify::download_failed(&dl.title, dl.update, message));
                                }
                            }
                        }
                    }
                }
                if finished {
                    self.forget_saved_download(&app_name);
                    self.link_epic_install(&app_name);
                } else if failure.is_some() {
                    self.persist_downloads(|list| dlstore::deactivate(list, &app_name));
                } else {
                    self.forget_saved_download(&app_name);
                }
                if updated {
                    self.epic_updates.borrow_mut().remove(&app_name);
                }
                if let Some(message) = failure {
                    self.toast(&message);
                }
                if let Some(notice) = notice {
                    self.notify(&format!("download-{app_name}"), &notice);
                }
                self.after_download_change();
                self.update_info();
                self.start_next_download();
            }
            NetEvent::ResumeDownloads { reaped } => self.resume_saved_downloads(reaped),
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
            NetEvent::EpicUpdates { manual, result } => self.apply_epic_updates(manual, result),
            NetEvent::EpicSaves {
                game_id,
                title,
                phase,
                result,
            } => self.apply_save_sync(&game_id, &title, phase, result),
            NetEvent::ProtonInstallProgress(progress) => self.apply_proton_progress(progress),
            NetEvent::ProtonInstallDone(result) => self.apply_proton_done(result),
        }
    }

    pub fn notify(&self, id: &str, notice: &Notice) {
        if let Some(app) = self.window.application() {
            notify::send(&app, id, notice);
        }
    }

    pub fn install_proton_wineland(self: &Rc<Self>) {
        if self.proton_dl_status.borrow().is_some() {
            return;
        }
        *self.proton_dl_status.borrow_mut() = Some(proton_dl::Progress::Checking);
        self.rebuild_settings();
        let net = self.net.clone();
        std::thread::spawn(move || {
            let result = proton_dl::install_latest_wineland(|progress| {
                let _ = net.send_blocking(NetEvent::ProtonInstallProgress(progress));
            });
            let _ = net.send_blocking(NetEvent::ProtonInstallDone(result));
        });
    }

    fn apply_proton_progress(self: &Rc<Self>, progress: proton_dl::Progress) {
        let (text, fraction) = proton_progress_view(&progress);
        *self.proton_dl_status.borrow_mut() = Some(progress);
        if let Some((bar, label)) = self.proton_dl_widgets.borrow().as_ref() {
            label.set_text(&text);
            match fraction {
                Some(f) => bar.set_fraction(f),
                None => bar.pulse(),
            }
        }
        if self.pending_launch.borrow().is_some() {
            self.update_info();
        }
    }

    fn apply_proton_done(self: &Rc<Self>, result: Result<String, String>) {
        *self.proton_dl_status.borrow_mut() = None;
        *self.proton_dl_widgets.borrow_mut() = None;
        let pending = self.pending_launch.borrow_mut().take();
        match result {
            Ok(folder_name) => {
                let protons = launcher::find_protons();
                let found_name = protons
                    .iter()
                    .find(|p| p.name == folder_name)
                    .map(|p| p.name.clone());
                *self.protons.borrow_mut() = protons;
                let mut selected_default = false;
                if let Some(name) = found_name {
                    let mut st = self.state.borrow_mut();
                    if st.config.settings.default_proton.is_empty() {
                        st.config.settings.default_proton = name;
                        selected_default = true;
                    }
                }
                if selected_default {
                    self.save_config();
                }
                self.rebuild_settings();
                if let Some(game_id) = pending {
                    if !self.protons.borrow().is_empty() {
                        self.toast(&format!("Installed {folder_name}. Starting game..."));
                        self.play(&game_id);
                    } else {
                        self.update_info();
                        self.toast(&format!(
                            "Installed {folder_name}, but no Proton binary was found in ~/GGL/tools/."
                        ));
                    }
                } else {
                    self.toast(&format!("Installed {folder_name}."));
                }
            }
            Err(err) => {
                self.rebuild_settings();
                if pending.is_some() {
                    self.update_info();
                }
                self.toast(&err);
            }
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
        let (changed, save_err) = {
            let mut st = self.state.borrow_mut();
            let changed = st.library.drop_uninstalled_epic();
            let save_err = if changed { st.library.save().err() } else { None };
            (changed, save_err)
        };
        if let Some(err) = save_err {
            self.toast(&format!("Could not save library: {err}"));
        }
        if changed {
            self.refresh_shelf();
        }
    }

    pub fn stop_leftover_downloads(self: &Rc<Self>) {
        let net = self.net.clone();
        std::thread::spawn(move || {
            let reaped = epic::reap_orphans();
            let _ = net.send_blocking(NetEvent::ResumeDownloads { reaped });
        });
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
            let result = epic::library().map(|games| (games, epic::installed().unwrap_or_default()));
            let _ = net.send_blocking(NetEvent::EpicLibrary(result));
        });
    }

    fn apply_epic_library(self: &Rc<Self>, games: Vec<EpicGame>, installed: Vec<InstalledEpic>) {
        let owned: Vec<(String, String)> = games
            .iter()
            .map(|g| (g.app_name.clone(), g.title.clone()))
            .collect();
        *self.epic_library.borrow_mut() = games;
        let (added, linked, save_err) = {
            let mut st = self.state.borrow_mut();
            let added = st.library.sync_epic(&owned);
            let mut linked = 0usize;
            for item in &installed {
                if let Some(game) = st
                    .library
                    .games
                    .iter_mut()
                    .find(|g| g.epic_app == item.app_name)
                {
                    let needs_link = game.exe.is_empty()
                        || (!Path::new(&game.exe).is_file() && item.exe.is_file());
                    if needs_link {
                        game.exe = path_text(item.exe.clone());
                        linked += 1;
                    }
                }
            }
            let save_err = st.library.save().err();
            (added, linked, save_err)
        };
        if let Some(err) = save_err {
            self.toast(&format!("Could not save library: {err}"));
        }
        self.refresh_shelf();
        self.refresh_epic_views();
        if !added.is_empty() && linked > 0 {
            self.toast(&format!(
                "{} Epic games added, {linked} already installed linked.",
                added.len()
            ));
        } else if !added.is_empty() {
            self.toast(&format!("{} Epic games added to your library.", added.len()));
        } else if linked > 0 {
            self.toast(&format!("{linked} installed Epic game(s) linked."));
        }
        self.autofill_missing_artwork();
        self.check_epic_updates(false);
    }

    pub fn epic_install(self: &Rc<Self>, app_name: &str, title: &str) {
        super::install_dialog::open(self, app_name, title);
    }

    pub fn epic_install_to(self: &Rc<Self>, app_name: &str, title: &str, base: PathBuf) {
        self.queue_download(app_name, title, base, false, false);
    }

    pub fn queue_download(
        self: &Rc<Self>,
        app_name: &str,
        title: &str,
        base: PathBuf,
        update: bool,
        repair: bool,
    ) {
        if self.enqueue_download(app_name, title, base, update, repair) {
            let verb = if repair {
                "Repairing"
            } else if update {
                "Updating"
            } else {
                "Downloading"
            };
            self.toast(&format!("{verb} {title}..."));
        }
    }

    fn enqueue_download(
        self: &Rc<Self>,
        app_name: &str,
        title: &str,
        base: PathBuf,
        update: bool,
        repair: bool,
    ) -> bool {
        {
            let downloads = self.downloads.borrow();
            if downloads.iter().any(|d| d.app_name == app_name && d.is_active()) {
                drop(downloads);
                self.toast(&format!("{title} is already downloading."));
                return false;
            }
        }
        let entry = SavedDownload {
            app_name: app_name.to_owned(),
            title: title.to_owned(),
            base_path: base.clone(),
            update,
            repair,
            skip_mib: None,
            active: true,
        };
        let mut saved_skip = None;
        self.persist_downloads(|list| {
            dlstore::upsert(list, entry);
            saved_skip = list
                .iter()
                .find(|d| d.app_name == app_name)
                .and_then(|d| d.skip_mib);
        });
        {
            let mut downloads = self.downloads.borrow_mut();
            downloads.retain(|d| d.app_name != app_name);
            downloads.push(Download::new(app_name, title, base, update, repair, saved_skip));
        }
        self.after_download_change();
        self.start_next_download();
        true
    }

    fn persist_downloads(self: &Rc<Self>, change: impl FnOnce(&mut Vec<SavedDownload>)) {
        if let Err(err) = dlstore::edit(&model::downloads_path(), change) {
            self.toast(&format!("Could not save download queue: {err}"));
        }
    }

    fn forget_saved_download(self: &Rc<Self>, app_name: &str) {
        self.persist_downloads(|list| dlstore::remove(list, app_name));
    }

    fn resume_saved_downloads(self: &Rc<Self>, reaped: bool) {
        let saved: Vec<SavedDownload> = dlstore::load(&model::downloads_path())
            .into_iter()
            .filter(|d| d.active)
            .collect();
        let mut resumed: Vec<String> = Vec::new();
        for item in saved {
            let known = self
                .state
                .borrow()
                .library
                .games
                .iter()
                .any(|g| g.epic_app == item.app_name);
            if !known {
                self.forget_saved_download(&item.app_name);
                continue;
            }
            let title = item.title.clone();
            if self.enqueue_download(&item.app_name, &item.title, item.base_path, item.update, item.repair) {
                resumed.push(title);
            }
        }
        match resumed.as_slice() {
            [] if reaped => self.toast(
                "Stopped a download left running by the previous session",
            ),
            [] => {}
            [only] => self.toast(&format!("Resuming {only} where it stopped...")),
            many => self.toast(&format!("Resuming {} downloads where they stopped...", many.len())),
        }
    }

    pub fn epic_update(self: &Rc<Self>, app_name: &str) {
        let Some(update) = self.epic_updates.borrow().get(app_name).cloned() else {
            return;
        };
        let (id, title) = {
            let st = self.state.borrow();
            match st.library.games.iter().find(|g| g.epic_app == app_name) {
                Some(game) => (game.id.clone(), game.name.clone()),
                None => (String::new(), app_name.to_owned()),
            }
        };
        if self.state.borrow().running.contains(&id) {
            self.toast(&format!("Close {title} before updating"));
            return;
        }
        let base = match update.install_path.parent() {
            Some(parent) if !parent.as_os_str().is_empty() => parent.to_path_buf(),
            _ => self.state.borrow().config.settings.install_root(),
        };
        self.queue_download(app_name, &title, base, true, false);
    }

    pub fn epic_repair(self: &Rc<Self>, app_name: &str) {
        let (id, title) = {
            let st = self.state.borrow();
            match st.library.games.iter().find(|g| g.epic_app == app_name) {
                Some(game) => (game.id.clone(), game.name.clone()),
                None => (String::new(), app_name.to_owned()),
            }
        };
        if self.state.borrow().running.contains(&id) {
            self.toast(&format!("Close {title} before repairing"));
            return;
        }
        self.queue_download(app_name, &title, PathBuf::new(), false, true);
    }

    pub fn update_selected(self: &Rc<Self>) {
        let app_name = self.selected_game().map(|g| g.epic_app).unwrap_or_default();
        if !app_name.is_empty() {
            self.epic_update(&app_name);
        }
    }

    pub fn pending_updates(&self) -> Vec<(String, GameUpdate)> {
        let st = self.state.borrow();
        let mut list: Vec<(String, GameUpdate)> = self
            .epic_updates
            .borrow()
            .values()
            .filter(|u| !self.download_active(&u.app_name))
            .map(|u| {
                let title = st
                    .library
                    .games
                    .iter()
                    .find(|g| g.epic_app == u.app_name)
                    .map(|g| g.name.clone())
                    .unwrap_or_else(|| u.app_name.clone());
                (title, u.clone())
            })
            .collect();
        list.sort_by_key(|(title, _)| title.to_lowercase());
        list
    }

    pub fn check_epic_updates(self: &Rc<Self>, manual: bool) {
        if !matches!(*self.epic_state.borrow(), EpicState::LoggedIn(_)) {
            return;
        }
        if !self.epic_working().is_empty() {
            if manual {
                self.toast("Epic Games is busy. Try again in a moment.");
            }
            return;
        }
        let has_installed = self
            .state
            .borrow()
            .library
            .games
            .iter()
            .any(|g| g.is_epic() && !g.needs_download());
        if !has_installed {
            if manual {
                self.toast("No Epic games are installed.");
            }
            return;
        }
        if self.downloads.borrow().iter().any(|d| d.status == DlStatus::Running) {
            if manual {
                self.toast("Wait for the current download to finish first.");
            }
            return;
        }
        self.set_epic_work("Checking for game updates...");
        let net = self.net.clone();
        std::thread::spawn(move || {
            let _ = net.send_blocking(NetEvent::EpicUpdates {
                manual,
                result: epic::check_updates(),
            });
        });
    }

    fn apply_epic_updates(self: &Rc<Self>, manual: bool, result: Result<Vec<GameUpdate>, String>) {
        match result {
            Ok(list) => {
                let count = list.len();
                *self.epic_updates.borrow_mut() =
                    list.into_iter().map(|u| (u.app_name.clone(), u)).collect();
                self.set_epic_work("");
                self.refresh_shelf();
                self.update_info();
                if count == 1 {
                    self.toast("1 game update is available.");
                } else if count > 1 {
                    self.toast(&format!("{count} game updates are available."));
                } else if manual {
                    self.toast("All your Epic games are up to date.");
                }
            }
            Err(message) => {
                self.set_epic_work("");
                if manual {
                    self.toast(&message);
                }
            }
        }
    }

    fn save_sync_target(&self, id: &str) -> Option<(String, String, PathBuf)> {
        let st = self.state.borrow();
        let game = st.library.game(id)?;
        if !game.is_epic() || game.needs_download() || game.kind != GameKind::Windows {
            return None;
        }
        let prefix = model::prefix_path(&game.id)?;
        Some((game.epic_app.clone(), game.name.clone(), prefix))
    }

    pub fn cloud_prefix_for_play(&self, id: &str) -> Option<PathBuf> {
        if !self.state.borrow().config.settings.epic_cloud_saves {
            return None;
        }
        self.save_sync_target(id).map(|(_, _, prefix)| prefix)
    }

    pub fn sync_selected_saves(self: &Rc<Self>) {
        let id = self.state.borrow().selected.clone();
        if let Some(id) = id {
            self.sync_saves_now(&id);
        }
    }

    pub fn sync_saves_now(self: &Rc<Self>, id: &str) {
        let Some((app_name, title, prefix)) = self.save_sync_target(id) else {
            return;
        };
        if self.state.borrow().running.contains(id) {
            self.toast(&format!("Close {title} before syncing its saves."));
            return;
        }
        if !self.saves_busy.borrow_mut().insert(id.to_owned()) {
            return;
        }
        self.update_info();
        let net = self.net.clone();
        let game_id = id.to_owned();
        std::thread::spawn(move || {
            let result = epic::sync_saves(&app_name, &prefix, SaveMode::Both);
            let _ = net.send_blocking(NetEvent::EpicSaves {
                game_id,
                title,
                phase: SavePhase::Manual,
                result,
            });
        });
    }

    pub fn sync_saves_after_exit(self: &Rc<Self>, id: &str) {
        if !self.state.borrow().config.settings.epic_cloud_saves {
            return;
        }
        let Some((app_name, title, prefix)) = self.save_sync_target(id) else {
            return;
        };
        let net = self.net.clone();
        let game_id = id.to_owned();
        std::thread::spawn(move || {
            let result = epic::sync_saves(&app_name, &prefix, SaveMode::UploadOnly);
            let _ = net.send_blocking(NetEvent::EpicSaves {
                game_id,
                title,
                phase: SavePhase::After,
                result,
            });
        });
    }

    fn apply_save_sync(
        self: &Rc<Self>,
        id: &str,
        title: &str,
        phase: SavePhase,
        result: Result<SaveSync, String>,
    ) {
        let manual = phase == SavePhase::Manual;
        if manual {
            self.saves_busy.borrow_mut().remove(id);
            self.update_info();
        }
        match result {
            Ok(SaveSync::Downloaded) => {
                self.toast(&format!("Downloaded saves for {title} from the cloud"));
            }
            Ok(SaveSync::Uploaded) => self.toast(&format!("Uploaded saves for {title} to the cloud")),
            Ok(SaveSync::UpToDate) if manual => {
                self.toast(&format!("{title}'s saves are already up to date"));
            }
            Ok(SaveSync::NoSaves) if manual => {
                self.toast(&format!("No saves found for {title}, locally or in the cloud"));
            }
            Ok(SaveSync::NeedsPrefix) if manual => {
                self.toast(&format!("Launch {title} at least once before syncing saves"));
            }
            Ok(SaveSync::Unsupported) if manual => {
                self.toast(&format!("Cloud saves aren't supported for {title}"));
            }
            Ok(_) => {}
            Err(message) => {
                self.toast(&format!("Couldn't sync saves for {title}: {message}"));
                self.notify(&format!("saves-{id}"), &notify::save_failed(title, &message));
            }
        }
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
        self.forget_saved_download(app_name);
        if let Some(pid) = pid {
            epic::stop(pid);
        }
        self.after_download_change();
    }

    pub fn dismiss_download(self: &Rc<Self>, app_name: &str) {
        self.downloads
            .borrow_mut()
            .retain(|d| !(d.app_name == app_name && !d.is_active()));
        if !self.download_active(app_name) {
            self.forget_saved_download(app_name);
        }
        self.rebuild_downloads();
    }

    fn after_download_change(self: &Rc<Self>) {
        self.rebuild_downloads();
        self.refresh_shelf();
    }

    fn start_next_download(self: &Rc<Self>) {
        let (app_name, base, update, repair) = {
            let mut downloads = self.downloads.borrow_mut();
            if downloads.iter().any(|d| d.status == DlStatus::Running) {
                return;
            }
            let Some(next) = downloads.iter_mut().find(|d| d.status == DlStatus::Queued) else {
                return;
            };
            next.status = DlStatus::Running;
            (next.app_name.clone(), next.base_path.clone(), next.update, next.repair)
        };
        self.after_download_change();

        let net = self.net.clone();
        std::thread::spawn(move || {
            let prepared = if repair {
                Ok(true)
            } else {
                std::fs::create_dir_all(&base)
                    .map_err(|e| format!("Could not use {}: {e}", base.display()))
                    .and_then(|()| {
                        if update {
                            Ok(false)
                        } else {
                            prepare_install(&app_name, &base)
                        }
                    })
            };
            let result = match prepared {
                Ok(repair) => epic::install(
                    &app_name,
                    &base,
                    update,
                    repair,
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
        let (title, save_err) = {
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
            let save_err = st.library.save().err();
            let name = st
                .library
                .games
                .iter()
                .find(|g| g.epic_app == app_name)
                .map(|g| g.name.clone())
                .unwrap_or_default();
            (name, save_err)
        };
        if let Some(err) = save_err {
            self.toast(&format!("Could not save library: {err}"));
        }
        if !std::path::Path::new(&exe).is_file() {
            self.toast(&format!("{title} is installed, but the executable was not found."));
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
        let (changed, save_err) = {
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
            let save_err = if changed { st.library.save().err() } else { None };
            (changed, save_err)
        };
        if let Some(err) = save_err {
            self.toast(&format!("Could not save library: {err}"));
        }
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
        self.stop_leftover_downloads();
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

    fn job(update: bool, saved_skip: Option<f64>) -> Download {
        Download::new("Kinglet", "Kinglet", PathBuf::from("/games"), update, false, saved_skip)
    }

    #[test]
    fn a_fresh_install_reports_its_own_percent_and_sizes() {
        let mut dl = job(false, None);
        dl.size_mib = 1000.0;
        dl.skipped_mib = 0.0;
        dl.run_percent = 25.0;
        dl.refresh_progress();
        assert!((dl.percent - 25.0).abs() < 1e-9);
        assert!((dl.done_mib - 250.0).abs() < 1e-9);
        assert!((dl.total_mib - 1000.0).abs() < 1e-9);
    }

    #[test]
    fn a_resumed_install_continues_from_what_is_already_on_disk() {
        let mut dl = job(false, None);
        dl.size_mib = 1000.0;
        dl.skipped_mib = 400.0;
        dl.run_percent = 0.0;
        dl.refresh_progress();
        assert!((dl.percent - 40.0).abs() < 1e-9, "starts at the resumed position");
        assert!((dl.done_mib - 400.0).abs() < 1e-9);

        dl.run_percent = 50.0;
        dl.refresh_progress();
        assert!((dl.percent - 70.0).abs() < 1e-9);
        assert!((dl.done_mib - 700.0).abs() < 1e-9);

        dl.run_percent = 100.0;
        dl.refresh_progress();
        assert!((dl.percent - 100.0).abs() < 1e-9);
        assert!((dl.done_mib - 1000.0).abs() < 1e-9);
    }

    #[test]
    fn an_update_only_counts_the_files_that_change() {
        let mut dl = job(true, Some(900.0));
        dl.size_mib = 1000.0;
        dl.skipped_mib = 900.0;
        dl.run_percent = 0.0;
        dl.refresh_progress();
        assert_eq!(dl.percent, 0.0);
        assert!((dl.total_mib - 100.0).abs() < 1e-9);
        dl.skipped_mib = 960.0;
        dl.run_percent = 0.0;
        dl.refresh_progress();
        assert!((dl.percent - 60.0).abs() < 1e-9);
        assert!((dl.done_mib - 60.0).abs() < 1e-9);
    }

    #[test]
    fn the_first_update_run_learns_its_baseline_from_the_skipped_size() {
        let mut dl = job(true, None);
        assert_eq!(dl.skip_base_mib, None);
        dl.size_mib = 1000.0;
        dl.skipped_mib = 900.0;
        dl.refresh_progress();
        assert_eq!(dl.percent, 0.0);
    }

    #[test]
    fn a_repair_job_only_counts_the_corrupt_or_missing_files() {
        let mut dl = Download::new("Kinglet", "Kinglet", PathBuf::new(), false, true, None);
        assert_eq!(dl.skip_base_mib, None);
        dl.status = DlStatus::Running;
        assert_eq!(download_detail(&dl), "Verifying files...");
        dl.size_mib = 1000.0;
        dl.skipped_mib = 950.0;
        dl.refresh_progress();
        assert_eq!(dl.percent, 0.0);
        dl.skip_base_mib = Some(950.0);
        dl.run_percent = 50.0;
        dl.refresh_progress();
        assert!((dl.percent - 50.0).abs() < 1e-9);
        assert!((dl.done_mib - 25.0).abs() < 1e-9);
        assert!((dl.total_mib - 50.0).abs() < 1e-9);
    }

    #[test]
    fn progress_falls_back_to_legendarys_percent_without_sizes() {
        let mut dl = job(false, None);
        dl.run_percent = 12.5;
        dl.refresh_progress();
        assert!((dl.percent - 12.5).abs() < 1e-9);
        assert_eq!(dl.total_mib, 0.0);
    }

    #[test]
    fn the_detail_line_shows_downloaded_and_total_size() {
        let mut dl = job(false, None);
        dl.status = DlStatus::Running;
        dl.size_mib = 2048.0;
        dl.skipped_mib = 1024.0;
        dl.run_percent = 50.0;
        dl.speed = "20.00 MiB/s".into();
        dl.eta = "00:10:00".into();
        dl.refresh_progress();
        assert_eq!(
            download_detail(&dl),
            "75.0% · 1.5 GiB / 2.0 GiB · 20.00 MiB/s · ETA 00:10:00"
        );
        dl.run_percent = 0.0;
        dl.eta = "00:00:00".into();
        dl.refresh_progress();
        assert!(!download_detail(&dl).contains("ETA"), "no ETA before Legendary has one");
    }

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
