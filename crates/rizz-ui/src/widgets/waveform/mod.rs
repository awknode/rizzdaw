//! GPU waveform drawing through a custom `egui-wgpu` paint callback
//! (SPEC R-UI-01, §6.1, T-15a).
//!
//! Each visible clip becomes one instanced quad. The WGSL fragment shader
//! reads the peak pyramid ([`PeakAtlas`]) from a storage buffer, picks the
//! level that matches the pixel's sample span, and takes the min/max over the
//! exact bins under that pixel column. The result is crisp at every zoom and
//! does not shimmer while scrolling, because bin boundaries are absolute in
//! media time.
//!
//! Setup: call [`install`] once with the `egui_wgpu::RenderState` (the
//! eframe `CreationContext::wgpu_render_state`, or the kittest render state).
//! Per frame: build a [`WaveformBatch`], [`WaveformBatch::push`] clips, then
//! [`WaveformBatch::paint`]. Without [`install`] the batch paints nothing,
//! which is harmless in headless tests.

use std::collections::HashMap;
use std::sync::Arc;

use egui::{Color32, Painter, Rect};
use egui_wgpu::wgpu;
use egui_wgpu::{CallbackResources, CallbackTrait, ScreenDescriptor};

use crate::model::PeakAtlas;
use crate::model::peaks::MAX_LEVELS;

const FLOATS_PER_INSTANCE: usize = 16;

/// One clip to draw.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct WaveformClip {
    /// Waveform area in points (the clip body minus the header strip).
    pub rect: Rect,
    /// Clip colour.
    pub color: Color32,
    /// Media index in the atlas.
    pub media: usize,
    /// Media sample position at `rect.left()`.
    pub sample_at_x0: f64,
    /// Media samples per point.
    pub samples_per_point: f64,
    /// Linear gain applied to the drawing.
    pub gain: f32,
    /// Opacity in `[0, 1]` (for muted tracks, drag ghosts).
    pub opacity: f32,
}

/// A batch of waveform quads drawn in one paint callback.
#[derive(Debug, Clone)]
pub struct WaveformBatch {
    key: u64,
    atlas: Arc<PeakAtlas>,
    instances: Vec<f32>,
}

impl WaveformBatch {
    /// A new batch. `key` must be unique among batches painted in the same
    /// frame (each gets its own GPU instance buffer).
    #[must_use]
    pub fn new(key: u64, atlas: Arc<PeakAtlas>) -> Self {
        Self {
            key,
            atlas,
            instances: Vec::new(),
        }
    }

    /// Number of queued clips.
    #[must_use]
    pub fn len(&self) -> usize {
        self.instances.len() / FLOATS_PER_INSTANCE
    }

    /// Whether the batch is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.instances.is_empty()
    }

    /// Queues a clip. Its rect is clamped horizontally to `visible`, so the
    /// GPU never sees huge off-screen coordinates at extreme zoom.
    pub fn push(&mut self, clip: &WaveformClip, visible: Rect) {
        let Some(m) = self.atlas.media.get(clip.media) else {
            return;
        };
        let x0 = clip.rect.left().max(visible.left() - 1.0);
        let x1 = clip.rect.right().min(visible.right() + 1.0);
        if x1 <= x0 || clip.rect.bottom() < visible.top() || clip.rect.top() > visible.bottom() {
            return;
        }
        let s0 = clip.sample_at_x0 + f64::from(x0 - clip.rect.left()) * clip.samples_per_point;
        let [r, g, b, _] = clip.color.to_array();
        self.instances.extend_from_slice(&[
            x0,
            clip.rect.top(),
            x1,
            clip.rect.bottom(),
            f32::from(r) / 255.0,
            f32::from(g) / 255.0,
            f32::from(b) / 255.0,
            1.0,
            s0 as f32,
            clip.samples_per_point as f32,
            clip.gain,
            clip.media as f32,
            m.length_frames as f32,
            clip.opacity.clamp(0.0, 1.0),
            0.0,
            0.0,
        ]);
    }

    /// Adds the paint callback to `painter`. Drawing is clipped to the
    /// painter's clip rect.
    pub fn paint(self, painter: &Painter) {
        if self.is_empty() {
            return;
        }
        let rect = painter.clip_rect();
        painter.add(egui_wgpu::Callback::new_paint_callback(rect, self));
    }
}

