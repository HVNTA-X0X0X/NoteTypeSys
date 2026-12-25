//! Pure-Rust GPU Ink WGSL Shader & POD Geometry Layouts (`notesys-renderer`).
//!
//! Evaluates zero-streak max-coverage capsule SDF highlighters, procedural paper-tooth
//! graphite/coloured pencils, wax crayon, and wet-edge capillary watercolour washes directly
//! in a single WGSL fragment shader using `@builtin(position)` physical pixel coordinates,
//! with zero CPU RGBA rasterization and zero `unsafe` code.

/// Maximum capsules packed into a single GPU ink batch.
pub const MAX_GPU_CAPSULES: usize = 256;

/// Hardware WGSL ink shader brush modes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum GpuInkBrush {
    /// Zero-streak max-coverage capsule SDF highlighter.
    #[default]
    Highlighter = 0,
    /// STAEDTLER HB fine graphite with subtle paper tooth.
    PencilHb = 1,
    /// Soft 6B dark graphite with richer tooth and softer edges.
    PencilSixB = 2,
    /// Waxy coloured pencil with medium-coarse tooth.
    PencilColoured = 3,
    /// Broad rough wax crayon with heavy high-contrast tooth.
    PencilCrayon = 4,
    /// Soft translucent watercolour wash with darker capillary wet-edge rim.
    Watercolour = 5,
}

impl GpuInkBrush {
    #[inline]
    pub const fn as_u32(self) -> u32 {
        self as u32
    }

    /// Default procedural paper-grain frequency scale for this brush medium.
    #[inline]
    pub const fn default_grain_scale(self) -> f32 {
        match self {
            Self::Highlighter => 1.0,
            Self::PencilHb => 0.42,
            Self::PencilSixB => 0.34,
            Self::PencilColoured => 0.30,
            Self::PencilCrayon => 0.22,
            Self::Watercolour => 0.16,
        }
    }
}

/// Unified WGSL shader evaluating:
/// - `brush_mode == 0`: Zero-streak max-coverage capsule SDF highlighter
/// - `brush_mode == 1..=4`: Procedural 2-octave paper-tooth Graphite / Coloured Pencil / Wax Crayon
/// - `brush_mode == 5`: Soft wet watercolour wash with darker capillary edge pooling & granulation
pub const GPU_INK_SDF_WGSL: &str = r#"
struct InkUniform {
    color_rgba: vec4<f32>,
    radius_px: f32,
    feather_px: f32,
    capsule_count: u32,
    brush_mode: u32,
    grain_scale: f32,
    seed: f32,
    origin_x_px: f32,
    origin_y_px: f32,
};

struct Capsule {
    a: vec2<f32>,
    b: vec2<f32>,
};

@group(0) @binding(0) var<uniform> u_ink: InkUniform;
@group(0) @binding(1) var<storage, read> s_capsules: array<Capsule>;

@vertex
fn vs_main(@builtin(vertex_index) vid: u32) -> @builtin(position) vec4<f32> {
    var corners = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 3.0, -1.0),
        vec2<f32>(-1.0,  3.0),
    );
    return vec4<f32>(corners[vid], 0.0, 1.0);
}

fn seg_dist_sq(p: vec2<f32>, a: vec2<f32>, b: vec2<f32>) -> f32 {
    let pa = p - a;
    let ab = b - a;
    let len_sq = dot(ab, ab);
    if (len_sq <= 1e-6) {
        return dot(pa, pa);
    }
    let t = clamp(dot(pa, ab) / len_sq, 0.0, 1.0);
    let diff = pa - ab * t;
    return dot(diff, diff);
}

fn hash21(p: vec2<f32>) -> f32 {
    let p3 = fract(vec3<f32>(p.x, p.y, p.x) * 0.1031);
    let d = dot(p3, p3.yzx + vec3<f32>(33.33));
    return fract((p3.x + p3.y) * d);
}

