use std::cell::Cell;
use std::rc::Rc;

use gtk4 as gtk;
use gtk::prelude::*;
use gtk::{gdk, glib};

const RATE: f64 = 12.0;
const SETTLE_DISTANCE: f64 = 0.4;
const MAX_FRAME_SECS: f64 = 0.1;

#[derive(Default)]
struct Motion {
    target: Cell<f64>,
    last_frame: Cell<Option<i64>>,
    running: Cell<bool>,
}

pub fn enable(scroll: &gtk::ScrolledWindow) {
    let motion = Rc::new(Motion::default());
    let controller = gtk::EventControllerScroll::new(gtk::EventControllerScrollFlags::VERTICAL);
    controller.set_propagation_phase(gtk::PropagationPhase::Capture);

    let weak = scroll.downgrade();
    controller.connect_scroll(move |controller, _dx, dy| {
        if controller.unit() != gdk::ScrollUnit::Wheel {
            return glib::Propagation::Proceed;
        }
        let Some(scroll) = weak.upgrade() else {
            return glib::Propagation::Proceed;
        };

        let adjustment = scroll.vadjustment();
        let (lower, upper) = scroll_range(&adjustment);
        let step = adjustment.page_size().powf(2.0 / 3.0);
        let base = if motion.running.get() {
            motion.target.get()
        } else {
            adjustment.value()
        };
        motion.target.set((base + dy * step).clamp(lower, upper));

        if !motion.running.get() {
            motion.running.set(true);
            motion.last_frame.set(None);
            let motion = Rc::clone(&motion);
            scroll.add_tick_callback(move |scroll, clock| {
                advance(&motion, &scroll.vadjustment(), clock.frame_time())
            });
        }
        glib::Propagation::Stop
    });
    scroll.add_controller(controller);
}

fn scroll_range(adjustment: &gtk::Adjustment) -> (f64, f64) {
    let lower = adjustment.lower();
    (lower, (adjustment.upper() - adjustment.page_size()).max(lower))
}

fn advance(motion: &Motion, adjustment: &gtk::Adjustment, now: i64) -> glib::ControlFlow {
    let dt = match motion.last_frame.replace(Some(now)) {
        Some(previous) => ((now - previous) as f64 / 1_000_000.0).clamp(0.0, MAX_FRAME_SECS),
        None => 1.0 / 60.0,
    };

    let (lower, upper) = scroll_range(adjustment);
    let target = motion.target.get().clamp(lower, upper);
    let value = adjustment.value();
    let gap = target - value;

    if gap.abs() < SETTLE_DISTANCE {
        adjustment.set_value(target);
        motion.running.set(false);
        return glib::ControlFlow::Break;
    }
    adjustment.set_value(value + gap * (1.0 - (-RATE * dt).exp()));
    glib::ControlFlow::Continue
}
