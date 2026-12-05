//! Program transport button catalog and layout validation.

/// One transport button: width, label, icon, hint, command; `None` is a
/// 10-point gap.
pub(super) type Button = (f32, &'static str, &'static str, &'static str, &'static str);

/// The Program transport: marks, navigation and play, then range edits,
/// Export Frame and Safe Margins.
fn default_slots(playing: bool) -> [Option<Button>; 14] {
    [
        Some((
            28.0,
            "Add Marker",
            "marker",
            "Add Marker · M",
            "timeline.add_marker",
        )),
        Some((
            28.0,
            "Mark In",
            "mark-in",
            "Mark sequence In · I with Program or the Timeline focused",
            "sequence.mark_in",
        )),
        Some((
            28.0,
            "Mark Out",
            "mark-out",
            "Mark sequence Out · O with Program or the Timeline focused",
            "sequence.mark_out",
        )),
        None,
        Some((
            28.0,
            "Go to Previous Edit",
            "previous-edit",
            "Go to Previous Edit · Up Arrow",
            "playback.previous_edit",
        )),
        Some((
            28.0,
            "Step Back 1 Frame",
            "previous-frame",
            "Step Back 1 Frame · Left Arrow",
            "playback.step_backward",
        )),
        Some((
            32.0,
            if playing { "Stop" } else { "Play" },
            if playing { "stop" } else { "play" },
            "Play/Stop · Space",
            "playback.play_pause",
        )),
        Some((
            28.0,
            "Step Forward 1 Frame",
            "next-frame",
            "Step Forward 1 Frame · Right Arrow",
            "playback.step_forward",
        )),
        Some((
            28.0,
            "Go to Next Edit",
            "next-edit",
            "Go to Next Edit · Down Arrow",
            "playback.next_edit",
        )),
        None,
        Some((
            28.0,
            "Lift",
            "lift",
            "Lift: remove the marked range, leaving a gap · ;",
            "sequence.lift",
        )),
        Some((
            28.0,
            "Extract",
            "extract",
            "Extract: remove the marked range and close the gap · '",
            "sequence.extract",
        )),
        Some((
            28.0,
            "Export Frame",
            "camera",
            "Export Frame: save the frame at the playhead as a PNG",
            "program.export_frame",
        )),
        Some((
            28.0,
            "Safe Margins",
            "safe-guides",
            "Safe Margins",
            "view.safe_margins",
        )),
    ]
}

pub(super) fn catalog() -> impl Iterator<Item = Button> {
    default_slots(false).into_iter().flatten()
}

pub(super) fn slots(playing: bool, layout: Option<&[String]>) -> Vec<Option<Button>> {
    let defaults = default_slots(playing);
    let Some(layout) = layout else {
        return defaults.to_vec();
    };
    layout
        .iter()
        .filter_map(|id| {
            defaults
                .iter()
                .flatten()
                .find(|button| button.4 == id)
                .copied()
                .map(Some)
        })
        .collect()
}

pub(crate) fn valid_layout(layout: &[String]) -> bool {
    layout
        .iter()
        .enumerate()
        .all(|(index, id)| catalog().any(|button| button.4 == id) && !layout[..index].contains(id))
}