fn value_noise(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn paper_tooth(p: vec2<f32>, scale: f32, seed: f32) -> f32 {
    let sp = p * scale + vec2<f32>(seed * 17.3, seed * 31.7);
    let n1 = value_noise(sp);
    let n2 = value_noise(sp * 2.13 + vec2<f32>(19.1, 7.4));
    return n1 * 0.65 + n2 * 0.35;
}

@fragment
fn fs_main(@builtin(position) frag_pos: vec4<f32>) -> @location(0) vec4<f32> {
    let r = max(u_ink.radius_px, 0.75);
    let aa = max(u_ink.feather_px, 0.75);
    let mode = u_ink.brush_mode;

    var min_d_sq: f32 = 1e18;
    let p = frag_pos.xy;
    let count = u_ink.capsule_count;
    for (var i: u32 = 0u; i < count; i = i + 1u) {
        let cap = s_capsules[i];
        min_d_sq = min(min_d_sq, seg_dist_sq(p, cap.a, cap.b));
    }

    // Fast squared-distance early discard before sqrt & 2-octave paper-tooth noise!
    let bound = r + aa * 2.0 + select(r * 0.45 + 3.0, 0.0, mode == 0u);
    if (min_d_sq > bound * bound) {
        discard;
    }
    let min_d = sqrt(min_d_sq);

    if (mode == 0u) {
        let cov = 1.0 - smoothstep(r - aa, r + aa, min_d);
        if (cov <= 0.002) {
            discard;
        }
        let a = u_ink.color_rgba.a * cov;
        return vec4<f32>(u_ink.color_rgba.rgb * a, a);
    }

    let tooth = paper_tooth(
        p - vec2<f32>(u_ink.origin_x_px, u_ink.origin_y_px),
        max(u_ink.grain_scale, 0.05),
        u_ink.seed,
    );

    if (mode == 5u) {
        let soft_edge = max(r * 0.28, aa * 1.8);
        let wobble = (tooth - 0.5) * min(r * 0.22, 3.0);
        let d_eff = min_d + wobble;
        let base_cov = 1.0 - smoothstep(r - soft_edge, r + soft_edge * 0.5, d_eff);
        if (base_cov <= 0.003) {
            discard;
        }
        let norm_d = clamp(d_eff / r, 0.0, 1.0);
        let rim = smoothstep(0.55, 0.96, norm_d) * (1.0 - smoothstep(0.96, 1.08, norm_d));
        let gran = 0.84 + 0.24 * tooth;
        let wash_alpha = u_ink.color_rgba.a * base_cov * (0.46 + 0.44 * rim) * gran;
        let rgb = u_ink.color_rgba.rgb * (1.0 - 0.14 * rim);
        let a = clamp(wash_alpha, 0.0, 0.92);
        return vec4<f32>(rgb * a, a);
    }

    var edge_rough: f32 = 0.22;
    var threshold: f32 = 0.34;
    var flow: f32 = 0.72;
    if (mode == 2u) {
        edge_rough = 0.30;
        threshold = 0.24;
        flow = 0.90;
    } else if (mode == 3u) {
        edge_rough = 0.28;
        threshold = 0.30;
        flow = 0.82;
    } else if (mode == 4u) {
        edge_rough = 0.42;
        threshold = 0.40;
        flow = 0.94;
    }
    let d_eff = min_d + (tooth - 0.5) * r * edge_rough;
    let body = 1.0 - smoothstep(r - aa * 1.4, r + aa * 1.2, d_eff);
    if (body <= 0.003) {
        discard;
    }
    let core = 1.0 - smoothstep(0.0, r, min_d);
    let grain_mask = smoothstep(threshold * (1.0 - 0.45 * core), threshold + 0.48, tooth);
    let cov = body * mix(0.28, 1.0, grain_mask) * flow;
    let a = clamp(u_ink.color_rgba.a * cov, 0.0, 1.0);
    if (a <= 0.003) {
        discard;
    }
    return vec4<f32>(u_ink.color_rgba.rgb * a, a);
}
"#;

/// Backward-compatible alias for [`GPU_INK_SDF_WGSL`].
pub const HIGHLIGHTER_SDF_WGSL: &str = GPU_INK_SDF_WGSL;

/// Uniform buffer layout matching `InkUniform` in [`GPU_INK_SDF_WGSL`] (48 bytes, 16-byte aligned).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpuInkUniform {
    pub color_rgba: [f32; 4],
    pub radius_px: f32,
    pub feather_px: f32,
    pub capsule_count: u32,
    pub brush_mode: u32,
    pub grain_scale: f32,
    pub seed: f32,
    pub origin_px: [f32; 2],
}

