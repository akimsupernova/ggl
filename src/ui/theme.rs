use gtk4 as gtk;
use gtk::gdk;

use crate::model::Settings;

pub const ACCENTS: [(&str, &str, &str); 9] = [
    ("White", "#ffffff", "#1c2c6b"),
    ("Coral", "#ff7a66", "#2a0b06"),
    ("Blue", "#3d8bff", "#ffffff"),
    ("Green", "#2fd07a", "#04240f"),
    ("Yellow", "#ffd43b", "#2b2100"),
    ("Orange", "#ff922b", "#2b1200"),
    ("Red", "#f0424f", "#ffffff"),
    ("Purple", "#a970ff", "#ffffff"),
    ("Cyan", "#2fd6e8", "#032a30"),
];

pub fn apply(provider: &gtk::CssProvider, settings: &Settings) {
    let (_, accent, ink) = ACCENTS
        .into_iter()
        .find(|(name, ..)| *name == settings.accent)
        .unwrap_or(ACCENTS[0]);
    let mut css = format!(
        ".nav-pill:checked, .glass-pill:checked, .launch-pill, .launch-pill:hover {{ background-color: {accent}; color: {ink}; }}
         switch.glass-switch:checked {{ background-color: {accent}; }}
         switch.glass-switch:checked slider {{ background-color: {ink}; }}
         progressbar.glass-bar progress {{ background-color: {accent}; }}
         .badge {{ background-color: {accent}; color: {ink}; }}
         .side-item:checked {{ border-color: {accent}; box-shadow: 0 0 12px alpha({accent}, 0.45); }}
        "
    );
    if settings.focus_rings {
        css.push_str(&format!(
            "button:focus-visible, switch:focus-visible {{ outline: 3px solid {accent}; outline-offset: 2px; }}"
        ));
    }
    provider.load_from_string(&css);
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION + 1,
        );
    }
}
