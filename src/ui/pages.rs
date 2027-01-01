use std::cell::Cell;
use std::collections::HashSet;
use std::rc::Rc;

use gtk4 as gtk;
use gtk::prelude::*;
use gtk::{gio, glib};

use super::widgets::{avatar_widget, clear, cover_widget, framed, glass_entry, icon_pill_button, pick_file, pill_button, text_label};
use super::net::proton_progress_view;
use super::theme;
use super::{App, CARD_HEIGHT};
use crate::clean;
use crate::launcher;
use crate::model;
use crate::proton_dl;

const SUPPORT_PATREON: &str = "https://patreon.com/powdurst";
const SUPPORT_KOFI: &str = "https://ko-fi.com/akimpng";
const ICON_PATREON: &[u8] = include_bytes!("../../assets/patreon.png");
const ICON_KOFI: &[u8] = include_bytes!("../../assets/kofi.png");

fn panel(title: &str, description: &str) -> gtk::Box {
    let page = gtk::Box::new(gtk::Orientation::Vertical, 12);
    page.append(&text_label(title, "profile-name"));
    let about = text_label(description, "profile-subtitle");
    about.set_margin_bottom(8);
    page.append(&about);
    page
}

fn toggle_row(title: &str, description: &str, active: bool) -> (gtk::Box, gtk::Switch) {
    let switch = gtk::Switch::builder()
        .active(active)
        .valign(gtk::Align::Center)
        .css_classes(["glass-switch"])
        .build();
    let text = gtk::Box::new(gtk::Orientation::Vertical, 2);
    text.set_hexpand(true);
    text.append(&text_label(title, "row-title"));
    text.append(&text_label(description, "muted"));
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 14);
    row.append(&text);
    row.append(&switch);
    (row, switch)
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
        page.add_css_class("profile-page");

        let (profile, game_count, session_count, total, top) = {
            let st = self.state.borrow();
            let mut top: Vec<(String, u64, String, String)> = st
                .library
                .games
                .iter()
                .filter(|g| g.playtime_secs > 0)
                .map(|g| {
                    let (cover, background) = (&g.cover, &g.background);
                    (
                        g.name.clone(),
                        g.playtime_secs,
                        if cover.is_empty() { background } else { cover }.clone(),
                        if background.is_empty() { cover } else { background }.clone(),
                    )
                })
                .collect();
            top.sort_by_key(|(_, secs, ..)| std::cmp::Reverse(*secs));
            top.truncate(5);
            (
                st.config.profile.clone(),
                st.library.games.len(),
                st.library.sessions.len(),
                st.library.total_playtime(),
                top,
            )
        };

        let banner_texture = top.first().and_then(|(.., background)| self.texture(background));
        let banner = cover_widget(banner_texture.as_ref(), "");
        let hero = framed(&banner, -1, 160);

        let fade = gtk::Box::builder()
            .can_target(false)
            .css_classes(["profile-fade"])
            .build();
        hero.add_overlay(&fade);

        let texture = self.texture(&profile.avatar);
        let avatar = avatar_widget(texture.as_ref(), &profile.name, 88);
        let mut builder = gtk::Button::builder();
        if let Some(pointer) = gtk::gdk::Cursor::from_name("pointer", None) {
            builder = builder.cursor(&pointer);
        }
        let avatar_btn = builder
            .child(&avatar)
            .tooltip_text("Change picture")
            .halign(gtk::Align::Start)
            .valign(gtk::Align::End)
            .margin_start(28)
            .css_classes(["avatar-button"])
            .build();
        let app = Rc::clone(self);
        avatar_btn.connect_clicked(move |_| {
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
        hero.add_overlay(&avatar_btn);
        page.append(&hero);

        let name = text_label(&profile.name, "profile-name");
        name.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let subtitle = text_label(&profile.tag, "profile-subtitle");
        subtitle.set_visible(!profile.tag.trim().is_empty());
        let identity = gtk::Box::new(gtk::Orientation::Vertical, 4);
        identity.set_hexpand(true);
        identity.append(&name);
        identity.append(&subtitle);

        let head = gtk::Box::new(gtk::Orientation::Horizontal, 16);
        head.append(&identity);
        if !top.is_empty() {
            let chip = gtk::Box::builder()
                .valign(gtk::Align::Center)
                .css_classes(["games-chip"])
                .build();
            let thumbs = gtk::Fixed::new();
            for (index, (game_name, _, cover, _)) in (0..3).zip(&top) {
                let art = self.texture(cover);
                let thumb = framed(&cover_widget(art.as_ref(), ""), 28, 28);
                thumb.add_css_class("chip-thumb");
                thumb.set_tooltip_text(Some(game_name));
                thumbs.put(&thumb, f64::from(index * 20), 0.0);
            }
            chip.append(&thumbs);
            chip.append(&text_label("Most played", "chip-label"));
            head.append(&chip);
        }

        let stats = gtk::Box::new(gtk::Orientation::Horizontal, 28);
        stats.set_hexpand(true);
        for (index, (value, caption)) in [
            (model::fmt_duration(total), "played"),
            (game_count.to_string(), "games"),
            (session_count.to_string(), "sessions"),
        ]
        .into_iter()
        .enumerate()
        {
            if index > 0 {
                stats.append(&gtk::Separator::new(gtk::Orientation::Vertical));
            }
            let block = gtk::Box::new(gtk::Orientation::Vertical, 2);
            for (text, class) in [(value.as_str(), "stat-value"), (caption, "stat-caption")] {
                let label = text_label(text, class);
                label.set_xalign(0.5);
                block.append(&label);
            }
            stats.append(&block);
        }

        let edit = pill_button("Edit profile", "launch-pill");
        edit.set_valign(gtk::Align::Center);
        let actions = gtk::Box::new(gtk::Orientation::Horizontal, 16);
        actions.append(&stats);
        actions.append(&edit);

        let name_entry = glass_entry("Display name", &profile.name);
        name_entry.set_max_length(24);
        let tag_entry = glass_entry("Title, for example ULTIMATE", &profile.tag);
        tag_entry.set_max_length(16);

        let app = Rc::clone(self);
        let name_label = name.clone();
        name_entry.connect_changed(move |entry| {
            name_label.set_text(&entry.text());
            app.state.borrow_mut().config.profile.name = entry.text().to_string();
            app.save_config();
            app.refresh_header();
        });
        let app = Rc::clone(self);
        tag_entry.connect_changed(move |entry| {
            let text = entry.text();
            subtitle.set_text(&text);
            subtitle.set_visible(!text.trim().is_empty());
            app.state.borrow_mut().config.profile.tag = text.to_string();
            app.save_config();
            app.refresh_header();
        });

        let remove = pill_button("Remove picture", "glass-pill");
        remove.set_halign(gtk::Align::Start);
        let app = Rc::clone(self);
        remove.connect_clicked(move |_| {
            app.state.borrow_mut().config.profile.avatar.clear();
            app.save_config();
            app.refresh_header();
            app.rebuild_profile();
        });

        let form = gtk::Box::new(gtk::Orientation::Vertical, 8);
        form.append(&text_label("Display name", "stat-caption"));
        form.append(&name_entry);
        form.append(&text_label("Title", "stat-caption"));
        form.append(&tag_entry);
        form.append(&remove);
        let revealer = gtk::Revealer::builder()
            .child(&form)
            .transition_type(gtk::RevealerTransitionType::SlideDown)
            .build();
        let target = revealer.clone();
        edit.connect_clicked(move |button| {
            let open = !target.reveals_child();
            target.set_reveal_child(open);
            button.set_label(if open { "Done" } else { "Edit profile" });
        });

        let body = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(22)
            .css_classes(["profile-body"])
            .build();
        body.append(&head);
        body.append(&actions);
        body.append(&revealer);

        if let Some(max) = top.first().map(|(_, secs, ..)| *secs) {
            body.append(&gtk::Separator::new(gtk::Orientation::Horizontal));
            for (game_name, secs, ..) in &top {
                let label = text_label(game_name, "row-title");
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
                body.append(&row);
            }
        }
        page.append(&body);
    }

    pub fn rebuild_settings(self: &Rc<Self>) {
        let root = &self.w.settings_box;
        *self.proton_dl_widgets.borrow_mut() = None;
        clear(root);
        root.add_css_class("profile-page");

        let themes = panel("Themes", "Customize how the launcher looks.");
        themes.append(&text_label("Accent color", "row-title"));
        let swatches = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        let current_accent = self.state.borrow().config.settings.accent.clone();
        let mut first_swatch: Option<gtk::ToggleButton> = None;
        for (name, ..) in theme::ACCENTS {
            let swatch = gtk::ToggleButton::builder()
                .tooltip_text(name)
                .css_classes(["swatch", &format!("swatch-{}", name.to_lowercase())])
                .build();
            swatch.set_group(first_swatch.as_ref());
            swatch.set_active(name == current_accent);
            let app = Rc::clone(self);
            swatch.connect_toggled(move |button| {
                if button.is_active() {
                    app.state.borrow_mut().config.settings.accent = name.to_owned();
                    app.save_config();
                    app.apply_theme();
                }
            });
            swatches.append(&swatch);
            first_swatch.get_or_insert(swatch);
        }
        themes.append(&swatches);

        let (animations, focus_rings) = {
            let st = self.state.borrow();
            (st.config.settings.animations, st.config.settings.focus_rings)
        };
        let (row, switch) = toggle_row(
            "Smooth animations",
            "Fluid transitions for the shelf and pages.",
            animations,
        );
        let app = Rc::clone(self);
        switch.connect_active_notify(move |s| {
            app.state.borrow_mut().config.settings.animations = s.is_active();
            app.save_config();
            app.apply_theme();
        });
        themes.append(&row);
        let (row, switch) = toggle_row(
            "Bold focus rings",
            "Make keyboard focus easier to see.",
            focus_rings,
        );
        let app = Rc::clone(self);
        switch.connect_active_notify(move |s| {
            app.state.borrow_mut().config.settings.focus_rings = s.is_active();
            app.save_config();
            app.apply_theme();
        });
        themes.append(&row);

        let proton = panel("Proton", "Choose and install the runtime for Windows games.");
        let general = panel("General", "Startup and artwork behavior.");
        let maintenance = panel("Maintenance", "Clear play history and unused files.");
        let about = panel("About", "Version and ways to support the project.");

        let page = &proton;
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

        let (fullscreen, artwork) = {
            let st = self.state.borrow();
            (st.config.settings.fullscreen, !st.config.settings.artwork_off)
        };
        let (row, switch) = toggle_row(
            "Start in fullscreen",
            "Open the launcher covering the whole screen.",
            fullscreen,
        );
        let app = Rc::clone(self);
        switch.connect_active_notify(move |s| {
            app.state.borrow_mut().config.settings.fullscreen = s.is_active();
            app.save_config();
        });
        general.append(&row);
        let (row, switch) = toggle_row(
            "Auto fill artwork",
            "Fetch missing covers and backgrounds.",
            artwork,
        );
        let app = Rc::clone(self);
        switch.connect_active_notify(move |s| {
            app.state.borrow_mut().config.settings.artwork_off = !s.is_active();
            app.save_config();
            if s.is_active() {
                app.autofill_missing_artwork();
            }
        });
        general.append(&row);

        self.append_maintenance(&maintenance);
        self.append_about(&about);

        let sidebar = gtk::Box::new(gtk::Orientation::Vertical, 6);
        sidebar.add_css_class("side-bar");
        let stack = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .hexpand(true)
            .css_classes(["profile-body"])
            .build();
        let selected = self.settings_section.borrow().clone();
        let mut first: Option<gtk::ToggleButton> = None;
        for (id, title, icon, content) in [
            ("themes", "Themes", "applications-graphics-symbolic", &themes),
            ("proton", "Proton", "applications-games-symbolic", &proton),
            ("general", "General", "preferences-system-symbolic", &general),
            ("maintenance", "Maintenance", "user-trash-symbolic", &maintenance),
            ("about", "About", "help-about-symbolic", &about),
        ] {
            stack.add_named(content, Some(id));
            let label = gtk::Box::new(gtk::Orientation::Horizontal, 10);
            label.append(&gtk::Image::from_icon_name(icon));
            label.append(&gtk::Label::new(Some(title)));
            let item = gtk::ToggleButton::builder()
                .child(&label)
                .css_classes(["side-item"])
                .build();
            item.set_group(first.as_ref());
            item.set_active(id == selected);
            let (app, stack) = (Rc::clone(self), stack.clone());
            item.connect_toggled(move |button| {
                if button.is_active() {
                    *app.settings_section.borrow_mut() = id.to_owned();
                    stack.set_visible_child_name(id);
                }
            });
            sidebar.append(&item);
            first.get_or_insert(item);
        }
        stack.set_visible_child_name(&selected);

        let layout = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        layout.set_height_request(CARD_HEIGHT);
        layout.append(&sidebar);
        layout.append(&stack);
        root.append(&layout);
    }

    fn append_maintenance(self: &Rc<Self>, page: &gtk::Box) {
        let title = text_label("History and unused files", "row-title");
        title.set_hexpand(true);
        title.set_valign(gtk::Align::Center);

        let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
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
            let mut busy: HashSet<String> = app.state.borrow().running.clone();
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
        blurb.set_max_width_chars(48);
        page.append(&blurb);

        let support = text_label(
            "Glassveil is free and open source. If you like it, you can support its development.",
            "muted",
        );
        support.set_wrap(true);
        support.set_max_width_chars(48);
        page.append(&support);

        let patreon = icon_pill_button("Support on Patreon", ICON_PATREON, "glass-pill");
        let app = Rc::clone(self);
        patreon.connect_clicked(move |_| app.open_link(SUPPORT_PATREON));
        let kofi = icon_pill_button("Support on Ko-fi", ICON_KOFI, "glass-pill");
        let app = Rc::clone(self);
        kofi.connect_clicked(move |_| app.open_link(SUPPORT_KOFI));

        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        buttons.set_margin_top(4);
        buttons.append(&patreon);
        buttons.append(&kofi);
        page.append(&buttons);
    }
}
