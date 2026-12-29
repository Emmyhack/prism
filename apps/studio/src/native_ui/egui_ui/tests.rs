//! The egui front end drawn offscreen and driven with real pointer events:
//! the header and Home (`docs/decisions/ADR-015-egui.md`, stage 3).

use super::offscreen::{Offscreen, snapshot};
use super::{Studio, icons::Icons, theme};
use crate::native_ui::project_edit::bind_editor_callbacks;
use crate::native_ui::toolkit::{self, Model, SharedString};
use crate::native_ui::{NativeExportRuntime, PrismStudio};
use std::cell::RefCell;
use std::rc::Rc;

pub(super) type TestResult<T = ()> = Result<T, Box<dyn std::error::Error>>;

/// Test coordinates are measured from below the menu bar.
pub(super) const MENU: f32 = super::MENU_BAR;

pub(super) fn studio() -> TestResult<Studio> {
    let ui = PrismStudio::new()?;
    let runtime = Rc::new(NativeExportRuntime::new(None, None));
    bind_editor_callbacks(&ui, &runtime);
    Ok(Studio {
        ui,
        runtime,
        icons: Icons::default(),
        textures: super::textures::Textures::default(),
        scopes: super::scope_view::ScopeCache::default(),
        probe: RefCell::default(),
        pen: RefCell::default(),
        stock: RefCell::default(),
        libraries: RefCell::default(),
        markers: RefCell::default(),
    })
}

/// Draws `frames` frames with no input, so layout settles.
pub(super) fn settle(
    screen: &mut Offscreen,
    studio: &Studio,
    frames: usize,
) -> TestResult<egui::ColorImage> {
    let mut image = screen.frame(Vec::new(), |ui| studio.draw(ui))?;
    for _ in 1..frames {
        image = screen.frame(Vec::new(), |ui| studio.draw(ui))?;
    }
    Ok(image)
}

/// A real left click at (`x`, `y`) points: move, press, release.
pub(super) fn click(screen: &mut Offscreen, studio: &Studio, x: f32, y: f32) -> TestResult {
    let pos = egui::pos2(x, y + MENU);
    let button = |pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    for events in [
        vec![egui::Event::PointerMoved(pos)],
        vec![button(true)],
        vec![button(false)],
        Vec::new(),
    ] {
        screen.frame(events, |ui| studio.draw(ui))?;
    }
    Ok(())
}

/// The pixel at (`x`, `y`) points.
pub(super) fn pixel(image: &egui::ColorImage, x: f32, y: f32) -> egui::Color32 {
    #[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
    let (x, y) = ((x * 2.0) as usize, ((y + MENU) * 2.0) as usize);
    image.pixels[y * image.size[0] + x]
}

pub(super) fn recorded_commands(ui: &PrismStudio) -> Rc<RefCell<Vec<String>>> {
    let commands = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&commands);
    ui.on_command_invoked(move |command: SharedString| sink.borrow_mut().push(command.to_string()));
    commands
}

#[test]
fn keys_reach_commands_unless_a_field_is_typing() -> TestResult {
    let studio = studio()?;
    let commands = recorded_commands(&studio.ui);
    assert!(studio.key_pressed(egui::Key::S, egui::Modifiers::COMMAND, false));
    assert!(!studio.key_pressed(egui::Key::S, egui::Modifiers::COMMAND, true));
    assert!(studio.key_pressed(
        egui::Key::Z,
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        false
    ));
    assert_eq!(commands.borrow().as_slice(), ["project.save", "edit.redo"]);
    assert!(studio.key_pressed(
        egui::Key::P,
        egui::Modifiers::COMMAND | egui::Modifiers::SHIFT,
        false
    ));
    assert!(studio.ui.get_palette_open());
    assert!(studio.key_pressed(egui::Key::Escape, egui::Modifiers::NONE, false));
    assert!(!studio.ui.get_palette_open());
    Ok(())
}

#[test]
fn import_shows_thumbnails_and_selects_and_sorts_on_click() -> TestResult {
    let studio = studio()?;
    let selected = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&selected);
    studio
        .ui
        .on_media_selected(move |index| sink.borrow_mut().push(index));
    let filters = Rc::new(RefCell::new(0));
    let count = Rc::clone(&filters);
    studio
        .ui
        .on_filter_changed(move || *count.borrow_mut() += 1);
    // A solid violet 16 × 9 thumbnail.
    let thumbnail = toolkit::rgba_image(&[0x92, 0x85, 0xf5, 0xff].repeat(16 * 9), 16, 9);
    studio.ui.set_media_count(2);
    studio.ui.set_media_cards(toolkit::list(vec![
        crate::native_ui::MediaCard {
            index: 0,
            name: "interview.mp4".into(),
            frame: thumbnail,
            has_frame: true,
            file_size: "12 MB".into(),
            uses: 1,
            ..Default::default()
        },
        crate::native_ui::MediaCard {
            index: 1,
            name: "broll.mp4".into(),
            status: "Offline".into(),
            offline: true,
            ..Default::default()
        },
    ]));
    studio.ui.set_active_workspace("IMPORT".into());
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    let image = settle(&mut screen, &studio, 3)?;
    snapshot(&image, "IMPORT");
    assert_eq!(
        pixel(&image, 300.0, 150.0),
        theme::ACCENT,
        "the thumbnail is drawn"
    );
    assert_eq!(pixel(&image, 100.0, 400.0), theme::PANEL);

    click(&mut screen, &studio, 300.0, 150.0)?;
    assert_eq!(selected.borrow().as_slice(), [0]);
    assert_eq!(studio.ui.get_selected_media().as_str(), "interview.mp4");
    click(&mut screen, &studio, 808.0, 63.0)?;
    assert_eq!(studio.ui.get_media_sort(), 1);
    assert_eq!(*filters.borrow(), 1);
    Ok(())
}

#[test]
fn export_queues_on_click_and_the_status_line_dismisses_feedback() -> TestResult {
    let studio = studio()?;
    let commands = recorded_commands(&studio.ui);
    studio.ui.set_active_workspace("EXPORT".into());
    studio.ui.set_can_export(true);
    studio
        .ui
        .set_export_preflight("Ready to export 00:00:10:00".into());
    studio.ui.set_export_progress(40);
    studio.ui.set_feedback("Saved".into());
    studio.ui.set_export_loudness_index(3);
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    let image = settle(&mut screen, &studio, 3)?;
    snapshot(&image, "EXPORT");
    // Bottom-anchored controls and the status line do not move with the
    // menu bar. With feedback the status line is 30 points; the progress bar above the
    // controls is violet up to 40 % of the preview's width.
    assert_eq!(pixel(&image, 700.0, 813.0 - MENU), theme::ACCENT);
    assert_eq!(pixel(&image, 1300.0, 813.0 - MENU), theme::SUNKEN);

    click(&mut screen, &studio, 1377.0, 841.0 - MENU)?;
    assert_eq!(commands.borrow().as_slice(), ["export.queue"]);
    // Embedding captions is one click.
    click(&mut screen, &studio, 227.0, 634.0 - MENU)?;
    assert!(studio.ui.get_export_caption_embed());
    // Dragging the Custom level right raises it, ceiling unchanged.
    drag(
        &mut screen,
        &studio,
        (254.0, 718.0 - MENU),
        (284.0, 718.0 - MENU),
    )?;
    let custom = commands.borrow().last().cloned().unwrap_or_default();
    let values: Vec<f32> = custom
        .strip_prefix("export.loudness_custom ")
        .ok_or(format!("unexpected command {custom}"))?
        .split(' ')
        .map(str::parse)
        .collect::<Result<_, _>>()?;
    assert!(values[0] > -16.0 && values[0] <= -5.0, "{custom}");
    assert!((values[1] + 1.0).abs() < 1e-6, "{custom}");
    click(&mut screen, &studio, 1422.0, 885.0 - MENU)?;
    assert!(
        studio.ui.get_feedback().is_empty(),
        "Dismiss clears feedback"
    );
    Ok(())
}

#[test]
fn export_queue_lists_jobs_and_sends_its_commands() -> TestResult {
    use crate::native_ui::egui_state::ExportBatchItem;
    let studio = studio()?;
    let commands = recorded_commands(&studio.ui);
    studio.ui.set_active_workspace("EXPORT".into());
    studio.ui.set_can_export(true);
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    screen.enable_accessibility();
    settle(&mut screen, &studio, 3)?;
    assert!(
        screen.accessible_centre("Start Queue").is_none(),
        "nothing to start"
    );
    let add = screen
        .accessible_centre("Add to Queue")
        .ok_or("Add to Queue is offered")?;
    click(&mut screen, &studio, add.x, add.y - MENU)?;
    assert_eq!(commands.borrow().as_slice(), ["export.batch_add"]);
    let job = |name: &str, status: &str, why: &str, removable| ExportBatchItem {
        name: name.into(),
        detail: "Sequence 01 · H.264 (MP4)".into(),
        status: status.into(),
        why: why.into(),
        removable,
    };
    studio.ui.set_export_batch(vec![
        job("web.mp4", "Done", "", true),
        job("master.mov", "Failed", "no prores_ks", true),
        job("mix.wav", "Waiting", "", true),
    ]);
    let image = settle(&mut screen, &studio, 3)?;
    snapshot(&image, "EXPORT-QUEUE");
    let start = screen
        .accessible_centre("Start Queue")
        .ok_or("Start Queue is offered with a job waiting")?;
    click(&mut screen, &studio, start.x, start.y - MENU)?;
    assert_eq!(
        commands.borrow().last().map(String::as_str),
        Some("export.batch_start")
    );
    let remove = screen
        .accessible_centre("Remove web.mp4")
        .ok_or("each job can be removed")?;
    click(&mut screen, &studio, remove.x, remove.y - MENU)?;
    assert_eq!(
        commands.borrow().last().map(String::as_str),
        Some("export.batch_remove.0")
    );
    Ok(())
}

#[test]
fn export_lists_caption_tracks_to_leave_out() -> TestResult {
    let studio = studio()?;
    studio.ui.set_active_workspace("EXPORT".into());
    studio.ui.set_export_caption_embed(true);
    let caption = crate::native_ui::egui_state::CaptionItem {
        text: "Hello".into(),
        ..Default::default()
    };
    studio.ui.set_caption_tracks((
        vec![
            "Captions".to_owned(),
            "Empty".to_owned(),
            "Español".to_owned(),
        ],
        0,
    ));
    studio
        .ui
        .set_caption_lanes(vec![(2, vec![caption.clone()])]);
    studio.ui.set_captions(toolkit::list(vec![caption]));
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    let image = settle(&mut screen, &studio, 3)?;
    snapshot(&image, "EXPORT-TRACKS");
    // Unchecking Español leaves it out; checking it again brings it back.
    click(&mut screen, &studio, TRACK_X, TRACK_Y - MENU)?;
    assert_eq!(studio.ui.export_caption_skipped(), ["Español"]);
    click(&mut screen, &studio, TRACK_X, TRACK_Y - MENU)?;
    assert!(studio.ui.export_caption_skipped().is_empty());
    // With neither a caption file nor embedding, the tracks are not listed.
    studio.ui.set_export_caption_embed(false);
    settle(&mut screen, &studio, 2)?;
    click(&mut screen, &studio, TRACK_X, TRACK_Y - MENU)?;
    assert!(studio.ui.export_caption_skipped().is_empty());
    Ok(())
}

