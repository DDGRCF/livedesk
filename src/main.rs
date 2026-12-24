mod block_on;
mod config;
mod platform;
mod renderer;
mod scene;

use config::{AdapterPreference, Config};
use renderer::{Renderer, SceneUniform};
use scene::{distant::DistantWorld, entities::EntityScene, time_of_day, wind::WindState};
use std::sync::Arc;
use std::time::{Duration, Instant};
use wgpu::SurfaceError;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{KeyCode, PhysicalKey};
use winit::window::{Window, WindowId};

// Zero-dependency, zero-allocation stderr logger.
struct SimpleLogger;
static LOGGER: SimpleLogger = SimpleLogger;

impl log::Log for SimpleLogger {
    fn enabled(&self, metadata: &log::Metadata<'_>) -> bool {
        if metadata.level() > log::max_level() {
            return false;
        }
        // Keep third-party crates (wgpu/naga/winit) quiet unless Warn/Error or RUST_LOG=debug.
        metadata.level() <= log::Level::Warn
            || metadata.target().starts_with("livedesk")
            || log::max_level() == log::LevelFilter::Debug
    }
    fn log(&self, record: &log::Record<'_>) {
        if self.enabled(record.metadata()) {
            eprintln!("[{}] {}", record.level(), record.args());
        }
    }
    fn flush(&self) {}
}

fn init_logger() {
    let level = match std::env::var("RUST_LOG").as_deref() {
        Ok("debug") | Ok("DEBUG") => log::LevelFilter::Debug,
        Ok("warn") | Ok("WARN") => log::LevelFilter::Warn,
        Ok("error") | Ok("ERROR") => log::LevelFilter::Error,
        _ => log::LevelFilter::Info,
    };
    let _ = log::set_logger(&LOGGER);
    log::set_max_level(level);
}

struct CliArgs {
    preview_window: bool,
    hour_override: Option<f32>,
    time_speed_override: Option<f32>,
    tier_override: Option<AdapterPreference>,
    snapshot_path: Option<String>,
    demo_interaction_dir: Option<String>,
    max_frames: Option<u64>,
}

fn parse_args() -> CliArgs {
    let mut args = CliArgs {
        preview_window: false,
        hour_override: None,
        time_speed_override: None,
        tier_override: None,
        snapshot_path: None,
        demo_interaction_dir: None,
        max_frames: None,
    };
    let mut it = std::env::args().skip(1);
    while let Some(arg) = it.next() {
        match arg.as_str() {
            "--preview" | "--windowed" => args.preview_window = true,
            "--wallpaper" => args.preview_window = false,
            "--hour" => {
                if let Some(v) = it.next().and_then(|s| s.parse::<f32>().ok()) {
                    args.hour_override = Some(v.rem_euclid(24.0));
                }
            }
            "--time-speed" => {
                if let Some(v) = it.next().and_then(|s| s.parse::<f32>().ok()) {
                    args.time_speed_override = Some(v.max(0.0));
                }
            }
            "--tier" => {
                if let Some(v) = it.next() {
                    args.tier_override = match v.to_ascii_lowercase().as_str() {
                        "auto" | "dgpu" => Some(AdapterPreference::Auto),
                        "igpu" | "eco" => Some(AdapterPreference::PreferIntegrated),
                        "cpu" | "software" | "warp" => Some(AdapterPreference::ForceSoftware),
                        _ => None,
                    };
                }
            }
            "--snapshot" => {
                args.snapshot_path = it.next();
            }
            "--demo-interaction" => {
                args.demo_interaction_dir = it.next();
            }
            "--frames" => {
                if let Some(v) = it.next().and_then(|s| s.parse::<u64>().ok()) {
                    args.max_frames = Some(v.max(1));
                }
            }
            "--help" | "-h" => {
                println!(
                    "livedesk 《风起的花坡》轻量互动桌面 (Windows / Linux)\n\
                     用法: livedesk [选项]\n\
                       --wallpaper            壁纸模式（默认：Win WorkerW / Linux X11 或 wlroots layer-shell）\n\
                       --preview              以窗口预览模式运行（不嵌入桌面）\n\
                       --hour <0..24>         固定预览某个时刻（如 6.5 / 18.5 / 23）\n\
                       --time-speed <倍速>    时间流逝倍速（如 1440 = 60秒体验完整一天）\n\
                       --tier <auto|igpu|cpu> 渲染适配器优先级（默认 auto: 独显→核显→软件）\n\
                       --snapshot <path.ppm>  离屏渲染一帧为 PPM 快照（无需显示器，用于测试）\n\
                       --frames <N>           渲染 N 帧后自动退出（用于压测/自检）\n\
                     预览按键:\n\
                       1-5 切换清晨/上午/下午/黄昏/夜晚 | 0/R 跟随系统时间 | T 快进一天\n\
                       Space 暂停/继续 | F 切换微风强度 | M 远方神秘微光 | Esc/Q 退出"
                );
                std::process::exit(0);
            }
            _ => {}
        }
    }
    args
}

