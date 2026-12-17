//! The Transcribe button shared by the Text and Captions panels: it starts
//! (or stops) local transcription, names the speech model in its tooltip,
//! and its right-click menu changes the model.

use super::Studio;
use super::widgets::Action;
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
            Some(name) if language != "auto" => format!(" in {name}"),
            _ => String::new(),
        };
        if translate {
            heard.push_str(", translated into English,");
        }
        let hint = match (running, model) {
            (true, _) => "Stop transcribing".to_owned(),
            (false, Some(model)) => format!(
                "Transcribe the sequence{heard} on this computer with {model} and replace \
                 its captions (undoable); right-click to choose the language, translation or another \
                 speech model"
            ),
            (false, None) => "Transcribe the sequence on this computer; first choose a \
                              whisper.cpp speech model file"
                .to_owned(),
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
            if ui.button("Choose Speech Model…").clicked() {
                self.ui
                    .invoke_command_invoked("caption.speech_model".into());
                ui.close();
            }
            let mut english = translate;
            if ui
                .checkbox(&mut english, "Translate to English")
                .on_hover_text("whisper.cpp translates the speech as it recognises it")
                .clicked()
            {
                self.ui
                    .invoke_command_invoked("caption.translate_english".into());
                ui.close();
            }
            ui.menu_button("Language", |ui| {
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
