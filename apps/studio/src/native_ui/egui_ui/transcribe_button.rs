//! The Transcribe button shared by the Text and Captions panels: it starts
//! (or stops) local transcription, names the speech model in its tooltip,
//! and its right-click menu changes the model.

use super::Studio;
use super::widgets::Action;
use crate::i18n::{tr, tr_args, tr_with};
use egui::{Rect, Response, Ui};

impl Studio {
    pub(super) fn transcribe_button(&self, ui: &mut Ui, rect: Rect) -> Response {
        let running = self.runtime.transcription.borrow().is_some();
        let model = self.runtime.speech_model.borrow().as_ref().map(|path| {
            path.file_name()
                .map_or_else(String::new, |name| name.to_string_lossy().into_owned())
        });
        let language = self.runtime.speech_language.borrow().clone();
        let translate = self.runtime.speech_translate.get();
        let mut heard = match crate::native_ui::transcription_ui::language_name(&language) {
            Some(name) if language != "auto" => tr_with(" in {}", &tr(name)),
            _ => String::new(),
        };
        if translate {
            heard.push_str(&tr(", translated into English,"));
        }
        let hint = match (running, model) {
            (true, _) => tr("Stop transcribing").into_owned(),
            (false, Some(model)) => tr_args(
                "Transcribe the sequence{} on this computer with {} and replace \
                 its captions (undoable); right-click to choose the language, translation or another \
                 speech model",
                &[&heard, &model],
            ),
            (false, None) => tr("Transcribe the sequence on this computer; first choose a \
                 whisper.cpp speech model file")
            .into_owned(),
        };
        let response = Action::new(if running { "Stop" } else { "Transcribe" })
            .enabled(self.ui.get_has_project())
            .active(running)
            .hint(hint)
            .show_at(ui, &self.icons, rect);
        if response.clicked() {
            self.ui.invoke_command_invoked("caption.transcribe".into());
        }
        response.context_menu(|ui| {
            if ui.button(tr("Choose Speech Model…")).clicked() {
                self.ui
                    .invoke_command_invoked("caption.speech_model".into());
                ui.close();
            }
            let mut english = translate;
            if ui
                .checkbox(&mut english, tr("Translate to English"))
                .on_hover_text("whisper.cpp translates the speech as it recognises it")
                .clicked()
            {
                self.ui
                    .invoke_command_invoked("caption.translate_english".into());
                ui.close();
            }
            let mut speakers = self.runtime.speech_speakers.get();
            if ui
                .checkbox(&mut speakers, tr("Identify Speakers"))
                .on_hover_text(tr(
                    "Tell voices apart on this computer and label each caption with its speaker",
                ))
                .clicked()
            {
                self.ui
                    .invoke_command_invoked("caption.identify_speakers".into());
                ui.close();
            }
            ui.menu_button(tr("Language"), |ui| {
                for (code, name) in crate::native_ui::transcription_ui::LANGUAGES {
                    if ui.radio(language == code, name).clicked() {
                        self.ui
                            .invoke_command_invoked(format!("caption.language.{code}").into());
                        ui.close();
                    }
                }
            });
        });
        response
    }
}
