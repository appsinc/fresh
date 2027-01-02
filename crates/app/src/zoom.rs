//! The viewport's zoom, as the keyboard and the wheel drive it.
//!
//! Split from `edit.rs` at the 800-line cap, and the seam is a real one:
//! nothing here touches the document. A zoom changes what the canvas is
//! looking at, never what is in it, which is also why every method ends at
//! `self.view` and the `fit_to` the frame tools share.

use crate::State;

impl State {
    /// Zoom about a point in the slot, so what is under the pointer stays put.
    ///
    /// **About the pointer, not the centre.** Zooming about the centre moves
    /// whatever you were looking at off under your own cursor, which is the
    /// difference between a viewport you can aim and one you have to chase.
    pub(crate) fn zoom_at(&mut self, ticks: f32, x: f32, y: f32) {
        const MIN: f32 = 0.02;
        const MAX: f32 = 64.0;
        // The canvas point currently under the pointer.
        let before = (
            self.view.pan[0] + x / self.view.zoom,
            self.view.pan[1] + y / self.view.zoom,
        );
        // A multiplicative step, so each tick feels the same at every scale.
        let next = (self.view.zoom * 1.1_f32.powf(ticks)).clamp(MIN, MAX);
        self.view.zoom = next;
        // Put that same point back under the pointer.
        self.view.pan = [before.0 - x / next, before.1 - y / next];
    }

    /// Fit everything on the page in the view.
    pub(crate) fn zoom_to_fit(&mut self) {
        let Some(page) = crate::document::page(&self.doc.editor) else {
            return;
        };
        let theme = crate::document::theme(&self.doc.editor);
        let library = client::component::library(&self.doc.editor);
        let rects = client::layout::solve_with(
            &self.doc.editor,
            page,
            client::layout::Space::Fixed(crate::document::PAGE.0, crate::document::PAGE.1),
            self.active(),
            &library,
            &theme,
        );
        let Some(first) = rects.first() else { return };
        let (mut x0, mut y0, mut x1, mut y1) = (first.x, first.y, first.x, first.y);
        for r in &rects {
            x0 = x0.min(r.x);
            y0 = y0.min(r.y);
            x1 = x1.max(r.x + r.w);
            y1 = y1.max(r.y + r.h);
        }
        let (w, h) = (x1 - x0, y1 - y0);
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        self.fit_to(w, h);
    }

    /// Zoom to 100%, keeping the slot's centre where it is.
    pub(crate) fn zoom_reset(&mut self) {
        let (sw, sh) = self.canvas_slot;
        self.zoom_at(
            (1.0_f32 / self.view.zoom).ln() / 1.1_f32.ln(),
            sw / 2.0,
            sh / 2.0,
        );
    }
}