struct App {
    cfg: Config,
    cli: CliArgs,
    window: Option<Arc<Window>>,
    renderer: Option<Renderer>,
    wallpaper_mode: bool,

    start_instant: Instant,
    last_frame: Instant,
    last_status_check: Instant,
    last_title_update: Instant,
    fullscreen_paused: bool,
    on_battery: bool,
    user_paused: bool,

    sim_time: f32,
    demo_hour: Option<f32>,
    time_speed: f32,
    wind: WindState,
    entities: EntityScene,
    distant: DistantWorld,
    last_night_factor: f32,
    last_disc_pos: [f32; 2],
    cursor_norm: (f32, f32),
    win_size: (u32, u32),
    strong_wind: bool,
    frames_rendered: u64,
}

impl App {
    fn new(mut cfg: Config, cli: CliArgs) -> Self {
        if let Some(pref) = cli.tier_override {
            cfg.adapter_preference = pref;
        }
        let demo_hour = cli.hour_override.or(cfg.fixed_hour);
        let time_speed = cli.time_speed_override.unwrap_or(cfg.time_speed);
        let now = Instant::now();

        Self {
            cfg,
            cli,
            window: None,
            renderer: None,
            wallpaper_mode: false,
            start_instant: now,
            last_frame: now,
            last_status_check: now - Duration::from_secs(5),
            last_title_update: now - Duration::from_secs(5),
            fullscreen_paused: false,
            on_battery: false,
            user_paused: false,
            sim_time: 0.0,
            demo_hour,
            time_speed,
            wind: WindState::new(),
            entities: EntityScene::new(),
            distant: DistantWorld::new(),
            last_night_factor: 0.0,
            last_disc_pos: [0.5, 0.2],
            cursor_norm: (0.5, 0.5),
            win_size: (1280, 720),
            strong_wind: false,
            frames_rendered: 0,
        }
    }

    fn current_hour(&mut self, dt: f32) -> f32 {
        if let Some(h) = self.demo_hour.as_mut() {
            if self.time_speed > 1.5 {
                *h = (*h + dt * self.time_speed / 3600.0).rem_euclid(24.0);
            }
            *h
        } else {
            time_of_day::current_local_hour()
        }
    }

    fn target_frame_interval(&self) -> Duration {
        let Some(r) = self.renderer.as_ref() else {
            return Duration::from_millis(500);
        };
        let idle = self.wind.is_idle() && !self.entities.is_moving() && !self.distant.is_active();
        let mut fps = if idle {
            self.cfg.idle_fps.unwrap_or_else(|| r.tier.idle_fps())
        } else {
            self.cfg.max_fps.unwrap_or_else(|| r.tier.active_fps())
        };
        if self.cfg.battery_saver && self.on_battery {
            fps = ((fps as f32) * 0.7).max(6.0) as u32;
        }
        fps = fps.max(4);
        Duration::from_secs_f64(1.0 / fps as f64)
    }

    fn update_title(&mut self, hour: f32, period: &str) {
        if self.wallpaper_mode {
            return;
        }
        let Some(win) = self.window.as_ref() else {
            return;
        };
        let Some(r) = self.renderer.as_ref() else {
            return;
        };
        let hh = hour.floor() as u32;
        let mm = ((hour - hour.floor()) * 60.0).floor() as u32;
        let mode = if self.demo_hour.is_some() {
            if self.time_speed > 1.5 {
                "快进"
            } else {
                "预览"
            }
        } else {
            "实时"
        };
        win.set_title(&format!(
            "《风起的花坡》· {period} {hh:02}:{mm:02} ({mode}) | {} [{}]",
            r.tier.label(),
            r.adapter_info.name
        ));
    }

