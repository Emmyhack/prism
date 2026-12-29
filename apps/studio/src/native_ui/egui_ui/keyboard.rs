//! The window's keyboard handling: Escape
//! closes Commands, Ctrl/Cmd+Shift+P toggles it, the Edit workspace's keys go
//! through `edit-shortcut`, and Ctrl/Cmd Z, S, N, O, I and K work everywhere.
//! Keys typed into a text field stay with the field. While Tab has put the
//! keyboard focus on a control, Space and Return press it and the arrows
//! and Tab move the focus, so those keys do not also reach Studio. A focused
//! fader, colour control or handle takes the arrows and Home to change its
//! value (`widgets::nudge`).

use super::Studio;
use crate::i18n::ident;
use egui::{Key, Modifiers};

/// The key's name as `edit_shortcuts::resolve` expects it.
fn key_name(key: Key) -> String {
    match key {
        Key::Space => ident("Space").to_owned(),
        Key::ArrowLeft => ident("Left").to_owned(),
        Key::ArrowRight => ident("Right").to_owned(),
        Key::ArrowUp => ident("Up").to_owned(),
        Key::ArrowDown => ident("Down").to_owned(),
        Key::Home => ident("Home").to_owned(),
        Key::End => ident("End").to_owned(),
        Key::Delete => ident("Delete").to_owned(),
        Key::Backspace => ident("Backspace").to_owned(),
        // egui's symbol is the minus sign U+2212; the table uses "-".
        Key::Minus => "-".to_owned(),
        other => other.symbol_or_name().to_lowercase(),
    }
}

/// Digits and the backquote key go by where they sit on the keyboard, so
/// Shift+1 is still 1 (not `!`) and other layouts reach them too. With
/// Shift, so do = and - (Expand and Shrink Tracks), which Shift turns into
/// + and _.
fn by_place(key: Key, physical: Option<Key>, shift: bool) -> Key {
    match physical {
        Some(place @ (Key::Equals | Key::Minus)) if shift => place,
        Some(
            place @ (Key::Backtick
            | Key::Num0
            | Key::Num1
            | Key::Num2
            | Key::Num3
            | Key::Num4
            | Key::Num5
            | Key::Num6
            | Key::Num7
            | Key::Num8
            | Key::Num9),
        ) => place,
        _ => key,
    }
}

/// Keys a focused control uses: Space and Return press it, Tab and the
/// arrows move the focus on (egui's own keyboard navigation).
fn navigates(key: Key, modifiers: Modifiers) -> bool {
    let plain = !(modifiers.command || modifiers.ctrl || modifiers.alt);
    plain
        && matches!(
            key,
            Key::Space
                | Key::Enter
                | Key::Tab
                | Key::ArrowUp
                | Key::ArrowDown
                | Key::ArrowLeft
                | Key::ArrowRight
        )
}

impl Studio {
    /// Handles this frame's key presses.
    pub(super) fn keyboard(&self, ctx: &egui::Context) {
        let typing = ctx.egui_wants_keyboard_input();
        let focused = ctx.memory(|memory| memory.focused().is_some());
        let adjusting = super::widgets::focus_adjusts(ctx);
        let presses: Vec<(Key, Modifiers)> = ctx.input(|input| {
            input
                .events
                .iter()
                .filter_map(|event| match event {
                    egui::Event::Key {
                        key,
                        physical_key,
                        pressed: true,
                        modifiers,
                        ..
                    } => Some((by_place(*key, *physical_key, modifiers.shift), *modifiers)),
                    _ => None,
                })
                .collect()
        });
        for (key, modifiers) in presses {
            if focused && !typing && navigates(key, modifiers) {
                continue;
            }
            // Home puts a focused fader, wheel or curve point back to neutral.
            if adjusting && !typing && key == Key::Home && modifiers.is_none() {
                continue;
            }
            self.key_pressed(key, modifiers, typing);
        }
    }

