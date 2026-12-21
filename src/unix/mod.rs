#![forbid(unsafe_code)]

mod capture;
mod tray;

use crate::portable::editor::{CursorKind, ExportAction, Key, PointerEvent};
use crate::portable::{export, Screen};
use std::num::NonZeroU32;
use std::sync::Arc;
use tray::{AppEvent, TrayHandle};
use winit::application::ApplicationHandler;
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop, EventLoopProxy};
use winit::keyboard::{Key as WKey, ModifiersState, NamedKey};
use winit::window::{CursorIcon, Fullscreen, Window, WindowId, WindowLevel};

struct Overlay {
    window: Arc<Window>,
    surface: softbuffer::Surface<Arc<Window>, Arc<Window>>,
    screen: Screen,
}

struct App {
    proxy: EventLoopProxy<AppEvent>,
    _tray: Option<TrayHandle>,
    overlay: Option<Overlay>,
    modifiers: ModifiersState,
    cursor_pos: (i32, i32),
}

impl App {
    fn new(proxy: EventLoopProxy<AppEvent>) -> Self {
        Self {
            proxy,
            _tray: None,
            overlay: None,
            modifiers: ModifiersState::empty(),
            cursor_pos: (0, 0),
        }
    }

    fn begin_capture(&mut self, event_loop: &ActiveEventLoop) {
        if self.overlay.is_some() {
            return;
        }
        let captured = match capture::capture_screen() {
            Ok(c) => c,
            Err(err) => {
                show_error(&err.to_string());
                return;
            }
        };
        let attrs = Window::default_attributes()
            .with_title("Printerino")
            .with_decorations(false)
            .with_window_level(WindowLevel::AlwaysOnTop)
            .with_fullscreen(Some(Fullscreen::Borderless(None)));
        let window = match event_loop.create_window(attrs) {
            Ok(w) => Arc::new(w),
            Err(err) => {
                show_error(&format!("Could not open capture overlay: {err}"));
                return;
            }
        };
        let dpi = (window.scale_factor() * 96.0).round() as u32;
        let screen = match Screen::new(captured.image, captured.pointer, dpi) {
            Ok(s) => s,
            Err(err) => {
                show_error(&err.to_string());
                return;
            }
        };
        let context = match softbuffer::Context::new(window.clone()) {
            Ok(c) => c,
            Err(err) => {
                show_error(&format!("Could not create drawing context: {err}"));
                return;
            }
        };
        let surface = match softbuffer::Surface::new(&context, window.clone()) {
            Ok(s) => s,
            Err(err) => {
                show_error(&format!("Could not create drawing surface: {err}"));
                return;
            }
        };
        window.set_cursor(CursorIcon::Crosshair);
        window.request_redraw();
        self.overlay = Some(Overlay {
            window,
            surface,
            screen,
        });
    }

    fn end_capture(&mut self) {
        self.overlay = None;
    }

    fn perform_export(&mut self, action: ExportAction) {
        let Some(ov) = self.overlay.as_ref() else {
            return;
        };
        let crop = match ov.screen.crop() {
            Ok(Some(c)) => c,
            Ok(None) => return,
            Err(err) => {
                show_error(&err.to_string());
                return;
            }
        };
        ov.window.set_visible(false);
        let (w, h, pixels) = crop;
        match export::export(action == ExportAction::Copy, w, h, pixels) {
            Ok(true) => self.end_capture(),
            Ok(false) => {
                if let Some(ov) = self.overlay.as_ref() {
                    ov.window.set_visible(true);
                    ov.window.focus_window();
                }
            }
            Err(err) => {
                show_error(&err.to_string());
                if let Some(ov) = self.overlay.as_ref() {
                    ov.window.set_visible(true);
                    ov.window.focus_window();
                }
            }
        }
    }
}

impl ApplicationHandler<AppEvent> for App {
    fn resumed(&mut self, event_loop: &ActiveEventLoop) {
        if self._tray.is_none() {
            match tray::start_tray(self.proxy.clone()) {
                Ok(t) => self._tray = Some(t),
                Err(err) => {
                    show_error(&format!(
                        "Could not create the Printerino tray icon: {err}"
                    ));
                    // Still allow an immediate capture when no tray host is available.
                    self.begin_capture(event_loop);
                }
            }
        }
    }

    fn user_event(&mut self, event_loop: &ActiveEventLoop, event: AppEvent) {
        match event {
            AppEvent::Capture => self.begin_capture(event_loop),
            AppEvent::Quit => {
                self.end_capture();
                event_loop.exit();
            }
        }
    }

