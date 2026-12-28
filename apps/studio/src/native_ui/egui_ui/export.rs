//! Export: destinations, the Media File settings and the preview with the
//! export controls, laid out as designed; and the status
//! line at the bottom of every screen.

use super::widgets::{Action, field, panel_bar, text_elided};
use super::{Studio, theme};
use crate::i18n::{en, tr, tr_with};
use crate::native_ui::toolkit::Model as _;
use egui::{Align2, Rect, Sense, Stroke, Ui, pos2, vec2};

/// What Render on GPU does (`docs/QUESTIONS.md`, "GPU rendering (#509)").
const GPU_EXPORT_HINT: &str = en(
    "FFmpeg decodes and encodes, and the graphics card composites. It matches the standard export within 1/255; a sequence it cannot draw yet is rendered as usual.",
);

const GAP: f32 = 3.0;
const PRESETS: [&str; 4] = ["1080p", "4K UHD", en("Vertical"), en("Square")];

/// What each export preset produces.
fn preset_detail(index: i32) -> &'static str {
    match index {
        0 => en("1920 × 1080 · 29.97 fps · 8 Mbps"),
        1 => en("3840 × 2160 · 29.97 fps · 35 Mbps"),
        2 => en("1080 × 1920 · 29.97 fps · 8 Mbps"),
        _ => en("1080 × 1080 · 29.97 fps · 8 Mbps"),
    }
}

/// What each export format writes.
const fn format_detail(format: prism_export::ExportFormat) -> &'static str {
    use prism_export::ExportFormat;
    match format {
        ExportFormat::H264Mp4 => en("AAC audio · plays almost everywhere"),
        ExportFormat::H265Mp4 => en("AAC audio · smaller files at the same quality"),
        ExportFormat::Av1Mp4 => en("AAC audio · smallest files, for the web"),
        ExportFormat::ProRes(_) => en("24-bit PCM audio · for finishing in other editors"),
        ExportFormat::Dnxhr(_) => en("24-bit PCM audio · for Avid and broadcast finishing"),
        ExportFormat::Vp9WebM => en("Opus audio · for the web"),
        ExportFormat::Wav => en("24-bit PCM · the mix alone"),
        ExportFormat::Mp3 => en("320 kb/s · the mix alone"),
    }
}

fn text(ui: &mut Ui, text: &str, font: egui::FontId, colour: egui::Color32) {
    ui.add(egui::Label::new(egui::RichText::new(tr(text)).font(font).color(colour)).wrap());
}

fn divider(ui: &mut Ui) {
    let (line, _) = ui.allocate_exact_size(vec2(ui.available_width(), 1.0), Sense::hover());
    ui.painter().rect_filled(line, 0.0, theme::divider());
}

impl Studio {
    pub(super) fn export(&self, ui: &mut Ui) {
        let rect = ui.max_rect().shrink(GAP);
        let destinations = Rect::from_min_size(rect.min, vec2(200.0, rect.height()));
        let settings = Rect::from_min_size(
            pos2(destinations.right() + GAP, rect.top()),
            vec2(400.0, rect.height()),
        );
        let preview = Rect::from_min_max(pos2(settings.right() + GAP, rect.top()), rect.max);
        for panel in [destinations, settings, preview] {
            ui.painter().rect_filled(panel, 0.0, theme::PANEL);
        }
        self.export_destinations(ui, destinations);
        self.export_queue(ui, destinations);
        self.export_settings(ui, settings);
        self.export_preview(ui, preview);
    }

