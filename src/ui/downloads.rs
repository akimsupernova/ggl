use std::rc::Rc;

use gtk4 as gtk;
use gtk::prelude::*;

use super::net::{download_detail, DlStatus, Download, EpicState};
use super::widgets::{clear, glass_entry, pill_button, text_label};
use super::App;
use crate::epic::{self, GameUpdate};

fn wrapped(text: &str) -> gtk::Label {
    let label = text_label(text, "muted");
    label.set_wrap(true);
    label.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    label.set_xalign(0.0);
    label
}

fn fraction(percent: f64) -> f64 {
    (percent / 100.0).clamp(0.0, 1.0)
}

impl App {
    pub fn rebuild_downloads(self: &Rc<Self>) {
        let page = &self.w.downloads_box;
        clear(page);
        self.dl_widgets.borrow_mut().clear();
        page.append(&text_label("Downloads", "section-title"));

        let state = self.epic_state.borrow().clone();
        let downloads = self.downloads.borrow().clone();
        let working = self.epic_working();
        let logged_in = matches!(state, EpicState::LoggedIn(_));

        match &state {
            EpicState::Unknown | EpicState::Checking => {
                page.append(&wrapped("Checking your Epic Games account..."));
            }
            EpicState::Unavailable(message) => page.append(&wrapped(message)),
            EpicState::LoggedOut => page.append(&wrapped(
                "Log in with your Epic Games account to see your games.",
            )),
            EpicState::LoggedIn(_) => {}
        }
        if !working.is_empty() {
            page.append(&wrapped(&working));
        }

        if logged_in {
            let check = pill_button("Check for updates", "glass-pill");
            check.set_halign(gtk::Align::Start);
            check.set_sensitive(working.is_empty());
            let app = Rc::clone(self);
            check.connect_clicked(move |_| app.check_epic_updates(true));
            page.append(&check);
        }

        let updates = self.pending_updates();
        if logged_in && !updates.is_empty() {
            page.append(&text_label("UPDATES AVAILABLE", "field-label"));
            for (title, update) in &updates {
                page.append(&self.update_row(title, update));
            }
        }

        if downloads.is_empty() {
            if logged_in && working.is_empty() && updates.is_empty() {
                page.append(&wrapped(
                    "There are no downloads in the queue",
                ));
            }
            return;
        }

        page.append(&text_label("QUEUE", "field-label"));
        for dl in &downloads {
            page.append(&self.download_row(dl));
        }
    }

    fn update_row(self: &Rc<Self>, title: &str, update: &GameUpdate) -> gtk::Box {
        let title_label = text_label(title, "row-title");
        title_label.set_ellipsize(gtk::pango::EllipsizeMode::End);
        title_label.set_xalign(0.0);
        let versions = format!("{} → {}", update.installed, update.available);
        let detail = text_label(&versions, "muted");
        detail.set_ellipsize(gtk::pango::EllipsizeMode::End);
        detail.set_xalign(0.0);

        let info = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .hexpand(true)
            .valign(gtk::Align::Center)
            .build();
        info.append(&title_label);
        info.append(&detail);

        let button = pill_button("Update", "launch-pill");
        let (app, app_name) = (Rc::clone(self), update.app_name.clone());
        button.connect_clicked(move |_| app.epic_update(&app_name));
        let actions = gtk::Box::builder()
            .spacing(8)
            .valign(gtk::Align::Center)
            .build();
        actions.append(&button);

        let row = gtk::Box::builder()
            .spacing(14)
            .css_classes(["history-row"])
            .build();
        row.append(&info);
        row.append(&actions);
        row
    }