#[test]
fn export_format_menu_renames_the_destination_and_limits_captions() -> TestResult {
    let studio = studio()?;
    studio.ui.set_active_workspace("EXPORT".into());
    studio.ui.set_export_output("/tmp/Film.mp4".into());
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    screen.enable_accessibility();
    settle(&mut screen, &studio, 3)?;
    // Open the Format menu and choose WAV audio.
    click(&mut screen, &studio, FORMAT_X, FORMAT_Y - MENU)?;
    let image = settle(&mut screen, &studio, 2)?;
    snapshot(&image, "EXPORT-FORMATS");
    assert!(
        screen.accessible_centre("DNxHR HQX 10-bit (MOV)").is_some(),
        "the menu lists DNxHR"
    );
    let wav = screen
        .accessible_centre("WAV audio")
        .ok_or("the menu lists WAV audio")?;
    click(&mut screen, &studio, wav.x, wav.y - MENU)?;
    settle(&mut screen, &studio, 2)?;
    assert_eq!(studio.ui.export_format(), prism_export::ExportFormat::Wav);
    assert_eq!(studio.ui.get_export_output().as_str(), "/tmp/Film.wav");
    // Embedding cannot be turned on for the mix alone.
    let image = settle(&mut screen, &studio, 2)?;
    snapshot(&image, "EXPORT-WAV");
    click(&mut screen, &studio, 227.0, 608.0 - MENU)?;
    settle(&mut screen, &studio, 2)?;
    assert!(!studio.ui.get_export_caption_embed());
    Ok(())
}

#[test]
fn render_on_gpu_is_offered_for_pictures_and_on_by_default() -> TestResult {
    let studio = studio()?;
    studio.ui.set_active_workspace("EXPORT".into());
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    screen.enable_accessibility();
    settle(&mut screen, &studio, 3)?;
    assert!(studio.ui.export_render_on_gpu());
    let centre = screen
        .accessible_centre("Render on GPU")
        .ok_or("the H.264 export offers Render on GPU")?;
    click(&mut screen, &studio, centre.x, centre.y - MENU)?;
    assert!(!studio.ui.export_render_on_gpu(), "it can be switched off");
    // The mix alone has no picture to composite.
    studio.ui.set_export_format_index(
        prism_export::ExportFormat::ALL
            .iter()
            .position(|format| *format == prism_export::ExportFormat::Wav)
            .and_then(|index| i32::try_from(index).ok())
            .ok_or("WAV is a format")?,
    );
    settle(&mut screen, &studio, 3)?;
    assert!(screen.accessible_centre("Render on GPU").is_none());
    Ok(())
}

/// Stems (#674): none by default; one per track or per submix bus, chosen
/// in the Export panel's Audio section, which then says where they go.
#[test]
fn export_offers_stems_per_track_or_submix() -> TestResult {
    let studio = studio()?;
    studio.ui.set_active_workspace("EXPORT".into());
    // Tall enough that the Audio choices need no scrolling.
    let mut screen = Offscreen::new(1440, 1300, 2.0)?;
    screen.enable_accessibility();
    let image = settle(&mut screen, &studio, 3)?;
    snapshot(&image, "EXPORT-STEMS");
    assert_eq!(studio.ui.export_stems(), prism_export::StemSet::None);
    for (label, set) in [
        ("Per Track", prism_export::StemSet::Tracks),
        ("Per Submix", prism_export::StemSet::Submixes),
        ("No Stems", prism_export::StemSet::None),
    ] {
        let choice = screen.accessible_centre(label).ok_or(label)?;
        click(&mut screen, &studio, choice.x, choice.y - MENU)?;
        assert_eq!(studio.ui.export_stems(), set, "{label}");
    }
    // With stems chosen, they can ride in the export as audio tracks (#676).
    let tracks = screen.accessible_centre("Per Track").ok_or("Per Track")?;
    click(&mut screen, &studio, tracks.x, tracks.y - MENU)?;
    settle(&mut screen, &studio, 2)?;
    let label = "Carry stems as audio tracks in the export";
    let carry = screen.accessible_centre(label).ok_or(label)?;
    click(&mut screen, &studio, carry.x, carry.y - MENU)?;
    assert!(studio.ui.export_stems_in_file());
    // WAV holds one mix, so the choice is not offered.
    studio.ui.set_export_format_index(
        prism_export::ExportFormat::ALL
            .iter()
            .position(|format| *format == prism_export::ExportFormat::Wav)
            .and_then(|index| i32::try_from(index).ok())
            .ok_or("no WAV")?,
    );
    settle(&mut screen, &studio, 2)?;
    assert!(screen.accessible_centre(label).is_none());
    Ok(())
}

#[test]
fn keep_transparency_is_offered_only_for_prores_4444() -> TestResult {
    let studio = studio()?;
    studio.ui.set_active_workspace("EXPORT".into());
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    screen.enable_accessibility();
    settle(&mut screen, &studio, 3)?;
    assert!(
        screen.accessible_centre("Keep Transparency").is_none(),
        "not for H.264"
    );
    let index_of = |wanted: prism_export::ExportFormat| {
        prism_export::ExportFormat::ALL
            .iter()
            .position(|format| *format == wanted)
            .and_then(|index| i32::try_from(index).ok())
            .ok_or("a format")
    };
    for flavour in [
        prism_export::ProResFlavour::P4444,
        prism_export::ProResFlavour::P4444Xq,
    ] {
        studio
            .ui
            .set_export_format_index(index_of(prism_export::ExportFormat::ProRes(flavour))?);
        settle(&mut screen, &studio, 3)?;
        assert!(
            screen.accessible_centre("Keep Transparency").is_some(),
            "{flavour:?}"
        );
    }
    assert!(!studio.ui.export_alpha(), "off by default");
    let centre = screen
        .accessible_centre("Keep Transparency")
        .ok_or("checkbox")?;
    click(&mut screen, &studio, centre.x, centre.y - MENU)?;
    assert!(studio.ui.export_alpha(), "it can be switched on");
    studio
        .ui
        .set_export_format_index(index_of(prism_export::ExportFormat::ProRes(
            prism_export::ProResFlavour::Hq,
        ))?);
    settle(&mut screen, &studio, 3)?;
    assert!(
        screen.accessible_centre("Keep Transparency").is_none(),
        "not for ProRes 422 HQ"
    );
    Ok(())
}

const FORMAT_X: f32 = 300.0;
const FORMAT_Y: f32 = 319.0;
const TRACK_X: f32 = 373.0;
const TRACK_Y: f32 = 660.0;

pub(super) fn key(key: egui::Key) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers: egui::Modifiers::NONE,
    }
}

#[test]
fn commands_filters_as_you_type_and_runs_the_chosen_action() -> TestResult {
    let studio = studio()?;
    let ran = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&ran);
    studio
        .ui
        .on_palette_run(move |id: SharedString| sink.borrow_mut().push(id.to_string()));
    studio.open_palette();
    let all = studio.ui.get_command_items().row_count();
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    let image = settle(&mut screen, &studio, 2)?;
    snapshot(&image, "COMMANDS");
    // Typing goes to the search field, which has focus when Commands opens.
    screen.frame(vec![egui::Event::Text("save".into())], |ui| studio.draw(ui))?;
    let matches = studio.ui.get_command_items().row_count();
    assert!(matches > 0 && matches < all, "{matches} of {all}");
    let second = studio
        .ui
        .get_command_items()
        .row_data(1)
        .map(|item| item.id.to_string());
    screen.frame(vec![key(egui::Key::ArrowDown)], |ui| studio.draw(ui))?;
    assert_eq!(studio.ui.get_palette_index(), 1);
    screen.frame(vec![key(egui::Key::Enter)], |ui| studio.draw(ui))?;
    assert_eq!(ran.borrow().first().cloned(), second);
    // Clicking outside closes it.
    click(&mut screen, &studio, 60.0, 600.0)?;
    assert!(!studio.ui.get_palette_open());
    Ok(())
}

/// Every menu item can be found and run from Commands (`docs/QUESTIONS.md`,
/// "Every menu command in the command palette (#680)").
#[test]
fn commands_find_and_run_every_menu_item() -> TestResult {
    let studio = studio()?;
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    screen.enable_accessibility();
    // A View menu toggle the curated actions do not offer.
    studio.open_palette();
    settle(&mut screen, &studio, 2)?;
    screen.frame(vec![egui::Event::Text("safe margins".into())], |ui| {
        studio.draw(ui);
    })?;
    settle(&mut screen, &studio, 1)?;
    assert!(screen.accessible_centre("Safe Margins").is_some());
    assert!(!studio.ui.get_show_safe_guides());
    screen.frame(vec![key(egui::Key::Enter)], |ui| studio.draw(ui))?;
    assert!(
        studio.ui.get_show_safe_guides(),
        "it ran as the menu item does"
    );
    assert!(!studio.ui.get_palette_open());

    // Its menu path finds it too, and a curated action is listed once.
    studio.open_palette();
    screen.frame(vec![egui::Event::Text("view matte".into())], |ui| {
        studio.draw(ui);
    })?;
    settle(&mut screen, &studio, 1)?;
    assert!(screen.accessible_centre("Show Matte").is_some());
    studio.ui.set_palette_open(false);
    studio.open_palette();
    screen.frame(vec![egui::Event::Text("save project".into())], |ui| {
        studio.draw(ui);
    })?;
    settle(&mut screen, &studio, 1)?;
    assert_eq!(screen.accessible_count("Save project"), 1);
    // File › Save runs the same command, so it is not listed again.
    assert_eq!(screen.accessible_count("Save"), 0);
    studio.ui.set_palette_open(false);

    // A menu item not available now is shown but does not run.
    studio.open_palette();
    assert!(!studio.ui.get_has_project());
    screen.frame(vec![egui::Event::Text("add video track".into())], |ui| {
        studio.draw(ui);
    })?;
    settle(&mut screen, &studio, 1)?;
    let end = screen
        .accessible_centre("Add Video Track")
        .ok_or("Add Video Track")?;
    let ran = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&ran);
    studio
        .ui
        .on_command_invoked(move |id: SharedString| sink.borrow_mut().push(id.to_string()));
    click(&mut screen, &studio, end.x, end.y - MENU)?;
    screen.frame(vec![key(egui::Key::Enter)], |ui| studio.draw(ui))?;
    assert!(ran.borrow().is_empty(), "{:?}", ran.borrow());
    assert!(studio.ui.get_palette_open());
    Ok(())
}

#[test]
fn the_speed_and_paste_attributes_dialogs_apply_and_cancel() -> TestResult {
    let studio = studio()?;
    let commands = recorded_commands(&studio.ui);
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    // Dialogs sit at a fixed height, not below the menu bar.
    studio.ui.set_speed_dialog_open(true);
    studio.ui.set_speed_dialog_speed("100%".into());
    let image = settle(&mut screen, &studio, 2)?;
    snapshot(&image, "SPEED_DIALOG");
    // Speed has focus: typing replaces nothing but appends; Return applies.
    screen.frame(vec![key(egui::Key::Backspace)], |ui| studio.draw(ui))?;
    screen.frame(vec![egui::Event::Text("5".into())], |ui| studio.draw(ui))?;
    assert_eq!(studio.ui.get_speed_dialog_speed().as_str(), "1005");
    assert!(!studio.ui.get_speed_dialog_by_duration());
    screen.frame(vec![key(egui::Key::Enter)], |ui| studio.draw(ui))?;
    assert_eq!(commands.borrow().as_slice(), ["clip.speed_apply"]);
    click(&mut screen, &studio, 760.0, 325.0 - MENU)?;
    assert!(!studio.ui.get_speed_dialog_open(), "Cancel closes it");

    // Every attribute starts ticked; with none ticked OK is off.
    studio.ui.set_paste_attributes_open(true);
    studio.ui.set_paste_attributes_motion(false);
    studio.ui.set_paste_attributes_keyframes(false);
    studio.ui.set_paste_attributes_speed(false);
    studio.ui.set_paste_attributes_fades(false);
    let image = settle(&mut screen, &studio, 2)?;
    snapshot(&image, "PASTE_ATTRIBUTES");
    click(&mut screen, &studio, 842.0, 341.0 - MENU)?;
    assert_eq!(commands.borrow().len(), 1, "OK is off with nothing ticked");
    click(&mut screen, &studio, 566.0, 192.0 - MENU)?;
    assert!(studio.ui.get_paste_attributes_motion());
    click(&mut screen, &studio, 842.0, 341.0 - MENU)?;
    assert_eq!(
        commands.borrow().last().map(String::as_str),
        Some("edit.paste_attributes_apply")
    );
    click(&mut screen, &studio, 100.0, 600.0)?;
    assert!(
        !studio.ui.get_paste_attributes_open(),
        "the backdrop cancels"
    );

    // Remove Attributes is the same dialog; OK removes.
    studio.ui.set_paste_attributes_removing(true);
    studio.ui.set_paste_attributes_open(true);
    let image = settle(&mut screen, &studio, 2)?;
    snapshot(&image, "REMOVE_ATTRIBUTES");
    click(&mut screen, &studio, 842.0, 341.0 - MENU)?;
    assert_eq!(
        commands.borrow().last().map(String::as_str),
        Some("edit.remove_attributes_apply")
    );
    studio.ui.set_paste_attributes_open(false);
    studio.ui.set_paste_attributes_removing(false);

    // Save as New Workspace: the name field has focus; Return saves it.
    studio.ui.set_workspace_save_open(true);
    studio.ui.set_workspace_save_name("Interviews".into());
    let image = settle(&mut screen, &studio, 2)?;
    snapshot(&image, "SAVE_WORKSPACE");
    screen.frame(vec![egui::Event::Text("!".into())], |ui| studio.draw(ui))?;
    assert_eq!(studio.ui.get_workspace_save_name().as_str(), "Interviews!");
    screen.frame(vec![key(egui::Key::Enter)], |ui| studio.draw(ui))?;
    assert_eq!(
        commands.borrow().last().map(String::as_str),
        Some("workspace.save")
    );
    screen.frame(vec![key(egui::Key::Escape)], |ui| studio.draw(ui))?;
    assert!(!studio.ui.get_workspace_save_open(), "Escape closes it");
    Ok(())
}

