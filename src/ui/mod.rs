mod dialog;
mod downloads;
mod fade;
mod install_dialog;
mod net;
mod pages;
mod progress_pill;
mod smooth;
mod widgets;

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::rc::Rc;
use std::time::Duration;

use gtk4 as gtk;
use gtk::prelude::*;
use gtk::{gdk, glib};

use crate::artwork;
use crate::epic;
use crate::launcher::{self, Event, ProtonInstall};
use crate::model::{self, Config, Game, GameKind, Library};
use crate::notify;
use crate::proton_dl;
use crate::tray::{self, TrayEvent, TrayHandle};
use net::{Download, EpicState, NetEvent, SavePhase};
use progress_pill::ProgressPill;
use widgets::{avatar_widget, clear, cover_widget, framed, pill_button, text_label};

pub const APP_ID: &str = "dev.glassveil.GamesLauncher";
const CSS: &str = include_str!("../style.css");

const PAGES: [(&str, &str); 5] = [
    ("library", "Library"),
    ("recent", "History"),
    ("downloads", "Downloads"),
    ("profile", "Profile"),
    ("settings", "Settings"),
];

pub fn load_css() {
    let provider = gtk::CssProvider::new();
    provider.load_from_string(CSS);
    if let Some(display) = gdk::Display::default() {
        gtk::style_context_add_provider_for_display(
            &display,
            &provider,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
    }
}

const TILE_SIZE: i32 = 120;
const TILE_SIZE_SELECTED: i32 = 220;
const SHELF_SPACING: i32 = 16;
const SHELF_MARGIN: i32 = 6;
const SHELF_SPRING: f64 = 30.0;
const SHELF_BIAS_DECAY: f64 = 14.0;

#[derive(Default)]
struct ShelfMotion {
    focus: f64,
    velocity: f64,
    target: f64,
    scroll_bias: f64,
    last_frame: Option<i64>,
    running: bool,
}

fn shelf_sizes(count: usize, focus: f64) -> Vec<i32> {
    let mut sizes = vec![TILE_SIZE; count];
    if count == 0 {
        return sizes;
    }
    let focus = focus.clamp(0.0, (count - 1) as f64);
    let lo = focus.floor() as usize;
    let frac = focus - lo as f64;
    let grow = f64::from(TILE_SIZE_SELECTED - TILE_SIZE);
    let leaving = TILE_SIZE_SELECTED - (grow * frac).round() as i32;
    sizes[lo] = leaving;
    if lo + 1 < count {
        sizes[lo + 1] = TILE_SIZE + TILE_SIZE_SELECTED - leaving;
    }
    sizes
}

fn shelf_scroll_for(sizes: &[i32], focus: f64, page: f64) -> f64 {
    let spacing = f64::from(SHELF_SPACING);
    let margin = f64::from(SHELF_MARGIN);
    let count = sizes.len();
    let center_of = |index: usize| -> f64 {
        let before: f64 = sizes[..index].iter().map(|s| f64::from(*s) + spacing).sum();
        margin + before + f64::from(sizes[index]) / 2.0
    };
    let focus = focus.clamp(0.0, (count - 1) as f64);
    let lo = focus.floor() as usize;
    let frac = focus - lo as f64;
    let center = if lo + 1 < count {
        center_of(lo) * (1.0 - frac) + center_of(lo + 1) * frac
    } else {
        center_of(lo)
    };
    let content = sizes.iter().map(|s| f64::from(*s)).sum::<f64>()
        + spacing * count as f64
        + f64::from(TILE_SIZE)
        + margin * 2.0;
    (center - page / 2.0).clamp(0.0, (content - page).max(0.0))
}

pub struct State {
    pub library: Library,
    pub config: Config,
    pub selected: Option<String>,
    pub filter: String,
    pub running: HashSet<String>,
    pub launching: HashSet<String>,
}

struct Widgets {
    root: gtk::Overlay,
    bg_stack: gtk::Stack,
    bg_a: gtk::Picture,
    bg_b: gtk::Picture,
    backdrops: Vec<gtk::Picture>,
    stack: gtk::Stack,
    nav: Vec<(&'static str, gtk::ToggleButton)>,
    clock: gtk::Label,
    avatar_slot: gtk::Box,
    user_name: gtk::Label,
    user_tag: gtk::Label,
    user_time: gtk::Label,
    shelf: gtk::Box,
    shelf_scroll: gtk::ScrolledWindow,
    tiles: RefCell<Vec<(String, gtk::Overlay)>>,
    title: gtk::Label,
    playing: gtk::Label,
    platform: gtk::Label,
    stats_row: gtk::Box,
    stat_time: gtk::Label,
    stat_last: gtk::Label,
    stat_launches: gtk::Label,
    play_btn: gtk::Button,
    update_btn: gtk::Button,
    play_progress: ProgressPill,
    update_progress: ProgressPill,
    edit_btn: gtk::Button,
    sync_btn: gtk::Button,
    add_btn: gtk::Button,
    search: gtk::SearchEntry,
    recent_box: gtk::Box,
    downloads_box: gtk::Box,
    profile_box: gtk::Box,
    settings_box: gtk::Box,
    toast_label: gtk::Label,
    toast: gtk::Revealer,
}

pub struct App {
    pub window: gtk::ApplicationWindow,
    pub state: RefCell<State>,
    pub protons: RefCell<Vec<ProtonInstall>>,
    proton_dl_status: RefCell<Option<proton_dl::Progress>>,
    proton_dl_widgets: RefCell<Option<(gtk::ProgressBar, gtk::Label)>>,
    pending_launch: RefCell<Option<String>>,
    tx: async_channel::Sender<Event>,
    tray: Option<TrayHandle>,
    net: async_channel::Sender<NetEvent>,
    epic_state: RefCell<EpicState>,
    epic_work: RefCell<String>,
    epic_library: RefCell<Vec<epic::EpicGame>>,
    epic_updates: RefCell<HashMap<String, epic::GameUpdate>>,
    saves_busy: RefCell<HashSet<String>>,
    stopped: RefCell<HashSet<String>>,
    downloads: RefCell<Vec<Download>>,
    dl_widgets: RefCell<HashMap<String, (gtk::ProgressBar, gtk::Label)>>,
    art_inflight: RefCell<HashSet<String>>,
    art_refresh_pending: Cell<bool>,
    textures: RefCell<HashMap<String, Option<gdk::Texture>>>,
    bg_flip: Cell<bool>,
    bg_current: RefCell<String>,
    toast_seq: Cell<u32>,
    shelf_motion: RefCell<ShelfMotion>,
    w: Widgets,
}

fn stat_block(caption: &str) -> (gtk::Box, gtk::Label) {
    let value = text_label("-", "stat-value");
    let block = gtk::Box::new(gtk::Orientation::Vertical, 2);
    block.append(&text_label(caption, "stat-caption"));
    block.append(&value);
    (block, value)
}

fn scrolled_page(content: &impl IsA<gtk::Widget>) -> gtk::ScrolledWindow {
    gtk::ScrolledWindow::builder()
        .child(content)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vexpand(true)
        .hexpand(true)
        .build()
}

fn fading_scrolled_page(content: &impl IsA<gtk::Widget>) -> fade::FadeEdges {
    let scroll = scrolled_page(content);
    scroll.set_vscrollbar_policy(gtk::PolicyType::External);
    smooth::enable(&scroll);
    let fade = fade::FadeEdges::vertical();
    fade.append(&scroll);
    fade.follow(&scroll.vadjustment());
    fade
}

fn page_box() -> gtk::Box {
    gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(14)
        .css_classes(["frost-content"])
        .build()
}

fn frosted(content: &gtk::Box) -> (gtk::Overlay, gtk::Fixed, gtk::Picture) {
    let backdrop = gtk::Picture::builder()
        .content_fit(gtk::ContentFit::Cover)
        .can_shrink(true)
        .css_classes(["frost-backdrop"])
        .build();
    let fixed = gtk::Fixed::builder().can_target(false).build();
    fixed.put(&backdrop, 0.0, 0.0);

    let frame = gtk::Overlay::builder()
        .halign(gtk::Align::Center)
        .valign(gtk::Align::Start)
        .width_request(860)
        .margin_top(24)
        .margin_bottom(24)
        .css_classes(["frost-frame"])
        .build();
    frame.set_child(Some(&gtk::Box::new(gtk::Orientation::Horizontal, 0)));
    frame.add_overlay(&fixed);
    frame.add_overlay(content);
    frame.set_measure_overlay(content, true);
    frame.set_overflow(gtk::Overflow::Hidden);
    (frame, fixed, backdrop)
}

fn track_backdrop(
    frame: &gtk::Overlay,
    fixed: &gtk::Fixed,
    backdrop: &gtk::Picture,
    root: &gtk::Overlay,
) {
    let (fixed, backdrop, root) = (fixed.clone(), backdrop.clone(), root.clone());
    let last = Cell::new((i32::MIN, i32::MIN, 0, 0));
    frame.add_tick_callback(move |frame, _| {
        if frame.is_mapped() {
            let origin = frame.compute_point(&root, &gtk::graphene::Point::new(0.0, 0.0));
            if let Some(origin) = origin {
                let now = (
                    origin.x().round() as i32,
                    origin.y().round() as i32,
                    root.width(),
                    root.height(),
                );
                if now != last.get() && now.2 > 0 && now.3 > 0 {
                    last.set(now);
                    backdrop.set_size_request(now.2, now.3);
                    fixed.move_(&backdrop, f64::from(-now.0), f64::from(-now.1));
                }
            }
        }
        glib::ControlFlow::Continue
    });
}

impl Widgets {
    fn new() -> Self {
        let bg_a = gtk::Picture::builder()
            .content_fit(gtk::ContentFit::Cover)
            .can_shrink(true)
            .build();
        let bg_b = gtk::Picture::builder()
            .content_fit(gtk::ContentFit::Cover)
            .can_shrink(true)
            .build();
        let bg_stack = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .transition_duration(450)
            .can_target(false)
            .build();
        bg_stack.add_named(&gtk::Box::new(gtk::Orientation::Horizontal, 0), Some("none"));
        bg_stack.add_named(&bg_a, Some("a"));
        bg_stack.add_named(&bg_b, Some("b"));

        let avatar_slot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        let user_name = text_label("", "user-name");
        let user_tag = text_label("", "badge");
        let user_time = text_label("", "user-time");
        let name_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
        name_row.append(&user_name);
        name_row.append(&user_tag);
        let user_box = gtk::Box::new(gtk::Orientation::Vertical, 2);
        user_box.set_valign(gtk::Align::Center);
        user_box.append(&name_row);
        user_box.append(&user_time);
        let profile = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        profile.append(&avatar_slot);
        profile.append(&user_box);

        let nav_box = gtk::Box::builder()
            .spacing(4)
            .css_classes(["nav-bar"])
            .build();
        let mut nav: Vec<(&'static str, gtk::ToggleButton)> = Vec::new();
        for (page, label) in PAGES {
            let button = gtk::ToggleButton::builder()
                .label(label)
                .focus_on_click(false)
                .css_classes(["nav-pill"])
                .build();
            if let Some((_, first)) = nav.first() {
                button.set_group(Some(first));
            }
            nav_box.append(&button);
            nav.push((page, button));
        }
        nav[0].1.set_active(true);

        let clock = text_label("--:--", "clock");
        let right = gtk::Box::new(gtk::Orientation::Horizontal, 14);
        right.set_valign(gtk::Align::Center);
        right.append(&clock);

        let top = gtk::CenterBox::new();
        top.set_start_widget(Some(&profile));
        top.set_center_widget(Some(&nav_box));
        top.set_end_widget(Some(&right));
        let top_handle = gtk::WindowHandle::new();
        top_handle.set_child(Some(&top));

        let shelf = gtk::Box::builder()
            .spacing(SHELF_SPACING)
            .valign(gtk::Align::End)
            .margin_start(SHELF_MARGIN)
            .margin_end(SHELF_MARGIN)
            .build();
        let shelf_scroll = gtk::ScrolledWindow::builder()
            .child(&shelf)
            .hscrollbar_policy(gtk::PolicyType::External)
            .vscrollbar_policy(gtk::PolicyType::Never)
            .min_content_height(270)
            .hexpand(true)
            .build();
        let shelf_fade = fade::FadeEdges::new();
        shelf_fade.append(&shelf_scroll);
        shelf_fade.follow(&shelf_scroll.hadjustment());

        let title = text_label("", "game-title");
        title.set_ellipsize(gtk::pango::EllipsizeMode::End);
        let playing = text_label("● PLAYING", "playing-badge");
        let platform = text_label("", "platform");
        let platform_row = gtk::Box::new(gtk::Orientation::Horizontal, 12);
        platform_row.append(&playing);
        platform_row.append(&platform);

        let (time_block, stat_time) = stat_block("Time played");
        let (last_block, stat_last) = stat_block("Last played");
        let (launch_block, stat_launches) = stat_block("Launches");
        let stats_row = gtk::Box::builder().spacing(40).build();
        stats_row.append(&time_block);
        stats_row.append(&last_block);
        stats_row.append(&launch_block);

        let play_btn = pill_button("PLAY", "launch-pill");
        let update_btn = pill_button("↑ UPDATE", "launch-pill");
        update_btn.set_visible(false);
        let play_progress = ProgressPill::new();
        let update_progress = ProgressPill::new();
        let edit_btn = pill_button("Edit", "glass-pill");
        let sync_btn = pill_button("Sync saves", "glass-pill");
        sync_btn.set_visible(false);
        let add_btn = pill_button("+ Add game", "glass-pill");
        let buttons = gtk::Box::new(gtk::Orientation::Horizontal, 10);
        buttons.append(&play_btn);
        buttons.append(&update_btn);
        buttons.append(&edit_btn);
        buttons.append(&sync_btn);
        buttons.append(&add_btn);

        let info_left = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(12)
            .hexpand(true)
            .build();
        info_left.append(&title);
        info_left.append(&platform_row);
        info_left.append(&stats_row);
        info_left.append(&buttons);

        let search = gtk::SearchEntry::builder()
            .placeholder_text("Search")
            .valign(gtk::Align::End)
            .width_request(230)
            .css_classes(["glass-search"])
            .build();

        let info = gtk::Box::new(gtk::Orientation::Horizontal, 20);
        info.set_margin_top(16);
        info.append(&info_left);
        info.append(&search);

        let library_page = gtk::Box::new(gtk::Orientation::Vertical, 0);
        library_page.append(&gtk::Box::builder().vexpand(true).build());
        library_page.append(&shelf_fade);
        library_page.append(&info);

        let recent_box = page_box();
        let downloads_box = page_box();
        let profile_box = page_box();
        let settings_box = page_box();

        let stack = gtk::Stack::builder()
            .transition_type(gtk::StackTransitionType::Crossfade)
            .transition_duration(200)
            .vexpand(true)
            .hexpand(true)
            .build();
        stack.add_named(&library_page, Some("library"));
        let recent = frosted(&recent_box);
        let downloads = frosted(&downloads_box);
        let profile_card = frosted(&profile_box);
        let settings = frosted(&settings_box);
        stack.add_named(&fading_scrolled_page(&recent.0), Some("recent"));
        stack.add_named(&fading_scrolled_page(&downloads.0), Some("downloads"));
        stack.add_named(&scrolled_page(&profile_card.0), Some("profile"));
        stack.add_named(&scrolled_page(&settings.0), Some("settings"));

        let content = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(10)
            .margin_top(26)
            .margin_bottom(34)
            .margin_start(44)
            .margin_end(44)
            .build();
        content.append(&top_handle);
        content.append(&stack);

        let toast_label = gtk::Label::builder().css_classes(["toast"]).build();
        let toast = gtk::Revealer::builder()
            .child(&toast_label)
            .transition_type(gtk::RevealerTransitionType::Crossfade)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::End)
            .margin_bottom(40)
            .can_target(false)
            .build();

        let root = gtk::Overlay::new();
        root.set_child(Some(&gtk::Box::new(gtk::Orientation::Horizontal, 0)));
        root.add_overlay(&bg_stack);
        root.add_overlay(&content);
        root.set_measure_overlay(&content, true);
        root.add_overlay(&toast);
        for (frame, fixed, backdrop) in [&recent, &downloads, &profile_card, &settings] {
            track_backdrop(frame, fixed, backdrop, &root);
        }
        let backdrops = vec![
            recent.2.clone(),
            downloads.2.clone(),
            profile_card.2.clone(),
            settings.2.clone(),
        ];

        Self {
            root,
            bg_stack,
            bg_a,
            bg_b,
            backdrops,
            stack,
            nav,
            clock,
            avatar_slot,
            user_name,
            user_tag,
            user_time,
            shelf,
            shelf_scroll,
            tiles: RefCell::new(Vec::new()),
            title,
            playing,
            platform,
            stats_row,
            stat_time,
            stat_last,
            stat_launches,
            play_btn,
            update_btn,
            play_progress,
            update_progress,
            edit_btn,
            sync_btn,
            add_btn,
            search,
            recent_box,
            downloads_box,
            profile_box,
            settings_box,
            toast_label,
            toast,
        }
    }
}

pub fn build(gtk_app: &gtk::Application) {
    gtk::Window::set_default_icon_name("glassveil-games-launcher");

    let config = Config::load();
    let mut library = Library::load();
    if library.migrate_artwork() {
        let _ = library.save();
    }
    let selected = library.ordered_ids("").first().cloned();
    let fullscreen = config.settings.fullscreen;

    let window = gtk::ApplicationWindow::builder()
        .application(gtk_app)
        .title(model::APP_NAME)
        .default_width(1280)
        .default_height(720)
        .decorated(false)
        .css_classes(["glassveil"])
        .build();

    let (tx, rx) = async_channel::unbounded();
    let (tray_tx, tray_rx) = async_channel::unbounded();
    let (net_tx, net_rx) = async_channel::unbounded();
    let tray = tray::spawn(tray_tx);
    let widgets = Widgets::new();
    window.set_child(Some(&widgets.root));

    let app = Rc::new(App {
        window: window.clone(),
        state: RefCell::new(State {
            library,
            config,
            selected,
            filter: String::new(),
            running: HashSet::new(),
            launching: HashSet::new(),
        }),
        protons: RefCell::new(launcher::find_protons()),
        proton_dl_status: RefCell::new(None),
        proton_dl_widgets: RefCell::new(None),
        pending_launch: RefCell::new(None),
        tx,
        tray,
        net: net_tx,
        epic_state: RefCell::new(EpicState::Unknown),
        epic_work: RefCell::new(String::new()),
        epic_library: RefCell::new(Vec::new()),
        epic_updates: RefCell::new(HashMap::new()),
        saves_busy: RefCell::new(HashSet::new()),
        stopped: RefCell::new(HashSet::new()),
        downloads: RefCell::new(Vec::new()),
        dl_widgets: RefCell::new(HashMap::new()),
        art_inflight: RefCell::new(HashSet::new()),
        art_refresh_pending: Cell::new(false),
        textures: RefCell::new(HashMap::new()),
        bg_flip: Cell::new(false),
        bg_current: RefCell::new(String::new()),
        toast_seq: Cell::new(0),
        shelf_motion: RefCell::new(ShelfMotion::default()),
        w: widgets,
    });

    app.connect_signals();
    app.adopt_running();
    app.refresh_all();

    let listener = Rc::clone(&app);
    glib::spawn_future_local(async move {
        while let Ok(event) = rx.recv().await {
            listener.handle_event(event);
        }
    });

    let tray_listener = Rc::clone(&app);
    glib::spawn_future_local(async move {
        while let Ok(event) = tray_rx.recv().await {
            tray_listener.handle_tray(event);
        }
    });

    let net_listener = Rc::clone(&app);
    glib::spawn_future_local(async move {
        while let Ok(event) = net_rx.recv().await {
            net_listener.handle_net(event);
        }
    });
    app.start_background_work();

    if fullscreen {
        window.fullscreen();
    }
    window.present();
    clear_focus(&window);
}

impl App {
    fn connect_signals(self: &Rc<Self>) {
        for (page, button) in &self.w.nav {
            let app = Rc::clone(self);
            let page = *page;
            button.connect_toggled(move |b| {
                if b.is_active() {
                    app.show_page(page);
                }
            });
        }

        let app = Rc::clone(self);
        self.w.play_btn.connect_clicked(move |_| app.toggle_selected());

        let app = Rc::clone(self);
        self.w.edit_btn.connect_clicked(move |_| {
            let id = app.state.borrow().selected.clone();
            dialog::open(&app, id.as_deref());
        });

        let app = Rc::clone(self);
        self.w.update_btn.connect_clicked(move |_| app.update_selected());

        let app = Rc::clone(self);
        self.w.sync_btn.connect_clicked(move |_| app.sync_selected_saves());

        let app = Rc::clone(self);
        self.w.add_btn.connect_clicked(move |_| dialog::open(&app, None));

        let app = Rc::clone(self);
        self.w.search.connect_search_changed(move |entry| {
            app.state.borrow_mut().filter = entry.text().to_string();
            app.refresh_shelf();
        });
        let app = Rc::clone(self);
        self.w.search.connect_activate(move |_| {
            clear_focus(&app.window);
        });
        let app = Rc::clone(self);
        self.w.search.connect_stop_search(move |entry| {
            entry.set_text("");
            clear_focus(&app.window);
        });

        let keys = gtk::EventControllerKey::new();
        keys.set_propagation_phase(gtk::PropagationPhase::Capture);
        let app = Rc::clone(self);
        keys.connect_key_pressed(move |_, key, _, modifiers| app.on_key(key, modifiers));
        self.window.add_controller(keys);

        let app = Rc::clone(self);
        self.window.connect_close_request(move |window| {
            if app.tray.is_some() {
                window.set_visible(false);
                return glib::Propagation::Stop;
            }
            app.flush_running();
            glib::Propagation::Proceed
        });

        self.update_clock();
        let clock = self.w.clock.clone();
        glib::timeout_add_seconds_local(15, move || {
            clock.set_text(&current_time());
            glib::ControlFlow::Continue
        });
    }

    fn on_key(self: &Rc<Self>, key: gdk::Key, modifiers: gdk::ModifierType) -> glib::Propagation {
        use glib::Propagation::{Proceed, Stop};

        if key == gdk::Key::F11 {
            if self.window.is_fullscreen() {
                self.window.unfullscreen();
            } else {
                self.window.fullscreen();
            }
            return Stop;
        }
        let focus = GtkWindowExt::focus(&self.window);
        if focus.as_ref().is_some_and(|f| f.is::<gtk::Text>()) {
            return Proceed;
        }
        if modifiers.contains(gdk::ModifierType::CONTROL_MASK) && key == gdk::Key::n {
            dialog::open(self, None);
            return Stop;
        }
        if self.w.stack.visible_child_name().as_deref() != Some("library") {
            return Proceed;
        }
        match key {
            gdk::Key::Left => {
                self.move_selection(-1);
                Stop
            }
            gdk::Key::Right => {
                self.move_selection(1);
                Stop
            }
            gdk::Key::Return | gdk::Key::KP_Enter => {
                if focus.as_ref().is_some_and(|f| f.is::<gtk::Button>()) {
                    return Proceed;
                }
                self.play_selected();
                Stop
            }
            gdk::Key::slash => {
                self.w.search.grab_focus();
                Stop
            }
            _ => Proceed,
        }
    }

    fn update_clock(&self) {
        self.w.clock.set_text(&current_time());
    }

    fn show_page(self: &Rc<Self>, page: &str) {
        match page {
            "recent" => self.rebuild_recent(),
            "downloads" => {
                self.ensure_epic_status();
                self.rebuild_downloads();
            }
            "profile" => {
                self.ensure_epic_status();
                self.rebuild_profile();
            }
            "settings" => self.rebuild_settings(),
            _ => {}
        }
        self.w.stack.set_visible_child_name(page);
        if page == "library" {
            clear_focus(&self.window);
        }
    }

    pub fn refresh_all(self: &Rc<Self>) {
        self.refresh_header();
        self.refresh_shelf();
        self.rebuild_recent();
        self.rebuild_downloads();
        self.rebuild_profile();
        self.rebuild_settings();
    }

    pub fn toast(self: &Rc<Self>, message: &str) {
        self.w.toast_label.set_text(message);
        self.w.toast.set_reveal_child(true);
        let seq = self.toast_seq.get().wrapping_add(1);
        self.toast_seq.set(seq);
        let app = Rc::clone(self);
        glib::timeout_add_seconds_local_once(4, move || {
            if app.toast_seq.get() == seq {
                app.w.toast.set_reveal_child(false);
            }
        });
    }

    pub fn texture(&self, path: &str) -> Option<gdk::Texture> {
        if path.is_empty() {
            return None;
        }
        self.textures
            .borrow_mut()
            .entry(path.to_owned())
            .or_insert_with(|| widgets::load_texture(path))
            .clone()
    }

    pub fn forget_texture(&self, path: &str) {
        self.textures.borrow_mut().remove(path);
    }

    pub fn refresh_header(self: &Rc<Self>) {
        let (name, tag, avatar, total) = {
            let st = self.state.borrow();
            (
                st.config.profile.name.clone(),
                st.config.profile.tag.clone(),
                st.config.profile.avatar.clone(),
                st.library.total_playtime(),
            )
        };
        clear(&self.w.avatar_slot);
        let texture = self.texture(&avatar);
        self.w
            .avatar_slot
            .append(&avatar_widget(texture.as_ref(), &name, 46));
        self.w.user_name.set_text(&name);
        self.w.user_tag.set_text(&tag.to_uppercase());
        self.w.user_tag.set_visible(!tag.trim().is_empty());
        self.w
            .user_time
            .set_text(&format!("{} played", model::fmt_duration(total)));
    }

    fn visible_ids(&self) -> Vec<String> {
        let st = self.state.borrow();
        st.library.ordered_ids(&st.filter)
    }

    pub fn selected_game(&self) -> Option<Game> {
        let st = self.state.borrow();
        st.selected
            .as_ref()
            .and_then(|id| st.library.game(id))
            .cloned()
    }

    pub fn refresh_shelf(self: &Rc<Self>) {
        let ids = self.visible_ids();
        {
            let mut st = self.state.borrow_mut();
            let still_visible = st.selected.as_ref().is_some_and(|s| ids.contains(s));
            if !still_visible {
                st.selected = ids.first().cloned();
            }
        }

        clear(&self.w.shelf);
        self.w.tiles.borrow_mut().clear();
        for id in &ids {
            let game = self.state.borrow().library.game(id).cloned();
            let Some(game) = game else { continue };
            let tile = self.build_tile(&game);
            self.w.shelf.append(&tile);
            self.w.tiles.borrow_mut().push((id.clone(), tile));
        }
        self.w.shelf.append(&self.build_add_tile());
        self.sync_selection(false);
    }

    fn build_tile(self: &Rc<Self>, game: &Game) -> gtk::Overlay {
        let art = if game.cover.is_empty() {
            &game.background
        } else {
            &game.cover
        };
        let texture = self.texture(art);
        let cover = cover_widget(texture.as_ref(), &game.name);
        let tile = framed(&cover, -1, -1);
        tile.set_size_request(TILE_SIZE, TILE_SIZE);
        tile.add_css_class("tile");
        tile.set_valign(gtk::Align::End);

        let make_badge = |text: &str, classes: &[&str]| {
            gtk::Label::builder()
                .label(text)
                .halign(gtk::Align::Start)
                .valign(gtk::Align::Start)
                .ellipsize(gtk::pango::EllipsizeMode::End)
                .css_classes(classes.to_vec())
                .build()
        };
        if self.state.borrow().running.contains(&game.id) {
            tile.add_overlay(&make_badge("● PLAYING", &["tile-badge"]));
        }
        if game.needs_download() {
            let text = if self.download_active(&game.epic_app) { "↓ DOWNLOADING" } else { "↓ GET" };
            tile.add_overlay(&make_badge(text, &["tile-badge", "tile-badge-get"]));
        }
        let has_update = game.is_epic()
            && !game.needs_download()
            && !self.state.borrow().running.contains(&game.id)
            && self.epic_updates.borrow().contains_key(&game.epic_app);
        if has_update {
            let text = if self.download_active(&game.epic_app) { "↑ UPDATING" } else { "↑ UPDATE" };
            tile.add_overlay(&make_badge(text, &["tile-badge", "tile-badge-get"]));
        }

        let select_click = gtk::GestureClick::new();
        select_click.set_button(1);
        let app = Rc::clone(self);
        let id = game.id.clone();
        select_click.connect_pressed(move |_, presses, _, _| {
            app.select(&id);
            if presses >= 2 {
                app.play(&id);
            }
        });
        tile.add_controller(select_click);

        let menu_click = gtk::GestureClick::new();
        menu_click.set_button(3);
        let app = Rc::clone(self);
        let id = game.id.clone();
        menu_click.connect_pressed(move |_, _, _, _| {
            app.select(&id);
            dialog::open(&app, Some(&id));
        });
        tile.add_controller(menu_click);
        tile
    }

    fn build_add_tile(self: &Rc<Self>) -> gtk::Overlay {
        let plus = gtk::Label::builder()
            .label("+")
            .hexpand(true)
            .vexpand(true)
            .halign(gtk::Align::Center)
            .valign(gtk::Align::Center)
            .css_classes(["add-plus"])
            .build();
        let holder = gtk::Box::builder().css_classes(["cover-fallback"]).build();
        holder.append(&plus);
        let tile = framed(&holder, -1, -1);
        tile.set_size_request(TILE_SIZE, TILE_SIZE);
        tile.add_css_class("tile");
        tile.add_css_class("tile-add");
        tile.set_valign(gtk::Align::End);

        let click = gtk::GestureClick::new();
        let app = Rc::clone(self);
        click.connect_pressed(move |_, _, _, _| dialog::open(&app, None));
        tile.add_controller(click);
        tile
    }

    pub fn select(self: &Rc<Self>, id: &str) {
        self.state.borrow_mut().selected = Some(id.to_owned());
        self.update_selection();
    }

    fn move_selection(self: &Rc<Self>, delta: i32) {
        let ids = self.visible_ids();
        if ids.is_empty() {
            return;
        }
        let current = {
            let st = self.state.borrow();
            st.selected
                .as_ref()
                .and_then(|s| ids.iter().position(|id| id == s))
                .unwrap_or(0)
        };
        let next = (current as i32 + delta).clamp(0, ids.len() as i32 - 1) as usize;
        self.select(&ids[next]);
    }

    fn update_selection(self: &Rc<Self>) {
        self.sync_selection(true);
    }

    fn sync_selection(self: &Rc<Self>, animate: bool) {
        let selected = self.state.borrow().selected.clone();
        for (id, tile) in self.w.tiles.borrow().iter() {
            if Some(id) == selected.as_ref() {
                tile.add_css_class("selected");
            } else {
                tile.remove_css_class("selected");
            }
        }
        if animate {
            self.animate_shelf();
        } else {
            self.snap_shelf();
        }
        self.update_info();
        self.update_background();
    }

    fn selected_tile_index(&self) -> Option<usize> {
        let selected = self.state.borrow().selected.clone()?;
        self.w
            .tiles
            .borrow()
            .iter()
            .position(|(id, _)| *id == selected)
    }

    fn snap_shelf(self: &Rc<Self>) {
        let focus = self.selected_tile_index().unwrap_or(0) as f64;
        {
            let mut motion = self.shelf_motion.borrow_mut();
            motion.focus = focus;
            motion.target = focus;
            motion.velocity = 0.0;
            motion.scroll_bias = 0.0;
        }
        self.apply_shelf(focus, None);
        self.scroll_to_selected();
    }

    fn animate_shelf(self: &Rc<Self>) {
        let Some(index) = self.selected_tile_index() else {
            return;
        };
        {
            let mut motion = self.shelf_motion.borrow_mut();
            motion.target = index as f64;
            if motion.running {
                return;
            }
            motion.running = true;
            motion.last_frame = None;
        }

        let focus = self.shelf_motion.borrow().focus;
        let bias = self
            .shelf_scroll_target(focus)
            .map_or(0.0, |wanted| self.w.shelf_scroll.hadjustment().value() - wanted);
        self.shelf_motion.borrow_mut().scroll_bias = bias;

        let app = Rc::downgrade(self);
        self.w
            .shelf_scroll
            .add_tick_callback(move |_, clock| match app.upgrade() {
                Some(app) => app.step_shelf(clock.frame_time()),
                None => glib::ControlFlow::Break,
            });
    }

    fn step_shelf(self: &Rc<Self>, now: i64) -> glib::ControlFlow {
        let count = self.w.tiles.borrow().len();
        let (focus, bias, settled) = {
            let mut m = self.shelf_motion.borrow_mut();
            let dt = match m.last_frame {
                Some(prev) => ((now - prev) as f64 / 1_000_000.0).clamp(0.0, 0.1),
                None => 0.0,
            };
            m.last_frame = Some(now);

            let target = m.target.min(count.saturating_sub(1) as f64);
            let displacement = m.focus - target;
            let c = m.velocity + SHELF_SPRING * displacement;
            let decay = (-SHELF_SPRING * dt).exp();
            let new_displacement = (displacement + c * dt) * decay;
            m.velocity = (m.velocity - SHELF_SPRING * c * dt) * decay;
            m.focus = target + new_displacement;
            m.scroll_bias *= (-SHELF_BIAS_DECAY * dt).exp();

            let settled = new_displacement.abs() < 0.0005
                && m.velocity.abs() < 0.005
                && m.scroll_bias.abs() < 0.5;
            if settled {
                m.focus = target;
                m.velocity = 0.0;
                m.scroll_bias = 0.0;
                m.running = false;
            }
            (m.focus, m.scroll_bias, settled)
        };

        self.apply_shelf(focus, Some(bias));
        if settled {
            glib::ControlFlow::Break
        } else {
            glib::ControlFlow::Continue
        }
    }

    fn shelf_scroll_target(&self, focus: f64) -> Option<f64> {
        let count = self.w.tiles.borrow().len();
        let page = self.w.shelf_scroll.hadjustment().page_size();
        if count == 0 || page <= 0.0 {
            return None;
        }
        Some(shelf_scroll_for(&shelf_sizes(count, focus), focus, page))
    }

    fn apply_shelf(&self, focus: f64, scroll_bias: Option<f64>) {
        {
            let tiles = self.w.tiles.borrow();
            let sizes = shelf_sizes(tiles.len(), focus);
            for ((_, tile), size) in tiles.iter().zip(&sizes) {
                tile.set_size_request(*size, *size);
                if *size < 170 {
                    tile.add_css_class("tile-compact");
                } else {
                    tile.remove_css_class("tile-compact");
                }
            }
        }
        if let Some(bias) = scroll_bias {
            if let Some(wanted) = self.shelf_scroll_target(focus) {
                self.w.shelf_scroll.hadjustment().set_value(wanted + bias);
            }
        }
    }

    fn update_info(&self) {
        let w = &self.w;
        let game = self.selected_game();
        let has_game = game.is_some();
        w.stats_row.set_visible(has_game);
        w.play_btn.set_visible(has_game);
        w.edit_btn.set_visible(has_game);
        w.update_btn.set_visible(false);
        w.sync_btn.set_visible(false);

        let Some(game) = game else {
            w.title.set_text("Your library is empty");
            w.platform.set_text("Add your first game to get started.");
            w.playing.set_visible(false);
            return;
        };

        let (running, launching) = {
            let st = self.state.borrow();
            (
                st.running.contains(&game.id),
                st.launching.contains(&game.id),
            )
        };
        w.title.set_text(&game.name);
        w.stat_time.set_text(&model::fmt_duration(game.playtime_secs));
        w.stat_last.set_text(&model::fmt_when(game.last_played));
        w.stat_launches.set_text(&game.launches.to_string());
        w.playing.set_visible(running);
        let download = if game.needs_download() {
            self.download_for(&game.epic_app)
        } else {
            None
        };
        let waiting_proton = self.pending_launch.borrow().as_deref() == Some(game.id.as_str());
        let label = if game.needs_download() {
            match &download {
                Some(dl) if dl.percent > 0.0 => format!("DOWNLOADING {:.0}%", dl.percent),
                Some(_) => "QUEUED".to_owned(),
                None => "DOWNLOAD".to_owned(),
            }
        } else if waiting_proton {
            match self.proton_dl_status.borrow().as_ref() {
                Some(proton_dl::Progress::Downloading { percent, .. }) => {
                    format!("PROTON {percent:.0}%")
                }
                Some(proton_dl::Progress::Verifying) => "VERIFYING PROTON".to_owned(),
                Some(proton_dl::Progress::Extracting) => "EXTRACTING PROTON".to_owned(),
                _ => "INSTALLING PROTON".to_owned(),
            }
        } else if launching {
            "LOADING".to_owned()
        } else if running {
            "STOP".to_owned()
        } else {
            "PLAY".to_owned()
        };
        let installed_epic = game.is_epic() && !game.needs_download();
        let update_dl = if installed_epic {
            self.download_for(&game.epic_app)
        } else {
            None
        };
        let update_pending =
            installed_epic && self.epic_updates.borrow().contains_key(&game.epic_app);
        if update_pending || update_dl.is_some() {
            w.update_btn.set_visible(true);
            match &update_dl {
                Some(dl) => {
                    let text = if dl.repair { "Repairing..." } else { "Updating..." };
                    w.update_progress.show_in(&w.update_btn, dl, text);
                }
                None => w.update_btn.set_label("↑ UPDATE"),
            }
            progress_pill::style_button(&w.update_btn, update_dl.is_some());
            w.update_btn
                .set_sensitive(update_dl.is_none() && !running && !launching);
        }
        if installed_epic && game.kind == GameKind::Windows {
            let busy = self.saves_busy.borrow().contains(&game.id);
            w.sync_btn.set_visible(true);
            w.sync_btn
                .set_label(if busy { "Syncing..." } else { "Sync saves" });
            w.sync_btn.set_sensitive(!busy && !running && !launching);
        }
        match &download {
            Some(dl) => w.play_progress.show_in(&w.play_btn, dl, "Downloading..."),
            None => w.play_btn.set_label(&label),
        }
        w.play_btn.set_sensitive(
            download.is_none() && update_dl.is_none() && !launching && !waiting_proton,
        );
        for class in ["launch-pill", "stop-pill", "loading-pill", "download-pill"] {
            w.play_btn.remove_css_class(class);
        }
        w.play_btn.add_css_class(if download.is_some() || waiting_proton {
            "download-pill"
        } else if launching {
            "loading-pill"
        } else if running {
            "stop-pill"
        } else {
            "launch-pill"
        });
        w.platform.set_text(&match game.kind {
            _ if game.needs_download() => "Epic Games · Not installed".to_owned(),
            GameKind::Native => "Native Linux".to_owned(),
            GameKind::Windows if game.proton.is_empty() => "Windows · Proton (default)".to_owned(),
            GameKind::Windows => format!("Windows · {}", game.proton),
        });
    }

    fn update_background(&self) {
        let art = self.selected_game().map(|g| {
            if g.background.is_empty() {
                g.cover
            } else {
                g.background
            }
        });
        let path = art.unwrap_or_default();
        if *self.bg_current.borrow() == path {
            return;
        }
        *self.bg_current.borrow_mut() = path.clone();

        match self.texture(&path) {
            Some(texture) => {
                let flip = !self.bg_flip.get();
                self.bg_flip.set(flip);
                let (picture, name) = if flip {
                    (&self.w.bg_a, "a")
                } else {
                    (&self.w.bg_b, "b")
                };
                picture.set_paintable(Some(&texture));
                self.w.bg_stack.set_visible_child_name(name);
                for backdrop in &self.w.backdrops {
                    backdrop.set_paintable(Some(&texture));
                }
            }
            None => {
                self.w.bg_stack.set_visible_child_name("none");
                for backdrop in &self.w.backdrops {
                    backdrop.set_paintable(None::<&gdk::Texture>);
                }
            }
        }
    }

    fn scroll_to_selected(self: &Rc<Self>) {
        let selected = self.state.borrow().selected.clone();
        let tile = self
            .w
            .tiles
            .borrow()
            .iter()
            .find(|(id, _)| Some(id) == selected.as_ref())
            .map(|(_, tile)| tile.clone());
        let Some(tile) = tile else { return };

        let app = Rc::clone(self);
        glib::timeout_add_local_once(Duration::from_millis(40), move || {
            if app.shelf_motion.borrow().running {
                return;
            }
            let adjustment = app.w.shelf_scroll.hadjustment();
            if let Some(bounds) = tile.compute_bounds(&app.w.shelf) {
                let center = f64::from(bounds.x()) + f64::from(bounds.width()) / 2.0;
                let max = (adjustment.upper() - adjustment.page_size()).max(adjustment.lower());
                let target = center - adjustment.page_size() / 2.0;
                adjustment.set_value(target.clamp(adjustment.lower(), max));
            }
        });
    }

    pub fn play_selected(self: &Rc<Self>) {
        let id = self.state.borrow().selected.clone();
        if let Some(id) = id {
            self.play(&id);
        }
    }

    pub fn play(self: &Rc<Self>, id: &str) {
        let (game, running, launching) = {
            let st = self.state.borrow();
            (
                st.library.game(id).cloned(),
                st.running.contains(id),
                st.launching.contains(id),
            )
        };
        let Some(game) = game else { return };
        if launching {
            return;
        }
        if running {
            self.toast(&format!("{} is running. Press STOP to close it.", game.name));
            return;
        }
        if game.needs_download() {
            self.epic_install(&game.epic_app, &game.name);
            return;
        }

        if game.kind == GameKind::Windows && self.protons.borrow().is_empty() {
            *self.protons.borrow_mut() = launcher::find_protons();
        }
        if game.kind == GameKind::Windows && self.protons.borrow().is_empty() {
            *self.pending_launch.borrow_mut() = Some(id.to_owned());
            if self.proton_dl_status.borrow().is_none() {
                self.toast("No Proton installed. Downloading Proton Wineland first...");
                self.install_proton_wineland();
            } else {
                self.toast("Waiting for Proton Wineland to finish installing...");
            }
            self.update_info();
            return;
        }

        if game.is_epic() {
            self.state.borrow_mut().launching.insert(id.to_owned());
            self.update_info();
            let cloud = self.cloud_prefix_for_play(id);
            let net = self.net.clone();
            let game_id = id.to_owned();
            let app_name = game.epic_app.clone();
            let title = game.name.clone();
            std::thread::spawn(move || {
                if let Some(prefix) = cloud {
                    let result = epic::sync_saves(&app_name, &prefix, epic::SaveMode::DownloadOnly);
                    let _ = net.send_blocking(NetEvent::EpicSaves {
                        game_id: game_id.clone(),
                        title,
                        phase: SavePhase::Before,
                        result,
                    });
                }
                let result = epic::launch_args(&app_name);
                let _ = net.send_blocking(NetEvent::EpicLaunchArgs { game_id, result });
            });
            return;
        }
        self.start_game(&game, Vec::new());
    }

    pub fn epic_launch_ready(self: &Rc<Self>, id: &str, result: Result<Vec<String>, String>) {
        self.state.borrow_mut().launching.remove(id);
        let game = self.state.borrow().library.game(id).cloned();
        match (game, result) {
            (Some(game), Ok(args)) => self.start_game(&game, args),
            (game, Err(message)) => {
                self.toast(&message);
                let name = game.map_or_else(|| "Game".to_owned(), |g| g.name);
                self.notify(&format!("launch-{id}"), &notify::launch_failed(&name, &message));
                self.update_info();
            }
            (None, Ok(_)) => self.update_info(),
        }
    }

    fn start_game(self: &Rc<Self>, game: &Game, game_args: Vec<String>) {
        let default_proton = self.state.borrow().config.settings.default_proton.clone();
        let result = launcher::launch(
            game,
            &self.protons.borrow(),
            &default_proton,
            self.tx.clone(),
            game_args,
        );
        match result {
            Ok(started) => {
                let save_err = {
                    let mut st = self.state.borrow_mut();
                    st.running.insert(game.id.clone());
                    st.library.record_launch(&game.id, started);
                    st.library.save().err()
                };
                if let Some(err) = save_err {
                    self.toast(&format!("Could not save library: {err}"));
                }
                self.stopped.borrow_mut().remove(&game.id);
                self.toast(&format!("Launching {}…", game.name));
                self.refresh_shelf();
            }
            Err(message) => {
                self.toast(&message);
                self.notify(
                    &format!("launch-{}", game.id),
                    &notify::launch_failed(&game.name, &message),
                );
            }
        }
        self.update_info();
    }

    pub fn run_in_prefix(self: &Rc<Self>, id: &str, exe: &str) {
        let (game, default_proton) = {
            let st = self.state.borrow();
            (
                st.library.game(id).cloned(),
                st.config.settings.default_proton.clone(),
            )
        };
        let Some(game) = game else { return };

        match launcher::run_in_prefix(&game, exe, &self.protons.borrow(), &default_proton) {
            Ok(()) => {
                let file = std::path::Path::new(exe)
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or(exe);
                self.toast(&format!("Started {file} on the prefix of {}", game.name));
            }
            Err(message) => self.toast(&message),
        }
    }

    fn handle_event(self: &Rc<Self>, event: Event) {
        let Event::Exited {
            game_id,
            game_name,
            started,
            secs,
            code,
            log,
        } = event;
        let save_err = {
            let mut st = self.state.borrow_mut();
            st.running.remove(&game_id);
            st.library.record_session(&game_id, &game_name, started, secs);
            st.library.set_session_start(&game_id, 0);
            st.library.save().err()
        };
        if let Some(err) = save_err {
            self.toast(&format!("Could not save library: {err}"));
        }
        let stopped = self.stopped.borrow_mut().remove(&game_id);
        let home = glib::home_dir();
        let log_text = notify::short_path(&log, &home);
        if let Some(notice) = notify::exit_notice(&game_name, secs, code, stopped, &log_text) {
            self.notify(&format!("exit-{game_id}"), &notice);
        }
        if !stopped && secs < 8 && code != Some(0) {
            self.toast(&format!(
                "{game_name} closed right after starting. Log: {}",
                log.display()
            ));
        } else {
            self.toast(&format!("Played {game_name} for {}", model::fmt_duration(secs)));
        }
        self.refresh_header();
        self.refresh_shelf();
        self.rebuild_recent();
        self.rebuild_profile();
        self.sync_saves_after_exit(&game_id);
    }

    fn handle_tray(self: &Rc<Self>, event: TrayEvent) {
        match event {
            TrayEvent::Toggle if self.window.is_visible() => self.window.set_visible(false),
            TrayEvent::Toggle | TrayEvent::Show => self.window.present(),
            TrayEvent::Quit => {
                self.flush_running();
                if let Some(application) = self.window.application() {
                    application.quit();
                }
            }
        }
    }

    fn flush_running(&self) {
        let mut st = self.state.borrow_mut();
        let now = model::now_unix();
        let running: Vec<String> = st.running.iter().cloned().collect();
        for id in running {
            let Some(game) = st.library.game(&id).cloned() else {
                continue;
            };
            if game.session_start > 0 {
                let secs = (now - game.session_start).max(0) as u64;
                st.library
                    .record_session(&id, &game.name, game.session_start, secs);
                st.library.set_session_start(&id, now);
            }
        }
        let _ = st.library.save();
    }

    fn adopt_running(&self) {
        let pending: Vec<(String, String, i64)> = {
            let st = self.state.borrow();
            st.library
                .games
                .iter()
                .filter(|g| g.session_start > 0)
                .map(|g| (g.id.clone(), g.name.clone(), g.session_start))
                .collect()
        };
        let mut st = self.state.borrow_mut();
        for (id, name, started) in pending {
            if launcher::is_running(&id) {
                st.running.insert(id.clone());
                launcher::watch(id.clone(), name, started, None, model::log_path(&id), self.tx.clone());
            } else {
                st.library.set_session_start(&id, 0);
            }
        }
        let _ = st.library.save();
    }

    pub fn toggle_selected(self: &Rc<Self>) {
        let Some(id) = self.state.borrow().selected.clone() else {
            return;
        };
        let running = self.state.borrow().running.contains(&id);
        if running {
            self.stop(&id);
        } else {
            self.play(&id);
        }
    }

    pub fn stop(self: &Rc<Self>, id: &str) {
        let name = self
            .state
            .borrow()
            .library
            .game(id)
            .map(|g| g.name.clone())
            .unwrap_or_default();
        self.stopped.borrow_mut().insert(id.to_owned());
        launcher::stop(id);
        self.toast(&format!("Stopping {name}…"));
    }

    pub fn upsert_game(self: &Rc<Self>, game: Game) {
        let id = game.id.clone();
        let art_id = id.clone();
        let save_err = {
            let mut st = self.state.borrow_mut();
            st.library.upsert(game);
            st.selected = Some(id);
            st.library.save().err()
        };
        if let Some(err) = save_err {
            self.toast(&format!("Could not save library: {err}"));
        }
        self.bg_current.borrow_mut().clear();
        self.refresh_all();
        self.autofill_artwork(&art_id);
    }

    pub fn remove_game(self: &Rc<Self>, id: &str) {
        {
            let st = self.state.borrow();
            if st.running.contains(id) || st.launching.contains(id) {
                let name = st.library.game(id).map_or("The game", |g| g.name.as_str()).to_owned();
                drop(st);
                self.toast(&format!("{name} is running. Stop it before removing it."));
                return;
            }
        }
        let (is_epic, needs_download, epic_app) = {
            let st = self.state.borrow();
            let game = st.library.game(id);
            (
                game.is_some_and(Game::is_epic),
                game.is_some_and(Game::needs_download),
                game.map(|g| g.epic_app.clone()).unwrap_or_default(),
            )
        };
        if needs_download {
            self.toast("Games from your Epic account stay in the library until you log out.");
            return;
        }
        let save_err = {
            let mut st = self.state.borrow_mut();
            if is_epic {
                if let Some(game) = st.library.games.iter_mut().find(|g| g.id == id) {
                    game.exe.clear();
                }
            } else {
                st.library.remove(id);
                if st.selected.as_deref() == Some(id) {
                    st.selected = None;
                }
            }
            st.library.save().err()
        };
        if let Some(err) = save_err {
            self.toast(&format!("Could not save library: {err}"));
        }
        let id = id.to_owned();
        std::thread::spawn(move || {
            if is_epic {
                let _ = epic::uninstall(&epic_app);
            } else {
                launcher::remove_prefix(&id);
                artwork::remove(&id);
            }
        });
        self.bg_current.borrow_mut().clear();
        self.refresh_all();
    }

    pub fn save_config(self: &Rc<Self>) {
        let err = self.state.borrow().config.save().err();
        if let Some(err) = err {
            self.toast(&format!("Could not save settings: {err}"));
        }
    }
}

fn current_time() -> String {
    glib::DateTime::now_local()
        .ok()
        .and_then(|now| now.format("%H:%M").ok())
        .map(|s| s.to_string())
        .unwrap_or_else(|| "--:--".into())
}

fn clear_focus(window: &gtk::ApplicationWindow) {
    GtkWindowExt::set_focus(window, None::<&gtk::Widget>);
}
