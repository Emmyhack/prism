// Looks each pixel in an area of a picture up in a colour table: every
// colour's result under a run of colour-only effects, as FFmpeg computed it,
// packed as RGB bytes at (r + 256 g + 65536 b) * 3. Alpha is kept.

struct Params {
    width: u32,
    height: u32,
    x: u32,
    y: u32,
    area_width: u32,
    area_height: u32,
    unused0: u32,
    unused1: u32,
}

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read_write> picture: array<u32>;
@group(0) @binding(2) var<storage, read> table: array<u32>;

fn byte_at(index: u32) -> u32 {
    return (table[index >> 2u] >> ((index & 3u) * 8u)) & 255u;
}

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= params.area_width || id.y >= params.area_height) {
        return;
    }
    let x = params.x + id.x;
    let y = params.y + id.y;
    if (x >= params.width || y >= params.height) {
        return;
    }
    let index = y * params.width + x;
    let pixel = picture[index];
    let base = ((pixel & 255u) + ((pixel >> 8u) & 255u) * 256u + ((pixel >> 16u) & 255u) * 65536u) * 3u;
    picture[index] = byte_at(base)
        | (byte_at(base + 1u) << 8u)
        | (byte_at(base + 2u) << 16u)
        | (pixel & 0xFF000000u);
}
