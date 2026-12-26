// Liquid Glass in one pass: Apple's `glassBackground` filter and the light on top of it.
//
// The optics follow QuartzCore as documented by ktiays in IPR and as put into a shader by Glass-HQ
// (both MIT); the smooth reading of the blurred picture is rust-glass's (MIT or Apache-2.0). Lengths
// are points, and distances to the edge are negative inside. Generated in front of this file: `Glass`,
// with the recipe of the shape. See glass.rs.

@group(0) @binding(0) var<uniform> glass: Glass;
@group(1) @binding(0) var sharp: texture_2d<f32>;
@group(1) @binding(1) var soft: texture_2d<f32>;
@group(1) @binding(2) var smooth_sampler: sampler;

const LUMA = vec3f(0.2126, 0.7152, 0.0722);
// How much further than a circle an Apple corner reaches.
const EXPANSION = 1.516390;

struct Vertex {
    @builtin(position) position: vec4f,
}

@vertex
fn vs_main(@builtin(vertex_index) index: u32) -> Vertex {
    let corner = vec2f(f32(index & 1u), f32(index >> 1u)) * 2.0 - 1.0;
    let at = glass.centre + corner * (glass.half_size + glass.outset) / glass.pixel;
    let unit = at / glass.screen;
    return Vertex(vec4f(unit.x * 2.0 - 1.0, 1.0 - unit.y * 2.0, 0.0, 1.0));
}

fn matrix_of(rows: array<vec4f, 3>, c: vec3f) -> vec3f {
    let v = vec4f(c, 1.0);
    return vec3f(dot(rows[0], v), dot(rows[1], v), dot(rows[2], v));
}

// ---- The shape ----

struct Edge {
    distance: f32,
    normal: vec2f,
}

// A corner whose curve eases into the straight sides. On a side too short for the ease it turns into
// a circle's.
fn shape(p: vec2f) -> Edge {
    let side = select(vec2f(1.0), vec2f(-1.0), p < vec2f(0.0));
    let half_size = glass.half_size;
    let radius = max(glass.radius, 0.001);
    let extent = radius * EXPANSION;
    let short = saturate((EXPANSION - half_size / radius) / (EXPANSION - 1.0));
    // A capsule has round ends, as in the painter's own corners.
    let circle = max(short, 1.0 - 4.0 * (1.0 - short.yx));
    let inset = mix(extent, radius, max(circle.x, circle.y));
    let q = abs(p) - half_size + inset;
    let u = max(vec2f(0.0), (abs(p) - half_size + extent) / extent);
    let along = length(u);
    let high = max(u.x, u.y);
    let t = min(u.x, u.y) / max(high, 1e-6);
    let ease = (((-0.5398552 * t + 1.8142069) * t - 1.9336953) * t + 0.3369532) * t + 0.4460091;
    let eased = along + 1.0 - 1.0 / (1.0 - t * t * saturate(along) * ease);
    let round = length(max(EXPANSION * u - (EXPANSION - 1.0), vec2f(0.0))) / EXPANSION
        + 1.0 - 1.0 / EXPANSION;
    let both = mix(vec2f(eased), vec2f(round), circle);
    let turn = select(-1.0, 1.0, u.y > u.x);
    let contour = mix(both.x, both.y, saturate(0.5 - turn + turn * t)) - 1.0;
    let outside = max(vec2f(0.0), q);
    var normal = select(vec2f(0.0, 1.0), vec2f(1.0, 0.0), q.x > q.y);
    if (dot(outside, outside) > 0.0) {
        normal = normalize(outside);
    }
    normal *= side;
    let ellipse = vec2f(p.x, half_size.x * p.y / half_size.y);
    if (glass.ovalization > 0.0 && dot(ellipse, ellipse) > 0.0) {
        normal = normalize(mix(normal, normalize(ellipse), glass.ovalization));
    }
    return Edge(min(max(q.x, q.y), 0.0) + extent * contour, normal);
}

// ---- What is behind ----

