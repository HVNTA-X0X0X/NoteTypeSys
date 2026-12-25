//! Draws a view that grows out of the thing it was opened from, or shrinks back into it.
//!
//! Two pictures of the window are enough for that: the last one of the old view, which is kept, and
//! the current one of the new view, which the app paints as always. Both stay on the graphics card.

use std::num::NonZeroU64;

use eframe::egui_wgpu::{self, CallbackResources, CallbackTrait, ScreenDescriptor, wgpu};
use egui::{PaintCallbackInfo, Rect, Shape};

/// Where it is between the small and the large place.
#[derive(Clone, Copy, Debug)]
pub struct Zoom {
    /// The large place, in points.
    pub region: Rect,
    /// The thing it opens from.
    pub small: Rect,
    /// Where it is now.
    pub now: Rect,
    pub radius: f32,
    /// From 0, small, to 1, large.
    pub open: f32,
    pub seen: f32,
    /// The new view grows over the old one. Otherwise the old one shrinks over the new one.
    pub opening: bool,
}

enum Job {
    Keep,
    Draw(Zoom),
    Forget,
}

struct Call {
    job: Job,
    screen: Rect,
}

/// Keeps the picture of the window as it is, if this is the last shape of the frame.
pub fn keep(screen: Rect) -> Shape {
    call(Job::Keep, screen, screen)
}

pub fn draw(zoom: Zoom, screen: Rect) -> Shape {
    call(Job::Draw(zoom), zoom.region, screen)
}

/// Gives the memory of the pictures back.
pub fn forget(screen: Rect) -> Shape {
    call(Job::Forget, screen, screen)
}

fn call(job: Job, rect: Rect, screen: Rect) -> Shape {
    Shape::Callback(egui_wgpu::Callback::new_paint_callback(
        rect,
        Call { job, screen },
    ))
}

const SIZE: usize = 80;

fn numbers(zoom: &Zoom, scale: f32, texture: [u32; 2]) -> [f32; SIZE / 4] {
    let sides = |r: Rect| [r.left(), r.top(), r.right(), r.bottom()].map(|v| v * scale);
    let [w, h] = texture.map(|v| v as f32);
    let mut out = [0.0; SIZE / 4];
    out[..4].copy_from_slice(&sides(zoom.region));
    out[4..8].copy_from_slice(&sides(zoom.small));
    out[8..12].copy_from_slice(&sides(zoom.now));
    out[12..16].copy_from_slice(&[w, h, w, h]);
    out[16..].copy_from_slice(&[zoom.radius * scale, zoom.open, zoom.seen, scale]);
    out
}

impl CallbackTrait for Call {
    fn behind(&self, info: &PaintCallbackInfo) -> Option<Rect> {
        let area = match &self.job {
            Job::Keep => self.screen,
            Job::Draw(zoom) => zoom.region,
            Job::Forget => return None,
        };
        Some(area * info.pixels_per_point)
    }

    fn shares_copy(&self) -> bool {
        false
    }

    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen: &ScreenDescriptor,
        _: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(engine) = resources.get_mut::<Engine>() else {
            return Vec::new();
        };
        match &self.job {
            Job::Keep => engine.fit(device, screen.size_in_pixels),
            Job::Forget => engine.pictures = None,
            Job::Draw(zoom) => {
                let numbers = numbers(zoom, screen.pixels_per_point, screen.size_in_pixels);
                let bytes: Vec<u8> = numbers.into_iter().flat_map(f32::to_ne_bytes).collect();
                queue.write_buffer(&engine.uniform, 0, &bytes);
            }
        }
        Vec::new()
    }

    fn copy_behind(
        &self,
        picture: &wgpu::Texture,
        _: &[Rect],
        encoder: &mut wgpu::CommandEncoder,
        resources: &CallbackResources,
    ) {
        let pictures = resources.get::<Engine>().and_then(|e| e.pictures.as_ref());
        // The picture can be larger than the window.
        let fits = |p: &&Pictures| {
            p.kept.width() <= picture.width() && p.kept.height() <= picture.height()
        };
        let Some(p) = pictures.filter(fits) else {
            return;
        };
        let to = if matches!(self.job, Job::Keep) {
            &p.kept
        } else {
            &p.live
        };
        encoder.copy_texture_to_texture(picture.as_image_copy(), to.as_image_copy(), to.size());
    }

    fn paint(
        &self,
        info: PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &CallbackResources,
    ) {
        let Job::Draw(zoom) = &self.job else { return };
        let [w, h] = info.screen_size_px;
        if let Some(engine) = resources.get::<Engine>()
            && let Some(p) = engine.pictures.as_ref()
            // After a change of the window's size the kept picture does not fit any more.
            && (p.kept.width(), p.kept.height()) == (w, h)
        {
            pass.set_viewport(0.0, 0.0, w as f32, h as f32, 0.0, 1.0);
            pass.set_pipeline(&engine.pipeline);
            pass.set_bind_group(0, if zoom.opening { &p.opening } else { &p.closing }, &[]);
            pass.draw(0..4, 0..1);
        }
    }
}

