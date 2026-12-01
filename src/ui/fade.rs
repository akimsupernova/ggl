use std::cell::Cell;

use gtk4 as gtk;
use gtk::prelude::*;
use gtk::subclass::prelude::*;
use gtk::{gdk, glib, graphene, gsk};

const FADE_WIDTH: f32 = 72.0;

mod imp {
    use super::*;

    #[derive(Default)]
    pub struct FadeEdges {
        pub left: Cell<f32>,
        pub right: Cell<f32>,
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
            let (left, right) = (self.left.get(), self.right.get());
            let width = widget.width() as f32;
            let height = widget.height() as f32;
            if (left <= 0.0 && right <= 0.0) || width <= 0.0 || height <= 0.0 {
                self.parent_snapshot(snapshot);
                return;
            }

            let fade = (FADE_WIDTH / width).min(0.5);
            let black = |alpha: f32| gdk::RGBA::new(0.0, 0.0, 0.0, alpha);
            let stops = [
                gsk::ColorStop::new(0.0, black(1.0 - left)),
                gsk::ColorStop::new(fade, black(1.0)),
                gsk::ColorStop::new(1.0 - fade, black(1.0)),
                gsk::ColorStop::new(1.0, black(1.0 - right)),
            ];

            snapshot.push_mask(gsk::MaskMode::Alpha);
            snapshot.append_linear_gradient(
                &graphene::Rect::new(0.0, 0.0, width, height),
                &graphene::Point::new(0.0, 0.0),
                &graphene::Point::new(width, 0.0),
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
        let zone = f64::from(FADE_WIDTH);
        let value = adjustment.value();
        let hidden_right = adjustment.upper() - adjustment.page_size() - value;
        let left = (value / zone).clamp(0.0, 1.0) as f32;
        let right = (hidden_right / zone).clamp(0.0, 1.0) as f32;

        let imp = self.imp();
        if (imp.left.get() - left).abs() > f32::EPSILON
            || (imp.right.get() - right).abs() > f32::EPSILON
        {
            imp.left.set(left);
            imp.right.set(right);
            self.queue_draw();
        }
    }
}

impl Default for FadeEdges {
    fn default() -> Self {
        Self::new()
    }
}
