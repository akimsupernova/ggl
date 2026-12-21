use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;

use gtk4 as gtk;
use gtk::prelude::*;
use gtk::{gio, glib};

use super::widgets::{avatar_widget, clear, cover_widget, framed, glass_entry, icon_pill_button, pick_file, pick_folder, pill_button, text_label};
use super::net::proton_progress_view;
use super::App;
use crate::clean;
use crate::launcher;
use crate::model;
use crate::proton_dl;

const SUPPORT_PATREON: &str = "https://patreon.com/powdurst";
const SUPPORT_KOFI: &str = "https://ko-fi.com/akimpng";
const ICON_PATREON: &[u8] = include_bytes!("../../assets/patreon.png");
const ICON_KOFI: &[u8] = include_bytes!("../../assets/kofi.png");

fn stat_card(caption: &str, value: &str) -> gtk::Box {
    let card = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(4)
        .hexpand(true)
        .css_classes(["stat-card"])
        .build();
    card.append(&text_label(caption, "stat-caption"));
    let value = text_label(value, "stat-value");
    value.set_ellipsize(gtk::pango::EllipsizeMode::End);
    card.append(&value);
    card
}

impl App {
    pub fn rebuild_recent(self: &Rc<Self>) {
        let page = &self.w.recent_box;
        clear(page);
        page.append(&text_label("Game history", "section-title"));

        let st = self.state.borrow();
        if st.library.sessions.is_empty() {
            page.append(&text_label(
                "No sessions yet",
                "muted",
            ));
            return;
        }
        for session in st.library.sessions.iter().take(40) {
            let game = st.library.game(&session.game_id);
            let art = game
                .map(|g| if g.cover.is_empty() { g.background.clone() } else { g.cover.clone() })
                .unwrap_or_default();
            let texture = self.texture(&art);
            let thumb = framed(&cover_widget(texture.as_ref(), &session.game_name), 56, 56);
            thumb.add_css_class("thumb");

            let name = text_label(&session.game_name, "row-title");
            name.set_ellipsize(gtk::pango::EllipsizeMode::End);
            let detail = text_label(
                &format!(
                    "{} · {}",
                    model::fmt_when(session.started),
                    model::fmt_duration(session.secs)
                ),
                "muted",
            );
            let text = gtk::Box::new(gtk::Orientation::Vertical, 2);
            text.set_hexpand(true);
            text.set_valign(gtk::Align::Center);
            text.append(&name);
            text.append(&detail);

            let row = gtk::Box::builder()
                .spacing(14)
                .css_classes(["history-row"])
                .build();
            row.append(&thumb);
            row.append(&text);
            if game.is_some() {
                let play = pill_button("Play", "glass-pill");
                play.set_valign(gtk::Align::Center);
                let app = Rc::clone(self);
                let id = session.game_id.clone();
                play.connect_clicked(move |_| app.play(&id));
                row.append(&play);
            }
            page.append(&row);
        }
    }

