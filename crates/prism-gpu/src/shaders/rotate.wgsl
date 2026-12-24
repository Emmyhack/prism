// `rotate` with bilinear sampling through 16.16 fixed-point coordinates, as
// the CPU does it. The final mix needs 41 bits, so it is carried in two
// 32-bit halves.

struct Params {
    in_width: i32,
    in_height: i32,
    out_width: i32,
    out_height: i32,
    cos: i32,
    sin: i32,
    origin_x: i32,
    origin_y: i32,
}

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read> source: array<u32>;
@group(0) @binding(2) var<storage, read_write> destination: array<u32>;

fn channel(value: u32, index: u32) -> u32 {
    return (value >> (index * 8u)) & 255u;
}

// ((a * s0 + b * s1) >> 32) for a, b <= 65536 and s0, s1 < 2^24.
fn mix_high(a: u32, s0: u32, b: u32, s1: u32) -> u32 {
    let high = a * (s0 >> 12u) + b * (s1 >> 12u);
    let low = a * (s0 & 4095u) + b * (s1 & 4095u);
    let shifted = (high & 0xFFFFFu) << 12u;
    let sum = shifted + low;
    let carry = select(0u, 1u, sum < shifted);
    return (high >> 20u) + carry;
}

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    let i = i32(id.x);
    let j = i32(id.y);
    if (i >= params.out_width || j >= params.out_height) {
        return;
    }
    let x = params.origin_x + j * params.sin + i * params.cos;
    let y = params.origin_y + j * params.cos - i * params.sin;
    let x1 = x >> 16u;
    let y1 = y >> 16u;
    var result = 0u;
    if (x1 >= -1 && x1 <= params.in_width && y1 >= -1 && y1 <= params.in_height) {
        let max_x = params.in_width - 1;
        let max_y = params.in_height - 1;
        let int_x = clamp(x1, 0, max_x);
        let int_y = clamp(y1, 0, max_y);
        let frac_x = u32(x & 0xFFFF);
        let frac_y = u32(y & 0xFFFF);
        let int_x1 = min(int_x + 1, max_x);
        let int_y1 = min(int_y + 1, max_y);
        let p00 = source[int_y * params.in_width + int_x];
        let p01 = source[int_y * params.in_width + int_x1];
        let p10 = source[int_y1 * params.in_width + int_x];
        let p11 = source[int_y1 * params.in_width + int_x1];
        for (var c = 0u; c < 4u; c = c + 1u) {
            let s0 = (65536u - frac_x) * channel(p00, c) + frac_x * channel(p01, c);
            let s1 = (65536u - frac_x) * channel(p10, c) + frac_x * channel(p11, c);
            result = result | ((mix_high(65536u - frac_y, s0, frac_y, s1) & 255u) << (c * 8u));
        }
    }
    destination[id.y * u32(params.out_width) + id.x] = result;
}