    fn download_row(self: &Rc<Self>, dl: &Download) -> gtk::Box {
        let title = text_label(&dl.title, "row-title");
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        title.set_xalign(0.0);
        let detail = text_label(&download_detail(dl), "muted");
        detail.set_xalign(0.0);
        let bar = gtk::ProgressBar::builder()
            .fraction(fraction(dl.percent))
            .hexpand(true)
            .css_classes(["glass-bar"])
            .build();

        let info = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(6)
            .hexpand(true)
            .valign(gtk::Align::Center)
            .build();
        info.append(&title);
        if dl.is_active() {
            info.append(&bar);
        }
        info.append(&detail);
        let location = text_label(&format!("Install folder: {}", dl.base_path.display()), "muted");
        location.set_ellipsize(gtk::pango::EllipsizeMode::Middle);
        location.set_xalign(0.0);
        info.append(&location);

        let actions = gtk::Box::builder()
            .spacing(8)
            .valign(gtk::Align::Center)
            .build();
        let dismiss = |app: &Rc<Self>, name: &str| {
            let button = pill_button("Dismiss", "glass-pill");
            let (app, name) = (Rc::clone(app), name.to_owned());
            button.connect_clicked(move |_| app.dismiss_download(&name));
            button
        };
        match &dl.status {
            DlStatus::Queued | DlStatus::Running => {
                let cancel = pill_button("Cancel", "glass-pill");
                cancel.set_sensitive(!dl.cancel_requested);
                let (app, name) = (Rc::clone(self), dl.app_name.clone());
                cancel.connect_clicked(move |_| app.cancel_download(&name));
                actions.append(&cancel);
            }
            DlStatus::Failed(_) => {
                let retry = pill_button("Retry", "launch-pill");
                let (app, name, title) = (Rc::clone(self), dl.app_name.clone(), dl.title.clone());
                let (base, update) = (dl.base_path.clone(), dl.update);
                retry.connect_clicked(move |_| app.queue_download(&name, &title, base.clone(), update));
                actions.append(&retry);
                actions.append(&dismiss(self, &dl.app_name));
            }
            DlStatus::Done | DlStatus::Cancelled => actions.append(&dismiss(self, &dl.app_name)),
        }

        let row = gtk::Box::builder()
            .spacing(14)
            .css_classes(["history-row"])
            .build();
        row.append(&info);
        row.append(&actions);
        self.dl_widgets
            .borrow_mut()
            .insert(dl.app_name.clone(), (bar, detail));
        row
    }

    pub fn update_download_row(&self, app_name: &str) {
        let downloads = self.downloads.borrow();
        let Some(dl) = downloads.iter().find(|d| d.app_name == app_name) else {
            return;
        };
        if let Some((bar, detail)) = self.dl_widgets.borrow().get(app_name) {
            bar.set_fraction(fraction(dl.percent));
            detail.set_text(&download_detail(dl));
        }
    }

    pub fn append_epic_account(self: &Rc<Self>, page: &gtk::Box) {
        let card = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(10)
            .css_classes(["stat-card"])
            .build();
        card.append(&text_label("EPIC GAMES", "field-label"));

        let state = self.epic_state.borrow().clone();
        let working = self.epic_working();
        let idle = working.is_empty();

        match state {
            EpicState::Unknown | EpicState::Checking => {
                card.append(&wrapped("Checking your Epic Games account..."));
            }
            EpicState::Unavailable(message) => card.append(&wrapped(&message)),
            EpicState::LoggedIn(name) => {
                card.append(&text_label(&format!("Signed in as {name}"), "row-title"));
                if !idle {
                    card.append(&wrapped(&working));
                }
                let refresh = pill_button("Refresh library", "glass-pill");
                refresh.set_sensitive(idle);
                let app = Rc::clone(self);
                refresh.connect_clicked(move |_| app.epic_sync());
                let check = pill_button("Check for updates", "glass-pill");
                check.set_sensitive(idle);
                let app = Rc::clone(self);
                check.connect_clicked(move |_| app.check_epic_updates(true));
                let logout = pill_button("Log out", "glass-pill");
                logout.set_sensitive(idle);
                let app = Rc::clone(self);
                logout.connect_clicked(move |_| app.epic_logout());
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                row.append(&refresh);
                row.append(&check);
                row.append(&logout);
                card.append(&row);
            }
            EpicState::LoggedOut => {
                card.append(&wrapped(
                    "Open the Epic login page and sign in, copy the authorization Code value from the page and paste it below.",
                ));
                let open = pill_button("Open Epic login page", "glass-pill");
                open.set_halign(gtk::Align::Start);
                let app = Rc::clone(self);
                open.connect_clicked(move |_| app.open_link(epic::LOGIN_URL));
                card.append(&open);

                let entry = glass_entry("Paste the authorizationCode", "");
                entry.set_hexpand(true);
                entry.set_sensitive(idle);
                let login = pill_button("Log in", "launch-pill");
                login.set_sensitive(idle);
                let (app, field) = (Rc::clone(self), entry.clone());
                login.connect_clicked(move |_| app.epic_login(field.text().as_str()));
                let app = Rc::clone(self);
                entry.connect_activate(move |field| app.epic_login(field.text().as_str()));
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
                row.append(&entry);
                row.append(&login);
                card.append(&row);
                if !idle {
                    card.append(&wrapped(&working));
                }
            }
        }
        page.append(&card);
    }
}
