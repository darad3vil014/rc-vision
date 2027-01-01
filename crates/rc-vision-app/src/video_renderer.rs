use eframe::egui_wgpu::{self, wgpu};
use rc_vision_core::AspectRatioMode;
use rc_vision_media::{ColorMatrix, ColorRange, PixelFormat, VideoFrame};
use std::collections::HashMap;
use std::sync::Arc;

const CAS_SHARPEN_STRENGTH: f32 = 0.65;

const VIDEO_WGSL: &str = r#"
struct Uniforms {
    uv_min: vec2<f32>,
    uv_max: vec2<f32>,
    texel_size: vec2<f32>,
    mode: u32,
    color_matrix: u32,
    full_range: u32,
    sharpen: f32,
    _pad0: u32,
    _pad1: u32,
};

@group(0) @binding(0) var<uniform> uni: Uniforms;
@group(0) @binding(1) var tex_y: texture_2d<f32>;
@group(0) @binding(2) var tex_uv: texture_2d<f32>;
@group(0) @binding(3) var tex_v: texture_2d<f32>;
@group(0) @binding(4) var tex_rgba: texture_2d<f32>;
@group(0) @binding(5) var tex_sampler: sampler;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) idx: u32) -> VsOut {
    var positions = array<vec2<f32>, 4>(
        vec2<f32>(-1.0,  1.0),
        vec2<f32>( 1.0,  1.0),
        vec2<f32>(-1.0, -1.0),
        vec2<f32>( 1.0, -1.0),
    );
    var uvs = array<vec2<f32>, 4>(
        vec2<f32>(uni.uv_min.x, uni.uv_min.y),
        vec2<f32>(uni.uv_max.x, uni.uv_min.y),
        vec2<f32>(uni.uv_min.x, uni.uv_max.y),
        vec2<f32>(uni.uv_max.x, uni.uv_max.y),
    );
    var out: VsOut;
    out.pos = vec4<f32>(positions[idx], 0.0, 1.0);
    out.uv = uvs[idx];
    return out;
}

// Noise-gated Contrast-Adaptive Sharpening on normalized luma (0..1).
// Enhances real edges (text, faces, plates) without amplifying flat low-light compression noise.
fn cas_luma(uv: vec2<f32>, texel: vec2<f32>, strength: f32) -> f32 {
    let c = textureSample(tex_y, tex_sampler, uv).r;
    if strength <= 0.001 {
        return c;
    }
    let n = textureSample(tex_y, tex_sampler, uv + vec2<f32>(0.0, -texel.y)).r;
    let s = textureSample(tex_y, tex_sampler, uv + vec2<f32>(0.0, texel.y)).r;
    let e = textureSample(tex_y, tex_sampler, uv + vec2<f32>(texel.x, 0.0)).r;
    let w = textureSample(tex_y, tex_sampler, uv + vec2<f32>(-texel.x, 0.0)).r;
    let mn = min(c, min(min(n, s), min(e, w)));
    let mx = max(c, max(max(n, s), max(e, w)));
    let contrast = mx - mn;
    let noise_gate = smoothstep(0.015, 0.08, contrast);
    let amp = sqrt(clamp(min(mn, 1.0 - mx) / max(mx, 0.0001), 0.0, 1.0));
    let weight = amp * noise_gate * (-strength * 0.22);
    return clamp((c + weight * (n + s + e + w)) / (1.0 + 4.0 * weight), 0.0, 1.0);
}

