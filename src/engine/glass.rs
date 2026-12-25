//! Liquid Glass, drawn by the graphics card from the live picture behind it.
//!
//! The look follows Apple's own filter: its recipes as read from UIKit by Glass-HQ and ktiays' UiUi and
//! IPR, the blur of QuartzCore, and the smooth reading of rust-glass (see THIRD_PARTY_NOTICES.md).
//! What is new here is how it runs: all glass that lies side by side shares one copy and one blur of
//! only the area it needs, and a frame without glass costs nothing.

use std::f32::consts::PI;
use std::num::NonZeroU64;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use eframe::egui_wgpu::{self, CallbackResources, CallbackTrait, ScreenDescriptor, wgpu};
use egui::{PaintCallback, PaintCallbackInfo, Rect, Shape, pos2, vec2};

/// Levels of the blur, each half the size of the one before.
const LEVELS: u32 = 7;
/// Sizes are whole at every level.
const STEP: u32 = 1 << LEVELS;
/// Dynamic offsets are multiples of 256 bytes on every device.
const SLOT: usize = 512;

/// Defines the recipe once for Rust and once for the shader. Everything is one number, in points.
macro_rules! recipe {
    ($($name:ident = $value:expr,)*) => {
        /// What one piece of glass looks like.
        #[derive(Clone, Copy, Debug, PartialEq)]
        pub struct Recipe {
            $($name: f32,)*
        }

        impl Recipe {
            /// Glass that is not there: what is behind it shows as it is.
            const NONE: Self = Self { $($name: $value,)* };
            const NAMES: &[&str] = &[$(stringify!($name)),*];

            fn numbers(&self) -> [f32; Self::NAMES.len()] {
                [$(self.$name),*]
            }
        }
    };
}

recipe! {
    // How far the edge bends what is behind it, and how wide the bent band is.
    inner_amount = 0.0,
    inner_height = 1.0,
    // A second bend over the last point of the edge.
    outer_amount = 0.0,
    outer_height = 1.0,
    outer_opacity = 0.0,
    // The radius of the blur, and its share at four depths.
    blur = 0.0,
    blur_depth = -10.0,
    blur_at_0 = 1.0,
    blur_at_1 = 1.0,
    blur_at_2 = 1.0,
    blur_at_3 = 1.0,
    // A wider blur that evens out light and dark.
    fill_blur = 0.0,
    fill_darken = 0.0,
    fill_lighten = 0.0,
    fill_normal = 0.0,
    // Brightness is laid between black and white, colour is scaled, and a wash is laid over it.
    face_white = 1.0,
    face_black = 0.0,
    face_saturation = 1.0,
    wash = 0.0,
    wash_white = 1.0,
    max_luma = 1.0,
    // Colour from beyond the edge, on large glass.
    bleed = 0.0,
    bleed_blur = 0.0,
    bleed_opacity = 0.0,
    bleed_white = 1.0,
    bleed_black = 0.0,
    bleed_saturation = 1.0,
    bleed_darkens = 0.0,
    // How far the bend leans to the middle instead of straight in.
    ovalization = 0.0,
    // The soft inner shadow.
    ring_width = 0.0,
    ring_blur = 1.0,
    ring_offset = 0.0,
    ring_opacity = 0.0,
    ring_mask = 1.0,
    shadow = 0.0,
    shadow_radius = 1.0,
    shadow_offset = 8.0,
    // The hairline, from the left and right.
    rim_amount = 0.4,
    rim_height = 0.0,
    rim_spread = 5.0 * PI / 12.0,
    rim_offset = 0.0,
    rim_bias = 0.0,
    // The light along the top and bottom.
    highlight = 0.0,
    highlight_spread = 80.0 * PI / 180.0,
    highlight_saturation = 1.1765,
    highlight_gain = 0.9118,
    highlight_lift = 0.1471,
    // The thin line all around.
    edge = 0.0,
    edge_white = 0.0,
    // Where content slides under a bar: how far up from its lower end it comes into focus.
    fade = 0.0,
    // Lenses: coloured fringes, and what is around drawn in.
    fringe = 0.0,
    fringe_band = 1.0,
    warp_amount = 0.0,
    warp_height = 1.0,
}

/// What the glass is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    /// Bars, menus and sheets.
    Regular,
    /// Hardly there, over pictures.
    Clear,
    /// A selection while it is held.
    Lens,
    /// The thumb of a switch or slider while it is held.
    Knob,
}

/// How a piece of glass is seen.
#[derive(Clone, Copy, Debug)]
pub struct Look {
    pub dark: bool,
    /// From clear (0) over Apple's standard (0.5) to tinted (1).
    pub tint: f32,
    pub pixels_per_point: f32,
}

