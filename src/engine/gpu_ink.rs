//! Hardware `wgpu 24` Unified GPU Ink Paint Callback (`egui-wgpu 0.31`).
//!
//! Compiles [`notesys_renderer::gpu_ink::GPU_INK_SDF_WGSL`] once per device into
//! `egui_wgpu::CallbackResources` and maintains a reusable frame-scoped multi-slot buffer pool
//! so unlimited highlighter, graphite pencil, coloured pencil, wax crayon, and watercolour
//! strokes in a single frame render simultaneously on the GPU with zero CPU pixel rasterization.

use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use eframe::egui_wgpu::{self, CallbackResources, CallbackTrait, ScreenDescriptor};
use eframe::wgpu;
use notesys_renderer::gpu_ink::{
    GPU_INK_SDF_WGSL, GpuCapsule, GpuInkBrush, GpuInkUniform, MAX_GPU_CAPSULES,
};

use crate::engine::graphite::PencilGrade;

static TARGET_FORMAT: OnceLock<wgpu::TextureFormat> = OnceLock::new();

pub fn set_target_format(fmt: wgpu::TextureFormat) {
    let _ = TARGET_FORMAT.set(fmt);
}

#[inline]
pub fn target_format() -> Option<wgpu::TextureFormat> {
    TARGET_FORMAT.get().copied()
}

#[inline]
pub const fn gpu_brush_for_pencil(grade: PencilGrade) -> GpuInkBrush {
    match grade {
        PencilGrade::Hb => GpuInkBrush::PencilHb,
        PencilGrade::SixB => GpuInkBrush::PencilSixB,
        PencilGrade::Coloured => GpuInkBrush::PencilColoured,
        PencilGrade::Crayon => GpuInkBrush::PencilCrayon,
        PencilGrade::Watercolour => GpuInkBrush::Watercolour,
    }
}

struct GpuInkSlot {
    uniform_buf: wgpu::Buffer,
    storage_buf: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

impl GpuInkSlot {
    fn new(device: &wgpu::Device, layout: &wgpu::BindGroupLayout) -> Self {
        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("notesys_gpu_ink_uniform"),
            size: 48,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let storage_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("notesys_gpu_ink_capsules"),
            size: (MAX_GPU_CAPSULES * 16) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("notesys_gpu_ink_bg"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: storage_buf.as_entire_binding(),
                },
            ],
        });
        Self {
            uniform_buf,
            storage_buf,
            bind_group,
        }
    }
}

struct GpuInkPipeline {
    pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    slots: Vec<GpuInkSlot>,
    upload_scratch: Vec<u8>,
    last_frame: u64,
    next_slot: usize,
}

impl GpuInkPipeline {
    fn new(device: &wgpu::Device, target_format: wgpu::TextureFormat) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("notesys_gpu_ink_sdf"),
            source: wgpu::ShaderSource::Wgsl(GPU_INK_SDF_WGSL.into()),
        });
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("notesys_gpu_ink_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("notesys_gpu_ink_layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("notesys_gpu_ink_pipeline"),
            layout: Some(&layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format: target_format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        Self {
            pipeline,
            bind_group_layout,
            slots: Vec::with_capacity(16),
            upload_scratch: Vec::with_capacity(MAX_GPU_CAPSULES * 16),
            last_frame: u64::MAX,
            next_slot: 0,
        }
    }

    fn alloc_slot(&mut self, device: &wgpu::Device, frame_pass: u64) -> usize {
        if self.last_frame != frame_pass {
            self.last_frame = frame_pass;
            self.next_slot = 0;
        }
        let idx = self.next_slot;
        self.next_slot += 1;
        if idx >= self.slots.len() {
            self.slots
                .push(GpuInkSlot::new(device, &self.bind_group_layout));
        }
        idx
    }
}

pub struct GpuInkCallback {
    pub capsules_points: Vec<GpuCapsule>,
    pub color: egui::Color32,
    pub radius_points: f32,
    pub brush: GpuInkBrush,
    pub seed: f32,
    pub origin_points: egui::Pos2,
    pub target_format: wgpu::TextureFormat,
    pub frame_pass: u64,
    slot: AtomicUsize,
}

impl CallbackTrait for GpuInkCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen_descriptor: &ScreenDescriptor,
        _egui_encoder: &mut wgpu::CommandEncoder,
        callback_resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let pipe = callback_resources
            .entry::<GpuInkPipeline>()
            .or_insert_with(|| GpuInkPipeline::new(device, self.target_format));
        let slot_idx = pipe.alloc_slot(device, self.frame_pass);
        self.slot.store(slot_idx, Ordering::Relaxed);

        let ppp = screen_descriptor.pixels_per_point.max(0.5);
        let capsule_count =
            GpuCapsule::pack_scaled_into(&self.capsules_points, ppp, &mut pipe.upload_scratch);
        let [sr, sg, sb, sa] = self.color.to_srgba_unmultiplied();
        let to_chan = |c: u8, is_srgb: bool| -> f32 {
            let v = c as f32 / 255.0;
            if is_srgb {
                if v <= 0.04045 {
                    v / 12.92
                } else {
                    ((v + 0.055) / 1.055).powf(2.4)
                }
            } else {
                v
            }
        };
        let srgb = matches!(
            self.target_format,
            wgpu::TextureFormat::Rgba8UnormSrgb | wgpu::TextureFormat::Bgra8UnormSrgb
        );
        let uniform = GpuInkUniform {
            color_rgba: [
                to_chan(sr, srgb),
                to_chan(sg, srgb),
                to_chan(sb, srgb),
                sa as f32 / 255.0,
            ],
            radius_px: (self.radius_points * ppp).max(1.0),
            feather_px: 1.0,
            capsule_count,
            brush_mode: self.brush.as_u32(),
            grain_scale: self.brush.default_grain_scale() / ppp,
            seed: self.seed,
            origin_px: [self.origin_points.x * ppp, self.origin_points.y * ppp],
        };
        let slot = &pipe.slots[slot_idx];
        queue.write_buffer(&slot.uniform_buf, 0, &uniform.to_le_bytes());
        queue.write_buffer(&slot.storage_buf, 0, &pipe.upload_scratch);
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        callback_resources: &CallbackResources,
    ) {
        let slot_idx = self.slot.load(Ordering::Relaxed);
        if let Some(pipe) = callback_resources.get::<GpuInkPipeline>()
            && let Some(slot) = pipe.slots.get(slot_idx)
        {
            render_pass.set_pipeline(&pipe.pipeline);
            render_pass.set_bind_group(0, &slot.bind_group, &[]);
            render_pass.draw(0..3, 0..1);
        }
    }
}

pub fn make_gpu_ink_callback(
    rect_points: egui::Rect,
    capsules_points: Vec<GpuCapsule>,
    color: egui::Color32,
    radius_points: f32,
    brush: GpuInkBrush,
    seed: f32,
    target_format: wgpu::TextureFormat,
    frame_pass: u64,
) -> egui::PaintCallback {
    egui_wgpu::Callback::new_paint_callback(
        rect_points,
        GpuInkCallback {
            capsules_points,
            color,
            radius_points,
            brush,
            seed,
            origin_points: rect_points.min,
            target_format,
            frame_pass,
            slot: AtomicUsize::new(0),
        },
    )
}
