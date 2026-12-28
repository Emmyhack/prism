//! Interpret Footage (#652, #656, #668): the Project panel's dialog for
//! how a source's fields, pixels and frame rate are read. The choices are
//! `Command::SetMediaFieldOrder`, `Command::SetMediaPixelAspect` and
//! `Command::SetMediaFrameRate`, so they are saved with the project, and
//! one OK is one undo step.

use super::{NativeExportRuntime, PrismStudio};
use prism_project::{MediaFieldOrder, MediaFrameRate, MediaPixelAspect};
use prism_timeline::RationalTime;

/// The NTSC rates, typed as their usual decimals.
const NTSC: [(&str, i64); 5] = [
    ("23.976", 24_000),
    ("29.97", 30_000),
    ("47.952", 48_000),
    ("59.94", 60_000),
    ("119.88", 120_000),
];

/// A typed frame rate, such as `24` or `23.976` (read as 24000/1001),
/// with up to three decimals; `None` for anything else.
pub(crate) fn parse_rate(text: &str) -> Option<RationalTime> {
    let text = text.trim().trim_end_matches("fps").trim();
    if let Some((_, value)) = NTSC.iter().find(|(name, _)| *name == text) {
        return RationalTime::new(*value, 1001).ok();
    }
    let (whole, fraction) = text.split_once('.').unwrap_or((text, ""));
    if whole.is_empty()
        || fraction.len() > 3
        || !whole
            .bytes()
            .chain(fraction.bytes())
            .all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    let digits = format!("{whole}{fraction:0<3}");
    RationalTime::new(digits.parse().ok()?, 1000).ok()
}

/// A frame rate as typed: `23.976`, `24`, `29.97`.
pub(crate) fn rate_text(rate: RationalTime) -> String {
    if let Some((name, _)) = NTSC
        .iter()
        .find(|(_, value)| RationalTime::new(*value, 1001).ok() == Some(rate))
    {
        return (*name).to_owned();
    }
    let text = format!("{:.3}", rate.as_seconds_f64());
    text.trim_end_matches('0').trim_end_matches('.').to_owned()
}

/// The frame rate the file at `path` states: its first picture's.
pub(crate) fn file_frame_rate(path: &std::path::Path) -> Option<RationalTime> {
    prism_media::FfprobeInspector::new(super::media_tool("ffprobe"))
        .inspect(path)
        .ok()?
        .streams
        .iter()
        .find_map(|stream| match &stream.kind {
            prism_media::StreamKind::Video(video) => {
                video.nominal_frame_rate.or(video.average_frame_rate)
            }
            _ => None,
        })
}

/// The pixel aspects offered, in order after As in File: each with its
/// interface label.
pub(crate) const ASPECTS: [(u32, u32, &str); 7] = [
    (1, 1, crate::i18n::en("Square Pixels (1.0)")),
    (10, 11, crate::i18n::en("DV NTSC (0.9091)")),
    (40, 33, crate::i18n::en("DV NTSC Widescreen (1.2121)")),
    (59, 54, crate::i18n::en("DV PAL (1.0940)")),
    (118, 81, crate::i18n::en("DV PAL Widescreen (1.4587)")),
    (4, 3, crate::i18n::en("HD Anamorphic 1080 (1.3333)")),
    (2, 1, crate::i18n::en("Anamorphic 2:1 (2.0)")),
];

/// Pixel aspect choice `index`: 0 is As in File (`None`), then
/// [`ASPECTS`]; an error past the end.
pub(crate) fn aspect_choice(index: usize) -> Result<Option<MediaPixelAspect>, String> {
    if index == 0 {
        return Ok(None);
    }
    ASPECTS
        .get(index - 1)
        .and_then(|(num, den, _)| MediaPixelAspect::new(*num, *den))
        .map(Some)
        .ok_or_else(|| "Unknown pixel aspect".to_owned())
}

/// Where `aspect` sits among the choices; `None` for one set by script
/// that the dialog does not offer.
pub(crate) fn aspect_index(aspect: Option<MediaPixelAspect>) -> Option<usize> {
    (0..=ASPECTS.len()).find(|index| aspect_choice(*index) == Ok(aspect))
}

/// How a pixel aspect reads in feedback and the Metadata panel.
pub(crate) fn aspect_label(aspect: Option<MediaPixelAspect>) -> String {
    match aspect {
        None => crate::i18n::tr("As in File").into_owned(),
        Some(aspect) => aspect_index(Some(aspect))
            .and_then(|index| ASPECTS.get(index.checked_sub(1)?))
            .map_or_else(
                || pixel_aspect_value(aspect.num(), aspect.den()),
                |(_, _, label)| crate::i18n::tr(label).into_owned(),
            ),
    }
}