struct Engine {
    format: wgpu::TextureFormat,
    pipeline: wgpu::RenderPipeline,
    uniform: wgpu::Buffer,
    sampler: wgpu::Sampler,
    pictures: Option<Pictures>,
}

struct Pictures {
    kept: wgpu::Texture,
    live: wgpu::Texture,
    opening: wgpu::BindGroup,
    closing: wgpu::BindGroup,
}

/// Prepares the graphics card. Without it, views change at once.
pub fn install(state: &egui_wgpu::RenderState) {
    let engine = Engine::new(&state.device, state.target_format);
    state.renderer.write().callback_resources.insert(engine);
}

impl Engine {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("zoom"),
            source: wgpu::ShaderSource::Wgsl(include_str!("zoom.wgsl").into()),
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("zoom"),
            layout: None,
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_zoom"),
                compilation_options: Default::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_zoom"),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        let uniform = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("zoom"),
            size: SIZE as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("zoom"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        Self {
            format,
            pipeline,
            uniform,
            sampler,
            pictures: None,
        }
    }

    /// Makes room for two pictures as large as the window.
    fn fit(&mut self, device: &wgpu::Device, [width, height]: [u32; 2]) {
        let fits = |p: &Pictures| (p.kept.width(), p.kept.height()) == (width, height);
        if self.pictures.as_ref().is_some_and(fits) || width == 0 || height == 0 {
            return;
        }
        let texture = || {
            device.create_texture(&wgpu::TextureDescriptor {
                label: Some("zoom"),
                size: wgpu::Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: self.format,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            })
        };
        let (kept, live) = (texture(), texture());
        let group = |under: &wgpu::Texture, over: &wgpu::Texture| {
            let view = |t: &wgpu::Texture| t.create_view(&wgpu::TextureViewDescriptor::default());
            let (under, over) = (view(under), view(over));
            let uniform = wgpu::BufferBinding {
                buffer: &self.uniform,
                offset: 0,
                size: NonZeroU64::new(SIZE as u64),
            };
            let entries = [
                wgpu::BindingResource::Buffer(uniform),
                wgpu::BindingResource::TextureView(&under),
                wgpu::BindingResource::TextureView(&over),
                wgpu::BindingResource::Sampler(&self.sampler),
            ];
            let mut binding = 0..;
            let entries = entries.map(|resource| wgpu::BindGroupEntry {
                binding: binding.next().unwrap_or(0),
                resource,
            });
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("zoom"),
                layout: &self.pipeline.get_bind_group_layout(0),
                entries: &entries,
            })
        };
        self.pictures = Some(Pictures {
            opening: group(&kept, &live),
            closing: group(&live, &kept),
            kept,
            live,
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use egui::{pos2, vec2};

    #[test]
    fn the_numbers_are_where_the_shader_reads_them() {
        let place = |x: f32| Rect::from_min_size(pos2(x, 10.0), vec2(100.0, 50.0));
        let zoom = Zoom {
            region: place(0.0),
            small: place(1.0),
            now: place(2.0),
            radius: 6.0,
            open: 0.25,
            seen: 1.0,
            opening: true,
        };
        let n = numbers(&zoom, 2.0, [640, 480]);
        assert_eq!(&n[4..8], &[2.0, 20.0, 202.0, 120.0]);
        assert_eq!(
            &n[12..],
            &[640.0, 480.0, 640.0, 480.0, 12.0, 0.25, 1.0, 2.0]
        );
        let module = wgpu::naga::front::wgsl::parse_str(include_str!("zoom.wgsl")).unwrap();
        let size = module.types.iter().find_map(|(_, t)| match &t.inner {
            wgpu::naga::TypeInner::Struct { span, .. } if t.name.as_deref() == Some("Zoom") => {
                Some(*span)
            }
            _ => None,
        });
        assert_eq!(size, Some(SIZE as u32));
    }
}
