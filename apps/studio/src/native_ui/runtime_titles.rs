//! Titles and graphics: adding, styling, duplicating, editing and deleting
//! sequence titles, and inserting graphic templates.

use super::*;
use prism_project::TitleStyle;

impl NativeExportRuntime {
    pub(super) fn add_title(&self, ui: &PrismStudio) -> Result<(), String> {
        self.add_styled_title(ui, "Add title", |_, _| {})
    }

    pub(super) fn add_graphic_template(
        &self,
        ui: &PrismStudio,
        command: &str,
    ) -> Result<(), String> {
        let (text, alignment, share) = match command {
            "graphics.template_name" => ("Name\nRole", TitleAlignment::Left, 0.045),
            "graphics.template_location" => ("Location", TitleAlignment::Right, 0.036),
            _ => return Err("Unknown graphics template".to_owned()),
        };
        self.add_styled_title(ui, "Add title from template", |title, height| {
            text.clone_into(&mut title.text);
            title.alignment = alignment;
            #[allow(clippy::cast_precision_loss)]
            {
                title.font_size = (height as f32 * share).max(12.0);
            }
            title.background = Some(RgbaColor {
                red: 0.055,
                green: 0.075,
                blue: 0.11,
                alpha: 0.84,
            });
        })
    }

    /// Adds a shape graphic at the playhead: a title with no text and one
    /// shape of `kind` (a rectangle, ellipse or polygon) in the middle of
    /// the frame (`docs/QUESTIONS.md`, "Shape graphics, polygons and
    /// gradients (#721)").
    pub(super) fn add_shape_graphic(&self, ui: &PrismStudio, kind: &str) -> Result<(), String> {
        let kind = prism_project::TitleShapeKind::from_name(kind)
            .filter(|kind| *kind != prism_project::TitleShapeKind::Line)
            .ok_or("Unknown shape")?;
        let shape = prism_project::TitleShape {
            kind,
            center: [0.5, 0.5],
            size: [0.3, 0.3],
            sides: if kind == prism_project::TitleShapeKind::Polygon {
                6
            } else {
                0
            },
            ..prism_project::TitleShape::BAR
        };
        let (sequence_id, mut title) = self.new_title(|_, _| {})?;
        title.text.clear();
        let style = TitleStyle {
            shapes: vec![shape],
            ..TitleStyle::DEFAULT
        };
        self.insert_graphic(ui, sequence_id, title, style, "Add shape")
    }

    fn add_styled_title(
        &self,
        ui: &PrismStudio,
        label: &str,
        style: impl FnOnce(&mut Title, u32),
    ) -> Result<(), String> {
        let (sequence_id, title) = self.new_title(style)?;
        self.insert_graphic(ui, sequence_id, title, TitleStyle::DEFAULT, label)
    }

    /// A new white title at the playhead in the active sequence, shaped by
    /// `style` (given the frame height).
    fn new_title(
        &self,
        style: impl FnOnce(&mut Title, u32),
    ) -> Result<(SequenceId, Title), String> {
        let (sequence_id, title_number, height) = {
            let project = self.project.borrow();
            let project = project.as_ref().ok_or("Open a project first")?;
            let sequence = project.active_sequence().ok_or("No sequence available")?;
            let height = project
                .sequence_canvas(sequence.id)
                .map_or(1080, |canvas| canvas.height);
            (sequence.id, sequence.titles.len() + 1, height)
        };
        let mut title = Title {
            id: TitleId::new(),
            text: format!("Title {title_number}"),
            font_family: "Inter".to_owned(),
            font_size: 64.0,
            font_weight: TitleFontWeight::Bold,
            alignment: TitleAlignment::Center,
            fill: RgbaColor {
                red: 1.0,
                green: 1.0,
                blue: 1.0,
                alpha: 1.0,
            },
            stroke: None,
            background: None,
            start: self.playhead.get(),
            duration: RationalTime::from_integer(3),
        };
        style(&mut title, height);
        Ok((sequence_id, title))
    }

