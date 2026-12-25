// Bicubic resampling, as the CPU's `scale` does it: for each output pixel,
// each input row's horizontal sum (in tap order), then those sums weighted
// down the column (in tap order), rounded half away from zero.

struct Params {
    in_width: u32,
    in_height: u32,
    out_width: u32,
    out_height: u32,
}

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read> source: array<u32>;
// (first input index, first weight, weight count, unused) per output column, then per row.
@group(0) @binding(2) var<storage, read> taps: array<vec4<u32>>;
@group(0) @binding(3) var<storage, read> weights: array<f32>;
@group(0) @binding(4) var<storage, read_write> destination: array<u32>;

fn unpack(value: u32) -> vec4<f32> {
    return vec4<f32>(
        f32(value & 255u),
        f32((value >> 8u) & 255u),
        f32((value >> 16u) & 255u),
        f32(value >> 24u),
    );
}

fn to_byte(value: f32) -> u32 {
    return u32(clamp(floor(value + 0.5), 0.0, 255.0));
}

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= params.out_width || id.y >= params.out_height) {
        return;
    }
    let column = taps[id.x];
    let row = taps[params.out_width + id.y];
    var sum = vec4<f32>(0.0);
    for (var r = 0u; r < row.z; r = r + 1u) {
        let y = row.x + r;
        var wide = vec4<f32>(0.0);
        for (var c = 0u; c < column.z; c = c + 1u) {
            wide = wide + unpack(source[y * params.in_width + column.x + c]) * weights[column.y + c];
        }
        sum = sum + wide * weights[row.y + r];
    }
    destination[id.y * params.out_width + id.x] = to_byte(sum.x)
        | (to_byte(sum.y) << 8u)
        | (to_byte(sum.z) << 16u)
        | (to_byte(sum.w) << 24u);
}