    pub fn rebuild_profile(self: &Rc<Self>) {
        let page = &self.w.profile_box;
        clear(page);
        page.append(&text_label("Profile", "section-title"));

        let (profile, game_count, session_count, total, top) = {
            let st = self.state.borrow();
            let mut top: Vec<(String, u64)> = st
                .library
                .games
                .iter()
                .filter(|g| g.playtime_secs > 0)
                .map(|g| (g.name.clone(), g.playtime_secs))
                .collect();
            top.sort_by(|a, b| b.1.cmp(&a.1));
            top.truncate(5);
            (
                st.config.profile.clone(),
                st.library.games.iter().filter(|g| !g.needs_download()).count(),
                st.library.sessions.len(),
                st.library.total_playtime(),
                top,
            )
        };

        let texture = self.texture(&profile.avatar);
        let avatar = avatar_widget(texture.as_ref(), &profile.name, 104);
        avatar.set_valign(gtk::Align::Start);

        let name_entry = glass_entry("Display name", &profile.name);
        name_entry.set_max_length(24);
        let tag_entry = glass_entry("Title, for example ULTIMATE", &profile.tag);
        tag_entry.set_max_length(16);

        let app = Rc::clone(self);
        name_entry.connect_changed(move |entry| {
            app.state.borrow_mut().config.profile.name = entry.text().to_string();
            app.save_config();
            app.refresh_header();
        });
        let app = Rc::clone(self);
        tag_entry.connect_changed(move |entry| {
            app.state.borrow_mut().config.profile.tag = entry.text().to_string();
            app.save_config();
            app.refresh_header();
        });

        let change = pill_button("Change picture", "glass-pill");
        let app = Rc::clone(self);
        change.connect_clicked(move |_| {
            let app = Rc::clone(&app);
            let parent = app.window.clone();
            pick_file(&parent, "Choose a profile picture", true, move |path| {
                app.forget_texture(&path);
                app.state.borrow_mut().config.profile.avatar = path;
                app.save_config();
                app.refresh_header();
                app.rebuild_profile();
            });
        });
        let remove = pill_button("Remove", "glass-pill");
        let app = Rc::clone(self);
        remove.connect_clicked(move |_| {
            app.state.borrow_mut().config.profile.avatar.clear();
            app.save_config();
            app.refresh_header();
            app.rebuild_profile();
        });
        let picture_buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        picture_buttons.append(&change);
        picture_buttons.append(&remove);

        let fields = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(8)
            .hexpand(true)
            .build();
        fields.append(&text_label("DISPLAY NAME", "field-label"));
        fields.append(&name_entry);
        fields.append(&text_label("TITLE", "field-label"));
        fields.append(&tag_entry);
        fields.append(&picture_buttons);

        let head = gtk::Box::new(gtk::Orientation::Horizontal, 22);
        head.append(&avatar);
        head.append(&fields);
        page.append(&head);
        self.append_epic_account(page);

        let cards = gtk::Box::builder().spacing(12).homogeneous(true).build();
        cards.append(&stat_card("Total playtime", &model::fmt_duration(total)));
        cards.append(&stat_card("Games", &game_count.to_string()));
        cards.append(&stat_card("Sessions", &session_count.to_string()));
        cards.append(&stat_card(
            "Most played",
            top.first().map(|(n, _)| n.as_str()).unwrap_or("-"),
        ));
        page.append(&cards);

        if let Some(max) = top.first().map(|(_, secs)| *secs) {
            page.append(&text_label("MOST PLAYED", "field-label"));
            for (name, secs) in &top {
                let label = text_label(name, "row-title");
                label.set_ellipsize(gtk::pango::EllipsizeMode::End);
                label.set_width_chars(22);
                label.set_max_width_chars(22);
                let bar = gtk::ProgressBar::builder()
                    .fraction(*secs as f64 / max as f64)
                    .hexpand(true)
                    .valign(gtk::Align::Center)
                    .css_classes(["glass-bar"])
                    .build();
                let time = text_label(&model::fmt_duration(*secs), "muted");
                time.set_width_chars(9);
                time.set_xalign(1.0);
                let row = gtk::Box::new(gtk::Orientation::Horizontal, 14);
                row.append(&label);
                row.append(&bar);
                row.append(&time);
                page.append(&row);
            }
        }
    }

