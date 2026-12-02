use std::cell::Cell;

use gtk4 as gtk;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gdk, glib, graphene, gsk};

const FADE_LENGTH_HORIZONTAL: f32 = 72.0;
const FADE_LENGTH_VERTICAL: f32 = 56.0;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct FadeEdges {
        pub start: Cell<f32>,
        pub end: Cell<f32>,
    }

    #[glib::object_subclass]
    impl ObjectSubclass for FadeEdges {
        const NAME: &'static str = "GlassveilFadeEdges";
        type Type = super::FadeEdges;
        type ParentType = gtk::Box;
    }

    impl ObjectImpl for FadeEdges {}

    impl WidgetImpl for FadeEdges {
        fn snapshot(&self, snapshot: &gtk::Snapshot) {
            let widget = self.obj();
            let (start, end) = (self.start.get(), self.end.get());
            let width = widget.width() as f32;
            let height = widget.height() as f32;
            if (start <= 0.0 && end <= 0.0) || width <= 0.0 || height <= 0.0 {
                self.parent_snapshot(snapshot);
                return;
            }

            let vertical = widget.orientation() == gtk::Orientation::Vertical;
            let (length, zone, end_point) = if vertical {
                (height, FADE_LENGTH_VERTICAL, graphene::Point::new(0.0, height))
            } else {
                (width, FADE_LENGTH_HORIZONTAL, graphene::Point::new(width, 0.0))
            };

            let fade = (zone / length).min(0.5);
            let black = |alpha: f32| gdk::RGBA::new(0.0, 0.0, 0.0, alpha);
            let stops = [
                gsk::ColorStop::new(0.0, black(1.0 - start)),
                gsk::ColorStop::new(fade, black(1.0)),
                gsk::ColorStop::new(1.0 - fade, black(1.0)),
                gsk::ColorStop::new(1.0, black(1.0 - end)),
            ];

            snapshot.push_mask(gsk::MaskMode::Alpha);
            snapshot.append_linear_gradient(
                &graphene::Rect::new(0.0, 0.0, width, height),
                &graphene::Point::new(0.0, 0.0),
                &end_point,
                &stops,
            );
            snapshot.pop();
            self.parent_snapshot(snapshot);
            snapshot.pop();
        }
    }

    impl BoxImpl for FadeEdges {}
}

glib::wrapper! {
    pub struct FadeEdges(ObjectSubclass<imp::FadeEdges>)
        @extends gtk::Box, gtk::Widget,
        @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget, gtk::Orientable;
}

impl FadeEdges {
    pub fn new() -> Self {
        glib::Object::new()
    }

    pub fn vertical() -> Self {
        let fade = Self::new();
        fade.set_orientation(gtk::Orientation::Vertical);
        fade
    }

    pub fn follow(&self, adjustment: &gtk::Adjustment) {
        let weak = self.downgrade();
        let update = move |adj: &gtk::Adjustment| {
            if let Some(fade) = weak.upgrade() {
                fade.sync(adj);
            }
        };
        adjustment.connect_value_changed(update.clone());
        adjustment.connect_changed(update);
        self.sync(adjustment);
    }

    fn sync(&self, adjustment: &gtk::Adjustment) {
        let zone = f64::from(if self.orientation() == gtk::Orientation::Vertical {
            FADE_LENGTH_VERTICAL
        } else {
            FADE_LENGTH_HORIZONTAL
        });
        let value = adjustment.value();
        let hidden_end = adjustment.upper() - adjustment.page_size() - value;
        let start = (value / zone).clamp(0.0, 1.0) as f32;
        let end = (hidden_end / zone).clamp(0.0, 1.0) as f32;

        let imp = self.imp();
        if (imp.start.get() - start).abs() > f32::EPSILON
            || (imp.end.get() - end).abs() > f32::EPSILON
        {
            imp.start.set(start);
            imp.end.set(end);
            self.queue_draw();
        }
    }
}

impl Default for FadeEdges {
    fn default() -> Self {
        Self::new()
    }
}
