use super::property_list::value_field;
use super::{Studio, theme};
use crate::i18n::{en, tr, tr_with};
use crate::native_ui::clip_mixer::ClipGainTarget;
use crate::native_ui::mixer::{gain_db_text, parse_gain_db};
use egui::{Rect, Ui};

impl Studio {
    pub(super) fn clip_mixer(&self, ui: &mut Ui, body: Rect) {
        let playhead = self.runtime.playhead.get();
        let rows = self
            .runtime
            .project
            .borrow()
            .as_ref()
            .map_or_else(Vec::new, |project| {
                crate::native_ui::clip_mixer::rows(project, playhead)
            });
        let mut ui = ui.new_child(egui::UiBuilder::new().max_rect(body.shrink(10.0)));
        ui.label(tr_with("Playhead  {}", &self.ui.get_timecode()));
        if rows.is_empty() {
            ui.label(tr("Add an audio track to mix clips."));
            return;
        }
        ui.label(tr("Gain edits set a clip keyframe at the playhead."));
        egui::ScrollArea::both()
            .id_salt("clip-mixer")
            .show(&mut ui, |ui| {
                egui::Grid::new("clip-mixer-rows")
                    .striped(true)
                    .show(ui, |ui| {
                        ui.strong(tr("Track"));
                        ui.strong(tr("Clip"));
                        ui.strong(tr("Gain (dB)"));
                        ui.strong(tr("Fader"));
                        ui.strong(tr("Keyframe"));
                        ui.end_row();
                        for row in rows {
                            ui.label(row.name);
                            if let Some(clip) = row.clip {
                                ui.add(egui::Label::new(&clip.name).truncate())
                                    .on_hover_text(&clip.name);
                                self.clip_gain_control(ui, &clip);
                                self.clip_gain_fader(ui, &clip);
                                self.clip_gain_keyframe(ui, &clip);
                            } else {
                                ui.label(
                                    egui::RichText::new(tr("No clip at playhead"))
                                        .color(theme::text_dim()),
                                );
                                ui.label("—");
                                ui.label("—");
                                ui.label("—");
                            }
                            ui.end_row();
                        }
                    });
            });
    }

    pub(super) fn selected_clip_gain(&self, ui: &mut Ui) {
        let target = self.runtime.project.borrow().as_ref().and_then(|project| {
            let selected =
                crate::native_ui::selection::clip_at(project, self.ui.get_selected_clip_index())?;
            crate::native_ui::clip_mixer::selected_target(
                project,
                selected,
                self.runtime.playhead.get(),
            )
        });
        super::property_list::row(ui, "Gain", |ui| {
            if let Some(clip) = target {
                self.clip_gain_control(ui, &clip);
                self.clip_gain_keyframe(ui, &clip);
            } else {
                ui.label(tr("Move the playhead inside the clip."));
            }
        });
    }

    fn clip_gain_control(&self, ui: &mut Ui, clip: &ClipGainTarget) {
        let gain = gain_db_text(clip.gain);
        if clip.locked || self.ui.get_playing() {
            ui.label(gain).on_hover_text(if clip.locked {
                tr("Track is locked")
            } else {
                tr("Pause playback to edit clip gain")
            });
            return;
        }
        ui.allocate_ui(egui::vec2(106.0, 24.0), |ui| {
            let field_id = format!("clip-gain-{}-{:?}", clip.id.as_uuid(), clip.time);
            let edit = value_field(ui, &field_id, &gain, true);
            if edit.accepted
                && let Some(text) = edit.text
            {
                match parse_gain_db(&text) {
                    Ok(gain) => self.commit_clip_gain(clip, gain),
                    Err(error) => self.ui.set_feedback(error.into()),
                }
            }
        });
    }

    fn clip_gain_fader(&self, ui: &mut Ui, clip: &ClipGainTarget) {
        let enabled = !clip.locked && !self.ui.get_playing();
        let id = ui.id().with(("clip-fader", clip.id.as_uuid(), clip.time));
        let pending = ui.data(|data| data.get_temp::<f32>(id));
        let mut gain = pending.unwrap_or(clip.gain);
        let response = ui.add_enabled(
            enabled,
            egui::Slider::new(
                &mut gain,
                0.0..=prism_project::MAX_AUDIO_GAIN.max(clip.gain),
            )
            .logarithmic(true)
            .smallest_positive(0.001)
            .show_value(false),
        );
        if enabled && response.dragged() {
            ui.data_mut(|data| data.insert_temp(id, gain));
        } else {
            ui.data_mut(|data| data.remove::<f32>(id));
            if enabled && (response.changed() || (response.drag_stopped() && pending.is_some())) {
                self.commit_clip_gain(clip, gain);
            }
        }
    }

    fn clip_gain_keyframe(&self, ui: &mut Ui, clip: &ClipGainTarget) {
        let label = if clip.keyed { en("Remove") } else { en("Add") };
        if ui
            .add_enabled(
                !clip.locked && !self.ui.get_playing(),
                egui::Button::new(tr(label)),
            )
            .clicked()
        {
            let (command, description) = if clip.keyed {
                (clip.delete_command(), en("Remove clip gain keyframe"))
            } else {
                (clip.command(clip.gain), en("Add clip gain keyframe"))
            };
            if let Err(error) = self.runtime.commit(&self.ui, command, description) {
                self.ui.set_feedback(error.into());
            }
        }
    }

    fn commit_clip_gain(&self, clip: &ClipGainTarget, gain: f32) {
        if (gain - clip.gain).abs() > f32::EPSILON
            && let Err(error) = self
                .runtime
                .commit(&self.ui, clip.command(gain), "Set clip gain")
        {
            self.ui.set_feedback(error.into());
        }
    }
}
