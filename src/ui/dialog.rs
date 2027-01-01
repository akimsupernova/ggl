use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;

use gtk4 as gtk;
use gtk::prelude::*;
use gtk::{gdk, glib};

use super::pages::{panel, toggle_row};
use super::widgets::{clear, cover_widget, framed, glass_entry, load_texture, pick_file, pill_button, text_label};
use super::{App, CARD_HEIGHT, CARD_WIDTH};
use crate::artwork;
use crate::model::{self, Game, GameKind};

const WINDOWS_EXTENSIONS: [&str; 4] = ["exe", "bat", "msi", "cmd"];

fn browse_row(entry: &gtk::Entry, button: &gtk::Button) -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    row.append(entry);
    row.append(button);
    row
}

pub fn open(app: &Rc<App>, game_id: Option<&str>) {
    let existing = game_id.and_then(|id| app.state.borrow().library.game(id).cloned());
    let editing = existing.is_some();
    let base = existing.unwrap_or_else(|| Game {
        id: model::new_id(),
        ..Default::default()
    });

    let dialog = gtk::Window::builder()
        .transient_for(&app.window)
        .modal(true)
        .decorated(false)
        .resizable(false)
        .default_width(CARD_WIDTH)
        .css_classes(["glassveil-dialog"])
        .build();

    let name = glass_entry("Game name", &base.name);

    let kind_windows = gtk::ToggleButton::builder()
        .label("Windows · Proton")
        .focus_on_click(false)
        .css_classes(["glass-pill"])
        .build();
    let kind_native = gtk::ToggleButton::builder()
        .label("Native Linux")
        .focus_on_click(false)
        .css_classes(["glass-pill"])
        .build();
    kind_native.set_group(Some(&kind_windows));
    if base.kind == GameKind::Native {
        kind_native.set_active(true);
    } else {
        kind_windows.set_active(true);
    }
    let kind_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    kind_row.append(&kind_windows);
    kind_row.append(&kind_native);

    let exe = glass_entry("/path/to/game.exe or ./game.sh", &base.exe);
    let exe_browse = pill_button("Browse", "glass-pill");

    let proton_names: Rc<Vec<String>> =
        Rc::new(app.protons.borrow().iter().map(|p| p.name.clone()).collect());
    let mut items: Vec<&str> = vec!["Default"];
    items.extend(proton_names.iter().map(String::as_str));
    let proton_drop = gtk::DropDown::from_strings(&items);
    proton_drop.add_css_class("glass-drop");
    if let Some(index) = proton_names.iter().position(|n| *n == base.proton) {
        proton_drop.set_selected(index as u32 + 1);
    }
    let displays: Vec<(&str, gtk::ToggleButton)> = [("", "Auto"), ("wayland", "Wayland"), ("xwayland", "XWayland")]
        .into_iter()
        .map(|(value, label)| {
            let button = gtk::ToggleButton::builder()
                .label(label)
                .focus_on_click(false)
                .css_classes(["glass-pill"])
                .build();
            (value, button)
        })
        .collect();
    let display_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    for (value, button) in &displays {
        button.set_group(displays.first().map(|(_, first)| first).filter(|first| *first != button));
        button.set_active(*value == base.display);
        display_row.append(button);
    }
    if !displays.iter().any(|(_, button)| button.is_active())
        && let Some((_, auto)) = displays.first()
    {
        auto.set_active(true);
    }

    let extra = glass_entry(r#"Enter a command..."#, &base.extra);
    let cover = glass_entry("Optional cover", &base.cover);
    let cover_browse = pill_button("Browse", "glass-pill");
    let background = glass_entry("Optional background", &base.background);
    let background_browse = pill_button("Browse", "glass-pill");

    let error = text_label("", "dialog-error");
    error.set_wrap(true);
    error.set_hexpand(true);
    error.set_max_width_chars(40);

    {
        let (dialog, exe, name) = (dialog.clone(), exe.clone(), name.clone());
        let (windows, native) = (kind_windows.clone(), kind_native.clone());
        exe_browse.connect_clicked(move |_| {
            let (exe, name) = (exe.clone(), name.clone());
            let (windows, native) = (windows.clone(), native.clone());
            pick_file(&dialog, "Select the game executable", false, move |path| {
                exe.set_text(&path);
                let file = Path::new(&path);
                if name.text().trim().is_empty()
                    && let Some(stem) = file.file_stem().and_then(|s| s.to_str())
                {
                    name.set_text(stem);
                }
                let is_windows = file
                    .extension()
                    .and_then(|e| e.to_str())
                    .is_some_and(|e| WINDOWS_EXTENSIONS.contains(&e.to_lowercase().as_str()));
                if is_windows {
                    windows.set_active(true);
                } else {
                    native.set_active(true);
                }
            });
        });
    }
    for (button, entry, title) in [
        (&cover_browse, &cover, "Select cover image"),
        (&background_browse, &background, "Select background image"),
    ] {
        let (dialog, entry) = (dialog.clone(), entry.clone());
        button.connect_clicked(move |_| {
            let entry = entry.clone();
            pick_file(&dialog, title, true, move |path| entry.set_text(&path));
        });
    }

    let switch_for = |title: &str, description: &str, active: bool, program: Option<&str>| {
        let missing = program.is_some_and(|p| glib::find_program_in_path(p).is_none());
        let description = if missing { "Not installed on this system." } else { description };
        let (row, switch) = toggle_row(title, description, active);
        row.set_sensitive(!missing);
        (row, switch)
    };
    let (mangohud_row, mangohud) = switch_for(
        "MangoHud",
        "Show FPS and hardware usage in game",
        base.mangohud,
        Some("mangohud"),
    );
    let (gamemode_row, gamemode) = switch_for(
        "GameMode",
        "Ask system to prioritize the game",
        base.gamemode,
        Some("gamemoderun"),
    );
    let (hud_row, hud) = switch_for("Wineland HUD", "Built-in overlay of Proton Wineland", base.hud, None);
    let (wined3d_row, wined3d) = switch_for("WineD3D", "Use OpenGL instead of DXVK for old games", base.wined3d, None);
    let (log_row, proton_log) = switch_for("Proton log", "Write a debug log to ~/GGL/logs", base.proton_log, None);

    let general = panel("General", "Name and executable of the game");
    general.append(&text_label("Name", "row-title"));
    general.append(&name);
    general.append(&text_label("Type", "row-title"));
    general.append(&kind_row);
    general.append(&text_label("Executable", "row-title"));
    general.append(&browse_row(&exe, &exe_browse));

    let runtime = panel("Runtime", "Proton, display server and launch command");
    let proton_box = gtk::Box::new(gtk::Orientation::Vertical, 8);
    proton_box.append(&text_label("Proton version", "row-title"));
    proton_box.append(&proton_drop);
    proton_box.append(&text_label("Display", "row-title"));
    proton_box.append(&display_row);
    runtime.append(&proton_box);
    runtime.append(&text_label("Env / command", "row-title"));
    runtime.append(&extra);

    let options = panel("Options", "Switches applied when the game starts");
    for row in [&mangohud_row, &gamemode_row, &hud_row, &wined3d_row, &log_row] {
        options.append(row);
    }

    let windows_only = [proton_box.clone(), hud_row, wined3d_row, log_row];
    let show_windows_only = move |visible: bool| {
        for widget in &windows_only {
            widget.set_visible(visible);
        }
    };
    show_windows_only(kind_windows.is_active());
    kind_windows.connect_toggled(move |b| show_windows_only(b.is_active()));

    let artwork_page = panel("Artwork", "Cover and background");
    for (title, entry, browse, width, height) in [
        ("Cover", &cover, &cover_browse, 72, 72),
        ("Background", &background, &background_browse, 128, 72),
    ] {
        let preview = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        preview.set_valign(gtk::Align::End);
        let refresh = {
            let preview = preview.clone();
            move |path: &str| {
                clear(&preview);
                let thumb = framed(&cover_widget(load_texture(path).as_ref(), ""), width, height);
                thumb.add_css_class("thumb");
                preview.append(&thumb);
            }
        };
        refresh(&entry.text());
        entry.connect_changed(move |entry| refresh(&entry.text()));
        let field = gtk::Box::new(gtk::Orientation::Vertical, 8);
        field.set_hexpand(true);
        field.set_valign(gtk::Align::Center);
        field.append(&text_label(title, "row-title"));
        field.append(&browse_row(entry, browse));
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 14);
        row.append(&preview);
        row.append(&field);
        artwork_page.append(&row);
    }

    let save = pill_button("Save", "launch-pill");
    let cancel = pill_button("Cancel", "glass-pill");
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    actions.add_css_class("dialog-actions");
    if editing {
        let delete = pill_button("Remove", "danger-pill");
        let armed = Rc::new(Cell::new(false));
        let confirm_label = if base.kind == GameKind::Windows {
            "Remove entry and prefix?"
        } else {
            "Click again to confirm"
        };
        let (app, id, weak) = (Rc::clone(app), base.id.clone(), dialog.downgrade());
        delete.connect_clicked(move |button| {
            if armed.get() {
                app.remove_game(&id);
                if let Some(dialog) = weak.upgrade() {
                    dialog.close();
                }
            } else {
                armed.set(true);
                button.set_label(confirm_label);
            }
        });
        actions.append(&delete);
    }
    if editing && base.kind == GameKind::Windows && !base.exe.is_empty() {
        let run_exe = pill_button("Run exe on prefix", "glass-pill");
        run_exe.set_halign(gtk::Align::Start);
        let (app, id, weak) = (Rc::clone(app), base.id.clone(), dialog.downgrade());
        run_exe.connect_clicked(move |_| {
            let Some(dialog) = weak.upgrade() else { return };
            let (app, id, weak) = (Rc::clone(&app), id.clone(), weak.clone());
            pick_file(&dialog, "Select the exe to run on the prefix", false, move |path| {
                app.run_in_prefix(&id, &path);
                if let Some(dialog) = weak.upgrade() {
                    dialog.close();
                }
            });
        });
        runtime.append(&run_exe);
    }
    actions.append(&error);
    actions.append(&cancel);
    actions.append(&save);

    {
        let (app, base, weak) = (Rc::clone(app), base.clone(), dialog.downgrade());
        let (name, exe, extra) = (name.clone(), exe.clone(), extra.clone());
        let (cover, background, error) = (cover.clone(), background.clone(), error.clone());
        let windows = kind_windows.clone();
        let displays = displays.clone();
        let (mangohud, gamemode, hud) = (mangohud.clone(), gamemode.clone(), hud.clone());
        let (wined3d, proton_log) = (wined3d.clone(), proton_log.clone());
        let (proton_drop, proton_names) = (proton_drop.clone(), Rc::clone(&proton_names));
        save.connect_clicked(move |_| {
            let name_text = name.text().trim().to_owned();
            let exe_text = exe.text().trim().to_owned();
            if name_text.is_empty() {
                error.set_text("Enter a name for the game.");
                return;
            }
            let exe_path = Path::new(&exe_text);
            if !exe_path.is_absolute() || !exe_path.is_file() {
                error.set_text("Executable not found. Use a full path or press Browse.");
                return;
            }
            let kind = if windows.is_active() {
                GameKind::Windows
            } else {
                GameKind::Native
            };
            let picked = proton_drop.selected() as usize;
            let proton = if kind == GameKind::Windows && picked > 0 {
                proton_names.get(picked - 1).cloned().unwrap_or_default()
            } else {
                String::new()
            };
            let mut game = base.clone();
            game.name = name_text;
            game.kind = kind;
            game.exe = exe_text;
            game.proton = proton;
            game.extra = extra.text().trim().to_owned();
            game.cover = cover.text().trim().to_owned();
            game.background = background.text().trim().to_owned();
            game.display = displays
                .iter()
                .find(|(_, button)| button.is_active())
                .map(|(value, _)| (*value).to_owned())
                .unwrap_or_default();
            game.mangohud = mangohud.is_active();
            game.gamemode = gamemode.is_active();
            game.hud = hud.is_active();
            game.wined3d = wined3d.is_active();
            game.proton_log = proton_log.is_active();
            let art_inputs_changed = game.name != base.name
                || (game.cover.is_empty() && !base.cover.is_empty())
                || (game.background.is_empty() && !base.background.is_empty());
            if art_inputs_changed {
                game.art_checked = false;
            }
            app.forget_texture(&game.cover);
            app.forget_texture(&game.background);
            app.upsert_game(game);
            if let Some(dialog) = weak.upgrade() {
                dialog.close();
            }
        });
    }
    {
        let weak = dialog.downgrade();
        cancel.connect_clicked(move |_| {
            if let Some(dialog) = weak.upgrade() {
                dialog.close();
            }
        });
    }
    let keys = gtk::EventControllerKey::new();
    {
        let weak = dialog.downgrade();
        keys.connect_key_pressed(move |_, key, _, _| {
            if key == gdk::Key::Escape {
                if let Some(dialog) = weak.upgrade() {
                    dialog.close();
                }
                return gtk::glib::Propagation::Stop;
            }
            gtk::glib::Propagation::Proceed
        });
    }
    dialog.add_controller(keys);

    let autofill = pill_button("Auto fill artwork", "glass-pill");
    autofill.set_halign(gtk::Align::Start);
    {
        let (app, cover, background, error) =
            (Rc::clone(app), cover.clone(), background.clone(), error.clone());
        let (name, id) = (name.clone(), base.id.clone());
        autofill.connect_clicked(move |button| {
            let name_text = name.text().trim().to_owned();
            if name_text.is_empty() {
                error.set_text("Enter the game name first.");
                return;
            }
            let want_cover = cover.text().trim().is_empty();
            let want_background = background.text().trim().is_empty();
            if !want_cover && !want_background {
                error.set_text("Cover and background are already set. Clear a field to fill it automatically.");
                return;
            }
            error.set_text("");
            button.set_sensitive(false);
            button.set_label("Searching...");

            let (tx, rx) = async_channel::bounded(1);
            let job_id = id.clone();
            std::thread::spawn(move || {
                let art = artwork::fetch(&artwork::Request {
                    game_id: &job_id,
                    name: &name_text,
                    want_cover,
                    want_background,
                });
                let _ = tx.send_blocking(art);
            });

            let (button, cover, background, error, app) = (
                button.clone(),
                cover.clone(),
                background.clone(),
                error.clone(),
                Rc::clone(&app),
            );
            glib::spawn_future_local(async move {
                let Ok(art) = rx.recv().await else { return };
                button.set_sensitive(true);
                button.set_label("Auto fill artwork");
                let mut found = false;
                if let Some(path) = art.cover {
                    let path = path.to_string_lossy().into_owned();
                    app.forget_texture(&path);
                    cover.set_text(&path);
                    found = true;
                }
                if let Some(path) = art.background {
                    let path = path.to_string_lossy().into_owned();
                    app.forget_texture(&path);
                    background.set_text(&path);
                    found = true;
                }
                if !found {
                    error.set_text("No artwork found for this name.");
                }
            });
        });
    }
    artwork_page.append(&autofill);

    let sidebar = gtk::Box::new(gtk::Orientation::Vertical, 6);
    sidebar.add_css_class("side-bar");
    let heading = text_label(if editing { "Edit game" } else { "Add game" }, "dialog-title");
    heading.set_margin_start(10);
    heading.set_margin_bottom(10);
    let handle = gtk::WindowHandle::new();
    handle.set_child(Some(&heading));
    sidebar.append(&handle);

    let stack = gtk::Stack::builder()
        .transition_type(gtk::StackTransitionType::Crossfade)
        .hexpand(true)
        .vexpand(true)
        .css_classes(["profile-body"])
        .build();
    let mut first: Option<gtk::ToggleButton> = None;
    for (id, title, icon, content) in [
        ("general", "General", "applications-games-symbolic", &general),
        ("runtime", "Runtime", "system-run-symbolic", &runtime),
        ("options", "Options", "preferences-system-symbolic", &options),
        ("artwork", "Artwork", "image-x-generic-symbolic", &artwork_page),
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
        item.set_active(first.is_none());
        let stack = stack.clone();
        item.connect_toggled(move |button| {
            if button.is_active() {
                stack.set_visible_child_name(id);
            }
        });
        sidebar.append(&item);
        first.get_or_insert(item);
    }

    let main = gtk::Box::new(gtk::Orientation::Vertical, 0);
    main.append(&stack);
    main.append(&actions);
    let root = gtk::Box::builder()
        .height_request(CARD_HEIGHT + 40)
        .overflow(gtk::Overflow::Hidden)
        .css_classes(["dialog-card"])
        .build();
    root.append(&sidebar);
    root.append(&main);

    dialog.set_child(Some(&root));
    dialog.present();
    name.grab_focus();
}
