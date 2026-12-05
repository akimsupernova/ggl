use std::path::Path;

use gtk4 as gtk;
use gtk::prelude::*;
use gtk::{gdk, gio, glib};

pub fn load_texture(path: &str) -> Option<gdk::Texture> {
    if path.is_empty() {
        return None;
    }
    gdk::Texture::from_filename(path).ok()
}

pub fn clear(container: &gtk::Box) {
    while let Some(child) = container.first_child() {
        container.remove(&child);
    }
}

pub fn framed(content: &impl IsA<gtk::Widget>, width: i32, height: i32) -> gtk::Overlay {
    let overlay = gtk::Overlay::new();
    overlay.set_child(Some(&gtk::Box::new(gtk::Orientation::Horizontal, 0)));
    overlay.add_overlay(content);
    overlay.set_size_request(width, height);
    overlay.set_overflow(gtk::Overflow::Hidden);
    overlay
}

fn tone(name: &str) -> usize {
    name.bytes()
        .fold(0usize, |acc, b| acc.wrapping_mul(31).wrapping_add(usize::from(b)))
        % 8
}

pub fn cover_widget(texture: Option<&gdk::Texture>, name: &str) -> gtk::Widget {
    match texture {
        Some(texture) => {
            let picture = gtk::Picture::for_paintable(texture);
            picture.set_content_fit(gtk::ContentFit::Cover);
            picture.set_can_shrink(true);
            picture.upcast()
        }
        None => {
            let tone_class = format!("tone-{}", tone(name));
            let label = gtk::Label::builder()
                .label(name)
                .wrap(true)
                .wrap_mode(gtk::pango::WrapMode::WordChar)
                .justify(gtk::Justification::Center)
                .max_width_chars(10)
                .hexpand(true)
                .vexpand(true)
                .halign(gtk::Align::Center)
                .valign(gtk::Align::Center)
                .css_classes(["cover-name"])
                .build();
            let holder = gtk::Box::builder()
                .css_classes(["cover-fallback", tone_class.as_str()])
                .build();
            holder.append(&label);
            holder.upcast()
        }
    }
}

pub fn avatar_widget(texture: Option<&gdk::Texture>, _name: &str, size: i32) -> gtk::Widget {
    let inner: gtk::Widget = match texture {
        Some(texture) => {
            let picture = gtk::Picture::for_paintable(texture);
            picture.set_content_fit(gtk::ContentFit::Cover);
            picture.set_can_shrink(true);
            picture.upcast()
        }
        None => {
            let holder = gtk::Box::builder()
            .css_classes(["avatar-fallback"])
            .halign(gtk::Align::Fill)
            .valign(gtk::Align::Fill)
            .hexpand(true)
            .vexpand(true)
            .build();
            holder.upcast()
        }
    };
    let frame = framed(&inner, size, size);
    frame.add_css_class("avatar");
    frame.upcast()
}

pub fn text_label(text: &str, class: &str) -> gtk::Label {
    gtk::Label::builder()
        .label(text)
        .xalign(0.0)
        .css_classes([class])
        .build()
}

pub fn pill_button(label: &str, class: &str) -> gtk::Button {
    gtk::Button::builder()
        .label(label)
        .focus_on_click(false)
        .css_classes([class])
        .build()
}

pub fn icon_pill_button(label: &str, icon_png: &'static [u8], class: &str) -> gtk::Button {
    let content = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    content.set_halign(gtk::Align::Center);
    if let Ok(texture) = gdk::Texture::from_bytes(&glib::Bytes::from_static(icon_png)) {
        let icon = gtk::Image::from_paintable(Some(&texture));
        icon.set_pixel_size(18);
        content.append(&icon);
    }
    content.append(&gtk::Label::new(Some(label)));
    gtk::Button::builder()
        .child(&content)
        .focus_on_click(false)
        .css_classes([class])
        .build()
}

pub fn glass_entry(placeholder: &str, text: &str) -> gtk::Entry {
    let entry = gtk::Entry::builder()
        .hexpand(true)
        .placeholder_text(placeholder)
        .css_classes(["glass-entry"])
        .build();
    entry.set_text(text);
    entry
}

pub fn pick_file(
    parent: &impl IsA<gtk::Window>,
    title: &str,
    images_only: bool,
    on_pick: impl FnOnce(String) + 'static,
) {
    let dialog = gtk::FileDialog::builder().title(title).build();
    if images_only {
        let filter = gtk::FileFilter::new();
        filter.add_pixbuf_formats();
        filter.set_name(Some("Images"));
        let filters = gio::ListStore::new::<gtk::FileFilter>();
        filters.append(&filter);
        dialog.set_filters(Some(&filters));
        dialog.set_default_filter(Some(&filter));
    }
    dialog.open(Some(parent), gio::Cancellable::NONE, move |result| {
        if let Ok(file) = result {
            if let Some(path) = file.path() {
                on_pick(path.to_string_lossy().into_owned());
            }
        }
    });
}

pub fn pick_folder(
    parent: &impl IsA<gtk::Window>,
    title: &str,
    initial: Option<&Path>,
    on_pick: impl FnOnce(String) + 'static,
) {
    let dialog = gtk::FileDialog::builder().title(title).build();
    dialog.set_accept_label(Some("Select"));
    if let Some(dir) = initial.filter(|p| p.is_dir()) {
        dialog.set_initial_folder(Some(&gio::File::for_path(dir)));
    }
    dialog.select_folder(Some(parent), gio::Cancellable::NONE, move |result| {
        if let Ok(folder) = result {
            if let Some(path) = folder.path() {
                on_pick(path.to_string_lossy().into_owned());
            }
        }
    });
}