/// A pixel aspect as a number, such as `1.3333`.
pub(crate) fn pixel_aspect_value(num: u32, den: u32) -> String {
    format!("{:.4}", f64::from(num) / f64::from(den))
}

/// The pixel aspect the file itself declares, for "As in File (…)".
pub(crate) fn file_aspect_label(path: &std::path::Path) -> String {
    prism_media::inspected_pixel_aspect(path).map_or_else(
        || crate::i18n::tr("not stated").into_owned(),
        |aspect| pixel_aspect_value(aspect.num(), aspect.den()),
    )
}

/// The dialog's choices, in order: As in File, then the three orders.
pub(crate) const CHOICES: [Option<MediaFieldOrder>; 4] = [
    None,
    Some(MediaFieldOrder::Progressive),
    Some(MediaFieldOrder::UpperFirst),
    Some(MediaFieldOrder::LowerFirst),
];

/// How an order reads in the interface.
pub(crate) const fn label(order: Option<MediaFieldOrder>) -> &'static str {
    match order {
        None => crate::i18n::en("As in File"),
        Some(MediaFieldOrder::Progressive) => crate::i18n::en("Progressive"),
        Some(MediaFieldOrder::UpperFirst) => crate::i18n::en("Upper Field First"),
        Some(MediaFieldOrder::LowerFirst) => crate::i18n::en("Lower Field First"),
    }
}

/// The field order the file itself declares, as an interface label.
pub(crate) fn file_label(path: &std::path::Path) -> &'static str {
    match prism_media::inspected_field_order(path) {
        Some(prism_media::FieldOrder::Progressive) => label(Some(MediaFieldOrder::Progressive)),
        Some(prism_media::FieldOrder::UpperFirst) => label(Some(MediaFieldOrder::UpperFirst)),
        Some(prism_media::FieldOrder::LowerFirst) => label(Some(MediaFieldOrder::LowerFirst)),
        None => crate::i18n::en("not stated"),
    }
}

/// The frame rate `part` of an interpret command chooses: absent or `-`
/// keeps `current`, `file` is the file's own, and anything else a rate to
/// assume, against the file's own rate (as recorded, or read from `path`).
fn chosen_rate(
    part: Option<&str>,
    current: Option<MediaFrameRate>,
    path: Option<&std::path::Path>,
) -> Result<Option<MediaFrameRate>, String> {
    let text = match part {
        None | Some("-") => return Ok(current),
        Some("file") => return Ok(None),
        Some(text) => text,
    };
    let invalid = || "Type a frame rate from 1 to 240, such as 23.976".to_owned();
    let assumed = parse_rate(text).ok_or_else(invalid)?;
    let native = current
        .map(MediaFrameRate::native)
        .or_else(|| path.and_then(file_frame_rate))
        .ok_or("Prism could not read this source's frame rate")?;
    MediaFrameRate::new(assumed, native)
        .map(Some)
        .ok_or_else(invalid)
}

