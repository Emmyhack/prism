//! Floating panels (#640): a Source group panel shown in its own window.
//! Studio keeps the list (which panels float, where and how large) and
//! saves it with the workspace; `egui_ui::floating` draws the windows.

use super::PrismStudio;
use crate::i18n::en;
use crate::view_preferences::FloatingPanel;

/// The panels that can float, by the Source group's tab ID, with their
/// names. The Source monitor stays in its group.
pub(crate) const FLOATABLE: [(&str, &str); 9] = [
    ("Properties", en("Effect Controls")),
    ("Selection Properties", en("Properties")),
    ("Mixer", en("Audio Track Mixer")),
    ("Clip Mixer", en("Audio Clip Mixer")),
    ("Colour", en("Colour")),
    ("Scopes", en("Scopes")),
    ("Sound", en("Sound")),
    ("Timecode", en("Timecode")),
    ("Reference", en("Reference Monitor")),
];

/// A new window's size in points.
const SIZE: (f32, f32) = (480.0, 520.0);

/// Whether the panel `id` can float.
pub(crate) fn floatable(id: &str) -> bool {
    FLOATABLE.iter().any(|(panel, _)| *panel == id)
}

/// The name of the panel `id`.
pub(crate) fn name(id: &str) -> &'static str {
    FLOATABLE
        .iter()
        .find(|(panel, _)| *panel == id)
        .map_or("", |(_, name)| name)
}

/// Whether the panel `id` is floating.
pub(crate) fn is_floating(ui: &PrismStudio, id: &str) -> bool {
    ui.get_floating_panels().iter().any(|panel| panel.id == id)
}

/// Floats the panel `id` in a new window whose top-left corner is at
/// `x`, `y`. The panel's group shows its Source monitor instead.
pub(crate) fn undock(ui: &PrismStudio, id: &str, x: f32, y: f32) {
    if !floatable(id) || is_floating(ui, id) {
        return;
    }
    let mut panels = ui.get_floating_panels();
    // Each new window steps down and right, so none hides another.
    #[allow(clippy::cast_precision_loss)]
    let step = panels.len() as f32 * 28.0;
    panels.push(FloatingPanel {
        id: id.to_owned(),
        x: x + step,
        y: y + step,
        width: SIZE.0,
        height: SIZE.1,
    });
    ui.set_floating_panels(panels);
    if ui.get_inspector_tab().as_str() == id {
        ui.set_inspector_open(false);
    }
    ui.set_feedback(format!("{} is in its own window", name(id)).into());
}

/// Puts the panel `id` back in its group, in front.
pub(crate) fn dock(ui: &PrismStudio, id: &str) {
    let mut panels = ui.get_floating_panels();
    let before = panels.len();
    panels.retain(|panel| panel.id != id);
    if panels.len() == before {
        return;
    }
    ui.set_floating_panels(panels);
    ui.set_inspector_open(true);
    ui.set_inspector_tab(id.into());
    ui.set_feedback(format!("{} is back in its panel group", name(id)).into());
}

/// Window › Dock All Panels: every floating panel back in its group.
pub(crate) fn dock_all(ui: &PrismStudio) -> Result<(), String> {
    let count = ui.get_floating_panels().len();
    if count == 0 {
        return Err("No panels are floating".to_owned());
    }
    ui.set_floating_panels(Vec::new());
    ui.set_feedback(
        if count == 1 {
            "Docked 1 panel".to_owned()
        } else {
            format!("Docked {count} panels")
        }
        .into(),
    );
    Ok(())
}

/// Remembers where the window of panel `id` now is.
pub(crate) fn moved(ui: &PrismStudio, id: &str, rect: egui::Rect) {
    let mut panels = ui.get_floating_panels();
    let Some(panel) = panels.iter_mut().find(|panel| panel.id == id) else {
        return;
    };
    let sides = FloatingPanel::SIDES;
    let placed = FloatingPanel {
        id: panel.id.clone(),
        x: rect.left(),
        y: rect.top(),
        width: rect.width().clamp(*sides.start(), *sides.end()),
        height: rect.height().clamp(*sides.start(), *sides.end()),
    };
    if *panel != placed {
        *panel = placed;
        ui.set_floating_panels(panels);
    }
}

