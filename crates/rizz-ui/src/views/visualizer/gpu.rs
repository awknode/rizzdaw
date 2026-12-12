//! Custom wgpu paint callback for the transport visualizer (R-UI-06).
//!
//! The callback draws a single textured-less analytic line/fill in the fragment
//! shader. CPU code only uploads the already-computed display values; all
//! interpolation, gradient colouring, glow and spectrum fill are GPU work.

use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};

use egui::{Painter, Rect, Ui};
use egui_wgpu::wgpu;
use egui_wgpu::{CallbackResources, CallbackTrait, ScreenDescriptor};

use super::{DISPLAY_POINTS, VisualizerMode, paint_fallback};

static INSTALLED: AtomicBool = AtomicBool::new(false);

/// One prepared visualizer frame passed to the GPU callback.
#[derive(Debug, Clone)]
pub struct VisualizerPaint {
    /// Drawing rectangle in points.
    pub rect: Rect,
    /// Normalized display values (scope position or spectrum magnitude).
    pub values: Vec<f32>,
    /// Oscilloscope or spectrum.
    pub mode: VisualizerMode,
    /// Freeze/fade opacity.
    pub alpha: f32,
    key: u64,
}

impl VisualizerPaint {
    /// A frame with the default transport-bar callback key.
    #[must_use]
    pub fn new(rect: Rect, values: Vec<f32>, mode: VisualizerMode, alpha: f32) -> Self {
        Self {
            rect,
            values,
            mode,
            alpha,
            key: 0,
        }
    }

    /// Uses a distinct callback key (for multiple visualizers in one frame).
    #[must_use]
    pub fn with_key(mut self, key: u64) -> Self {
        self.key = key;
        self
    }
}

/// Paints through wgpu when installed, otherwise through the egui fallback.
pub(crate) fn paint_gpu_or_fallback(ui: &Ui, paint: &VisualizerPaint) {
    if INSTALLED.load(Ordering::Relaxed) {
        let clip = ui.painter().clip_rect().intersect(paint.rect);
        ui.painter()
            .add(egui_wgpu::Callback::new_paint_callback(clip, paint.clone()));
    } else {
        paint_fallback(ui, paint);
    }
}

/// Whether the wgpu pipeline has been installed in this process.
#[must_use]
pub fn is_installed() -> bool {
    INSTALLED.load(Ordering::Relaxed)
}

/// Installs the visualizer pipeline. Call once with eframe's
/// `CreationContext::wgpu_render_state` (T-22 app wiring), next to the existing
/// waveform renderer installation.
pub fn install(render_state: &egui_wgpu::RenderState) {
    install_with(render_state, 1);
}

/// Like [`install`] with an explicit MSAA sample count matching eframe's
/// `multisampling` option.
pub fn install_with(render_state: &egui_wgpu::RenderState, msaa_samples: u32) {
    let gpu = VisualizerGpu::new(
        &render_state.device,
        render_state.target_format,
        msaa_samples.max(1),
    );
    render_state.renderer.write().callback_resources.insert(gpu);
    INSTALLED.store(true, Ordering::Relaxed);
}

struct Prepared {
    // Buffers are retained by the bind group, but keeping them here makes the
    // lifetime explicit and useful for debugging.
    _uniform: wgpu::Buffer,
    _values: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

struct VisualizerGpu {
    pipeline: wgpu::RenderPipeline,
    layout: wgpu::BindGroupLayout,
    prepared: HashMap<u64, Prepared>,
}

fn f32_bytes(values: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(values.len() * 4);
    for v in values {
        out.extend_from_slice(&v.to_ne_bytes());
    }
    out
}

impl VisualizerGpu {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat, msaa: u32) -> Self {
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rizz_visualizer"),
            source: wgpu::ShaderSource::Wgsl(include_str!("visualizer.wgsl").into()),
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rizz_visualizer_layout"),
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
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rizz_visualizer_pipeline_layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("rizz_visualizer_pipeline"),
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
        Self {
            pipeline,
            layout,
            prepared: HashMap::new(),
        }
    }
}

impl CallbackTrait for VisualizerPaint {
    fn prepare(
        &self,
        device: &wgpu::Device,
        _queue: &wgpu::Queue,
        screen: &ScreenDescriptor,
        _encoder: &mut wgpu::CommandEncoder,
        resources: &mut CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        let Some(gpu) = resources.get_mut::<VisualizerGpu>() else {
            return Vec::new();
        };
        let count = self.values.len().min(DISPLAY_POINTS).max(2);
        let mut values = self.values.clone();
        values.resize(count, 0.0);
        let rect = self.rect;
        let uniforms = [
            rect.left(),
            rect.top(),
            rect.right(),
            rect.bottom(),
            screen.size_in_pixels[0] as f32,
            screen.size_in_pixels[1] as f32,
            screen.pixels_per_point,
            match self.mode {
                VisualizerMode::Oscilloscope => 0.0,
                VisualizerMode::Spectrum => 1.0,
            },
            count as f32,
            self.alpha.clamp(0.0, 1.0),
            0.0,
            0.0,
        ];
        use wgpu::util::DeviceExt as _;
        let uniform = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("rizz_visualizer_uniforms"),
            contents: &f32_bytes(&uniforms),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
        });
        let mut value_bytes = f32_bytes(&values);
        value_bytes.resize(value_bytes.len().max(16).next_multiple_of(16), 0);
        let value_buffer = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("rizz_visualizer_values"),
            contents: &value_bytes,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rizz_visualizer_bind_group"),
            layout: &gpu.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: value_buffer.as_entire_binding(),
                },
            ],
        });
        gpu.prepared.insert(
            self.key,
            Prepared {
                _uniform: uniform,
                _values: value_buffer,
                bind_group,
            },
        );
        Vec::new()
    }

    fn paint(
        &self,
        info: egui::PaintCallbackInfo,
        pass: &mut wgpu::RenderPass<'static>,
        resources: &CallbackResources,
    ) {
        let Some(gpu) = resources.get::<VisualizerGpu>() else {
            return;
        };
        let Some(prepared) = gpu.prepared.get(&self.key) else {
            return;
        };
        let [w, h] = info.screen_size_px;
        pass.set_viewport(0.0, 0.0, w as f32, h as f32, 0.0, 1.0);
        pass.set_pipeline(&gpu.pipeline);
        pass.set_bind_group(0, &prepared.bind_group, &[]);
        pass.draw(0..6, 0..1);
    }
}

#[allow(dead_code)]
fn _assert_painter_type(_: &Painter) {}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn paint_frame_carries_normalized_values() {
        let p = VisualizerPaint::new(
            Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(10.0, 10.0)),
            vec![0.0, 0.5, 1.0],
            VisualizerMode::Spectrum,
            0.75,
        )
        .with_key(42);
        assert_eq!(p.values.len(), 3);
        assert_eq!(p.mode, VisualizerMode::Spectrum);
        assert_eq!(p.alpha, 0.75);
    }
}