/// Shadows are black at 8 percent everywhere in the app.
const SHADOW: f32 = 0.08;

/// The thin line around glass, on light and on dark.
const EDGE: [(f32, f32); 2] = [(0.13, 0.0), (0.17, 1.0)];

/// Between two values, from `a` at 0 to `b` at 1.
fn mix(a: f32, b: f32, t: f32) -> f32 {
    a + (b - a) * t.clamp(0.0, 1.0)
}

impl Recipe {
    /// Of glass whose shorter side is `side` points.
    pub fn new(kind: Kind, side: f32, look: Look) -> Self {
        let Look { dark, tint, .. } = look;
        // Two straight lines, through what is standard in the middle.
        let by_tint = |clear, standard, tinted| {
            let end = if tint < 0.5 { clear } else { tinted };
            mix(standard, end, (tint * 2.0 - 1.0).abs())
        };
        let pixel = 1.0 / look.pixels_per_point.max(0.5);
        let (rim, bias) = if pixel < 0.5 {
            (1.6 * pixel, -0.3)
        } else {
            (pixel, -0.25)
        };
        let (edge, edge_white) = EDGE[usize::from(dark)];
        let base = Self {
            edge,
            edge_white,
            rim_height: rim,
            rim_offset: -rim,
            rim_bias: bias,
            highlight: 1.0,
            highlight_spread: mix(80.0 * PI / 180.0, PI / 2.0, (side - 96.0) / 96.0),
            blur_depth: -side / 2.0,
            ..Self::NONE
        };
        match kind {
            Kind::Regular => {
                // A button turns into a menu between 64 and 160 points.
                let large = ((side - 64.0) / 96.0).clamp(0.0, 1.0);
                let even = by_tint(0.675, 0.9, 0.9);
                // Beyond a menu's size, text of its own lies all over it: what is behind calms down.
                let sheet = ((side - 280.0) / 320.0).clamp(0.0, 1.0);
                // White icons are easy to make out on dark glass (7 to 1) whatever lies behind it.
                let brightest = by_tint(0.36, 0.31, 0.26);
                Self {
                    inner_amount: -(side / 2.0).min(60.0),
                    inner_height: (side / 4.0).min(20.0),
                    outer_amount: (side / 4.0).max(16.0),
                    outer_height: (side / 5.0).max(16.0),
                    outer_opacity: 0.6,
                    // Since iOS 27 a button hardly blurs. What it bends stays sharp.
                    blur: mix(mix(1.5, 5.0, large), 40.0, sheet),
                    blur_at_0: mix(0.8 * large, 1.0, sheet),
                    blur_at_1: mix(0.4 * large, 1.0, sheet),
                    blur_at_2: mix(0.5, 1.0, sheet),
                    fill_blur: mix(mix(6.0, 10.0, large), 40.0, sheet),
                    fill_darken: if dark { even * 0.7 } else { 0.0 },
                    fill_lighten: if dark { 0.0 } else { even },
                    fill_normal: tint,
                    face_white: if dark { 1.125 } else { 1.03 },
                    face_black: if dark { 0.125 } else { 0.4 },
                    face_saturation: if dark { 1.35 } else { 1.3 },
                    wash: mix(
                        by_tint(0.0, if dark { 0.0 } else { 0.2 }, 0.5),
                        by_tint(0.35, 0.6, 0.8),
                        sheet,
                    ),
                    wash_white: if dark { 0.125 } else { 1.0 },
                    max_luma: if dark { brightest } else { 0.96 },
                    bleed: 0.35 * side,
                    bleed_blur: if large > 0.0 {
                        (0.35 * side).min(160.0)
                    } else {
                        0.0
                    },
                    bleed_opacity: if dark { 0.6 } else { 0.25 } * large,
                    bleed_white: if dark { 0.5 } else { 1.0 },
                    bleed_black: if dark { 0.125 } else { 0.9 },
                    bleed_saturation: if dark { 1.0 } else { 1.2 },
                    bleed_darkens: if dark { 0.0 } else { 1.0 },
                    ovalization: if large > 0.0 { 0.5 } else { 0.0 },
                    ring_width: 4.0,
                    ring_blur: 5.0,
                    ring_offset: 8.0,
                    ring_opacity: 0.03,
                    // Small glass is told apart by its edge, and only what is large casts a shadow.
                    shadow: mix(0.35, 1.0, large) * SHADOW,
                    shadow_radius: mix(4.0, 24.0, large),
                    shadow_offset: mix(2.0, 8.0, large),
                    rim_spread: if dark {
                        5.0 * PI / 12.0
                    } else {
                        106.0 * PI / 180.0
                    },
                    ..base
                }
            }
            Kind::Clear => Self {
                inner_amount: -(0.65 * side).min(60.0),
                inner_height: (0.36 * side).min(20.0),
                blur: by_tint(0.0, 0.75, 0.75),
                blur_at_1: 0.5,
                blur_at_2: 0.5,
                fill_blur: 8.0,
                fill_normal: by_tint(0.0, 0.0, 1.0),
                face_white: 1.08,
                face_black: 0.125,
                face_saturation: 1.06,
                highlight_saturation: 1.3333,
                highlight_gain: 1.2667,
                highlight_lift: 0.2,
                ..base
            },
            Kind::Lens | Kind::Knob => {
                let knob = kind == Kind::Knob;
                Self {
                    inner_amount: -(if knob { 0.3 } else { 0.15 } * side).min(60.0),
                    inner_height: (if knob { 0.18 } else { 0.1 } * side).min(20.0),
                    face_black: if knob { 0.1 } else { 0.0 },
                    ring_width: 4.0,
                    ring_blur: 3.0,
                    ring_offset: 8.0,
                    ring_opacity: match (knob, dark) {
                        (true, true) => 0.4,
                        (true, false) => 0.15,
                        _ => 0.1,
                    },
                    ring_mask: 0.0,
                    edge: edge * 1.6,
                    rim_amount: 0.5,
                    rim_height: 1.0,
                    rim_spread: 2.0 * PI / 3.0,
                    rim_offset: -2.0 * pixel,
                    fringe: if knob { 0.0 } else { side / 19.0 },
                    fringe_band: 14.0,
                    warp_amount: (0.2 * side).min(9.0),
                    warp_height: (0.6 * side).min(36.0),
                    ..base
                }
            }
        }
    }

