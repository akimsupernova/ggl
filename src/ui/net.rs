use std::path::PathBuf;
use std::rc::Rc;
use std::time::Duration;

use gtk4::glib;
use gtk4::prelude::GtkWindowExt;

use super::App;
use crate::artwork;
use crate::launcher;
use crate::notify::{self, Notice};
use crate::proton_dl;

pub enum NetEvent {
    Artwork {
        id: String,
        cover: Option<String>,
        background: Option<String>,
        complete: bool,
    },
    ProtonInstallProgress(proton_dl::Progress),
    ProtonInstallDone(Result<String, String>),
}

struct ArtJob {
    id: String,
    name: String,
    want_cover: bool,
    want_background: bool,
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

fn path_text(path: PathBuf) -> String {
    path.to_string_lossy().into_owned()
}

impl App {
    pub fn handle_net(self: &Rc<Self>, event: NetEvent) {
        match event {
            NetEvent::Artwork {
                id,
                cover,
                background,
                complete,
            } => self.apply_artwork(&id, cover, background, complete),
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
            let inflight = self.art_inflight.borrow();
            let found: Vec<ArtJob> = ids
                .iter()
                .filter(|id| !inflight.contains(*id))
                .filter_map(|id| st.library.game(id))
                .filter(|g| !g.art_checked && (g.cover.is_empty() || g.background.is_empty()))
                .map(|g| ArtJob {
                    id: g.id.clone(),
                    name: g.name.clone(),
                    want_cover: g.cover.is_empty(),
                    want_background: g.background.is_empty(),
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
            if game.cover.is_empty()
                && let Some(path) = cover
            {
                stale.push(path.clone());
                game.cover = path;
                changed = true;
            }
            if game.background.is_empty()
                && let Some(path) = background
            {
                stale.push(path.clone());
                game.background = path;
                changed = true;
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
}
