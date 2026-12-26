// Replaces each pixel's alpha with the mask's alpha at the same place: an
// adjustment layer's mask (#562) over its graded copy of the canvas.

struct Params {
    width: u32,
    height: u32,
    unused0: u32,
    unused1: u32,
}

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read_write> picture: array<u32>;
@group(0) @binding(2) var<storage, read> mask: array<u32>;

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= params.width || id.y >= params.height) {
        return;
    }
    let index = id.y * params.width + id.x;
    picture[index] = (picture[index] & 0x00FFFFFFu) | (mask[index] & 0xFF000000u);
}