    pub(super) fn duplicate_graphic(&self, ui: &PrismStudio) -> Result<(), String> {
        let index =
            usize::try_from(ui.get_selected_title_index()).map_err(|_| "Select a title first")?;
        let (sequence, mut title, style) = self
            .project
            .borrow()
            .as_ref()
            .and_then(|project| {
                let sequence = project.active_sequence()?;
                let title = sequence.titles.get(index)?.clone();
                let style = project.title_style(title.id);
                Some((sequence.id, title, style))
            })
            .ok_or("Selected title is unavailable")?;
        title.id = TitleId::new();
        title.start = self.playhead.get();
        self.insert_graphic(ui, sequence, title, style, "Duplicate title")
    }

    pub(super) fn insert_graphic(
        &self,
        ui: &PrismStudio,
        sequence_id: SequenceId,
        title: Title,
        style: TitleStyle,
        label: &str,
    ) -> Result<(), String> {
        let id = title.id;
        let mut commands = vec![Command::AddTitle { sequence_id, title }];
        if style != TitleStyle::DEFAULT {
            commands.push(Command::SetTitleStyle {
                sequence_id,
                title_id: id,
                style,
            });
        }
        self.commit_commands(ui, commands, label)?;
        let index = self
            .project
            .borrow()
            .as_ref()
            .and_then(|project| project.sequences.get(&sequence_id))
            .and_then(|sequence| sequence.titles.iter().position(|title| title.id == id))
            .and_then(|index| i32::try_from(index).ok())
            .unwrap_or(-1);
        self.show_graphic(ui, index);
        Ok(())
    }

    pub(super) fn show_graphic(&self, ui: &PrismStudio, index: i32) {
        ui.set_selected_title_index(index);
        if !ui.get_inspector_open() || ui.get_inspector_tab().as_str() != "Selection Properties" {
            ui.set_inspector_tab("Properties".into());
        }
        ui.set_inspector_open(true);
        ui.set_inspector_section("Title".into());
        self.update_title_inspector(ui);
    }

    pub(super) fn update_title_inspector(&self, ui: &PrismStudio) {
        let project = self.project.borrow();
        let titles = project
            .as_ref()
            .and_then(|project| project.active_sequence())
            .map(|sequence| sequence.titles.as_slice())
            .unwrap_or_default();
        ui.set_title_count(i32::try_from(titles.len()).unwrap_or(i32::MAX));
        let index = usize::try_from(ui.get_selected_title_index()).ok();
        let selected = index.and_then(|index| titles.get(index));
        if let Some(title) = selected {
            ui.set_title_text(title.text.clone().into());
            ui.set_title_font_family(title.font_family.clone().into());
            ui.set_title_font_size(title.font_size.to_string().into());
            ui.set_title_font_weight(
                match title.font_weight {
                    TitleFontWeight::Regular => "Regular",
                    TitleFontWeight::Bold => "Bold",
                }
                .into(),
            );
            ui.set_title_alignment(
                match title.alignment {
                    TitleAlignment::Left => "Left",
                    TitleAlignment::Center => "Center",
                    TitleAlignment::Right => "Right",
                }
                .into(),
            );
            ui.set_title_fill(format_title_color(title.fill).into());
            ui.set_title_stroke_enabled(title.stroke.is_some());
            if let Some(stroke) = title.stroke {
                ui.set_title_stroke_color(format_title_color(stroke.color).into());
                ui.set_title_stroke_width(stroke.width.to_string().into());
            }
            ui.set_title_background_enabled(title.background.is_some());
            if let Some(background) = title.background {
                ui.set_title_background(format_title_color(background).into());
            }
            ui.set_title_start(timing_text(title.start));
            ui.set_title_duration(timing_text(title.duration));
            let style = project
                .as_ref()
                .map(|project| project.title_style(title.id))
                .unwrap_or_default();
            let shadow = style.shadow;
            ui.set_title_style_draft(style);
            ui.set_title_shadow_color(format_title_color(shadow.map_or(
                prism_project::RgbaColor {
                    red: 0.0,
                    green: 0.0,
                    blue: 0.0,
                    alpha: 0.75,
                },
                |shadow| shadow.color,
            )));
        } else {
            ui.set_selected_title_index(-1);
        }
    }

    /// The playhead as time into the selected title, for its keyframes
    /// (#714): `None` without a title or while the playhead is outside it.
    pub(super) fn title_keyframe_time(&self, ui: &PrismStudio) -> Option<RationalTime> {
        let index = usize::try_from(ui.get_selected_title_index()).ok()?;
        let project = self.project.borrow();
        let title = project.as_ref()?.active_sequence()?.titles.get(index)?;
        let local = self.playhead.get().checked_sub(title.start).ok()?;
        (local.is_non_negative() && local < title.duration).then_some(local)
    }