    fn window_event(&mut self, _event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        let is_current = self.overlay.as_ref().is_some_and(|ov| ov.window.id() == id);
        if !is_current {
            return;
        }
        match event {
            WindowEvent::CloseRequested => self.end_capture(),
            WindowEvent::ModifiersChanged(m) => self.modifiers = m.state(),
            WindowEvent::CursorMoved { position, .. } => {
                let mut redraw = false;
                if let Some(ov) = self.overlay.as_mut() {
                    let (w, h) = (ov.screen.width(), ov.screen.height());
                    let p = (
                        (position.x.round() as i32).clamp(0, w),
                        (position.y.round() as i32).clamp(0, h),
                    );
                    self.cursor_pos = p;
                    redraw = ov.screen.editor.pointer(
                        &ov.screen.fonts,
                        &mut ov.screen.area,
                        w,
                        h,
                        p,
                        PointerEvent::Move,
                        self.modifiers.shift_key(),
                    );
                    ov.window.set_cursor(map_cursor(
                        ov.screen.editor.cursor(ov.screen.area, w, h, p),
                    ));
                    if redraw {
                        ov.window.request_redraw();
                    }
                }
                let _ = redraw;
            }
            WindowEvent::MouseInput {
                state,
                button: MouseButton::Left,
                ..
            } => {
                let pe = match state {
                    ElementState::Pressed => PointerEvent::Down,
                    ElementState::Released => PointerEvent::Up,
                };
                let mut export_action = None;
                if let Some(ov) = self.overlay.as_mut() {
                    let (w, h) = (ov.screen.width(), ov.screen.height());
                    let p = self.cursor_pos;
                    if ov.screen.editor.pointer(
                        &ov.screen.fonts,
                        &mut ov.screen.area,
                        w,
                        h,
                        p,
                        pe,
                        self.modifiers.shift_key(),
                    ) {
                        ov.window.request_redraw();
                    }
                    ov.window.set_cursor(map_cursor(
                        ov.screen.editor.cursor(ov.screen.area, w, h, p),
                    ));
                    if pe == PointerEvent::Up {
                        export_action = ov.screen.editor.export_action.take();
                    }
                }
                if let Some(action) = export_action {
                    self.perform_export(action);
                }
            }
            WindowEvent::KeyboardInput { event, .. } if event.state == ElementState::Pressed => {
                let ctrl = self.modifiers.control_key() || self.modifiers.super_key();
                let shift = self.modifiers.shift_key();
                let mapped = map_key(&event.logical_key);
                let mut export_action = None;
                let mut cancel = false;

                if let Some(ov) = self.overlay.as_mut() {
                    let handled = if let Some(k) = mapped {
                        if ov.screen.editor.key(k, ctrl, shift) {
                            true
                        } else if k == Key::Escape {
                            cancel = true;
                            true
                        } else if ctrl && matches!(k, Key::Char('c') | Key::Char('C')) {
                            export_action = Some(ExportAction::Copy);
                            true
                        } else if ctrl && matches!(k, Key::Char('s') | Key::Char('S')) {
                            export_action = Some(ExportAction::Save);
                            true
                        } else {
                            false
                        }
                    } else {
                        false
                    };
                    if !handled && !ctrl && ov.screen.editor.is_typing() {
                        if let Some(text) = event.text.as_deref() {
                            let mut changed = false;
                            for c in text.chars() {
                                changed |= ov.screen.editor.input(c);
                            }
                            if changed {
                                ov.window.request_redraw();
                            }
                        }
                    } else if handled {
                        ov.window.request_redraw();
                    }
                }

                if cancel {
                    self.end_capture();
                } else if let Some(action) = export_action {
                    self.perform_export(action);
                }
            }
            WindowEvent::RedrawRequested => {
                if let Some(ov) = self.overlay.as_mut() {
                    let size = ov.window.inner_size();
                    let (Some(w), Some(h)) = (NonZeroU32::new(size.width), NonZeroU32::new(size.height)) else {
                        return;
                    };
                    if ov.surface.resize(w, h).is_err() {
                        return;
                    }
                    let Ok(frame) = ov.screen.render() else {
                        return;
                    };
                    let Ok(mut buffer) = ov.surface.buffer_mut() else {
                        return;
                    };
                    frame.write_to_xrgb(&mut buffer);
                    let _ = buffer.present();
                }
            }
            _ => {}
        }
    }
}

fn map_key(key: &WKey) -> Option<Key> {
    match key {
        WKey::Named(NamedKey::Escape) => Some(Key::Escape),
        WKey::Named(NamedKey::Enter) => Some(Key::Return),
        WKey::Named(NamedKey::Tab) => Some(Key::Tab),
        WKey::Named(NamedKey::Backspace) => Some(Key::Backspace),
        WKey::Named(NamedKey::Delete) => Some(Key::Delete),
        WKey::Named(NamedKey::Home) => Some(Key::Home),
        WKey::Named(NamedKey::End) => Some(Key::End),
        WKey::Named(NamedKey::ArrowLeft) => Some(Key::Left),
        WKey::Named(NamedKey::ArrowRight) => Some(Key::Right),
        WKey::Named(NamedKey::ArrowUp) => Some(Key::Up),
        WKey::Named(NamedKey::ArrowDown) => Some(Key::Down),
        WKey::Character(s) => s.chars().next().map(Key::Char),
        _ => None,
    }
}

fn map_cursor(kind: CursorKind) -> CursorIcon {
    match kind {
        CursorKind::Cross => CursorIcon::Crosshair,
        CursorKind::Hand => CursorIcon::Pointer,
        CursorKind::Move => CursorIcon::Move,
        CursorKind::IBeam => CursorIcon::Text,
        CursorKind::Pencil => CursorIcon::Crosshair,
        CursorKind::ResizeEW => CursorIcon::EwResize,
        CursorKind::ResizeNS => CursorIcon::NsResize,
        CursorKind::ResizeNWSE => CursorIcon::NwseResize,
        CursorKind::ResizeNESW => CursorIcon::NeswResize,
    }
}

fn show_error(message: &str) {
    rfd::MessageDialog::new()
        .set_title("Printerino")
        .set_description(message)
        .set_level(rfd::MessageLevel::Error)
        .show();
}

pub fn main() {
    let event_loop = match EventLoop::<AppEvent>::with_user_event().build() {
        Ok(el) => el,
        Err(err) => {
            show_error(&format!("Could not start Printerino: {err}"));
            return;
        }
    };
    event_loop.set_control_flow(ControlFlow::Wait);
    let proxy = event_loop.create_proxy();
    let mut app = App::new(proxy);
    if let Err(err) = event_loop.run_app(&mut app) {
        show_error(&format!("Printerino stopped unexpectedly: {err}"));
    }
}