/// Per-batch GPU state.
struct BatchGpu {
    buffer: wgpu::Buffer,
    capacity: u64,
    bind_group: Option<wgpu::BindGroup>,
    count: u32,
}

/// Shared GPU state, stored in egui-wgpu's callback resources.
struct WaveGpu {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    globals: wgpu::Buffer,
    peaks: wgpu::Buffer,
    levels: wgpu::Buffer,
    generation: u64,
    batches: HashMap<u64, BatchGpu>,
}

fn to_bytes(f: &[f32]) -> Vec<u8> {
    let mut v = Vec::with_capacity(f.len() * 4);
    for x in f {
        v.extend_from_slice(&x.to_ne_bytes());
    }
    v
}

fn u32_bytes(f: &[u32]) -> Vec<u8> {
    let mut v = Vec::with_capacity(f.len() * 4);
    for x in f {
        v.extend_from_slice(&x.to_ne_bytes());
    }
    v
}

fn storage_buffer(device: &wgpu::Device, label: &str, bytes: &[u8]) -> wgpu::Buffer {
    use wgpu::util::DeviceExt as _;
    let mut padded = bytes.to_vec();
    padded.resize(bytes.len().max(16).next_multiple_of(16), 0);
    device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
        label: Some(label),
        contents: &padded,
        usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
    })
}

fn storage_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}

/// Creates the waveform pipeline for `target_format` and stores it in the
/// renderer's callback resources. Call once at startup.
pub fn install(render_state: &egui_wgpu::RenderState) {
    install_with(render_state, 1);
}

/// Like [`install`] with an explicit MSAA sample count (it must match the
/// eframe `multisampling` option; 1 = off).
pub fn install_with(render_state: &egui_wgpu::RenderState, msaa_samples: u32) {
    let gpu = WaveGpu::new(
        &render_state.device,
        render_state.target_format,
        msaa_samples.max(1),
    );
    render_state
        .renderer
        .write()
        .callback_resources
        .insert(gpu);
}

impl WaveGpu {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat, msaa: u32) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rizz_waveform"),
            source: wgpu::ShaderSource::Wgsl(include_str!("waveform.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rizz_waveform_layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX | wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                storage_entry(1),
                storage_entry(2),
                storage_entry(3),
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rizz_waveform_pipeline_layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("rizz_waveform_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &module,
                entry_point: Some("vs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState {
                count: msaa,
                mask: !0,
                alpha_to_coverage_enabled: false,
            },
            fragment: Some(wgpu::FragmentState {
                module: &module,
                entry_point: Some("fs_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState {
                        color: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::One,
                            dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                            operation: wgpu::BlendOperation::Add,
                        },
                        alpha: wgpu::BlendComponent {
                            src_factor: wgpu::BlendFactor::OneMinusDstAlpha,
                            dst_factor: wgpu::BlendFactor::One,
                            operation: wgpu::BlendOperation::Add,
                        },
                    }),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            multiview_mask: None,
            cache: None,
        });
        let globals = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rizz_waveform_globals"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        Self {
            pipeline,
            layout,
            globals,
            peaks: storage_buffer(device, "rizz_peaks", &[0; 16]),
            levels: storage_buffer(device, "rizz_levels", &[0; 16]),
            generation: 0,
            batches: HashMap::new(),
        }
    }

    fn upload_atlas(&mut self, device: &wgpu::Device, atlas: &PeakAtlas) {
        let flat: Vec<f32> = atlas.bins.iter().flatten().copied().collect();
        self.peaks = storage_buffer(device, "rizz_peaks", &to_bytes(&flat));
        let mut lv = Vec::with_capacity(atlas.media.len() * MAX_LEVELS * 2);
        for m in &atlas.media {
            for l in m.levels {
                lv.push(l.offset);
                lv.push(l.count);
            }
        }
        self.levels = storage_buffer(device, "rizz_levels", &u32_bytes(&lv));
        self.generation = atlas.generation;
        for b in self.batches.values_mut() {
            b.bind_group = None;
        }
    }
}

