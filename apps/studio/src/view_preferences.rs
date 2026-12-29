//! Versioned per-project view preferences, independent of editing history.

use serde::{Deserialize, Serialize};
use std::{
    collections::BTreeMap,
    fs,
    io::{self, Write},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

const MAX_WORKSPACE_BYTES: usize = 4 * 1024 * 1024;

/// A panel shown in its own window (#640), with the window's place and
/// size in points.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct FloatingPanel {
    /// The panel, as the Source group names its tab (such as `Mixer`).
    pub id: String,
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
}

impl FloatingPanel {
    /// The smallest and largest window side.
    pub const SIDES: std::ops::RangeInclusive<f32> = 160.0..=8192.0;

    fn valid(&self) -> bool {
        crate::native_ui::floating_panels::FLOATABLE
            .iter()
            .any(|(id, _)| *id == self.id)
            && [self.x, self.y]
                .iter()
                .all(|at| at.is_finite() && (-65_536.0..=65_536.0).contains(at))
            && [self.width, self.height]
                .iter()
                .all(|side| side.is_finite() && Self::SIDES.contains(side))
    }
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ProjectMediaView {
    #[default]
    List,
    Icons,
    Freeform,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum ThumbnailSize {
    Small,
    #[default]
    Medium,
    Large,
}

#[derive(Clone, Copy, Debug, Default, Eq, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) enum MediaColumns {
    #[default]
    Compact,
    Logging,
    File,
}

/// Per-project view mode, display settings and card offsets keyed by bin and asset ID.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
pub(crate) struct ProjectPanelLayout {
    pub view: ProjectMediaView,
    pub thumbnail_size: ThumbnailSize,
    pub media_columns: MediaColumns,
    pub freeform: BTreeMap<String, BTreeMap<String, [f32; 2]>>,
}

impl ProjectPanelLayout {
    pub fn freeform_bin(bin: Option<&str>) -> &str {
        // A slash on its own cannot name a bin. The empty key is Project Root.
        bin.unwrap_or("/")
    }

    fn valid(&self) -> bool {
        self.freeform.values().all(|cards| {
            cards.iter().all(|(asset, offset)| {
                is_canonical_uuid(asset)
                    && offset
                        .iter()
                        .all(|value| value.is_finite() && *value >= 0.0)
            })
        })
    }
}

/// One Program monitor guide (`docs/QUESTIONS.md`, "Custom guides
/// (#712)"): a line across the picture at a fraction of its width (vertical)
/// or height (horizontal).
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct Guide {
    pub vertical: bool,
    /// From the left or top, 0 to 1.
    pub at: f32,
}

impl Guide {
    /// Most guides one view keeps.
    pub(crate) const LIMIT: usize = 32;

