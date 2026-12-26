#![forbid(unsafe_code)]
use super::RenderTier;
#[path = "waterfowl.rs"]
mod waterfowl;
use crate::scene::{time_of_day::LightingParams, tree, Pond, BRANCHES};
use bytemuck::{Pod, Zeroable};
use wgpu::*;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct Frame {
    clock: [f32; 4],
    light: [f32; 4],
    spark: [f32; 4],
    lily: [f32; 4],
    scatter: [f32; 4],
    ripples: [[f32; 4]; 8],
    fish: [[f32; 4]; 5],
    swim: [[f32; 4]; 5],
    ducks: [[f32; 4]; 4],
    gestures: [[f32; 4]; 4],
    flight: [[f32; 4]; 4],
    region: [[f32; 4]; 4],
    branches: [[f32; 4]; BRANCHES.len()],
    food: [[f32; 4]; 5],
    wood: [[f32; 4]; tree::COUNT * 2],
    radii: [[f32; 4]; tree::COUNT * 2],
    tips: [[f32; 4]; tree::TIPS.len() * 2],
}

pub(super) struct Canvas {
    uniform: Buffer,
    group: BindGroup,
    bank: RenderPipeline,
    koi: RenderPipeline,
    birds: RenderPipeline,
    models: waterfowl::FlockRenderer,
    wood: RenderPipeline,
    objects: RenderPipeline,
    air: RenderPipeline,
    tier: RenderTier,
    srgb: bool,
}

fn upload(
    device: &Device,
    queue: &Queue,
    bytes: &[u8],
    label: &str,
    levels: u32,
) -> Result<TextureView, String> {
    let mut img = image::load_from_memory(bytes)
        .map_err(|e| format!("{label} 解码失败: {e}"))?
        .into_rgba8();
    let mut size = Extent3d {
        width: img.width(),
        height: img.height(),
        depth_or_array_layers: 1,
    };
    let tex = device.create_texture(&TextureDescriptor {
        label: Some(label),
        size,
        mip_level_count: levels,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::Rgba8UnormSrgb,
        usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        view_formats: &[],
    });
    // 图集缩小时使用预滤波层，减少细叶和羽毛随运动产生的闪烁。
    for mip_level in 0..levels {
        if mip_level > 0 {
            size.width /= 2;
            size.height /= 2;
            img = image::imageops::thumbnail(&img, size.width, size.height);
        }
        queue.write_texture(
            TexelCopyTextureInfo {
                mip_level,
                ..tex.as_image_copy()
            },
            &img,
            TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4 * size.width),
                rows_per_image: None,
            },
            size,
        );
    }
    Ok(tex.create_view(&Default::default()))
}