/// A real drag from `from` to `to` in points, in a few steps.
fn drag(screen: &mut Offscreen, studio: &Studio, from: (f32, f32), to: (f32, f32)) -> TestResult {
    let at = |t: f32| {
        egui::pos2(
            from.0 + (to.0 - from.0) * t,
            from.1 + (to.1 - from.1) * t + MENU,
        )
    };
    let button = |pos, pressed| egui::Event::PointerButton {
        pos,
        button: egui::PointerButton::Primary,
        pressed,
        modifiers: egui::Modifiers::NONE,
    };
    screen.frame(vec![egui::Event::PointerMoved(at(0.0))], |ui| {
        studio.draw(ui);
    })?;
    screen.frame(vec![button(at(0.0), true)], |ui| studio.draw(ui))?;
    for step in 1..=4 {
        #[allow(clippy::cast_precision_loss)]
        let t = step as f32 / 4.0;
        screen.frame(vec![egui::Event::PointerMoved(at(t))], |ui| studio.draw(ui))?;
    }
    screen.frame(vec![button(at(1.0), false)], |ui| studio.draw(ui))?;
    screen.frame(Vec::new(), |ui| studio.draw(ui))?;
    Ok(())
}

#[test]
fn edit_lays_out_the_panels_and_the_source_monitor_responds() -> TestResult {
    let studio = studio()?;
    let commands = recorded_commands(&studio.ui);
    let seeks = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&seeks);
    studio
        .ui
        .on_source_seek(move |ratio| sink.borrow_mut().push(ratio));
    studio.ui.set_active_workspace("EDIT".into());
    studio.ui.set_inspector_open(false);
    studio.ui.set_source_ready(true);
    studio.ui.set_source_ratio(0.25);
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    let image = settle(&mut screen, &studio, 3)?;
    snapshot(&image, "EDIT");
    // Gutter between the groups; panels; the source well.
    assert_eq!(pixel(&image, 720.0, 200.0), theme::GUTTER);
    assert_eq!(pixel(&image, 360.0, 200.0), theme::WELL);

    click(&mut screen, &studio, 228.0, 356.0)?;
    assert_eq!(commands.borrow().as_slice(), ["source.mark_in"]);
    click(&mut screen, &studio, 388.0, 356.0)?;
    assert_eq!(
        commands.borrow().last().map(String::as_str),
        Some("source.step_forward")
    );
    click(&mut screen, &studio, 360.75, 331.0)?;
    assert!(
        seeks
            .borrow()
            .last()
            .is_some_and(|ratio| (ratio - 0.5).abs() < 0.01),
        "{:?}",
        seeks.borrow()
    );
    drag(&mut screen, &studio, (700.0, 376.0), (700.0, 426.0))?;
    assert!(
        (studio.ui.get_monitor_height() - 380.0).abs() < 1.0,
        "{}",
        studio.ui.get_monitor_height()
    );
    click(&mut screen, &studio, 200.0, 58.0)?;
    assert!(studio.ui.get_inspector_open());
    assert_eq!(studio.ui.get_inspector_tab().as_str(), "Properties");
    assert_eq!(studio.ui.get_focused_panel().as_str(), "upper");

    studio.ui.set_has_project(true);
    settle(&mut screen, &studio, 2)?;
    let edits = studio.probe.borrow().timeline_source_edits.clone();
    assert_eq!(edits.len(), 2);
    for button in edits {
        let center = button.center();
        click(&mut screen, &studio, center.x, center.y - MENU)?;
    }
    assert_eq!(
        &commands.borrow()[2..],
        ["source.insert", "source.overwrite"]
    );
    assert_eq!(studio.ui.get_focused_panel().as_str(), "timeline");
    Ok(())
}

#[test]
fn effect_controls_edits_values_on_return_and_switches_sections() -> TestResult {
    let studio = studio()?;
    let commands = recorded_commands(&studio.ui);
    studio.ui.set_active_workspace("EDIT".into());
    studio.ui.set_inspector_open(true);
    studio.ui.set_inspector_tab("Properties".into());
    studio.ui.set_inspector_section("Clip".into());
    studio.ui.set_selected_clip_index(0);
    studio.ui.set_inspector_name("interview.mp4".into());
    studio.ui.set_inspector_track("V1".into());
    studio.ui.set_monitor_height(606.0);
    studio.ui.set_clip_transform_position_x("".into());
    studio
        .ui
        .set_clip_effects(toolkit::list(vec![crate::native_ui::EffectItem {
            name: "Gaussian Blur".into(),
            enabled: true,
            params: toolkit::list(vec![crate::native_ui::EffectParam {
                label: "Radius".into(),
                value: "10".into(),
            }]),
            ..Default::default()
        }]));
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    let image = settle(&mut screen, &studio, 3)?;
    snapshot(&image, "EFFECT_CONTROLS");

    // Position X: click, type, Return applies the transform.
    click(&mut screen, &studio, 200.0, 222.0)?;
    screen.frame(vec![egui::Event::Text("12".into())], |ui| studio.draw(ui))?;
    assert_eq!(studio.ui.get_clip_transform_position_x().as_str(), "12");
    assert!(commands.borrow().is_empty(), "typing alone applies nothing");
    screen.frame(vec![key(egui::Key::Enter)], |ui| studio.draw(ui))?;
    assert_eq!(commands.borrow().as_slice(), ["timeline.apply_transform"]);

    // Motion's reset button.
    click(&mut screen, &studio, 695.0, 195.0)?;
    assert_eq!(
        commands.borrow().last().map(String::as_str),
        Some("timeline.reset_motion")
    );

    // The Title section tab.
    click(&mut screen, &studio, 78.0, 94.0)?;
    assert_eq!(studio.ui.get_inspector_section().as_str(), "Title");
    Ok(())
}

/// A1's insert slot names its reverb; its list adds an insert and bypasses
/// the reverb.
fn insert_list(
    screen: &mut Offscreen,
    studio: &Studio,
    actions: &RefCell<Vec<(i32, String, String)>>,
) -> TestResult {
    let slot = studio
        .probe
        .borrow()
        .mixer_inserts
        .ok_or("no insert slot")?;
    click(screen, studio, slot.center().x, slot.center().y - MENU)?;
    let open = settle(screen, studio, 2)?;
    snapshot(&open, "MIXER_INSERTS");
    let bypass = studio
        .probe
        .borrow()
        .mixer_insert_bypass
        .ok_or("the insert list did not open")?;
    let add = studio
        .probe
        .borrow()
        .mixer_insert_add
        .ok_or("no Add buttons")?;
    click(screen, studio, add.center().x, add.center().y - MENU)?;
    assert_eq!(
        actions.borrow().last(),
        Some(&(0, "insert-add".to_owned(), "0".to_owned()))
    );
    click(screen, studio, bypass.center().x, bypass.center().y - MENU)?;
    assert_eq!(
        actions.borrow().last(),
        Some(&(0, "insert-bypass".to_owned(), "0".to_owned()))
    );
    Ok(())
}

#[test]
fn the_mixer_strips_and_scopes_respond_to_clicks() -> TestResult {
    let studio = studio()?;
    let actions = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&actions);
    studio
        .ui
        .on_mixer_action(move |row, action: SharedString, value: SharedString| {
            sink.borrow_mut()
                .push((row, action.to_string(), value.to_string()));
        });
    studio.ui.set_active_workspace("EDIT".into());
    studio.ui.set_inspector_open(true);
    studio.ui.set_inspector_tab("Mixer".into());
    let track = |name: &str, level| crate::native_ui::MixerTrackItem {
        name: name.into(),
        gain_db: "0.0".into(),
        pan: "C".into(),
        level,
        ..Default::default()
    };
    let mut a1 = track("A1", 0.5);
    a1.inserts = vec![prism_project::AudioEffect::new(
        prism_project::AudioEffectKind::Reverb {
            size: 0.5,
            damping: 0.5,
            mix: 20.0,
        },
    )];
    studio
        .ui
        .set_mixer_tracks(toolkit::list(vec![a1, track("A2", 0.0)]));
    studio.ui.set_master_gain_db("0.0".into());
    studio.ui.set_master_loudness([-16.4, -17.9, -11.7]);
    studio.ui.set_master_loudness_range(6.3);
    studio.ui.set_master_true_peak(-0.4);
    // Forty seconds of history: a quiet start, then near the target.
    for step in 0..=400_i64 {
        #[allow(clippy::cast_precision_loss)]
        let lufs = if step < 150 {
            -24.0
        } else {
            -14.5 + (step as f32 / 9.0).sin()
        };
        studio.ui.record_master_loudness(step * 4_800, lufs);
    }
    studio.ui.set_export_loudness_index(1);
    let commands = recorded_commands(&studio.ui);
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    let image = settle(&mut screen, &studio, 3)?;
    snapshot(&image, "MIXER");
    assert_eq!(
        pixel(&image, 39.0, 292.0),
        egui::Color32::from_rgb(0x4f, 0xae, 0x7f),
        "A1's meter is green at half scale"
    );

    // The Loudness strip's Reset.
    click(&mut screen, &studio, 351.0, 320.0)?;
    assert_eq!(commands.borrow().as_slice(), ["audio.reset_loudness"]);

    click(&mut screen, &studio, 31.0, 121.0)?;
    click(&mut screen, &studio, 260.0, 148.0)?;
    assert_eq!(
        actions.borrow().as_slice(),
        [
            (0, "mute".to_owned(), String::new()),
            (-1, "gain-step".to_owned(), "1".to_owned())
        ]
    );

    super::mixer_fader::tests::drag_a_fader(&mut screen, &studio, &actions)?;
    super::mixer_record_tests::arm_and_record(&mut screen, &studio, &actions)?;
    super::mixer_loudness_tests::read_track_loudness(&mut screen, &studio, &actions)?;
    insert_list(&mut screen, &studio, &actions)?;

    studio.ui.set_inspector_tab("Scopes".into());
    settle(&mut screen, &studio, 2)?;
    click(&mut screen, &studio, 130.0, 96.0)?;
    assert_eq!(studio.ui.get_program_scope_mode(), 1);

    studio.ui.set_master_clipped_channels([true, true]);
    settle(&mut screen, &studio, 2)?;
    let lamp =
        studio.probe.borrow().master_clip_lamps[0].ok_or("missing left clipping indicator")?;
    click(
        &mut screen,
        &studio,
        lamp.center().x,
        lamp.center().y - MENU,
    )?;
    assert_eq!(studio.ui.master_clipped_channels(), [false, true]);
    assert_eq!(studio.ui.get_inspector_tab().as_str(), "Scopes");
    Ok(())
}

