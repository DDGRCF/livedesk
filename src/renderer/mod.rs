//! Lightweight single-pass `wgpu` renderer for the true 2.5D independent-entity scene graph!
//! Renders in ONE pass (zero extra FBOs, zero heavy game engine, zero new `unsafe`):
//!   1. Unobstructed background (`bg_clean.jpg` with locked chateau, moon, stars, shooting star, mist)
//!   2. 22 depth-sorted independent botanical entities (`texture_2d_array` + per-entity spring physics)
//!   3. Stateless GPU-instanced petals & companion fireflies
//!
//! Hardware fallback: Discrete GPU -> Integrated GPU -> Virtual GPU -> Software (WARP / llvmpipe).

mod assets;

use crate::block_on::block_on;
use crate::config::AdapterPreference;
use crate::scene::distant::{DistantActorInstance, DistantWorld, MAX_DISTANT_ACTORS};
use crate::scene::entities::{EntityInstance, EntityScene, SPRITE_COUNT};
use crate::scene::time_of_day::LightingParams;
use bytemuck::{Pod, Zeroable};
use std::sync::Arc;
use wgpu::{
    AdapterInfo, Backend, Backends, BindGroup, BindGroupDescriptor, BindGroupEntry,
    BindGroupLayout, BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingResource, BindingType,
    BlendState, Buffer, BufferAddress, BufferBindingType, BufferDescriptor, BufferUsages, Color,
    ColorTargetState, ColorWrites, CommandEncoderDescriptor, Device, DeviceDescriptor, DeviceType,
    Extent3d, Features, FilterMode, FragmentState, Instance, InstanceDescriptor, Limits, LoadOp,
    Operations, PipelineLayoutDescriptor, PowerPreference, Queue, RenderPassColorAttachment,
    RenderPassDescriptor, RenderPipeline, RenderPipelineDescriptor, RequestAdapterOptions,
    SamplerBindingType, SamplerDescriptor, ShaderModuleDescriptor, ShaderSource, ShaderStages,
    StoreOp, Surface, SurfaceConfiguration, SurfaceError, TextureDescriptor, TextureDimension,
    TextureFormat, TextureSampleType, TextureUsages, TextureViewDimension, VertexAttribute,
    VertexBufferLayout, VertexFormat, VertexState, VertexStepMode,
};
use winit::window::Window;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RenderTier {
    High,     // Discrete GPU
    Medium,   // Integrated GPU / Virtual GPU
    Software, // CPU software rasterizer (WARP / llvmpipe)
}

impl RenderTier {
    pub fn label(self) -> &'static str {
        match self {
            Self::High => "独显·高画质",
            Self::Medium => "核显·均衡省电",
            Self::Software => "软件渲染·极简轻量",
        }
    }

    pub fn quality_level(self) -> f32 {
        match self {
            Self::High => 2.0,
            Self::Medium => 1.0,
            Self::Software => 0.0,
        }
    }

    pub fn active_fps(self) -> u32 {
        match self {
            Self::High => 60,
            Self::Medium => 30,
            Self::Software => 15,
        }
    }

    pub fn idle_fps(self) -> u32 {
        match self {
            Self::High => 24,
            Self::Medium => 15,
            Self::Software => 8,
        }
    }

    pub fn particle_count(self) -> u32 {
        match self {
            Self::High => 180,
            Self::Medium => 96,
            Self::Software => 30,
        }
    }
}

#[repr(C)]
#[derive(Debug, Clone, Copy, Pod, Zeroable)]
pub struct SceneUniform {
    pub time_and_wind: [f32; 4],
    pub parallax_and_cfg: [f32; 4],
    pub sky_top: [f32; 4],
    pub sky_horizon: [f32; 4],
    pub sun_color: [f32; 4],
    pub ambient_color: [f32; 4],
    pub shadow_tint: [f32; 4],
    pub mist_color: [f32; 4],
    pub light_and_disc: [f32; 4],
    pub astro_and_particles: [f32; 4],
    pub cursor_and_state: [f32; 4],
    pub shooting_star: [f32; 4],
    pub sky_event: [f32; 4],
    pub impulses: [[f32; 4]; 8],
}

impl SceneUniform {
    #[allow(clippy::too_many_arguments)]
    pub fn from_state(
        time: f32,
        wind: f32,
        aspect: f32,
        parallax: [f32; 2],
        quality_level: f32,
        distant_ember_enabled: bool,
        light: &LightingParams,
        cursor_and_state: [f32; 4],
        shooting_star: [f32; 4],
        sky_event: [f32; 4],
        impulses: [[f32; 4]; 8],
    ) -> Self {
        Self {
            time_and_wind: [time, wind, aspect.max(0.25), light.night_factor],
            parallax_and_cfg: [
                parallax[0],
                parallax[1],
                quality_level,
                if distant_ember_enabled {
                    light.distant_ember
                } else {
                    0.0
                },
            ],
            sky_top: [light.sky_top[0], light.sky_top[1], light.sky_top[2], light.sun_glow],
            sky_horizon: [
                light.sky_horizon[0],
                light.sky_horizon[1],
                light.sky_horizon[2],
                light.exposure,
            ],
            sun_color: [
                light.sun_color[0],
                light.sun_color[1],
                light.sun_color[2],
                light.god_ray_strength,
            ],
            ambient_color: [
                light.ambient_color[0],
                light.ambient_color[1],
                light.ambient_color[2],
                light.backlight_strength,
            ],
            shadow_tint: [
                light.shadow_tint[0],
                light.shadow_tint[1],
                light.shadow_tint[2],
                light.dew_sparkle,
            ],
            mist_color: [
                light.mist_color[0],
                light.mist_color[1],
                light.mist_color[2],
                light.mist_density,
            ],
            light_and_disc: [
                light.light_dir[0],
                light.light_dir[1],
                light.disc_pos[0],
                light.disc_pos[1],
            ],
            astro_and_particles: [
                light.moon_alpha,
                light.star_alpha,
                light.firefly_alpha,
                light.petal_alpha,
            ],
            cursor_and_state,
            shooting_star,
            sky_event,
            impulses,
        }
    }
}

const HDR_FORMAT: TextureFormat = TextureFormat::Rgba16Float;

struct AtmoPass {
    pipeline: RenderPipeline,
    bind_group: BindGroup,
}

struct CompositePass {
    pipeline: RenderPipeline,
    bgl: BindGroupLayout,
    sampler: wgpu::Sampler,
    hdr_view: wgpu::TextureView,
    bind_group: BindGroup,
}

struct DistantPass {
    pipeline: RenderPipeline,
    instance_buf: Buffer,
    max_instances: u32,
}

struct EntityPass {
    pipeline: RenderPipeline,
    bind_group: BindGroup,
    instance_buf: Buffer,
    max_instances: u32,
}

pub struct Renderer {
    surface: Surface<'static>,
    config: SurfaceConfiguration,
    device: Device,
    queue: Queue,
    scene_pipeline: RenderPipeline,
    atmo_pass: Option<AtmoPass>,
    distant_pass: DistantPass,
    entity_pass: Option<EntityPass>,
    particle_pipeline: RenderPipeline,
    composite_pass: CompositePass,
    uniform_buf: Buffer,
    bind_group: BindGroup,
    pub tier: RenderTier,
    pub adapter_info: AdapterInfo,
}

