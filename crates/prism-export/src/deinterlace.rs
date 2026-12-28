//! Deinterlacing in export (`docs/QUESTIONS.md`, "Interlaced sources
//! (#624)"): every interlaced input's picture becomes whole frames where
//! it enters the filter graph.

use std::ffi::OsString;
use std::path::{Path, PathBuf};

/// Rewrites the `-filter_complex` graph in `arguments` so each interlaced
/// `-i` input is deinterlaced first. With `ffprobe`, inputs not yet
/// inspected are inspected; one that is not is left as it is.
pub(crate) fn deinterlace_arguments(ffprobe: Option<&Path>, arguments: &mut [OsString]) {
    let inputs: Vec<PathBuf> = arguments
        .windows(2)
        .filter(|pair| pair[0] == "-i")
        .map(|pair| PathBuf::from(&pair[1]))
        .collect();
    let mut orders = Vec::with_capacity(inputs.len());
    for path in &inputs {
        let order = if path.is_file() && !prism_media::is_still_image(path) {
            prism_media::known_field_order(path).or_else(|| {
                // Inspecting records the order.
                ffprobe
                    .and_then(|ffprobe| {
                        prism_media::FfprobeInspector::new(ffprobe)
                            .inspect(path)
                            .ok()
                    })
                    .and(prism_media::known_field_order(path))
            })
        } else {
            None
        };
        orders.push(order.map_or("", prism_media::FieldOrder::deinterlace_filter));
    }
    if orders.iter().all(|filter| filter.is_empty()) {
        return;
    }
    let Some(at) = arguments
        .iter()
        .position(|argument| argument == "-filter_complex")
    else {
        return;
    };
    if let Some(graph) = arguments.get_mut(at + 1) {
        let rewritten = prism_media::deinterlace_graph(&graph.to_string_lossy(), |input| {
            orders.get(input).copied().unwrap_or("")
        });
        *graph = OsString::from(rewritten);
    }
}

/// Inspects each of the project's media files whose field order is not yet
/// known, so decoders started later (the GPU export's) can deinterlace.
pub(crate) fn learn_field_orders(ffprobe: &Path, project: &prism_project::Project) {
    for source in project.media.values() {
        let path = Path::new(&source.source_path);
        if path.is_file()
            && !prism_media::is_still_image(path)
            && prism_media::known_field_order(path).is_none()
        {
            let _ = prism_media::FfprobeInspector::new(ffprobe).inspect(path);
        }
    }
}

/// Puts `project`'s hand-set field orders (Interpret Footage, #652) ahead
/// of what each file says, for the export about to run.
pub(crate) fn apply_field_orders(project: &prism_project::Project) {
    prism_media::set_field_order_overrides(field_orders(project));
}

/// Every source file of `project` with its hand-set field order, or
/// `None` where the file's own is used.
#[must_use]
pub fn field_orders(
    project: &prism_project::Project,
) -> Vec<(PathBuf, Option<prism_media::FieldOrder>)> {
    project
        .media
        .iter()
        .map(|(media_id, asset)| {
            let order = project
                .media_field_order(*media_id)
                .map(|order| match order {
                    prism_project::MediaFieldOrder::Progressive => {
                        prism_media::FieldOrder::Progressive
                    }
                    prism_project::MediaFieldOrder::UpperFirst => {
                        prism_media::FieldOrder::UpperFirst
                    }
                    prism_project::MediaFieldOrder::LowerFirst => {
                        prism_media::FieldOrder::LowerFirst
                    }
                });
            (PathBuf::from(&asset.source_path), order)
        })
        .collect()
}
