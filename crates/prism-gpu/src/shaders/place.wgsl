// Lays a layer on a transparent canvas, as `place_clip_layer` does: each
// covered pixel keeps the layer's colour and its faded alpha (from the
// CPU's table); pixels faded to nothing stay clear.

struct Params {
    canvas_width: u32,
    canvas_height: u32,
    layer_width: u32,
    layer_height: u32,
    left: i32,
    top: i32,
    unused0: u32,
    unused1: u32,
}

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read> layer: array<u32>;
@group(0) @binding(2) var<storage, read> faded: array<u32, 256>;
@group(0) @binding(3) var<storage, read_write> destination: array<u32>;

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= params.canvas_width || id.y >= params.canvas_height) {
        return;
    }
    let index = id.y * params.canvas_width + id.x;
    let lx = i32(id.x) - params.left;
    let ly = i32(id.y) - params.top;
    var result = 0u;
    if (lx >= 0 && ly >= 0 && lx < i32(params.layer_width) && ly < i32(params.layer_height)) {
        let over = layer[u32(ly) * params.layer_width + u32(lx)];
        let alpha = faded[over >> 24u];
        if (alpha != 0u) {
            result = (over & 0xFFFFFFu) | (alpha << 24u);
        }
    }
    destination[index] = result;
}