impl Canvas {
    pub fn new(
        device: &Device,
        queue: &Queue,
        format: TextureFormat,
        tier: RenderTier,
    ) -> Result<Self, String> {
        let bank = upload(
            device,
            queue,
            include_bytes!("../../assets/pond/bank.png"),
            "花岸",
            1,
        )?;
        let atlas = upload(
            device,
            queue,
            include_bytes!("../../assets/pond/atlas.png"),
            "花塘图集",
            4,
        )?;
        let swimmers = upload(
            device,
            queue,
            include_bytes!("../../assets/pond/swimmers.png"),
            "水鸟游姿",
            3,
        )?;
        let primaries = upload(
            device,
            queue,
            include_bytes!("../../assets/pond/flight.png"),
            "飞羽笔触",
            3,
        )?;
        let sampler = device.create_sampler(&SamplerDescriptor {
            mag_filter: FilterMode::Linear,
            min_filter: FilterMode::Linear,
            mipmap_filter: FilterMode::Linear,
            ..Default::default()
        });
        let models = waterfowl::FlockRenderer::new(device, tier, &swimmers, &primaries, &sampler);
        let uniform = device.create_buffer(&BufferDescriptor {
            label: Some("pond-frame"),
            size: std::mem::size_of::<Frame>() as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let entry = |binding, ty| BindGroupLayoutEntry {
            binding,
            visibility: ShaderStages::VERTEX_FRAGMENT,
            ty,
            count: None,
        };
        let texture = BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: true },
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        };
        let bgl = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("pond"),
            entries: &[
                entry(
                    0,
                    BindingType::Buffer {
                        ty: BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
                entry(1, texture),
                entry(2, texture),
                entry(3, BindingType::Sampler(SamplerBindingType::Filtering)),
                entry(4, texture),
            ],
        });
        let group = device.create_bind_group(&BindGroupDescriptor {
            label: Some("pond"),
            layout: &bgl,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(&bank),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::TextureView(&atlas),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: BindingResource::Sampler(&sampler),
                },
                BindGroupEntry {
                    binding: 4,
                    resource: BindingResource::TextureView(&models.color),
                },
            ],
        });
        let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("pond"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });
        let module = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("花塘与水鸟"),
            source: ShaderSource::Wgsl(
                concat!(
                    include_str!("shaders/pond.wgsl"),
                    "\n",
                    include_str!("shaders/ducks.wgsl")
                )
                .into(),
            ),
        });
        let pipeline = |vs, fs, blend| {
            device.create_render_pipeline(&RenderPipelineDescriptor {
                label: Some(vs),
                layout: Some(&layout),
                vertex: VertexState {
                    module: &module,
                    entry_point: Some(vs),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(FragmentState {
                    module: &module,
                    entry_point: Some(fs),
                    targets: &[Some(ColorTargetState {
                        format,
                        blend,
                        write_mask: ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview: None,
                cache: None,
            })
        };
        let alpha = Some(BlendState::ALPHA_BLENDING);
        Ok(Self {
            uniform,
            models,
            group,
            bank: pipeline("bank_vs", "bank_fs", None),
            koi: pipeline("koi_vs", "koi_fs", alpha),
            birds: pipeline("duck_vs", "duck_fs", alpha),
            wood: pipeline("wood_vs", "wood_fs", alpha),
            objects: pipeline("objects_vs", "objects_fs", alpha),
            air: pipeline("air_vs", "air_fs", alpha),
            tier,
            srgb: format.is_srgb(),
        })
    }

    pub fn draw(
        &self,
        queue: &Queue,
        encoder: &mut CommandEncoder,
        view: &TextureView,
        pond: &Pond,
        light: &LightingParams,
        glow: bool,
        aspect: f32,
    ) {
        let trees = [pond.tree(0, aspect), pond.tree(1, aspect)];
        // 远处的鸭子先画，飞行中的鸭子最后画；命中检测使用相同的水深顺序。
        let tiles = self.models.render(queue, encoder, &pond.flock.birds);
        let mut ordered: [_; 4] = std::array::from_fn(|i| (pond.flock.birds[i], tiles[i]));
        ordered.sort_unstable_by(|(a, _), (b, _)| {
            (a.pos[1] + a.altitude).total_cmp(&(b.pos[1] + b.altitude))
        });
        let birds = ordered.map(|(b, _)| b);
        let frame = Frame {
            region: ordered.map(|(_, tile)| tile),
            clock: [pond.time, aspect, pond.breeze, light.night_factor],
            light: [
                light.sun_color[0],
                light.sun_color[1],
                light.sun_color[2],
                if self.srgb { 1.0 } else { 0.0 },
            ],
            spark: [
                if glow { light.firefly_alpha } else { 0.0 },
                light.dew_sparkle,
                0.0,
                pond.touch,
            ],
            lily: {
                let [x, y] = pond.lily(aspect);
                [
                    x,
                    y,
                    pond.garden.growth.stage as f32,
                    if pond.garden.ready() { 1.0 } else { 0.0 },
                ]
            },
            scatter: pond.scatter,
            ripples: pond.ripples(),
            fish: std::array::from_fn(|i| {
                let f = &pond.fish[i];
                [f.pos[0], f.pos[1], f.heading, f.length]
            }),
            swim: std::array::from_fn(|i| {
                let f = &pond.fish[i];
                [f.phase, f.burst, f.belly, f.growth]
            }),
            food: std::array::from_fn(|i| {
                let fish = &pond.fish[i];
                let [x, y] = fish.food.unwrap_or([0.0; 2]);
                [x, y, if fish.food.is_some() { 1.0 } else { 0.0 }, fish.bite]
            }),
            wood: std::array::from_fn(|i| trees[i / tree::COUNT].segment(i % tree::COUNT)),
            radii: std::array::from_fn(|i| trees[i / tree::COUNT].thickness(i % tree::COUNT)),
            tips: std::array::from_fn(|i| {
                let n = i % tree::TIPS.len();
                let [x, y, _, a] = trees[i / tree::TIPS.len()].joints[tree::TIPS[n]];
                [
                    x,
                    y,
                    [0.205, 0.175, 0.285, 0.133][n],
                    a + pond.breeze * 0.13 * crate::scene::wind::canopy(pond.time, x, i),
                ]
            }),
            ducks: std::array::from_fn(|i| {
                let b = birds[i];
                [
                    b.pos[0],
                    b.pos[1],
                    if b.visible() { b.size } else { 0.0 },
                    b.yaw,
                ]
            }),
            gestures: std::array::from_fn(|i| {
                let b = birds[i];
                [b.stroke, b.dip, b.glance, b.alarm]
            }),
            flight: std::array::from_fn(|i| {
                let b = birds[i];
                [b.altitude, b.beat, b.speed, b.spread]
            }),
            branches: std::array::from_fn(|i| {
                let (x, y, h, a) = pond.branch(i, aspect);
                [x, y, h, a]
            }),
        };
        queue.write_buffer(&self.uniform, 0, bytemuck::bytes_of(&frame));
        let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
            label: Some("花塘"),
            color_attachments: &[Some(RenderPassColorAttachment {
                view,
                resolve_target: None,
                ops: Operations {
                    load: LoadOp::Clear(Color::BLACK),
                    store: StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_bind_group(0, &self.group, &[]);
        pass.set_pipeline(&self.bank);
        pass.draw(0..3, 0..1);
        pass.set_pipeline(&self.wood);
        pass.draw(0..6, 0..tree::COUNT as u32 * 2);
        pass.set_pipeline(&self.koi);
        // 每尾鱼包括 24 段躯干、尾鳍和两片独立胸鳍。
        pass.draw(0..(24 + 2) * 6, 0..5);
        pass.set_pipeline(&self.objects);
        pass.draw(0..6, 0..12);
        pass.set_pipeline(&self.birds);
        pass.draw(0..6, 0..12);
        pass.set_pipeline(&self.objects);
        pass.draw(
            0..6,
            20..(28 + BRANCHES.len() as u32 + tree::TIPS.len() as u32 * 2),
        );
        pass.set_pipeline(&self.air);
        pass.draw(0..6, 0..self.tier.particle_count() * 3 + 32);
    }
}
