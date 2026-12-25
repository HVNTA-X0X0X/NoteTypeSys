// One picture of the window that grows out of a small place in another, or shrinks back into it.

struct Zoom {
    // Left, top, right and bottom, in pixels.
    region: vec4f,
    small: vec4f,
    now: vec4f,
    texture: vec2f,
    screen: vec2f,
    // Of the corners, how far it is open, how much of it shows, pixels to a point.
    radius: f32,
    open: f32,
    seen: f32,
    scale: f32,
}

@group(0) @binding(0) var<uniform> zoom: Zoom;
@group(0) @binding(1) var under: texture_2d<f32>;
@group(0) @binding(2) var over: texture_2d<f32>;
@group(0) @binding(3) var smooth_sampler: sampler;

@vertex
fn vs_zoom(@builtin(vertex_index) index: u32) -> @builtin(position) vec4f {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u));
    let unit = mix(zoom.region.xy, zoom.region.zw, corner) / zoom.screen;
    return vec4f(unit.x * 2.0 - 1.0, 1.0 - unit.y * 2.0, 0.0, 1.0);
}

fn beneath(at: vec2f) -> vec3f {
    return textureSampleLevel(under, smooth_sampler, at / zoom.texture, 0.0).rgb;
}

fn above(at: vec2f) -> vec3f {
    let inside = clamp(at, zoom.region.xy + 0.5, zoom.region.zw - 0.5);
    return textureSampleLevel(over, smooth_sampler, inside / zoom.texture, 0.0).rgb;
}

@fragment
fn fs_zoom(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let at = position.xy;
    let size = zoom.now.zw - zoom.now.xy;
    let whole = zoom.region.zw - zoom.region.xy;
    let middle = (zoom.now.xy + zoom.now.zw) * 0.5;

    let q = abs(at - middle) - size * 0.5 + zoom.radius;
    let edge = length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - zoom.radius;

    // What it lies on, a little darker the further it is open, with its shadow.
    let far = max(edge, 0.0) / (26.0 * zoom.scale);
    let shadow = 0.13 * exp(-far * far) * min(zoom.open * 5.0, 1.0);
    let ground = beneath(at) * (1.0 - (0.06 * zoom.open + shadow) * zoom.seen);
    if edge > 0.5 {
        return vec4f(ground, 1.0);
    }

    // The large picture fills the shape from its top. Read finely, it does not flicker when small.
    let shrink = max(size.x / whole.x, size.y / whole.y);
    let anchor = vec2f((zoom.region.x + zoom.region.z) * 0.5, zoom.region.y);
    let read = anchor + (at - vec2f(middle.x, zoom.now.y)) / shrink;
    var large = above(read);
    if shrink < 0.7 {
        large = vec3f(0.0);
        for (var i = 0; i < 16; i++) {
            let tap = (vec2f(f32(i % 4), f32(i / 4)) - 1.5) * 0.25 / shrink;
            large += above(read + tap) / 16.0;
        }
    }
    // It starts out as what was clicked.
    let place = (at - zoom.now.xy) / size;
    let first = beneath(mix(zoom.small.xy, zoom.small.zw, place));
    let line = smoothstep(-1.2 * zoom.scale, 0.0, edge) * 0.16 * min(8.0 * (1.0 - zoom.open), 1.0);
    let color = mix(mix(first, large, smoothstep(0.0, 0.5, zoom.open)), vec3f(0.6), line);
    let cover = saturate(0.5 - edge) * zoom.seen;
    return vec4f(mix(ground, color, cover), 1.0);
}
