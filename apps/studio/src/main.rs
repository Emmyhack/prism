//! Desktop Prism Studio entry point.

// Slint's generated item tree uses internal unwraps and invariant panics. Keep
// these exceptions scoped to generated adapter code; hand-written Studio code
// retains the workspace's strict lint policy.
mod edit_shortcuts;
#[allow(clippy::panic, clippy::unwrap_used)]
// Slint's generated module hides `use super::*` from this lint; the
// transitional egui build (ADR-015) sees them.
#[cfg_attr(feature = "egui-ui", allow(clippy::wildcard_imports))]
mod native_ui;
mod recent_projects;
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