    pub(crate) fn valid(self) -> bool {
        self.at.is_finite() && (0.0..=1.0).contains(&self.at)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", default)]
#[allow(clippy::struct_excessive_bools)]
pub(crate) struct ViewPreferences {
    pub version: u32,
    pub layout: String,
    pub monitor_height: f32,
    pub inspector_open: bool,
    pub inspector_tab: String,
    pub inspector_section: String,
    pub browser_tab: String,
    pub snapping: bool,
    /// Linked Selection: linked clips select and edit together (#636).
    pub linked_selection: bool,
    pub show_work_area: bool,
    pub show_program_captions: bool,
    pub caption_size: u8,
    pub caption_background: bool,
    pub caption_alignment: u8,
    pub guides: bool,
    /// Your Program monitor guides (#712).
    pub custom_guides: Vec<Guide>,
    /// Whether they are shown.
    pub custom_guides_shown: bool,
    /// Whether they are locked against dragging.
    pub custom_guides_locked: bool,
    /// Ordered Program transport commands. None follows the default layout.
    pub program_buttons: Option<Vec<String>>,
    pub project_panel: ProjectPanelLayout,
    pub media_sort: i32,
    pub media_filter: i32,
    pub scope_mode: i32,
    pub monitor_scope: bool,
    pub keyboard_preset: String,
    /// The workspace preset last chosen (its name).
    pub workspace: String,
    /// Targeted track IDs as canonical UUID strings.
    pub targeted_tracks: Vec<String>,
    /// Track heights other than the default, by canonical track UUID
    /// (#631).
    pub track_heights: BTreeMap<String, f32>,
    /// The Export panel's loudness choice: 0 Off, 1 Web, 2 Broadcast, 3 Custom.
    pub export_loudness: i32,
    /// The Custom target's integrated loudness, -40 to -5 LUFS.
    pub custom_lufs: f32,
    /// The Custom target's true-peak ceiling, -12 to 0 dBTP.
    pub custom_true_peak_dbtp: f32,
    /// Write a loudness report beside normalised exports.
    pub loudness_report: bool,
    /// Limit true peaks so normalised exports reach their target.
    pub loudness_limiter: bool,
    /// Match Loudness targets in LUFS: untyped, Dialogue, Music, SFX, Ambience.
    pub match_targets: [f32; 5],
    /// The sequence open in the Timeline, as a canonical UUID string.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub open_sequence: Option<String>,
    /// Panels shown in their own windows (#640).
    pub floating_panels: Vec<FloatingPanel>,
    /// Panels moved out of their home panel group (#662), by tab ID, to
    /// `upper` (the Source group) or `lower` (the Project group).
    pub moved_panels: BTreeMap<String, String>,
    /// Panels in the order arranged by dragging tabs (#666), by tab ID;
    /// empty for the default order.
    pub panel_order: Vec<String>,
}

impl Default for ViewPreferences {
    fn default() -> Self {
        Self {
            version: 1,
            layout: "Editing".into(),
            monitor_height: 330.0,
            inspector_open: true,
            inspector_tab: "Properties".into(),
            inspector_section: "Clip".into(),
            browser_tab: "Media".into(),
            snapping: true,
            linked_selection: true,
            show_work_area: true,
            show_program_captions: true,
            caption_size: prism_export::CaptionSize::Standard as u8,
            caption_background: true,
            caption_alignment: 1,
            guides: false,
            custom_guides: Vec::new(),
            custom_guides_shown: true,
            custom_guides_locked: false,
            program_buttons: None,
            project_panel: ProjectPanelLayout::default(),
            media_sort: 0,
            media_filter: 0,
            scope_mode: 0,
            monitor_scope: false,
            keyboard_preset: "Premiere".into(),
            workspace: "Editing".into(),
            targeted_tracks: Vec::new(),
            track_heights: BTreeMap::new(),
            export_loudness: 0,
            custom_lufs: -16.0,
            custom_true_peak_dbtp: -1.0,
            loudness_report: false,
            loudness_limiter: false,
            match_targets: DEFAULT_MATCH_TARGETS,
            open_sequence: None,
            floating_panels: Vec::new(),
            moved_panels: BTreeMap::new(),
            panel_order: Vec::new(),
        }
    }
}

/// Match Loudness's starting targets in LUFS for untyped clips, then
/// Dialogue, Music, SFX and Ambience: dialogue at EBU R128's -23, music beds
/// 4 LU under it, effects 2 LU under and room tone 7 LU under, as mixes
/// commonly sit.
pub const DEFAULT_MATCH_TARGETS: [f32; 5] = [-23.0, -23.0, -27.0, -25.0, -30.0];

/// Whether `text` is a lowercase hyphenated UUID, as track IDs are written.
fn is_canonical_uuid(text: &str) -> bool {
    text.len() == 36
        && text.char_indices().all(|(index, character)| match index {
            8 | 13 | 18 | 23 => character == '-',
            _ => character.is_ascii_digit() || ('a'..='f').contains(&character),
        })
}

impl ViewPreferences {
    /// At most one window per floatable panel, each a sensible size.
    fn floating_panels_valid(&self) -> bool {
        let ids: std::collections::BTreeSet<&str> = self
            .floating_panels
            .iter()
            .map(|panel| panel.id.as_str())
            .collect();
        ids.len() == self.floating_panels.len()
            && self.floating_panels.iter().all(FloatingPanel::valid)
    }

    pub fn validate(&self) -> Result<(), io::Error> {
        if self.version != 1
            || self.caption_alignment > 2
            || self.caption_size > prism_export::CaptionSize::Large as u8
            || !["Editing", "Assembly"].contains(&self.layout.as_str())
            // Any movable panel can be in front of either group (#662).
            || !crate::native_ui::panel_groups::movable(&self.inspector_tab)
            || !["Clip", "Title", "Source"].contains(&self.inspector_section.as_str())
            || (self.browser_tab != "Media"
                && !crate::native_ui::panel_groups::movable(&self.browser_tab))
            || !self.monitor_height.is_finite()
            || !(220.0..=4096.0).contains(&self.monitor_height)
            || !self.project_panel.valid()
            || self
                .open_sequence
                .as_deref()
                .is_some_and(|id| !is_canonical_uuid(id))
            || !(0..=3).contains(&self.media_sort)
            || !(0..=3).contains(&self.media_filter)
            || !(0..=3).contains(&self.scope_mode)
            || !(0..=3).contains(&self.export_loudness)
            || !(prism_export::LoudnessTarget {
                lufs: self.custom_lufs,
                true_peak_ceiling_dbtp: self.custom_true_peak_dbtp,
            })
            .is_valid()
            || !self
                .match_targets
                .iter()
                .all(|lufs| (-40.0..=-5.0).contains(lufs))
            || self.workspace.trim().is_empty()
            || self.workspace.chars().count() > 40
            || !["Premiere", "Prism"].contains(&self.keyboard_preset.as_str())
            || self
                .program_buttons
                .as_deref()
                .is_some_and(|layout| !crate::native_ui::program_toolbar::valid_layout(layout))
            || self.targeted_tracks.len() > 256
            || !self.targeted_tracks.iter().all(|id| is_canonical_uuid(id))
            || self.custom_guides.len() > Guide::LIMIT
            || !self.custom_guides.iter().all(|guide| guide.valid())
            || self.track_heights.len() > 256
            || !self.track_heights.iter().all(|(id, height)| {
                is_canonical_uuid(id) && crate::native_ui::track_heights::HEIGHTS.contains(height)
            })
            || !self.floating_panels_valid()
            || !crate::native_ui::panel_groups::valid(&self.moved_panels)
            || !crate::native_ui::panel_groups::valid_order(&self.panel_order)
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Unsupported or invalid saved workspace",
            ));
        }
        Ok(())
    }