    pub(super) fn apply_title(&self, ui: &PrismStudio) -> Result<(), String> {
        let index = usize::try_from(ui.get_selected_title_index())
            .map_err(|_| "Select a title first".to_owned())?;
        let (sequence_id, id) = self
            .project
            .borrow()
            .as_ref()
            .and_then(|project| project.active_sequence())
            .and_then(|sequence| {
                sequence
                    .titles
                    .get(index)
                    .map(|title| (sequence.id, title.id))
            })
            .ok_or_else(|| "Selected title is unavailable".to_owned())?;
        let text = ui.get_title_text().trim().to_owned();
        let font_family = ui.get_title_font_family().trim().to_owned();
        let font_size = parse_positive_title_float(ui.get_title_font_size().as_str(), "Font size")?;
        let stroke = if ui.get_title_stroke_enabled() {
            Some(TitleStroke {
                color: parse_title_color(ui.get_title_stroke_color().as_str())?,
                width: parse_positive_title_float(
                    ui.get_title_stroke_width().as_str(),
                    "Stroke width",
                )?,
            })
        } else {
            None
        };
        let background = ui
            .get_title_background_enabled()
            .then(|| parse_title_color(ui.get_title_background().as_str()))
            .transpose()?;
        let title = Title {
            id,
            text,
            font_family,
            font_size,
            font_weight: match ui.get_title_font_weight().as_str() {
                "Regular" => TitleFontWeight::Regular,
                "Bold" => TitleFontWeight::Bold,
                _ => return Err("Choose Regular or Bold font weight".to_owned()),
            },
            alignment: match ui.get_title_alignment().as_str() {
                "Left" => TitleAlignment::Left,
                "Center" => TitleAlignment::Center,
                "Right" => TitleAlignment::Right,
                _ => return Err("Choose Left, Center, or Right alignment".to_owned()),
            },
            fill: parse_title_color(ui.get_title_fill().as_str())?,
            stroke,
            background,
            start: parse_timing(ui.get_title_start().as_str())?,
            duration: parse_timing(ui.get_title_duration().as_str())?,
        };
        if !title.is_valid() {
            return Err("Title text, timing, typography, or colors are invalid".to_owned());
        }
        let mut style = ui.title_style_draft();
        if !title.has_text() && style.shapes.is_empty() {
            return Err("A title needs text or a shape".to_owned());
        }
        if let Some(shadow) = &mut style.shadow {
            shadow.color = parse_title_color(&ui.title_shadow_color())?;
        }
        if !style.is_valid() {
            return Err("Title spacing, offset, or shadow is out of range".to_owned());
        }
        self.commit_commands(
            ui,
            vec![
                Command::UpdateTitle { sequence_id, title },
                Command::SetTitleStyle {
                    sequence_id,
                    title_id: id,
                    style,
                },
            ],
            "Update title",
        )?;
        self.update_title_inspector(ui);
        Ok(())
    }

    pub(super) fn delete_title(&self, ui: &PrismStudio) -> Result<(), String> {
        let index = usize::try_from(ui.get_selected_title_index())
            .map_err(|_| "Select a title first".to_owned())?;
        let (sequence_id, title_id) = self
            .project
            .borrow()
            .as_ref()
            .and_then(|project| project.active_sequence())
            .and_then(|sequence| {
                sequence
                    .titles
                    .get(index)
                    .map(|title| (sequence.id, title.id))
            })
            .ok_or_else(|| "Selected title is unavailable".to_owned())?;
        self.commit(
            ui,
            Command::DeleteTitle {
                sequence_id,
                title_id,
            },
            "Delete title",
        )?;
        let remaining = self
            .project
            .borrow()
            .as_ref()
            .and_then(|project| project.active_sequence())
            .map_or(0, |sequence| sequence.titles.len());
        ui.set_selected_title_index(if remaining == 0 {
            -1
        } else {
            i32::try_from(index.min(remaining - 1)).unwrap_or(-1)
        });
        self.update_title_inspector(ui);
        Ok(())
    }
}