#[test]
fn the_program_monitor_shows_the_frame_and_its_transport_works() -> TestResult {
    let studio = studio()?;
    let commands = recorded_commands(&studio.ui);
    let seeks = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&seeks);
    studio
        .ui
        .on_seek(move |ratio| sink.borrow_mut().push(ratio));
    studio.ui.set_active_workspace("EDIT".into());
    studio.ui.set_clip_count(1);
    studio.ui.set_has_program_frame(true);
    studio.ui.set_program_frame(toolkit::rgba_image(
        &[0x20, 0xc0, 0x60, 0xff].repeat(16 * 9),
        16,
        9,
    ));
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    let image = settle(&mut screen, &studio, 3)?;
    snapshot(&image, "PROGRAM");
    assert_eq!(
        pixel(&image, 1079.0, 200.0),
        egui::Color32::from_rgb(0x20, 0xc0, 0x60),
        "the frame is drawn"
    );

    click(&mut screen, &studio, 1049.0, 356.0)?;
    assert_eq!(commands.borrow().as_slice(), ["playback.play_pause"]);
    click(&mut screen, &studio, 1256.0, 356.0)?;
    assert!(studio.ui.get_show_safe_guides());
    click(&mut screen, &studio, 1079.25, 331.0)?;
    assert!(
        seeks
            .borrow()
            .last()
            .is_some_and(|ratio| (ratio - 0.5).abs() < 0.01),
        "{:?}",
        seeks.borrow()
    );
    assert_eq!(studio.ui.get_focused_panel().as_str(), "program");
    Ok(())
}

#[test]
fn gpu_playback_frames_show_from_the_gpu_texture() -> TestResult {
    use crate::native_ui::program_gpu::ProgramGpu;
    let studio = studio()?;
    studio.ui.set_active_workspace("EDIT".into());
    studio.ui.set_clip_count(1);
    studio.ui.set_has_program_frame(true);
    // The last CPU frame is green; the GPU's is magenta.
    studio.ui.set_program_frame(toolkit::rgba_image(
        &[0x20, 0xc0, 0x60, 0xff].repeat(16 * 9),
        16,
        9,
    ));
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    let (device, queue, renderer) = screen.gpu();
    let gpu = std::sync::Arc::new(ProgramGpu::new(device, queue)?);
    let magenta = prism_gpu::Picture::new(16, 9, [0xc0, 0x20, 0xa0, 0xff].repeat(16 * 9))
        .ok_or("a picture")?;
    gpu.show(
        &prism_gpu::FramePlan {
            adjustments: Vec::new(),
            width: 16,
            height: 9,
            layers: vec![prism_gpu::Layer::new(
                magenta,
                prism_project::ClipTransform::default(),
                prism_gpu::BlendMode::Normal,
            )],
        },
        false,
    )?;
    studio
        .runtime
        .program_preview
        .set_gpu(Some(std::sync::Arc::clone(&gpu)));
    studio.textures.show_gpu(gpu, renderer);

    studio.ui.set_program_on_gpu(true);
    let image = settle(&mut screen, &studio, 3)?;
    assert_eq!(
        pixel(&image, 1079.0, 200.0),
        egui::Color32::from_rgb(0xc0, 0x20, 0xa0),
        "the GPU's frame is drawn"
    );
    studio.ui.set_program_on_gpu(false);
    let image = settle(&mut screen, &studio, 2)?;
    assert_eq!(
        pixel(&image, 1079.0, 200.0),
        egui::Color32::from_rgb(0x20, 0xc0, 0x60),
        "a CPU frame is drawn from its pixels"
    );

    // View › GPU Rendering turns it off and on.
    assert!(studio.runtime.gpu_rendering.get() && studio.runtime.gpu_available());
    studio
        .ui
        .invoke_command_invoked("view.gpu_rendering".into());
    assert!(!studio.runtime.gpu_rendering.get());
    studio
        .ui
        .invoke_command_invoked("view.gpu_rendering".into());
    assert!(studio.runtime.gpu_rendering.get());
    Ok(())
}

#[test]
fn view_hardware_decoding_turns_on_and_off() -> TestResult {
    let studio = studio()?;
    assert!(!studio.runtime.hardware_decode.get(), "off by default");
    studio
        .ui
        .invoke_command_invoked("view.hardware_decode".into());
    assert!(studio.runtime.hardware_decode.get());
    let said = studio.ui.get_feedback().to_string();
    assert!(
        said.starts_with("Hardware decoding on · video decodes with ")
            || said.starts_with("Hardware decoding unavailable"),
        "{said}"
    );
    studio
        .ui
        .invoke_command_invoked("view.hardware_decode".into());
    assert!(!studio.runtime.hardware_decode.get());
    assert_eq!(prism_media::hardware_decode_method(), None);
    assert_eq!(
        studio.ui.get_feedback().as_str(),
        "Hardware decoding off · video decodes in software"
    );
    Ok(())
}

#[test]
fn program_zoom_can_pan_and_return_to_fit() -> TestResult {
    let studio = studio()?;
    studio.ui.set_active_workspace("EDIT".into());
    studio.ui.set_sequence_width(1920);
    studio.ui.set_sequence_height(1080);
    studio.ui.set_has_program_frame(true);
    studio.ui.set_program_frame(toolkit::rgba_image(
        &[0x20, 0xc0, 0x60, 0xff].repeat(16 * 9),
        16,
        9,
    ));
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    settle(&mut screen, &studio, 2)?;
    let fit = studio
        .probe
        .borrow()
        .program_image
        .ok_or("missing fitted image")?;
    let select = |screen: &mut Offscreen, percent| -> TestResult {
        let menu = studio
            .probe
            .borrow()
            .program_zoom
            .ok_or("missing zoom menu")?
            .center();
        click(screen, &studio, menu.x, menu.y - MENU)?;
        let choice = studio
            .probe
            .borrow()
            .program_zoom_choices
            .iter()
            .find(|(value, _)| *value == percent)
            .ok_or("missing zoom choice")?
            .1
            .center();
        click(screen, &studio, choice.x, choice.y - MENU)?;
        Ok(())
    };
    select(&mut screen, 200)?;
    let zoomed = studio
        .probe
        .borrow()
        .program_image
        .ok_or("missing zoomed image")?;
    assert!((zoomed.width() - 1920.0).abs() < 0.01);
    let center = fit.center();
    drag(
        &mut screen,
        &studio,
        (center.x, center.y - MENU),
        (center.x + 90.0, center.y - MENU),
    )?;
    let panned = studio
        .probe
        .borrow()
        .program_image
        .ok_or("missing panned image")?;
    assert!(panned.center().x > zoomed.center().x + 60.0);
    select(&mut screen, 0)?;
    assert_eq!(studio.probe.borrow().program_image, Some(fit));
    Ok(())
}

#[test]
fn program_comparison_holds_the_reference_while_program_changes() -> TestResult {
    let studio = studio()?;
    *studio.runtime.project.borrow_mut() = Some(prism_project::Project::new("Comparison"));
    studio.ui.set_active_workspace("EDIT".into());
    studio.ui.set_sequence_width(1920);
    studio.ui.set_sequence_height(1080);
    studio.ui.set_has_program_frame(true);
    let set_frame = |rgba: [u8; 4]| {
        studio
            .ui
            .set_program_frame(toolkit::rgba_image(&rgba.repeat(16 * 9), 16, 9));
    };
    set_frame([0x20, 0xc0, 0x60, 0xff]);
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    settle(&mut screen, &studio, 2)?;
    let full = studio
        .probe
        .borrow()
        .program_image
        .ok_or("missing Program image")?;
    let button = studio
        .probe
        .borrow()
        .program_compare
        .ok_or("missing Compare button")?
        .center();
    click(&mut screen, &studio, button.x, button.y - MENU)?;
    set_frame([0xe0, 0x50, 0x10, 0xff]);
    let image = settle(&mut screen, &studio, 2)?;
    let live = studio
        .probe
        .borrow()
        .program_image
        .ok_or("missing live pane")?;
    let x_reference = full.center().x * 2.0 - live.center().x;
    let y = live.center().y - MENU;
    assert_eq!(
        pixel(&image, x_reference, y),
        egui::Color32::from_rgb(0x20, 0xc0, 0x60)
    );
    assert_eq!(
        pixel(&image, live.center().x, y),
        egui::Color32::from_rgb(0xe0, 0x50, 0x10)
    );

    *studio.runtime.project.borrow_mut() = Some(prism_project::Project::new("Other project"));
    settle(&mut screen, &studio, 2)?;
    assert_eq!(studio.probe.borrow().program_image, Some(full));
    Ok(())
}

#[test]
fn source_comparison_keeps_a_reference_until_the_clip_changes() -> TestResult {
    let studio = studio()?;
    let mut project = prism_project::Project::new("Source comparison");
    for name in ["first.mov", "second.mov"] {
        let id = prism_core::MediaAssetId::new();
        project.media.insert(
            id,
            prism_project::MediaAsset {
                id,
                source_path: name.to_owned(),
                proxy_path: None,
                proxy_source_fingerprint: None,
            },
        );
    }
    *studio.runtime.project.borrow_mut() = Some(project);
    studio.ui.set_active_workspace("EDIT".into());
    studio.ui.set_inspector_open(false);
    studio.ui.set_selected_media_index(0);
    studio.ui.set_has_source_frame(true);
    let set_frame = |pixel: [u8; 4]| {
        studio
            .ui
            .set_source_frame(toolkit::rgba_image(&pixel.repeat(16 * 9), 16, 9));
    };
    set_frame([0x20, 0xc0, 0x60, 0xff]);
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    settle(&mut screen, &studio, 2)?;
    let full = studio
        .probe
        .borrow()
        .source_picture
        .ok_or("missing Source picture")?;
    let button = studio
        .probe
        .borrow()
        .source_compare
        .ok_or("missing Source Compare button")?
        .center();
    click(&mut screen, &studio, button.x, button.y - MENU)?;
    set_frame([0xe0, 0x50, 0x10, 0xff]);
    let image = settle(&mut screen, &studio, 2)?;
    let live = studio
        .probe
        .borrow()
        .source_picture
        .ok_or("missing live Source pane")?;
    let x_reference = full.center().x * 2.0 - live.center().x;
    let y = live.center().y - MENU;
    assert_eq!(
        pixel(&image, x_reference, y),
        egui::Color32::from_rgb(0x20, 0xc0, 0x60)
    );
    assert_eq!(
        pixel(&image, live.center().x, y),
        egui::Color32::from_rgb(0xe0, 0x50, 0x10)
    );

    studio.ui.set_selected_media_index(1);
    settle(&mut screen, &studio, 2)?;
    assert_eq!(studio.probe.borrow().source_picture, Some(full));
    Ok(())
}

#[test]
fn program_button_editor_reorders_and_hides_transport_buttons() -> TestResult {
    let studio = studio()?;
    studio.ui.set_active_workspace("EDIT".into());
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    settle(&mut screen, &studio, 2)?;
    let point = |rect: Option<egui::Rect>| {
        rect.map(|rect| rect.center())
            .ok_or("missing button editor control")
    };
    let open = point(studio.probe.borrow().program_button_editor)?;
    click(&mut screen, &studio, open.x, open.y - MENU)?;
    let down = point(studio.probe.borrow().program_button_move_first)?;
    click(&mut screen, &studio, down.x, down.y - MENU)?;
    let hide = point(studio.probe.borrow().program_button_hide_first)?;
    click(&mut screen, &studio, hide.x, hide.y - MENU)?;
    assert!(
        studio.ui.get_program_buttons().is_none(),
        "draft stays separate until applied"
    );
    let apply = point(studio.probe.borrow().program_button_apply)?;
    click(&mut screen, &studio, apply.x, apply.y - MENU)?;
    let saved = studio
        .ui
        .get_program_buttons()
        .ok_or("custom layout missing")?;
    assert_eq!(
        saved.first().map(String::as_str),
        Some("timeline.add_marker")
    );
    assert!(!saved.iter().any(|button| button == "sequence.mark_in"));
    assert!(crate::native_ui::program_toolbar::valid_layout(&saved));
    Ok(())
}

