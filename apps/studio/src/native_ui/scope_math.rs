//! Scope math: luma histogram, luma and RGB waveforms and the
//! vectorscope, from RGBA frames.

use super::LumaScopeColumn;

pub(super) fn luma_scope(rgba: &[u8], bin_count: usize, sample_ceiling: usize) -> Vec<f32> {
    if bin_count == 0 || sample_ceiling == 0 || rgba.len() < 4 {
        return Vec::new();
    }
    let pixel_count = rgba.len() / 4;
    let stride = pixel_count.div_ceil(sample_ceiling).max(1);
    let mut bins = vec![0_u32; bin_count];
    for pixel in rgba.chunks_exact(4).step_by(stride) {
        let luma =
            (u32::from(pixel[0]) * 54 + u32::from(pixel[1]) * 183 + u32::from(pixel[2]) * 19) >> 8;
        let index = (usize::try_from(luma).unwrap_or(255) * bin_count / 256).min(bin_count - 1);
        bins[index] = bins[index].saturating_add(1);
    }
    let peak = bins.iter().copied().max().unwrap_or(0);
    if peak == 0 {
        return vec![0.0; bin_count];
    }
    #[allow(clippy::cast_precision_loss)]
    bins.into_iter()
        .map(|count| count as f32 / peak as f32)
        .collect()
}

fn pixel_luma(pixel: &[u8]) -> f32 {
    let value =
        (u32::from(pixel[0]) * 54 + u32::from(pixel[1]) * 183 + u32::from(pixel[2]) * 19) >> 8;
    #[allow(clippy::cast_precision_loss)]
    let normalized = value as f32 / 255.0;
    normalized
}

pub(super) fn luma_waveform(
    rgba: &[u8],
    width: u32,
    height: u32,
    column_count: usize,
    sample_ceiling: usize,
) -> Vec<LumaScopeColumn> {
    channel_waveform(
        rgba,
        width,
        height,
        column_count,
        sample_ceiling,
        pixel_luma,
    )
}

/// The RGB parade: red, green and blue waveforms of `column_count` columns
/// each, one after another.
pub(super) fn rgb_parade(
    rgba: &[u8],
    width: u32,
    height: u32,
    column_count: usize,
    sample_ceiling: usize,
) -> Vec<LumaScopeColumn> {
    #[allow(clippy::cast_precision_loss)]
    let channel = |index: usize| move |pixel: &[u8]| f32::from(pixel[index]) / 255.0;
    let per_channel = sample_ceiling / 3;
    let mut parade = channel_waveform(rgba, width, height, column_count, per_channel, channel(0));
    parade.extend(channel_waveform(
        rgba,
        width,
        height,
        column_count,
        per_channel,
        channel(1),
    ));
    parade.extend(channel_waveform(
        rgba,
        width,
        height,
        column_count,
        per_channel,
        channel(2),
    ));
    parade
}

/// Per column of the picture, the lowest and highest `value` (0 to 1) of the
/// sampled pixels.
fn channel_waveform(
    rgba: &[u8],
    width: u32,
    height: u32,
    column_count: usize,
    sample_ceiling: usize,
    value: impl Fn(&[u8]) -> f32,
) -> Vec<LumaScopeColumn> {
    let Ok(width) = usize::try_from(width) else {
        return Vec::new();
    };
    let Ok(height) = usize::try_from(height) else {
        return Vec::new();
    };
    if width == 0
        || height == 0
        || column_count == 0
        || sample_ceiling == 0
        || rgba.len() < width.saturating_mul(height).saturating_mul(4)
    {
        return Vec::new();
    }
    let samples_per_column = sample_ceiling.div_ceil(column_count).max(1);
    let row_stride = height.div_ceil(samples_per_column).max(1);
    (0..column_count)
        .map(|column| {
            let x = column.saturating_mul(width) / column_count;
            let mut low = 1.0_f32;
            let mut high = 0.0_f32;
            for y in (0..height).step_by(row_stride) {
                let offset = (y.saturating_mul(width).saturating_add(x)).saturating_mul(4);
                let sample = value(&rgba[offset..offset + 4]);
                low = low.min(sample);
                high = high.max(sample);
            }
            LumaScopeColumn { low, high }
        })
        .collect()
}

pub(super) fn vectorscope(rgba: &[u8], axis_bins: usize, sample_ceiling: usize) -> Vec<f32> {
    if axis_bins == 0 || sample_ceiling == 0 || rgba.len() < 4 {
        return Vec::new();
    }
    let pixel_count = rgba.len() / 4;
    let stride = pixel_count.div_ceil(sample_ceiling).max(1);
    let mut bins = vec![0_u32; axis_bins.saturating_mul(axis_bins)];
    for pixel in rgba.chunks_exact(4).step_by(stride) {
        let red = f32::from(pixel[0]) / 255.0;
        let green = f32::from(pixel[1]) / 255.0;
        let blue = f32::from(pixel[2]) / 255.0;
        let chroma_u = (-0.1146 * red - 0.3854 * green + 0.5 * blue + 0.5).clamp(0.0, 1.0);
        let chroma_v = (0.5 * red - 0.4542 * green - 0.0458 * blue + 0.5).clamp(0.0, 1.0);
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_precision_loss,
            clippy::cast_sign_loss
        )]
        let x = (chroma_u * axis_bins as f32).floor() as usize;
        #[allow(
            clippy::cast_possible_truncation,
            clippy::cast_precision_loss,
            clippy::cast_sign_loss
        )]
        let y = ((1.0 - chroma_v) * axis_bins as f32).floor() as usize;
        let index = y.min(axis_bins - 1).saturating_mul(axis_bins) + x.min(axis_bins - 1);
        bins[index] = bins[index].saturating_add(1);
    }
    let peak = bins.iter().copied().max().unwrap_or(0);
    if peak == 0 {
        return vec![0.0; bins.len()];
    }
    #[allow(clippy::cast_precision_loss)]
    bins.into_iter()
        .map(|count| count as f32 / peak as f32)
        .collect()
}
