//! Static command descriptors shared by menus, toolbars, shortcuts and panels.

use super::{Command, CommandEngine, CommandError, Event, Project};

/// Stable command categories used by menus, toolbars, shortcuts, and panels.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum CommandCategory {
    /// Project and media management.
    Project,
    /// Timeline editing operations.
    Timeline,
    /// Playback and monitor controls.
    Playback,
    /// Application and workspace controls.
    Application,
}

/// Undo behavior declared by a registered command.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum UndoStrategy {
    /// The command commits one atomic transaction and can be undone.
    Transaction,
    /// The command changes only ephemeral UI state.
    Ephemeral,
}

/// A command descriptor shared by every Prism UI surface.
#[derive(Clone, Copy, Debug)]
pub struct CommandDescriptor {
    /// Stable machine-readable identifier.
    pub id: &'static str,
    /// User-facing label.
    pub label: &'static str,
    /// Menu/toolbar category.
    pub category: CommandCategory,
    /// Default keyboard shortcut label.
    pub shortcut: Option<&'static str>,
    /// Declared undo behavior.
    pub undo: UndoStrategy,
    /// Context predicate evaluated before execution.
    pub enabled: fn(&Project) -> bool,
}

impl CommandDescriptor {
    /// Returns whether this command is currently enabled for the project.
    #[must_use]
    pub fn is_enabled(self, project: &Project) -> bool {
        (self.enabled)(project)
    }

    /// Executes the supplied typed command through the authoritative engine.
    ///
    /// # Errors
    ///
    /// Returns the same validation or invariant error as direct command
    /// execution. The descriptor itself is intentionally metadata-only so
    /// adapters cannot bypass command validation.
    pub fn execute(
        self,
        project: &mut Project,
        command: Command,
    ) -> Result<Vec<Event>, CommandError> {
        if !(self.enabled)(project) {
            return Err(CommandError::Disabled { command: self.id });
        }
        CommandEngine::execute(project, command)
    }
}

/// Stable registry for commands exposed by the current editing shell.
pub struct CommandRegistry;