#[test]
#[ignore = "requires FFprobe and offscreen rendering"]
fn media_browser_imports_a_selected_file_into_the_project() -> TestResult {
    let studio = studio()?;
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let folder =
        std::env::temp_dir().join(format!("prism-browser-ui-{}-{nonce}", std::process::id()));
    std::fs::create_dir(&folder)?;
    let source = folder.join("Take.MP4");
    std::fs::copy(
        std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../fixtures/media/av-ntsc-48k.mp4"),
        &source,
    )?;
    let path = folder.join("Browser.prism");
    *studio.runtime.project_path.borrow_mut() = Some(path.clone());
    *studio.runtime.project.borrow_mut() = Some(prism_project::Project::new("Browser"));
    studio.ui.set_active_workspace("EDIT".into());
    studio.ui.set_browser_tab("Media Browser".into());
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
    let file = loop {
        settle(&mut screen, &studio, 1)?;
        if let Some(file) = studio.probe.borrow().media_browser_file {
            break file.center();
        }
        if std::time::Instant::now() > deadline {
            return Err("Media Browser did not list the fixture".into());
        }
    };
    click(&mut screen, &studio, file.x, file.y - MENU)?;
    let button = studio
        .probe
        .borrow()
        .media_browser_import
        .ok_or("missing import button")?
        .center();
    click(&mut screen, &studio, button.x, button.y - MENU)?;
    let project = prism_persistence::load(&path)?;
    assert_eq!(project.media.len(), 1);
    let imported = project
        .media
        .values()
        .next()
        .ok_or("missing imported media")?;
    assert_eq!(
        std::path::Path::new(&imported.source_path).canonicalize()?,
        source.canonicalize()?
    );
    drop(studio);
    std::fs::remove_dir_all(folder)?;
    Ok(())
}