fn backend_rank(backend: Backend) -> u8 {
    #[cfg(windows)]
    {
        match backend {
            Backend::Dx12 => 0,
            Backend::Vulkan => 1,
            Backend::Gl => 2,
            _ => 3,
        }
    }
    #[cfg(not(windows))]
    {
        match backend {
            Backend::Vulkan => 0,
            Backend::Gl => 1,
            _ => 2,
        }
    }
}

fn device_type_rank(dt: DeviceType, pref: AdapterPreference) -> Option<u8> {
    match pref {
        AdapterPreference::Auto => match dt {
            DeviceType::DiscreteGpu => Some(0),
            DeviceType::IntegratedGpu => Some(1),
            DeviceType::VirtualGpu => Some(2),
            DeviceType::Cpu => Some(3),
            DeviceType::Other => Some(4),
        },
        AdapterPreference::PreferIntegrated => match dt {
            DeviceType::IntegratedGpu => Some(0),
            DeviceType::DiscreteGpu => Some(1),
            DeviceType::VirtualGpu => Some(2),
            DeviceType::Cpu => Some(3),
            DeviceType::Other => Some(4),
        },
        AdapterPreference::ForceSoftware => match dt {
            DeviceType::Cpu => Some(0),
            _ => None,
        },
    }
}

fn tier_for_device_type(dt: DeviceType) -> RenderTier {
    match dt {
        DeviceType::DiscreteGpu => RenderTier::High,
        DeviceType::IntegratedGpu | DeviceType::VirtualGpu => RenderTier::Medium,
        DeviceType::Cpu | DeviceType::Other => RenderTier::Software,
    }
}

fn generate_tileable_noise_lut(size: u32) -> Vec<u8> {
    fn hash_wrap(ix: i32, iy: i32, period: i32) -> f32 {
        let x = ix.rem_euclid(period) as u32;
        let y = iy.rem_euclid(period) as u32;
        let mut h = x.wrapping_mul(374761393).wrapping_add(y.wrapping_mul(668265263));
        h = (h ^ (h >> 13)).wrapping_mul(1274126177);
        ((h ^ (h >> 16)) & 0xFFFF) as f32 / 65535.0
    }
    fn smooth_grid(u: f32, v: f32, period: i32) -> f32 {
        let x = u * period as f32;
        let y = v * period as f32;
        let ix = x.floor() as i32;
        let iy = y.floor() as i32;
        let fx = x - ix as f32;
        let fy = y - iy as f32;
        let sx = fx * fx * (3.0 - 2.0 * fx);
        let sy = fy * fy * (3.0 - 2.0 * fy);
        let a = hash_wrap(ix, iy, period);
        let b = hash_wrap(ix + 1, iy, period);
        let c = hash_wrap(ix, iy + 1, period);
        let d = hash_wrap(ix + 1, iy + 1, period);
        (a + (b - a) * sx) + ((c + (d - c) * sx) - (a + (b - a) * sx)) * sy
    }
    let mut data = Vec::with_capacity((size * size) as usize);
    for y in 0..size {
        let v = y as f32 / size as f32;
        for x in 0..size {
            let u = x as f32 / size as f32;
            let n = smooth_grid(u, v, 4) * 0.50
                + smooth_grid(u, v, 8) * 0.28
                + smooth_grid(u, v, 16) * 0.14
                + smooth_grid(u, v, 32) * 0.08;
            data.push((n.clamp(0.0, 1.0) * 255.0) as u8);
        }
    }
    data
}

struct SceneResources {
    bgl: BindGroupLayout,
    bg: BindGroup,
    bg_shader_src: &'static str,
    atmo_pass: Option<AtmoPass>,
    entity_pass: Option<EntityPass>,
}

fn create_hdr_target_and_bg(
    device: &Device,
    bgl: &BindGroupLayout,
    uniform_buf: &Buffer,
    sampler: &wgpu::Sampler,
    width: u32,
    height: u32,
) -> (wgpu::TextureView, BindGroup) {
    let hdr_tex = device.create_texture(&TextureDescriptor {
        label: Some("linear-hdr-buffer"),
        size: Extent3d {
            width: width.max(1),
            height: height.max(1),
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: HDR_FORMAT,
        usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::TEXTURE_BINDING,
        view_formats: &[],
    });
    let hdr_view = hdr_tex.create_view(&wgpu::TextureViewDescriptor::default());
    let bind_group = device.create_bind_group(&BindGroupDescriptor {
        label: Some("composite-bg"),
        layout: bgl,
        entries: &[
            BindGroupEntry {
                binding: 0,
                resource: uniform_buf.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 1,
                resource: BindingResource::TextureView(&hdr_view),
            },
            BindGroupEntry {
                binding: 2,
                resource: BindingResource::Sampler(sampler),
            },
        ],
    });
    (hdr_view, bind_group)
}

fn build_composite_pass(
    device: &Device,
    uniform_buf: &Buffer,
    output_format: TextureFormat,
    width: u32,
    height: u32,
) -> CompositePass {
    let bgl = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some("composite-bgl"),
        entries: &[
            BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 1,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: true },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 2,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Sampler(SamplerBindingType::Filtering),
                count: None,
            },
        ],
    });
    let sampler = device.create_sampler(&SamplerDescriptor {
        label: Some("hdr-composite-sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        mipmap_filter: FilterMode::Nearest,
        ..Default::default()
    });
    let (hdr_view, bind_group) =
        create_hdr_target_and_bg(device, &bgl, uniform_buf, &sampler, width, height);
    let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
        label: Some("composite-layout"),
        bind_group_layouts: &[&bgl],
        push_constant_ranges: &[],
    });
    let shader = device.create_shader_module(ShaderModuleDescriptor {
        label: Some("composite-wgsl"),
        source: ShaderSource::Wgsl(include_str!("shaders/composite.wgsl").into()),
    });
    let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some("composite-pipeline"),
        layout: Some(&layout),
        vertex: VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[],
            compilation_options: Default::default(),
        },
        fragment: Some(FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: &[Some(ColorTargetState {
                format: output_format,
                blend: None,
                write_mask: ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        multiview: None,
        cache: None,
    });
    CompositePass {
        pipeline,
        bgl,
        sampler,
        hdr_view,
        bind_group,
    }
}

fn distant_actor_layout() -> VertexBufferLayout<'static> {
    const ATTRS: [VertexAttribute; 2] = [
        VertexAttribute {
            offset: 0,
            shader_location: 0,
            format: VertexFormat::Float32x4,
        },
        VertexAttribute {
            offset: 16,
            shader_location: 1,
            format: VertexFormat::Float32x4,
        },
    ];
    VertexBufferLayout {
        array_stride: std::mem::size_of::<DistantActorInstance>() as BufferAddress,
        step_mode: VertexStepMode::Instance,
        attributes: &ATTRS,
    }
}

fn build_distant_pass(
    device: &Device,
    layout: &wgpu::PipelineLayout,
    format: TextureFormat,
) -> DistantPass {
    let shader = device.create_shader_module(ShaderModuleDescriptor {
        label: Some("distant-actors-wgsl"),
        source: ShaderSource::Wgsl(include_str!("shaders/distant_actors.wgsl").into()),
    });
    let pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
        label: Some("distant-actors-pipeline"),
        layout: Some(layout),
        vertex: VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            buffers: &[distant_actor_layout()],
            compilation_options: Default::default(),
        },
        fragment: Some(FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            targets: &[Some(ColorTargetState {
                format,
                blend: Some(BlendState::ALPHA_BLENDING),
                write_mask: ColorWrites::ALL,
            })],
            compilation_options: Default::default(),
        }),
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        multiview: None,
        cache: None,
    });
    let instance_buf = device.create_buffer(&BufferDescriptor {
        label: Some("distant-actor-instances"),
        size: (MAX_DISTANT_ACTORS * std::mem::size_of::<DistantActorInstance>()) as u64,
        usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
        mapped_at_creation: false,
    });
    DistantPass {
        pipeline,
        instance_buf,
        max_instances: MAX_DISTANT_ACTORS as u32,
    }
}