fn cubic(uv: vec2f, level: f32) -> vec3f {
    let size = vec2f(textureDimensions(soft, i32(level)));
    let x = uv * size - 0.5;
    let f = fract(x);
    let i = floor(x);
    let w0 = (1.0 - f) * (1.0 - f) * (1.0 - f) / 6.0;
    let w1 = (4.0 - 6.0 * f * f + 3.0 * f * f * f) / 6.0;
    let w3 = f * f * f / 6.0;
    let g0 = w0 + w1;
    let g1 = 1.0 - g0;
    let h0 = (i - 0.5 + w1 / g0) / size;
    let h1 = (i + 1.5 + w3 / g1) / size;
    let a = textureSampleLevel(soft, smooth_sampler, h0, level).rgb;
    let b = textureSampleLevel(soft, smooth_sampler, vec2f(h1.x, h0.y), level).rgb;
    let c = textureSampleLevel(soft, smooth_sampler, vec2f(h0.x, h1.y), level).rgb;
    let d = textureSampleLevel(soft, smooth_sampler, h1, level).rgb;
    return mix(mix(d, c, g0.x), mix(b, a, g0.x), g0.y);
}

// The picture at `p`, blurred by a radius.
fn behind(p: vec2f, radius: f32) -> vec3f {
    let px = clamp(glass.centre + p / glass.pixel, vec2f(0.5), glass.screen - 0.5);
    let uv = px / glass.texture;
    let texels = radius / glass.pixel * 1.6;
    let level = min(max(0.0, log2(select(texels, texels * 0.5 + 1.0, texels < 2.0))), glass.levels);
    let whole = floor(level);
    let part = level - whole;
    var first = vec3f(0.0);
    if (whole < 1.0) {
        first = textureSampleLevel(sharp, smooth_sampler, uv, 0.0).rgb;
    } else {
        first = cubic(uv, whole - 1.0);
    }
    if (part > 0.01) {
        first = mix(first, cubic(uv, whole), part);
    }
    return first;
}

// ---- The glass ----

// As much as a quarter circle bends: most at the edge, and nothing from `height` on.
fn bend(depth: f32, amount: f32, height: f32) -> f32 {
    let s = saturate(depth / height);
    return amount * (1.0 - sqrt((2.0 - s) * s));
}

fn blur_at(distance: f32) -> f32 {
    let inner = saturate((distance - glass.blur_depth) / (-1.0 - glass.blur_depth));
    let edge = saturate(distance + 1.0);
    var share = mix(glass.blur_at_0, glass.blur_at_1, inner);
    share -= (glass.blur_at_1 - glass.blur_at_2) * edge;
    share -= select(0.0, glass.blur_at_2 - glass.blur_at_3, distance >= 0.0);
    return glass.blur * share;
}

fn tone(c: vec3f) -> vec3f {
    let complement = 1.0 - saturate(glass.max_luma);
    let luma = dot(LUMA, c);
    let scale = saturate(1.0 - luma * complement);
    return matrix_of(glass.face, mix(vec3f(scale * luma), scale * c, 1.0 + 0.3 * (1.0 - scale)));
}

// A lens draws in what is around it.
fn through_lens(p: vec2f, edge: Edge) -> vec3f {
    let depth = max(0.0, -edge.distance);
    let ellipse = vec2f(p.x, glass.half_size.x * p.y / glass.half_size.y);
    let lean = normalize(mix(edge.normal, ellipse / max(length(ellipse), 1e-4), 0.5) + 1e-5);
    let inner = bend(depth, glass.inner_amount, glass.inner_height);
    let warp = bend(depth - inner, glass.warp_amount, glass.warp_height);
    return behind(p + inner * edge.normal + warp * lean, glass.blur);
}