    pub fn rebuild_settings(self: &Rc<Self>) {
        let page = &self.w.settings_box;
        *self.proton_dl_widgets.borrow_mut() = None;
        clear(page);
        page.append(&text_label("Settings", "section-title"));
        page.append(&text_label("DEFAULT PROTON", "field-label"));
        let protons = self.protons.borrow().clone();
        let names: Vec<String> = protons.iter().map(|p| p.name.clone()).collect();
        let mut items: Vec<&str> = vec!["Auto (newest installed)"];
        items.extend(names.iter().map(String::as_str));
        let dropdown = gtk::DropDown::from_strings(&items);
        dropdown.add_css_class("glass-drop");
        dropdown.set_hexpand(true);
        let current = self.state.borrow().config.settings.default_proton.clone();
        if let Some(index) = names.iter().position(|n| *n == current) {
            dropdown.set_selected(index as u32 + 1);
        }
        let app = Rc::clone(self);
        let chosen = names.clone();
        dropdown.connect_selected_notify(move |dd| {
            let index = dd.selected() as usize;
            let value = if index == 0 {
                String::new()
            } else {
                chosen.get(index - 1).cloned().unwrap_or_default()
            };
            app.state.borrow_mut().config.settings.default_proton = value;
            app.save_config();
        });

        let rescan = pill_button("Rescan", "glass-pill");
        let app = Rc::clone(self);
        rescan.connect_clicked(move |_| {
            let app = Rc::clone(&app);
            glib::idle_add_local_once(move || {
                *app.protons.borrow_mut() = launcher::find_protons();
                let count = app.protons.borrow().len();
                app.rebuild_settings();
                app.toast(&format!("Found {count} Proton version(s)."));
            });
        });
        let proton_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        proton_row.append(&dropdown);
        proton_row.append(&rescan);
        page.append(&proton_row);
        if names.is_empty() {
            page.append(&text_label(
                "No Proton version was found on your system",
                "muted",
            ));
        }

        let proton_dl_state = self.proton_dl_status.borrow().clone();
        let install_proton_btn = pill_button("Install Proton Wineland", "glass-pill");
        install_proton_btn.set_sensitive(proton_dl_state.is_none());
        let app = Rc::clone(self);
        install_proton_btn.connect_clicked(move |_| {
            app.install_proton_wineland();
        });
        let arch_hint = if proton_dl::supports_x86_64_v3() {
            "Latest x86_64_v3 build → ~/GGL/tools/"
        } else {
            "Latest x86_64 build → ~/GGL/tools/"
        };
        let hint_label = text_label(arch_hint, "muted");
        hint_label.set_valign(gtk::Align::Center);
        hint_label.set_wrap(true);
        hint_label.set_hexpand(true);
        let install_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        install_row.set_margin_top(2);
        install_row.append(&install_proton_btn);
        install_row.append(&hint_label);
        page.append(&install_row);

        if let Some(progress) = proton_dl_state {
            let (status_text, fraction) = proton_progress_view(&progress);
            let bar = gtk::ProgressBar::builder()
                .fraction(fraction.unwrap_or(0.0))
                .hexpand(true)
                .css_classes(["glass-bar"])
                .build();
            if fraction.is_none() {
                bar.pulse();
            }
            let status_label = text_label(&status_text, "muted");
            status_label.set_xalign(0.0);
            let progress_box = gtk::Box::new(gtk::Orientation::Vertical, 4);
            progress_box.set_margin_top(2);
            progress_box.append(&status_label);
            progress_box.append(&bar);
            page.append(&progress_box);
            *self.proton_dl_widgets.borrow_mut() = Some((bar, status_label));
        }

        let switch = gtk::Switch::builder()
            .active(self.state.borrow().config.settings.fullscreen)
            .valign(gtk::Align::Center)
            .css_classes(["glass-switch"])
            .build();
        let app = Rc::clone(self);
        switch.connect_active_notify(move |s| {
            app.state.borrow_mut().config.settings.fullscreen = s.is_active();
            app.save_config();
        });
        let switch_label = text_label("Start in fullscreen", "row-title");
        switch_label.set_hexpand(true);
        let switch_row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        switch_row.set_margin_top(6);
        switch_row.append(&switch_label);
        switch_row.append(&switch);
        page.append(&switch_row);

        let art_switch = gtk::Switch::builder()
            .active(!self.state.borrow().config.settings.artwork_off)
            .valign(gtk::Align::Center)
            .css_classes(["glass-switch"])
            .build();
        let app = Rc::clone(self);
        art_switch.connect_active_notify(move |s| {
            app.state.borrow_mut().config.settings.artwork_off = !s.is_active();
            app.save_config();
            if s.is_active() {
                app.autofill_missing_artwork();
            }
        });
        let art_label = text_label("Auto fill cover and background", "row-title");
        art_label.set_hexpand(true);
        let art_row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        art_row.set_margin_top(6);
        art_row.append(&art_label);
        art_row.append(&art_switch);
        page.append(&art_row);

        let saves_switch = gtk::Switch::builder()
            .active(self.state.borrow().config.settings.epic_cloud_saves)
            .valign(gtk::Align::Center)
            .css_classes(["glass-switch"])
            .build();
        let app = Rc::clone(self);
        saves_switch.connect_active_notify(move |s| {
            app.state.borrow_mut().config.settings.epic_cloud_saves = s.is_active();
            app.save_config();
        });
        let saves_label = text_label("Sync Epic cloud saves when playing", "row-title");
        saves_label.set_hexpand(true);
        let saves_row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        saves_row.set_margin_top(6);
        saves_row.append(&saves_label);
        saves_row.append(&saves_switch);
        page.append(&saves_row);
        self.append_install_dir(page);
        self.append_maintenance(page);
        self.append_about(page);
    }

    fn append_install_dir(self: &Rc<Self>, page: &gtk::Box) {
        let label = text_label("DEFAULT INSTALL FOLDER", "field-label");
        label.set_margin_top(10);
        page.append(&label);

        let current = self.state.borrow().config.settings.install_root();
        let entry = glass_entry("/path/to/Games", &current.to_string_lossy());
        entry.set_editable(false);
        let browse = pill_button("Browse", "glass-pill");
        let reset = pill_button("Reset", "glass-pill");

        {
            let (app, entry) = (Rc::clone(self), entry.clone());
            browse.connect_clicked(move |_| {
                let start = app.state.borrow().config.settings.install_root();
                let (app, entry) = (Rc::clone(&app), entry.clone());
                pick_folder(&app.window.clone(), "Default install folder", Some(&start), move |path| {
                    entry.set_text(&path);
                    app.state.borrow_mut().config.settings.install_dir = path;
                    app.save_config();
                });
            });
        }
        {
            let (app, entry) = (Rc::clone(self), entry.clone());
            reset.connect_clicked(move |_| {
                app.state.borrow_mut().config.settings.install_dir = String::new();
                app.save_config();
                entry.set_text(&model::games_root().to_string_lossy());
            });
        }

        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.append(&entry);
        row.append(&browse);
        row.append(&reset);
        page.append(&row);
    }

