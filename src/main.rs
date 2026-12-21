mod artwork;
mod clean;
mod dlstore;
mod epic;
mod launcher;
mod model;
mod notify;
mod proton_dl;
mod tray;
mod ui;

use gtk4 as gtk;
use gtk::glib;
use gtk::prelude::*;

fn main() -> glib::ExitCode {
    let mut args = std::env::args().skip(1);
    if args.next().as_deref() == Some(epic::GUARD_ARG) {
        if let Some(owner) = args.next().and_then(|arg| arg.parse().ok()) {
            epic::run_guard(owner);
        }
        return glib::ExitCode::SUCCESS;
    }

    let app = gtk::Application::builder()
        .application_id(ui::APP_ID)
        .build();
    app.connect_startup(|_| ui::load_css());
    app.connect_activate(|app| match app.windows().first() {
        Some(window) => window.present(),
        None => ui::build(app),
    });
    app.run()
}