impl CallbackTrait for WaveformBatch {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        screen: &ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(gpu) = resources.get_mut::<WaveGpu>() else {
            return Vec::new();
        };
        if gpu.generation != self.atlas.generation {
            gpu.upload_atlas(device, &self.atlas);
        }
        let globals = [
            screen.size_in_pixels[0] as f32,
            screen.size_in_pixels[1] as f32,
            screen.pixels_per_point,
            PeakAtlas::BASE_SPP as f32,
        ];
        queue.write_buffer(&gpu.globals, 0, &to_bytes(&globals));

        let bytes = to_bytes(&self.instances);
        let need = (bytes.len() as u64).max(64);
        let recreate = gpu
            .batches
            .get(&self.key)
            .is_none_or(|b| b.capacity < need);
        if recreate {
            let capacity = need.next_power_of_two();
            let buffer = device.create_buffer(&wgpu::BufferDescriptor {
                label: Some("rizz_waveform_instances"),
                size: capacity,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });
            gpu.batches.insert(
                self.key,
                BatchGpu {
                    buffer,
                    capacity,
                    bind_group: None,
                    count: 0,
                },
            );
        }
        let (layout, globals_buf, peaks, levels) =
            (&gpu.layout, &gpu.globals, &gpu.peaks, &gpu.levels);
        let Some(batch) = gpu.batches.get_mut(&self.key) else {
            return Vec::new();
        };
        queue.write_buffer(&batch.buffer, 0, &bytes);
        batch.count = self.len() as u32;
        if batch.bind_group.is_none() {
            batch.bind_group = Some(device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("rizz_waveform_bind_group"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: globals_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: peaks.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: levels.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: batch.buffer.as_entire_binding(),
                    },
                ],
            }));
        }
        Vec::new()
    }

    fn paint(
        &self,
        info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &CallbackResources,
    ) {
        let Some(gpu) = resources.get::<WaveGpu>() else {
            return;
        };
        let Some(batch) = gpu.batches.get(&self.key) else {
            return;
        };
        let Some(bg) = &batch.bind_group else {
            return;
        };
        if batch.count == 0 {
            return;
        }
        // The shader works in framebuffer pixels: use the full-screen
        // viewport (egui has already set the scissor to the clip rect).
        let [w, h] = info.screen_size_px;
        pass.set_viewport(0.0, 0.0, w as f32, h as f32, 0.0, 1.0);
        pass.set_pipeline(&gpu.pipeline);
        pass.set_bind_group(0, bg, &[]);
        pass.draw(0..6, 0..batch.count);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::model::peaks::synth_level0;

    #[test]
    fn push_clamps_to_visible_and_shifts_sample_origin() {
        let mut atlas = PeakAtlas::new();
        let l0 = synth_level0(crate::model::peaks::SynthKind::Pad, 1, 1.0, 48_000, 120.0);
        atlas.push_media("m", 48_000, 48_000, &l0);
        let mut b = WaveformBatch::new(1, Arc::new(atlas));
        let clip = WaveformClip {
            rect: Rect::from_min_max(egui::pos2(-1000.0, 10.0), egui::pos2(1000.0, 50.0)),
            color: Color32::RED,
            media: 0,
            sample_at_x0: 0.0,
            samples_per_point: 10.0,
            gain: 1.0,
            opacity: 1.0,
        };
        let vis = Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(500.0, 500.0));
        b.push(&clip, vis);
        assert_eq!(b.len(), 1);
        assert!((b.instances[0] - -1.0).abs() < 1e-6);
        assert!((b.instances[2] - 501.0).abs() < 1e-6);
        // 999 points from the clip start at 10 samples/point.
        assert!((b.instances[8] - 9990.0).abs() < 1e-3);
        // Entirely invisible clips are skipped.
        let mut off = clip;
        off.rect = off.rect.translate(egui::vec2(0.0, 1000.0));
        b.push(&off, vis);
        assert_eq!(b.len(), 1);
    }
}
