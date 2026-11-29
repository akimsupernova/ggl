mod launcher;
mod model;
mod ui;

use gtk4 as gtk;
use gtk::glib;
use gtk::prelude::*;

fn main() -> glib::ExitCode {
    let app = gtk::Application::builder()
        .application_id(ui::APP_ID)
        .build();
    app.connect_startup(|_| ui::load_css());
    app.connect_activate(|app| match app.active_window() {
        Some(window) => window.present(),
        None => ui::build(app),
    });
    app.run()
}