fn cas_rgb(uv: vec2<f32>, texel: vec2<f32>, strength: f32) -> vec3<f32> {
    let c = textureSample(tex_rgba, tex_sampler, uv).rgb;
    if strength <= 0.001 {
        return c;
    }
    let n = textureSample(tex_rgba, tex_sampler, uv + vec2<f32>(0.0, -texel.y)).rgb;
    let s = textureSample(tex_rgba, tex_sampler, uv + vec2<f32>(0.0, texel.y)).rgb;
    let e = textureSample(tex_rgba, tex_sampler, uv + vec2<f32>(texel.x, 0.0)).rgb;
    let w = textureSample(tex_rgba, tex_sampler, uv + vec2<f32>(-texel.x, 0.0)).rgb;
    let mn = min(c, min(min(n, s), min(e, w)));
    let mx = max(c, max(max(n, s), max(e, w)));
    let contrast = max(mx.r - mn.r, max(mx.g - mn.g, mx.b - mn.b));
    let noise_gate = smoothstep(0.015, 0.08, contrast);
    let amp = sqrt(clamp(min(mn, 1.0 - mx) / max(mx, vec3<f32>(0.0001)), vec3<f32>(0.0), vec3<f32>(1.0)));
    let weight = amp * noise_gate * (-strength * 0.20);
    return clamp((c + weight * (n + s + e + w)) / (vec3<f32>(1.0) + 4.0 * weight), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn yuv_to_rgb(y_raw: f32, u_raw: f32, v_raw: f32, matrix: u32, full_range: u32) -> vec3<f32> {
    var y = y_raw;
    var u = u_raw - 0.5;
    var v = v_raw - 0.5;
    if full_range == 0u {
        y = clamp((y_raw - 16.0 / 255.0) * (255.0 / 219.0), 0.0, 1.0);
        u = (u_raw - 128.0 / 255.0) * (255.0 / 224.0);
        v = (v_raw - 128.0 / 255.0) * (255.0 / 224.0);
    }

    var r = 0.0;
    var g = 0.0;
    var b = 0.0;
    if matrix == 1u {
        // BT.601 (SD, many IP cameras & DVR sub-streams, MJPEG)
        r = y + 1.402 * v;
        g = y - 0.344136 * u - 0.714136 * v;
        b = y + 1.772 * u;
    } else if matrix == 2u {
        // BT.2020
        r = y + 1.4746 * v;
        g = y - 0.164553 * u - 0.571353 * v;
        b = y + 1.8814 * u;
    } else {
        // BT.709 (HD / Full HD / 2K / 4K)
        r = y + 1.5748 * v;
        g = y - 0.187324 * u - 0.468124 * v;
        b = y + 1.8556 * u;
    }
    return clamp(vec3<f32>(r, g, b), vec3<f32>(0.0), vec3<f32>(1.0));
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    if uni.mode == 0u {
        // NV12: Y (R8) + UV (RG8)
        let y = cas_luma(in.uv, uni.texel_size, uni.sharpen);
        let uv = textureSample(tex_uv, tex_sampler, in.uv).rg;
        return vec4<f32>(yuv_to_rgb(y, uv.x, uv.y, uni.color_matrix, uni.full_range), 1.0);
    } else if uni.mode == 1u {
        // I420: Y (R8) + U (R8 in tex_uv.r) + V (R8 in tex_v.r)
        let y = cas_luma(in.uv, uni.texel_size, uni.sharpen);
        let u = textureSample(tex_uv, tex_sampler, in.uv).r;
        let v = textureSample(tex_v, tex_sampler, in.uv).r;
        return vec4<f32>(yuv_to_rgb(y, u, v, uni.color_matrix, uni.full_range), 1.0);
    } else {
        // RGBA
        return vec4<f32>(cas_rgb(in.uv, uni.texel_size, uni.sharpen), 1.0);
    }
}
"#;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct VideoUniforms {
    uv_min: [f32; 2],
    uv_max: [f32; 2],
    texel_size: [f32; 2],
    mode: u32,
    color_matrix: u32,
    full_range: u32,
    sharpen: f32,
    _pad: [u32; 2],
}

struct SlotGpuTextures {
    width: u32,
    height: u32,
    format: PixelFormat,
    last_sequence: u64,
    tex_y: wgpu::Texture,
    tex_uv: wgpu::Texture,
    tex_v: wgpu::Texture,
    tex_rgba: wgpu::Texture,
    uniform_buf: wgpu::Buffer,
    bind_group: wgpu::BindGroup,
}

pub struct GpuVideoRenderer {
    pipeline: wgpu::RenderPipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    slots: HashMap<u64, SlotGpuTextures>,
}

impl GpuVideoRenderer {
    pub fn init(render_state: &egui_wgpu::RenderState) {
        let device = &render_state.device;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("rc_vision_video_shader"),
            source: wgpu::ShaderSource::Wgsl(VIDEO_WGSL.into()),
        });

        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("rc_vision_video_bgl"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                tex_entry(1),
                tex_entry(2),
                tex_entry(3),
                tex_entry(4),
                wgpu::BindGroupLayoutEntry {
                    binding: 5,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });

        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("rc_vision_video_pl"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });

        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("rc_vision_video_pipeline"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: render_state.target_format,
                    blend: Some(wgpu::BlendState::REPLACE),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: wgpu::PipelineCompilationOptions::default(),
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

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("rc_vision_video_sampler"),
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            address_mode_w: wgpu::AddressMode::ClampToEdge,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });

        render_state
            .renderer
            .write()
            .callback_resources
            .insert(Self {
                pipeline,
                bind_group_layout,
                sampler,
                slots: HashMap::new(),
            });
    }

    fn upload_frame(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        slot_key: u64,
        frame: &VideoFrame,
        uv_min: [f32; 2],
        uv_max: [f32; 2],
    ) {
        let w = frame.width.max(2);
        let h = frame.height.max(2);
        let need_recreate = match self.slots.get(&slot_key) {
            Some(s) => s.width != w || s.height != h || s.format != frame.format,
            None => true,
        };

        if need_recreate {
            if self.slots.len() > 24 && !self.slots.contains_key(&slot_key) {
                self.slots.clear();
            }
            let entry = self.create_slot_textures(device, w, h, frame.format);
            self.slots.insert(slot_key, entry);
        }

        let Some(slot) = self.slots.get_mut(&slot_key) else {
            return;
        };

        let mode = match frame.format {
            PixelFormat::Nv12 => 0u32,
            PixelFormat::I420 => 1u32,
            PixelFormat::Rgba => 2u32,
        };
        let color_matrix = match frame.color_matrix {
            ColorMatrix::Bt709 => 0u32,
            ColorMatrix::Bt601 => 1u32,
            ColorMatrix::Bt2020 => 2u32,
        };
        let full_range = match frame.color_range {
            ColorRange::Limited => 0u32,
            ColorRange::Full => 1u32,
        };
        let uni = VideoUniforms {
            uv_min,
            uv_max,
            texel_size: [1.0 / w as f32, 1.0 / h as f32],
            mode,
            color_matrix,
            full_range,
            sharpen: CAS_SHARPEN_STRENGTH,
            _pad: [0; 2],
        };
        queue.write_buffer(&slot.uniform_buf, 0, bytemuck::bytes_of(&uni));

        if slot.last_sequence == frame.sequence {
            return;
        }
        slot.last_sequence = frame.sequence;

        let cw = (w / 2).max(1);
        let ch = (h / 2).max(1);
        match frame.format {
            PixelFormat::Nv12 => {
                let y_stride = frame.plane_strides[0].max(w);
                let uv_stride = frame.plane_strides[1].max(w);
                let y_off = frame.plane_offsets[0];
                let uv_off = frame.plane_offsets[1];
                write_plane(queue, &slot.tex_y, &frame.data, y_off, y_stride, w, h, 1);
                write_plane(
                    queue,
                    &slot.tex_uv,
                    &frame.data,
                    uv_off,
                    uv_stride,
                    cw,
                    ch,
                    2,
                );
            }
            PixelFormat::I420 => {
                let y_stride = frame.plane_strides[0].max(w);
                let u_stride = frame.plane_strides[1].max(cw);
                let v_stride = frame.plane_strides[2].max(cw);
                write_plane(
                    queue,
                    &slot.tex_y,
                    &frame.data,
                    frame.plane_offsets[0],
                    y_stride,
                    w,
                    h,
                    1,
                );
                write_plane(
                    queue,
                    &slot.tex_uv,
                    &frame.data,
                    frame.plane_offsets[1],
                    u_stride,
                    cw,
                    ch,
                    1,
                );
                write_plane(
                    queue,
                    &slot.tex_v,
                    &frame.data,
                    frame.plane_offsets[2],
                    v_stride,
                    cw,
                    ch,
                    1,
                );
            }
            PixelFormat::Rgba => {
                let stride = frame.plane_strides[0].max(w * 4);
                write_plane(
                    queue,
                    &slot.tex_rgba,
                    &frame.data,
                    frame.plane_offsets[0],
                    stride,
                    w,
                    h,
                    4,
                );
            }
        }
    }

    fn create_slot_textures(
        &self,
        device: &wgpu::Device,
        w: u32,
        h: u32,
        format: PixelFormat,
    ) -> SlotGpuTextures {
        let cw = (w / 2).max(1);
        let ch = (h / 2).max(1);

        let tex_y = make_tex(device, w, h, wgpu::TextureFormat::R8Unorm);
        let uv_fmt = match format {
            PixelFormat::Nv12 => wgpu::TextureFormat::Rg8Unorm,
            _ => wgpu::TextureFormat::R8Unorm,
        };
        let tex_uv = make_tex(device, cw, ch, uv_fmt);
        let tex_v = make_tex(device, cw, ch, wgpu::TextureFormat::R8Unorm);
        let tex_rgba = make_tex(
            device,
            if format == PixelFormat::Rgba { w } else { 2 },
            if format == PixelFormat::Rgba { h } else { 2 },
            wgpu::TextureFormat::Rgba8Unorm,
        );

        let view_y = tex_y.create_view(&wgpu::TextureViewDescriptor::default());
        let view_uv = tex_uv.create_view(&wgpu::TextureViewDescriptor::default());
        let view_v = tex_v.create_view(&wgpu::TextureViewDescriptor::default());
        let view_rgba = tex_rgba.create_view(&wgpu::TextureViewDescriptor::default());

        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("rc_vision_video_uni"),
            size: std::mem::size_of::<VideoUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("rc_vision_video_bg"),
            layout: &self.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&view_y),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&view_uv),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&view_v),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&view_rgba),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::Sampler(&self.sampler),
                },
            ],
        });

        SlotGpuTextures {
            width: w,
            height: h,
            format,
            last_sequence: 0,
            tex_y,
            tex_uv,
            tex_v,
            tex_rgba,
            uniform_buf,
            bind_group,
        }
    }
}

