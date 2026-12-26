//! Minimal pure-Wayland `zwlr_layer_shell_v1` background wallpaper runner.
//! Uses only `wayland-client` + `wayland-protocols-wlr` (zero xkbcommon/GTK/calloop bloat).
//!
//! Supported compositors: Hyprland, Sway, Niri, River, Labwc, Wayfire, etc.
//! On compositors without `zwlr_layer_shell_v1` (e.g. GNOME Mutter), `run_wallpaper`
//! returns `Err(LayerShellError::Unsupported)` cleanly so the app falls back to preview mode.

use crate::config::Config;
use crate::platform::linux;
use crate::renderer::Renderer;
use crate::scene::{time_of_day, Pond};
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
    buttons: Vec<(bool, (f64, f64))>,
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
            buttons: Vec::new(),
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
            wl_pointer::Event::Enter {
                surface_x,
                surface_y,
                ..
            }
            | wl_pointer::Event::Motion {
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
                if button == 0x110 {
                    let pressed = matches!(
                        btn_state,
                        wayland_client::WEnum::Value(wl_pointer::ButtonState::Pressed)
                    );
                    state.buttons.push((pressed, state.cursor_px));
                }
            }
            wl_pointer::Event::Leave { .. } => state.buttons.push((false, state.cursor_px)),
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
    let conn = Connection::connect_to_env().map_err(|e| LayerShellError::Connect(e.to_string()))?;
    let display = conn.display();
    let mut event_queue = conn.new_event_queue();
    let qh = event_queue.handle();

    let mut state = WaylandState::default();
    let _registry = display.get_registry(&qh, ());
    event_queue
        .roundtrip(&mut state)
        .map_err(|e| LayerShellError::Connect(e.to_string()))?;

    let (Some(compositor), Some(layer_shell)) =
        (state.compositor.clone(), state.layer_shell.clone())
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

    let mut pond = Pond::live();
    let mut demo_hour = hour_override.or(cfg.fixed_hour);
    let mut last_frame = Instant::now();
    let mut last_status = Instant::now() - Duration::from_secs(5);
    let mut on_battery = false;
    let mut frames_done = 0u64;

    while !state.closed {
        // 先非阻塞读取套接字，避免仅处理队列中旧事件而收不到指针移动。
        if let Some(reader) = conn.prepare_read() {
            if let Err(err) = reader.read() {
                if !matches!(&err, wayland_client::backend::WaylandError::Io(e) if e.kind()==std::io::ErrorKind::WouldBlock)
                {
                    return Err(LayerShellError::Connect(err.to_string()));
                }
            }
        }
        event_queue
            .dispatch_pending(&mut state)
            .map_err(|e| LayerShellError::Connect(e.to_string()))?;
        if state.closed {
            break;
        }
        let _ = conn.flush();

        if state.resized {
            state.resized = false;
            renderer.resize(state.width, state.height);
        }

        for (pressed, (x, y)) in state.buttons.drain(..) {
            if pressed {
                pond.point(
                    x as f32 / state.width.max(1) as f32,
                    y as f32 / state.height.max(1) as f32,
                    renderer.aspect(),
                    true,
                );
            } else {
                pond.release();
            }
        }
        if state.cursor_moved {
            let nx = (state.cursor_px.0 as f32 / state.width.max(1) as f32).clamp(0.0, 1.0);
            let ny = (state.cursor_px.1 as f32 / state.height.max(1) as f32).clamp(0.0, 1.0);
            pond.point(nx, ny, renderer.aspect(), false);
            state.cursor_moved = false;
        }
        let now = Instant::now();
        if now - last_status >= Duration::from_millis(1500) {
            last_status = now;
            on_battery = linux::is_on_battery();
            pond.garden.refresh_day();
        }

        let dt = (now - last_frame).as_secs_f32().clamp(0.0, 0.15);
        last_frame = now;
        pond.update(dt, renderer.aspect(), cfg);
        let hour = if let Some(h) = demo_hour.as_mut() {
            if time_speed > 1.5 {
                *h = (*h + dt * time_speed / 3600.0).rem_euclid(24.0);
            }
            *h
        } else {
            time_of_day::current_local_hour()
        };
        let light = time_of_day::evaluate(hour);
        match renderer.render(&pond, &light, cfg.distant_mystery_glow) {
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

        let interval = renderer.tier.interval(cfg, pond.idle(), on_battery);
        let elapsed = last_frame.elapsed();
        if elapsed < interval {
            std::thread::sleep(interval - elapsed);
        }
    }

    Ok(())
}