// Near its edge, a lens splits white into colours.
fn lens(p: vec2f, edge: Edge) -> vec3f {
    let plain = through_lens(p, edge);
    let band = saturate(1.0 + edge.distance / glass.fringe_band);
    if (glass.fringe <= 0.0 || band <= 0.0) {
        return plain;
    }
    let n = edge.normal;
    let spread = glass.fringe * vec2f(0.966 * n.y - 0.259 * n.x, 0.966 * n.x + 0.259 * n.y);
    var sum = vec3f(0.0);
    for (var i = -2; i <= 2; i++) {
        let s = f32(i) * 0.5;
        let q = p + s * spread;
        let c = through_lens(q, shape(q));
        sum += c * vec3f(max(0.0, s), 1.0 - abs(s), max(0.0, -s));
    }
    return mix(plain, sum * vec3f(1.0 / 1.5, 0.5, 1.0 / 1.5), band);
}

fn face(p: vec2f, edge: Edge) -> vec3f {
    let distance = edge.distance;
    let depth = -distance;
    if (glass.warp_amount > 0.0) {
        return tone(lens(p, edge));
    }
    let inner = bend(depth, glass.inner_amount, glass.inner_height);
    var c = behind(p + inner * edge.normal, blur_at(inner + distance));

    if (glass.fill_lighten + glass.fill_darken + glass.fill_normal > 0.0) {
        let fill = behind(p, glass.fill_blur);
        let kept = 1.0 - glass.fill_lighten - glass.fill_darken;
        c = glass.fill_lighten * max(c, fill) + glass.fill_darken * min(c, fill) + kept * c;
        c = mix(c, fill, glass.fill_normal);
    }
    let rim = saturate(distance + 1.0) * glass.outer_opacity;
    if (rim > 0.0) {
        let outer = bend(depth, glass.outer_amount, glass.outer_height);
        c = mix(c, behind(p + outer * edge.normal, blur_at(outer + distance)), rim);
    }
    c = tone(c);
    if (glass.bleed_opacity > 0.0) {
        // Colour from beyond the edge, on large glass.
        let shift = bend(depth, glass.bleed, glass.bleed);
        let beyond = matrix_of(glass.beyond, behind(p + shift * edge.normal, glass.bleed_blur * 0.5));
        let luma = saturate(dot(c, LUMA));
        var amount = mix(1.0 - luma, luma, glass.bleed_darkens);
        amount *= amount;
        c = mix(c, beyond, amount * amount * glass.bleed_opacity * saturate(1.0 - distance));
    }
    return c;
}

// ---- Light and shadow ----

fn falloff(value: f32) -> f32 {
    let z = clamp(value, -2.0, 2.0);
    let s = z * z;
    let curve = (((-0.0005269 * s + 0.0076296) * s - 0.0482727) * s + 0.1836938) * s - 0.565899;
    return saturate(0.5 + z * curve);
}

fn lobe(depth: f32, height: f32, cosine: f32, facing: f32, hard: bool) -> f32 {
    let t = saturate(depth / height);
    var band = 1.0 - t;
    if (hard) {
        band = mix(select(0.0, 1.0, t < 1.0), 1.0 - t, 0.75);
    }
    band *= saturate(depth / glass.pixel + 0.5) * saturate((height - depth) / glass.pixel + 0.5);
    return band * saturate((facing - cosine) / max(1.0 - cosine, 1e-4));
}

fn shine(value: f32, amount: f32) -> f32 {
    return value / ((1.0 - value) * (1.0 / amount - 2.0) + 1.0);
}

// The hairline, brightest to the left and right.
fn hairline(distance: f32, normal: vec2f) -> f32 {
    let height = glass.rim_height;
    if (height <= 0.0) {
        return 0.0;
    }
    let shifted = distance + glass.rim_offset;
    let depth = -shifted;
    var radial = 1.0;
    var inner = saturate(0.5 + distance / glass.pixel);
    if (abs(height + glass.rim_offset) > 0.001) {
        let t = 1.0 - saturate(depth / height);
        radial = mix(select(0.0, 1.0, t != 0.0), t, 0.75);
        inner = saturate((shifted + height) / glass.pixel + 0.5);
    }
    let envelope = radial * inner * saturate(depth / glass.pixel + 0.5);
    let cosine = cos(glass.rim_spread);
    let lobes = saturate((vec2f(normal.x, -normal.x) - cosine) / max(1.0 - cosine, 1e-4)) * envelope;
    return shine(lobes.x, glass.rim_amount) + shine(lobes.y, glass.rim_amount);
}