pub struct VideoRenderCallback {
    pub slot_key: u64,
    pub frame: Arc<VideoFrame>,
    pub aspect_mode: AspectRatioMode,
    pub panel_aspect: f32,
    pub zoom: f32,
    pub pan_x: f32,
    pub pan_y: f32,
}

impl egui_wgpu::CallbackTrait for VideoRenderCallback {
    fn prepare(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        _screen_descriptor: &egui_wgpu::ScreenDescriptor,
        _egui_encoder: &mut wgpu::CommandEncoder,
        callback_resources: &mut egui_wgpu::CallbackResources,
    ) -> Vec<wgpu::CommandBuffer> {
        if let Some(renderer) = callback_resources.get_mut::<GpuVideoRenderer>() {
            let z = self.zoom.clamp(1.0, 8.0);
            let (mut crop_u, mut crop_v) = (1.0f32, 1.0f32);
            if self.aspect_mode == AspectRatioMode::FillCrop
                && self.panel_aspect > 0.01
                && self.frame.height > 0
            {
                let frame_aspect = self.frame.width as f32 / self.frame.height as f32;
                if self.panel_aspect > frame_aspect {
                    crop_v = (frame_aspect / self.panel_aspect).clamp(0.05, 1.0);
                } else {
                    crop_u = (self.panel_aspect / frame_aspect).clamp(0.05, 1.0);
                }
            }
            let half_u = 0.5 * crop_u / z;
            let half_v = 0.5 * crop_v / z;
            let cx = (0.5 + self.pan_x).clamp(half_u, 1.0 - half_u);
            let cy = (0.5 + self.pan_y).clamp(half_v, 1.0 - half_v);
            renderer.upload_frame(
                device,
                queue,
                self.slot_key,
                &self.frame,
                [cx - half_u, cy - half_v],
                [cx + half_u, cy + half_v],
            );
        }
        Vec::new()
    }