    pub fn load(path: &Path) -> Result<Option<Self>, io::Error> {
        let metadata = match fs::metadata(path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error),
        };
        if metadata.len() > MAX_WORKSPACE_BYTES as u64 {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Saved workspace is too large",
            ));
        }
        let preferences: Self = serde_json::from_slice(&fs::read(path)?)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
        preferences.validate()?;
        Ok(Some(preferences))
    }

    pub fn save(&self, path: &Path) -> Result<(), io::Error> {
        self.validate()?;
        let bytes = serde_json::to_vec_pretty(self).map_err(io::Error::other)?;
        if bytes.len() > MAX_WORKSPACE_BYTES {
            return Err(io::Error::new(
                io::ErrorKind::InvalidData,
                "Saved workspace is too large",
            ));
        }
        let nonce = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_nanos();
        let temporary =
            path.with_extension(format!("workspace-{}-{nonce}.tmp", std::process::id()));
        let result = (|| {
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(&temporary)?;
            file.write_all(&bytes)?;
            file.sync_all()?;
            drop(file);
            fs::rename(&temporary, path)
        })();
        if result.is_err() {
            let _ = fs::remove_file(&temporary);
        }
        result
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn workspace_preferences_round_trip_and_reject_future_versions()
    -> Result<(), Box<dyn std::error::Error>> {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let path =
            std::env::temp_dir().join(format!("prism-view-{}-{nonce}.json", std::process::id()));
        assert!(ViewPreferences::load(&path)?.is_none());
        let settings = ViewPreferences {
            keyboard_preset: "Prism".into(),
            inspector_tab: "Shortcuts".into(),
            scope_mode: 2,
            monitor_scope: true,
            show_work_area: false,
            show_program_captions: false,
            caption_size: prism_export::CaptionSize::Large as u8,
            caption_background: false,
            caption_alignment: 2,
            layout: "Assembly".into(),
            inspector_open: false,
            media_sort: 2,
            export_loudness: 3,
            custom_lufs: -18.5,
            custom_true_peak_dbtp: -2.0,
            loudness_report: true,
            loudness_limiter: true,
            match_targets: [-20.0, -21.0, -26.5, -24.0, -32.0],
            targeted_tracks: vec!["67e55044-10b1-426f-9247-bb680e5fe0c8".into()],
            program_buttons: Some(vec![
                "playback.play_pause".into(),
                "program.export_frame".into(),
            ]),
            ..Default::default()
        };
        settings.save(&path)?;
        assert_eq!(ViewPreferences::load(&path)?, Some(settings));
        fs::write(&path, br#"{"layout":"Editing"}"#)?;
        let legacy = ViewPreferences::load(&path)?.ok_or("legacy preferences were not loaded")?;
        assert_eq!(legacy.keyboard_preset, "Premiere");
        assert!(legacy.program_buttons.is_none());
        assert!(legacy.show_work_area);
        assert!(legacy.show_program_captions);
        assert!(legacy.caption_background);
        assert_eq!(legacy.caption_alignment, 1);
        assert!(
            legacy.targeted_tracks.is_empty(),
            "older files have no targets"
        );
        assert_eq!(legacy.project_panel.thumbnail_size, ThumbnailSize::Medium);
        assert_eq!(legacy.project_panel.media_columns, MediaColumns::Compact);
        assert_eq!(legacy.scope_mode, 0);
        assert!(!legacy.monitor_scope);
        assert_eq!(legacy.export_loudness, 0, "older files export as mixed");
        assert!(!legacy.loudness_report);
        assert!(!legacy.loudness_limiter);
        assert_eq!(
            legacy.match_targets.map(f32::to_bits),
            DEFAULT_MATCH_TARGETS.map(f32::to_bits)
        );
        assert_eq!(
            (legacy.custom_lufs, legacy.custom_true_peak_dbtp),
            (-16.0, -1.0)
        );
        assert!(
            ViewPreferences {
                scope_mode: 4,
                ..Default::default()
            }
            .validate()
            .is_err()
        );
        let future = br#"{"version":999}"#;
        fs::write(&path, future)?;
        assert!(ViewPreferences::load(&path).is_err());
        assert_eq!(fs::read(&path)?, future);
        fs::remove_file(path)?;
        Ok(())
    }

    #[test]
    fn invalid_view_values_are_not_persistable() {
        assert!(
            ViewPreferences {
                monitor_height: f32::NAN,
                ..Default::default()
            }
            .validate()
            .is_err()
        );
        assert!(
            ViewPreferences {
                browser_tab: "Missing panel".into(),
                ..Default::default()
            }
            .validate()
            .is_err()
        );
        assert!(
            ViewPreferences {
                media_sort: 4,
                ..Default::default()
            }
            .validate()
            .is_err()
        );
        for (export_loudness, custom_lufs, custom_true_peak_dbtp) in [
            (4, -16.0, -1.0),
            (-1, -16.0, -1.0),
            (3, -2.0, -1.0),
            (3, -16.0, 0.5),
            (3, f32::NAN, -1.0),
        ] {
            assert!(
                ViewPreferences {
                    export_loudness,
                    custom_lufs,
                    custom_true_peak_dbtp,
                    ..Default::default()
                }
                .validate()
                .is_err()
            );
        }
        for lufs in [-41.0, -4.0, f32::NAN] {
            let mut match_targets = DEFAULT_MATCH_TARGETS;
            match_targets[2] = lufs;
            assert!(
                ViewPreferences {
                    match_targets,
                    ..Default::default()
                }
                .validate()
                .is_err()
            );
        }
        for id in ["not-a-uuid", "67E55044-10B1-426F-9247-BB680E5FE0C8"] {
            assert!(
                ViewPreferences {
                    targeted_tracks: vec![id.into()],
                    ..Default::default()
                }
                .validate()
                .is_err()
            );
        }
    }

    #[test]
    fn every_inspector_tab_and_section_the_ui_offers_round_trips()
    -> Result<(), Box<dyn std::error::Error>> {
        // Keep in step with the inspector tabs and sections in `native_ui/egui_ui`.
        for tab in [
            "Properties",
            "Selection Properties",
            "Mixer",
            "History",
            "Jobs",
            "Scopes",
            "Shortcuts",
            "Timecode",
            "Sound",
            "Reference",
            "Clip Mixer",
            "Colour",
        ] {
            for section in ["Clip", "Title", "Source"] {
                let view = ViewPreferences {
                    inspector_tab: tab.into(),
                    inspector_section: section.into(),
                    ..ViewPreferences::default()
                };
                view.validate()
                    .map_err(|error| format!("{tab}/{section}: {error}"))?;
            }
        }
        // Keep in step with the Project group's tabs.
        for tab in [
            "Media",
            "Markers",
            "Captions",
            "Text",
            "Graphics",
            "Media Browser",
            "Effects",
            "Metadata",
            "Info",
            "History",
            "Jobs",
            // Refused before #662: the list had fallen behind the tabs.
            "Events",
            "Sequence Index",
            "Prism Stock",
            "Libraries",
            // Panels moved in from the Source group (#662).
            "Mixer",
            "Shortcuts",
        ] {
            ViewPreferences {
                browser_tab: tab.into(),
                ..ViewPreferences::default()
            }
            .validate()
            .map_err(|error| format!("{tab}: {error}"))?;
        }
        Ok(())
    }

    #[test]
    fn moved_panels_round_trip_and_only_real_moves_are_kept()
    -> Result<(), Box<dyn std::error::Error>> {
        let nonce = SystemTime::now().duration_since(UNIX_EPOCH)?.as_nanos();
        let path =
            std::env::temp_dir().join(format!("prism-moves-{}-{nonce}.json", std::process::id()));
        let view = ViewPreferences {
            moved_panels: [
                ("Effects".to_owned(), "upper".to_owned()),
                ("Mixer".to_owned(), "lower".to_owned()),
            ]
            .into(),
            inspector_tab: "Effects".into(),
            browser_tab: "Mixer".into(),
            ..ViewPreferences::default()
        };
        view.save(&path)?;
        assert_eq!(ViewPreferences::load(&path)?, Some(view));
        // And an arranged order (#666).
        let view = ViewPreferences {
            panel_order: vec!["Timecode".into(), "Properties".into(), "Effects".into()],
            ..ViewPreferences::default()
        };
        view.save(&path)?;
        assert_eq!(ViewPreferences::load(&path)?, Some(view));
        fs::remove_file(&path)?;
        for order in [
            vec!["Timecode".to_owned(), "Timecode".to_owned()],
            vec!["Source".to_owned()],
            vec!["Nowhere".to_owned()],
        ] {
            let view = ViewPreferences {
                panel_order: order.clone(),
                ..ViewPreferences::default()
            };
            assert!(view.validate().is_err(), "{order:?}");
        }
        for (id, group) in [
            ("Effects", "lower"),
            ("Source", "lower"),
            ("Media", "upper"),
            ("Nowhere", "upper"),
            ("Mixer", "sideways"),
        ] {
            let view = ViewPreferences {
                moved_panels: [(id.to_owned(), group.to_owned())].into(),
                ..ViewPreferences::default()
            };
            assert!(view.validate().is_err(), "{id} to {group}");
        }
        Ok(())
    }
}