    fn export_destinations(&self, ui: &Ui, rect: Rect) {
        let painter = ui.painter();
        painter.text(
            pos2(rect.left() + 10.0, rect.top() + 21.0),
            Align2::LEFT_CENTER,
            tr("Destinations"),
            theme::font(11.0),
            theme::text_dim(),
        );
        let row = Rect::from_min_size(rect.min + vec2(10.0, 38.0), vec2(rect.width() - 20.0, 32.0));
        painter.rect_filled(row, 3.0, theme::RAISED);
        if let Some(icon) = self.icons.get(ui.ctx(), "file", 16.0) {
            painter.image(
                icon.id(),
                Rect::from_min_size(row.min + vec2(10.0, 8.0), vec2(16.0, 16.0)),
                Rect::from_min_max(pos2(0.0, 0.0), pos2(1.0, 1.0)),
                theme::ACCENT_TEXT,
            );
        }
        painter.text(
            pos2(row.left() + 34.0, row.center().y),
            Align2::LEFT_CENTER,
            tr("Media File"),
            theme::font(12.0),
            theme::TEXT_STRONG,
        );
    }

    /// The export queue under the destinations (`docs/QUESTIONS.md`,
    /// "Export queue"): each job's file, sequence and format, and status,
    /// with Remove for jobs not running.
    fn export_queue(&self, ui: &mut Ui, rect: Rect) {
        let jobs = self.ui.export_batch();
        let top = rect.top() + 86.0;
        ui.painter().text(
            pos2(rect.left() + 10.0, top),
            Align2::LEFT_CENTER,
            tr("Queue"),
            theme::font(11.0),
            theme::text_dim(),
        );
        if jobs.is_empty() {
            ui.painter().text(
                pos2(rect.left() + 10.0, top + 22.0),
                Align2::LEFT_CENTER,
                tr("Add to Queue keeps these settings as a job"),
                theme::font(10.5),
                theme::text_faint(),
            );
            return;
        }
        let mut row_top = top + 14.0;
        for (index, job) in jobs.iter().enumerate() {
            let row = Rect::from_min_size(
                pos2(rect.left() + 10.0, row_top),
                vec2(rect.width() - 20.0, 46.0),
            );
            if row.bottom() > rect.bottom() {
                break;
            }
            row_top += 50.0;
            let painter = ui.painter().clone();
            painter.rect_filled(row, 3.0, theme::RAISED);
            let text_width = row.width() - 36.0;
            text_elided(
                &painter,
                row.left() + 8.0,
                row.top() + 12.0,
                &job.name,
                theme::font(12.0),
                theme::TEXT_STRONG,
                text_width,
            );
            text_elided(
                &painter,
                row.left() + 8.0,
                row.top() + 26.0,
                &job.detail,
                theme::font(10.5),
                theme::text_dim(),
                text_width,
            );
            let colour = match job.status.as_str() {
                "Done" => theme::SUCCESS,
                "Failed" => theme::ERROR,
                "Exporting" => theme::ACCENT_TEXT,
                _ => theme::text_dim(),
            };
            let status = match job.status.as_str() {
                "Failed" if !job.why.is_empty() => tr_with("Failed: {}", &job.why),
                "Waiting" => tr(en("Waiting")).into_owned(),
                "Exporting" => tr(en("Exporting")).into_owned(),
                "Done" => tr(en("Done")).into_owned(),
                "Failed" => tr(en("Failed")).into_owned(),
                _ => tr(en("Cancelled")).into_owned(),
            };
            text_elided(
                &painter,
                row.left() + 8.0,
                row.top() + 39.0,
                &status,
                theme::font(10.5),
                colour,
                text_width,
            );
            if job.removable
                && Action::new(en("Remove from Queue"))
                    .icon_only("close")
                    .hint(tr_with("Remove {}", &job.name))
                    .quiet()
                    .show_at(
                        ui,
                        &self.icons,
                        Rect::from_min_size(
                            pos2(row.right() - 26.0, row.top() + 4.0),
                            vec2(22.0, 22.0),
                        ),
                    )
                    .clicked()
            {
                self.ui
                    .invoke_command_invoked(format!("export.batch_remove.{index}").into());
            }
        }
    }