impl GpuInkUniform {
    #[inline]
    pub fn to_le_bytes(&self) -> [u8; 48] {
        let mut out = [0u8; 48];
        out[0..4].copy_from_slice(&self.color_rgba[0].to_le_bytes());
        out[4..8].copy_from_slice(&self.color_rgba[1].to_le_bytes());
        out[8..12].copy_from_slice(&self.color_rgba[2].to_le_bytes());
        out[12..16].copy_from_slice(&self.color_rgba[3].to_le_bytes());
        out[16..20].copy_from_slice(&self.radius_px.to_le_bytes());
        out[20..24].copy_from_slice(&self.feather_px.to_le_bytes());
        out[24..28].copy_from_slice(&self.capsule_count.to_le_bytes());
        out[28..32].copy_from_slice(&self.brush_mode.to_le_bytes());
        out[32..36].copy_from_slice(&self.grain_scale.to_le_bytes());
        out[36..40].copy_from_slice(&self.seed.to_le_bytes());
        out[40..44].copy_from_slice(&self.origin_px[0].to_le_bytes());
        out[44..48].copy_from_slice(&self.origin_px[1].to_le_bytes());
        out
    }
}

/// Capsule segment matching `Capsule` in [`GPU_INK_SDF_WGSL`] (16 bytes).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct GpuCapsule {
    pub a: [f32; 2],
    pub b: [f32; 2],
}

impl GpuCapsule {
    /// Pack screen-point capsules scaled by `ppp` directly into a reusable caller scratch buffer
    /// (zero heap allocations per stroke per frame in the 120/240 Hz GPU ink pipeline).
    #[inline]
    pub fn pack_scaled_into(capsules: &[Self], ppp: f32, out: &mut Vec<u8>) -> u32 {
        out.clear();
        let count = capsules.len().min(MAX_GPU_CAPSULES);
        if count == 0 {
            out.extend_from_slice(&[0u8; 16]);
            return 0;
        }
        out.reserve(count * 16);
        for c in &capsules[..count] {
            out.extend_from_slice(&(c.a[0] * ppp).to_le_bytes());
            out.extend_from_slice(&(c.a[1] * ppp).to_le_bytes());
            out.extend_from_slice(&(c.b[0] * ppp).to_le_bytes());
            out.extend_from_slice(&(c.b[1] * ppp).to_le_bytes());
        }
        count as u32
    }

    pub fn pack_slice(capsules: &[Self]) -> Vec<u8> {
        let mut out = Vec::with_capacity(capsules.len().max(1) * 16);
        if capsules.is_empty() {
            out.extend_from_slice(&[0u8; 16]);
            return out;
        }
        for c in capsules {
            out.extend_from_slice(&c.a[0].to_le_bytes());
            out.extend_from_slice(&c.a[1].to_le_bytes());
            out.extend_from_slice(&c.b[0].to_le_bytes());
            out.extend_from_slice(&c.b[1].to_le_bytes());
        }
        out
    }
}

/// Convert a polyline of screen-space points into GPU capsule segments (capped at [`MAX_GPU_CAPSULES`]).
pub fn polyline_to_gpu_capsules(points_px: &[[f32; 2]]) -> Vec<GpuCapsule> {
    if points_px.is_empty() {
        return Vec::new();
    }
    if points_px.len() == 1 {
        return vec![GpuCapsule {
            a: points_px[0],
            b: points_px[0],
        }];
    }
    let stride = points_px
        .len()
        .saturating_sub(1)
        .div_ceil(MAX_GPU_CAPSULES)
        .max(1);
    let mut out = Vec::with_capacity(points_px.len().min(MAX_GPU_CAPSULES));
    let mut i = 0;
    while i + 1 < points_px.len() && out.len() < MAX_GPU_CAPSULES {
        let next = (i + stride).min(points_px.len() - 1);
        out.push(GpuCapsule {
            a: points_px[i],
            b: points_px[next],
        });
        i = next;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gpu_ink_uniform_and_brushes_pack_to_48b_wgsl_alignment() {
        for brush in [
            GpuInkBrush::Highlighter,
            GpuInkBrush::PencilHb,
            GpuInkBrush::PencilSixB,
            GpuInkBrush::PencilColoured,
            GpuInkBrush::PencilCrayon,
            GpuInkBrush::Watercolour,
        ] {
            let u = GpuInkUniform {
                color_rgba: [0.2, 0.4, 0.9, 0.8],
                radius_px: 6.0,
                feather_px: 1.0,
                capsule_count: 2,
                brush_mode: brush.as_u32(),
                grain_scale: brush.default_grain_scale(),
                seed: std::f32::consts::PI,
                origin_px: [0.0, 0.0],
            };
            assert_eq!(u.to_le_bytes().len(), 48);
        }
        let caps = polyline_to_gpu_capsules(&[[0.0, 0.0], [10.0, 5.0], [25.0, 12.0]]);
        assert_eq!(caps.len(), 2);
        assert_eq!(GpuCapsule::pack_slice(&caps).len(), 32);
    }
}
