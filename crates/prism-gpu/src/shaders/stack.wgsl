// Lays a placed layer over the canvas: each covered pixel keeps the layer's
// colour and its faded alpha (from the CPU's table), then blends over the
// canvas with `prism_compositor::composite_over`'s equation, rounding each
// channel back to a byte as `composite_rgba8` does.

struct Params {
    canvas_width: u32,
    canvas_height: u32,
    layer_width: u32,
    layer_height: u32,
    left: i32,
    top: i32,
    mode: u32,
    unused: u32,
}

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read> layer: array<u32>;
@group(0) @binding(2) var<storage, read> faded: array<u32, 256>;
@group(0) @binding(3) var<storage, read_write> canvas: array<u32>;

fn unit(value: u32, index: u32) -> f32 {
    return f32((value >> (index * 8u)) & 255u) / 255.0;
}

fn to_byte(value: f32) -> u32 {
    return u32(floor(clamp(value, 0.0, 1.0) * 255.0 + 0.5));
}

fn blended(background: f32, foreground: f32) -> f32 {
    switch params.mode {
        case 1u: { return background * foreground; }
        case 2u: { return 1.0 - (1.0 - background) * (1.0 - foreground); }
        case 3u: { return min(background + foreground, 1.0); }
        case 4u: {
            if (background <= 0.5) {
                return 2.0 * background * foreground;
            }
            return 1.0 - 2.0 * (1.0 - background) * (1.0 - foreground);
        }
        default: { return foreground; }
    }
}

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= params.canvas_width || id.y >= params.canvas_height) {
        return;
    }
    let lx = i32(id.x) - params.left;
    let ly = i32(id.y) - params.top;
    if (lx < 0 || ly < 0 || lx >= i32(params.layer_width) || ly >= i32(params.layer_height)) {
        return;
    }
    let over = layer[u32(ly) * params.layer_width + u32(lx)];
    let alpha = faded[over >> 24u];
    if (alpha == 0u) {
        return;
    }
    let index = id.y * params.canvas_width + id.x;
    let below = canvas[index];
    let fa = f32(alpha) / 255.0;
    let ba = unit(below, 3u);
    let oa = fa + ba * (1.0 - fa);
    if (oa <= 1.1920929e-7) {
        canvas[index] = 0u;
        return;
    }
    var result = to_byte(oa) << 24u;
    for (var c = 0u; c < 3u; c = c + 1u) {
        let b = unit(below, c);
        let f = unit(over, c);
        let value = ((1.0 - fa) * ba * b + (1.0 - ba) * fa * f + fa * ba * blended(b, f)) / oa;
        result = result | (to_byte(value) << (c * 8u));
    }
    canvas[index] = result;
}