    /// For a bar: a row of icons lies all over it, so nothing behind it may look like one of them.
    pub fn for_a_row(mut self) -> Self {
        self.blur = self.blur.max(14.0);
        (self.blur_at_0, self.blur_at_1, self.blur_at_2) = (1.0, 1.0, 0.7);
        self
    }

    /// A plain blur that keeps its colours rich, for the standard look. No bend and no light.
    pub fn frost(radius: f32) -> Self {
        Self {
            blur: radius,
            face_saturation: 1.0 + 0.16 * (radius / 20.0).min(1.0),
            ..Self::NONE
        }
    }

    /// Where content slides under a bar: it goes out of focus and into the colour of the page, more
    /// and more on the last `fade` points. `page` is the brightness of the page, from 0 to 1.
    pub fn scroll_edge(fade: f32, page: f32) -> Self {
        Self {
            blur: 6.0,
            wash: 0.8,
            wash_white: page,
            fade,
            ..Self::NONE
        }
    }

    /// How far around the shape it paints.
    fn outset(&self) -> f32 {
        let shadow = self.shadow_radius * 1.7 + self.shadow_offset;
        let ring = self.ring_blur * 2.0 + self.ring_offset + self.ring_width;
        let shadow = if self.shadow > 0.0 { shadow } else { 0.0 };
        let ring = if self.ring_mask < 1.0 && self.ring_opacity > 0.0 {
            ring
        } else {
            0.0
        };
        let line = if self.rim_height > 0.0 { 2.0 } else { 0.0 };
        shadow.max(ring).max(line).ceil()
    }

    /// How far beyond the shape it reads the picture.
    fn reach(&self) -> f32 {
        let bleed = if self.bleed_opacity > 0.0 {
            self.bleed
        } else {
            0.0
        };
        let outer = if self.outer_opacity > 0.0 {
            self.outer_amount
        } else {
            0.0
        };
        bleed.max(outer).max(self.warp_amount) + 2.0 * self.widest() + 2.0
    }

    fn widest(&self) -> f32 {
        self.blur.max(self.fill_blur).max(self.bleed_blur * 0.5)
    }

    /// The levels of the blur that it reads, at this many pixels to a point.
    fn levels(&self, scale: f32) -> u32 {
        let texels = self.widest() * scale * 1.6;
        let level = if texels < 2.0 {
            texels * 0.5 + 1.0
        } else {
            texels
        }
        .log2();
        (level.max(0.0).ceil() as u32).min(LEVELS)
    }
}