    fn handle_fallback_reinit(&mut self) {
        let Some(win) = self.window.clone() else {
            return;
        };
        log::warn!("渲染表面/设备异常，尝试降级重建到下一级适配器...");
        let next_pref = match self.cfg.adapter_preference {
            AdapterPreference::Auto => AdapterPreference::PreferIntegrated,
            AdapterPreference::PreferIntegrated => AdapterPreference::ForceSoftware,
            AdapterPreference::ForceSoftware => AdapterPreference::ForceSoftware,
        };
        self.cfg.adapter_preference = next_pref;
        match Renderer::new(win, next_pref) {
            Ok(r) => self.renderer = Some(r),
            Err(e) => log::error!("降级重建失败: {e}"),
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }

        let mut attrs = Window::default_attributes()
            .with_title("《风起的花坡》")
            .with_inner_size(LogicalSize::new(1280.0, 720.0))
            .with_decorations(self.cli.preview_window);

        let mut x11_desktop = false;
        if !self.cli.preview_window {
            let (updated, applied) = platform::prepare_wallpaper_window_attributes(attrs);
            attrs = updated;
            x11_desktop = applied;
        }

        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(e) => {
                log::error!("创建窗口失败: {e}");
                event_loop.exit();
                return;
            }
        };

        if x11_desktop {
            self.wallpaper_mode = true;
            log::info!("已启用 Linux X11 桌面壁纸模式 (_NET_WM_WINDOW_TYPE_DESKTOP)");
        } else if !self.cli.preview_window {
            self.wallpaper_mode = platform::attach_as_wallpaper(&window);
            if self.wallpaper_mode {
                log::info!("已成功嵌入 Windows 桌面 WorkerW 层");
            }
        }

        let size = window.inner_size();
        self.win_size = (size.width.max(1), size.height.max(1));

