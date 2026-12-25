// Copies the finished canvas into a texture for display. Each byte b is
// written as b / 255, which an Rgba8Unorm texture stores back as b.

struct Params {
    width: u32,
    height: u32,
    unused0: u32,
    unused1: u32,
}

@group(0) @binding(0) var<uniform> params: Params;
@group(0) @binding(1) var<storage, read> canvas: array<u32>;
@group(0) @binding(2) var destination: texture_storage_2d<rgba8unorm, write>;

@compute @workgroup_size(16, 16)
fn main(@builtin(global_invocation_id) id: vec3<u32>) {
    if (id.x >= params.width || id.y >= params.height) {
        return;
    }
    textureStore(destination, vec2<i32>(id.xy), unpack4x8unorm(canvas[id.y * params.width + id.x]));
}