    fn append_maintenance(self: &Rc<Self>, page: &gtk::Box) {
        let title = text_label("Maintenance", "row-title");
        title.set_hexpand(true);
        title.set_valign(gtk::Align::Center);

        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        row.set_margin_top(6);
        row.append(&title);
        row.append(&self.history_clear_button());
        row.append(&self.clean_button());
        page.append(&row);
    }

    fn history_clear_button(self: &Rc<Self>) -> gtk::Button {
        const CONFIRM_SECS: u32 = 3;

        let button = pill_button("Clear history", "glass-pill");
        button.set_valign(gtk::Align::Center);

        let arm_token = Rc::new(Cell::new(0u32));
        let armed = Rc::new(Cell::new(false));
        let app = Rc::clone(self);
        button.connect_clicked(move |button| {
            let token = arm_token.get().wrapping_add(1);
            arm_token.set(token);

            if !armed.replace(true) {
                button.set_label("Click again to confirm");
                let weak = button.downgrade();
                let (arm_token, armed) = (Rc::clone(&arm_token), Rc::clone(&armed));
                glib::timeout_add_seconds_local_once(CONFIRM_SECS, move || {
                    if arm_token.get() == token {
                        armed.set(false);
                        if let Some(button) = weak.upgrade() {
                            button.set_label("Clear history");
                        }
                    }
                });
                return;
            }

            armed.set(false);
            button.set_label("Clear history");
            let save_err = {
                let mut st = app.state.borrow_mut();
                st.library.clear_history();
                st.library.save().err()
            };
            app.rebuild_recent();
            app.rebuild_profile();
            match save_err {
                Some(err) => app.toast(&format!("Could not save library: {err}")),
                None => app.toast("History cleared."),
            }
        });
        button
    }

    fn clean_button(self: &Rc<Self>) -> gtk::Button {
        let button = pill_button("Cleanup", "glass-pill");
        button.set_valign(gtk::Align::Center);

        let app = Rc::clone(self);
        button.connect_clicked(move |_| {
            let mut busy: HashSet<String> = {
                let st = app.state.borrow();
                st.running.union(&st.launching).cloned().collect()
            };
            busy.extend(app.art_inflight.borrow().iter().cloned());
            let report = clean::run(&app.state.borrow().library, &busy);
            app.toast(&report.summary());
        });
        button
    }

    pub(super) fn open_link(self: &Rc<Self>, uri: &str) {
        let app = Rc::clone(self);
        gtk::UriLauncher::new(uri).launch(
            Some(&self.window),
            gio::Cancellable::NONE,
            move |result| {
                if result.is_err() {
                    app.toast("Unable to Open Link");
                }
            },
        );
    }

    fn append_about(self: &Rc<Self>, page: &gtk::Box) {
        let divider = gtk::Separator::new(gtk::Orientation::Horizontal);
        divider.set_margin_top(10);
        page.append(&divider);

        page.append(&text_label("ABOUT", "field-label"));
        page.append(&text_label(
            &format!("{} {}", model::APP_NAME, env!("CARGO_PKG_VERSION")),
            "row-title",
        ));

        let blurb = text_label(
            "A lightweight Linux game launcher built with Rust and GTK4, featuring Proton support, native Linux games, playtime tracking, and session history.",
            "muted",
        );
        blurb.set_wrap(true);
        blurb.set_wrap_mode(gtk::pango::WrapMode::WordChar);
        page.append(&blurb);

        page.append(&text_label(
            "Glassveil is free and open source. If you like it, you can support its development.",
            "muted",
        ));

        let patreon = icon_pill_button("Support on Patreon", ICON_PATREON, "launch-pill");
        let app = Rc::clone(self);
        patreon.connect_clicked(move |_| app.open_link(SUPPORT_PATREON));
        let kofi = icon_pill_button("Support on Ko-fi", ICON_KOFI, "launch-pill");
        let app = Rc::clone(self);
        kofi.connect_clicked(move |_| app.open_link(SUPPORT_KOFI));

        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        buttons.set_margin_top(4);
        buttons.append(&patreon);
        buttons.append(&kofi);
        page.append(&buttons);
    }
}