        match Renderer::new(window.clone(), self.cfg.adapter_preference) {
            Ok(renderer) => {
                self.renderer = Some(renderer);
                self.window = Some(window);
                let _ = self.start_instant;
                let h = if let Some(dh) = self.demo_hour {
                    dh
                } else {
                    time_of_day::current_local_hour()
                };
                self.update_title(h, time_of_day::period_name(h));
                log::info!(
                    "启动完成 | 模式={} | 低开销按需降帧已启用",
                    if self.wallpaper_mode {
                        "桌面壁纸"
                    } else {
                        "窗口预览"
                    }
                );
            }
            Err(e) => {
                log::error!("渲染器初始化失败: {e}");
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, event_loop: &ActiveEventLoop, _id: WindowId, event: WindowEvent) {
        match event {
            WindowEvent::CloseRequested => event_loop.exit(),
            WindowEvent::Resized(size) => {
                self.win_size = (size.width.max(1), size.height.max(1));
                if let Some(r) = self.renderer.as_mut() {
                    r.resize(self.win_size.0, self.win_size.1);
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let nx = (position.x as f32 / self.win_size.0.max(1) as f32).clamp(0.0, 1.0);
                let ny = (position.y as f32 / self.win_size.1.max(1) as f32).clamp(0.0, 1.0);
                self.cursor_norm = (nx, ny);
                self.wind.set_cursor(nx, ny);
                let aspect = self.win_size.0.max(1) as f32 / self.win_size.1.max(1) as f32;
                self.entities.apply_cursor_brush(nx, ny, aspect);
                self.distant.on_hover(nx, ny, self.last_night_factor);
            }
            WindowEvent::MouseInput {
                state: ElementState::Pressed,
                button: MouseButton::Left,
                ..
            } => {
                let aspect = self.win_size.0.max(1) as f32 / self.win_size.1.max(1) as f32;
                self.wind.trigger_ripple(self.cursor_norm.0, self.cursor_norm.1);
                self.entities.apply_click(self.cursor_norm.0, self.cursor_norm.1, aspect);
                self.distant.on_click(
                    self.cursor_norm.0,
                    self.cursor_norm.1,
                    self.last_night_factor,
                    self.last_disc_pos,
                );
            }
            WindowEvent::KeyboardInput { event, .. }
                if event.state == ElementState::Pressed && !event.repeat =>
            {
                if let PhysicalKey::Code(code) = event.physical_key {
                    match code {
                        KeyCode::Escape | KeyCode::KeyQ => event_loop.exit(),
                        KeyCode::Digit1 => {
                            self.demo_hour = Some(6.5);
                            self.time_speed = 1.0;
                        }
                        KeyCode::Digit2 => {
                            self.demo_hour = Some(9.75);
                            self.time_speed = 1.0;
                        }
                        KeyCode::Digit3 => {
                            self.demo_hour = Some(14.75);
                            self.time_speed = 1.0;
                        }
                        KeyCode::Digit4 => {
                            self.demo_hour = Some(18.5);
                            self.time_speed = 1.0;
                        }
                        KeyCode::Digit5 => {
                            self.demo_hour = Some(23.0);
                            self.time_speed = 1.0;
                        }
                        KeyCode::Digit0 | KeyCode::KeyR => {
                            self.demo_hour = None;
                            self.time_speed = 1.0;
                        }
                        KeyCode::KeyT => {
                            if self.time_speed > 1.5 {
                                self.time_speed = 1.0;
                            } else {
                                if self.demo_hour.is_none() {
                                    self.demo_hour = Some(time_of_day::current_local_hour());
                                }
                                self.time_speed = 1440.0; // 1 full day per minute
                            }
                        }
                        KeyCode::Space => {
                            self.user_paused = !self.user_paused;
                        }
                        KeyCode::KeyF => {
                            self.strong_wind = !self.strong_wind;
                            let mult = if self.strong_wind { 1.8 } else { 1.0 };
                            self.cfg.wind_strength = mult;
                            self.wind.trigger_ripple(0.15, 0.72);
                        }
                        KeyCode::KeyM => {
                            self.cfg.distant_mystery_glow = !self.cfg.distant_mystery_glow;
                        }
                        _ => {}
                    }
                    self.last_title_update = Instant::now() - Duration::from_secs(5);
                }
            }
            WindowEvent::RedrawRequested => {
                let now = Instant::now();
                let dt = (now - self.last_frame).as_secs_f32().clamp(0.0, 0.12);
                self.last_frame = now;

                if self.user_paused || self.fullscreen_paused {
                    return;
                }

                // Poll cursor directly on Windows wallpaper mode (no global hook overhead).
                if self.wallpaper_mode {
                    if let Some((cx, cy)) = platform::poll_cursor_normalized() {
                        self.cursor_norm = (cx, cy);
                        self.wind.set_cursor(cx, cy);
                        let aspect = self.win_size.0.max(1) as f32 / self.win_size.1.max(1) as f32;
                        self.entities.apply_cursor_brush(cx, cy, aspect);
                    }
                }

                self.sim_time += dt;
                let wind_val = self.wind.update(dt, self.cfg.wind_strength);
                let hour = self.current_hour(dt);
                let light = time_of_day::evaluate(hour);
                self.last_night_factor = light.night_factor;
                self.last_disc_pos = light.disc_pos;
                self.entities
                    .update(dt, self.sim_time, wind_val, [self.cursor_norm.0, self.cursor_norm.1]);
                self.distant.update(dt, wind_val, light.night_factor);

                if now - self.last_title_update >= Duration::from_millis(500) {
                    self.last_title_update = now;
                    self.update_title(light.hour, light.period_name);
                }

                let render_res = if let Some(r) = self.renderer.as_mut() {
                    let par = self.wind.parallax_offset(self.cfg.parallax_strength * 0.22);
                    let instances = self.entities.build_instances(r.aspect(), par);
                    let dist_insts = self.distant.build_instances(par);
                    let uniform = SceneUniform::from_state(
                        self.sim_time,
                        wind_val,
                        r.aspect(),
                        par,
                        r.tier.quality_level(),
                        self.cfg.distant_mystery_glow,
                        &light,
                        [
                            self.cursor_norm.0,
                            self.cursor_norm.1,
                            self.entities.castle_glow,
                            if self.wind.is_idle() { 0.0 } else { 1.0 },
                        ],
                        [
                            self.entities.shooting_star_origin[0],
                            self.entities.shooting_star_origin[1],
                            self.entities.shooting_star_t,
                            if self.entities.shooting_star_t > 0.0 { 1.0 } else { 0.0 },
                        ],
                        self.distant.sky_event,
                        self.wind.packed_impulses(),
                    );
                    Some(r.render(&uniform, &dist_insts, &instances))
                } else {
                    None
                };

                if let Some(Err(err)) = render_res {
                    match err {
                        SurfaceError::Lost | SurfaceError::Outdated => {
                            if let Some(r) = self.renderer.as_mut() {
                                r.resize(self.win_size.0, self.win_size.1);
                            }
                        }
                        SurfaceError::OutOfMemory => {
                            self.handle_fallback_reinit();
                        }
                        SurfaceError::Timeout => {}
                        SurfaceError::Other => {
                            self.handle_fallback_reinit();
                        }
                    }
                } else if render_res.is_some() {
                    self.frames_rendered += 1;
                    if let Some(limit) = self.cli.max_frames {
                        if self.frames_rendered >= limit {
                            log::info!("已完成 {limit} 帧自检渲染，正常退出");
                            event_loop.exit();
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let now = Instant::now();

        // Low-frequency system state check (once every 1.5s, near-zero CPU).
        if now - self.last_status_check >= Duration::from_millis(1500) {
            self.last_status_check = now;
            if self.cfg.pause_on_fullscreen && self.wallpaper_mode {
                self.fullscreen_paused = platform::should_pause_for_fullscreen();
            } else {
                self.fullscreen_paused = false;
            }
            self.on_battery = platform::is_on_battery();
        }

        if self.user_paused || self.fullscreen_paused {
            event_loop.set_control_flow(ControlFlow::WaitUntil(now + Duration::from_millis(500)));
            return;
        }

        let interval = self.target_frame_interval();
        let next = self.last_frame + interval;
        if now >= next {
            if let Some(win) = self.window.as_ref() {
                win.request_redraw();
            }
            event_loop.set_control_flow(ControlFlow::WaitUntil(now + interval));
        } else {
            event_loop.set_control_flow(ControlFlow::WaitUntil(next));
        }
    }
}

fn main() {
    init_logger();
    let mut cfg = Config::load();
    let mut cli = parse_args();

    if let Some(pref) = cli.tier_override {
        cfg.adapter_preference = pref;
    }

    // Headless interaction demo sequence (renders real GPU wind-sway & cursor-brush frames).
    if let Some(dir) = cli.demo_interaction_dir.take() {
        match Renderer::render_interaction_demo_dir(
            &dir,
            1280,
            720,
            cfg.adapter_preference,
            24,
            9.5,
            cfg.distant_mystery_glow,
        ) {
            Ok((info, tier, count)) => {
                log::info!(
                    "互动演示帧序列已输出至 {} | 共 {} 帧 | 渲染器={} ({})",
                    dir,
                    count,
                    info.name,
                    tier.label()
                );
            }
            Err(e) => {
                log::error!("互动演示渲染失败: {e}");
                std::process::exit(1);
            }
        }
        return;
    }

    // Headless offscreen snapshot mode (works on Linux/CI with no compositor required).
    if let Some(path) = cli.snapshot_path.take() {
        let hour = cli
            .hour_override
            .or(cfg.fixed_hour)
            .unwrap_or_else(time_of_day::current_local_hour);
        match Renderer::render_snapshot_ppm(
            &path,
            1280,
            720,
            cfg.adapter_preference,
            hour,
            cfg.distant_mystery_glow,
        ) {
            Ok((info, tier, avg_rgb)) => {
                log::info!(
                    "快照已保存: {} | 时段={} ({:.2}h) | 渲染器={} ({}) | 平均RGB=({:.1}, {:.1}, {:.1})",
                    path,
                    time_of_day::period_name(hour),
                    hour,
                    info.name,
                    tier.label(),
                    avg_rgb[0],
                    avg_rgb[1],
                    avg_rgb[2]
                );
            }
            Err(e) => {
                log::error!("快照渲染失败: {e}");
                std::process::exit(1);
            }
        }
        return;
    }

    // On Linux Wayland wallpaper mode, try native `wlr-layer-shell` Layer::Background first.
    #[cfg(target_os = "linux")]
    if !cli.preview_window {
        let session = platform::linux::detect_session();
        log::info!("检测到 Linux 会话: {}", session.label());
        if session.is_wayland() {
            let speed = cli.time_speed_override.unwrap_or(cfg.time_speed);
            match platform::wayland_layer::run_wallpaper(
                &cfg,
                cli.hour_override,
                speed,
                cli.max_frames,
            ) {
                Ok(()) => return,
                Err(platform::wayland_layer::LayerShellError::Unsupported) => {
                    log::warn!(
                        "当前 {} 合成器不支持 zwlr_layer_shell_v1，自动回退为窗口预览模式",
                        session.label()
                    );
                    cli.preview_window = true;
                }
                Err(e) => {
                    log::warn!("wlr-layer-shell 启动失败 ({e:?})，回退为窗口预览模式");
                    cli.preview_window = true;
                }
            }
        }
    }

    let event_loop = match EventLoop::new() {
        Ok(el) => el,
        Err(e) => {
            log::error!("初始化事件循环失败: {e}");
            return;
        }
    };
    event_loop.set_control_flow(ControlFlow::Wait);

    let mut app = App::new(cfg, cli);
    if let Err(e) = event_loop.run_app(&mut app) {
        log::error!("运行事件循环出错: {e}");
    }
}