impl CommandRegistry {
    /// Returns the initial command set shared by menus, shortcuts, and tools.
    #[must_use]
    #[allow(clippy::too_many_lines)]
    pub const fn descriptors() -> &'static [CommandDescriptor] {
        &[
            CommandDescriptor {
                id: "project.import_media",
                label: "Import Media",
                category: CommandCategory::Project,
                shortcut: Some("Cmd+I"),
                undo: UndoStrategy::Transaction,
                enabled: always_enabled,
            },
            CommandDescriptor {
                id: "project.relink_media",
                label: "Relink Media",
                category: CommandCategory::Project,
                shortcut: None,
                undo: UndoStrategy::Transaction,
                enabled: always_enabled,
            },
            CommandDescriptor {
                id: "project.set_proxy",
                label: "Set Media Proxy",
                category: CommandCategory::Project,
                shortcut: None,
                undo: UndoStrategy::Transaction,
                enabled: always_enabled,
            },
            CommandDescriptor {
                id: "timeline.add_marker",
                label: "Add Marker",
                category: CommandCategory::Timeline,
                shortcut: Some("M"),
                undo: UndoStrategy::Transaction,
                enabled: always_enabled,
            },
            CommandDescriptor {
                id: "timeline.delete_marker",
                label: "Delete Marker",
                category: CommandCategory::Timeline,
                shortcut: None,
                undo: UndoStrategy::Transaction,
                enabled: has_revision,
            },
            CommandDescriptor {
                id: "timeline.toggle_track_lock",
                label: "Toggle Track Lock",
                category: CommandCategory::Timeline,
                shortcut: None,
                undo: UndoStrategy::Transaction,
                enabled: has_revision,
            },
            CommandDescriptor {
                id: "timeline.toggle_track_visibility",
                label: "Toggle Track Visibility",
                category: CommandCategory::Timeline,
                shortcut: None,
                undo: UndoStrategy::Transaction,
                enabled: has_revision,
            },
            CommandDescriptor {
                id: "timeline.toggle_track_mute",
                label: "Toggle Track Mute",
                category: CommandCategory::Timeline,
                shortcut: None,
                undo: UndoStrategy::Transaction,
                enabled: has_revision,
            },
            CommandDescriptor {
                id: "timeline.razor",
                label: "Razor Tool",
                category: CommandCategory::Timeline,
                shortcut: Some("C"),
                undo: UndoStrategy::Transaction,
                enabled: always_enabled,
            },
            CommandDescriptor {
                id: "timeline.insert_clip",
                label: "Insert Clip",
                category: CommandCategory::Timeline,
                shortcut: Some(","),
                undo: UndoStrategy::Transaction,
                enabled: always_enabled,
            },
            CommandDescriptor {
                id: "timeline.ripple_delete",
                label: "Ripple Delete",
                category: CommandCategory::Timeline,
                shortcut: Some("Shift+Delete"),
                undo: UndoStrategy::Transaction,
                enabled: has_revision,
            },
            CommandDescriptor {
                id: "timeline.add_transition",
                label: "Add Transition",
                category: CommandCategory::Timeline,
                shortcut: Some("Cmd+D"),
                undo: UndoStrategy::Transaction,
                enabled: has_revision,
            },
            CommandDescriptor {
                id: "timeline.undo",
                label: "Undo",
                category: CommandCategory::Timeline,
                shortcut: Some("Cmd+Z"),
                undo: UndoStrategy::Transaction,
                enabled: has_revision,
            },
            CommandDescriptor {
                id: "playback.play_pause",
                label: "Play/Pause",
                category: CommandCategory::Playback,
                shortcut: Some("Space"),
                undo: UndoStrategy::Ephemeral,
                enabled: always_enabled,
            },
            CommandDescriptor {
                id: "playback.source_monitor",
                label: "Source Monitor",
                category: CommandCategory::Playback,
                shortcut: Some("Shift+2"),
                undo: UndoStrategy::Ephemeral,
                enabled: always_enabled,
            },
            CommandDescriptor {
                id: "playback.program_monitor",
                label: "Program Monitor",
                category: CommandCategory::Playback,
                shortcut: Some("Shift+4"),
                undo: UndoStrategy::Ephemeral,
                enabled: always_enabled,
            },
            CommandDescriptor {
                id: "playback.step_backward",
                label: "Step Back One Frame",
                category: CommandCategory::Playback,
                shortcut: Some("Left"),
                undo: UndoStrategy::Ephemeral,
                enabled: always_enabled,
            },
            CommandDescriptor {
                id: "playback.step_forward",
                label: "Step Forward One Frame",
                category: CommandCategory::Playback,
                shortcut: Some("Right"),
                undo: UndoStrategy::Ephemeral,
                enabled: always_enabled,
            },
            CommandDescriptor {
                id: "export.queue",
                label: "Queue Export",
                category: CommandCategory::Project,
                shortcut: None,
                undo: UndoStrategy::Ephemeral,
                enabled: always_enabled,
            },
            CommandDescriptor {
                id: "export.cancel",
                label: "Cancel Export",
                category: CommandCategory::Project,
                shortcut: None,
                undo: UndoStrategy::Ephemeral,
                enabled: always_enabled,
            },
            CommandDescriptor {
                id: "export.retry",
                label: "Retry Export",
                category: CommandCategory::Project,
                shortcut: None,
                undo: UndoStrategy::Ephemeral,
                enabled: always_enabled,
            },
            CommandDescriptor {
                id: "export.remove",
                label: "Remove Export Job",
                category: CommandCategory::Project,
                shortcut: None,
                undo: UndoStrategy::Ephemeral,
                enabled: always_enabled,
            },
            CommandDescriptor {
                id: "scripting.review_permissions",
                label: "Review Script Permissions",
                category: CommandCategory::Project,
                shortcut: None,
                undo: UndoStrategy::Ephemeral,
                enabled: always_enabled,
            },
            CommandDescriptor {
                id: "scripting.run",
                label: "Run Script",
                category: CommandCategory::Project,
                shortcut: None,
                undo: UndoStrategy::Transaction,
                enabled: always_enabled,
            },
            CommandDescriptor {
                id: "application.file",
                label: "File Menu",
                category: CommandCategory::Application,
                shortcut: None,
                undo: UndoStrategy::Ephemeral,
                enabled: always_enabled,
            },
            CommandDescriptor {
                id: "application.edit",
                label: "Edit Menu",
                category: CommandCategory::Application,
                shortcut: None,
                undo: UndoStrategy::Ephemeral,
                enabled: always_enabled,
            },
            CommandDescriptor {
                id: "application.window",
                label: "Window Menu",
                category: CommandCategory::Application,
                shortcut: None,
                undo: UndoStrategy::Ephemeral,
                enabled: always_enabled,
            },
            CommandDescriptor {
                id: "application.help",
                label: "Help Menu",
                category: CommandCategory::Application,
                shortcut: None,
                undo: UndoStrategy::Ephemeral,
                enabled: always_enabled,
            },
            CommandDescriptor {
                id: "timeline.clip_menu",
                label: "Clip Menu",
                category: CommandCategory::Timeline,
                shortcut: None,
                undo: UndoStrategy::Ephemeral,
                enabled: always_enabled,
            },
            CommandDescriptor {
                id: "timeline.sequence_menu",
                label: "Sequence Menu",
                category: CommandCategory::Timeline,
                shortcut: None,
                undo: UndoStrategy::Ephemeral,
                enabled: always_enabled,
            },
            CommandDescriptor {
                id: "timeline.markers_menu",
                label: "Markers Menu",
                category: CommandCategory::Timeline,
                shortcut: Some("M"),
                undo: UndoStrategy::Ephemeral,
                enabled: always_enabled,
            },
            CommandDescriptor {
                id: "graphics.menu",
                label: "Graphics Menu",
                category: CommandCategory::Application,
                shortcut: None,
                undo: UndoStrategy::Ephemeral,
                enabled: always_enabled,
            },
            CommandDescriptor {
                id: "application.save",
                label: "Save Project",
                category: CommandCategory::Application,
                shortcut: Some("Cmd+S"),
                undo: UndoStrategy::Ephemeral,
                enabled: always_enabled,
            },
        ]
    }

    /// Finds a descriptor by its stable identifier.
    #[must_use]
    pub fn find(id: &str) -> Option<CommandDescriptor> {
        Self::descriptors()
            .iter()
            .copied()
            .find(|command| command.id == id)
    }
}

fn always_enabled(_: &Project) -> bool {
    true
}
fn has_revision(project: &Project) -> bool {
    project.revision() > 0
}
