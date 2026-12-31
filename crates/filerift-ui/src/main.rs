#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod editor;
mod icons;
mod props_ui;
mod rename_ui;
mod search_ui;
mod settings;
mod single_instance;
mod theme;
mod viewer;

use std::num::NonZeroU32;
use std::sync::Arc;
use std::time::{Duration, Instant};

use glow::HasContext;
use glutin::config::{ConfigTemplateBuilder, GlConfig};
use glutin::context::{
    ContextApi, ContextAttributesBuilder, NotCurrentGlContext, PossiblyCurrentContext,
};
use glutin::display::{GetGlDisplay, GlDisplay};
use glutin::surface::{GlSurface, Surface, SurfaceAttributesBuilder, SwapInterval, WindowSurface};
use glutin_winit::DisplayBuilder;
use raw_window_handle::HasWindowHandle;
use winit::application::ApplicationHandler;
use winit::dpi::LogicalSize;
use winit::event::{ElementState, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::keyboard::{Key as WinitKey, KeyCode, NamedKey, PhysicalKey};
use winit::window::{Window, WindowAttributes, WindowId};

use app::FileRiftApp;
use settings::AppSettings;
use single_instance::SingleInstanceGuard;

struct GlWindowState {
    window: Window,
    gl_ctx: PossiblyCurrentContext,
    gl_surface: Surface<WindowSurface>,
    gl: Arc<glow::Context>,
    egui_ctx: egui::Context,
    egui_winit: egui_winit::State,
    painter: egui_glow::Painter,
    app: FileRiftApp,
    repaint_at: Option<Instant>,
}

struct FileRiftHost {
    instance_guard: Option<SingleInstanceGuard>,
    state: Option<GlWindowState>,
}

impl FileRiftHost {
    fn new(instance_guard: Option<SingleInstanceGuard>) -> Self {
        Self {
            instance_guard,
            state: None,
        }
    }

    fn shutdown(&mut self, event_loop: &ActiveEventLoop) {
        if let Some(mut st) = self.state.take() {
            st.app.on_exit();
            st.painter.destroy();
        }
        event_loop.exit();
    }
}

fn build_window_attributes() -> WindowAttributes {
    let attrs = Window::default_attributes()
        .with_title("FileRift")
        .with_inner_size(LogicalSize::new(1280.0_f64, 800.0_f64))
        .with_min_inner_size(LogicalSize::new(880.0_f64, 540.0_f64));

    #[cfg(target_os = "linux")]
    let attrs = {
        use winit::platform::wayland::WindowAttributesExtWayland;
        use winit::platform::x11::WindowAttributesExtX11;

        let attrs = WindowAttributesExtWayland::with_name(attrs, "filerift", "filerift");
        WindowAttributesExtX11::with_name(attrs, "filerift", "filerift")
    };

    attrs
}

impl ApplicationHandler for FileRiftHost {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self.state.is_some() {
            return;
        }

        let template = ConfigTemplateBuilder::new().with_alpha_size(8);
        let display_builder =
            DisplayBuilder::new().with_window_attributes(Some(build_window_attributes()));

        let (window_opt, gl_config) = display_builder
            .build(event_loop, template, |configs| {
                configs
                    .reduce(|accum, config| {
                        if config.num_samples() < accum.num_samples() {
                            config
                        } else {
                            accum
                        }
                    })
                    .expect("No OpenGL configurations available")
            })
            .expect("Failed to create OpenGL window and display");

        let window = window_opt.expect("Window was not created by glutin-winit");
        let raw_window_handle = window
            .window_handle()
            .expect("Failed to obtain raw window handle")
            .as_raw();

        let gl_display = gl_config.display();

        let context_attributes = ContextAttributesBuilder::new().build(Some(raw_window_handle));
        let fallback_context_attributes = ContextAttributesBuilder::new()
            .with_context_api(ContextApi::Gles(None))
            .build(Some(raw_window_handle));

        let not_current_gl_context = unsafe {
            gl_display
                .create_context(&gl_config, &context_attributes)
                .or_else(|_| gl_display.create_context(&gl_config, &fallback_context_attributes))
                .expect("Failed to create OpenGL context")
        };

        let size = window.inner_size();
        let surface_attrs = SurfaceAttributesBuilder::<WindowSurface>::new().build(
            raw_window_handle,
            NonZeroU32::new(size.width.max(1)).expect("non-zero width"),
            NonZeroU32::new(size.height.max(1)).expect("non-zero height"),
        );

        let gl_surface = unsafe {
            gl_display
                .create_window_surface(&gl_config, &surface_attrs)
                .expect("Failed to create OpenGL window surface")
        };

        let gl_ctx = not_current_gl_context
            .make_current(&gl_surface)
            .expect("Failed to make OpenGL context current");

        let _ = gl_surface.set_swap_interval(&gl_ctx, SwapInterval::Wait(NonZeroU32::MIN));

        let gl = Arc::new(unsafe {
            glow::Context::from_loader_function_cstr(|s| gl_display.get_proc_address(s))
        });

        let egui_ctx = egui::Context::default();
        let egui_winit = egui_winit::State::new(
            egui_ctx.clone(),
            egui::ViewportId::ROOT,
            event_loop,
            Some(window.scale_factor() as f32),
            window.theme(),
            None,
        );

        let painter =
            egui_glow::Painter::new(gl.clone(), "", None, false).expect("Failed to create painter");

        let app = FileRiftApp::new(&egui_ctx, self.instance_guard.take());

        window.request_redraw();

        self.state = Some(GlWindowState {
            window,
            gl_ctx,
            gl_surface,
            gl,
            egui_ctx,
            egui_winit,
            painter,
            app,
            repaint_at: None,
        });
    }

    fn window_event(
        &mut self,
        event_loop: &ActiveEventLoop,
        _window_id: WindowId,
        event: WindowEvent,
    ) {
        if matches!(event, WindowEvent::CloseRequested) {
            self.shutdown(event_loop);
            return;
        }

        let mut should_close = false;
        {
            let Some(st) = self.state.as_mut() else {
                return;
            };

            let mut forward_to_egui = true;
            match &event {
                WindowEvent::Resized(physical_size)
                    if physical_size.width > 0 && physical_size.height > 0 =>
                {
                    st.gl_surface.resize(
                        &st.gl_ctx,
                        NonZeroU32::new(physical_size.width).expect("non-zero width"),
                        NonZeroU32::new(physical_size.height).expect("non-zero height"),
                    );
                    st.window.request_redraw();
                }
                WindowEvent::KeyboardInput {
                    event: key_event, ..
                } if key_event.state == ElementState::Pressed
                    && (key_event.logical_key == WinitKey::Named(NamedKey::ContextMenu)
                        || key_event.physical_key == PhysicalKey::Code(KeyCode::ContextMenu)) =>
                {
                    st.app.trigger_context_menu(&st.egui_ctx);
                    st.window.request_redraw();
                    forward_to_egui = false;
                }
                WindowEvent::RedrawRequested => {
                    forward_to_egui = false;
                    let raw_input = st.egui_winit.take_egui_input(&st.window);
                    let full_output = st.egui_ctx.run(raw_input, |ctx| {
                        st.app.update(ctx);
                    });

                    st.egui_winit
                        .handle_platform_output(&st.window, full_output.platform_output);

                    let clipped_primitives = st
                        .egui_ctx
                        .tessellate(full_output.shapes, full_output.pixels_per_point);

                    let size = st.window.inner_size();
                    if size.width > 0 && size.height > 0 {
                        unsafe {
                            st.gl.clear_color(0.0, 0.0, 0.0, 1.0);
                            st.gl.clear(glow::COLOR_BUFFER_BIT);
                        }
                        st.painter.paint_and_update_textures(
                            [size.width, size.height],
                            full_output.pixels_per_point,
                            &clipped_primitives,
                            &full_output.textures_delta,
                        );
                        let _ = st.gl_surface.swap_buffers(&st.gl_ctx);
                    }

                    if st.app.take_raise_request() {
                        st.window.set_minimized(false);
                        st.window.focus_window();
                    }
                    if st.app.should_close() {
                        should_close = true;
                    }

                    let delay = full_output
                        .viewport_output
                        .get(&egui::ViewportId::ROOT)
                        .map(|v| v.repaint_delay)
                        .unwrap_or(Duration::MAX);

                    if delay.is_zero() {
                        st.repaint_at = None;
                        st.window.request_redraw();
                        event_loop.set_control_flow(ControlFlow::Poll);
                    } else if let Some(next) = Instant::now().checked_add(delay) {
                        st.repaint_at = Some(next);
                        event_loop.set_control_flow(ControlFlow::WaitUntil(next));
                    } else {
                        st.repaint_at = None;
                        event_loop.set_control_flow(ControlFlow::Wait);
                    }
                }
                _ => {}
            }

            if forward_to_egui {
                let response = st.egui_winit.on_window_event(&st.window, &event);
                if response.repaint {
                    st.window.request_redraw();
                }
            }
        }

        if should_close {
            self.shutdown(event_loop);
        }
    }

    fn about_to_wait(&mut self, event_loop: &ActiveEventLoop) {
        let Some(st) = self.state.as_mut() else {
            return;
        };
        if let Some(target) = st.repaint_at {
            if Instant::now() >= target {
                st.repaint_at = None;
                st.window.request_redraw();
            } else {
                event_loop.set_control_flow(ControlFlow::WaitUntil(target));
            }
        }
    }
}

fn main() {
    let initial_settings = AppSettings::load();
    let instance_guard = if initial_settings.single_instance {
        match SingleInstanceGuard::try_acquire() {
            Some(guard) => Some(guard),
            None => return,
        }
    } else {
        None
    };

    let event_loop = EventLoop::new().expect("Failed to create winit event loop");
    event_loop.set_control_flow(ControlFlow::Wait);

    let mut host = FileRiftHost::new(instance_guard);
    event_loop
        .run_app(&mut host)
        .expect("Failed to run FileRift event loop");
}