/// The matrix, as rows, that lays brightness between `black` and `white`, scales colour, and lays a
/// `wash` of gray over the result.
fn tone(white: f32, black: f32, saturation: f32, wash: f32, gray: f32) -> [f32; 12] {
    const LUMA: [f32; 3] = [0.2126, 0.7152, 0.0722];
    std::array::from_fn(|i| {
        let (row, column) = (i / 4, i % 4);
        if column == 3 {
            return (1.0 - wash) * black + wash * gray;
        }
        let own = if row == column { saturation } else { 0.0 };
        (1.0 - wash) * (LUMA[column] * (white - black - saturation) + own)
    })
}

/// A piece of glass with corners of `radius`. It goes into the same painter as everything else, and
/// shows whatever was painted before it.
pub fn shape(rect: Rect, radius: f32, recipe: Recipe, opacity: f32) -> Shape {
    if opacity <= 0.0 || !rect.is_positive() {
        return Shape::Noop;
    }
    let outset = recipe.outset();
    let glass = Glass {
        size: rect.size(),
        radius: radius.min(rect.width().min(rect.height()) * 0.5),
        opacity,
        outset,
        recipe,
        placed: Mutex::default(),
        slot: AtomicU32::new(u32::MAX),
    };
    let callback: PaintCallback =
        egui_wgpu::Callback::new_paint_callback(rect.expand(outset), glass);
    Shape::Callback(callback)
}

struct Glass {
    size: egui::Vec2,
    radius: f32,
    opacity: f32,
    outset: f32,
    recipe: Recipe,
    /// Where it is this frame. A moving layer moves it after it was made.
    placed: Mutex<Option<Placed>>,
    /// Which part of the uniform buffer is its own.
    slot: AtomicU32,
}

#[derive(Clone, Copy)]
struct Placed {
    /// In pixels.
    centre: egui::Pos2,
    /// Pixels to a point of the shape.
    scale: f32,
}

impl Glass {
    fn uniform(&self, placed: Placed, screen: [u32; 2], texture: [u32; 2]) -> Vec<u8> {
        let r = &self.recipe;
        let face = tone(
            r.face_white,
            r.face_black,
            r.face_saturation,
            r.wash,
            r.wash_white,
        );
        let beyond = tone(r.bleed_white, r.bleed_black, r.bleed_saturation, 0.0, 0.0);
        let half = self.size * 0.5;
        let place = [
            placed.centre.x,
            placed.centre.y,
            half.x,
            half.y,
            screen[0] as f32,
            screen[1] as f32,
            texture[0] as f32,
            texture[1] as f32,
            self.radius,
            1.0 / placed.scale,
            self.outset,
            self.opacity,
            LEVELS as f32,
        ];
        let all = face
            .into_iter()
            .chain(beyond)
            .chain(place)
            .chain(r.numbers());
        let mut bytes: Vec<u8> = all.flat_map(f32::to_ne_bytes).collect();
        bytes.resize(SLOT, 0);
        bytes
    }

    /// The same layout as above, for the shader.
    fn declaration() -> String {
        let place = ["radius", "pixel", "outset", "opacity", "levels"];
        let numbers = place.iter().chain(Recipe::NAMES);
        let numbers: String = numbers.map(|n| format!("    {n}: f32,\n")).collect();
        format!(
            "struct Glass {{\n    face: array<vec4f, 3>,\n    beyond: array<vec4f, 3>,\n    \
             centre: vec2f,\n    half_size: vec2f,\n    screen: vec2f,\n    texture: vec2f,\n{numbers}}}\n"
        )
    }
}