fn entity_instance_layout() -> VertexBufferLayout<'static> {
    const ATTRS: [VertexAttribute; 3] = [
        VertexAttribute {
            offset: 0,
            shader_location: 0,
            format: VertexFormat::Float32x4,
        },
        VertexAttribute {
            offset: 16,
            shader_location: 1,
            format: VertexFormat::Float32x4,
        },
        VertexAttribute {
            offset: 32,
            shader_location: 2,
            format: VertexFormat::Float32x4,
        },
    ];
    VertexBufferLayout {
        array_stride: std::mem::size_of::<EntityInstance>() as BufferAddress,
        step_mode: VertexStepMode::Instance,
        attributes: &ATTRS,
    }
}

fn build_scene_resources(
    device: &Device,
    queue: &Queue,
    format: TextureFormat,
    uniform_buf: &Buffer,
    loaded_scene: Option<assets::LoadedScene>,
    max_entities: u32,
) -> SceneResources {
    let lut_size = 256u32;
    let noise_tex = device.create_texture(&TextureDescriptor {
        label: Some("mist-noise-lut"),
        size: Extent3d {
            width: lut_size,
            height: lut_size,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: TextureDimension::D2,
        format: TextureFormat::R8Unorm,
        usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
        view_formats: &[],
    });
    {
        let lut_bytes = generate_tileable_noise_lut(lut_size);
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &noise_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &lut_bytes,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(lut_size),
                rows_per_image: Some(lut_size),
            },
            Extent3d {
                width: lut_size,
                height: lut_size,
                depth_or_array_layers: 1,
            },
        );
    }
    let noise_view = noise_tex.create_view(&wgpu::TextureViewDescriptor::default());
    let shared_samp = device.create_sampler(&SamplerDescriptor {
        label: Some("shared-linear-sampler"),
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        address_mode_w: wgpu::AddressMode::Repeat,
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        mipmap_filter: FilterMode::Nearest,
        ..Default::default()
    });
    let clamp_samp = device.create_sampler(&SamplerDescriptor {
        label: Some("entity-clamp-sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        mipmap_filter: FilterMode::Nearest,
        ..Default::default()
    });

    if let Some(scene) = loaded_scene {
        log::info!(
            "场景背景 {}x{} | 控制遮罩 {}x{} | 独立实体={} | 路径={}",
            scene.width,
            scene.height,
            scene.mask_width,
            scene.mask_height,
            if scene.sprite_layers_rgba.is_some() {
                "5类透明元件 (texture_2d_array)"
            } else {
                "无"
            },
            scene.source_path.display()
        );

        let scene_tex = device.create_texture(&TextureDescriptor {
            label: Some("bg-clean-srgb"),
            size: Extent3d {
                width: scene.width,
                height: scene.height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8UnormSrgb,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &scene_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &scene.rgba_srgb,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(scene.width * 4),
                rows_per_image: Some(scene.height),
            },
            Extent3d {
                width: scene.width,
                height: scene.height,
                depth_or_array_layers: 1,
            },
        );

        let mask_tex = device.create_texture(&TextureDescriptor {
            label: Some("bg-fx-mask"),
            size: Extent3d {
                width: scene.mask_width,
                height: scene.mask_height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format: TextureFormat::Rgba8Unorm,
            usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
            view_formats: &[],
        });
        queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &mask_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &scene.mask_rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(scene.mask_width * 4),
                rows_per_image: Some(scene.mask_height),
            },
            Extent3d {
                width: scene.mask_width,
                height: scene.mask_height,
                depth_or_array_layers: 1,
            },
        );

        // Build optional 5-layer RGBA texture array for independent botanical entities!
        let entity_pass = scene.sprite_layers_rgba.as_ref().map(|layers| {
            let sz = scene.sprite_size;
            let sprite_tex = device.create_texture(&TextureDescriptor {
                label: Some("botanical-entities-array"),
                size: Extent3d {
                    width: sz,
                    height: sz,
                    depth_or_array_layers: SPRITE_COUNT as u32,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TextureFormat::Rgba8UnormSrgb,
                usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
                view_formats: &[],
            });
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &sprite_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                layers,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(sz * 4),
                    rows_per_image: Some(sz),
                },
                Extent3d {
                    width: sz,
                    height: sz,
                    depth_or_array_layers: SPRITE_COUNT as u32,
                },
            );
            let sprite_view = sprite_tex.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(TextureViewDimension::D2Array),
                ..Default::default()
            });

            let e_bgl = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
                label: Some("entity-bgl"),
                entries: &[
                    BindGroupLayoutEntry {
                        binding: 0,
                        visibility: ShaderStages::VERTEX_FRAGMENT,
                        ty: BindingType::Buffer {
                            ty: BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    BindGroupLayoutEntry {
                        binding: 1,
                        visibility: ShaderStages::FRAGMENT,
                        ty: BindingType::Texture {
                            sample_type: TextureSampleType::Float { filterable: true },
                            view_dimension: TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    BindGroupLayoutEntry {
                        binding: 2,
                        visibility: ShaderStages::FRAGMENT,
                        ty: BindingType::Sampler(SamplerBindingType::Filtering),
                        count: None,
                    },
                    BindGroupLayoutEntry {
                        binding: 3,
                        visibility: ShaderStages::FRAGMENT,
                        ty: BindingType::Texture {
                            sample_type: TextureSampleType::Float { filterable: true },
                            view_dimension: TextureViewDimension::D2Array,
                            multisampled: false,
                        },
                        count: None,
                    },
                ],
            });
            let e_bg = device.create_bind_group(&BindGroupDescriptor {
                label: Some("entity-bg"),
                layout: &e_bgl,
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: uniform_buf.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: BindingResource::TextureView(&noise_view),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: BindingResource::Sampler(&clamp_samp),
                    },
                    BindGroupEntry {
                        binding: 3,
                        resource: BindingResource::TextureView(&sprite_view),
                    },
                ],
            });
            let e_layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some("entity-layout"),
                bind_group_layouts: &[&e_bgl],
                push_constant_ranges: &[],
            });
            let e_shader = device.create_shader_module(ShaderModuleDescriptor {
                label: Some("entity-wgsl"),
                source: ShaderSource::Wgsl(include_str!("shaders/entity.wgsl").into()),
            });
            let e_pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
                label: Some("entity-pipeline"),
                layout: Some(&e_layout),
                vertex: VertexState {
                    module: &e_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[entity_instance_layout()],
                    compilation_options: Default::default(),
                },
                fragment: Some(FragmentState {
                    module: &e_shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(ColorTargetState {
                        format,
                        blend: Some(BlendState::ALPHA_BLENDING),
                        write_mask: ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview: None,
                cache: None,
            });
            let instance_buf = device.create_buffer(&BufferDescriptor {
                label: Some("entity-instances"),
                size: (max_entities as usize * std::mem::size_of::<EntityInstance>()) as u64,
                usage: BufferUsages::VERTEX | BufferUsages::COPY_DST,
                mapped_at_creation: false,
            });

            EntityPass {
                pipeline: e_pipeline,
                bind_group: e_bg,
                instance_buf,
                max_instances: max_entities,
            }
        });

        let has_entities = entity_pass.is_some();
        let bg_shader_src = if has_entities {
            include_str!("shaders/bg_clean.wgsl")
        } else {
            include_str!("shaders/scene_artwork.wgsl")
        };

        let scene_view = scene_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let mask_view = mask_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let bgl = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("bg-bgl"),
            entries: &[
                BindGroupLayoutEntry {
                    binding: 0,
                    visibility: ShaderStages::VERTEX_FRAGMENT,
                    ty: BindingType::Buffer {
                        ty: BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: 1,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: true },
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: 2,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Sampler(SamplerBindingType::Filtering),
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: 3,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: true },
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                BindGroupLayoutEntry {
                    binding: 4,
                    visibility: ShaderStages::FRAGMENT,
                    ty: BindingType::Texture {
                        sample_type: TextureSampleType::Float { filterable: true },
                        view_dimension: TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
            ],
        });
        let bg = device.create_bind_group(&BindGroupDescriptor {
            label: Some("bg-bg"),
            layout: &bgl,
            entries: &[
                BindGroupEntry {
                    binding: 0,
                    resource: uniform_buf.as_entire_binding(),
                },
                BindGroupEntry {
                    binding: 1,
                    resource: BindingResource::TextureView(&noise_view),
                },
                BindGroupEntry {
                    binding: 2,
                    resource: BindingResource::Sampler(&shared_samp),
                },
                BindGroupEntry {
                    binding: 3,
                    resource: BindingResource::TextureView(&scene_view),
                },
                BindGroupEntry {
                    binding: 4,
                    resource: BindingResource::TextureView(&mask_view),
                },
            ],
        });

        // Build optional 2-layer cinema VFX atmospheric cards pass (clouds + silky alpine mist!)
        let atmo_pass = scene.atmo_layers_rgba.as_ref().map(|layers| {
            let aw = scene.atmo_width;
            let ah = scene.atmo_height;
            let atmo_tex = device.create_texture(&TextureDescriptor {
                label: Some("vfx-atmo-array"),
                size: Extent3d {
                    width: aw,
                    height: ah,
                    depth_or_array_layers: 2,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: TextureDimension::D2,
                format: TextureFormat::Rgba8UnormSrgb,
                usage: TextureUsages::TEXTURE_BINDING | TextureUsages::COPY_DST,
                view_formats: &[],
            });
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &atmo_tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                layers,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(aw * 4),
                    rows_per_image: Some(ah),
                },
                Extent3d {
                    width: aw,
                    height: ah,
                    depth_or_array_layers: 2,
                },
            );
            let atmo_view = atmo_tex.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(TextureViewDimension::D2Array),
                ..Default::default()
            });
            let a_bgl = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
                label: Some("atmo-bgl"),
                entries: &[
                    BindGroupLayoutEntry {
                        binding: 0,
                        visibility: ShaderStages::VERTEX_FRAGMENT,
                        ty: BindingType::Buffer {
                            ty: BufferBindingType::Uniform,
                            has_dynamic_offset: false,
                            min_binding_size: None,
                        },
                        count: None,
                    },
                    BindGroupLayoutEntry {
                        binding: 1,
                        visibility: ShaderStages::FRAGMENT,
                        ty: BindingType::Texture {
                            sample_type: TextureSampleType::Float { filterable: true },
                            view_dimension: TextureViewDimension::D2Array,
                            multisampled: false,
                        },
                        count: None,
                    },
                    BindGroupLayoutEntry {
                        binding: 2,
                        visibility: ShaderStages::FRAGMENT,
                        ty: BindingType::Sampler(SamplerBindingType::Filtering),
                        count: None,
                    },
                ],
            });
            let a_bg = device.create_bind_group(&BindGroupDescriptor {
                label: Some("atmo-bg"),
                layout: &a_bgl,
                entries: &[
                    BindGroupEntry {
                        binding: 0,
                        resource: uniform_buf.as_entire_binding(),
                    },
                    BindGroupEntry {
                        binding: 1,
                        resource: BindingResource::TextureView(&atmo_view),
                    },
                    BindGroupEntry {
                        binding: 2,
                        resource: BindingResource::Sampler(&clamp_samp),
                    },
                ],
            });
            let a_layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
                label: Some("atmo-layout"),
                bind_group_layouts: &[&a_bgl],
                push_constant_ranges: &[],
            });
            let a_shader = device.create_shader_module(ShaderModuleDescriptor {
                label: Some("atmo-cards-wgsl"),
                source: ShaderSource::Wgsl(include_str!("shaders/atmo_cards.wgsl").into()),
            });
            let a_pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
                label: Some("atmo-pipeline"),
                layout: Some(&a_layout),
                vertex: VertexState {
                    module: &a_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(FragmentState {
                    module: &a_shader,
                    entry_point: Some("fs_main"),
                    targets: &[Some(ColorTargetState {
                        format,
                        blend: Some(BlendState::ALPHA_BLENDING),
                        write_mask: ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview: None,
                cache: None,
            });
            AtmoPass {
                pipeline: a_pipeline,
                bind_group: a_bg,
            }
        });

        // `scene` (all CPU RGBA buffers) dropped immediately here!
        return SceneResources {
            bgl,
            bg,
            bg_shader_src,
            atmo_pass,
            entity_pass,
        };
    }

    let bgl = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
        label: Some("scene-bgl"),
        entries: &[
            BindGroupLayoutEntry {
                binding: 0,
                visibility: ShaderStages::VERTEX_FRAGMENT,
                ty: BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 1,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Texture {
                    sample_type: TextureSampleType::Float { filterable: true },
                    view_dimension: TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            },
            BindGroupLayoutEntry {
                binding: 2,
                visibility: ShaderStages::FRAGMENT,
                ty: BindingType::Sampler(SamplerBindingType::Filtering),
                count: None,
            },
        ],
    });
    let bg = device.create_bind_group(&BindGroupDescriptor {
        label: Some("scene-bg"),
        layout: &bgl,
        entries: &[
            BindGroupEntry {
                binding: 0,
                resource: uniform_buf.as_entire_binding(),
            },
            BindGroupEntry {
                binding: 1,
                resource: BindingResource::TextureView(&noise_view),
            },
            BindGroupEntry {
                binding: 2,
                resource: BindingResource::Sampler(&shared_samp),
            },
        ],
    });
    SceneResources {
        bgl,
        bg,
        bg_shader_src: include_str!("shaders/scene.wgsl"),
        atmo_pass: None,
        entity_pass: None,
    }
}

