//! The Studio window for tests: the real egui interface, drawn offscreen by
//! `offscreen.rs` and driven with real pointer and key events. The window's
//! keyboard handling runs every frame, as in the app.

use super::offscreen::{Offscreen, snapshot};
use super::probe::LayoutProbe;
use super::{Studio, icons::Icons, textures::Textures};
use crate::native_ui::{NativeExportRuntime, PrismStudio};
use egui::{Event, Key, Modifiers, PointerButton, Pos2, pos2};
use std::cell::{Cell, RefCell};
use std::rc::Rc;

type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

pub(in crate::native_ui) struct TestWindow {
    studio: Studio,
    screen: RefCell<Offscreen>,
    size: Cell<(u32, u32)>,
}

impl TestWindow {
    /// A 1440 × 900 window showing `ui`, whose callbacks `runtime` serves.
    pub(in crate::native_ui) fn new(
        ui: &PrismStudio,
        runtime: &Rc<NativeExportRuntime>,
    ) -> TestResult<Self> {
        Ok(Self {
            studio: Studio {
                ui: ui.clone(),
                runtime: Rc::clone(runtime),
                icons: Icons::default(),
                textures: Textures::default(),
                scopes: super::scope_view::ScopeCache::default(),
                probe: RefCell::default(),
                pen: RefCell::default(),
                stock: RefCell::default(),
                libraries: RefCell::default(),
                markers: RefCell::default(),
            },
            screen: RefCell::new(Offscreen::new(1440, 900, 1.0)?),
            size: Cell::new((1440, 900)),
        })
    }

    pub(in crate::native_ui) fn set_size(&self, width: u32, height: u32) {
        self.size.set((width, height));
        self.screen.borrow_mut().set_size(width, height);
        #[allow(clippy::cast_precision_loss)]
        self.studio.ui.window().set_size(
            crate::native_ui::toolkit_plain::PhysicalSize { width, height },
            1.0,
        );
    }

    /// One frame with `events`; returns the picture.
    pub(in crate::native_ui) fn frame(&self, events: Vec<Event>) -> TestResult<egui::ColorImage> {
        let studio = &self.studio;
        Ok(self.screen.borrow_mut().frame(events, |ui| {
            studio.keyboard(ui.ctx());
            studio.draw(ui);
        })?)
    }

    /// Draws until layout settles; with `PRISM_UI_SNAPSHOTS` set, saves the
    /// picture as `<name>-<width>.ppm`.
    pub(in crate::native_ui) fn draw(&self, name: &str) -> TestResult<egui::ColorImage> {
        self.frame(Vec::new())?;
        let image = self.frame(Vec::new())?;
        snapshot(&image, &format!("{name}-{}", self.size.get().0));
        Ok(image)
    }

    /// Sets the Markers panel's search and filters.
    pub(in crate::native_ui) fn filter_markers(&self, filter: super::markers_panel::MarkerFilter) {
        *self.studio.markers.borrow_mut() = filter;
    }

    /// The centre of the first control a screen reader names `name`, as
    /// a fresh frame lays it out (turning the accessibility tree on).
    pub(in crate::native_ui) fn named(&self, name: &str) -> Option<Pos2> {
        self.screen.borrow_mut().enable_accessibility();
        self.frame(Vec::new()).ok()?;
        self.screen.borrow().accessible_centre(name)
    }

    /// Where the last frame put the panels.
    pub(in crate::native_ui) fn probe(&self) -> LayoutProbe {
        self.studio.probe.borrow().clone()
    }

    fn button(pos: Pos2, button: PointerButton, pressed: bool, modifiers: Modifiers) -> Event {
        Event::PointerButton {
            pos,
            button,
            pressed,
            modifiers,
        }
    }

    /// A real click with `button` at `pos`, holding `modifiers`.
    pub(in crate::native_ui) fn click_with(
        &self,
        pos: Pos2,
        button: PointerButton,
        modifiers: Modifiers,
    ) -> TestResult {
        self.frame(vec![Event::PointerMoved(pos)])?;
        self.frame(vec![Self::button(pos, button, true, modifiers)])?;
        self.frame(vec![Self::button(pos, button, false, modifiers)])?;
        self.frame(Vec::new())?;
        Ok(())
    }

    pub(in crate::native_ui) fn click(&self, pos: Pos2) -> TestResult {
        self.click_with(pos, PointerButton::Primary, Modifiers::NONE)
    }

    /// Two quick left clicks at `pos`.
    pub(in crate::native_ui) fn double_click(&self, pos: Pos2) -> TestResult {
        let press = |pressed| Self::button(pos, PointerButton::Primary, pressed, Modifiers::NONE);
        self.frame(vec![Event::PointerMoved(pos)])?;
        for pressed in [true, false, true, false] {
            self.frame(vec![press(pressed)])?;
        }
        self.frame(Vec::new())?;
        Ok(())
    }

    pub(in crate::native_ui) fn right_click(&self, pos: Pos2) -> TestResult {
        self.click_with(pos, PointerButton::Secondary, Modifiers::NONE)
    }

    /// A real left-button drag from `from` to `to` in eight steps.
    pub(in crate::native_ui) fn drag(&self, from: Pos2, to: Pos2) -> TestResult {
        self.frame(vec![Event::PointerMoved(from)])?;
        self.frame(vec![Self::button(
            from,
            PointerButton::Primary,
            true,
            Modifiers::NONE,
        )])?;
        for step in 1..=8_u8 {
            let t = f32::from(step) / 8.0;
            self.frame(vec![Event::PointerMoved(from + (to - from) * t)])?;
        }
        self.frame(vec![Self::button(
            to,
            PointerButton::Primary,
            false,
            Modifiers::NONE,
        )])?;
        self.frame(Vec::new())?;
        Ok(())
    }

    /// Presses and releases `key` holding `modifiers`.
    pub(in crate::native_ui) fn key(&self, key: Key, modifiers: Modifiers) -> TestResult {
        let event = |pressed| Event::Key {
            key,
            physical_key: None,
            pressed,
            repeat: false,
            modifiers,
        };
        self.frame(vec![event(true)])?;
        self.frame(vec![event(false)])?;
        Ok(())
    }

    /// Types `text` into the focused field.
    pub(in crate::native_ui) fn type_text(&self, text: &str) -> TestResult {
        self.frame(vec![Event::Text(text.to_owned())])?;
        Ok(())
    }
}

/// The point at sequence `ratio` across the lanes, in the middle of the
/// track whose header is `track` (an index in `tracks`).
pub(in crate::native_ui) fn lane_point(
    probe: &LayoutProbe,
    ratio: f32,
    track: usize,
) -> Option<Pos2> {
    let (_, view) = probe.lanes?;
    let header = probe.track_headers.get(track).copied().flatten()?;
    Some(pos2(view.x(ratio), header.center().y))
}

/// The centre of timeline clip `index`.
pub(in crate::native_ui) fn clip_centre(probe: &LayoutProbe, index: usize) -> Option<Pos2> {
    Some(probe.clips.get(index).copied().flatten()?.center())
}