impl CallbackTrait for Glass {
    fn behind(&self, info: &PaintCallbackInfo) -> Option<Rect> {
        let whole = self.size.x + 2.0 * self.outset;
        let scale = info.pixels_per_point * info.viewport.width() / whole.max(1e-3);
        let centre = (info.viewport.center().to_vec2() * info.pixels_per_point).to_pos2();
        if !(scale.is_finite() && scale > 0.0) {
            return None;
        }
        if let Ok(mut placed) = self.placed.lock() {
            *placed = Some(Placed { centre, scale });
        }
        let clip = info.clip_rect * info.pixels_per_point;
        let seen =
            Rect::from_center_size(centre, (self.size + vec2(2.0, 2.0) * self.outset) * scale);
        Some(seen.intersect(clip).expand(self.recipe.reach() * scale))
    }

    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen: &ScreenDescriptor,
        _: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        self.slot.store(u32::MAX, Relaxed);
        let placed = self.placed.lock().ok().and_then(|p| *p);
        if let (Some(engine), Some(placed)) = (resources.get_mut::<Engine>(), placed) {
            engine.fit(device, queue, screen.size_in_pixels);
            let levels = self.recipe.levels(placed.scale);
            engine.levels = engine.levels.max(levels);
            let bytes = self.uniform(placed, screen.size_in_pixels, engine.size);
            self.slot
                .store((engine.waiting.len() / SLOT) as u32, Relaxed);
            engine.waiting.extend(bytes);
        }
        Vec::new()
    }

    fn finish_prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(engine) = resources.get_mut::<Engine>() {
            engine.upload(device, queue);
        }
        Vec::new()
    }

    fn copy_behind(
        &self,
        picture: &wgpu::Texture,
        areas: &[Rect],
        encoder: &mut wgpu::CommandEncoder,
        resources: &CallbackResources,
    ) {
        if let Some(engine) = resources.get::<Engine>() {
            engine.copy(picture, areas, encoder);
        }
    }

    fn paint(
        &self,
        info: PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &CallbackResources,
    ) {
        let slot = self.slot.load(Relaxed);
        let engine = resources.get::<Engine>();
        if let Some((engine, target)) = engine.and_then(|e| Some((e, e.target.as_ref()?)))
            && slot != u32::MAX
        {
            let [w, h] = info.screen_size_px;
            pass.set_viewport(0.0, 0.0, w as f32, h as f32, 0.0, 1.0);
            pass.set_pipeline(&engine.glass);
            pass.set_bind_group(0, &engine.uniforms.1, &[slot * SLOT as u32]);
            pass.set_bind_group(1, &target.read, &[]);
            pass.draw(0..4, 0..1);
        }
    }
}

/// What glass needs on the graphics card.
struct Engine {
    format: wgpu::TextureFormat,
    glass: wgpu::RenderPipeline,
    blur: wgpu::RenderPipeline,
    sampler: wgpu::Sampler,
    uniforms: (wgpu::Buffer, wgpu::BindGroup),
    /// Uniforms of this frame until they are sent.
    waiting: Vec<u8>,
    /// Levels that this frame reads.
    levels: u32,
    sent: bool,
    target: Option<Target>,
    size: [u32; 2],
    /// The part of `size` that holds a picture.
    screen: [u32; 2],
}

/// The copy of the picture and its blur.
struct Target {
    sharp: wgpu::Texture,
    /// The view to paint a level, and the group to read the one above.
    levels: Vec<(wgpu::TextureView, wgpu::BindGroup)>,
    steps: wgpu::Buffer,
    read: wgpu::BindGroup,
}

/// Prepares the graphics card. Without it, glass paints nothing.
pub fn install(state: &egui_wgpu::RenderState) {
    let engine = Engine::new(&state.device, state.target_format);
    state.renderer.write().callback_resources.insert(engine);
}

const SOFT: wgpu::TextureFormat = wgpu::TextureFormat::Rgb10a2Unorm;

