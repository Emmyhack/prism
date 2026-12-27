// Mixes the incoming picture into the outgoing one as
// `prism_render::mix_transition` does: a dissolve or dip by 8.8 shares, a
// wipe by each coordinate's share and an iris or clock wipe by each
// pixel's (truncated), a push or slide by moving whole pixels.

struct Params {
    width: u32,
    height: u32,
    // 0: shares, 1: wipe, 2: push, 3: slide, 4: iris or clock wipe.
    mode: u32,
    horizontal: u32,
    entering_low: u32,
    offset: u32,
    share_out: u32,
    share_in: u32,
    share_colour: u32,
    colour: u32,
    unused0: u32,
    unused1: u32,
}

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read> outgoing: array<u32>;
@group(0) @binding(2) var<storage, read> incoming: array<u32>;
@group(0) @binding(3) var<storage, read> weights: array<f32>;
@group(0) @binding(4) var<storage, read_write> destination: array<u32>;

fn channel(value: u32, index: u32) -> u32 {
    return (value >> (index * 8u)) & 255u;
}

fn at(along: u32, x: u32, y: u32) -> u32 {
    if (params.horizontal == 1u) {
        return y * params.width + along;
    }
    return along * params.width + x;
}

fn moved(x: u32, y: u32, a: u32) -> u32 {
    let push = params.mode == 2u;
    var coordinate = y;
    var size = params.height;
    if (params.horizontal == 1u) {
        coordinate = x;
        size = params.width;
    }
    let o = params.offset;
    if (params.entering_low == 1u) {
        if (coordinate >= o) {
            if (push) {
                return outgoing[at(coordinate - o, x, y)];
            }
            return a;
        }
        return incoming[at(coordinate + size - o, x, y)];
    }
    if (coordinate < size - o) {
        if (push) {
            return outgoing[at(coordinate + o, x, y)];
        }
        return a;
    }
    return incoming[at(coordinate + o - size, x, y)];
}

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= params.width || id.y >= params.height) {
        return;
    }
    let index = id.y * params.width + id.x;
    let a = outgoing[index];
    let b = incoming[index];
    var result = 0u;
    if (params.mode == 0u) {
        for (var c = 0u; c < 4u; c = c + 1u) {
            let mixed = (channel(a, c) * params.share_out
                + channel(b, c) * params.share_in
                + channel(params.colour, c) * params.share_colour
                + 128u) >> 8u;
            result = result | (min(mixed, 255u) << (c * 8u));
        }
    } else if (params.mode == 1u || params.mode == 4u) {
        var along = id.y;
        if (params.horizontal == 1u) {
            along = id.x;
        }
        if (params.mode == 4u) {
            along = index;
        }
        let weight = weights[along];
        for (var c = 0u; c < 4u; c = c + 1u) {
            let start = f32(channel(a, c));
            let end = f32(channel(b, c));
            let value = u32(clamp(start + (end - start) * weight, 0.0, 255.0));
            result = result | (value << (c * 8u));
        }
    } else {
        result = moved(id.x, id.y, a);
    }
    destination[index] = result;
}