impl NativeExportRuntime {
    /// `media.interpret` opens the dialog for the selected source;
    /// `media.interpret.F` sets field order choice F of [`CHOICES`];
    /// `media.interpret.F.A` also pixel aspect choice A (see
    /// [`aspect_choice`]; a negative A keeps the current one); and
    /// `media.interpret.F.A.R` also the frame rate: `file` for the file's
    /// own, or a rate such as `23.976` to assume (#668). Any of them
    /// closes the dialog, and the changes are one undo step.
    pub(super) fn interpret_command(&self, ui: &PrismStudio, command: &str) -> Result<(), String> {
        let media_id = self.selected_media_id(ui)?;
        let (current, current_aspect, current_rate, path) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            (
                project.media_field_order(media_id),
                project.media_pixel_aspect(media_id),
                project.media_frame_rate(media_id),
                project
                    .media
                    .get(&media_id)
                    .map(|asset| std::path::PathBuf::from(&asset.source_path)),
            )
        };
        let Some(choice) = command.strip_prefix("media.interpret.") else {
            let index = CHOICES
                .iter()
                .position(|choice| *choice == current)
                .unwrap_or(0);
            ui.set_interpret_choice(i32::try_from(index).unwrap_or(0));
            ui.set_interpret_aspect_choice(
                aspect_index(current_aspect)
                    .and_then(|index| i32::try_from(index).ok())
                    .unwrap_or(-1),
            );
            ui.set_interpret_assume_rate(current_rate.is_some());
            ui.set_interpret_rate(
                current_rate.map_or_else(String::new, |rate| rate_text(rate.assumed())),
            );
            let native = current_rate
                .map(MediaFrameRate::native)
                .or_else(|| path.as_deref().and_then(file_frame_rate));
            ui.set_interpret_file_rate(native.map_or_else(String::new, rate_text));
            ui.set_interpret_open(true);
            return Ok(());
        };
        let mut parts = choice.splitn(3, '.');
        let field = parts.next().unwrap_or_default();
        let aspect = parts.next().unwrap_or("-1");
        let frame_rate = chosen_rate(parts.next(), current_rate, path.as_deref())?;
        let order = field
            .parse::<usize>()
            .ok()
            .and_then(|index| CHOICES.get(index).copied())
            .ok_or("Unknown field order")?;
        let pixel_aspect = match aspect.parse::<i64>() {
            Ok(index) if index < 0 => current_aspect,
            Ok(index) => usize::try_from(index)
                .map_err(|_| "Unknown pixel aspect".to_owned())
                .and_then(aspect_choice)?,
            Err(_) => return Err("Unknown pixel aspect".to_owned()),
        };
        ui.set_interpret_open(false);
        let mut commands = Vec::new();
        let mut said = Vec::new();
        if order != current {
            commands.push(prism_commands::Command::SetMediaFieldOrder {
                media_id,
                field_order: order,
            });
            said.push(crate::i18n::tr_with(
                "Fields read as: {}",
                &crate::i18n::tr(label(order)),
            ));
        }
        if pixel_aspect != current_aspect {
            commands.push(prism_commands::Command::SetMediaPixelAspect {
                media_id,
                pixel_aspect,
            });
            said.push(format!("Pixel aspect: {}", aspect_label(pixel_aspect)));
        }
        if frame_rate != current_rate {
            commands.push(prism_commands::Command::SetMediaFrameRate {
                media_id,
                frame_rate,
            });
            said.push(frame_rate.map_or_else(
                || "Frame rate: from the file".to_owned(),
                |rate| format!("Frame rate: {} fps", rate_text(rate.assumed())),
            ));
        }
        if commands.is_empty() {
            return Ok(());
        }
        self.commit_commands(ui, commands, "Interpret footage")?;
        ui.set_feedback(said.join(" · ").into());
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use crate::native_ui::active_sequence::set_active;
    use crate::native_ui::egui_ui::test_window::TestWindow;
    use crate::native_ui::project_edit::insert_media_into_project;
    use crate::native_ui::{
        NativeExportRuntime, PrismStudio, apply_project_summary, bind_editor_callbacks,
    };
    use prism_project::{MediaFieldOrder, MediaPixelAspect, Project};
    use prism_timeline::RationalTime;
    use std::rc::Rc;

    type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

    fn aspect(runtime: &NativeExportRuntime) -> Option<MediaPixelAspect> {
        runtime
            .project
            .borrow()
            .as_ref()
            .and_then(|project| project.media_pixel_aspect(*project.media.keys().next()?))
    }

    fn order(runtime: &NativeExportRuntime) -> Option<MediaFieldOrder> {
        runtime
            .project
            .borrow()
            .as_ref()
            .and_then(|project| project.media_field_order(*project.media.keys().next()?))
    }