    fn paint(
        &self,
        _info: egui::PaintCallbackInfo,
        render_pass: &mut wgpu::RenderPass<'static>,
        callback_resources: &egui_wgpu::CallbackResources,
    ) {
        if let Some(renderer) = callback_resources.get::<GpuVideoRenderer>()
            && let Some(slot) = renderer.slots.get(&self.slot_key)
        {
            render_pass.set_pipeline(&renderer.pipeline);
            render_pass.set_bind_group(0, &slot.bind_group, &[]);
            render_pass.draw(0..4, 0..1);
        }
    }
}

/// Compute target sub-rect inside `panel_rect` respecting the configured aspect ratio mode.
pub fn compute_video_rect(
    panel_rect: egui::Rect,
    frame_w: u32,
    frame_h: u32,
    mode: AspectRatioMode,
) -> egui::Rect {
    if panel_rect.width() <= 1.0 || panel_rect.height() <= 1.0 {
        return panel_rect;
    }
    let target_aspect = match mode {
        AspectRatioMode::Stretch | AspectRatioMode::FillCrop => return panel_rect,
        AspectRatioMode::Ratio16x9 => 16.0 / 9.0,
        AspectRatioMode::Ratio4x3 => 4.0 / 3.0,
        AspectRatioMode::Preserve => {
            if frame_w > 0 && frame_h > 0 {
                frame_w as f32 / frame_h as f32
            } else {
                16.0 / 9.0
            }
        }
    };

    let avail_aspect = panel_rect.width() / panel_rect.height();
    let (w, h) = if avail_aspect > target_aspect {
        (panel_rect.height() * target_aspect, panel_rect.height())
    } else {
        (panel_rect.width(), panel_rect.width() / target_aspect)
    };
    egui::Rect::from_center_size(panel_rect.center(), egui::vec2(w, h))
}