fn deepen(c: vec3f, line: f32) -> vec3f {
    return c * (1.0 + glass.rim_bias * line * (3.0 - 2.0 * c));
}

@fragment
fn fs_main(@builtin(position) position: vec4f) -> @location(0) vec4f {
    let p = (position.xy - glass.centre) * glass.pixel;
    let edge = shape(p);
    let distance = edge.distance;
    let covered = saturate(0.5 - distance / glass.pixel);
    var result = vec4f(0.0);

    if (covered < 1.0 && glass.shadow > 0.0) {
        let d = shape(p - vec2f(0.0, glass.shadow_offset)).distance;
        result.a = glass.shadow * falloff(d / glass.shadow_radius);
    }
    if (covered > 0.0) {
        result = mix(result, vec4f(face(p, edge), 1.0), covered);
    }
    if (glass.edge > 0.0) {
        // One pixel wide, or a little less than a point where pixels are small.
        let width = max(glass.pixel, 0.7);
        let line = covered * saturate((distance + width) / glass.pixel + 0.5);
        result = vec4f(mix(result.rgb, vec3f(glass.edge_white) * result.a, glass.edge * line), result.a);
    }
    if (glass.ring_opacity > 0.0 && (covered > 0.0 || glass.ring_mask < 1.0)) {
        let d = shape(p - vec2f(0.0, glass.ring_offset)).distance / glass.ring_blur;
        let near = falloff(d * 0.70710678);
        let far = falloff((d + glass.ring_width / glass.ring_blur) * 0.70710678);
        let ring = glass.ring_opacity * saturate(near - far) * mix(1.0, covered, glass.ring_mask);
        result = result * (1.0 - ring) + vec4f(0.0, 0.0, 0.0, ring);
    }
    let line = hairline(distance, edge.normal);
    if (line > 1e-5) {
        var under = vec3f(0.0);
        var c = deepen(result.rgb, line);
        if (result.a < 1.0) {
            // Partly outside the glass, where it deepens the page itself.
            under = behind(p, 0.0);
            var toned = tone(under);
            toned = select(max(toned, under), min(toned, under), glass.rim_bias < 0.0);
            c += deepen(mix(under, toned, line), line) * (1.0 - result.a);
        }
        let a = result.a + (1.0 - result.a) * line;
        result = vec4f(c - (1.0 - a) * under, a);
    }
    if (glass.highlight > 0.0 && distance < glass.pixel) {
        let cosine = cos(glass.highlight_spread);
        let wide = cos(glass.highlight_spread * 0.65);
        var light = 0.0;
        for (var i = 0; i < 2; i++) {
            let up = f32(i) * 2.0 - 1.0;
            light += shine(lobe(-distance, 1.0, cosine, edge.normal.y * up, true), 0.5);
            light += shine(lobe(-distance, 8.0, wide, edge.normal.y * up, false), 0.075);
        }
        light = saturate(light * glass.highlight);
        // It brightens what is there and deepens its colour. No white is laid over it.
        let luma = dot(result.rgb, LUMA);
        let vivid = glass.highlight_saturation * (result.rgb - luma) + glass.highlight_gain * luma
            + glass.highlight_lift * result.a;
        result = vec4f(mix(result.rgb, clamp(vivid, vec3f(0.0), vec3f(result.a)), light), result.a);
    }
    // Half a step of noise, so that wide blurs show no bands.
    let noise = fract(52.9829189 * fract(dot(position.xy, vec2f(0.06711056, 0.00583715)))) - 0.5;
    result = vec4f(result.rgb + noise / 255.0 * covered, result.a);
    var shown = glass.opacity;
    if (glass.fade > 0.0) {
        let up = saturate((glass.half_size.y - p.y) / glass.fade);
        shown *= up * up * (3.0 - 2.0 * up);
    }
    return saturate(result) * shown;
}
