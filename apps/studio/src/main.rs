//! Desktop Prism Studio entry point.

mod contrast;
mod crash_reports;
mod custom_shortcuts;
mod edit_shortcuts;
mod gpu_setting;
mod guide_sets;
mod i18n;
mod media_insights;
mod metadata_sets;
// The runtime's submodules share their parent's imports with `use super::*`.
// Tests may unwrap and panic; the normal build still denies both.
#[allow(clippy::wildcard_imports)]
#[cfg_attr(test, allow(clippy::unwrap_used, clippy::panic))]
mod native_ui;
mod playback_setting;
mod recent_projects;
mod saved_libraries;
mod saved_presets;
mod saved_workspaces;
mod stream_preview;
mod view_preferences;

fn main() {
    let command = match prism_studio::parse(std::env::args().skip(1)) {
        Ok(command) => command,
        Err(error) => {
            eprintln!("Prism Studio: {error}");
            std::process::exit(2);
        }
    };
    let graphical_project = match &command {
        prism_studio::StudioCommand::Start => Some(None),
        prism_studio::StudioCommand::Open { project } => Some(Some(project.clone())),
        _ => None,
    };
    if let Some(project) = graphical_project {
        if let Some(folder) = crash_reports::default_folder() {
            crash_reports::install(folder);
        }
        i18n::set_language(i18n::load(i18n::default_store().as_deref()));
        contrast::set_high_contrast(contrast::load(contrast::default_store().as_deref()));
        if let Err(error) = native_ui::launch(project) {
            eprintln!("Prism Studio: could not start desktop interface: {error}");
            std::process::exit(1);
        }
        return;
    }

    match prism_studio::run(command) {
        Ok(Some(summary)) => println!("{summary}"),
        Ok(None) => {}
        Err(error) => {
            eprintln!("Prism Studio: {error}");
            std::process::exit(1);
        }
    }
}