    /// One key press; returns whether Studio used it.
    pub(super) fn key_pressed(&self, key: Key, modifiers: Modifiers, typing: bool) -> bool {
        let primary = modifiers.command || modifiers.ctrl;
        // Change in the Keyboard Shortcuts panel takes the next key (#642).
        if !self.ui.get_shortcut_capture().is_empty() {
            let name = if key == Key::Escape {
                ident("Escape").to_owned()
            } else {
                key_name(key)
            };
            return crate::native_ui::shortcut_editor::capture(
                &self.ui,
                &name,
                primary,
                modifiers.shift,
                modifiers.alt,
            );
        }
        if !typing
            && !primary
            && let Some(used) = self.pen_key(key)
        {
            return used;
        }
        if key == Key::Escape {
            // Escape closes whichever overlay is open.
            self.ui.set_palette_open(false);
            self.ui.set_speed_dialog_open(false);
            self.ui.set_paste_attributes_open(false);
            self.ui.set_workspace_save_open(false);
            self.runtime.multicam.draft.borrow_mut().take();
            if self.trim_active() {
                self.ui.invoke_command_invoked("trim.exit".into());
            }
            return true;
        }
        if self.ui.get_paste_attributes_open() {
            if key == Key::Enter {
                self.ui.invoke_command_invoked(
                    if self.ui.get_paste_attributes_removing() {
                        "edit.remove_attributes_apply"
                    } else {
                        "edit.paste_attributes_apply"
                    }
                    .into(),
                );
                return true;
            }
            return false;
        }
        if self.ui.get_speed_dialog_open()
            || self.ui.get_workspace_save_open()
            || self.runtime.multicam.draft.borrow().is_some()
        {
            return false;
        }
        if primary && modifiers.shift && key == Key::P {
            if self.ui.get_palette_open() {
                self.ui.set_palette_open(false);
            } else {
                self.open_palette();
            }
            return true;
        }
        if self.ui.get_palette_open() || typing {
            return false;
        }
        // Colour mode has the monitor and timeline too, so it keeps their keys.
        let editing = matches!(self.ui.get_active_workspace().as_str(), "EDIT" | "COLOUR");
        if editing
            && self.ui.invoke_edit_shortcut(
                key_name(key).into(),
                primary,
                modifiers.shift,
                modifiers.alt,
            )
        {
            return true;
        }
        // Elsewhere the application shortcuts, such as Save and Undo, still
        // work, by whatever keys the table now gives them (#727).
        if !editing {
            let premiere = self.ui.get_keyboard_preset().as_str() == "Premiere";
            if let Some(crate::edit_shortcuts::Target::Command(command)) =
                crate::edit_shortcuts::resolve_where(
                    &key_name(key),
                    (primary, modifiers.shift, modifiers.alt),
                    premiere,
                    false,
                )
            {
                self.ui.invoke_command_invoked(command.into());
                return true;
            }
        }
        // Premiere's Paste Attributes (#634): the table has no Alt keys.
        if primary && editing && modifiers.alt && key == Key::V {
            self.ui
                .invoke_command_invoked("edit.paste_attributes".into());
            return true;
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::{by_place, key_name};
    use egui::Key;

    #[test]
    fn shifted_digits_keep_their_place() {
        assert_eq!(
            by_place(Key::Exclamationmark, Some(Key::Num1), true),
            Key::Num1
        );
        assert_eq!(by_place(Key::A, Some(Key::Q), false), Key::A);
        assert_eq!(by_place(Key::M, None, false), Key::M);
        // Shift+= is + and Shift+- is _ by name; with Shift they go by place.
        assert_eq!(by_place(Key::Plus, Some(Key::Equals), true), Key::Equals);
        assert_eq!(by_place(Key::Minus, Some(Key::Minus), true), Key::Minus);
        assert_eq!(by_place(Key::Equals, Some(Key::Equals), false), Key::Equals);
        assert_eq!(key_name(Key::Num3), "3");
        assert_eq!(key_name(Key::Backtick), "`");
        assert!(
            crate::edit_shortcuts::resolve(&key_name(Key::Num3), false, true, false, true)
                .is_some()
        );
    }

    #[test]
    fn keys_are_named_as_the_shortcut_table_expects() {
        assert_eq!(key_name(Key::ArrowUp), "Up");
        assert_eq!(key_name(Key::Space), "Space");
        assert_eq!(key_name(Key::M), "m");
        assert!(
            crate::edit_shortcuts::resolve(&key_name(Key::Semicolon), false, false, false, true)
                .is_some()
        );
        assert!(
            crate::edit_shortcuts::resolve(&key_name(Key::Backslash), false, false, false, true)
                .is_some()
        );
        // Minus zooms out (#632) and Shift+Minus shrinks tracks (#631).
        assert_eq!(
            crate::edit_shortcuts::resolve(&key_name(Key::Minus), false, false, false, true),
            Some(crate::edit_shortcuts::Target::Command("view.zoom_out"))
        );
        for premiere in [false, true] {
            assert_eq!(
                crate::edit_shortcuts::resolve(&key_name(Key::Minus), false, true, false, premiere),
                Some(crate::edit_shortcuts::Target::Command(
                    "timeline.shrink_tracks"
                ))
            );
            assert_eq!(
                crate::edit_shortcuts::resolve(
                    &key_name(Key::Equals),
                    false,
                    true,
                    false,
                    premiere
                ),
                Some(crate::edit_shortcuts::Target::Command(
                    "timeline.expand_tracks"
                ))
            );
        }
    }
}
