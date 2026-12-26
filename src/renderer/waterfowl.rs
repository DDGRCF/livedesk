#![forbid(unsafe_code)]
//! 将四只水鸟的三维网格画进带深度的透明图集，水面和倒影共用渲染结果。
#[path = "waterfowl/mesh.rs"]
mod mesh;
#[path = "waterfowl/rig.rs"]
mod rig;
use super::RenderTier;
use crate::scene::ducks::Duck;
use std::ops::Range;
use wgpu::{util::DeviceExt, *};

pub(super) struct FlockRenderer {
    pub color: TextureView,
    depth: TextureView,
    pipeline: RenderPipeline,
    group: BindGroup,
    bones: Buffer,
    verts: Buffer,
    indices: Buffer,
    adult: Range<u32>,
    chicks: Range<u32>,
}
impl FlockRenderer {
    pub fn new(
        device: &Device,
        tier: RenderTier,
        paint: &TextureView,
        primaries: &TextureView,
        sampler: &Sampler,
    ) -> Self {
        let cell = match tier {
            RenderTier::High => 224,
            RenderTier::Medium => 160,
            RenderTier::Software => 96,
        };
        let surface = |format, usage| {
            device
                .create_texture(&TextureDescriptor {
                    label: Some("水鸟图集"),
                    size: Extent3d {
                        width: 4 * cell,
                        height: 3 * cell,
                        depth_or_array_layers: 1,
                    },
                    mip_level_count: 1,
                    sample_count: 1,
                    dimension: TextureDimension::D2,
                    format,
                    usage: TextureUsages::RENDER_ATTACHMENT | usage,
                    view_formats: &[],
                })
                .create_view(&Default::default())
        };
        let format = TextureFormat::Rgba8UnormSrgb;
        let color = surface(format, TextureUsages::TEXTURE_BINDING);
        let depth = surface(TextureFormat::Depth16Unorm, TextureUsages::empty());
        let mut mesh = mesh::Mesh::default();
        mesh.bird(false);
        let adult = 0..mesh.indices.len() as u32;
        mesh.bird(true);
        let chicks = adult.end..mesh.indices.len() as u32;
        let buffer = |label, contents, usage| {
            device.create_buffer_init(&util::BufferInitDescriptor {
                label: Some(label),
                contents,
                usage,
            })
        };
        let verts = buffer(
            "水鸟顶点",
            bytemuck::cast_slice(&mesh.vertices),
            BufferUsages::VERTEX,
        );
        let indices = buffer(
            "水鸟索引",
            bytemuck::cast_slice(&mesh.indices),
            BufferUsages::INDEX,
        );
        let bones = device.create_buffer(&BufferDescriptor {
            label: Some("关节矩阵"),
            size: std::mem::size_of::<[rig::Skeleton; 4]>() as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("水鸟蒙皮"),
            source: ShaderSource::Wgsl(include_str!("shaders/feathers.wgsl").into()),
        });
        let attributes = vertex_attr_array![0=>Float32x3,1=>Float32x3,2=>Float32x3,3=>Float32x3];
        let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("水鸟模型"),
            layout: None,
            vertex: VertexState {
                module: &shader,
                entry_point: Some("skin"),
                buffers: &[VertexBufferLayout {
                    array_stride: std::mem::size_of::<mesh::Vertex>() as u64,
                    step_mode: VertexStepMode::Vertex,
                    attributes: &attributes,
                }],
                compilation_options: Default::default(),
            },
            fragment: Some(FragmentState {
                module: &shader,
                entry_point: Some("shade"),
                targets: &[Some(format.into())],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            multisample: Default::default(),
            multiview: None,
            cache: None,
            depth_stencil: Some(DepthStencilState {
                format: TextureFormat::Depth16Unorm,
                depth_write_enabled: true,
                depth_compare: CompareFunction::LessEqual,
                stencil: Default::default(),
                bias: Default::default(),
            }),
        });
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("羽毛与骨架"),
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: bones.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(paint),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: BindingResource::TextureView(primaries),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::Sampler(sampler),
                },
            ],
        });
        Self {
            color,
            depth,
            pipeline,
            group,
            bones,
            verts,
            indices,
            adult,
            chicks,
        }
    }

    pub fn render(
        &self,
        queue: &Queue,
        encoder: &mut CommandEncoder,
        birds: &[Duck; 4],
    ) -> [[f32; 4]; 4] {
        let poses: [_; 4] = std::array::from_fn(|i| rig::Skeleton::animate(&birds[i], i));
        queue.write_buffer(&self.bones, 0, bytemuck::cast_slice(&poses));
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("水鸟与飞羽"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view: &self.color,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(Color::TRANSPARENT),
                    store: StoreOp::Store,
                },
            })],
            depth_stencil_attachment: Some(RenderPassDepthStencilAttachment {
                view: &self.depth,
                depth_ops: Some(Operations {
                    load: LoadOp::Clear(1.),
                    store: StoreOp::Discard,
                }),
                stencil_ops: None,
            }),
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&self.pipeline);
        pass.set_bind_group(0, &self.group, &[]);
        pass.set_vertex_buffer(0, self.verts.slice(..));
        pass.set_index_buffer(self.indices.slice(..), IndexFormat::Uint16);
        pass.draw_indexed(self.adult.clone(), 0, 0..1);
        pass.draw_indexed(self.chicks.clone(), 0, 1..4);
        poses.map(|p| p.tile)
    }
}