    fn export_settings(&self, ui: &mut Ui, rect: Rect) {
        let bar = Rect::from_min_size(rect.min, vec2(rect.width(), 30.0));
        panel_bar(
            ui,
            bar,
            "Media File",
            if self.ui.get_can_export() {
                "Ready"
            } else {
                ""
            },
        );
        let body = Rect::from_min_max(pos2(rect.left(), bar.bottom()), rect.max);
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(body));
        egui::ScrollArea::vertical()
            .id_salt("export-1")
            .auto_shrink(false)
            .show(&mut ui, |ui| {
                egui::Frame::NONE.inner_margin(14.0).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 8.0;
                    self.export_settings_body(ui);
                });
            });
    }

    fn export_settings_body(&self, ui: &mut Ui) {
        let busy = self.ui.get_export_can_cancel();
        let width = ui.available_width();
        text(
            ui,
            &tr("File Name and Location"),
            theme::font(11.0),
            theme::text_dim(),
        );
        let mut output = self.ui.get_export_output().to_string();
        ui.add_enabled_ui(!busy, |ui| {
            field(
                ui,
                &self.icons,
                &mut output,
                "Choose a destination",
                false,
                width,
            );
        });
        if output != self.ui.get_export_output().as_str() {
            self.ui.set_export_output(output.into());
        }
        if Action::new("Choose…")
            .enabled(!busy)
            .size(120.0, 28.0)
            .show(ui, &self.icons)
            .clicked()
        {
            self.ui.invoke_command_invoked("export.destination".into());
        }
        ui.add_space(6.0);
        text(ui, &tr("Preset"), theme::font(11.0), theme::text_dim());
        let current = self.ui.get_export_preset_index();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            #[allow(clippy::cast_precision_loss)]
            let each = (width - 12.0) / PRESETS.len() as f32;
            for (index, label) in (0..).zip(PRESETS) {
                if Action::new(label)
                    .active(current == index)
                    .enabled(!busy)
                    .size(each, 28.0)
                    .show(ui, &self.icons)
                    .clicked()
                {
                    self.ui.set_export_preset_index(index);
                }
            }
        });
        text(ui, preset_detail(current), theme::font(12.0), theme::TEXT);
        self.export_format(ui, busy, width);
        divider(ui);
        self.export_summaries(ui);
    }

    /// Keep Transparency (`docs/QUESTIONS.md`, "Transparency in `ProRes` 4444
    /// exports (#648)"), shown only for the formats that can carry it.
    fn export_alpha(&self, ui: &mut Ui, busy: bool) {
        if !prism_export::supports_alpha(self.ui.export_format()) {
            return;
        }
        let mut alpha = self.ui.export_alpha();
        if ui
            .add_enabled(
                !busy,
                egui::Checkbox::new(&mut alpha, tr("Keep Transparency").into_owned()),
            )
            .on_hover_text(tr("What no clip covers is left clear, for compositing elsewhere. Exports with transparency render without the GPU."))
            .changed()
        {
            self.ui.set_export_alpha(alpha);
        }
    }

    /// Render on GPU (`docs/QUESTIONS.md`, "GPU rendering (#509)"), for
    /// formats with a picture; on by default, and the choice is saved
    /// (#554).
    fn export_on_gpu(&self, ui: &mut Ui, busy: bool) {
        let current = self.ui.export_format();
        if !current.is_audio_only() {
            let mut on_gpu = self.ui.export_render_on_gpu();
            if ui
                .add_enabled(
                    !busy,
                    egui::Checkbox::new(&mut on_gpu, crate::i18n::tr("Render on GPU").into_owned()),
                )
                .on_hover_text(crate::i18n::tr(GPU_EXPORT_HINT))
                .changed()
            {
                crate::native_ui::preferences::set_export_on_gpu(&self.ui, on_gpu);
            }
        }
    }

    /// The Format menu (`docs/QUESTIONS.md`, "Export formats"). Choosing a
    /// format gives the destination that format's extension.
    fn export_format(&self, ui: &mut Ui, busy: bool, width: f32) {
        text(ui, &tr("Format"), theme::font(11.0), theme::text_dim());
        let current = self.ui.export_format();
        let mut chosen = current;
        ui.add_enabled_ui(!busy, |ui| {
            // Every format shows at once, without scrolling.
            egui::ComboBox::from_id_salt("export-format")
                .width(width)
                .height(f32::INFINITY)
                .selected_text(current.label())
                .show_ui(ui, |ui| {
                    for format in prism_export::ExportFormat::ALL {
                        ui.selectable_value(&mut chosen, format, format.label());
                    }
                });
        });
        text(ui, format_detail(current), theme::font(12.0), theme::TEXT);
        if chosen == current {
            return;
        }
        let index = prism_export::ExportFormat::ALL
            .iter()
            .position(|format| *format == chosen)
            .and_then(|index| i32::try_from(index).ok())
            .unwrap_or(0);
        self.ui.set_export_format_index(index);
        let output = self.ui.get_export_output().to_string();
        if !output.trim().is_empty() {
            let renamed = std::path::Path::new(&output).with_extension(chosen.extension());
            self.ui
                .set_export_output(renamed.display().to_string().into());
        }
    }

    /// The Video summary: what the picture will be, or none for audio-only
    /// formats.
    fn export_video_summary(&self, ui: &mut Ui, audio_only: bool) {
        text(ui, &tr("Video"), theme::bold(12.0), theme::TEXT_STRONG);
        if audio_only {
            text(
                ui,
                &tr("None: this format writes the mix alone."),
                theme::font(11.0),
                theme::text_dim(),
            );
        } else {
            text(
                ui,
                &self.ui.get_export_video_summary(),
                theme::font(11.0),
                theme::text_dim(),
            );
            text(
                ui,
                &tr("Composites every visible video track and renders dissolves."),
                theme::font(11.0),
                theme::text_faint(),
            );
        }
    }

    /// Video, audio and caption summaries, and the preflight result.
    fn export_summaries(&self, ui: &mut Ui) {
        let busy = self.ui.get_export_can_cancel();
        let audio_only = self.ui.export_format().is_audio_only();
        self.export_video_summary(ui, audio_only);
        self.export_on_gpu(ui, busy);
        self.export_alpha(ui, busy);
        text(ui, &tr("Audio"), theme::bold(12.0), theme::TEXT_STRONG);
        text(
            ui,
            &self.ui.get_export_audio_summary(),
            theme::font(11.0),
            theme::text_dim(),
        );
        text(
            ui,
            &tr("Mixes every unmuted audio track."),
            theme::font(11.0),
            theme::text_faint(),
        );
        text(ui, &tr("Captions"), theme::bold(12.0), theme::TEXT_STRONG);
        ui.add_enabled_ui(!busy, |ui| {
            let mut burn = self.ui.get_export_burn_captions() && !audio_only;
            if ui
                .add_enabled(
                    !audio_only,
                    egui::Checkbox::new(&mut burn, tr("Burn captions into the picture")),
                )
                .changed()
            {
                self.ui.set_export_burn_captions(burn);
            }
            let mut sidecar = self.ui.get_export_caption_sidecar();
            if ui
                .checkbox(&mut sidecar, tr("Write a caption file beside the video"))
                .changed()
            {
                self.ui.set_export_caption_sidecar(sidecar);
            }
            ui.add_enabled_ui(sidecar, |ui| {
                ui.horizontal(|ui| {
                    ui.add_space(24.0);
                    let mut webvtt = self.ui.get_export_caption_webvtt();
                    let srt = ui
                        .radio_value(&mut webvtt, false, "SRT")
                        .on_hover_text(tr("SubRip (.srt), read by most editors and players"));
                    let vtt = ui
                        .radio_value(&mut webvtt, true, tr("WebVTT"))
                        .on_hover_text(tr("WebVTT (.vtt), read by web players and most platforms"));
                    if srt.changed() || vtt.changed() {
                        self.ui.set_export_caption_webvtt(webvtt);
                    }
                });
            });
            let mut embed = self.ui.get_export_caption_embed() && !audio_only;
            if ui
                .add_enabled(
                    !audio_only,
                    egui::Checkbox::new(&mut embed, tr("Embed captions as subtitle tracks")),
                )
                .on_hover_text(
                    tr("One subtitle stream per caption track, named after it; players list them in their subtitle menu"),
                )
                .on_disabled_hover_text(tr("Audio-only exports carry captions only as caption files"))
                .changed()
            {
                self.ui.set_export_caption_embed(embed);
            }
            if sidecar || embed {
                self.export_caption_tracks(ui);
            }
        });
        self.export_loudness(ui, busy);
        // After the controls the tests reach by position.
        self.export_stems(ui, busy);
        divider(ui);
        text(ui, &tr("Summary"), theme::bold(12.0), theme::TEXT_STRONG);
        let colour = if self.ui.get_can_export() {
            theme::SUCCESS
        } else {
            theme::WARNING
        };
        text(
            ui,
            &self.ui.get_export_preflight(),
            theme::font(11.0),
            colour,
        );
    }

    /// A checkbox for each caption track with captions, once there are two
    /// or more: unchecked tracks get no caption file and no subtitle stream
    /// (`docs/QUESTIONS.md`, "Caption tracks on export").
    fn export_caption_tracks(&self, ui: &mut Ui) {
        let (names, active) = self.ui.caption_tracks();
        let mut with_captions: Vec<usize> = self
            .ui
            .caption_lanes()
            .into_iter()
            .map(|(index, _)| index)
            .collect();
        if self.ui.get_captions().row_count() > 0 {
            with_captions.push(active);
        }
        with_captions.sort_unstable();
        with_captions.dedup();
        if with_captions.len() < 2 {
            return;
        }
        let mut skipped = self.ui.export_caption_skipped();
        let mut changed = false;
        ui.horizontal_wrapped(|ui| {
            ui.add_space(24.0);
            text(ui, &tr("Tracks:"), theme::font(11.0), theme::text_dim());
            for index in with_captions {
                let Some(name) = names.get(index) else {
                    continue;
                };
                let lower = name.to_lowercase();
                let mut included = !skipped.iter().any(|skip| skip.to_lowercase() == lower);
                if ui
                    .checkbox(&mut included, name.as_str())
                    .on_hover_text(tr(
                        "Write a caption file and a subtitle stream for this track",
                    ))
                    .changed()
                {
                    skipped.retain(|skip| skip.to_lowercase() != lower);
                    if !included {
                        skipped.push(name.clone());
                    }
                    changed = true;
                }
            }
        });
        if changed {
            self.ui.set_export_caption_skipped(skipped);
        }
    }

    /// The loudness target and the Measure action.
    /// Stems (`docs/QUESTIONS.md`, "Audio stems (#674)"): none, one WAV
    /// per audio track, or one per submix bus, beside the output.
    fn export_stems(&self, ui: &mut Ui, busy: bool) {
        use prism_export::StemSet;
        text(ui, &tr("Stems"), theme::bold(12.0), theme::TEXT_STRONG);
        let mut chosen = self.ui.export_stems();
        ui.add_enabled_ui(!busy, |ui| {
            ui.horizontal(|ui| {
                for (set, label) in [
                    (StemSet::None, en("No Stems")),
                    (StemSet::Tracks, en("Per Track")),
                    (StemSet::Submixes, en("Per Submix")),
                ] {
                    ui.radio_value(&mut chosen, set, tr(label).into_owned());
                }
            });
        });
        if chosen != self.ui.export_stems() {
            self.ui.set_export_stems(chosen);
        }
        if chosen == StemSet::None {
            return;
        }
        // In the file, for formats with a picture (#676).
        let in_file = !self.ui.export_format().is_audio_only() && {
            let mut in_file = self.ui.export_stems_in_file();
            let label = tr("Carry stems as audio tracks in the export").into_owned();
            if ui
                .add_enabled(!busy, egui::Checkbox::new(&mut in_file, label))
                .changed()
            {
                self.ui.set_export_stems_in_file(in_file);
            }
            in_file
        };
        let hint = if in_file {
            en(
                "Each stem follows the mix as its own audio track, named after it, taken before loudness normalisation.",
            )
        } else {
            en(
                "Each stem is a 24-bit WAV beside the export, named after it, taken before loudness normalisation.",
            )
        };
        text(ui, &tr(hint), theme::font(11.0), theme::text_faint());
    }

    fn export_loudness(&self, ui: &mut Ui, busy: bool) {
        use super::super::loudness_ui::{CUSTOM, MEASURING, TARGETS, chosen_target};
        text(ui, &tr("Loudness"), theme::bold(12.0), theme::TEXT_STRONG);
        let current = self.ui.get_export_loudness_index();
        let width = ui.available_width();
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 4.0;
            #[allow(clippy::cast_precision_loss)]
            let each = (width - 12.0) / (CUSTOM + 1) as f32;
            let labels = TARGETS
                .iter()
                .map(|(label, _)| *label)
                .chain([en("Custom")]);
            for (index, label) in (0..).zip(labels) {
                if Action::new(label)
                    .active(current == index)
                    .enabled(!busy)
                    .size(each, 28.0)
                    .show(ui, &self.icons)
                    .clicked()
                {
                    self.ui
                        .invoke_command_invoked(format!("export.loudness_{index}").into());
                }
            }
        });
        let Some(target) = chosen_target(&self.ui) else {
            text(
                ui,
                &tr("The mix is exported as it is."),
                theme::font(11.0),
                theme::text_faint(),
            );
            return;
        };
        if usize::try_from(current) == Ok(CUSTOM) {
            self.custom_loudness(ui, target, busy);
        }
        text(
            ui,
            &tr_with(
                "The whole mix is turned up or down to the target, never past a {} dBTP true peak.",
                &format!("{:.1}", target.true_peak_ceiling_dbtp),
            ),
            theme::font(11.0),
            theme::text_faint(),
        );
        let mut limit = self.ui.export_loudness_limiter();
        if ui
            .add_enabled(
                !busy,
                egui::Checkbox::new(&mut limit, tr("Limit peaks to reach the target")),
            )
            .on_hover_text(tr(
                "A true-peak limiter turns brief peaks down (up to 12 dB) so the mix can \
                 reach the target instead of the ceiling holding it back.",
            ))
            .changed()
        {
            self.ui
                .invoke_command_invoked("export.loudness_limiter".into());
        }
        let mut write_report = self.ui.export_loudness_report();
        if ui
            .add_enabled(
                !busy,
                egui::Checkbox::new(
                    &mut write_report,
                    tr("Write a loudness report beside the file"),
                ),
            )
            .changed()
        {
            self.ui.set_export_loudness_report(write_report);
        }
        let report = self.ui.get_export_loudness_text();
        let label = if report.as_str() == MEASURING {
            en("Cancel")
        } else {
            en("Measure")
        };
        if Action::new(label)
            .enabled(!busy)
            .size(120.0, 28.0)
            .show(ui, &self.icons)
            .clicked()
        {
            self.ui
                .invoke_command_invoked("export.loudness_measure".into());
        }
        if !report.is_empty() {
            text(ui, &report, theme::font(11.0), theme::text_dim());
        }
    }

    /// The Custom target's loudness and true-peak ceiling.
    fn custom_loudness(&self, ui: &mut Ui, target: prism_export::LoudnessTarget, busy: bool) {
        let mut lufs = target.lufs;
        let mut ceiling = target.true_peak_ceiling_dbtp;
        let changed = ui
            .add_enabled_ui(!busy, |ui| {
                ui.horizontal(|ui| {
                    let level = ui.add(
                        egui::DragValue::new(&mut lufs)
                            .range(-40.0..=-5.0)
                            .speed(0.1)
                            .fixed_decimals(1)
                            .suffix(" LUFS"),
                    );
                    ui.label("ceiling");
                    let peak = ui.add(
                        egui::DragValue::new(&mut ceiling)
                            .range(-12.0..=0.0)
                            .speed(0.1)
                            .fixed_decimals(1)
                            .suffix(" dBTP"),
                    );
                    level.changed() || peak.changed()
                })
                .inner
            })
            .inner;
        if changed {
            self.ui.invoke_command_invoked(
                format!("export.loudness_custom {lufs:.1} {ceiling:.1}").into(),
            );
        }
    }

    fn export_preview(&self, ui: &mut Ui, rect: Rect) {
        let bar = Rect::from_min_size(rect.min, vec2(rect.width(), 30.0));
        panel_bar(ui, bar, "Preview", &self.ui.get_project_name());
        let error = self.ui.get_export_error();
        let error_height = if error.is_empty() { 0.0 } else { 20.0 };
        let controls = Rect::from_min_max(pos2(rect.left(), rect.bottom() - 52.0), rect.max);
        let progress = Rect::from_min_size(
            pos2(rect.left(), controls.top() - error_height - 4.0),
            vec2(rect.width(), 4.0),
        );
        let range = Rect::from_min_size(
            pos2(rect.left(), progress.top() - 28.0),
            vec2(rect.width(), 28.0),
        );
        let well = Rect::from_min_max(
            pos2(rect.left(), bar.bottom()),
            pos2(rect.right(), range.top()),
        );
        let painter = ui.painter().clone();
        painter.rect_filled(well, 0.0, theme::WELL);
        if !(self.ui.get_has_program_frame()
            && self
                .textures
                .contain(ui, &self.ui.get_program_frame(), well))
        {
            let hint = if self.ui.get_has_project() {
                en("Scrub your sequence in Edit to preview a frame")
            } else {
                en("Open a project with video to export")
            };
            painter.text(
                well.center(),
                Align2::CENTER_CENTER,
                tr(hint),
                theme::font(12.0),
                theme::text_faint(),
            );
        }
        painter.text(
            pos2(range.left() + 12.0, range.center().y),
            Align2::LEFT_CENTER,
            tr("Range: Entire Sequence"),
            theme::font(12.0),
            theme::TEXT,
        );
        painter.text(
            pos2(range.right() - 12.0, range.center().y),
            Align2::RIGHT_CENTER,
            tr_with("Duration {}", &self.ui.get_duration_label()),
            egui::FontId::monospace(12.0),
            theme::text_dim(),
        );
        painter.rect_filled(progress, 0.0, theme::SUNKEN);
        #[allow(clippy::cast_precision_loss)]
        let done = self.ui.get_export_progress().clamp(0, 100) as f32 / 100.0;
        painter.rect_filled(
            Rect::from_min_size(
                progress.min,
                vec2(progress.width() * done, progress.height()),
            ),
            0.0,
            theme::ACCENT,
        );
        if !error.is_empty() {
            text_elided(
                &painter,
                rect.left() + 12.0,
                progress.bottom() + 10.0,
                &error,
                theme::font(12.0),
                theme::ERROR,
                rect.width() - 24.0,
            );
        }
        self.export_controls(ui, controls);
    }

    fn export_controls(&self, ui: &mut Ui, rect: Rect) {
        ui.painter().text(
            pos2(rect.left() + 12.0, rect.center().y),
            Align2::LEFT_CENTER,
            tr_with(
                "Export: {}",
                &super::project_panel_more::status(&self.ui.get_export_status()),
            ),
            theme::font(12.0),
            theme::text_dim(),
        );
        let busy = self.ui.get_export_can_cancel();
        let mut right = rect.right() - 10.0;
        let mut place = |width: f32| {
            right -= width;
            let slot = Rect::from_min_size(pos2(right, rect.top() + 10.0), vec2(width, 32.0));
            right -= 8.0;
            slot
        };
        let waiting = self
            .ui
            .export_batch()
            .iter()
            .filter(|job| job.status == "Waiting")
            .count();
        let label = if busy {
            en("Exporting…")
        } else {
            en("Export")
        };
        if Action::new(label)
            .primary()
            .enabled(self.ui.get_can_export() && !busy)
            .show_at(ui, &self.icons, place(100.0))
            .clicked()
        {
            self.ui.invoke_command_invoked("export.queue".into());
        }
        for (shown, width, label, command) in [
            (
                self.ui.get_export_can_remove(),
                100.0,
                en("Clear Job"),
                "export.remove",
            ),
            (
                self.ui.get_export_can_retry(),
                90.0,
                en("Retry"),
                "export.retry",
            ),
            (busy, 90.0, en("Cancel"), "export.cancel"),
            (
                !busy && waiting > 0,
                110.0,
                en("Start Queue"),
                "export.batch_start",
            ),
        ] {
            if shown
                && Action::new(label)
                    .show_at(ui, &self.icons, place(width))
                    .clicked()
            {
                self.ui.invoke_command_invoked(command.into());
            }
        }
        if Action::new(en("Add to Queue"))
            .enabled(self.ui.get_can_export() && !busy)
            .show_at(ui, &self.icons, place(116.0))
            .clicked()
        {
            self.ui.invoke_command_invoked("export.batch_add".into());
        }
    }

    /// Height of the status line: taller while it shows feedback.
    pub(super) fn status_height(&self) -> f32 {
        if self.ui.get_feedback().is_empty() {
            24.0
        } else {
            30.0
        }
    }

    /// Hover help, else the last action's feedback, else the project summary;
    /// export progress; and Dismiss for feedback.
    pub(super) fn status_line(&self, ui: &mut Ui, help: &str) {
        let rect = ui.max_rect();
        let painter = ui.painter().clone();
        painter.rect_filled(rect, 0.0, theme::HEADER);
        painter.hline(
            rect.x_range(),
            rect.top() + 0.5,
            Stroke::new(1.0, theme::GUTTER),
        );
        let feedback = self.ui.get_feedback();
        let (message, colour) = if !help.is_empty() {
            (help.to_owned(), theme::text_dim())
        } else if feedback.is_empty() {
            (
                crate::i18n::tr(&self.ui.get_project_summary()).into_owned(),
                theme::text_dim(),
            )
        } else {
            // Messages are written in English and shown in the interface
            // language.
            (crate::i18n::tr(&feedback).into_owned(), theme::TEXT)
        };
        let mut right = rect.right() - 6.0;
        if !feedback.is_empty() {
            right -= 24.0;
            let dismiss =
                Rect::from_min_size(pos2(right, rect.center().y - 12.0), vec2(24.0, 24.0));
            if Action::new("Dismiss")
                .icon_only("close")
                .quiet()
                .show_at(ui, &self.icons, dismiss)
                .clicked()
            {
                self.ui.set_feedback("".into());
            }
            right -= 10.0;
        }
        if self.ui.get_export_can_cancel() {
            let progress = tr_with(
                "Exporting {}%",
                &self.ui.get_export_progress().max(0).to_string(),
            );
            let galley = painter.layout_no_wrap(progress, theme::font(11.0), theme::ACCENT_TEXT);
            right -= galley.size().x;
            painter.galley(
                pos2(right, rect.center().y - galley.size().y / 2.0),
                galley,
                theme::ACCENT_TEXT,
            );
            right -= 10.0;
        }
        text_elided(
            &painter,
            rect.left() + 10.0,
            rect.center().y,
            &message,
            theme::font(11.0),
            colour,
            right - rect.left() - 10.0,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::preset_detail;

    #[test]
    fn each_preset_names_its_frame_size() {
        assert!(preset_detail(0).starts_with("1920 × 1080"));
        assert!(preset_detail(1).starts_with("3840 × 2160"));
        assert!(preset_detail(2).starts_with("1080 × 1920"));
        assert!(preset_detail(3).starts_with("1080 × 1080"));
    }
}
