//! The **persistent front texture** of the GPU path.
//!
//! ## Why it exists
//!
//! A swapchain texture's contents are **undefined after `present`**, wgpu 30 has no
//! buffer-age query, and the GL surface on this VM offers `RENDER_ATTACHMENT` only (no
//! `COPY_SRC`, no `COPY_DST`). So a partial frame cannot be drawn into the swapchain: the
//! pixels it must keep are not there. The renderer therefore draws **every** frame into this
//! texture (a full frame clears it, a partial frame loads it and draws inside a scissor) and
//! presenting is one full-screen draw of the texture into the swapchain image.
//!
//! The texture has the swapchain's format, so the renderer's colours (linear in, sRGB
//! encoded by the target) are exactly what they were when it drew into the swapchain; the
//! blit reads texels with `textureLoad` (no filtering, no coordinates to round) and writes
//! them back through the same encoding.

/// The texture, and the pipeline that copies it to a target of the same format.
pub struct FrontBuffer {
    texture: wgpu::Texture,
    view: wgpu::TextureView,
    size: (u32, u32),
    format: wgpu::TextureFormat,
    pipeline: wgpu::RenderPipeline,
    bind_group: wgpu::BindGroup,
    /// Whether anything has been drawn into the texture since it was created.
    drawn: bool,
}

const BLIT_SHADER: &str = r"
@group(0) @binding(0) var front: texture_2d<f32>;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    let p = vec2<f32>(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4<f32>(p * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) pos: vec4<f32>) -> @location(0) vec4<f32> {
    return textureLoad(front, vec2<i32>(pos.xy), 0);
}
";

impl FrontBuffer {
    /// A texture of `size` pixels in `format` (the swapchain's), not yet drawn into.
    pub fn new(device: &wgpu::Device, format: wgpu::TextureFormat, size: (u32, u32)) -> Self {
        let size = (size.0.max(1), size.1.max(1));
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("emuterra front buffer"),
            size: wgpu::Extent3d {
                width: size.0,
                height: size.1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("front blit layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: false },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("front blit bind group"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&view),
            }],
        });
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("front blit"),
            source: wgpu::ShaderSource::Wgsl(BLIT_SHADER.into()),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("front blit pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("front blit"),
            layout: Some(&pipeline_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                buffers: &[],
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: None,
                    write_mask: wgpu::ColorWrites::ALL,
                })],
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });
        Self {
            texture,
            view,
            size,
            format,
            pipeline,
            bind_group,
            drawn: false,
        }
    }

    /// The texture's size in pixels.
    pub fn size(&self) -> (u32, u32) {
        self.size
    }

    /// The format the texture (and the target it is presented into) has.
    pub fn format(&self) -> wgpu::TextureFormat {
        self.format
    }

    /// The texture itself (tests read it back).
    pub fn texture(&self) -> &wgpu::Texture {
        &self.texture
    }

    /// The view the renderer draws into.
    pub fn view(&self) -> &wgpu::TextureView {
        &self.view
    }

    /// Whether a **partial** frame may be drawn into the texture: it has been drawn into
    /// once, completely. A fresh texture has undefined contents, so its first frame must be
    /// a full one.
    pub fn is_drawn(&self) -> bool {
        self.drawn
    }

    /// Records that a full frame was drawn into the texture.
    pub fn mark_drawn(&mut self) {
        self.drawn = true;
    }

    /// Copies the whole texture into `target` (same size and format) and submits.
    pub fn present_to(
        &self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        target: &wgpu::TextureView,
    ) {
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("front blit"),
        });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("front blit"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
                depth_stencil_attachment: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        queue.submit([encoder.finish()]);
    }
}