impl Engine {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let code = format!("{}{}", Glass::declaration(), include_str!("glass.wgsl"));
        let pipeline = |label, code: String, entries: [&str; 2], topology, format, blend| {
            let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some(label),
                source: wgpu::ShaderSource::Wgsl(code.into()),
            });
            let uniform = wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: true,
                    min_binding_size: NonZeroU64::new(SLOT as u64),
                },
                count: None,
            };
            let texture = |binding| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            };
            let sampler = |binding| wgpu::BindGroupLayoutEntry {
                binding,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                count: None,
            };
            let group = |entries: &[_]| {
                device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some(label),
                    entries,
                })
            };
            let groups = if blend {
                vec![
                    group(&[uniform]),
                    group(&[texture(0), texture(1), sampler(2)]),
                ]
            } else {
                vec![group(&[uniform, texture(1), sampler(2)])]
            };
            let groups: Vec<_> = groups.iter().map(Some).collect();
            let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some(label),
                bind_group_layouts: &groups,
                immediate_size: 0,
            });
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(&layout),
                vertex: wgpu::VertexState {
                    module: &module,
                    entry_point: Some(entries[0]),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                fragment: Some(wgpu::FragmentState {
                    module: &module,
                    entry_point: Some(entries[1]),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: blend.then_some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                primitive: wgpu::PrimitiveState {
                    topology,
                    ..Default::default()
                },
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let strip = wgpu::PrimitiveTopology::TriangleStrip;
        let list = wgpu::PrimitiveTopology::TriangleList;
        let blur = include_str!("glass_blur.wgsl").to_owned();
        let glass = pipeline("glass", code, ["vs_main", "fs_main"], strip, format, true);
        let blur = pipeline(
            "glass blur",
            blur,
            ["vs_blur", "fs_blur"],
            list,
            SOFT,
            false,
        );
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("glass"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let uniforms = Self::uniforms(device, &glass, 16);
        Self {
            format,
            glass,
            blur,
            sampler,
            uniforms,
            waiting: Vec::new(),
            levels: 0,
            sent: false,
            target: None,
            size: [0; 2],
            screen: [0; 2],
        }
    }

    fn uniforms(
        device: &wgpu::Device,
        pipeline: &wgpu::RenderPipeline,
        slots: usize,
    ) -> (wgpu::Buffer, wgpu::BindGroup) {
        let buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("glass"),
            size: (slots * SLOT) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("glass"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[one_slot(&buffer)],
        });
        (buffer, group)
    }

    /// Makes room for a picture as large as the window.
    fn fit(&mut self, device: &wgpu::Device, queue: &wgpu::Queue, screen: [u32; 2]) {
        if std::mem::take(&mut self.sent) {
            self.levels = 0;
        }
        if self.target.is_some() && self.screen == screen {
            return;
        }
        let [w, h] = screen;
        let much_smaller = w * 2 < self.size[0] || h * 2 < self.size[1];
        if self.target.is_none() || w > self.size[0] || h > self.size[1] || much_smaller {
            self.size = [
                w.max(1).next_multiple_of(STEP),
                h.max(1).next_multiple_of(STEP),
            ];
            self.target = Some(self.target(device));
        }
        self.screen = screen;
        let Some(target) = &self.target else { return };
        for level in 0..LEVELS as usize {
            let side = |i: usize| (self.size[i] >> level) as f32;
            let last = |i: usize| (screen[i] as f32 / (1 << level) as f32 - 0.5) / side(i);
            let step = [1.0 / side(0), 1.0 / side(1), last(0), last(1)];
            let bytes: Vec<u8> = step.into_iter().flat_map(f32::to_ne_bytes).collect();
            queue.write_buffer(&target.steps, (level * SLOT) as u64, &bytes);
        }
    }

    fn target(&self, device: &wgpu::Device) -> Target {
        let texture = |[width, height]: [u32; 2], levels, format, usage| {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("behind glass"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: levels,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: usage | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            })
        };
        let sharp = texture(self.size, 1, self.format, wgpu::TextureUsages::COPY_DST);
        let half = self.size.map(|s| s / 2);
        let soft = texture(half, LEVELS, SOFT, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let steps = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("glass blur"),
            size: u64::from(LEVELS) * SLOT as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let all = wgpu::TextureViewDescriptor::default();
        let one = |level| {
            soft.create_view(&wgpu::TextureViewDescriptor {
                base_mip_level: level,
                mip_level_count: Some(1),
                ..Default::default()
            })
        };
        let sampler = wgpu::BindingResource::Sampler(&self.sampler);
        let levels = (0..LEVELS)
            .map(|level| {
                let above = if level == 0 {
                    sharp.create_view(&all)
                } else {
                    one(level - 1)
                };
                let entries = [
                    one_slot(&steps),
                    entry(1, wgpu::BindingResource::TextureView(&above)),
                    entry(2, sampler.clone()),
                ];
                let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: Some("glass blur"),
                    layout: &self.blur.get_bind_group_layout(0),
                    entries: &entries,
                });
                (one(level), group)
            })
            .collect();
        let read = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("behind glass"),
            layout: &self.glass.get_bind_group_layout(1),
            entries: &[
                entry(
                    0,
                    wgpu::BindingResource::TextureView(&sharp.create_view(&all)),
                ),
                entry(
                    1,
                    wgpu::BindingResource::TextureView(&soft.create_view(&all)),
                ),
                entry(2, sampler),
            ],
        });
        Target {
            sharp,
            levels,
            steps,
            read,
        }
    }

    fn upload(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if self.waiting.is_empty() {
            return;
        }
        let needed = self.waiting.len() as u64;
        if self.uniforms.0.size() < needed {
            let slots = (self.waiting.len() / SLOT).next_power_of_two();
            self.uniforms = Self::uniforms(device, &self.glass, slots);
        }
        queue.write_buffer(&self.uniforms.0, 0, &self.waiting);
        self.waiting.clear();
        self.sent = true;
    }

    /// Copies `areas` of the picture and blurs them.
    fn copy(&self, picture: &wgpu::Texture, areas: &[Rect], encoder: &mut wgpu::CommandEncoder) {
        let Some(target) = &self.target else { return };
        let screen = [
            self.screen[0].min(picture.width()),
            self.screen[1].min(picture.height()),
        ];
        let areas: Vec<[u32; 4]> = areas.iter().filter_map(|r| pixels(*r, screen)).collect();
        for &[x, y, width, height] in &areas {
            let at = |texture| wgpu::TexelCopyTextureInfo {
                texture,
                mip_level: 0,
                origin: wgpu::Origin3d { x, y, z: 0 },
                aspect: wgpu::TextureAspect::All,
            };
            let size = wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            };
            encoder.copy_texture_to_texture(at(picture), at(&target.sharp), size);
        }
        for (level, (view, group)) in target.levels.iter().enumerate().take(self.levels as usize) {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("glass blur"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    resolve_target: None,
                    depth_slice: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Load,
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_pipeline(&self.blur);
            pass.set_bind_group(0, group, &[(level * SLOT) as u32]);
            for [x, y, w, h] in halved(&areas, level as u32 + 1, self.size) {
                pass.set_scissor_rect(x, y, w, h);
                pass.draw(0..3, 0..1);
            }
        }
    }
}

