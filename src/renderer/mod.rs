//! Lightweight single-pass `wgpu` renderer with strict 3-tier hardware fallback:
//!   1. Discrete GPU (High)
//!   2. Integrated GPU (Medium)
//!   3. Virtual GPU (Medium/Low)
//!   4. CPU Software Renderer: Windows WARP (DX12) / Linux llvmpipe-lavapipe (Vulkan) (Low)
//!
//! Includes automatic runtime fallback blacklist if device creation fails or hits DeviceLost.

mod assets;

use crate::block_on::block_on;
use crate::config::AdapterPreference;
use crate::scene::time_of_day::LightingParams;
use bytemuck::{Pod, Zeroable};
use std::sync::Arc;
use wgpu::{
    AdapterInfo, Backend, Backends, BindGroup, BindGroupDescriptor, BindGroupEntry,
    BindGroupLayoutDescriptor, BindGroupLayoutEntry, BindingResource, BindingType, BlendState,
    Buffer, BufferBindingType, BufferDescriptor, BufferUsages, Color, ColorTargetState,
    ColorWrites, CommandEncoderDescriptor, Device, DeviceDescriptor, DeviceType, Extent3d,
    Features, FilterMode, FragmentState, Instance, InstanceDescriptor, Limits, LoadOp, Operations,
    PipelineLayoutDescriptor, PowerPreference, Queue, RenderPassColorAttachment,
    RenderPassDescriptor, RenderPipeline, RenderPipelineDescriptor, RequestAdapterOptions,
    SamplerBindingType, SamplerDescriptor, ShaderModuleDescriptor, ShaderSource, ShaderStages,
    StoreOp, Surface, SurfaceConfiguration, SurfaceError, TextureDescriptor, TextureDimension,
    TextureFormat, TextureSampleType, TextureUsages, TextureViewDimension, VertexState,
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
    pub impulses: [[f32; 4]; 8],
}

impl SceneUniform {
    pub fn from_state(
        time: f32,
        wind: f32,
        aspect: f32,
        parallax: [f32; 2],
        quality_level: f32,
        distant_ember_enabled: bool,
        light: &LightingParams,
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
            sky_top: [
                light.sky_top[0],
                light.sky_top[1],
                light.sky_top[2],
                light.sun_glow,
            ],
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
            impulses,
        }
    }
}

pub struct Renderer {
    surface: Surface<'static>,
    config: SurfaceConfiguration,
    device: Device,
    queue: Queue,
    scene_pipeline: RenderPipeline,
    particle_pipeline: RenderPipeline,
    uniform_buf: Buffer,
    bind_group: BindGroup,
    pub tier: RenderTier,
    pub adapter_info: AdapterInfo,
}