/// A saved window moved back on screen when its title bar would be out of
/// reach of `screen` (for example a display that is no longer connected).
pub(crate) fn on_screen(panel: &FloatingPanel, screen: egui::Rect) -> FloatingPanel {
    let width = panel.width.min(screen.width());
    let height = panel.height.min(screen.height());
    let reachable = panel.x + panel.width > screen.left() + 40.0
        && panel.x < screen.right() - 40.0
        && panel.y >= screen.top() - 4.0
        && panel.y < screen.bottom() - 40.0;
    if reachable {
        return panel.clone();
    }
    FloatingPanel {
        id: panel.id.clone(),
        x: screen.left() + (screen.width() - width) / 2.0,
        y: screen.top() + (screen.height() - height) / 2.0,
        width,
        height,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn undock_dock_and_dock_all() -> Result<(), Box<dyn std::error::Error>> {
        let ui = PrismStudio::new()?;
        ui.set_inspector_open(true);
        ui.set_inspector_tab("Mixer".into());
        undock(&ui, "Mixer", 100.0, 100.0);
        undock(&ui, "Mixer", 100.0, 100.0);
        undock(&ui, "Source", 100.0, 100.0);
        undock(&ui, "Scopes", 100.0, 100.0);
        let panels = ui.get_floating_panels();
        assert_eq!(panels.len(), 2, "once each, and never the Source monitor");
        assert!(!ui.get_inspector_open(), "the group shows Source");
        assert_eq!((panels[1].x, panels[1].y), (128.0, 128.0), "stepped");
        moved(
            &ui,
            "Mixer",
            egui::Rect::from_min_size(egui::pos2(5.0, 6.0), egui::vec2(50.0, 900.0)),
        );
        let mixer = &ui.get_floating_panels()[0];
        assert_eq!(
            (mixer.x, mixer.y, mixer.width, mixer.height),
            (5.0, 6.0, 160.0, 900.0)
        );
        dock(&ui, "Mixer");
        assert!(!is_floating(&ui, "Mixer"));
        assert_eq!(ui.get_inspector_tab().as_str(), "Mixer", "docked in front");
        assert_eq!(dock_all(&ui), Ok(()));
        assert!(ui.get_floating_panels().is_empty());
        assert!(dock_all(&ui).is_err());
        Ok(())
    }

    #[test]
    fn a_window_off_screen_comes_back() {
        let screen = egui::Rect::from_min_size(egui::Pos2::ZERO, egui::vec2(1440.0, 900.0));
        let panel = |x, y| FloatingPanel {
            id: "Scopes".into(),
            x,
            y,
            width: 480.0,
            height: 520.0,
        };
        assert_eq!(on_screen(&panel(100.0, 80.0), screen), panel(100.0, 80.0));
        // On a second display to the right that is gone.
        let back = on_screen(&panel(2400.0, 80.0), screen);
        assert_eq!((back.x, back.y), (480.0, 190.0));
        // Title bar above the top of the screen.
        assert!((on_screen(&panel(100.0, -300.0), screen).y - 190.0).abs() < f32::EPSILON);
    }

    #[test]
    fn saved_windows_are_checked() {
        let panel = |id: &str, width| FloatingPanel {
            id: id.into(),
            x: 0.0,
            y: 0.0,
            width,
            height: 400.0,
        };
        let view = |panels| crate::view_preferences::ViewPreferences {
            floating_panels: panels,
            ..crate::view_preferences::ViewPreferences::default()
        };
        assert!(view(vec![panel("Mixer", 400.0)]).validate().is_ok());
        for bad in [
            vec![panel("Source", 400.0)],
            vec![panel("Mixer", 20.0)],
            vec![panel("Mixer", f32::NAN)],
            vec![panel("Mixer", 400.0), panel("Mixer", 400.0)],
        ] {
            assert!(view(bad).validate().is_err());
        }
    }
}