fn snap_rect_to_pixels(rect: egui::Rect, pixels_per_point: f32) -> egui::Rect {
    let ppp = pixels_per_point.max(1.0);
    let snap = |v: f32| (v * ppp).round() / ppp;
    egui::Rect::from_min_max(
        egui::pos2(snap(rect.min.x), snap(rect.min.y)),
        egui::pos2(snap(rect.max.x), snap(rect.max.y)),
    )
}

/// Paint a `VideoFrame` into `ui` via `egui_wgpu::Callback` on the GPU.
#[allow(clippy::too_many_arguments)]
pub fn paint_video_frame(
    ui: &mut egui::Ui,
    panel_rect: egui::Rect,
    slot_key: u64,
    frame: Arc<VideoFrame>,
    aspect_mode: AspectRatioMode,
    zoom: f32,
    pan_x: f32,
    pan_y: f32,
) -> egui::Rect {
    let ppp = ui.ctx().pixels_per_point();
    let raw_rect = compute_video_rect(panel_rect, frame.width, frame.height, aspect_mode);
    let video_rect = snap_rect_to_pixels(raw_rect, ppp).intersect(panel_rect);
    let panel_aspect = (video_rect.width() / video_rect.height().max(1.0)).max(0.01);
    ui.painter()
        .rect_filled(panel_rect, 0.0, egui::Color32::BLACK);
    if video_rect.width() < 2.0 || video_rect.height() < 2.0 {
        return video_rect;
    }
    let cb = egui_wgpu::Callback::new_paint_callback(
        video_rect,
        VideoRenderCallback {
            slot_key,
            frame,
            aspect_mode,
            panel_aspect,
            zoom,
            pan_x,
            pan_y,
        },
    );
    ui.painter().add(cb);
    video_rect
}

fn tex_entry(binding: u32) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::FRAGMENT,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    }
}

fn make_tex(device: &wgpu::Device, w: u32, h: u32, format: wgpu::TextureFormat) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: Some("rc_vision_plane"),
        size: wgpu::Extent3d {
            width: w.max(1),
            height: h.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    })
}

#[allow(clippy::too_many_arguments)]
fn write_plane(
    queue: &wgpu::Queue,
    tex: &wgpu::Texture,
    data: &[u8],
    offset: usize,
    stride: u32,
    w: u32,
    h: u32,
    bpp: u32,
) {
    if w == 0 || h == 0 || offset >= data.len() {
        return;
    }
    let row_bytes = (w as usize).saturating_mul(bpp as usize);
    let stride_usize = (stride as usize).max(row_bytes);
    let required = stride_usize
        .saturating_mul(h as usize - 1)
        .saturating_add(row_bytes);
    let slice = &data[offset..];
    if slice.len() < required {
        return;
    }
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        slice,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(stride_usize as u32),
            rows_per_image: None,
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
}
