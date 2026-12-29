//! Native editing presets. One table drives dispatch and the visible shortcut panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Target {
    Command(&'static str),
    Tool(&'static str),
    #[allow(dead_code)]
    Missing(&'static str),
}
#[derive(Clone, Copy)]
pub(crate) struct Binding {
    /// The key in use: empty when a custom change cleared it (#642).
    pub key: &'static str,
    pub primary: bool,
    pub shift: bool,
    pub name: &'static str,
    pub detail: &'static str,
    pub target: Target,
    /// The layout's own keys, which name the binding for custom changes.
    pub default: (&'static str, bool, bool),
    /// Whether the keys in use are a custom change.
    pub custom: bool,
    /// Where it works (#727).
    pub reach: Reach,
}

/// Where a binding works (#727).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Reach {
    /// Only in the workspaces with the timeline (Edit and Colour).
    Timeline,
    /// In every workspace, like Save and Undo.
    Everywhere,
}

impl Binding {
    /// The layout's own keys.
    pub(crate) fn default_keys(&self) -> crate::custom_shortcuts::Keys {
        crate::custom_shortcuts::Keys::new(self.default.0, self.default.1, self.default.2)
    }
}

/// A key name that lives as long as the program, for custom keys. Key
/// names are few, so each is kept once.
fn intern(key: &str) -> &'static str {
    static KEYS: std::sync::Mutex<std::collections::BTreeSet<&'static str>> =
        std::sync::Mutex::new(std::collections::BTreeSet::new());
    let mut keys = KEYS
        .lock()
        .unwrap_or_else(std::sync::PoisonError::into_inner);
    if let Some(known) = keys.get(key) {
        return known;
    }
    let leaked: &'static str = Box::leak(key.to_owned().into_boxed_str());
    keys.insert(leaked);
    leaked
}

/// The layout's bindings with the custom changes (#642) applied.
pub(crate) fn bindings(premiere: bool) -> Vec<Binding> {
    let changes = crate::custom_shortcuts::current();
    let mut rows = default_bindings(premiere);
    for row in &mut rows {
        let default = row.default_keys();
        if !changes.changed(premiere, &default) {
            continue;
        }
        row.custom = true;
        match changes.keys_of(premiere, &default) {
            Some(keys) => {
                row.key = intern(&keys.key);
                row.primary = keys.primary;
                row.shift = keys.shift;
            }
            None => row.key = "",
        }
    }
    rows
}
fn binding(
    key: &'static str,
    primary: bool,
    shift: bool,
    name: &'static str,
    target: Target,
    detail: &'static str,
) -> Binding {
    Binding {
        key,
        primary,
        shift,
        name,
        detail,
        target,
        default: (key, primary, shift),
        custom: false,
        reach: Reach::Timeline,
    }
}

/// `binding`, made to work in every workspace (#727).
const fn everywhere(mut binding: Binding) -> Binding {
    binding.reach = Reach::Everywhere;
    binding
}
/// The layout's own bindings, before custom changes.
#[allow(clippy::too_many_lines)]
pub(crate) fn default_bindings(premiere: bool) -> Vec<Binding> {
    use Target::{Command as C, Tool as T};
    let mut rows = vec![
        binding(
            "`",
            false,
            false,
            "Maximize panel",
            C("panel.maximize"),
            "Fill the workspace with the focused panel group; press again to restore",
        ),
        binding(
            "1",
            false,
            true,
            "Project panel",
            C("panel.focus_project"),
            "Bring the Project panel to the front",
        ),
        binding(
            "2",
            false,
            true,
            "Source panel",
            C("panel.focus_source"),
            "Bring the Source monitor to the front",
        ),
        binding(
            "3",
            false,
            true,
            "Timeline panel",
            C("panel.focus_timeline"),
            "Focus the Timeline",
        ),
        binding(
            "4",
            false,
            true,
            "Program panel",
            C("panel.focus_program"),
            "Focus the Program monitor",
        ),
        binding(
            "5",
            false,
            true,
            "Effect Controls panel",
            C("panel.focus_effect_controls"),
            "Bring Effect Controls to the front",
        ),
        binding(
            "6",
            false,
            true,
            "Audio Track Mixer panel",
            C("panel.focus_track_mixer"),
            "Bring the Audio Track Mixer to the front",
        ),
        binding(
            "7",
            false,
            true,
            "Effects panel",
            C("panel.focus_effects"),
            "Bring the Effects panel to the front",
        ),
        binding(
            "8",
            false,
            true,
            "Media Browser panel",
            C("panel.focus_media_browser"),
            "Bring the Media Browser to the front",
        ),
        binding(
            "9",
            false,
            true,
            "Audio Clip Mixer panel",
            C("panel.focus_clip_mixer"),
            "Bring the Audio Clip Mixer to the front",
        ),
        binding(
            "t",
            false,
            true,
            "Trim Edit",
            C("timeline.trim_mode"),
            "Open Trim mode at the edit nearest the playhead",
        ),
        binding(
            "e",
            false,
            false,
            "Extend Edit to Playhead",
            C("timeline.extend_edit"),
            "Move the selected clip's nearest edge, or the Trim mode edit, to the playhead",
        ),
        binding(
            "Left",
            true,
            false,
            "Trim backward",
            C("trim.backward"),
            "In Trim mode, trim the chosen side one frame earlier",
        ),
        binding(
            "Right",
            true,
            false,
            "Trim forward",
            C("trim.forward"),
            "In Trim mode, trim the chosen side one frame later",
        ),
        binding(
            "Left",
            true,
            true,
            "Trim backward many",
            C("trim.backward_many"),
            "In Trim mode, trim the chosen side five frames earlier",
        ),
        binding(
            "Right",
            true,
            true,
            "Trim forward many",
            C("trim.forward_many"),
            "In Trim mode, trim the chosen side five frames later",
        ),
        binding(
            "v",
            false,
            false,
            "Selection tool",
            T("V"),
            "Select and move timeline clips",
        ),
        binding(
            "c",
            false,
            false,
            "Razor tool",
            T("C"),
            "Split at the clicked frame",
        ),
        binding(
            "y",
            false,
            false,
            "Slip tool",
            T("Y"),
            "Change source timing beneath the edit",
        ),
        binding(
            "u",
            false,
            false,
            "Slide tool",
            T("U"),
            "Move a clip between its neighbors",
        ),
        binding(
            "s",
            false,
            false,
            "Snapping",
            C("timeline.toggle_snap"),
            "Toggle timeline snapping",
        ),
        binding(
            "u",
            false,
            true,
            "Make Subsequence",
            C("sequence.make_subsequence"),
            "A new sequence from the marked range or the selected clips",
        ),
        binding(
            "s",
            false,
            true,
            "Audio Scrubbing",
            C("playback.toggle_audio_scrub"),
            "Hear the sound while dragging the playhead or stepping frames",
        ),
        binding(
            "m",
            false,
            false,
            "Add marker",
            C("timeline.add_marker"),
            "Marks the selected clip (Timeline) or the source (Source monitor); otherwise a sequence marker",
        ),
        binding(
            "m",
            false,
            true,
            "Next marker",
            C("playback.next_marker"),
            "Jump to the sequence marker after the playhead",
        ),
        binding(
            "m",
            true,
            true,
            "Previous marker",
            C("playback.previous_marker"),
            "Jump to the sequence marker before the playhead",
        ),
        binding(
            "Space",
            false,
            false,
            "Play / Stop",
            C("playback.play_pause"),
            "Toggle timeline playback",
        ),
        binding(
            "Left",
            false,
            false,
            "Previous frame",
            C("playback.step_backward"),
            "Step the playhead backward",
        ),
        binding(
            "Right",
            false,
            false,
            "Next frame",
            C("playback.step_forward"),
            "Step the playhead forward",
        ),
        binding(
            "Up",
            false,
            false,
            "Previous edit",
            C("playback.previous_edit"),
            "Jump to the preceding edit on the targeted tracks",
        ),
        binding(
            "Down",
            false,
            false,
            "Next edit",
            C("playback.next_edit"),
            "Jump to the following edit on the targeted tracks",
        ),
        binding(
            "Up",
            false,
            true,
            "Previous edit on any track",
            C("playback.previous_edit_any"),
            "Jump to the preceding edit on any shown track",
        ),
        binding(
            "Down",
            false,
            true,
            "Next edit on any track",
            C("playback.next_edit_any"),
            "Jump to the following edit on any shown track",
        ),
        binding(
            "Home",
            false,
            false,
            "Sequence start",
            C("playback.start"),
            "Go to the beginning",
        ),
        binding(
            "End",
            false,
            false,
            "Sequence end",
            C("playback.end"),
            "Go to the end",
        ),
        binding(
            "k",
            true,
            false,
            "Add edit",
            C("timeline.add_edit"),
            "Cut at the playhead on targeted tracks or the selected clip",
        ),
        binding(
            "k",
            true,
            true,
            "Add edit to all unlocked tracks",
            C("timeline.split_all"),
            "One atomic cut across crossing clips",
        ),
        binding(
            "e",
            false,
            true,
            "Enable",
            C("clip.enable"),
            "Leave the selected clips out of the picture and the mix, or bring them back",
        ),
        binding(
            "g",
            true,
            false,
            "Group",
            C("clip.group"),
            "Group the selected clips so they select, move and delete together",
        ),
        binding(
            "g",
            true,
            true,
            "Ungroup",
            C("clip.ungroup"),
            "Ungroup the selected clips",
        ),
        binding(
            "l",
            true,
            false,
            "Link / Unlink",
            C("clip.toggle_link"),
            "Link the selected clips so they edit together, or unlink them",
        ),
        binding(
            "c",
            true,
            false,
            "Copy clips",
            C("timeline.copy"),
            "Copy the selected clip and linked partners",
        ),
        binding(
            "x",
            true,
            false,
            "Cut clips",
            C("timeline.cut"),
            "Copy, then delete leaving a gap",
        ),
        binding(
            "v",
            true,
            false,
            "Paste clips",
            C("timeline.paste"),
            "Overwrite at the playhead",
        ),
        binding(
            "v",
            true,
            true,
            "Paste insert",
            C("timeline.paste_insert"),
            "Insert at the playhead; shift unlocked tracks",
        ),
        everywhere(binding(
            "z",
            true,
            false,
            "Undo",
            C("edit.undo"),
            "Undo one saved edit",
        )),
        everywhere(binding(
            "z",
            true,
            true,
            "Redo",
            C("edit.redo"),
            "Redo one saved edit",
        )),
        everywhere(binding(
            "s",
            true,
            false,
            "Save",
            C("project.save"),
            "Save the active project",
        )),
        everywhere(binding(
            "s",
            true,
            true,
            "Save As",
            C("project.save_as"),
            "Continue editing a separate copy",
        )),
        everywhere(binding(
            "n",
            true,
            false,
            "New project",
            C("project.new"),
            "Start a new project",
        )),
        everywhere(binding(
            "o",
            true,
            false,
            "Open project",
            C("project.open"),
            "Open a Prism project",
        )),
        everywhere(binding(
            "i",
            true,
            false,
            "Import media",
            C("project.import_media"),
            "Choose source files",
        )),
        everywhere(binding(
            ",",
            true,
            false,
            "Preferences",
            C("edit.preferences"),
            "Open Edit › Preferences",
        )),
        binding(
            "=",
            false,
            true,
            "Expand tracks",
            C("timeline.expand_tracks"),
            "Make every track one step taller",
        ),
        binding(
            "-",
            false,
            true,
            "Shrink tracks",
            C("timeline.shrink_tracks"),
            "Make every track one step shorter",
        ),
    ];
    // 1 to 9 switch the multicam clip under the playhead to that angle.
    rows.extend(
        [
            ("1", "multicam.angle.1"),
            ("2", "multicam.angle.2"),
            ("3", "multicam.angle.3"),
            ("4", "multicam.angle.4"),
            ("5", "multicam.angle.5"),
            ("6", "multicam.angle.6"),
            ("7", "multicam.angle.7"),
            ("8", "multicam.angle.8"),
            ("9", "multicam.angle.9"),
        ]
        .map(|(key, command)| {
            binding(
                key,
                false,
                false,
                "Switch multicam angle",
                C(command),
                "Show this angle in the multicam clip under the playhead; during playback, cut to it",
            )
        }),
    );
    if premiere {
        rows.extend([
            binding(
                "n",
                false,
                false,
                "Rolling edit tool",
                T("R"),
                "Adjust the shared edit boundary",
            ),
            binding(
                "f",
                false,
                false,
                "Match frame",
                C("source.match_program_frame"),
                "Open the visible Program source at the playhead",
            ),
            binding(
                "i",
                false,
                false,
                "Mark In",
                C("source.mark_in"),
                "The sequence when Program or the Timeline has focus, else the source",
            ),
            binding(
                "o",
                false,
                false,
                "Mark Out",
                C("source.mark_out"),
                "The sequence when Program or the Timeline has focus, else the source",
            ),
            binding(
                ";",
                false,
                false,
                "Lift",
                C("sequence.lift"),
                "Remove the marked sequence range, leaving a gap",
            ),
            binding(
                "'",
                false,
                false,
                "Extract",
                C("sequence.extract"),
                "Remove the marked sequence range and close the gap",
            ),
            binding(
                "k",
                false,
                false,
                "Stop",
                C("playback.stop"),
                "Stop transport at the current position",
            ),
            binding(
                "Delete",
                false,
                false,
                "Clear selected clip",
                C("timeline.delete"),
                "Leave the gap",
            ),
            binding(
                "Backspace",
                false,
                false,
                "Clear selected clip",
                C("timeline.delete"),
                "Leave the gap",
            ),
            binding(
                "Delete",
                false,
                true,
                "Ripple delete",
                C("timeline.ripple_delete"),
                "Close time on the edited track or aligned pair",
            ),
            binding(
                "Backspace",
                false,
                true,
                "Ripple delete (alias)",
                C("timeline.ripple_delete"),
                "Laptop keyboard alias",
            ),
            binding(
                "=",
                false,
                false,
                "Zoom in",
                C("view.zoom_in"),
                "Increase timeline magnification",
            ),
            binding(
                "-",
                false,
                false,
                "Zoom out",
                C("view.zoom_out"),
                "Decrease timeline magnification",
            ),
            binding(
                "\\",
                false,
                false,
                "Fit sequence",
                C("timeline.fit"),
                "Show the complete timeline",
            ),
            binding(
                "r",
                false,
                false,
                "Rate Stretch tool",
                T("X"),
                "Drag a clip edge to change its speed so the same footage fills the new length",
            ),
            binding(
                "t",
                false,
                false,
                "Type tool",
                C("timeline.add_title"),
                "Add a default title at the playhead",
            ),
            binding(
                "b",
                false,
                false,
                "Ripple Edit tool",
                T("B"),
                "Drag an edit to trim and shift everything after it",
            ),
            binding(
                "a",
                false,
                false,
                "Track Select Forward tool",
                T("A"),
                "Click a clip to select it and everything after it on every track",
            ),
            binding(
                "h",
                false,
                false,
                "Hand tool",
                T("H"),
                "Drag the timeline to pan it",
            ),
            binding(
                "p",
                false,
                false,
                "Pen tool",
                T("P"),
                "Draw a Bezier path mask on the selected clip in Program",
            ),
            binding(
                "z",
                false,
                false,
                "Zoom tool",
                T("Z"),
                "Click a timeline clip or empty lane to zoom in at that point",
            ),
            binding(
                "j",
                false,
                false,
                "Play backward",
                C("playback.reverse"),
                "With the sound reversed; press again for 2×, 4× or 8×",
            ),
            binding(
                "l",
                false,
                false,
                "Play forward",
                C("playback.forward"),
                "Press again for 2×, 4× or 8×; faster sound plays higher",
            ),
            binding(
                ",",
                false,
                false,
                "Insert edit",
                C("source.insert"),
                "Insert marked source on the targeted (else first) video/audio tracks; shift unlocked tracks",
            ),
            binding(
                ".",
                false,
                false,
                "Overwrite edit",
                C("source.overwrite"),
                "Replace at playhead on the targeted (else first) video/audio tracks; later clips stay put",
            ),
        ]);
    } else {
        rows.extend([
            binding(
                "r",
                false,
                false,
                "Rolling edit tool",
                T("R"),
                "Legacy Prism mapping",
            ),
            binding(
                "t",
                false,
                false,
                "Trim tool",
                T("T"),
                "Legacy Prism mapping",
            ),
            binding(
                "f",
                false,
                false,
                "Fit sequence",
                C("timeline.fit"),
                "Legacy Prism mapping",
            ),
            binding(
                "f",
                false,
                true,
                "Match selected clip",
                C("source.match_frame"),
                "Legacy Prism mapping",
            ),
            binding(
                ",",
                false,
                false,
                "Append source",
                C("source.append"),
                "Append is not an insert edit",
            ),
            binding(
                "Delete",
                false,
                false,
                "Delete clip",
                C("timeline.delete"),
                "Leave the gap",
            ),
            binding(
                "Backspace",
                false,
                false,
                "Ripple delete",
                C("timeline.ripple_delete"),
                "Legacy Prism mapping",
            ),
        ]);
    }
    rows
}
#[allow(clippy::fn_params_excessive_bools)]
pub(crate) fn resolve(
    key: &str,
    primary: bool,
    shift: bool,
    alt: bool,
    premiere: bool,
) -> Option<Target> {
    resolve_where(key, (primary, shift, alt), premiere, true)
}

/// What `key` with `(primary, shift, alt)` does: in a workspace with the
/// timeline (`editing`) any binding, elsewhere only the application ones
/// (#727).
pub(crate) fn resolve_where(
    key: &str,
    (primary, shift, alt): (bool, bool, bool),
    premiere: bool,
    editing: bool,
) -> Option<Target> {
    if alt {
        return None;
    }
    bindings(premiere)
        .into_iter()
        .find(|row| {
            !row.key.is_empty()
                && (editing || row.reach == Reach::Everywhere)
                && row.key.eq_ignore_ascii_case(key)
                && row.primary == primary
                && row.shift == shift
        })
        .map(|row| row.target)
}

/// The keys of `command` as menus show them, such as `Ctrl/⌘ Shift S`:
/// `None` when the table has no binding for it, empty when its keys were
/// cleared (#727).
pub(crate) fn menu_keys(premiere: bool, command: &str) -> Option<String> {
    let row = bindings(premiere)
        .into_iter()
        .find(|row| matches!(row.target, Target::Command(id) if id == command))?;
    if row.key.is_empty() {
        return Some(String::new());
    }
    let mut parts = Vec::new();
    if row.primary {
        parts.push("Ctrl/⌘".to_owned());
    }
    if row.shift {
        parts.push("Shift".to_owned());
    }
    let mut key = row.key.to_owned();
    if key.chars().count() == 1 {
        key = key.to_uppercase();
    }
    parts.push(key);
    Some(parts.join(" "))
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn application_keys_work_everywhere_and_menus_show_the_table() {
        for premiere in [false, true] {
            // Save, Undo, New and Preferences work in any workspace...
            for (key, shift, command) in [
                ("s", false, "project.save"),
                ("z", true, "edit.redo"),
                ("n", false, "project.new"),
                (",", false, "edit.preferences"),
            ] {
                assert_eq!(
                    resolve_where(key, (true, shift, false), premiere, false),
                    Some(Target::Command(command))
                );
            }
            // ...while editing keys need the timeline.
            assert_eq!(
                resolve_where("k", (true, false, false), premiere, false),
                None
            );
            assert_eq!(
                resolve_where("k", (true, false, false), premiere, true),
                Some(Target::Command("timeline.add_edit"))
            );
            assert_eq!(
                menu_keys(premiere, "project.save_as").as_deref(),
                Some("Ctrl/⌘ Shift S")
            );
            assert_eq!(
                menu_keys(premiere, "edit.preferences").as_deref(),
                Some("Ctrl/⌘ ,")
            );
            assert_eq!(menu_keys(premiere, "no.such.command"), None);
        }
        // Each layout's keys name one binding each.
        for premiere in [false, true] {
            let rows = default_bindings(premiere);
            for (index, row) in rows.iter().enumerate() {
                assert!(
                    !rows[index + 1..]
                        .iter()
                        .any(|other| other.default_keys() == row.default_keys()),
                    "{} shares its keys",
                    row.name
                );
            }
        }
    }
    #[test]
    fn shift_arrows_go_to_edits_on_any_track() {
        for premiere in [false, true] {
            assert_eq!(
                resolve("Down", false, false, false, premiere),
                Some(Target::Command("playback.next_edit"))
            );
            assert_eq!(
                resolve("Down", false, true, false, premiere),
                Some(Target::Command("playback.next_edit_any"))
            );
            assert_eq!(
                resolve("Up", false, true, false, premiere),
                Some(Target::Command("playback.previous_edit_any"))
            );
        }
    }
    #[test]
    fn familiar_keys_never_invoke_a_different_editing_operation() {
        assert_eq!(
            resolve("n", false, false, false, true),
            Some(Target::Tool("R"))
        );
        assert_eq!(
            resolve("r", false, false, false, true),
            Some(Target::Tool("X"))
        );
        assert_eq!(
            resolve("t", false, false, false, true),
            Some(Target::Command("timeline.add_title"))
        );
        assert!(matches!(
            resolve(",", false, false, false, true),
            Some(Target::Command("source.insert"))
        ));
        assert_eq!(
            resolve("F", false, false, false, true),
            Some(Target::Command("source.match_program_frame"))
        );
        assert_eq!(
            resolve("Delete", false, true, false, true),
            Some(Target::Command("timeline.ripple_delete"))
        );
        assert_eq!(
            resolve("Backspace", false, false, false, true),
            Some(Target::Command("timeline.delete"))
        );
        assert_eq!(
            resolve("k", true, true, false, true),
            Some(Target::Command("timeline.split_all"))
        );
        assert_eq!(
            resolve("r", false, false, false, false),
            Some(Target::Tool("R"))
        );
        assert_eq!(
            resolve(",", false, false, false, false),
            Some(Target::Command("source.append"))
        );
        for premiere in [true, false] {
            assert_eq!(
                resolve("c", true, false, false, premiere),
                Some(Target::Command("timeline.copy"))
            );
            assert_eq!(
                resolve("x", true, false, false, premiere),
                Some(Target::Command("timeline.cut"))
            );
            assert_eq!(
                resolve("v", true, false, false, premiere),
                Some(Target::Command("timeline.paste"))
            );
            assert_eq!(
                resolve("v", true, true, false, premiere),
                Some(Target::Command("timeline.paste_insert"))
            );
        }
        for premiere in [true, false] {
            assert_eq!(
                resolve("M", false, true, false, premiere),
                Some(Target::Command("playback.next_marker"))
            );
            assert_eq!(
                resolve("m", true, true, false, premiere),
                Some(Target::Command("playback.previous_marker"))
            );
        }
        assert!(resolve("n", false, false, true, true).is_none());
    }
}
