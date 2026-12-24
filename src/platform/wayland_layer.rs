//! Minimal pure-Wayland `zwlr_layer_shell_v1` background wallpaper runner.
//! Uses only `wayland-client` + `wayland-protocols-wlr` (zero xkbcommon/GTK/calloop bloat).
//!
//! Supported compositors: Hyprland, Sway, Niri, River, Labwc, Wayfire, etc.
//! On compositors without `zwlr_layer_shell_v1` (e.g. GNOME Mutter), `run_wallpaper`
//! returns `Err(LayerShellError::Unsupported)` cleanly so the app falls back to preview mode.

use crate::config::Config;
use crate::platform::linux;
use crate::renderer::{Renderer, SceneUniform};
use crate::scene::{distant::DistantWorld, entities::EntityScene, time_of_day, wind::WindState};
use raw_window_handle::{
    RawDisplayHandle, RawWindowHandle, WaylandDisplayHandle, WaylandWindowHandle,
};
use std::ptr::NonNull;
use std::time::{Duration, Instant};
use wayland_client::protocol::{
    wl_compositor::WlCompositor,
    wl_pointer::{self, WlPointer},
    wl_registry::{self, WlRegistry},
    wl_seat::{self, WlSeat},
    wl_surface::WlSurface,
};
use wayland_client::{Connection, Dispatch, Proxy, QueueHandle};
use wayland_protocols_wlr::layer_shell::v1::client::{
    zwlr_layer_shell_v1::{Layer, ZwlrLayerShellV1},
    zwlr_layer_surface_v1::{self, Anchor, KeyboardInteractivity, ZwlrLayerSurfaceV1},
};
use wgpu::SurfaceError;

#[derive(Debug)]
#[allow(dead_code)]
pub enum LayerShellError {
    Connect(String),
    Unsupported,
    Renderer(String),
}

struct WaylandState {
    compositor: Option<WlCompositor>,
    layer_shell: Option<ZwlrLayerShellV1>,
    seat: Option<WlSeat>,
    pointer: Option<WlPointer>,
    width: u32,
    height: u32,
    configured: bool,
    closed: bool,
    resized: bool,
    cursor_px: (f64, f64),
    cursor_moved: bool,
    clicked: bool,
}

impl Default for WaylandState {
    fn default() -> Self {
        Self {
            compositor: None,
            layer_shell: None,
            seat: None,
            pointer: None,
            width: 1920,
            height: 1080,
            configured: false,
            closed: false,
            resized: false,
            cursor_px: (960.0, 540.0),
            cursor_moved: false,
            clicked: false,
        }
    }
}

impl Dispatch<WlRegistry, ()> for WaylandState {
    fn event(
        state: &mut Self,
        registry: &WlRegistry,
        event: wl_registry::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_registry::Event::Global {
            name,
            interface,
            version,
        } = event
        {
            match interface.as_str() {
                "wl_compositor" if state.compositor.is_none() => {
                    state.compositor = Some(registry.bind(name, version.min(4), qh, ()));
                }
                "zwlr_layer_shell_v1" if state.layer_shell.is_none() => {
                    state.layer_shell = Some(registry.bind(name, version.min(4), qh, ()));
                }
                "wl_seat" if state.seat.is_none() => {
                    state.seat = Some(registry.bind(name, version.min(5), qh, ()));
                }
                _ => {}
            }
        }
    }
}