/// Polls the camera card job until it finishes.
fn finish_card_job(studio: &Studio) -> TestResult {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    while studio.runtime.card_job.borrow().is_some() {
        studio.runtime.poll_card_job(&studio.ui);
        if std::time::Instant::now() > deadline {
            return Err("the camera card job took over a minute".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    Ok(())
}

/// Writes a card whose `GoPro` folder holds a two-second take split into
/// one-second chapters, and a cut-short file; returns the `GoPro` folder.
fn write_gopro_card(folder: &std::path::Path) -> TestResult<std::path::PathBuf> {
    let chapters = folder.join("GOPRO_CARD/DCIM/100GOPRO");
    std::fs::create_dir_all(&chapters)?;
    // A two-second take split into one-second chapters, as a GoPro does.
    let status = std::process::Command::new(crate::native_ui::media_tool("ffmpeg"))
        .args(["-v", "error", "-y", "-f", "lavfi", "-i"])
        .arg("testsrc2=s=160x90:r=30:d=2")
        .args(["-f", "lavfi", "-i", "sine=f=440:d=2", "-shortest"])
        .args(["-c:v", "mpeg2video", "-g", "15", "-c:a", "aac"])
        .args([
            "-f",
            "segment",
            "-segment_time",
            "1",
            "-segment_format",
            "mp4",
        ])
        .args(["-segment_start_number", "1", "-reset_timestamps", "1"])
        .arg(chapters.join("GX%02d0001.MP4"))
        .status()?;
    if !status.success() {
        return Err("could not write the chapters".into());
    }
    std::fs::write(chapters.join("GX010002.MP4"), b"cut short")?;
    Ok(chapters)
}

/// Opens `chapters` in the Media Browser and waits for its card view.
fn show_card(screen: &mut Offscreen, studio: &Studio, chapters: &std::path::Path) -> TestResult {
    settle(screen, studio, 1)?;
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
    loop {
        {
            let mut browser = studio.runtime.media_browser.borrow_mut();
            if !browser.loading()
                && browser.directory.as_deref() != Some(chapters.canonicalize()?.as_path())
            {
                browser.open(chapters.to_path_buf());
            }
        }
        settle(screen, studio, 1)?;
        if studio.probe.borrow().card_recording.is_some() {
            return Ok(());
        }
        if std::time::Instant::now() > deadline {
            return Err("the Media Browser did not show the card".into());
        }
    }
}

/// Ingests the whole card shown in the Media Browser and checks the copy,
/// its report, the skipped file and the one undoable step.
fn check_card_ingest(
    studio: &Studio,
    folder: &std::path::Path,
    path: &std::path::Path,
    depth: usize,
) -> TestResult {
    // Ingest copies the whole card, checks it and imports from the copy.
    let card = studio
        .runtime
        .media_browser
        .borrow()
        .card
        .clone()
        .ok_or("no card")?;
    let destination = folder.join("Footage");
    std::fs::create_dir_all(&destination)?;
    studio
        .runtime
        .ingest_camera_card(&studio.ui, card, None, destination.clone())?;
    finish_card_job(studio)?;
    let feedback = studio.ui.get_feedback().to_string();
    assert!(
        feedback.starts_with(
            "Ingested GOPRO_CARD: 3 file(s) checked against the card, 1 recording(s) imported"
        ),
        "{feedback}"
    );
    assert!(
        feedback.contains("skipped incomplete: GX010002"),
        "{feedback}"
    );
    assert_eq!(studio.runtime.undo.borrow().len(), depth + 1);
    let project = prism_persistence::load(path)?;
    assert!(project.media.values().any(|asset| {
        asset
            .source_path
            .ends_with("Footage/GOPRO_CARD/Joined/GX010001.mov")
    }));
    assert!(
        destination
            .join("GOPRO_CARD/DCIM/100GOPRO/GX020001.MP4")
            .is_file()
    );
    let reports = std::fs::read_dir(destination.join("GOPRO_CARD"))?
        .filter_map(Result::ok)
        .filter(|entry| {
            entry
                .file_name()
                .to_string_lossy()
                .starts_with("Ingest report")
        })
        .count();
    assert_eq!(reports, 1);
    Ok(())
}

#[test]
#[ignore = "requires FFmpeg, FFprobe and offscreen rendering"]
fn media_browser_lists_a_camera_card_and_imports_and_ingests_it() -> TestResult {
    let studio = studio()?;
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let folder = std::env::temp_dir().join(format!("prism-card-ui-{}-{nonce}", std::process::id()));
    let chapters = write_gopro_card(&folder)?;
    let path = folder.join("Card.prism");
    *studio.runtime.project_path.borrow_mut() = Some(path.clone());
    *studio.runtime.project.borrow_mut() = Some(prism_project::Project::new("Card"));
    prism_persistence::save_atomic(&prism_project::Project::new("Card"), &path)?;
    studio.ui.set_active_workspace("EDIT".into());
    studio.ui.set_browser_tab("Media Browser".into());
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    show_card(&mut screen, &studio, &chapters)?;
    {
        let browser = studio.runtime.media_browser.borrow();
        let card = browser.card.as_ref().ok_or("no card")?;
        assert_eq!(card.name, "GOPRO_CARD");
        assert_eq!(card.recordings.len(), 2);
        assert_eq!(card.recordings[0].parts.len(), 2);
        assert!(
            !card.recordings[1].complete(),
            "the cut-short file is incomplete"
        );
    }
    let row = studio
        .probe
        .borrow()
        .card_recording
        .ok_or("no row")?
        .center();
    click(&mut screen, &studio, row.x, row.y - MENU)?;
    let import = studio
        .probe
        .borrow()
        .card_import
        .ok_or("no Import")?
        .center();
    click(&mut screen, &studio, import.x, import.y - MENU)?;
    assert!(
        studio.runtime.card_job.borrow().is_some(),
        "{}",
        studio.ui.get_feedback()
    );
    finish_card_job(&studio)?;
    assert_eq!(
        studio.ui.get_feedback().as_str(),
        "Imported 1 recording(s) from GOPRO_CARD"
    );
    let project = prism_persistence::load(&path)?;
    let media: Vec<String> = project
        .media
        .values()
        .map(|asset| asset.source_path.clone())
        .collect();
    assert_eq!(media.len(), 1);
    assert!(
        media[0].ends_with("cards/GOPRO_CARD/GX010001.mov"),
        "{media:?}"
    );
    let length = crate::native_ui::source_length(std::path::Path::new(&media[0]))?
        .ok_or("no length")?
        .as_seconds_f64();
    assert!((length - 2.0).abs() < 0.15, "joined take is {length} s");
    let depth = studio.runtime.undo.borrow().len();

    check_card_ingest(&studio, &folder, &path, depth)?;
    drop(studio);
    std::fs::remove_dir_all(folder)?;
    Ok(())
}

#[test]
fn project_manager_opens_from_the_file_menu_command_and_collects() -> TestResult {
    let studio = studio()?;
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)?
        .as_nanos();
    let folder =
        std::env::temp_dir().join(format!("prism-manager-ui-{}-{nonce}", std::process::id()));
    std::fs::create_dir_all(&folder)?;
    let path = folder.join("Kept.prism");
    *studio.runtime.project_path.borrow_mut() = Some(path.clone());
    *studio.runtime.project.borrow_mut() = Some(prism_project::Project::new("Kept"));
    studio.ui.set_active_workspace("EDIT".into());
    studio
        .runtime
        .project_manager_command("project.manager", &studio.ui)?;
    assert!(studio.runtime.manager_open.get());
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    settle(&mut screen, &studio, 2)?;
    let options = studio
        .runtime
        .manager_options
        .borrow()
        .clone()
        .ok_or("no options")?;
    assert_eq!(options.destination.as_deref(), Some(folder.as_path()));
    assert!(!options.trim && options.exclude_unused);
    studio
        .runtime
        .project_manager_command("project.manager_start", &studio.ui)?;
    assert!(!studio.runtime.manager_open.get());
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while studio.runtime.manager_job.borrow().is_some() {
        studio.runtime.poll_project_manager(&studio.ui);
        if std::time::Instant::now() > deadline {
            return Err("Project Manager took too long".into());
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    let collected = folder.join("Kept (Collected)/Kept.prism");
    assert!(collected.is_file(), "{}", studio.ui.get_feedback());
    assert!(studio.ui.get_feedback().starts_with("Collected Kept into"));
    let again = studio
        .runtime
        .project_manager_command("project.manager_start", &studio.ui);
    assert!(again.is_err_and(|error| error.contains("already exists")));
    drop(studio);
    std::fs::remove_dir_all(folder)?;
    Ok(())
}

#[test]
fn the_project_group_selects_media_switches_tabs_and_applies_effects() -> TestResult {
    let studio = studio()?;
    let commands = recorded_commands(&studio.ui);
    let selected = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&selected);
    studio
        .ui
        .on_media_selected(move |index| sink.borrow_mut().push(index));
    let seeks = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&seeks);
    studio
        .ui
        .on_seek(move |ratio| sink.borrow_mut().push(ratio));
    studio.ui.set_active_workspace("EDIT".into());
    studio.ui.set_has_project(true);
    studio.ui.set_media_count(1);
    studio
        .ui
        .set_media_cards(toolkit::list(vec![crate::native_ui::MediaCard {
            index: 0,
            name: "interview.mp4".into(),
            uses: 2,
            ..Default::default()
        }]));
    studio
        .ui
        .set_timeline_markers(toolkit::list(vec![crate::native_ui::TimelineMarkerItem {
            label: "Intro".into(),
            ratio: 0.25,
            timecode: "00:00:01:00".into(),
            ..Default::default()
        }]));
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    let image = settle(&mut screen, &studio, 3)?;
    snapshot(&image, "PROJECT");

    click(&mut screen, &studio, 150.0, 479.0)?;
    assert_eq!(selected.borrow().as_slice(), [0]);
    assert_eq!(studio.ui.get_focused_panel().as_str(), "lower");

    // The project toolbar switches between rows and thumbnail cards.
    click(&mut screen, &studio, 340.0, 433.0)?;
    settle(&mut screen, &studio, 2)?;
    let card = studio.probe.borrow().media_rows[0];
    assert!(card.height() > 100.0);
    studio.ui.set_selected_media_index(-1);
    click(&mut screen, &studio, card.center().x, card.center().y)?;
    assert_eq!(selected.borrow().as_slice(), [0, 0]);
    click(&mut screen, &studio, 100.0, 455.0)?;
    settle(&mut screen, &studio, 2)?;
    assert!((studio.probe.borrow().media_rows[0].height() - 116.0).abs() < 0.01);
    click(&mut screen, &studio, 340.0, 433.0)?;
    settle(&mut screen, &studio, 2)?;
    let card = studio.probe.borrow().media_rows[0];
    assert!((card.height() - 116.0).abs() < 0.01);
    let from = card.center();
    drag(
        &mut screen,
        &studio,
        (from.x, from.y),
        (from.x + 30.0, from.y + 20.0),
    )?;
    settle(&mut screen, &studio, 2)?;
    let moved = studio.probe.borrow().media_rows[0];
    assert!((moved.left() - card.left() - 30.0).abs() < 0.01);
    assert!((moved.top() - card.top() - 20.0).abs() < 0.01);
    click(&mut screen, &studio, 340.0, 433.0)?;
    settle(&mut screen, &studio, 2)?;
    assert!((studio.probe.borrow().media_rows[0].height() - 28.0).abs() < 0.01);

    click(&mut screen, &studio, 160.0, 394.0)?;
    assert_eq!(studio.ui.get_browser_tab().as_str(), "Markers");
    click(&mut screen, &studio, 150.0, 501.0)?; // Below the search and filter rows.
    assert_eq!(seeks.borrow().as_slice(), [0.25]);
    assert_eq!(studio.ui.get_selected_marker_index(), 0);

    // With Markers in front, Media shrinks: Effects is the fifth tab, after Text.
    click(&mut screen, &studio, 286.0, 394.0)?;
    assert_eq!(studio.ui.get_browser_tab().as_str(), "Effects");
    let catalog = super::super::effects_ui::catalog_items("");
    studio.ui.set_effect_catalog(toolkit::list(catalog));
    // Wait out egui's triple-click window after the tab click.
    settle(&mut screen, &studio, 40)?;
    click(&mut screen, &studio, 150.0, 491.0)?;
    click(&mut screen, &studio, 150.0, 491.0)?;
    assert_eq!(studio.ui.get_selected_effect(), 0);
    assert_eq!(
        commands.borrow().last().map(String::as_str),
        Some("effect.apply.0")
    );
    apply_audio_effect_from_browser(&mut screen, &studio)?;
    assert_eq!(
        commands.borrow().last().map(String::as_str),
        Some("effect.apply.100")
    );
    apply_dissolve_from_effects_browser(&mut screen, &studio)?;
    assert_eq!(
        commands.borrow().last().map(String::as_str),
        Some("timeline.transition.dissolve")
    );
    apply_preset_from_browser(&mut screen, &studio)?;
    assert_eq!(
        commands.borrow().last().map(String::as_str),
        Some("effect.preset.open")
    );
    Ok(())
}

fn apply_preset_from_browser(screen: &mut Offscreen, studio: &Studio) -> TestResult {
    let presets = studio
        .probe
        .borrow()
        .effect_presets_tab
        .ok_or("missing Presets tab")?
        .center();
    click(screen, studio, presets.x, presets.y - MENU)?;
    let apply = studio
        .probe
        .borrow()
        .effect_preset_apply
        .ok_or("missing Apply Preset")?
        .center();
    click(screen, studio, apply.x, apply.y - MENU)?;
    Ok(())
}

fn apply_audio_effect_from_browser(screen: &mut Offscreen, studio: &Studio) -> TestResult {
    let tab = studio
        .probe
        .borrow()
        .audio_effects_tab
        .ok_or("missing audio effects tab")?
        .center();
    click(screen, studio, tab.x, tab.y - MENU)?;
    assert_eq!(studio.ui.get_selected_effect(), -1);
    // The audio row occupies the same slot as the earlier video effect.
    settle(screen, studio, 40)?;
    click(screen, studio, 150.0, 491.0)?;
    click(screen, studio, 150.0, 491.0)?;
    assert_eq!(studio.ui.get_selected_effect(), 100);
    Ok(())
}

fn apply_dissolve_from_effects_browser(screen: &mut Offscreen, studio: &Studio) -> TestResult {
    studio.ui.set_selected_has_next(true);
    let tab = studio
        .probe
        .borrow()
        .video_transitions_tab
        .ok_or("missing transitions tab")?
        .center();
    click(screen, studio, tab.x, tab.y - MENU)?;
    let apply = studio
        .probe
        .borrow()
        .dissolve_apply
        .ok_or("missing dissolve action")?
        .center();
    click(screen, studio, apply.x, apply.y - MENU)?;
    Ok(())
}

/// A recorded `clip-adjusted` call: clip, delta, mode, pixels per ratio.
type Adjust = (i32, f32, String, f32);

#[test]
#[allow(clippy::too_many_lines)]
fn the_timeline_selects_moves_and_drops_with_real_pointer_gestures() -> TestResult {
    let studio = studio()?;
    let adjusted: Rc<RefCell<Vec<Adjust>>> = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&adjusted);
    studio
        .ui
        .on_clip_adjusted(move |index, delta, mode: SharedString, scale| {
            sink.borrow_mut()
                .push((index, delta, mode.to_string(), scale));
        });
    let seeks = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&seeks);
    studio
        .ui
        .on_seek(move |ratio| sink.borrow_mut().push(ratio));
    let picked = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&picked);
    studio
        .ui
        .on_clip_selected(move |index| sink.borrow_mut().push(index));
    let tracks = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&tracks);
    studio
        .ui
        .on_track_action(move |index, action: SharedString| {
            sink.borrow_mut().push((index, action.to_string()));
        });
    let drops = Rc::new(RefCell::new(Vec::new()));
    let sink = Rc::clone(&drops);
    studio
        .ui
        .on_media_dropped(move |media, ratio, row| sink.borrow_mut().push((media, ratio, row)));

    studio.ui.set_active_workspace("EDIT".into());
    studio.ui.set_has_project(true);
    studio.ui.set_clip_count(2);
    studio.ui.set_tracks(toolkit::list(vec![
        crate::native_ui::TrackItem {
            name: "V1".into(),
            display_row: 0,
            visible: true,
            sync_locked: true,
            ..Default::default()
        },
        crate::native_ui::TrackItem {
            name: "A1".into(),
            display_row: 1,
            audio: true,
            sync_locked: true,
            level: 0.6,
            ..Default::default()
        },
    ]));
    studio.ui.set_video_track_count(1);
    studio.ui.set_timeline_clips(toolkit::list(vec![
        crate::native_ui::TimelineClipItem {
            name: "interview.mp4".into(),
            start_ratio: 0.1,
            width_ratio: 0.4,
            row: 0,
            ..Default::default()
        },
        crate::native_ui::TimelineClipItem {
            name: "interview.mp4".into(),
            start_ratio: 0.1,
            width_ratio: 0.4,
            row: 1,
            audio: true,
            waveform: toolkit::list(vec![0.2, 0.8, 0.5, 0.9]),
            ..Default::default()
        },
    ]));
    studio.ui.set_media_count(1);
    studio
        .ui
        .set_media_cards(toolkit::list(vec![crate::native_ui::MediaCard {
            index: 0,
            name: "broll.mp4".into(),
            ..Default::default()
        }]));
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    let image = settle(&mut screen, &studio, 3)?;
    snapshot(&image, "TIMELINE");
    assert_eq!(
        pixel(&image, 800.0, 485.0),
        egui::Color32::from_rgb(0x4f, 0x43, 0x6a),
        "the V1 clip"
    );

    // Click a clip: it is selected and the playhead moves into it.
    click(&mut screen, &studio, 800.0, 475.0)?;
    assert_eq!(picked.borrow().as_slice(), [0]);
    assert_eq!(studio.ui.get_selected_clip_index(), 0);
    let seek = seeks.borrow().last().copied().unwrap_or(-1.0);
    assert!(seek > 0.1 && seek < 0.5, "{seek}");

    // Drag it right with the Selection tool: a move by the dragged ratio.
    studio.ui.set_active_tool("V".into());
    drag(&mut screen, &studio, (800.0, 475.0), (900.0, 475.0))?;
    let (index, delta, mode, _) = adjusted.borrow().last().cloned().ok_or("no adjustment")?;
    assert_eq!((index, mode.as_str()), (0, "move"));
    assert!((delta - 100.0 / 315.8 * 0.4).abs() < 0.01, "{delta}");

    // An empty lane click seeks; the Razor tool is picked from the strip.
    click(&mut screen, &studio, 1200.0, 475.0)?;
    let seek = seeks.borrow().last().copied().unwrap_or(-1.0);
    assert!((seek - (1200.0 - 559.4) / 824.6).abs() < 0.01, "{seek}");
    click(&mut screen, &studio, 396.0, 553.0)?;
    assert_eq!(studio.ui.get_active_tool().as_str(), "C");

    // A1's mute toggle.
    click(&mut screen, &studio, 492.0, 514.0)?;
    assert_eq!(
        tracks.borrow().last().cloned(),
        Some((1, "mute".to_owned()))
    );

    // Drag media from the Project panel onto V1 at a time.
    drag(&mut screen, &studio, (150.0, 479.0), (1200.0, 475.0))?;
    let (media, ratio, row) = drops.borrow().last().copied().ok_or("nothing dropped")?;
    assert_eq!((media, row), (0, 0));
    assert!((ratio - (1200.0 - 559.4) / 824.6).abs() < 0.01, "{ratio}");
    assert_eq!(studio.ui.get_dragging_media(), -1);

    let commands = recorded_commands(&studio.ui);
    studio.ui.set_browser_tab("Effects".into());
    studio
        .ui
        .set_effect_catalog(toolkit::list(super::super::effects_ui::catalog_items("")));
    settle(&mut screen, &studio, 2)?;
    drag(&mut screen, &studio, (150.0, 491.0), (800.0, 475.0))?;
    assert_eq!(commands.borrow().as_slice(), ["effect.drop.0.0"]);
    let tab = studio
        .probe
        .borrow()
        .effect_presets_tab
        .ok_or("missing Presets tab")?
        .center();
    click(&mut screen, &studio, tab.x, tab.y - MENU)?;
    let preset = studio
        .probe
        .borrow()
        .video_preset_row
        .ok_or("missing video preset")?
        .center();
    let from = (preset.x, preset.y - MENU);
    drag(&mut screen, &studio, from, (800.0, 514.0))?;
    assert_eq!(commands.borrow().as_slice(), ["effect.drop.0.0"]);
    drag(&mut screen, &studio, from, (800.0, 475.0))?;
    assert_eq!(
        commands.borrow().last().map(String::as_str),
        Some("effect.preset.drop.0.contrast_mono")
    );
    Ok(())
}

#[test]
fn the_menu_bar_opens_menus_and_runs_their_commands() -> TestResult {
    let studio = studio()?;
    let commands = recorded_commands(&studio.ui);
    studio.ui.set_has_project(true);
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    settle(&mut screen, &studio, 2)?;
    // The menu bar is above the test origin. File › Import….
    click(&mut screen, &studio, 20.0, -MENU / 2.0)?;
    let image = settle(&mut screen, &studio, 2)?;
    snapshot(&image, "MENU_FILE");
    click(&mut screen, &studio, 60.0, 178.5 - MENU)?;
    assert_eq!(commands.borrow().as_slice(), ["project.import_media"]);
    // View, with Safe Margins ticked.
    studio.ui.set_show_safe_guides(true);
    click(&mut screen, &studio, 312.0, -MENU / 2.0)?;
    let image = settle(&mut screen, &studio, 2)?;
    snapshot(&image, "MENU_VIEW");
    Ok(())
}

