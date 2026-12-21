use std::cell::Cell;
use std::path::Path;
use std::rc::Rc;

use gtk4 as gtk;
use gtk::prelude::*;
use gtk::{gdk, glib};

use super::widgets::{glass_entry, pick_file, pill_button, text_label};
use super::App;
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
        .default_width(580)
        .css_classes(["glassveil-dialog"])
        .build();

    let heading = text_label(if editing { "Edit game" } else { "Add game" }, "dialog-title");
    heading.set_hexpand(true);
    let head_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    head_row.append(&heading);
    let handle = gtk::WindowHandle::new();
    handle.set_child(Some(&head_row));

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
    let proton_box = gtk::Box::new(gtk::Orientation::Vertical, 6);
    proton_box.append(&text_label("PROTON VERSION", "field-label"));
    proton_box.append(&proton_drop);
    proton_box.set_sensitive(kind_windows.is_active());
    {
        let proton_box = proton_box.clone();
        kind_windows.connect_toggled(move |b| proton_box.set_sensitive(b.is_active()));
    }

    let extra = glass_entry(r#"Enter a command..."#, &base.extra);
    let cover = glass_entry("Optional cover", &base.cover);
    let cover_browse = pill_button("Browse", "glass-pill");
    let background = glass_entry("Optional background", &base.background);
    let background_browse = pill_button("Browse", "glass-pill");

    let error = text_label("", "dialog-error");
    error.set_wrap(true);

    {
        let (dialog, exe, name) = (dialog.clone(), exe.clone(), name.clone());
        let (windows, native) = (kind_windows.clone(), kind_native.clone());
        exe_browse.connect_clicked(move |_| {
            let (exe, name) = (exe.clone(), name.clone());
            let (windows, native) = (windows.clone(), native.clone());
            pick_file(&dialog, "Select the game executable", false, move |path| {
                exe.set_text(&path);
                let file = Path::new(&path);
                if name.text().trim().is_empty() {
                    if let Some(stem) = file.file_stem().and_then(|s| s.to_str()) {
                        name.set_text(stem);
                    }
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

    let save = pill_button("Save", "launch-pill");
    let cancel = pill_button("Cancel", "glass-pill");
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    actions.set_margin_top(-6);
    if editing && !base.needs_download() {
        let initial_label = if base.is_epic() { "Uninstall" } else { "Remove" };
        let delete = pill_button(initial_label, "danger-pill");
        let armed = Rc::new(Cell::new(false));
        let confirm_label = if base.is_epic() {
            "Press again to uninstall"
        } else if base.kind == GameKind::Windows {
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
    if editing && base.is_epic() && !base.needs_download() {
        let repair = pill_button("Repair game files", "glass-pill");
        let armed = Rc::new(Cell::new(false));
        let (app, epic_app, weak) = (Rc::clone(app), base.epic_app.clone(), dialog.downgrade());
        repair.connect_clicked(move |button| {
            if armed.get() {
                app.epic_repair(&epic_app);
                if let Some(dialog) = weak.upgrade() {
                    dialog.close();
                }
            } else {
                armed.set(true);
                button.set_label("Click again to repair");
            }
        });
        actions.append(&repair);
    }
    if editing && base.kind == GameKind::Windows && !base.exe.is_empty() {
        let run_exe = pill_button("Run exe on prefix", "glass-pill");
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
        actions.append(&run_exe);
    }
    actions.append(&gtk::Box::builder().hexpand(true).build());
    actions.append(&cancel);
    actions.append(&save);

    {
        let (app, base, weak) = (Rc::clone(app), base.clone(), dialog.downgrade());
        let (name, exe, extra) = (name.clone(), exe.clone(), extra.clone());
        let (cover, background, error) = (cover.clone(), background.clone(), error.clone());
        let windows = kind_windows.clone();
        let (proton_drop, proton_names) = (proton_drop.clone(), Rc::clone(&proton_names));
        save.connect_clicked(move |_| {
            let name_text = name.text().trim().to_owned();
            let exe_text = exe.text().trim().to_owned();
            if name_text.is_empty() {
                error.set_text("Enter a name for the game.");
                return;
            }
            let exe_path = Path::new(&exe_text);
            if !(base.needs_download() && exe_text.is_empty())
                && (!exe_path.is_absolute() || !exe_path.is_file())
            {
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

    let card = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(8)
        .css_classes(["glass-card"])
        .build();
    card.append(&text_label("NAME", "field-label"));
    card.append(&name);
    card.append(&text_label("TYPE", "field-label"));
    card.append(&kind_row);
    card.append(&text_label("EXECUTABLE", "field-label"));
    card.append(&browse_row(&exe, &exe_browse));
    card.append(&proton_box);
    card.append(&text_label("ENV / COMMAND", "field-label"));
    card.append(&extra);
    card.append(&text_label("COVER", "field-label"));
    card.append(&browse_row(&cover, &cover_browse));
    card.append(&text_label("BACKGROUND", "field-label"));
    card.append(&browse_row(&background, &background_browse));

    let autofill = pill_button("Auto fill artwork", "glass-pill");
    autofill.set_halign(gtk::Align::Start);
    {
        let (app, cover, background, error) =
            (Rc::clone(app), cover.clone(), background.clone(), error.clone());
        let (name, id, epic_app) = (name.clone(), base.id.clone(), base.epic_app.clone());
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

            let urls = {
                let library = app.epic_library.borrow();
                let epic = library
                    .iter()
                    .find(|e| !epic_app.is_empty() && e.app_name == epic_app);
                let urls = (
                    epic.map(|e| e.cover_urls.clone()).unwrap_or_default(),
                    epic.map(|e| e.background_urls.clone()).unwrap_or_default(),
                );
                urls
            };
            let (cover_urls, background_urls) = urls;
            let (tx, rx) = async_channel::bounded(1);
            let job_id = id.clone();
            std::thread::spawn(move || {
                let art = artwork::fetch(&artwork::Request {
                    game_id: &job_id,
                    name: &name_text,
                    want_cover,
                    want_background,
                    cover_urls: &cover_urls,
                    background_urls: &background_urls,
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
    card.append(&autofill);

    let root = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(4)
        .margin_top(22)
        .margin_bottom(22)
        .margin_start(22)
        .margin_end(22)
        .build();
    root.append(&handle);
    root.append(&card);
    root.append(&error);
    root.append(&actions);

    dialog.set_child(Some(&root));
    dialog.present();
    name.grab_focus();
}
