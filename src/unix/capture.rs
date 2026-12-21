#![forbid(unsafe_code)]

use crate::portable::canvas::RgbaImage;
use crate::portable::CapturedPointer;
use crate::storage;

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

pub struct CapturedScreen {
    pub image: RgbaImage,
    pub pointer: Option<CapturedPointer>,
}

#[cfg(target_os = "linux")]
pub fn capture_screen() -> Result<CapturedScreen> {
    // Prefer XDG Desktop Portal on Wayland; use X11 directly on X11 sessions.
    let wayland = std::env::var_os("WAYLAND_DISPLAY").is_some();
    if wayland {
        return capture_wayland_portal();
    }
    match capture_x11() {
        Ok(screen) => Ok(screen),
        Err(x11_err) => capture_wayland_portal().map_err(|portal_err| {
            format!("Could not capture the screen (X11: {x11_err}; Portal: {portal_err})").into()
        }),
    }
}

#[cfg(target_os = "linux")]
fn capture_wayland_portal() -> Result<CapturedScreen> {
    let uri = pollster::block_on(async {
        let response = ashpd::desktop::screenshot::Screenshot::request()
            .interactive(false)
            .modal(true)
            .send()
            .await?
            .response()?;
        Ok::<_, ashpd::Error>(response.uri().clone())
    })?;
    let path = uri
        .to_file_path()
        .map_err(|_| "Portal returned a non-file screenshot URI")?;
    let bytes = std::fs::read(&path)?;
    let decoded = image::load_from_memory(&bytes)?.into_rgba8();
    let (w, h) = (decoded.width() as usize, decoded.height() as usize);
    let image = RgbaImage::new(w, h, decoded.into_raw())?;
    Ok(CapturedScreen {
        image,
        pointer: None,
    })
}

#[cfg(target_os = "linux")]
fn capture_x11() -> Result<CapturedScreen> {
    use x11rb::connection::Connection;
    use x11rb::protocol::xfixes;
    use x11rb::protocol::xproto::{ConnectionExt, ImageFormat};

    let (conn, screen_num) = x11rb::connect(None)?;
    let screen = &conn.setup().roots[screen_num];
    let width = usize::from(screen.width_in_pixels);
    let height = usize::from(screen.height_in_pixels);
    storage::rgba_len(width, height)?;

    let reply = conn
        .get_image(
            ImageFormat::Z_PIXMAP,
            screen.root,
            0,
            0,
            screen.width_in_pixels,
            screen.height_in_pixels,
            !0,
        )?
        .reply()?;

    let mut rgba = storage::buffer(storage::rgba_len(width, height)?)?;
    // Standard 24/32-bit X11 ZPixmap is BGRX in little-endian byte order.
    if reply.data.len() < rgba.len() {
        return Err("Unsupported X11 pixel format (expected 32-bit BGRX)".into());
    }
    for (dst, src) in rgba.chunks_exact_mut(4).zip(reply.data.chunks_exact(4)) {
        dst[0] = src[2];
        dst[1] = src[1];
        dst[2] = src[0];
        dst[3] = 255;
    }

    let pointer = xfixes::query_version(&conn, 4, 0)
        .ok()
        .and_then(|c| c.reply().ok())
        .and_then(|_| xfixes::get_cursor_image(&conn).ok())
        .and_then(|c| c.reply().ok())
        .and_then(|cur| {
            let cw = usize::from(cur.width);
            let ch = usize::from(cur.height);
            let mut data = storage::buffer(storage::rgba_len(cw, ch).ok()?).ok()?;
            for (dst, &argb) in data.chunks_exact_mut(4).zip(cur.cursor_image.iter()) {
                let a = ((argb >> 24) & 0xff) as u8;
                let r = ((argb >> 16) & 0xff) as u8;
                let g = ((argb >> 8) & 0xff) as u8;
                let b = (argb & 0xff) as u8;
                // Un-premultiply if needed, keeping bounds safe.
                if a > 0 && a < 255 {
                    let a32 = u32::from(a);
                    dst[0] = ((u32::from(r) * 255) / a32).min(255) as u8;
                    dst[1] = ((u32::from(g) * 255) / a32).min(255) as u8;
                    dst[2] = ((u32::from(b) * 255) / a32).min(255) as u8;
                } else {
                    dst[0] = r;
                    dst[1] = g;
                    dst[2] = b;
                }
                dst[3] = a;
            }
            let image = RgbaImage::new(cw, ch, data).ok()?;
            Some(CapturedPointer {
                image,
                left: i32::from(cur.x).saturating_sub(i32::from(cur.xhot)),
                top: i32::from(cur.y).saturating_sub(i32::from(cur.yhot)),
            })
        });

    Ok(CapturedScreen {
        image: RgbaImage::new(width, height, rgba)?,
        pointer,
    })
}

#[cfg(target_os = "macos")]
pub fn capture_screen() -> Result<CapturedScreen> {
    let monitors = xcap::Monitor::all()?;
    let primary = monitors
        .iter()
        .find(|m| m.is_primary().unwrap_or(false))
        .or_else(|| monitors.first())
        .ok_or("No display available to capture")?;
    let raw = primary.capture_image()?;
    let width = raw.width() as usize;
    let height = raw.height() as usize;
    storage::rgba_len(width, height)?;
    let image = RgbaImage::new(width, height, raw.into_raw())?;
    Ok(CapturedScreen {
        image,
        pointer: None,
    })
}