fn pick_headless_adapter(pref: AdapterPreference) -> Result<(wgpu::Adapter, Device, Queue, RenderTier), String> {
    #[cfg(windows)]
    let backends = Backends::DX12 | Backends::VULKAN;
    #[cfg(not(windows))]
    let backends = Backends::VULKAN;

    let instance = Instance::new(&InstanceDescriptor {
        backends,
        ..Default::default()
    });
    let mut candidates = instance.enumerate_adapters(backends);
    candidates.sort_by_key(|a| {
        let info = a.get_info();
        (
            device_type_rank(info.device_type, pref).unwrap_or(250),
            backend_rank(info.backend),
        )
    });
    let adapter = candidates
        .into_iter()
        .find(|a| device_type_rank(a.get_info().device_type, pref).is_some())
        .ok_or_else(|| "无可用离屏渲染适配器".to_string())?;
    let tier = tier_for_device_type(adapter.get_info().device_type);
    let limits = Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits());
    let (device, queue) = block_on(adapter.request_device(
        &DeviceDescriptor {
            label: Some("livedesk-headless"),
            required_features: Features::empty(),
            required_limits: limits,
            memory_hints: wgpu::MemoryHints::MemoryUsage,
        },
        None,
    ))
    .map_err(|e| format!("离屏设备初始化失败: {e}"))?;
    Ok((adapter, device, queue, tier))
}