#[test]
fn a_marker_colour_swatch_colours_the_selected_marker() -> TestResult {
    let studio = studio()?;
    let commands = recorded_commands(&studio.ui);
    studio.ui.set_active_workspace("EDIT".into());
    studio.ui.set_browser_tab("Markers".into());
    studio
        .ui
        .set_timeline_markers(toolkit::list(vec![crate::native_ui::TimelineMarkerItem {
            label: "Intro".into(),
            ratio: 0.25,
            timecode: "00:00:01:00".into(),
            color: crate::native_ui::marker_colors_ui::marker_rgb(
                prism_project::MarkerColor::Amber,
            ),
            ..Default::default()
        }]));
    studio.ui.set_selected_marker_index(0);
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    let image = settle(&mut screen, &studio, 3)?;
    snapshot(&image, "MARKER_COLOURS");
    // The swatch row sits above the Markers footer; Green is the seventh.
    click(&mut screen, &studio, 212.0, 826.0 - MENU)?;
    assert_eq!(commands.borrow().as_slice(), ["marker.color.6"]);
    Ok(())
}

#[test]
fn the_timecode_panel_shows_program_and_source_timecodes() -> TestResult {
    let studio = studio()?;
    studio.ui.set_active_workspace("EDIT".into());
    studio.ui.set_inspector_open(true);
    studio.ui.set_inspector_tab("Timecode".into());
    studio.ui.set_timecode("00:00:12:05".into());
    studio.ui.set_sequence_in_label("00:00:02:00".into());
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    let image = settle(&mut screen, &studio, 3)?;
    snapshot(&image, "TIMECODE");
    // The large Program timecode is drawn in the accent text colour.
    let accent = image
        .pixels
        .iter()
        .filter(|pixel| **pixel == theme::ACCENT_TEXT)
        .count();
    assert!(accent > 500, "{accent} accent pixels");
    Ok(())
}

#[test]
fn the_text_panel_lists_titles_and_captions_and_selects_on_click() -> TestResult {
    let studio = studio()?;
    let commands = recorded_commands(&studio.ui);
    studio.ui.set_active_workspace("EDIT".into());
    studio.ui.set_has_project(true);
    studio.ui.set_browser_tab("Text".into());
    let item = |kind: &str, text: &str, timecode: &str| crate::native_ui::TextItem {
        kind: kind.into(),
        text: text.into(),
        timecode: timecode.into(),
        ratio: 0.0,
    };
    studio.ui.set_text_items(toolkit::list(vec![
        item("Title", "Chapter one", "00:00:00:00"),
        item("Caption", "Welcome to the show", "00:00:00:15"),
    ]));
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    let image = settle(&mut screen, &studio, 3)?;
    snapshot(&image, "TEXT_PANEL");
    // The second line, under the search and replace rows.
    click(
        &mut screen,
        &studio,
        150.0,
        409.0 + 30.0 + 70.0 + 30.0 + 15.0,
    )?;
    assert_eq!(studio.ui.get_selected_text(), 1);
    assert_eq!(commands.borrow().as_slice(), ["text.select"]);
    settle(&mut screen, &studio, 2)?;
    let (editor, apply) = studio
        .probe
        .borrow()
        .text_editor
        .ok_or("missing Text editor")?;
    click(
        &mut screen,
        &studio,
        editor.left() + 8.0,
        editor.top() + 8.0 - MENU,
    )?;
    screen.frame(
        vec![
            egui::Event::Text("First".into()),
            key(egui::Key::Enter),
            egui::Event::Text("Second".into()),
        ],
        |ui| studio.draw(ui),
    )?;
    assert_eq!(studio.ui.get_text_edit().as_str(), "First\nSecond");
    assert_eq!(commands.borrow().as_slice(), ["text.select"]);
    click(
        &mut screen,
        &studio,
        apply.center().x,
        apply.center().y - MENU,
    )?;
    assert_eq!(commands.borrow().as_slice(), ["text.select", "text.apply"]);
    let import = studio
        .probe
        .borrow()
        .text_import
        .ok_or("missing Import Transcript")?;
    click(
        &mut screen,
        &studio,
        import.center().x,
        import.center().y - MENU,
    )?;
    assert_eq!(
        commands.borrow().as_slice(),
        ["text.select", "text.apply", "caption.import_captions"]
    );
    let mark = studio
        .probe
        .borrow()
        .text_mark_range
        .ok_or("missing Mark Range")?;
    click(
        &mut screen,
        &studio,
        mark.center().x,
        mark.center().y - MENU,
    )?;
    assert_eq!(
        commands.borrow().last().map(String::as_str),
        Some("text.mark_range")
    );
    Ok(())
}

#[test]
fn the_colour_panel_drags_a_wheel_a_curve_and_a_slider() -> TestResult {
    let studio = studio()?;
    let commands = recorded_commands(&studio.ui);
    studio.ui.set_active_workspace("EDIT".into());
    studio.ui.set_inspector_open(true);
    studio.ui.set_inspector_tab("Colour".into());
    studio.ui.set_monitor_height(1100.0);
    studio.ui.set_colour_clip(true);
    studio.ui.set_colour_basic(toolkit::list(vec![0.0_f32; 5]));
    studio.ui.set_colour_tone(toolkit::list(vec![0.0_f32; 4]));
    studio
        .ui
        .set_colour_curves(toolkit::list(prism_project::IDENTITY_CURVE.repeat(4)));
    studio.ui.set_colour_wheels(toolkit::list(vec![0.0_f32; 9]));
    let mut screen = Offscreen::new(1440, 1500, 2.0)?;
    let image = settle(&mut screen, &studio, 3)?;
    snapshot(&image, "COLOUR_PANEL");
    let values = |command: &str, prefix: &str| -> Vec<(usize, f32)> {
        command
            .strip_prefix(prefix)
            .unwrap_or_default()
            .split(',')
            .filter_map(|pair| {
                let (index, value) = pair.split_once('=')?;
                Some((index.parse().ok()?, value.parse().ok()?))
            })
            .collect()
    };
    // Shadows: from the centre toward blue (240 degrees), 40% of the radius.
    drag(&mut screen, &studio, (90.0, 940.0), (75.0, 966.0))?;
    let last = commands.borrow().last().cloned().unwrap_or_default();
    let wheel = values(&last, "colour.set.wheels.");
    assert_eq!(wheel.len(), 2, "{last}");
    assert!((wheel[0].1 - 240.0).abs() < 2.0, "{last}");
    assert!((wheel[1].1 - 0.4).abs() < 0.03, "{last}");
    // The Master curve's middle point, dragged up a fifth of the graph.
    drag(&mut screen, &studio, (135.0, 703.0), (135.0, 655.0))?;
    let last = commands.borrow().last().cloned().unwrap_or_default();
    let curve = values(&last, "colour.set.curves.");
    assert_eq!(curve.len(), 1, "{last}");
    assert_eq!(curve[0].0, 2, "{last}");
    assert!((curve[0].1 - 0.7).abs() < 0.01, "{last}");
    // A click on Exposure's track sets it there: three quarters is +2 stops.
    click(&mut screen, &studio, 517.0, 221.0)?;
    let last = commands.borrow().last().cloned().unwrap_or_default();
    let exposure = values(&last, "colour.set.basic.");
    assert_eq!(exposure.len(), 1, "{last}");
    assert!((exposure[0].1 - 2.0).abs() < 0.03, "{last}");
    // Tone's Shadows slider: three quarters along is +0.5.
    click(&mut screen, &studio, 517.0, 437.0)?;
    let last = commands.borrow().last().cloned().unwrap_or_default();
    let shadows = values(&last, "colour.set.tone.");
    assert_eq!(shadows.len(), 1, "{last}");
    assert_eq!(shadows[0].0, 1, "{last}");
    assert!((shadows[0].1 - 0.5).abs() < 0.03, "{last}");
    assert_eq!(commands.borrow().len(), 4, "one command per gesture");
    // Reset is one click.
    click(&mut screen, &studio, 678.0, 847.0)?;
    assert_eq!(
        commands.borrow().last().map(String::as_str),
        Some("colour.reset.wheels")
    );
    // The LUT row offers Choose; with a missing LUT, Relink and Remove too.
    click(&mut screen, &studio, 664.0, 153.0)?;
    assert_eq!(
        commands.borrow().last().map(String::as_str),
        Some("colour.lut.choose")
    );
    studio.ui.set_colour_lut("film.cube".into());
    studio.ui.set_colour_lut_missing(true);
    settle(&mut screen, &studio, 2)?;
    click(&mut screen, &studio, 574.0, 153.0)?;
    assert_eq!(
        commands.borrow().last().map(String::as_str),
        Some("colour.lut.relink")
    );
    Ok(())
}

#[path = "sound_tests.rs"]
mod sound;

#[path = "colour_pick_tests.rs"]
mod colour_pick;

#[path = "own_presets_tests.rs"]
mod own_presets;

#[test]
fn the_interface_switches_to_french_for_sight_and_screen_readers() -> TestResult {
    use crate::i18n::{Language, set_language};
    let studio = studio()?;
    studio.ui.set_has_project(true);
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    screen.enable_accessibility();
    settle(&mut screen, &studio, 2)?;
    let names = screen.accessible_names();
    assert!(
        ["File", "Edit", "View"]
            .iter()
            .all(|menu| names.iter().any(|name| name == menu)),
        "{names:?}"
    );
    set_language(Language::French);
    settle(&mut screen, &studio, 2)?;
    let names = screen.accessible_names();
    for menu in [
        "Fichier",
        "Édition",
        "Séquence",
        "Affichage",
        "Fenêtre",
        "Aide",
    ] {
        assert!(names.iter().any(|name| name == menu), "{menu} in {names:?}");
    }
    assert!(
        !names.iter().any(|name| name == "File"),
        "no English menu is left: {names:?}"
    );
    for english in ["Colour", "Export", "New project", "Import footage"] {
        assert!(
            !names.iter().any(|name| name == english),
            "{english} in {names:?}"
        );
    }
    // View › Langue lists both languages, each in its own name. French
    // titles are wider, so find Affichage where the screen reader says it is.
    let view = screen
        .accessible_centre("Affichage")
        .ok_or("no Affichage menu")?;
    click(&mut screen, &studio, view.x, view.y - MENU)?;
    let image = settle(&mut screen, &studio, 2)?;
    snapshot(&image, "MENU_VIEW_FRENCH");
    let names = screen.accessible_names();
    assert!(
        names.iter().any(|name| name.starts_with("Langue")),
        "{names:?}"
    );
    assert!(
        names.iter().any(|name| name.contains("Conformer"))
            || names.iter().any(|name| name.contains("Marges de sécurité")),
        "{names:?}"
    );
    set_language(Language::English);
    Ok(())
}

#[test]
fn the_project_and_browser_panels_read_in_french() -> TestResult {
    use crate::i18n::{Language, set_language};
    let studio = studio()?;
    studio.ui.set_has_project(true);
    studio.ui.set_project_name("Court".into());
    studio.ui.set_active_workspace("EDIT".into());
    studio.ui.set_browser_tab("Markers".into());
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    screen.enable_accessibility();
    set_language(Language::French);
    let image = settle(&mut screen, &studio, 2)?;
    snapshot(&image, "PANELS_FRENCH");
    let names = screen.accessible_names();
    set_language(Language::English);
    for french in ["Projet : Court", "Repères", "Infos", "Métadonnées"] {
        assert!(
            names.iter().any(|name| name == french),
            "{french} in {names:?}"
        );
    }
    for english in ["Project: Court", "Markers", "Metadata"] {
        assert!(
            !names.iter().any(|name| name == english),
            "{english} in {names:?}"
        );
    }
    Ok(())
}

