// One level of the blur of glass.wgsl: thirteen taps in a diamond over the level above, whose repeated
// use is a Gaussian. The weights are QuartzCore's, after Glass-HQ (MIT).

struct Vertex {
    @builtin(position) position: vec4f,
}

struct Blur {
    // Of one texel of the level above, and the last place that holds a picture.
    texel: vec2f,
    limit: vec2f,
}

@group(0) @binding(0) var<uniform> blur: Blur;
@group(0) @binding(1) var above: texture_2d<f32>;
@group(0) @binding(2) var above_sampler: sampler;

@vertex
fn vs_blur(@builtin(vertex_index) index: u32) -> Vertex {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u)) * 4.0 - 1.0;
    return Vertex(vec4f(corner, 0.0, 1.0));
}

fn tap(uv: vec2f, x: f32, y: f32) -> vec3f {
    let at = clamp(uv + vec2f(x, y) * blur.texel, blur.texel * 0.5, blur.limit);
    return textureSampleLevel(above, above_sampler, at, 0.0).rgb;
}

@fragment
fn fs_blur(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let uv = position.xy * 2.0 * blur.texel;
    var c = tap(uv, 0.0, 0.0) * 0.105004;
    c += (tap(uv, -1.0, 0.0) + tap(uv, 1.0, 0.0) + tap(uv, 0.0, -1.0) + tap(uv, 0.0, 1.0)) * 0.089989;
    c += (tap(uv, -1.0, -1.0) + tap(uv, 1.0, -1.0) + tap(uv, -1.0, 1.0) + tap(uv, 1.0, 1.0)) * 0.077120;
    c += (tap(uv, -2.0, 0.0) + tap(uv, 2.0, 0.0) + tap(uv, 0.0, -2.0) + tap(uv, 0.0, 2.0)) * 0.056640;
    return vec4f(c, 1.0);
}
