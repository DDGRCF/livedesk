//! 窗口、快照与演示共用同一个花塘渲染器。
mod pond;
use crate::block_on::block_on;
use crate::config::{AdapterPreference, Config};
use crate::scene::{time_of_day, Pond};
use pond::Canvas;
use std::sync::Arc;
use wgpu::*;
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

    pub fn interval(self, cfg: &Config, idle: bool, battery: bool) -> std::time::Duration {
        let mut fps = if idle {
            cfg.idle_fps.unwrap_or_else(|| self.idle_fps())
        } else {
            cfg.max_fps.unwrap_or_else(|| self.active_fps())
        };
        if cfg.battery_saver && battery {
            fps = fps.min(((fps as f32) * 0.7).max(6.0) as u32);
        }
        std::time::Duration::from_secs_f64(1.0 / fps.max(4) as f64)
    }

    fn particle_count(self) -> u32 {
        match self {
            Self::High => 180,
            Self::Medium => 96,
            Self::Software => 30,
        }
    }
}

pub struct Renderer {
    surface: Surface<'static>,
    config: SurfaceConfiguration,
    device: Device,
    queue: Queue,
    canvas: Canvas,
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

fn pick_headless_adapter(
    pref: AdapterPreference,
) -> Result<(wgpu::Adapter, Device, Queue, RenderTier), String> {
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
                    log::warn!(
                        "适配器 {} ({:?}) 不支持当前窗口表面，跳过",
                        info.name,
                        info.backend
                    );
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
                        log::warn!(
                            "适配器 {} 初始化失败 ({err})，自动降级尝试下一级...",
                            info.name
                        );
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
                    let surf =
                        create_surface(&inst).map_err(|e| format!("创建渲染表面失败: {e}"))?;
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

        let canvas = Canvas::new(&device, &queue, format, tier)?;
        Ok(Self {
            surface,
            config,
            device,
            queue,
            canvas,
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

    pub fn render(
        &mut self,
        pond: &Pond,
        light: &time_of_day::LightingParams,
        glow: bool,
    ) -> Result<(), SurfaceError> {
        let output = self.surface.get_current_texture()?;
        let view = output.texture.create_view(&Default::default());
        let mut encoder = self.device.create_command_encoder(&Default::default());
        self.canvas.draw(
            &self.queue,
            &mut encoder,
            &view,
            pond,
            light,
            glow,
            self.aspect(),
        );
        self.queue.submit(Some(encoder.finish()));
        output.present();
        Ok(())
    }

    pub fn render_snapshot_ppm(
        path: &str,
        width: u32,
        height: u32,
        pref: AdapterPreference,
        hour: f32,
        fireflies: bool,
    ) -> Result<(AdapterInfo, RenderTier, [f32; 3]), String> {
        let (info, tier, _, rgb) =
            Self::offscreen(path, width, height, pref, hour, fireflies, None)?;
        Ok((info, tier, rgb))
    }

    pub fn render_interaction_demo_dir(
        dir: &str,
        width: u32,
        height: u32,
        pref: AdapterPreference,
        fps: u32,
        duration_secs: f32,
        fireflies: bool,
    ) -> Result<(AdapterInfo, RenderTier, u32), String> {
        std::fs::create_dir_all(dir).map_err(|e| format!("创建演示目录失败: {e}"))?;

        let (info, tier, count, _) = Self::offscreen(
            dir,
            width,
            height,
            pref,
            10.0,
            fireflies,
            Some((fps, duration_secs)),
        )?;
        Ok((info, tier, count))
    }

    fn offscreen(
        path: &str,
        width: u32,
        height: u32,
        pref: AdapterPreference,
        hour: f32,
        glow: bool,
        demo: Option<(u32, f32)>,
    ) -> Result<(AdapterInfo, RenderTier, u32, [f32; 3]), String> {
        use std::io::Write;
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

        let canvas = Canvas::new(&device, &queue, format, tier)?;
        let align = wgpu::COPY_BYTES_PER_ROW_ALIGNMENT;
        let unpadded_bpr = width * 4;
        let padded_bpr = unpadded_bpr.div_ceil(align) * align;
        let readback = device.create_buffer(&BufferDescriptor {
            label: Some("snap-readback"),
            size: (padded_bpr * height) as u64,
            usage: BufferUsages::COPY_DST | BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut pond = Pond::default();
        let cfg = Config::default();
        let aspect = width as f32 / height as f32;
        let (fps, duration) = demo.unwrap_or((1, 1.0));
        let count = (fps as f32 * duration).round().max(1.0) as u32;
        let mut csv = if demo.is_some() {
            Some(std::fs::File::create(format!("{path}/cursor.csv")).map_err(|e| e.to_string())?)
        } else {
            None
        };
        let mut rgb = Vec::with_capacity((width * height * 3) as usize);
        let mut sum = [0f64; 3];
        for f in 0..count {
            let t = f as f32 / fps as f32;
            let dest = if let Some(file) = csv.as_mut() {
                let hold_start = fps * 27 / 4;
                let hold_end = hold_start + fps;
                let (x, y) = if (hold_start..hold_end).contains(&f) {
                    let bird = pond.flock.birds[0];
                    (bird.pos[0], bird.pos[1] - 0.03)
                } else if t < 2.5 {
                    (0.01 + t * 0.065, 0.21)
                } else if t < 5.5 {
                    (0.56, 0.81)
                } else {
                    (0.765, 0.889)
                };
                let click = f == fps || f == fps * 3 || f == fps * 6 || f == hold_start;
                if f == hold_end || f == fps + 1 || f == fps * 3 + 1 || f == fps * 6 + 1 {
                    pond.release();
                }
                pond.point(x, y, aspect, click);
                writeln!(
                    file,
                    "{f},{t:.3},1,{x:.4},{y:.4},{},{hour:.3}",
                    u8::from(click)
                )
                .map_err(|e| e.to_string())?;
                format!("{path}/f_{f:04}.ppm")
            } else {
                path.to_owned()
            };
            pond.update(if f == 0 { 0.0 } else { 1.0 / fps as f32 }, aspect, &cfg);
            let mut encoder = device.create_command_encoder(&Default::default());
            canvas.draw(
                &queue,
                &mut encoder,
                &target_view,
                &pond,
                &time_of_day::evaluate(hour),
                glow,
                aspect,
            );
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

            rgb.clear();
            for y in 0..height {
                let row =
                    &data[(y * padded_bpr) as usize..(y * padded_bpr + unpadded_bpr) as usize];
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

            let mut file = std::fs::File::create(&dest)
                .map_err(|e| format!("创建快照文件失败 ({path}): {e}"))?;
            write!(file, "P6\n{width} {height}\n255\n").map_err(|e| e.to_string())?;
            file.write_all(&rgb).map_err(|e| e.to_string())?;
        }
        let pixels = width as f64 * height as f64 * count as f64;
        Ok((info, tier, count, sum.map(|v| (v / pixels) as f32)))
    }
}