#[test]
fn effect_controls_read_in_french() -> TestResult {
    use crate::i18n::{Language, set_language};
    let studio = studio()?;
    studio.ui.set_active_workspace("EDIT".into());
    studio.ui.set_inspector_open(true);
    studio.ui.set_inspector_tab("Properties".into());
    studio.ui.set_inspector_section("Clip".into());
    studio.ui.set_selected_clip_index(0);
    studio.ui.set_inspector_name("interview.mp4".into());
    studio.ui.set_inspector_track("V1".into());
    studio
        .ui
        .set_clip_effects(toolkit::list(vec![crate::native_ui::EffectItem {
            name: "Gaussian Blur".into(),
            enabled: true,
            params: toolkit::list(vec![crate::native_ui::EffectParam {
                label: "Radius".into(),
                value: "10".into(),
            }]),
            ..Default::default()
        }]));
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    screen.enable_accessibility();
    set_language(Language::French);
    let image = settle(&mut screen, &studio, 3);
    let names = screen.accessible_names();
    set_language(Language::English);
    snapshot(&image?, "EFFECT_CONTROLS_FRENCH");
    for french in ["Flou gaussien", "Titre"] {
        assert!(
            names.iter().any(|name| name == french),
            "{french} in {names:?}"
        );
    }
    for english in ["Gaussian Blur", "Title"] {
        assert!(
            !names.iter().any(|name| name == english),
            "{english} in {names:?}"
        );
    }
    Ok(())
}

#[test]
fn export_reads_in_french() -> TestResult {
    use crate::i18n::{Language, set_language};
    let studio = studio()?;
    studio.ui.set_active_workspace("EXPORT".into());
    studio.ui.set_can_export(true);
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    screen.enable_accessibility();
    set_language(Language::French);
    let image = settle(&mut screen, &studio, 3);
    let names = screen.accessible_names();
    set_language(Language::English);
    snapshot(&image?, "EXPORT_FRENCH");
    for french in ["Exporter", "Carré", "Diffusion −23"] {
        assert!(
            names.iter().any(|name| name == french),
            "{french} in {names:?}"
        );
    }
    for english in ["Export", "Square", "Broadcast −23"] {
        assert!(
            !names.iter().any(|name| name == english),
            "{english} in {names:?}"
        );
    }
    Ok(())
}

/// One frame with `events`, run as the window runs it: keys, then drawing.
fn frame_with_keys(
    screen: &mut Offscreen,
    studio: &Studio,
    events: Vec<egui::Event>,
) -> TestResult<egui::ColorImage> {
    Ok(screen.frame(events, |ui| {
        studio.keyboard(ui.ctx());
        studio.draw(ui);
    })?)
}

#[test]
fn tab_reaches_home_with_a_visible_ring_and_return_presses() -> TestResult {
    let studio = studio()?;
    let commands = recorded_commands(&studio.ui);
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    screen.enable_accessibility();
    settle(&mut screen, &studio, 2)?;
    let mut visited = Vec::new();
    let mut image = None;
    for _ in 0..40 {
        let shown = frame_with_keys(&mut screen, &studio, vec![key(egui::Key::Tab)])?;
        let shown = frame_with_keys(&mut screen, &studio, Vec::new()).unwrap_or(shown);
        let name = screen.focused_name().unwrap_or_default();
        visited.push(name.clone());
        if name == "New project" {
            image = Some(shown);
            break;
        }
    }
    let image = image.ok_or_else(|| format!("Tab never reached New project: {visited:?}"))?;
    snapshot(&image, "HOME_FOCUS");
    // The ring sits on the tile's edge.
    let tile = screen
        .accessible_centre("New project")
        .ok_or("no New project tile")?;
    let ring = (0u8..40)
        .map(|dy| pixel(&image, tile.x, tile.y - MENU - 20.0 - f32::from(dy)))
        .any(|colour| colour == theme::ACCENT_TEXT);
    assert!(ring, "no focus ring above the tile");
    assert!(commands.borrow().is_empty(), "{:?}", commands.borrow());
    frame_with_keys(&mut screen, &studio, vec![key(egui::Key::Enter)])?;
    frame_with_keys(&mut screen, &studio, Vec::new())?;
    assert_eq!(commands.borrow().as_slice(), ["project.new"]);
    Ok(())
}

/// A key press with `modifiers`.
fn key_with(key: egui::Key, modifiers: egui::Modifiers) -> egui::Event {
    egui::Event::Key {
        key,
        physical_key: None,
        pressed: true,
        repeat: false,
        modifiers,
    }
}

#[test]
fn arrow_keys_change_a_focused_colour_slider_wheel_and_curve() -> TestResult {
    let studio = studio()?;
    let commands = recorded_commands(&studio.ui);
    studio.ui.set_active_workspace("EDIT".into());
    studio.ui.set_inspector_open(true);
    studio.ui.set_inspector_tab("Colour".into());
    studio.ui.set_monitor_height(1100.0);
    studio.ui.set_colour_clip(true);
    studio.ui.set_colour_basic(toolkit::list(vec![0.0_f32; 5]));
    studio.ui.set_colour_tone(toolkit::list(vec![0.0_f32; 4]));
    studio
        .ui
        .set_colour_curves(toolkit::list(prism_project::IDENTITY_CURVE.repeat(4)));
    studio.ui.set_colour_wheels(toolkit::list(vec![0.0_f32; 9]));
    let mut screen = Offscreen::new(1440, 1500, 2.0)?;
    screen.enable_accessibility();
    settle(&mut screen, &studio, 3)?;
    let mut press = |name: &str, keys: Vec<egui::Event>| -> TestResult<Vec<String>> {
        let focus = screen.focus_request(name).ok_or(format!("no {name}"))?;
        frame_with_keys(&mut screen, &studio, vec![focus])?;
        frame_with_keys(&mut screen, &studio, Vec::new())?;
        assert_eq!(screen.focused_name().as_deref(), Some(name));
        let before = commands.borrow().len();
        for event in keys {
            frame_with_keys(&mut screen, &studio, vec![event])?;
        }
        frame_with_keys(&mut screen, &studio, Vec::new())?;
        Ok(commands.borrow().get(before..).unwrap_or_default().to_vec())
    };
    // Exposure runs from -4 to 4: a press is a hundredth of that, ten with
    // Shift, and the arrows keep the focus.
    let sent = press(
        "Exposure",
        vec![
            key(egui::Key::ArrowRight),
            key_with(egui::Key::ArrowUp, egui::Modifiers::SHIFT),
        ],
    )?;
    assert_eq!(
        sent,
        ["colour.set.basic.0=0.0800", "colour.set.basic.0=0.8000"],
        "{sent:?}"
    );
    // Home puts it back to neutral and does not reach the timeline.
    studio
        .ui
        .set_colour_basic(toolkit::list(vec![0.5, 0.0, 0.0, 0.0, 0.0]));
    let sent = press("Exposure", vec![key(egui::Key::Home)])?;
    assert_eq!(sent, ["colour.set.basic.0=0.0000"], "{sent:?}");
    // A wheel's puck moves toward the arrow.
    let sent = press("Midtones", vec![key(egui::Key::ArrowUp)])?;
    assert_eq!(sent, ["colour.set.wheels.2=90.0000,3=0.0100"], "{sent:?}");
    // On the curve, Right picks the next point and Up raises it.
    let sent = press(
        "Curves",
        vec![key(egui::Key::ArrowRight), key(egui::Key::ArrowUp)],
    )?;
    assert_eq!(sent, ["colour.set.curves.3=0.7600"], "{sent:?}");
    Ok(())
}

#[test]
fn arrow_keys_ride_a_focused_mixer_fader() -> TestResult {
    let studio = studio()?;
    let actions = Rc::new(RefCell::new(Vec::new()));
    let sink = actions.clone();
    studio.ui.on_mixer_action(move |row, action, value| {
        sink.borrow_mut()
            .push((row, action.to_string(), value.to_string()));
    });
    studio.ui.set_active_workspace("EDIT".into());
    studio.ui.set_inspector_open(true);
    studio.ui.set_inspector_tab("Mixer".into());
    studio
        .ui
        .set_mixer_tracks(toolkit::list(vec![crate::native_ui::MixerTrackItem {
            name: "A1".into(),
            gain_db: "-6.0".into(),
            pan: "C".into(),
            ..Default::default()
        }]));
    studio.ui.set_master_gain_db("0.0".into());
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    screen.enable_accessibility();
    settle(&mut screen, &studio, 3)?;
    let focus = screen.focus_request("A1 fader").ok_or("no A1 fader")?;
    frame_with_keys(&mut screen, &studio, vec![focus])?;
    frame_with_keys(&mut screen, &studio, Vec::new())?;
    assert_eq!(screen.focused_name().as_deref(), Some("A1 fader"));
    for event in [
        key(egui::Key::ArrowUp),
        key_with(egui::Key::ArrowDown, egui::Modifiers::SHIFT),
        key(egui::Key::Home),
    ] {
        frame_with_keys(&mut screen, &studio, vec![event])?;
    }
    frame_with_keys(&mut screen, &studio, Vec::new())?;
    assert_eq!(
        actions.borrow().as_slice(),
        [
            (0, "gain".to_owned(), "-5.0".to_owned()),
            (0, "gain".to_owned(), "-16.0".to_owned()),
            (0, "gain".to_owned(), "0.0".to_owned()),
        ]
    );
    assert_eq!(screen.focused_name().as_deref(), Some("A1 fader"));
    Ok(())
}

#[test]
fn view_high_contrast_brightens_secondary_text_and_lines() -> TestResult {
    let studio = studio()?;
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    screen.enable_accessibility();
    settle(&mut screen, &studio, 2)?;
    let dim = theme::text_dim();
    let view = screen.accessible_centre("View").ok_or("no View menu")?;
    click(&mut screen, &studio, view.x, view.y - MENU)?;
    settle(&mut screen, &studio, 2)?;
    let item = screen
        .accessible_names()
        .into_iter()
        .find(|name| name.contains("High Contrast"))
        .ok_or("no High Contrast item")?;
    let at = screen.accessible_centre(&item).ok_or("no item bounds")?;
    click(&mut screen, &studio, at.x, at.y - MENU)?;
    settle(&mut screen, &studio, 2)?;
    assert!(crate::contrast::high_contrast());
    assert_ne!(theme::text_dim(), dim, "secondary text is brighter");
    assert_eq!(
        screen
            .ctx
            .style_of(egui::Theme::Dark)
            .visuals
            .widgets
            .noninteractive
            .bg_stroke
            .color,
        theme::divider(),
        "egui's own lines follow"
    );
    crate::contrast::set_high_contrast(false);
    Ok(())
}

#[test]
fn every_control_a_pointer_can_click_has_a_screen_reader_name() -> TestResult {
    let studio = studio()?;
    studio.ui.set_has_project(true);
    studio.ui.set_clip_count(1);
    studio.ui.set_tracks(toolkit::list(vec![
        crate::native_ui::TrackItem {
            name: "V1".into(),
            visible: true,
            ..Default::default()
        },
        crate::native_ui::TrackItem {
            name: "A1".into(),
            display_row: 1,
            audio: true,
            ..Default::default()
        },
    ]));
    studio.ui.set_video_track_count(1);
    studio
        .ui
        .set_timeline_clips(toolkit::list(vec![crate::native_ui::TimelineClipItem {
            name: "interview.mp4".into(),
            start_ratio: 0.1,
            width_ratio: 0.4,
            row: 0,
            ..Default::default()
        }]));
    studio.ui.set_media_count(1);
    studio
        .ui
        .set_media_cards(toolkit::list(vec![crate::native_ui::MediaCard {
            index: 0,
            name: "interview.mp4".into(),
            ..Default::default()
        }]));
    studio.ui.set_inspector_open(true);
    let mut screen = Offscreen::new(1440, 900, 2.0)?;
    screen.enable_accessibility();
    for workspace in ["HOME", "IMPORT", "EDIT", "COLOUR", "EXPORT"] {
        studio.ui.set_active_workspace(workspace.into());
        studio.ui.set_source_ready(true);
        settle(&mut screen, &studio, 3)?;
        let unnamed = screen.unnamed_controls();
        assert!(unnamed.is_empty(), "{workspace}: {unnamed:#?}");
    }
    Ok(())
}