fn backend_rank(backend: Backend) -> u8 {
    #[cfg(windows)]
    {
        match backend {
            Backend::Dx12 => 0, // Best Windows backend + native WARP software adapter
            Backend::Vulkan => 1,
            Backend::Gl => 2,
            _ => 3,
        }
    }
    #[cfg(not(windows))]
    {
        match backend {
            Backend::Vulkan => 0, // Native lavapipe/llvmpipe fallback support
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

/// Generate a compact 256×256 tileable value-noise LUT once at startup.
/// CPU buffer is dropped immediately after upload to GPU (zero resident RAM overhead).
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

        let top = a + (b - a) * sx;
        let bot = c + (d - c) * sx;
        top + (bot - top) * sy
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

/// Upload noise LUT + optional painted scene & auto-computed control mask.
/// All CPU pixel buffers are immediately dropped after `queue.write_texture`.
fn build_scene_resources(
    device: &Device,
    queue: &Queue,
    uniform_buf: &Buffer,
    loaded_scene: Option<assets::LoadedScene>,
) -> (wgpu::BindGroupLayout, BindGroup, &'static str, bool) {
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
    let noise_samp = device.create_sampler(&SamplerDescriptor {
        label: Some("shared-linear-sampler"),
        address_mode_u: wgpu::AddressMode::Repeat,
        address_mode_v: wgpu::AddressMode::Repeat,
        address_mode_w: wgpu::AddressMode::Repeat,
        mag_filter: FilterMode::Linear,
        min_filter: FilterMode::Linear,
        mipmap_filter: FilterMode::Nearest,
        ..Default::default()
    });

    if let Some(scene) = loaded_scene {
        log::info!(
            "原画尺寸 {}x{} | 控制遮罩 {}x{} | 路径={}",
            scene.width,
            scene.height,
            scene.mask_width,
            scene.mask_height,
            scene.source_path.display()
        );
        let scene_tex = device.create_texture(&TextureDescriptor {
            label: Some("scene-artwork-srgb"),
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
            label: Some("scene-fx-mask"),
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
        // `scene` (CPU RGBA buffers) dropped immediately at end of this block!
        let scene_view = scene_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let mask_view = mask_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let bgl = device.create_bind_group_layout(&BindGroupLayoutDescriptor {
            label: Some("artwork-bgl"),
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
            label: Some("artwork-bg"),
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
                    resource: BindingResource::Sampler(&noise_samp),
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
        return (bgl, bg, include_str!("shaders/scene_artwork.wgsl"), true);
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
                resource: BindingResource::Sampler(&noise_samp),
            },
        ],
    });
    (bgl, bg, include_str!("shaders/scene.wgsl"), false)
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
        // Probe primary backend first to keep startup fast and avoid unnecessary GL/EGL init.
        // Only fall back to secondary GL backend if primary yields no usable adapter.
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
                let tr = device_type_rank(info.device_type, pref).unwrap_or(250);
                let br = backend_rank(info.backend);
                (tr, br)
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
                let dev_res = block_on(adapter.request_device(
                    &DeviceDescriptor {
                        label: Some("livedesk-device"),
                        required_features: Features::empty(),
                        required_limits: limits,
                        memory_hints: wgpu::MemoryHints::MemoryUsage,
                    },
                    None,
                ));

                match dev_res {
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

        // Last-resort explicit fallback adapter (e.g. Windows WARP / Linux llvmpipe).
        if chosen.is_none() {
            log::warn!("未找到可用硬件适配器，尝试强制启用软件渲染 fallback adapter...");
            let (instance, surface) = match last_instance_surface {
                Some(pair) => pair,
                None => {
                    let inst = Instance::new(&InstanceDescriptor {
                        backends: Backends::PRIMARY | Backends::GL,
                        ..Default::default()
                    });
                    let surf = create_surface(&inst)
                        .map_err(|e| format!("创建渲染表面失败: {e}"))?;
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
            present_mode: wgpu::PresentMode::Fifo, // Low-power vsync, never spins GPU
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
        let (scene_bgl, bind_group, scene_shader_src, using_artwork) =
            build_scene_resources(&device, &queue, &uniform_buf, loaded_scene);
        if using_artwork {
            log::info!("已加载精细概念原画资源并启用 2.5D 实时重光照管线");
        } else {
            log::info!("未发现外部原画资源，使用内置程序化占位场景");
        }

        let pipeline_layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("livedesk-layout"),
            bind_group_layouts: &[&scene_bgl],
            push_constant_ranges: &[],
        });

        let scene_shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("scene-wgsl"),
            source: ShaderSource::Wgsl(scene_shader_src.into()),
        });
        let particle_shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("particles-wgsl"),
            source: ShaderSource::Wgsl(include_str!("shaders/particles.wgsl").into()),
        });

        let scene_pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("scene-pipeline"),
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
                    format,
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

        Ok(Self {
            surface,
            config,
            device,
            queue,
            scene_pipeline,
            particle_pipeline,
            uniform_buf,
            bind_group,
            tier,
            adapter_info,
        })
    }

    pub fn resize(&mut self, width: u32, height: u32) {
        if width > 0 && height > 0 {
            self.config.width = width;
            self.config.height = height;
            self.surface.configure(&self.device, &self.config);
        }
    }

    pub fn aspect(&self) -> f32 {
        self.config.width.max(1) as f32 / self.config.height.max(1) as f32
    }

    pub fn render(&mut self, uniform: &SceneUniform) -> Result<(), SurfaceError> {
        self.queue
            .write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(uniform));

        let output = self.surface.get_current_texture()?;
        let view = output
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());

        let mut encoder = self
            .device
            .create_command_encoder(&CommandEncoderDescriptor {
                label: Some("livedesk-encoder"),
            });

        // Single main render pass: scene layers + flowing mist + stateless GPU-instanced particles.
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("main-pass"),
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

            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.set_pipeline(&self.scene_pipeline);
            pass.draw(0..3, 0..1);

            pass.set_pipeline(&self.particle_pipeline);
            pass.draw(0..6, 0..self.tier.particle_count());
        }

        self.queue.submit(std::iter::once(encoder.finish()));
        output.present();
        Ok(())
    }

    /// Headless offscreen render to binary PPM (`P6`) for automated Linux/CI visual checks.
    /// Zero extra image crate dependencies.
    pub fn render_snapshot_ppm(
        path: &str,
        width: u32,
        height: u32,
        pref: AdapterPreference,
        hour: f32,
        distant_ember_enabled: bool,
    ) -> Result<(AdapterInfo, RenderTier, [f32; 3]), String> {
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
        let info = adapter.get_info();
        let tier = tier_for_device_type(info.device_type);

        let limits = Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits());
        let (device, queue) = block_on(adapter.request_device(
            &DeviceDescriptor {
                label: Some("livedesk-snapshot"),
                required_features: Features::empty(),
                required_limits: limits,
                memory_hints: wgpu::MemoryHints::MemoryUsage,
            },
            None,
        ))
        .map_err(|e| format!("离屏设备初始化失败: {e}"))?;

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

        let light = crate::scene::time_of_day::evaluate(hour);
        let uniform = SceneUniform::from_state(
            2.4,
            0.55,
            width as f32 / height as f32,
            [0.0, 0.0],
            tier.quality_level(),
            distant_ember_enabled,
            &light,
            [[0.0; 4]; 8],
        );
        let uniform_buf = device.create_buffer(&BufferDescriptor {
            label: Some("snapshot-uniform"),
            size: std::mem::size_of::<SceneUniform>() as u64,
            usage: BufferUsages::UNIFORM | BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        queue.write_buffer(&uniform_buf, 0, bytemuck::bytes_of(&uniform));

        let loaded_scene = assets::load_scene_for_tier(tier);
        let (bgl, bg, scene_shader_src, _) =
            build_scene_resources(&device, &queue, &uniform_buf, loaded_scene);
        let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("snap-layout"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });
        let scene_shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("scene-wgsl"),
            source: ShaderSource::Wgsl(scene_shader_src.into()),
        });
        let particle_shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("particles-wgsl"),
            source: ShaderSource::Wgsl(include_str!("shaders/particles.wgsl").into()),
        });
        let scene_pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("snap-scene"),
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
                    format,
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
            label: Some("snap-encoder"),
        });
        {
            let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                label: Some("snap-pass"),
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
            pass.set_bind_group(0, &bg, &[]);
            pass.set_pipeline(&scene_pipeline);
            pass.draw(0..3, 0..1);
            pass.set_pipeline(&particle_pipeline);
            pass.draw(0..6, 0..tier.particle_count());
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
        slice.map_async(wgpu::MapMode::Read, move |res| {
            let _ = tx.send(res);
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
        let avg_rgb = [
            (sum[0] / count) as f32,
            (sum[1] / count) as f32,
            (sum[2] / count) as f32,
        ];
        Ok((info, tier, avg_rgb))
    }

    /// Headless multi-frame interaction demo sequence (reuses one GPU device/pipeline).
    /// Demonstrates: rolling wind swaying the flowers -> cursor brushing left roses ->
    /// cursor brushing right hydrangeas + click breeze ripple -> smooth dusk->night drift.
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
        let info = adapter.get_info();
        let tier = tier_for_device_type(info.device_type);

        let limits = Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits());
        let (device, queue) = block_on(adapter.request_device(
            &DeviceDescriptor {
                label: Some("livedesk-demo"),
                required_features: Features::empty(),
                required_limits: limits,
                memory_hints: wgpu::MemoryHints::MemoryUsage,
            },
            None,
        ))
        .map_err(|e| format!("离屏设备初始化失败: {e}"))?;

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
        let loaded_scene = assets::load_scene_for_tier(tier);
        let (bgl, bg, scene_shader_src, _) =
            build_scene_resources(&device, &queue, &uniform_buf, loaded_scene);
        let layout = device.create_pipeline_layout(&PipelineLayoutDescriptor {
            label: Some("demo-layout"),
            bind_group_layouts: &[&bgl],
            push_constant_ranges: &[],
        });
        let scene_shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("scene-wgsl"),
            source: ShaderSource::Wgsl(scene_shader_src.into()),
        });
        let particle_shader = device.create_shader_module(ShaderModuleDescriptor {
            label: Some("particles-wgsl"),
            source: ShaderSource::Wgsl(include_str!("shaders/particles.wgsl").into()),
        });
        let scene_pipeline = device.create_render_pipeline(&RenderPipelineDescriptor {
            label: Some("demo-scene"),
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
                    format,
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

        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let unpadded_bpr = width * 4;
        let padded_bpr = ((unpadded_bpr + align - 1) / align) * align;
        let readback = device.create_buffer(&BufferDescriptor {
            label: Some("demo-readback"),
            size: (padded_bpr * height) as u64,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let total_frames = (fps as f32 * duration_secs).round().max(1.0) as u32;
        let dt = 1.0 / fps.max(1) as f32;
        let mut wind = crate::scene::wind::WindState::new();
        let mut rgb = vec![0u8; (width * height * 3) as usize];
        let mut csv = std::fs::File::create(format!("{dir}/cursor.csv"))
            .map_err(|e| format!("创建 cursor.csv 失败: {e}"))?;
        let mut clicked_left = false;
        let mut clicked_right = false;

        for f in 0..total_frames {
            let t = f as f32 * dt;
            let mut show_cursor = 0u8;
            let mut click_flag = 0u8;
            let mut cx = 0.5f32;
            let mut cy = 0.5f32;

            // Choreographed real user interaction timeline (8s):
            //  0.0..2.0s  Pure wind waves swaying the flowers & vines (dusk 18:25)
            //  2.0..4.4s  Cursor sweeps through left roses/peonies + clicks ripple at 3.2s
            //  4.4..6.6s  Cursor sweeps across right hydrangeas/poppies + clicks ripple at 5.5s
            //  6.6..8.5s  Smooth evening transition toward twilight (19:35) with fireflies glowing
            if (2.0..6.6).contains(&t) {
                show_cursor = 1;
                if t < 4.4 {
                    let u = (t - 2.0) / 2.4;
                    cx = 0.08 + u * 0.30 + (u * std::f32::consts::PI * 2.0).sin() * 0.05;
                    cy = 0.84 - (u * std::f32::consts::PI).sin() * 0.22;
                    if !clicked_left && t >= 3.2 {
                        clicked_left = true;
                        click_flag = 1;
                        wind.trigger_ripple(cx, cy);
                    }
                } else {
                    let u = (t - 4.4) / 2.2;
                    cx = 0.38 + u * 0.52;
                    cy = 0.78 - (u * std::f32::consts::PI * 2.0).sin() * 0.14;
                    if !clicked_right && t >= 5.5 {
                        clicked_right = true;
                        click_flag = 1;
                        wind.trigger_ripple(cx, cy);
                    }
                }
                wind.set_cursor(cx, cy);
            } else if t >= 6.6 {
                show_cursor = 0;
                wind.set_cursor(0.55, 0.52);
            }

            let wind_val = wind.update(dt, 1.35);
            let hour = 18.4 + ((t - 5.0).max(0.0) / 3.5).clamp(0.0, 1.0) * 1.35;
            let light = crate::scene::time_of_day::evaluate(hour);

            let uniform = SceneUniform::from_state(
                t,
                wind_val,
                width as f32 / height as f32,
                wind.parallax_offset(0.28),
                tier.quality_level(),
                distant_ember_enabled,
                &light,
                wind.packed_impulses(),
            );
            queue.write_buffer(&uniform_buf, 0, bytemuck::bytes_of(&uniform));

            let mut encoder = device.create_command_encoder(&CommandEncoderDescriptor {
                label: Some("demo-enc"),
            });
            {
                let mut pass = encoder.begin_render_pass(&RenderPassDescriptor {
                    label: Some("demo-pass"),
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
                pass.set_bind_group(0, &bg, &[]);
                pass.set_pipeline(&scene_pipeline);
                pass.draw(0..3, 0..1);
                pass.set_pipeline(&particle_pipeline);
                pass.draw(0..6, 0..tier.particle_count());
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
            slice.map_async(wgpu::MapMode::Read, move |res| {
                let _ = tx.send(res);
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
