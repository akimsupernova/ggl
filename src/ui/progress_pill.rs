use gtk4 as gtk;
use gtk::glib;
use gtk::prelude::*;
use gtk::subclass::prelude::*;

use super::net::Download;

glib::wrapper! {
    /// A pill-shaped download indicator. A blue-to-cyan gradient fills the pill
    /// from the left as the download progresses, and the label and icon switch
    /// colour exactly where the fill edge passes under them.
    pub struct ProgressPill(ObjectSubclass<imp::ProgressPill>)
        @extends gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
}

impl ProgressPill {
    pub fn new() -> Self {
        glib::Object::new()
    }

    /// Sets the text shown inside the pill, for example "Downloading...".
    pub fn set_text(&self, text: &str) {
        let imp = self.imp();
        if *imp.text.borrow() != text {
            *imp.text.borrow_mut() = text.to_owned();
            self.queue_draw();
        }
    }

    /// Moves the fill towards `fraction` (0.0 to 1.0) with an eased animation.
    /// `key` identifies what is being downloaded: when it changes, or when the
    /// value goes backwards, the fill jumps instead of animating.
    pub fn set_progress(&self, fraction: f64, key: &str) {
        let imp = self.imp();
        let fraction = fraction.clamp(0.0, 1.0);
        let same_key = *imp.key.borrow() == key;
        if !same_key {
            *imp.key.borrow_mut() = key.to_owned();
        }
        imp.target.set(fraction);
        if !same_key || fraction < imp.shown.get() {
            imp.shown.set(fraction);
            self.queue_draw();
            return;
        }
        if !imp.ticking.get() && (fraction - imp.shown.get()).abs() > imp::SETTLE {
            imp.ticking.set(true);
            imp.last_frame.set(None);
            self.add_tick_callback(|pill, clock| pill.imp().advance(pill, clock.frame_time()));
        }
    }

    /// Shows `dl` in `button`: the pill replaces the button's label and its
    /// fill follows the download. `active_text` is shown once bytes are flowing.
    pub fn show_in(&self, button: &gtk::Button, dl: &Download, active_text: &str) {
        self.set_text(if dl.percent > 0.0 { active_text } else { "Queued..." });
        self.set_progress(dl.percent / 100.0, &dl.app_name);
        self.attach(button);
    }

    /// Puts this pill inside `button`, unless it already is its child.
    pub fn attach(&self, button: &gtk::Button) {
        if button.child().as_ref() != Some(self.upcast_ref::<gtk::Widget>()) {
            button.set_child(Some(self));
        }
    }
}

impl Default for ProgressPill {
    fn default() -> Self {
        Self::new()
    }
}

/// Swaps the button between its normal pill style and the download style.
pub fn style_button(button: &gtk::Button, downloading: bool) {
    if downloading {
        button.remove_css_class("launch-pill");
        button.add_css_class("download-pill");
    } else {
        button.remove_css_class("download-pill");
        button.add_css_class("launch-pill");
    }
}

mod imp {
    use std::cell::{Cell, RefCell};

    use gtk4 as gtk;
    use gtk::prelude::*;
    use gtk::subclass::prelude::*;
    use gtk::{gdk, glib, graphene, gsk};

    pub const SETTLE: f64 = 0.0005;
    const RATE: f64 = 7.0;
    const MAX_FRAME_SECS: f64 = 0.1;

    const WIDTH: i32 = 224;
    // Must match the other pills: 10px padding around a content box of at
    // least 24px (see `min-height` on `.launch-pill` in style.css), so the
    // button row never changes height when a download starts or ends.
    const PAD_Y: i32 = 10;
    const MIN_TEXT_H: i32 = 24;
    const ICON: f32 = 18.0;
    const GAP: f32 = 9.0;

    const CYAN: gdk::RGBA = gdk::RGBA::new(0.18, 0.90, 0.86, 1.0);
    const INK: gdk::RGBA = gdk::RGBA::new(0.05, 0.09, 0.14, 1.0);
    const FILL_START: gdk::RGBA = gdk::RGBA::new(0.07, 0.60, 1.0, 1.0);
    const FILL_END: gdk::RGBA = gdk::RGBA::new(0.0, 1.0, 0.93, 1.0);

    pub struct ProgressPill {
        pub shown: Cell<f64>,
        pub target: Cell<f64>,
        pub ticking: Cell<bool>,
        pub last_frame: Cell<Option<i64>>,
        pub text: RefCell<String>,
        pub key: RefCell<String>,
    }

    impl Default for ProgressPill {
        fn default() -> Self {
            Self {
                shown: Cell::new(0.0),
                target: Cell::new(0.0),
                ticking: Cell::new(false),
                last_frame: Cell::new(None),
                text: RefCell::new("Downloading...".to_owned()),
                key: RefCell::new(String::new()),
            }
        }
    }

    #[glib::object_subclass]
    impl ObjectSubclass for ProgressPill {
        const NAME: &'static str = "GlassveilProgressPill";
        type Type = super::ProgressPill;
        type ParentType = gtk::Widget;