    #[test]
    fn interpret_footage_sets_the_field_order_preview_and_export_read() -> TestResult {
        set_active(None);
        let folder =
            std::env::temp_dir().join(format!("prism-interpret-ui-{}", std::process::id()));
        std::fs::create_dir_all(&folder)?;
        let media = folder.join("tape.mov");
        let mut project = Project::new("Interpret");
        insert_media_into_project(&mut project, &media, RationalTime::from_integer(2), true)?;
        let path = folder.join("interpret.prism");
        prism_persistence::save_atomic(&project, &path)?;
        let ui = PrismStudio::new()?;
        apply_project_summary(&ui, &project, &path);
        let runtime = Rc::new(NativeExportRuntime::new(Some(project), Some(path)));
        bind_editor_callbacks(&ui, &runtime);
        let window = TestWindow::new(&ui, &runtime)?;
        ui.set_active_workspace("EDIT".into());
        runtime.refresh_cards(&ui, true);
        window.draw("EDIT")?;

        // Right-click the source › Interpret Footage….
        // The Project panel's row, not the timeline clip of the same name.
        let card = window
            .probe()
            .media_rows
            .first()
            .map(egui::Rect::center)
            .ok_or("the source is not listed")?;
        window.right_click(card)?;
        window.click(
            window
                .named("Interpret Footage…")
                .ok_or("no Interpret Footage…")?,
        )?;
        assert!(ui.get_interpret_open());
        window.draw("INTERPRET")?;
        assert!(
            window.named("As in File (not stated)").is_some(),
            "the file's own order is named"
        );
        window.click(
            window
                .named("Lower Field First")
                .ok_or("no Lower Field First")?,
        )?;
        // And its pixels as HDV's (#656), in the same OK.
        window.click(
            window
                .named("HD Anamorphic 1080 (1.3333)")
                .ok_or("no HD Anamorphic 1080")?,
        )?;
        window.draw("INTERPRET_CHOSEN")?;
        window.click(window.named("OK").ok_or("no OK")?)?;
        assert!(!ui.get_interpret_open());
        assert_eq!(
            order(&runtime),
            Some(MediaFieldOrder::LowerFirst),
            "{}",
            ui.get_feedback()
        );
        // Preview reads the same order.
        assert_eq!(
            prism_media::known_field_order(&media),
            Some(prism_media::FieldOrder::LowerFirst)
        );
        // The Metadata panel says the order was set by hand.
        let mut rows = Vec::new();
        crate::native_ui::metadata::field_order_row(&mut rows, &media, None);
        assert_eq!(
            rows.first().map(|row| row.value.to_string()),
            Some("Lower field first · set in Interpret Footage".to_owned())
        );
        assert_eq!(aspect(&runtime), MediaPixelAspect::new(4, 3));
        assert_eq!(
            prism_media::known_pixel_aspect(&media),
            prism_media::PixelAspect::new(4, 3)
        );
        assert!(
            prism_media::input_filter(&media).contains("scale=trunc(iw*4/3/2)*2:ih"),
            "preview squares the pixels"
        );
        let mut rows = Vec::new();
        crate::native_ui::metadata::pixel_aspect_row(&mut rows, &media, None);
        assert_eq!(
            rows.first().map(|row| row.value.to_string()),
            Some("1.3333 · set in Interpret Footage".to_owned())
        );

        // One undo returns both to the file's own, in preview too.
        ui.invoke_command_invoked("edit.undo".into());
        assert_eq!(order(&runtime), None);
        assert_eq!(prism_media::known_field_order(&media), None);
        assert_eq!(aspect(&runtime), None);
        assert_eq!(prism_media::known_pixel_aspect(&media), None);

        // Opening again shows the current choice; Cancel changes nothing.
        ui.invoke_command_invoked("media.interpret".into());
        assert_eq!(ui.get_interpret_choice(), 0);
        window.draw("INTERPRET_AGAIN")?;
        window.click(window.named("Progressive").ok_or("no Progressive")?)?;
        window.click(window.named("Cancel").ok_or("no Cancel")?)?;
        assert_eq!(order(&runtime), None);
        assume_a_rate_the_file_does_not_state(&ui, &window)?;
        let _ = std::fs::remove_dir_all(&folder);
        Ok(())
    }

    /// Frame rate (#668): this source is not a real file, so its rate
    /// cannot be read, and assuming one says so and keeps the dialog.
    fn assume_a_rate_the_file_does_not_state(ui: &PrismStudio, window: &TestWindow) -> TestResult {
        ui.invoke_command_invoked("media.interpret".into());
        window.frame(Vec::new())?;
        assert!(
            window
                .named("Use Frame Rate from File (not stated)")
                .is_some(),
            "the file's own rate is named"
        );
        let assume = window
            .named("Assume this frame rate:")
            .ok_or("no Assume this frame rate:")?;
        window.click(assume)?;
        window.click(assume + egui::vec2(131.0, 0.0))?;
        window.frame(vec![egui::Event::Text("24".into())])?;
        assert_eq!(ui.get_interpret_rate(), "24");
        window.click(window.named("OK").ok_or("no OK")?)?;
        assert_eq!(
            ui.get_feedback().as_str(),
            "Prism could not read this source's frame rate"
        );
        assert!(ui.get_interpret_open());
        window.click(window.named("Cancel").ok_or("no Cancel")?)?;
        Ok(())
    }

    #[test]
    fn typed_frame_rates_read_as_exact_rates() -> TestResult {
        use super::{parse_rate, rate_text};
        assert_eq!(parse_rate("24"), Some(RationalTime::from_integer(24)));
        assert_eq!(parse_rate("23.976"), Some(RationalTime::new(24_000, 1001)?));
        assert_eq!(
            parse_rate(" 59.94 fps"),
            Some(RationalTime::new(60_000, 1001)?)
        );
        assert_eq!(parse_rate("12.5"), Some(RationalTime::new(25, 2)?));
        for bad in ["", "fast", "-24", "24.1234", "2e3", "."] {
            assert_eq!(parse_rate(bad), None, "{bad}");
        }
        assert_eq!(rate_text(RationalTime::new(30_000, 1001)?), "29.97");
        assert_eq!(rate_text(RationalTime::new(25, 2)?), "12.5");
        assert_eq!(rate_text(RationalTime::from_integer(60)), "60");
        Ok(())
    }
}