impl Dispatch<WlCompositor, ()> for WaylandState {
    fn event(
        _: &mut Self,
        _: &WlCompositor,
        _: <WlCompositor as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<WlSurface, ()> for WaylandState {
    fn event(
        _: &mut Self,
        _: &WlSurface,
        _: <WlSurface as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrLayerShellV1, ()> for WaylandState {
    fn event(
        _: &mut Self,
        _: &ZwlrLayerShellV1,
        _: <ZwlrLayerShellV1 as Proxy>::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<ZwlrLayerSurfaceV1, ()> for WaylandState {
    fn event(
        state: &mut Self,
        layer_surface: &ZwlrLayerSurfaceV1,
        event: zwlr_layer_surface_v1::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            zwlr_layer_surface_v1::Event::Configure {
                serial,
                width,
                height,
            } => {
                layer_surface.ack_configure(serial);
                if width > 0 && height > 0 {
                    state.width = width;
                    state.height = height;
                    state.resized = true;
                }
                state.configured = true;
            }
            zwlr_layer_surface_v1::Event::Closed => {
                state.closed = true;
            }
            _ => {}
        }
    }
}

impl Dispatch<WlSeat, ()> for WaylandState {
    fn event(
        state: &mut Self,
        seat: &WlSeat,
        event: wl_seat::Event,
        _: &(),
        _: &Connection,
        qh: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Capabilities { capabilities } = event {
            if let wayland_client::WEnum::Value(caps) = capabilities {
                if caps.contains(wl_seat::Capability::Pointer) && state.pointer.is_none() {
                    state.pointer = Some(seat.get_pointer(qh, ()));
                }
            }
        }
    }
}

impl Dispatch<WlPointer, ()> for WaylandState {
    fn event(
        state: &mut Self,
        _: &WlPointer,
        event: wl_pointer::Event,
        _: &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        match event {
            wl_pointer::Event::Motion {
                surface_x,
                surface_y,
                ..
            } => {
                state.cursor_px = (surface_x, surface_y);
                state.cursor_moved = true;
            }
            wl_pointer::Event::Button {
                button,
                state: btn_state,
                ..
            } => {
                // BTN_LEFT = 0x110
                if button == 0x110
                    && matches!(
                        btn_state,
                        wayland_client::WEnum::Value(wl_pointer::ButtonState::Pressed)
                    )
                {
                    state.clicked = true;
                }
            }
            _ => {}
        }
    }
}

/// Probe & run a real `wlr-layer-shell` background wallpaper surface.
pub fn run_wallpaper(
    cfg: &Config,
    hour_override: Option<f32>,
    time_speed: f32,
    max_frames: Option<u64>,
) -> Result<(), LayerShellError> {
    let conn =
        Connection::connect_to_env().map_err(|e| LayerShellError::Connect(e.to_string()))?;
    let display = conn.display();
    let mut event_queue = conn.new_event_queue();
    let qh = event_queue.handle();

    let mut state = WaylandState::default();
    let _registry = display.get_registry(&qh, ());
    event_queue
        .roundtrip(&mut state)
        .map_err(|e| LayerShellError::Connect(e.to_string()))?;

    let (Some(compositor), Some(layer_shell)) = (state.compositor.clone(), state.layer_shell.clone())
    else {
        return Err(LayerShellError::Unsupported);
    };

    let surface = compositor.create_surface(&qh, ());
    let layer_surface = layer_shell.get_layer_surface(
        &surface,
        None,
        Layer::Background,
        "livedesk".to_string(),
        &qh,
        (),
    );
    layer_surface.set_anchor(Anchor::Top | Anchor::Bottom | Anchor::Left | Anchor::Right);
    layer_surface.set_exclusive_zone(-1);
    layer_surface.set_keyboard_interactivity(KeyboardInteractivity::None);
    surface.commit();

    // Wait for compositor's initial configure event with real monitor size.
    while !state.configured && !state.closed {
        event_queue
            .blocking_dispatch(&mut state)
            .map_err(|e| LayerShellError::Connect(e.to_string()))?;
    }
    if state.closed {
        return Ok(());
    }

    let raw_display = NonNull::new(conn.backend().display_ptr() as *mut std::ffi::c_void)
        .ok_or_else(|| LayerShellError::Connect("无效 Wayland display 指针".into()))?;
    let raw_surface = NonNull::new(surface.id().as_ptr() as *mut std::ffi::c_void)
        .ok_or_else(|| LayerShellError::Connect("无效 Wayland surface 指针".into()))?;

    let raw_display_handle = RawDisplayHandle::Wayland(WaylandDisplayHandle::new(raw_display));
    let raw_window_handle = RawWindowHandle::Wayland(WaylandWindowHandle::new(raw_surface));

    let mut renderer = unsafe {
        Renderer::new_raw(
            raw_display_handle,
            raw_window_handle,
            state.width.max(1),
            state.height.max(1),
            cfg.adapter_preference,
        )
    }
    .map_err(LayerShellError::Renderer)?;

    log::info!(
        "已进入 Wayland wlr-layer-shell 壁纸模式 ({}x{}) | 档位={}",
        state.width,
        state.height,
        renderer.tier.label()
    );

    let mut wind = WindState::new();
    let mut entities = EntityScene::new();
    let mut distant = DistantWorld::new();
    let mut last_night_factor = 0.0f32;
    let mut last_disc_pos = [0.5f32, 0.2];
    let mut sim_time = 0.0f32;
    let mut demo_hour = hour_override.or(cfg.fixed_hour);
    let mut last_frame = Instant::now();
    let mut last_status = Instant::now() - Duration::from_secs(5);
    let mut on_battery = false;
    let mut frames_done = 0u64;

    while !state.closed {
        let _ = event_queue.dispatch_pending(&mut state);
        let _ = conn.flush();

        if state.resized {
            state.resized = false;
            renderer.resize(state.width, state.height);
        }

        if state.cursor_moved {
            state.cursor_moved = false;
            let nx = (state.cursor_px.0 as f32 / state.width.max(1) as f32).clamp(0.0, 1.0);
            let ny = (state.cursor_px.1 as f32 / state.height.max(1) as f32).clamp(0.0, 1.0);
            wind.set_cursor(nx, ny);
            entities.apply_cursor_brush(nx, ny, renderer.aspect());
            distant.on_hover(nx, ny, last_night_factor);
        }
        if state.clicked {
            state.clicked = false;
            let nx = (state.cursor_px.0 as f32 / state.width.max(1) as f32).clamp(0.0, 1.0);
            let ny = (state.cursor_px.1 as f32 / state.height.max(1) as f32).clamp(0.0, 1.0);
            wind.trigger_ripple(nx, ny);
            entities.apply_click(nx, ny, renderer.aspect());
            distant.on_click(nx, ny, last_night_factor, last_disc_pos);
        }

        let now = Instant::now();
        if now - last_status >= Duration::from_millis(1500) {
            last_status = now;
            on_battery = linux::is_on_battery();
        }

        let dt = (now - last_frame).as_secs_f32().clamp(0.0, 0.12);
        last_frame = now;
        sim_time += dt;

        let wind_val = wind.update(dt, cfg.wind_strength);
        let nx = (state.cursor_px.0 as f32 / state.width.max(1) as f32).clamp(0.0, 1.0);
        let ny = (state.cursor_px.1 as f32 / state.height.max(1) as f32).clamp(0.0, 1.0);
        let hour = if let Some(h) = demo_hour.as_mut() {
            if time_speed > 1.5 {
                *h = (*h + dt * time_speed / 3600.0).rem_euclid(24.0);
            }
            *h
        } else {
            time_of_day::current_local_hour()
        };
        let light = time_of_day::evaluate(hour);
        last_night_factor = light.night_factor;
        last_disc_pos = light.disc_pos;
        entities.update(dt, sim_time, wind_val, [nx, ny]);
        distant.update(dt, wind_val, light.night_factor);
        let par = wind.parallax_offset(cfg.parallax_strength * 0.22);
        let instances = entities.build_instances(renderer.aspect(), par);
        let dist_insts = distant.build_instances(par);

        let uniform = SceneUniform::from_state(
            sim_time,
            wind_val,
            renderer.aspect(),
            par,
            renderer.tier.quality_level(),
            cfg.distant_mystery_glow,
            &light,
            [nx, ny, entities.castle_glow, if wind.is_idle() { 0.0 } else { 1.0 }],
            [
                entities.shooting_star_origin[0],
                entities.shooting_star_origin[1],
                entities.shooting_star_t,
                if entities.shooting_star_t > 0.0 { 1.0 } else { 0.0 },
            ],
            distant.sky_event,
            wind.packed_impulses(),
        );

        match renderer.render(&uniform, &dist_insts, &instances) {
            Ok(()) => {}
            Err(SurfaceError::Lost | SurfaceError::Outdated) => {
                renderer.resize(state.width, state.height);
            }
            Err(_) => {}
        }

        frames_done += 1;
        if let Some(limit) = max_frames {
            if frames_done >= limit {
                break;
            }
        }

        let idle = wind.is_idle() && !entities.is_moving() && !distant.is_active();
        let mut fps = if idle {
            cfg.idle_fps.unwrap_or_else(|| renderer.tier.idle_fps())
        } else {
            cfg.max_fps.unwrap_or_else(|| renderer.tier.active_fps())
        };
        if cfg.battery_saver && on_battery {
            fps = ((fps as f32) * 0.7).max(6.0) as u32;
        }
        let interval = Duration::from_secs_f64(1.0 / fps.max(4) as f64);
        let elapsed = last_frame.elapsed();
        if elapsed < interval {
            std::thread::sleep(interval - elapsed);
        }
    }

    Ok(())
}