const fn entry(binding: u32, resource: wgpu::BindingResource<'_>) -> wgpu::BindGroupEntry<'_> {
    wgpu::BindGroupEntry { binding, resource }
}

fn one_slot(buffer: &wgpu::Buffer) -> wgpu::BindGroupEntry<'_> {
    let part = wgpu::BufferBinding {
        buffer,
        offset: 0,
        size: NonZeroU64::new(SLOT as u64),
    };
    entry(0, wgpu::BindingResource::Buffer(part))
}

/// The whole pixels of an area that lie on the screen: x, y, width and height.
fn pixels(area: Rect, [w, h]: [u32; 2]) -> Option<[u32; 4]> {
    let area = area.intersect(Rect::from_min_max(pos2(0.0, 0.0), pos2(w as f32, h as f32)));
    if !area.is_positive() {
        return None;
    }
    let (x, y) = (area.min.x.floor() as u32, area.min.y.floor() as u32);
    let (right, bottom) = (area.max.x.ceil() as u32, area.max.y.ceil() as u32);
    Some([x, y, right.min(w) - x, bottom.min(h) - y])
}

/// The areas on a level of the blur, with a texel around them for smooth reading.
fn halved(areas: &[[u32; 4]], level: u32, size: [u32; 2]) -> impl Iterator<Item = [u32; 4]> {
    let [w, h] = size.map(|s| s >> level);
    areas.iter().map(move |[x, y, width, height]| {
        let start = |at: u32| (at >> level).saturating_sub(2);
        let end = |at: u32, side: u32| (at.div_ceil(1 << level) + 2).min(side);
        let (x0, y0) = (start(*x), start(*y));
        [x0, y0, end(x + width, w) - x0, end(y + height, h) - y0]
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOOKS: [Look; 4] = [
        Look {
            dark: false,
            tint: 0.5,
            pixels_per_point: 1.0,
        },
        Look {
            dark: true,
            tint: 0.5,
            pixels_per_point: 2.0,
        },
        Look {
            dark: false,
            tint: 0.0,
            pixels_per_point: 1.5,
        },
        Look {
            dark: true,
            tint: 1.0,
            pixels_per_point: 3.0,
        },
    ];

    #[test]
    fn recipes_have_the_measured_values() {
        let menu = Recipe::new(Kind::Regular, 240.0, LOOKS[0]);
        assert_eq!((menu.inner_amount, menu.inner_height), (-60.0, 20.0));
        assert_eq!(
            (menu.fill_lighten, menu.fill_normal, menu.wash),
            (0.9, 0.5, 0.2)
        );
        assert_eq!((menu.max_luma, menu.bleed_opacity), (0.96, 0.25));
        let button = Recipe::new(Kind::Regular, 44.0, LOOKS[1]);
        assert_eq!((button.inner_amount, button.inner_height), (-22.0, 11.0));
        assert_eq!(
            (button.max_luma, button.bleed_opacity, button.wash),
            (0.31, 0.0, 0.0)
        );
        let clear = Recipe::new(Kind::Clear, 100.0, LOOKS[2]);
        assert_eq!((clear.blur, clear.inner_amount), (0.0, -60.0));
    }

    #[test]
    fn a_tone_keeps_gray_gray() {
        for m in [
            tone(1.03, 0.4, 1.2, 0.2, 1.0),
            tone(1.125, 0.125, 1.3, 0.5, 0.125),
        ] {
            let rows: Vec<f32> = m.chunks(4).map(|r| r[0] + r[1] + r[2]).collect();
            assert!(rows.iter().all(|r| (r - rows[0]).abs() < 1e-5));
            assert!(m[3] == m[7] && m[7] == m[11]);
        }
        let plain = tone(1.0, 0.0, 1.0, 0.0, 0.0);
        assert!((plain[0] - 1.0).abs() < 1e-6 && plain[1].abs() < 1e-6);
    }

    #[test]
    fn the_shader_reads_what_is_written() {
        let numbers = 24 + 13 + Recipe::NAMES.len();
        assert!(numbers * 4 <= SLOT);
        let glass = Glass {
            size: vec2(100.0, 40.0),
            radius: 20.0,
            opacity: 0.25,
            outset: 7.0,
            recipe: Recipe::new(Kind::Lens, 40.0, LOOKS[0]),
            placed: Mutex::default(),
            slot: AtomicU32::new(0),
        };
        let placed = Placed {
            centre: pos2(3.0, 4.0),
            scale: 2.0,
        };
        let bytes = glass.uniform(placed, [10, 20], [128, 128]);
        assert_eq!(bytes.len(), SLOT);
        let code = format!("{}{}", Glass::declaration(), include_str!("glass.wgsl"));
        let module = wgpu::naga::front::wgsl::parse_str(&code).unwrap_or_else(|e| {
            panic!("{}", e.emit_to_string(&code));
        });
        let (_, ty) = (module.types.iter())
            .find(|(_, t)| t.name.as_deref() == Some("Glass"))
            .unwrap();
        let wgpu::naga::TypeInner::Struct { members, .. } = &ty.inner else {
            panic!("no structure");
        };
        let read = |name: &str| {
            let member = members
                .iter()
                .find(|m| m.name.as_deref() == Some(name))
                .unwrap();
            let at = member.offset as usize;
            f32::from_ne_bytes(bytes[at..at + 4].try_into().unwrap())
        };
        assert_eq!(
            (read("centre"), read("half_size"), read("screen")),
            (3.0, 50.0, 10.0)
        );
        assert_eq!(
            (read("radius"), read("pixel"), read("opacity")),
            (20.0, 0.5, 0.25)
        );
        assert_eq!((read("fringe_band"), read("warp_height")), (14.0, 24.0));
    }

    /// Windows reads the shader as HLSL.
    #[test]
    #[cfg(windows)]
    fn the_shaders_translate_for_direct3d() {
        use wgpu::naga::{back::hlsl, front::wgsl, valid};
        let glass = format!("{}{}", Glass::declaration(), include_str!("glass.wgsl"));
        for code in [glass.as_str(), include_str!("glass_blur.wgsl")] {
            let module = wgsl::parse_str(code).unwrap();
            let flags = valid::ValidationFlags::all();
            let mut validator = valid::Validator::new(flags, valid::Capabilities::empty());
            let info = validator.validate(&module).unwrap();
            let mut out = String::new();
            let options = hlsl::Options::default();
            let pipeline = hlsl::PipelineOptions::default();
            hlsl::Writer::new(&mut out, &options, &pipeline)
                .write(&module, &info, None)
                .unwrap();
            assert!(out.contains("SampleLevel") && !out.contains(".Sample("));
        }
    }

    #[test]
    fn areas_stay_on_the_screen() {
        let screen = [1000, 700];
        let area = Rect::from_min_max(pos2(-40.0, 650.5), pos2(200.2, 900.0));
        assert_eq!(pixels(area, screen), Some([0, 650, 201, 50]));
        assert_eq!(pixels(area.translate(vec2(2000.0, 0.0)), screen), None);
        for level in 1..=LEVELS {
            for [x, y, w, h] in halved(&[[0, 650, 201, 50], [990, 0, 10, 10]], level, [1024, 768]) {
                assert!(w > 0 && h > 0);
                assert!(
                    x + w <= 1024 >> level && y + h <= 768 >> level,
                    "level {level}"
                );
            }
        }
    }

    #[test]
    fn it_reads_as_far_as_it_blurs() {
        for look in LOOKS {
            for kind in [Kind::Regular, Kind::Clear, Kind::Lens, Kind::Knob] {
                for side in [20.0, 80.0, 300.0, 1200.0] {
                    let recipe = Recipe::new(kind, side, look);
                    assert!(recipe.numbers().iter().all(|n| n.is_finite()));
                    assert!(recipe.levels(look.pixels_per_point) <= LEVELS);
                    assert!(recipe.outset() < 60.0 && recipe.reach() >= recipe.widest());
                }
            }
        }
        assert_eq!(Recipe::NONE.levels(2.0), 0);
        assert_eq!(Recipe::NONE.outset(), 0.0);
    }
}
