use std::ffi::CString;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::rc::Rc;

use gtk4 as gtk;
use gtk::gdk;
use gtk::glib;
use gtk::prelude::*;

use super::widgets::{glass_entry, pick_folder, pill_button, text_label};
use super::App;

const GIB: f64 = 1024.0 * 1024.0 * 1024.0;

fn expand(text: &str) -> PathBuf {
    let text = text.trim();
    if text == "~" {
        return glib::home_dir();
    }
    match text.strip_prefix("~/") {
        Some(rest) => glib::home_dir().join(rest),
        None => PathBuf::from(text),
    }
}

fn c_path(path: &Path) -> Option<CString> {
    CString::new(path.as_os_str().as_bytes()).ok()
}

fn nearest_dir(path: &Path) -> Option<&Path> {
    path.ancestors().find(|p| p.is_dir())
}

fn free_bytes(path: &Path) -> Option<u64> {
    let probe = c_path(nearest_dir(path)?)?;
    let mut stat: libc::statvfs = unsafe { std::mem::zeroed() };
    let rc = unsafe { libc::statvfs(probe.as_ptr(), &mut stat) };
    if rc != 0 {
        return None;
    }
    Some((stat.f_bavail as u64).saturating_mul(stat.f_frsize as u64))
}

fn is_writable(dir: &Path) -> bool {
    match c_path(dir) {
        Some(path) => unsafe { libc::access(path.as_ptr(), libc::W_OK) == 0 },
        None => false,
    }
}

fn space_text(path: &Path) -> String {
    if !path.is_absolute() {
        return String::new();
    }
    match free_bytes(path) {
        Some(bytes) => format!("{:.1} GiB free on this drive", bytes as f64 / GIB),
        None => String::new(),
    }
}

fn validate(path: &Path) -> Result<(), String> {
    if path.as_os_str().is_empty() {
        return Err("Select Game Folder".to_owned());
    }
    if !path.is_absolute() {
        return Err("Use a full path, for example /mnt/games".to_owned());
    }
    if path.exists() && !path.is_dir() {
        return Err("Invalid Folder Path".to_owned());
    }
    let Some(probe) = nearest_dir(path) else {
        return Err("Location Not Found".to_owned());
    };
    if !is_writable(probe) {
        return Err(format!("You don't have permission to write to {}", probe.display()));
    }
    Ok(())
}

pub fn open(app: &Rc<App>, app_name: &str, title: &str) {
    let start = app.state.borrow().config.settings.install_root();

    let dialog = gtk::Window::builder()
        .transient_for(&app.window)
        .modal(true)
        .decorated(false)
        .resizable(false)
        .default_width(520)
        .css_classes(["glassveil-dialog"])
        .build();

    let heading = text_label("Install location", "dialog-title");
    heading.set_hexpand(true);
    let head_row = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    head_row.append(&heading);
    let handle = gtk::WindowHandle::new();
    handle.set_child(Some(&head_row));

    let game = text_label(title, "row-title");
    game.set_xalign(0.0);
    game.set_ellipsize(gtk::pango::EllipsizeMode::End);

    let entry = glass_entry("/path/to/Games", &start.to_string_lossy());
    let browse = pill_button("Browse", "glass-pill");
    let path_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    path_row.append(&entry);
    path_row.append(&browse);

    let space = text_label(&space_text(&start), "muted");
    space.set_xalign(0.0);
    let hint = text_label(
        "The game will be installed in its own folder inside the selected location. For the best Proton compatibility, use a Linux filesystem such as ext4, btrfs, or xfs.",
        "muted",
    );
    hint.set_wrap(true);
    hint.set_wrap_mode(gtk::pango::WrapMode::WordChar);
    hint.set_xalign(0.0);
    hint.set_max_width_chars(60);

    let error = text_label("", "dialog-error");
    error.set_wrap(true);
    error.set_xalign(0.0);

    {
        let space = space.clone();
        entry.connect_changed(move |field| {
            space.set_text(&space_text(&expand(field.text().as_str())));
        });
    }
    {
        let (dialog, entry) = (dialog.clone(), entry.clone());
        browse.connect_clicked(move |_| {
            let current = expand(entry.text().as_str());
            let entry = entry.clone();
            pick_folder(&dialog, "Choose where to install the game", Some(&current), move |path| {
                entry.set_text(&path);
            });
        });
    }

    let cancel = pill_button("Cancel", "glass-pill");
    let install = pill_button("Download", "launch-pill");
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    actions.append(&gtk::Box::builder().hexpand(true).build());
    actions.append(&cancel);
    actions.append(&install);

    let confirm: Rc<dyn Fn()> = {
        let (app, weak) = (Rc::clone(app), dialog.downgrade());
        let (entry, error) = (entry.clone(), error.clone());
        let (app_name, title) = (app_name.to_owned(), title.to_owned());
        Rc::new(move || {
            let base = expand(entry.text().as_str());
            if let Err(message) = validate(&base) {
                error.set_text(&message);
                return;
            }
            app.state.borrow_mut().config.settings.install_dir =
                base.to_string_lossy().into_owned();
            app.save_config();
            if let Some(dialog) = weak.upgrade() {
                dialog.close();
            }
            app.epic_install_to(&app_name, &title, base);
        })
    };
    {
        let confirm = Rc::clone(&confirm);
        install.connect_clicked(move |_| confirm());
    }
    {
        let confirm = Rc::clone(&confirm);
        entry.connect_activate(move |_| confirm());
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
                return glib::Propagation::Stop;
            }
            glib::Propagation::Proceed
        });
    }
    dialog.add_controller(keys);

    let card = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(8)
        .css_classes(["glass-card"])
        .build();
    card.append(&game);
    card.append(&text_label("INSTALL FOLDER", "field-label"));
    card.append(&path_row);
    card.append(&space);
    card.append(&hint);

    let root = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(10)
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
    install.grab_focus();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn expands_the_home_shortcut() {
        assert_eq!(expand("~/Games"), glib::home_dir().join("Games"));
        assert_eq!(expand("  /mnt/games  "), PathBuf::from("/mnt/games"));
        assert_eq!(expand("~"), glib::home_dir());
    }

    #[test]
    fn rejects_bad_install_folders() {
        assert!(validate(Path::new("")).is_err());
        assert!(validate(Path::new("games/relative")).is_err());
        assert!(validate(Path::new("/etc/hostname")).is_err());
    }

    #[test]
    fn accepts_a_writable_folder_that_does_not_exist_yet() {
        let dir = std::env::temp_dir().join("ggl-install-test").join("nested");
        assert!(validate(&dir).is_ok());
        assert!(free_bytes(&dir).is_some());
    }
}