        fn class_init(klass: &mut Self::Class) {
            klass.set_css_name("progresspill");
        }
    }

    impl ObjectImpl for ProgressPill {}

    impl WidgetImpl for ProgressPill {
        fn measure(&self, orientation: gtk::Orientation, _for_size: i32) -> (i32, i32, i32, i32) {
            match orientation {
                gtk::Orientation::Horizontal => (WIDTH, WIDTH, -1, -1),
                _ => {
                    let layout = self.obj().create_pango_layout(Some("Ag"));
                    let height = layout.pixel_size().1.max(MIN_TEXT_H) + PAD_Y * 2;
                    (height, height, -1, -1)
                }
            }
        }

        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let obj = self.obj();
            let (w, h) = (obj.width() as f32, obj.height() as f32);
            if w <= 0.0 || h <= 0.0 {
                return;
            }
            let layout = obj.create_pango_layout(Some(self.text.borrow().as_str()));
            let (text_w, text_h) = layout.pixel_size();
            let content_w = ICON + GAP + text_w as f32;
            let x = ((w - content_w) / 2.0).round();
            let text_y = ((h - text_h as f32) / 2.0).round();
            let icon_y = ((h - ICON) / 2.0).round();

            let pill = graphene::Rect::new(0.0, 0.0, w, h);
            snapshot.push_rounded_clip(&gsk::RoundedRect::from_rect(pill, h / 2.0));

            draw_content(snapshot, &layout, (x, icon_y, text_y), &CYAN);

            let fill_w = (w * self.shown.get().clamp(0.0, 1.0) as f32).round();
            if fill_w > 0.0 {
                let fill = graphene::Rect::new(0.0, 0.0, fill_w, h);
                snapshot.push_clip(&fill);
                snapshot.append_linear_gradient(
                    &fill,
                    &graphene::Point::new(0.0, 0.0),
                    &graphene::Point::new(fill_w, 0.0),
                    &[
                        gsk::ColorStop::new(0.0, FILL_START),
                        gsk::ColorStop::new(1.0, FILL_END),
                    ],
                );
                draw_content(snapshot, &layout, (x, icon_y, text_y), &INK);
                snapshot.pop();
            }
            snapshot.pop();
        }
    }

    impl ProgressPill {
        pub fn advance(&self, pill: &super::ProgressPill, now: i64) -> glib::ControlFlow {
            let dt = match self.last_frame.replace(Some(now)) {
                Some(previous) => ((now - previous) as f64 / 1_000_000.0).clamp(0.0, MAX_FRAME_SECS),
                None => 1.0 / 60.0,
            };
            let target = self.target.get();
            let shown = self.shown.get();
            let gap = target - shown;
            if gap.abs() <= SETTLE {
                self.shown.set(target);
                self.ticking.set(false);
                pill.queue_draw();
                return glib::ControlFlow::Break;
            }
            self.shown.set(shown + gap * (1.0 - (-RATE * dt).exp()));
            pill.queue_draw();
            glib::ControlFlow::Continue
        }
    }

    fn draw_content(
        snapshot: &gtk::Snapshot,
        layout: &gtk::pango::Layout,
        (x, icon_y, text_y): (f32, f32, f32),
        color: &gdk::RGBA,
    ) {
        snapshot.save();
        snapshot.translate(&graphene::Point::new(x, icon_y));
        draw_icon(snapshot, color);
        snapshot.restore();

        snapshot.save();
        snapshot.translate(&graphene::Point::new(x + ICON + GAP, text_y));
        snapshot.append_layout(layout, color);
        snapshot.restore();
    }

    /// A download arrow with a base line, drawn from rounded bars in an
    /// 18 x 18 box so that it keeps the same colour rules as the text.
    fn draw_icon(snapshot: &gtk::Snapshot, color: &gdk::RGBA) {
        let thick = 2.4;
        bar(snapshot, color, (9.0, 6.6), 11.5, thick, 90.0);
        bar(snapshot, color, (6.55, 9.9), 7.2, thick, 45.0);
        bar(snapshot, color, (11.45, 9.9), 7.2, thick, -45.0);
        bar(snapshot, color, (9.0, 16.4), 16.0, thick, 0.0);
    }

    fn bar(
        snapshot: &gtk::Snapshot,
        color: &gdk::RGBA,
        (cx, cy): (f32, f32),
        len: f32,
        thick: f32,
        degrees: f32,
    ) {
        let rect = graphene::Rect::new(-len / 2.0, -thick / 2.0, len, thick);
        snapshot.save();
        snapshot.translate(&graphene::Point::new(cx, cy));
        snapshot.rotate(degrees);
        snapshot.push_rounded_clip(&gsk::RoundedRect::from_rect(rect, thick / 2.0));
        snapshot.append_color(color, &rect);
        snapshot.pop();
        snapshot.restore();
    }
}
