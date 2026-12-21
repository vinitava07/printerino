#![forbid(unsafe_code)]

use winit::event_loop::EventLoopProxy;

#[derive(Clone, Copy, Debug)]
pub enum AppEvent {
    Capture,
    Quit,
}

fn load_icon_rgba() -> Result<(u32, u32, Vec<u8>), Box<dyn std::error::Error>> {
    let bytes = include_bytes!("../../assets/ghost.png");
    let img = image::load_from_memory(bytes)?.into_rgba8();
    let (w, h) = img.dimensions();
    Ok((w, h, img.into_raw()))
}

#[cfg(target_os = "linux")]
pub struct TrayHandle {
    _handle: ksni::blocking::Handle<LinuxTray>,
}

#[cfg(target_os = "linux")]
struct LinuxTray {
    proxy: EventLoopProxy<AppEvent>,
    icon: ksni::Icon,
}

#[cfg(target_os = "linux")]
impl ksni::Tray for LinuxTray {
    fn id(&self) -> String {
        "printerino".into()
    }

    fn title(&self) -> String {
        "Printerino".into()
    }

    fn icon_pixmap(&self) -> Vec<ksni::Icon> {
        vec![self.icon.clone()]
    }

    fn activate(&mut self, _x: i32, _y: i32) {
        let _ = self.proxy.send_event(AppEvent::Capture);
    }

    fn menu(&self) -> Vec<ksni::MenuItem<Self>> {
        use ksni::menu::StandardItem;
        vec![
            StandardItem {
                label: "Capture area".into(),
                activate: Box::new(|this: &mut Self| {
                    let _ = this.proxy.send_event(AppEvent::Capture);
                }),
                ..Default::default()
            }
            .into(),
            ksni::MenuItem::Separator,
            StandardItem {
                label: "Quit Printerino".into(),
                activate: Box::new(|this: &mut Self| {
                    let _ = this.proxy.send_event(AppEvent::Quit);
                }),
                ..Default::default()
            }
            .into(),
        ]
    }
}

#[cfg(target_os = "linux")]
pub fn start_tray(proxy: EventLoopProxy<AppEvent>) -> Result<TrayHandle, Box<dyn std::error::Error>> {
    use ksni::blocking::TrayMethods;
    let (w, h, rgba) = load_icon_rgba()?;
    // ksni expects ARGB32 in network byte order (big-endian).
    let mut argb = Vec::with_capacity(rgba.len());
    for px in rgba.chunks_exact(4) {
        argb.push(px[3]);
        argb.push(px[0]);
        argb.push(px[1]);
        argb.push(px[2]);
    }
    let icon = ksni::Icon {
        width: i32::try_from(w)?,
        height: i32::try_from(h)?,
        data: argb,
    };
    let handle = LinuxTray { proxy, icon }.assume_sni_available(true).spawn()?;
    Ok(TrayHandle { _handle: handle })
}

#[cfg(target_os = "macos")]
pub struct TrayHandle {
    _tray: tray_icon::TrayIcon,
    _hotkey_manager: Option<global_hotkey::GlobalHotKeyManager>,
}

#[cfg(target_os = "macos")]
pub fn start_tray(proxy: EventLoopProxy<AppEvent>) -> Result<TrayHandle, Box<dyn std::error::Error>> {
    use global_hotkey::{
        hotkey::{Code, HotKey, Modifiers},
        GlobalHotKeyEvent, GlobalHotKeyManager,
    };
    use tray_icon::{
        menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem},
        Icon, TrayIconBuilder,
    };

    let (w, h, rgba) = load_icon_rgba()?;
    let icon = Icon::from_rgba(rgba, w, h)?;
    let menu = Menu::new();
    let capture_item = MenuItem::new("Capture area", true, None);
    let quit_item = MenuItem::new("Quit Printerino", true, None);
    let capture_id = capture_item.id().clone();
    let quit_id = quit_item.id().clone();
    menu.append(&capture_item)?;
    menu.append(&PredefinedMenuItem::separator())?;
    menu.append(&quit_item)?;

    let tray = TrayIconBuilder::new()
        .with_tooltip("Printerino — Click to capture")
        .with_menu(Box::new(menu))
        .with_icon(icon)
        .build()?;

    let proxy_menu = proxy.clone();
    MenuEvent::set_event_handler(Some(move |event: MenuEvent| {
        if event.id == capture_id {
            let _ = proxy_menu.send_event(AppEvent::Capture);
        } else if event.id == quit_id {
            let _ = proxy_menu.send_event(AppEvent::Quit);
        }
    }));

    // Register Cmd+Shift+6 as a non-conflicting default global capture shortcut on macOS.
    let hotkey_manager = GlobalHotKeyManager::new().ok().and_then(|mgr| {
        let hk = HotKey::new(Some(Modifiers::SUPER | Modifiers::SHIFT), Code::Digit6);
        let hk_id = hk.id();
        if mgr.register(hk).is_ok() {
            let proxy_hk = proxy.clone();
            GlobalHotKeyEvent::set_event_handler(Some(move |ev: GlobalHotKeyEvent| {
                if ev.id == hk_id {
                    let _ = proxy_hk.send_event(AppEvent::Capture);
                }
            }));
            Some(mgr)
        } else {
            None
        }
    });

    Ok(TrayHandle {
        _tray: tray,
        _hotkey_manager: hotkey_manager,
    })
}