impl Renderer {
    pub fn new(window: Arc<Window>, pref: AdapterPreference) -> Result<Self, String> {
        let size = window.inner_size();
        Self::init_with_surface(
            size.width.max(1),
            size.height.max(1),
            pref,
            move |instance| instance.create_surface(window.clone()),
        )
    }

    /// Initialize directly from raw Wayland/platform handles (used by `wlr-layer-shell`).
    ///
    /// # Safety
    /// The display and window handles must remain valid for the lifetime of the returned `Renderer`.
    #[cfg(target_os = "linux")]
    pub unsafe fn new_raw(
        raw_display_handle: wgpu::rwh::RawDisplayHandle,
        raw_window_handle: wgpu::rwh::RawWindowHandle,
        width: u32,
        height: u32,
        pref: AdapterPreference,
    ) -> Result<Self, String> {
        Self::init_with_surface(width.max(1), height.max(1), pref, move |instance| {
            let target = wgpu::SurfaceTargetUnsafe::RawHandle {
                raw_display_handle,
                raw_window_handle,
            };
            instance.create_surface_unsafe(target)
        })
    }

    fn init_with_surface<F>(
        width: u32,
        height: u32,
        pref: AdapterPreference,
        create_surface: F,
    ) -> Result<Self, String>
    where
        F: Fn(&Instance) -> Result<Surface<'static>, wgpu::CreateSurfaceError>,
    {
        #[cfg(windows)]
        let backend_passes = [Backends::DX12, Backends::VULKAN, Backends::GL];
        #[cfg(not(windows))]
        let backend_passes = [Backends::VULKAN, Backends::GL];

        let mut chosen: Option<(Instance, Surface<'static>, wgpu::Adapter, Device, Queue)> = None;
        let mut last_instance_surface: Option<(Instance, Surface<'static>)> = None;

        for backends in backend_passes {
            let instance = Instance::new(&InstanceDescriptor {
                backends,
                ..Default::default()
            });
            let Ok(surface) = create_surface(&instance) else {
                continue;
            };
            let mut candidates = instance.enumerate_adapters(backends);
            candidates.sort_by_key(|a| {
                let info = a.get_info();
                (
                    device_type_rank(info.device_type, pref).unwrap_or(250),
                    backend_rank(info.backend),
                )
            });

            let mut picked: Option<(wgpu::Adapter, Device, Queue)> = None;
            for adapter in candidates {
                let info = adapter.get_info();
                if device_type_rank(info.device_type, pref).is_none() {
                    continue;
                }
                if !adapter.is_surface_supported(&surface) {
                    log::warn!("适配器 {} ({:?}) 不支持当前窗口表面，跳过", info.name, info.backend);
                    continue;
                }
                let limits = Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits());
                match block_on(adapter.request_device(
                    &DeviceDescriptor {
                        label: Some("livedesk-device"),
                        required_features: Features::empty(),
                        required_limits: limits,
                        memory_hints: wgpu::MemoryHints::MemoryUsage,
                    },
                    None,
                )) {
                    Ok((device, queue)) => {
                        picked = Some((adapter, device, queue));
                        break;
                    }
                    Err(err) => {
                        log::warn!("适配器 {} 初始化失败 ({err})，自动降级尝试下一级...", info.name);
                    }
                }
            }

            if let Some((adapter, device, queue)) = picked {
                chosen = Some((instance, surface, adapter, device, queue));
                break;
            }
            last_instance_surface = Some((instance, surface));
        }

        if chosen.is_none() {
            log::warn!("未找到可用硬件适配器，尝试强制启用软件渲染 fallback adapter...");
            let (instance, surface) = match last_instance_surface {
                Some(pair) => pair,
                None => {
                    let inst = Instance::new(&InstanceDescriptor {
                        backends: Backends::PRIMARY | Backends::GL,
                        ..Default::default()
                    });
                    let surf = create_surface(&inst).map_err(|e| format!("创建渲染表面失败: {e}"))?;
                    (inst, surf)
                }
            };
            let fb = block_on(instance.request_adapter(&RequestAdapterOptions {
                power_preference: PowerPreference::LowPower,
                compatible_surface: Some(&surface),
                force_fallback_adapter: true,
            }))
            .ok_or_else(|| "无法找到任何可用 GPU 或软件渲染适配器".to_string())?;
            let limits = Limits::downlevel_webgl2_defaults().using_resolution(fb.limits());
            let (device, queue) = block_on(fb.request_device(
                &DeviceDescriptor {
                    label: Some("livedesk-software-device"),
                    required_features: Features::empty(),
                    required_limits: limits,
                    memory_hints: wgpu::MemoryHints::MemoryUsage,
                },
                None,
            ))
            .map_err(|e| format!("软件渲染器初始化失败: {e}"))?;
            chosen = Some((instance, surface, fb, device, queue));
        }

        let (_instance, surface, adapter, device, queue) = chosen.unwrap();
        let adapter_info = adapter.get_info();
        let tier = tier_for_device_type(adapter_info.device_type);
        log::info!(
            "已选择渲染器: {} | 后端={:?} | 类型={:?} | 档位={}",
            adapter_info.name,
            adapter_info.backend,
            adapter_info.device_type,
            tier.label()
        );

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| f.is_srgb())
            .unwrap_or(caps.formats[0]);
        let config = SurfaceConfiguration {
            usage: TextureUsages::RENDER_ATTACHMENT,
            format,
            width: width.max(1),
            height: height.max(1),
            present_mode: wgpu::PresentMode::Fifo,
            alpha_mode: caps.alpha_modes[0],
            view_formats: vec![],
            desired_maximum_frame_latency: 1,
        };
        surface.configure(&device, &config);

        let uniform_buf = device.create_buffer(&BufferDescriptor {
            label: Some("scene-uniform"),
            size: std::mem::size_of::<SceneUniform>() as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let loaded_scene = assets::load_scene_for_tier(tier);
        let res = build_scene_resources(&device, &queue, HDR_FORMAT, &uniform_buf, loaded_scene, 64);

        let pipeline_layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("livedesk-layout"),
            bind_group_layouts: &[&res.bgl],
            push_constant_ranges: &[],
        });
        let scene_shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("bg-wgsl"),
            source: ShaderSource::Wgsl(res.bg_shader_src.into()),
        });
        let particle_shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("particles-wgsl"),
            source: ShaderSource::Wgsl(include_str!("shaders/particles.wgsl").into()),
        });

        let scene_pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("bg-pipeline"),
            layout: Some(&pipeline_layout),
            vertex: VertexState {
                module: &scene_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(FragmentState {
                module: &scene_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(ColorTargetState {
                    format: HDR_FORMAT,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });
        let particle_pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("particle-pipeline"),
            layout: Some(&pipeline_layout),
            vertex: VertexState {
                module: &particle_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(FragmentState {
                module: &particle_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(ColorTargetState {
                    format: HDR_FORMAT,
                    blend: Some(BlendState::ALPHA_BLENDING),
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });

        let distant_pass = build_distant_pass(&device, &pipeline_layout, HDR_FORMAT);
        let composite_pass =
            build_composite_pass(&device, &uniform_buf, format, config.width, config.height);

        Ok(Self {
            surface,
            config,
            device,
            queue,
            scene_pipeline,
            atmo_pass: res.atmo_pass,
            distant_pass,
            entity_pass: res.entity_pass,
            particle_pipeline,
            composite_pass,
            uniform_buf,
            bind_group: res.bg,
            tier,
            adapter_info,
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width > 0 && height > 0 {
            self.config.width = width;
            self.config.height = height;
            self.surface.configure(&self.device, &self.config);
            let (hdr_view, bg) = create_hdr_target_and_bg(
                &self.device,
                &self.composite_pass.bgl,
                &self.uniform_buf,
                &self.composite_pass.sampler,
                width,
                height,
            );
            self.composite_pass.hdr_view = hdr_view;
            self.composite_pass.bind_group = bg;
        }
    }

    pub fn aspect(&self) -> f32 {
        self.config.width.max(1) as f32 / self.config.height.max(1) as f32
    }

    pub fn render(
        &mut self,
        uniform: &SceneUniform,
        distant_actors: &[DistantActorInstance],
        instances: &[EntityInstance],
    ) -> Result<(), SurfaceError> {
        self.queue
            .write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(uniform));

        let draw_distant = {
            let count = distant_actors.len().min(self.distant_pass.max_instances as usize);
            if count > 0 {
                self.queue.write_buffer(
                    &self.distant_pass.instance_buf,
                    0,
                    bytemuck::cast_slice(&distant_actors[..count]),
                );
            }
            count as u32
        };

        let draw_entities = if let Some(ep) = self.entity_pass.as_ref() {
            let count = instances.len().min(ep.max_instances as usize);
            if count > 0 {
                self.queue
                    .write_buffer(&ep.instance_buf, 0, bytemuck::cast_slice(&instances[..count]));
            }
            count as u32
        } else {
            0
        };

        let output = self.surface.get_current_texture()?;
        let view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&CommandEncoderDescriptor {
                label: Some("livedesk-encoder"),
            });

        // Pass 1: Composite ALL layers in pure LINEAR HDR space (zero double-ACES!)
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("linear-hdr-pass"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &self.composite_pass.hdr_view,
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

            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_pipeline(&self.scene_pipeline);
            pass.draw(0..3, 0..1);

            if let Some(ap) = self.atmo_pass.as_ref() {
                pass.set_pipeline(&ap.pipeline);
                pass.set_bind_group(0, &ap.bind_group, &[]);
                pass.draw(0..6, 0..6);
            }

            if draw_distant > 0 {
                pass.set_bind_group(0, &self.bind_group, &[]);
                pass.set_pipeline(&self.distant_pass.pipeline);
                pass.set_vertex_buffer(0, self.distant_pass.instance_buf.slice(..));
                pass.draw(0..6, 0..draw_distant);
            }

            if let Some(ep) = self.entity_pass.as_ref() {
                if draw_entities > 0 {
                    pass.set_pipeline(&ep.pipeline);
                    pass.set_bind_group(0, &ep.bind_group, &[]);
                    pass.set_vertex_buffer(0, ep.instance_buf.slice(..));
                    pass.draw(0..6, 0..draw_entities);
                }
            }

            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_pipeline(&self.particle_pipeline);
            pass.draw(0..6, 0..self.tier.particle_count());
        }

        // Pass 2: Unified optical halation + single vignette + single ACES Filmic -> sRGB output!
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("composite-pass"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &view,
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
            pass.set_pipeline(&self.composite_pass.pipeline);
            pass.set_bind_group(0, &self.composite_pass.bind_group, &[]);
            pass.draw(0..3, 0..1);
        }

        self.queue.submit(std::iter::once(encoder.finish()));
        output.present();
        Ok(())
    }

    pub fn render_snapshot_ppm(
        path: &str,
        width: u32,
        height: u32,
        pref: AdapterPreference,
        hour: f32,
        distant_ember_enabled: bool,
    ) -> Result<(AdapterInfo, RenderTier, [f32; 3]), String> {
        let (adapter, device, queue, tier) = pick_headless_adapter(pref)?;
        let info = adapter.get_info();
        let format = TextureFormat::Rgba8UnormSrgb;
        let target = device.create_texture(&TextureDescriptor {
            label: Some("snapshot-target"),
            size: Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let target_view = target.create_view(&wgpu::TextureViewDescriptor::default());

        let uniform_buf = device.create_buffer(&BufferDescriptor {
            label: Some("snapshot-uniform"),
            size: std::mem::size_of::<SceneUniform>() as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let res = build_scene_resources(
            &device,
            &queue,
            HDR_FORMAT,
            &uniform_buf,
            assets::load_scene_for_tier(tier),
            64,
        );
        let composite_pass = build_composite_pass(&device, &uniform_buf, format, width, height);
        let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("snap-layout"),
            bind_group_layouts: &[&res.bgl],
            push_constant_ranges: &[],
        });
        let scene_shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("bg-wgsl"),
            source: ShaderSource::Wgsl(res.bg_shader_src.into()),
        });
        let particle_shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("particles-wgsl"),
            source: ShaderSource::Wgsl(include_str!("shaders/particles.wgsl").into()),
        });
        let scene_pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("snap-bg"),
            layout: Some(&layout),
            vertex: VertexState {
                module: &scene_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(FragmentState {
                module: &scene_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(ColorTargetState {
                    format: HDR_FORMAT,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });
        let particle_pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("snap-particles"),
            layout: Some(&layout),
            vertex: VertexState {
                module: &particle_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(FragmentState {
                module: &particle_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(ColorTargetState {
                    format: HDR_FORMAT,
                    blend: Some(BlendState::ALPHA_BLENDING),
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });

        let entities = EntityScene::new();
        let aspect = width as f32 / height as f32;
        let instances = entities.build_instances(aspect, [0.0, 0.0]);
        let light = crate::scene::time_of_day::evaluate(hour);
        let uniform = SceneUniform::from_state(
            2.4,
            0.55,
            aspect,
            [0.0, 0.0],
            tier.quality_level(),
            distant_ember_enabled,
            &light,
            [0.5, 0.5, 0.0, 0.0],
            [0.0; 4],
            [0.0; 4],
            [[0.0; 4]; 8],
        );
        queue.write_buffer(&uniform_buf, 0, bytemuck::bytes_of(&uniform));
        if let Some(ep) = res.entity_pass.as_ref() {
            queue.write_buffer(&ep.instance_buf, 0, bytemuck::cast_slice(&instances));
        }

        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let unpadded_bpr = width * 4;
        let padded_bpr = ((unpadded_bpr + align - 1) / align) * align;
        let readback = device.create_buffer(&BufferDescriptor {
            label: Some("snap-readback"),
            size: (padded_bpr * height) as u64,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
            label: Some("snap-enc"),
        });
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("snap-hdr-pass"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &composite_pass.hdr_view,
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
            pass.set_bind_group(0, &res.bg, &[]);
            pass.set_pipeline(&scene_pipeline);
            pass.draw(0..3, 0..1);
            if let Some(ap) = res.atmo_pass.as_ref() {
                pass.set_pipeline(&ap.pipeline);
                pass.set_bind_group(0, &ap.bind_group, &[]);
                pass.draw(0..6, 0..6);
            }
            if let Some(ep) = res.entity_pass.as_ref() {
                pass.set_pipeline(&ep.pipeline);
                pass.set_bind_group(0, &ep.bind_group, &[]);
                pass.set_vertex_buffer(0, ep.instance_buf.slice(..));
                pass.draw(0..6, 0..instances.len() as u32);
            }
            pass.set_bind_group(0, &res.bg, &[]);
            pass.set_pipeline(&particle_pipeline);
            pass.draw(0..6, 0..tier.particle_count());
        }
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("snap-composite-pass"),
                color_attachments: &[Some(RenderPassColorAttachment {
                    view: &target_view,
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
            pass.set_pipeline(&composite_pass.pipeline);
            pass.set_bind_group(0, &composite_pass.bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bpr),
                    rows_per_image: Some(height),
                },
            },
            Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
        queue.submit(std::iter::once(encoder.finish()));

        let slice = readback.slice(..);
        let (tx, rx) = std::sync::mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |r| {
            let _ = tx.send(r);
        });
        device.poll(wgpu::Maintain::Wait);
        rx.recv()
            .map_err(|_| "回读通道关闭".to_string())?
            .map_err(|e| format!("映射回读缓冲失败: {e}"))?;

        let data = slice.get_mapped_range();
        let mut rgb = Vec::with_capacity((width * height * 3) as usize);
        let mut sum = [0f64; 3];
        for y in 0..height {
            let row = &data[(y * padded_bpr) as usize..(y * padded_bpr + unpadded_bpr) as usize];
            for x in 0..width {
                let i = (x * 4) as usize;
                rgb.push(row[i]);
                rgb.push(row[i + 1]);
                rgb.push(row[i + 2]);
                sum[0] += row[i] as f64;
                sum[1] += row[i + 1] as f64;
                sum[2] += row[i + 2] as f64;
            }
        }
        drop(data);
        readback.unmap();

        use std::io::Write;
        let mut file =
            std::fs::File::create(path).map_err(|e| format!("创建快照文件失败 ({path}): {e}"))?;
        write!(file, "P6\n{width} {height}\n255\n").map_err(|e| e.to_string())?;
        file.write_all(&rgb).map_err(|e| e.to_string())?;

        let count = (width * height) as f64;
        Ok((
            info,
            tier,
            [
                (sum[0] / count) as f32,
                (sum[1] / count) as f32,
                (sum[2] / count) as f32,
            ],
        ))
    }

    /// Headless multi-frame interaction demo proving TRUE independent-entity spring physics:
    ///   0.0..1.8s  Pure spatial wind gusts (each rose/peony/fern/vine bends independently!)
    ///   1.8..4.0s  Cursor parts the LEFT roses & peonies (revealing real unobstructed meadow!)
    ///   4.0..5.8s  Cursor sweeps right hydrangeas & hanging vines + click blast ripple!
    ///   5.8..7.2s  Cursor hovers & clicks distant chateau (warm candlelight windows awaken!)
    ///   7.2..9.0s  Twilight sky click launches a shooting star & fireflies orbit cursor!
    pub fn render_interaction_demo_dir(
        dir: &str,
        width: u32,
        height: u32,
        pref: AdapterPreference,
        fps: u32,
        duration_secs: f32,
        distant_ember_enabled: bool,
    ) -> Result<(AdapterInfo, RenderTier, u32), String> {
        use std::io::Write;
        std::fs::create_dir_all(dir).map_err(|e| format!("创建演示目录失败: {e}"))?;
        let (adapter, device, queue, tier) = pick_headless_adapter(pref)?;
        let info = adapter.get_info();
        let format = TextureFormat::Rgba8UnormSrgb;
        let target = device.create_texture(&TextureDescriptor {
            label: Some("demo-target"),
            size: Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: TextureDimension::D2,
            format,
            usage: TextureUsages::RENDER_ATTACHMENT | TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let target_view = target.create_view(&wgpu::TextureViewDescriptor::default());
        let uniform_buf = device.create_buffer(&BufferDescriptor {
            label: Some("demo-uniform"),
            size: std::mem::size_of::<SceneUniform>() as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let res = build_scene_resources(
            &device,
            &queue,
            HDR_FORMAT,
            &uniform_buf,
            assets::load_scene_for_tier(tier),
            64,
        );
        let composite_pass = build_composite_pass(&device, &uniform_buf, format, width, height);
        let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("demo-layout"),
            bind_group_layouts: &[&res.bgl],
            push_constant_ranges: &[],
        });
        let scene_shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("bg-wgsl"),
            source: ShaderSource::Wgsl(res.bg_shader_src.into()),
        });
        let particle_shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("particles-wgsl"),
            source: ShaderSource::Wgsl(include_str!("shaders/particles.wgsl").into()),
        });
        let scene_pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("demo-bg"),
            layout: Some(&layout),
            vertex: VertexState {
                module: &scene_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(FragmentState {
                module: &scene_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(ColorTargetState {
                    format: HDR_FORMAT,
                    blend: None,
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });
        let particle_pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("demo-particles"),
            layout: Some(&layout),
            vertex: VertexState {
                module: &particle_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(FragmentState {
                module: &particle_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(ColorTargetState {
                    format: HDR_FORMAT,
                    blend: Some(BlendState::ALPHA_BLENDING),
                    write_mask: ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview: None,
            cache: None,
        });

        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let unpadded_bpr = width * 4;
        let padded_bpr = ((unpadded_bpr + align - 1) / align) * align;
        let readback = device.create_buffer(&BufferDescriptor {
            label: Some("demo-readback"),
            size: (padded_bpr * height) as u64,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let distant_pass = build_distant_pass(&device, &layout, HDR_FORMAT);
        let aspect = width as f32 / height as f32;
        let total_frames = (fps as f32 * duration_secs).round().max(1.0) as u32;
        let dt = 1.0 / fps.max(1) as f32;
        let mut wind = crate::scene::wind::WindState::new();
        let mut entities = EntityScene::new();
        let mut distant = DistantWorld::new();
        let mut rgb = vec![0u8; (width * height * 3) as usize];
        let mut csv = std::fs::File::create(format!("{dir}/cursor.csv"))
            .map_err(|e| format!("创建 cursor.csv 失败: {e}"))?;
        let mut clicked = [false; 5];

        for f in 0..total_frames {
            let t = f as f32 * dt;
            let mut show_cursor = 0u8;
            let mut click_flag = 0u8;
            let mut cx = 0.5f32;
            let mut cy = 0.5f32;

            // 9.5s showcase proving BOTH foreground AND distant interactivity:
            //  0.0..2.0s  Click distant left pine forest -> flock of woodland birds flies behind ivy vines!
            //  2.0..3.8s  Click daytime clouds -> golden sunbeam shaft pours onto valley + meadow butterflies!
            //  3.8..5.6s  Sweep & part foreground left roses + open sunlit meadow
            //  5.6..7.4s  Twilight settles: click distant chateau -> 5 warm windows + rising golden lanterns!
            //  7.4..9.5s  Night: click crescent moon / night sky -> lunar halo ripple + shooting star!
            let hour = if t < 4.8 {
                16.2 + (t / 4.8) * 2.1
            } else {
                18.3 + ((t - 4.8) / 4.7).clamp(0.0, 1.0) * 3.2
            };
            let light = crate::scene::time_of_day::evaluate(hour);

            if t >= 0.4 && t < 2.0 {
                show_cursor = 1;
                let u = (t - 0.4) / 1.6;
                cx = 0.24 + u * 0.14;
                cy = 0.50 - u * 0.04;
                if !clicked[0] && t >= 0.7 {
                    clicked[0] = true;
                    click_flag = 1;
                    wind.trigger_ripple(cx, cy);
                    distant.on_click(cx, cy, light.night_factor, light.disc_pos);
                }
                wind.set_cursor(cx, cy);
                distant.on_hover(cx, cy, light.night_factor);
            } else if t >= 2.0 && t < 3.8 {
                show_cursor = 1;
                let u = (t - 2.0) / 1.8;
                cx = 0.38 + u * 0.12;
                cy = if t < 2.9 { 0.18 } else { 0.74 };
                if !clicked[1] && t >= 2.2 {
                    clicked[1] = true;
                    click_flag = 1;
                    wind.trigger_ripple(0.42, 0.18);
                    distant.on_click(0.42, 0.18, light.night_factor, light.disc_pos);
                }
                if !clicked[2] && t >= 3.0 {
                    clicked[2] = true;
                    click_flag = 1;
                    wind.trigger_ripple(0.48, 0.74);
                    distant.on_click(0.48, 0.74, light.night_factor, light.disc_pos);
                }
                wind.set_cursor(cx, cy);
            } else if t >= 3.8 && t < 5.6 {
                show_cursor = 1;
                let u = (t - 3.8) / 1.8;
                cx = 0.06 + u * 0.26;
                cy = 0.80 - (u * std::f32::consts::PI).sin() * 0.15;
                wind.set_cursor(cx, cy);
                entities.apply_cursor_brush(cx, cy, aspect);
            } else if t >= 5.6 && t < 7.4 {
                show_cursor = 1;
                let u = (t - 5.6) / 1.8;
                cx = 0.635;
                cy = 0.475;
                if !clicked[3] && t >= 6.0 {
                    clicked[3] = true;
                    click_flag = 1;
                    wind.trigger_ripple(cx, cy);
                    entities.apply_click(cx, cy, aspect);
                    distant.on_click(cx, cy, light.night_factor, light.disc_pos);
                }
                let _ = u;
                wind.set_cursor(cx, cy);
            } else if t >= 7.4 {
                show_cursor = 1;
                let u = (t - 7.4) / 2.1;
                cx = 0.56 - u * 0.22;
                cy = 0.22 - u * 0.05;
                if !clicked[4] && t >= 7.7 {
                    clicked[4] = true;
                    click_flag = 1;
                    wind.trigger_ripple(light.disc_pos[0], light.disc_pos[1]);
                    distant.on_click(light.disc_pos[0], light.disc_pos[1], light.night_factor, light.disc_pos);
                    entities.apply_click(0.32, 0.15, aspect);
                }
                wind.set_cursor(cx, cy);
            }

            let wind_val = wind.update(dt, 1.35);
            entities.update(dt, t, wind_val, [cx, cy]);
            distant.update(dt, wind_val, light.night_factor);
            let par = wind.parallax_offset(0.18);
            let instances = entities.build_instances(aspect, par);
            let dist_insts = distant.build_instances(par);

            let uniform = SceneUniform::from_state(
                t,
                wind_val,
                aspect,
                par,
                tier.quality_level(),
                distant_ember_enabled,
                &light,
                [cx, cy, entities.castle_glow, if show_cursor > 0 { 1.0 } else { 0.0 }],
                [
                    entities.shooting_star_origin[0],
                    entities.shooting_star_origin[1],
                    entities.shooting_star_t,
                    if entities.shooting_star_t > 0.0 { 1.0 } else { 0.0 },
                ],
                distant.sky_event,
                wind.packed_impulses(),
            );
            queue.write_buffer(&uniform_buf, 0, bytemuck::bytes_of(&uniform));
            if !dist_insts.is_empty() {
                queue.write_buffer(&distant_pass.instance_buf, 0, bytemuck::cast_slice(&dist_insts));
            }
            if let Some(ep) = res.entity_pass.as_ref() {
                queue.write_buffer(&ep.instance_buf, 0, bytemuck::cast_slice(&instances));
            }

            let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
                label: Some("demo-enc"),
            });
            {
                let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                    label: Some("demo-hdr-pass"),
                    color_attachments: &[Some(RenderPassColorAttachment {
                        view: &composite_pass.hdr_view,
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
                pass.set_bind_group(0, &res.bg, &[]);
                pass.set_pipeline(&scene_pipeline);
                pass.draw(0..3, 0..1);
                if let Some(ap) = res.atmo_pass.as_ref() {
                    pass.set_pipeline(&ap.pipeline);
                    pass.set_bind_group(0, &ap.bind_group, &[]);
                    pass.draw(0..6, 0..6);
                }
                if !dist_insts.is_empty() {
                    pass.set_bind_group(0, &res.bg, &[]);
                    pass.set_pipeline(&distant_pass.pipeline);
                    pass.set_vertex_buffer(0, distant_pass.instance_buf.slice(..));
                    pass.draw(0..6, 0..dist_insts.len() as u32);
                }
                if let Some(ep) = res.entity_pass.as_ref() {
                    pass.set_pipeline(&ep.pipeline);
                    pass.set_bind_group(0, &ep.bind_group, &[]);
                    pass.set_vertex_buffer(0, ep.instance_buf.slice(..));
                    pass.draw(0..6, 0..instances.len() as u32);
                }
                pass.set_bind_group(0, &res.bg, &[]);
                pass.set_pipeline(&particle_pipeline);
                pass.draw(0..6, 0..tier.particle_count());
            }
            {
                let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                    label: Some("demo-composite-pass"),
                    color_attachments: &[Some(RenderPassColorAttachment {
                        view: &target_view,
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
                pass.set_pipeline(&composite_pass.pipeline);
                pass.set_bind_group(0, &composite_pass.bind_group, &[]);
                pass.draw(0..3, 0..1);
            }
            encoder.copy_texture_to_buffer(
                wgpu::TexelCopyTextureInfo {
                    texture: &target,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                wgpu::TexelCopyBufferInfo {
                    buffer: &readback,
                    layout: wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(padded_bpr),
                        rows_per_image: Some(height),
                    },
                },
                Extent3d {
                    width,
                    height,
                    depth_or_array_layers: 1,
                },
            );
            queue.submit(std::iter::once(encoder.finish()));

            let slice = readback.slice(..);
            let (tx, rx) = std::sync::mpsc::channel();
            slice.map_async(wgpu::MapMode::Read, move |r| {
                let _ = tx.send(r);
            });
            device.poll(wgpu::Maintain::Wait);
            rx.recv()
                .map_err(|_| "回读通道关闭".to_string())?
                .map_err(|e| format!("映射回读缓冲失败: {e}"))?;

            let data = slice.get_mapped_range();
            let mut dst = 0usize;
            for y in 0..height {
                let row = &data[(y * padded_bpr) as usize..(y * padded_bpr + unpadded_bpr) as usize];
                for x in 0..width {
                    let i = (x * 4) as usize;
                    rgb[dst] = row[i];
                    rgb[dst + 1] = row[i + 1];
                    rgb[dst + 2] = row[i + 2];
                    dst += 3;
                }
            }
            drop(data);
            readback.unmap();

            let mut file = std::fs::File::create(format!("{dir}/f_{f:04}.ppm"))
                .map_err(|e| e.to_string())?;
            write!(file, "P6\n{width} {height}\n255\n").map_err(|e| e.to_string())?;
            file.write_all(&rgb).map_err(|e| e.to_string())?;
            writeln!(csv, "{f},{t:.3},{show_cursor},{cx:.4},{cy:.4},{click_flag},{hour:.3}")
                .map_err(|e| e.to_string())?;
        }

        Ok((info, tier, total_frames))
    }
}
