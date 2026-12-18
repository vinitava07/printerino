#![windows_subsystem = "windows"]

use std::{borrow::Cow, cell::RefCell, mem::{size_of, zeroed}, ptr::null_mut};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::LibraryLoader::GetModuleHandleW,
    UI::{HiDpi::*, Input::KeyboardAndMouse::*, WindowsAndMessaging::*},
};

mod storage;
mod resize;
mod startup;
mod tray;
mod editor;
mod lettering;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

#[derive(Clone, Copy, Default)]
struct Area {
    start: (i32, i32),
    end: (i32, i32),
    dragging: bool,
}

impl Area {
    fn bounds(self) -> RECT {
        let ((x, y), (u, v)) = (self.start, self.end);
        RECT { left: x.min(u), top: y.min(v), right: x.max(u), bottom: y.max(v) }
    }
}

struct Layer {
    dc: HDC,
    bitmap: HBITMAP,
    previous: HGDIOBJ,
}

struct Screen {
    pointer: Option<CapturedPointer>,
    frame: Layer,
    pencil: Pencil,
    original: Layer,
    background: Layer,
    width: i32,
    height: i32,
    editor: editor::Editor,
    area: Area,
}

impl Drop for Layer {
    fn drop(&mut self) {
        // SAFETY: Each layer owns one memory DC and bitmap on the UI thread.
        // The original selection is borrowed. Destroying the DC also deselects
        // the bitmap if restoring the selection failed.
        unsafe {
            if !self.previous.is_null() { SelectObject(self.dc, self.previous); }
            if !self.dc.is_null() { DeleteDC(self.dc); }
            if !self.bitmap.is_null() { DeleteObject(self.bitmap); }
        }
    }
}

impl Layer {
    unsafe fn new(source: HDC, w: i32, h: i32) -> Result<Self> {
        // SAFETY: The caller lends a live source DC. Drop covers partial initialization.
        storage::rgba_len(w.try_into()?,h.try_into()?)?;
        let mut layer = Self {dc:CreateCompatibleDC(source),bitmap:null_mut(),previous:null_mut()};
        if layer.dc.is_null() {return Err("Could not create a drawing context".into());}
        layer.bitmap=CreateCompatibleBitmap(source,w,h);
        if layer.bitmap.is_null() {return Err("Could not allocate a bitmap".into());}
        layer.previous=SelectObject(layer.dc,layer.bitmap);
        if layer.previous.is_null() { return Err("Could not prepare the image".into()); }
        Ok(layer)
    }

    unsafe fn blurred(&self, w: i32, h: i32) -> Result<Self> {
        // SAFETY: All three layers are owned, distinct and have validated dimensions.
        // Filter once at two scales before selection starts.
        let (sw, sh) = ((w / 2).max(1), (h / 2).max(1));
        let small = Self::new(self.dc, sw, sh)?;
        let result = Self::new(self.dc, w, h)?;
        let blend = BLENDFUNCTION {
            BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: 175, AlphaFormat: 0,
        };
        for dc in [small.dc, result.dc] {
            SetStretchBltMode(dc, HALFTONE);
            SetBrushOrgEx(dc, 0, 0, null_mut());
        }
        if StretchBlt(small.dc, 0, 0, sw, sh, self.dc, 0, 0, w, h, SRCCOPY) == 0
            || PatBlt(result.dc, 0, 0, sw, sh, BLACKNESS) == 0
            || AlphaBlend(result.dc, 0, 0, sw, sh, small.dc, 0, 0, sw, sh, blend) == 0
            || BitBlt(small.dc, 0, 0, sw, sh, result.dc, 0, 0, SRCCOPY) == 0
            || StretchBlt(result.dc, 0, 0, w, h, small.dc, 0, 0, sw, sh, SRCCOPY) == 0
            || AlphaBlend(result.dc, 0, 0, w, h, self.dc, 0, 0, w, h,
                BLENDFUNCTION { SourceConstantAlpha: 155, ..blend }) == 0
        {
            return Err("Could not blur the screen".into());
        }
        Ok(result)
    }
}

struct Pencil(HCURSOR);

impl Pencil {
    unsafe fn new() -> Result<Self> {
        // SAFETY: Each mask contains exactly 32 rows of four initialized bytes.
        // 32 px AND and XOR masks. The tip at (2, 28) is the hotspot.
        let mut and = [0xffu8; 128];
        let mut xor = [0u8; 128];
        for y in 0..32i32 {
            for x in 0..32i32 {
                let along = x - y + 26;
                let across = (x + y - 30).abs();
                let radius = (along / 2).min(6);
                if !(0..=48).contains(&along) || across > radius { continue; }
                let i = (y * 4 + x / 8) as usize;
                let bit = 0x80 >> (x % 8);
                and[i] &= !bit;
                if across < radius - 1 && (5..47).contains(&along)
                    && !matches!(along, 12..=13 | 39..=41) {
                    xor[i] |= bit;
                }
            }
        }
        let handle = CreateCursor(null_mut(), 2, 28, 32, 32,
            and.as_ptr().cast(), xor.as_ptr().cast());
        if handle.is_null() { return Err(std::io::Error::last_os_error().into()); }
        Ok(Self(handle))
    }
}

impl Drop for Pencil {
    // SAFETY: Only the nonshared cursor returned by CreateCursor is owned here.
    fn drop(&mut self) { unsafe { DestroyCursor(self.0); } }
}

struct CapturedPointer {
    icon: HICON,
    left: i32,
    top: i32,
}

impl CapturedPointer {
    unsafe fn capture(origin_x: i32, origin_y: i32) -> Option<Self> {
        // SAFETY: CURSORINFO is a plain output record with its size set before use.
        let mut cursor: CURSORINFO = zeroed();
        cursor.cbSize = size_of::<CURSORINFO>() as u32;
        if GetCursorInfo(&mut cursor) == 0 || cursor.flags != CURSOR_SHOWING {
            return None;
        }
        Self::snapshot(cursor.hCursor, cursor.ptScreenPos.x.checked_sub(origin_x)?, cursor.ptScreenPos.y.checked_sub(origin_y)?)
    }

    unsafe fn snapshot(handle: HCURSOR, x: i32, y: i32) -> Option<Self> {
        // SAFETY: Copy the borrowed cursor. GetIconInfo returns owned bitmap copies.
        let icon = CopyIcon(handle);
        if icon.is_null() { return None; }
        let mut info = zeroed();
        if GetIconInfo(icon, &mut info) == 0 {
            DestroyIcon(icon);
            return None;
        }
        DeleteObject(info.hbmMask);
        if !info.hbmColor.is_null() { DeleteObject(info.hbmColor); }
        let mut copy = Self { icon, left:0, top:0 };
        copy.left=x.checked_sub(info.xHotspot.try_into().ok()?)?;
        copy.top=y.checked_sub(info.yHotspot.try_into().ok()?)?;
        Some(copy)
    }
}

impl Drop for CapturedPointer {
    // SAFETY: This handle is a uniquely owned CopyIcon result.
    fn drop(&mut self) { unsafe { DestroyIcon(self.icon); } }
}

impl Screen {
    unsafe fn overlay(&self, dc: HDC, r: RECT, preview: bool) -> bool {
        // SAFETY: The destination is borrowed for this paint. Crop bounds are screen-relative.
        let offset = if preview { (0,0) } else { (-r.left,-r.top) };
        if self.editor.show_pointer {
            if let Some(p) = &self.pointer {
                let saved = SaveDC(dc);
                if saved == 0 {return false;}
                let clipped=IntersectClipRect(dc, r.left+offset.0, r.top+offset.1, r.right+offset.0, r.bottom+offset.1)!=0;
                let drawn=clipped && DrawIconEx(dc, p.left.saturating_add(offset.0), p.top.saturating_add(offset.1), p.icon, 0, 0, 0, null_mut(), DI_NORMAL)!=0;
                if RestoreDC(dc,saved)==0 || !drawn {return false;}
            }
        }
        self.editor.render(dc, r, offset, preview)
    }

    unsafe fn capture(x: i32, y: i32, width: i32, height: i32) -> Result<Self> {
        // SAFETY: Reject invalid virtual screens before allocating layers or copying pixels.
        storage::rgba_len(width.try_into()?,height.try_into()?)?;
        let pointer = CapturedPointer::capture(x,y);
        let desktop = GetDC(null_mut());
        if desktop.is_null() { return Err("Display unavailable".into()); }
        let original = Layer::new(desktop, width, height);
        let ok = original.as_ref().is_ok_and(|layer|
            BitBlt(layer.dc, 0, 0, width, height, desktop, x, y, SRCCOPY | CAPTUREBLT) != 0);
        ReleaseDC(null_mut(), desktop);
        if !ok { return Err("Could not capture the screen".into()); }
        let original = original?;
        let background = original.blurred(width, height)?;
        let frame = Layer::new(original.dc, width, height)?;
        Ok(Self { pointer, frame, pencil: Pencil::new()?, original, background, width, height,
            editor: editor::Editor::with_dpi(GetDpiForSystem()), area: Area::default() })
    }

    unsafe fn present(&self, target: HDC, rect: RECT) {
        // SAFETY: Only copy a nonempty, validated region of the owned frame.
        if target.is_null() || rect.left<0 || rect.top<0 || rect.right>self.width ||
            rect.bottom>self.height || rect.left>=rect.right || rect.top>=rect.bottom { return; }
        let dc = self.frame.dc;
        let saved = SaveDC(dc);
        if saved==0 {return;}
        IntersectClipRect(dc, rect.left, rect.top, rect.right, rect.bottom);
        self.paint(dc);
        RestoreDC(dc, saved);
        BitBlt(target, rect.left, rect.top, rect.right - rect.left, rect.bottom - rect.top,
            dc, rect.left, rect.top, SRCCOPY);
    }

    unsafe fn cursor_at(&self, p: (i32, i32)) {
        // SAFETY: The screen keeps its pencil alive until the cursor is reset.
        SetCursor(self.editor.cursor(self.area, self.width, self.height, p, self.pencil.0));
    }

    unsafe fn paint(&self, target: HDC) {
        let r = self.area.bounds();
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        // SAFETY: Use the borrowed target only within the saved drawing state.
        let saved = SaveDC(target);
        if saved==0 {return;}
        if w > 0 && h > 0 {
            BitBlt(target, r.left, r.top, w, h, self.original.dc, r.left, r.top, SRCCOPY);
            self.overlay(target, r, true);
            ExcludeClipRect(target, r.left, r.top, r.right, r.bottom);
        }
        BitBlt(target, 0, 0, self.width, self.height, self.background.dc, 0, 0, SRCCOPY);
        let label = if w > 0 && h > 0 {
            let mut border = r;
            InflateRect(&mut border, 1, 1);
            // SAFETY: Only the preview DC receives these bounded outlines. Its
            // clip excludes the crop interior and all guides are stack values.
            let guides = resize::guides(r, self.editor.dpi()).filter(|_| !self.area.dragging);
            for outline in std::iter::once(border).chain(guides) {
                FrameRect(target, &outline, GetStockObject(WHITE_BRUSH) as HBRUSH);
            }
            let mouse = if !self.editor.show_pointer { "OFF" } else if self.pointer.is_none() { "unavailable" } else { "ON" };
            if let Some(hint) = self.editor.hint() {
                format!("  {hint}    |    Mouse {mouse}    |    {w} × {h} px  ")
            } else {
                format!("  {w} × {h} px    |    Mouse {mouse}    |    Ctrl+C  Copy    Ctrl+S  Save    Esc  Cancel  ")
            }
        } else {
            "  Drag to select an area    |    Esc  Cancel  ".to_owned()
        };
        let text: Vec<u16> = label.encode_utf16().collect();
        let font = lettering::Style::ui_font();
        let previous = SelectObject(target,font);
        SetBkMode(target,TRANSPARENT as i32);
        SetTextColor(target,0xf6eee6);
        let x = 16 - GetSystemMetrics(SM_XVIRTUALSCREEN);
        let y = 16 - GetSystemMetrics(SM_YVIRTUALSCREEN);
        let mut size = zeroed();
        GetTextExtentPoint32W(target, text.as_ptr(), text.len() as i32, &mut size);
        let overlaps = w > 0 && h > 0 && r.left < x + size.cx + 12 && r.right > x
            && r.top < y + size.cy + 12 && r.bottom > y;
        let top = if overlaps { r.bottom + 8 } else { y };
        editor::rounded(target,x,top,size.cx+12,size.cy+12,9,0x261c16);
        TextOutW(target, x+6, top+6, text.as_ptr(), text.len() as i32);
        SelectObject(target,previous);
        DeleteObject(font);
        RestoreDC(target, saved);
        if w > 0 && h > 0 && !self.area.dragging {
            self.editor.toolbar(target, r, self.width, self.height);
        }
    }

    unsafe fn crop(&self) -> Result<Option<(usize, usize, Vec<u8>)>> {
        let r = self.area.bounds();
        if r.left<0 || r.top<0 || r.right>self.width || r.bottom>self.height {
            return Err("Selection outside the captured screen".into());
        }
        let (w,h) = (r.right-r.left,r.bottom-r.top);
        if self.area.dragging || w == 0 || h == 0 { return Ok(None); }
        let (width,height)=(usize::try_from(w)?,usize::try_from(h)?);
        let mut data=storage::buffer(storage::rgba_len(width,height)?)?;
        // SAFETY: A 32-bit BI_RGB row is exactly width * 4 bytes and DWORD aligned
        // in length. The zeroed header requests top-down rows and no palette.
        let mut info: BITMAPINFO = zeroed();
        info.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
        info.bmiHeader.biWidth = w;
        info.bmiHeader.biHeight = -h;
        info.bmiHeader.biPlanes = 1;
        info.bmiHeader.biBitCount = 32;
        let mut layer=Layer::new(self.original.dc,w,h)?;
        if BitBlt(layer.dc,0,0,w,h,self.original.dc,r.left,r.top,SRCCOPY)==0 {
            return Err("Could not copy the selection".into());
        }
        if !self.overlay(layer.dc,r,false) {return Err("Could not render all annotations. Nothing was exported.".into());}
        // SAFETY: GetDIBits requires the bitmap to be deselected. The buffer
        // above covers exactly the requested rows and lives through the call.
        if SelectObject(layer.dc,layer.previous)!=layer.bitmap {
            return Err("Could not detach the selection".into());
        }
        layer.previous=null_mut();
        if GetDIBits(layer.dc,layer.bitmap,0,u32::try_from(h)?,data.as_mut_ptr().cast(),
            &mut info,DIB_RGB_COLORS)!=h { return Err("Could not crop the image".into()); }
        for pixel in data.as_chunks_mut::<4>().0 {
            pixel.swap(0, 2);
            pixel[3] = 255;
        }
        Ok(Some((width,height,data)))
    }
}

thread_local! {
    static CALLBACK_FAILED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static SCREEN: RefCell<Option<Screen>> = const { RefCell::new(None) };
}

unsafe extern "system" fn window(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    // SAFETY: Windows supplies the callback arguments. No references are retained
    // across dispatch. Refuse nested borrows and contain panics at the ABI boundary.
    let outcome = std::panic::catch_unwind(|| {
    match msg {
        WM_ERASEBKGND => return 1,
        WM_SETCURSOR if lp as u16 == HTCLIENT as u16 => {
            let mut p = zeroed();
            if GetCursorPos(&mut p) != 0 && ScreenToClient(hwnd, &mut p) != 0 {
                SCREEN.with(|state| {
                    if let Ok(state)=state.try_borrow() {if let Some(s)=state.as_ref() { s.cursor_at((p.x, p.y)); }}
                });
                return 1;
            }
            return DefWindowProcW(hwnd, msg, wp, lp);
        }
        WM_CHAR => {
            if let Some(c) = char::from_u32(wp as u32) {
                SCREEN.with(|state| {
                    let Ok(mut state)=state.try_borrow_mut() else {return};
                    if let Some(s) = state.as_mut() {
                        if s.editor.input(c) { InvalidateRect(hwnd, &s.area.bounds(), 0); }
                    }
                });
            }
        }
        WM_PAINT => {
            let mut paint = zeroed();
            let dc = BeginPaint(hwnd, &mut paint);
            // Finish the paint transaction even if the renderer panics.
            let painted=std::panic::catch_unwind(|| SCREEN.with(|state| {
                if let Ok(state)=state.try_borrow() {
                    if let Some(s)=state.as_ref() { s.present(dc,paint.rcPaint); }
                }
            }));
            EndPaint(hwnd,&paint);
            if let Err(payload)=painted {std::panic::resume_unwind(payload);}
        }
        WM_CAPTURECHANGED => {
            SCREEN.with(|state| {
                if let Ok(mut state)=state.try_borrow_mut() {
                    if let Some(s)=state.as_mut() {
                        s.editor.release_drag(&mut s.area);
                    }
                }
            });
        }
        WM_LBUTTONDOWN | WM_MOUSEMOVE | WM_LBUTTONUP => {
            if msg == WM_LBUTTONDOWN { SetCapture(hwnd); }
            SCREEN.with(|state| {
                let Ok(mut state)=state.try_borrow_mut() else {return};
                let Some(s) = state.as_mut() else { return };
                let p = ((lp as i16 as i32).clamp(0, s.width),
                         ((lp >> 16) as i16 as i32).clamp(0, s.height));
                let drawing = s.editor.drawing();
                if s.editor.pointer(&mut s.area, s.width, s.height, p, msg) {
                    if drawing || s.editor.drawing() {
                        InvalidateRect(hwnd, &s.area.bounds(), 0);
                    } else {
                        InvalidateRect(hwnd, null_mut(), 0);
                    }
                }
                s.cursor_at(p);
            });
            if msg == WM_LBUTTONUP { ReleaseCapture(); }
        }
        WM_CLOSE => { PostMessageW(hwnd,tray::END,0,0); }
        WM_TIMER if wp==1 => {
            KillTimer(hwnd,1);
            PostMessageW(hwnd,tray::CAPTURE,0,0);
        }
        tray::EVENT => match lp as u32 {
            WM_LBUTTONUP => { SetTimer(hwnd,1,200,None); }
            WM_RBUTTONUP => { PostMessageW(hwnd,WM_APP+4,0,0); }
            _ => {}
        },
        WM_DESTROY => PostQuitMessage(0),
        id if id>=0xc000 && id==tray::restart_message() => {PostMessageW(hwnd,WM_APP+5,0,0);}
        _ => return DefWindowProcW(hwnd, msg, wp, lp),
    }
    0
    });
    outcome.unwrap_or_else(|_| {
        CALLBACK_FAILED.set(true);
        0
    })
}

fn encode_image(extension: &str, width: usize, height: usize, pixels: &[u8]) -> Result<Vec<u8>> {
    use image::{ImageFormat, ExtendedColorType, codecs::jpeg::JpegEncoder};
    storage::validate(width,height,pixels)?;
    let (w,h)=(u32::try_from(width)?,u32::try_from(height)?);
    let mut out = std::io::Cursor::new(Vec::new());
    match extension.to_ascii_lowercase().as_str() {
        "jpg" | "jpeg" => {
            let mut rgb = storage::buffer(pixels.len()/4*3)?;
            for (dest,src) in rgb.as_chunks_mut::<3>().0.iter_mut().zip(pixels.as_chunks::<4>().0) {dest.copy_from_slice(&src[..3]);}
            JpegEncoder::new_with_quality(&mut out, 98).encode(&rgb,w,h,ExtendedColorType::Rgb8)?;
        }
        ext => {
            let format = match ext {
                "png" => ImageFormat::Png,
                "bmp" => ImageFormat::Bmp,
                "tif" | "tiff" => ImageFormat::Tiff,
                _ => return Err("Choose a PNG, JPEG, BMP or TIFF file extension.".into()),
            };
            image::write_buffer_with_format(&mut out,pixels,w,h,ExtendedColorType::Rgba8,format)?;
        }
    }
    Ok(out.into_inner())
}

fn clipboard_image(width:usize,height:usize,pixels:Vec<u8>) -> arboard::ImageData<'static> {
    arboard::ImageData { width, height, bytes:Cow::Owned(pixels) }
}

#[test]
fn clipboard_pixels_at_original_size() -> Result<()> {
    use image::ImageEncoder;
    let (w,h)=(1921,1080);
    let pixels:Vec<u8>=(0..w*h).flat_map(|i| [i as u8,(i/11) as u8,(i%2*255) as u8,255]).collect();
    let data=clipboard_image(w,h,pixels.clone());
    let mut png=Vec::new();
    image::codecs::png::PngEncoder::new(&mut png).write_image(
        &data.bytes,data.width as u32,data.height as u32,image::ExtendedColorType::Rgba8)?;
    let decoded=image::load_from_memory(&png)?.into_rgba8();
    assert_eq!(decoded.dimensions(),(w as u32,h as u32));
    assert!(decoded.as_raw()==&pixels);
    Ok(())
}

fn export(copy: bool, width: usize, height: usize, pixels: Vec<u8>) -> Result<bool> {
    storage::validate(width,height,&pixels)?;
    if copy {
        arboard::Clipboard::new()?.set_image(clipboard_image(width,height,pixels))?;
    } else {
        let Some(path) = rfd::FileDialog::new()
            .set_title("Save screenshot")
            .add_filter("PNG — Lossless", &["png"])
            .add_filter("JPEG — High quality", &["jpg", "jpeg"])
            .add_filter("BMP — Bitmap", &["bmp"])
            .add_filter("TIFF — Lossless", &["tiff","tif"])
            .set_file_name("screenshot").save_file() else { return Ok(false) };
        let extension = path.extension().and_then(|e| e.to_str()).unwrap_or("png");
        let buffer = encode_image(extension,width,height,&pixels)?;
        storage::save(&path,&buffer)?;
    }
    Ok(true)
}

#[test]
fn file_formats_match_extensions() -> Result<()> {
    let pixels:Vec<u8> = (0..127*83).flat_map(|i| [i as u8,(i/7) as u8,(i%2*255) as u8,255]).collect();
    for ext in ["png","JPG","jpeg","bmp","tiff","tif"] {
        let data=encode_image(ext,127,83,&pixels)?;
        let format=image::guess_format(&data)?;
        assert_eq!(Some(format),image::ImageFormat::from_extension(ext));
        let decoded=image::load_from_memory(&data)?.into_rgba8();
        assert_eq!(decoded.dimensions(),(127,83));
        if format!=image::ImageFormat::Jpeg { assert_eq!(decoded.as_raw(),&pixels); }
    }
    assert!(encode_image("exe",127,83,&pixels).is_err());
    Ok(())
}
unsafe fn begin_capture(hwnd:HWND)->Result<()> {
    // SAFETY: The message loop owns this HWND and runs on its creating thread.
    let x=GetSystemMetrics(SM_XVIRTUALSCREEN);
    let y=GetSystemMetrics(SM_YVIRTUALSCREEN);
    let w=GetSystemMetrics(SM_CXVIRTUALSCREEN);
    let h=GetSystemMetrics(SM_CYVIRTUALSCREEN);
    let screen=Screen::capture(x,y,w,h)?;
    SCREEN.with(|state| *state.borrow_mut()=Some(screen));
    if SetWindowPos(hwnd,HWND_TOPMOST,x,y,w,h,SWP_SHOWWINDOW)==0 {
        SCREEN.with(|state| state.borrow_mut().take());
        return Err(std::io::Error::last_os_error().into());
    }
    ShowWindow(hwnd,SW_SHOW);
    SetForegroundWindow(hwnd);
    SetFocus(hwnd);
    InvalidateRect(hwnd,null_mut(),0);
    Ok(())
}

unsafe fn end_capture(hwnd:HWND) {
    // SAFETY: Reset the active cursor before dropping the screen that owns it.
    if GetCapture()==hwnd {ReleaseCapture();}
    ShowWindow(hwnd,SW_HIDE);
    SetCursor(LoadCursorW(null_mut(),IDC_ARROW));
    SCREEN.with(|state| state.borrow_mut().take());
}

unsafe fn run() -> Result<()> {
    // SAFETY: The class strings, fonts and window callback outlive message dispatch.
    // WNDCLASSW and MSG contain only nullable pointers and scalar fields.
    SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
    let title:Vec<u16>="Printerino\0".encode_utf16().collect();
    let name:Vec<u16>="Printerino.Tray.1\0".encode_utf16().collect();
    let existing=FindWindowW(name.as_ptr(),null_mut());
    if !existing.is_null() {
        PostMessageW(existing,tray::CAPTURE,0,0);
        return Ok(());
    }
    let _fonts=lettering::Fonts::load()?;
    let mut class:WNDCLASSW=zeroed();
    class.hInstance=GetModuleHandleW(null_mut());
    class.lpszClassName=name.as_ptr();
    class.lpfnWndProc=Some(window);
    class.hCursor=LoadCursorW(null_mut(),IDC_CROSS);
    class.hIcon=tray::icon(class.hInstance,false);
    if RegisterClassW(&class)==0 {return Err(std::io::Error::last_os_error().into());}
    let hwnd=CreateWindowExW(WS_EX_TOOLWINDOW,name.as_ptr(),title.as_ptr(),WS_POPUP,
        0,0,1,1,null_mut(),null_mut(),class.hInstance,null_mut());
    if hwnd.is_null() {return Err(std::io::Error::last_os_error().into());}
    let mut tray=tray::Tray::new(hwnd,class.hInstance)?;
    if let Err(err)=startup::repair() {
        show_error(format!("Could not update Start with Windows. {err}").into());
    }
    if !tray.registered {tray.warn();}
    let mut msg: MSG = zeroed();
    loop {
        match GetMessageW(&mut msg, null_mut(), 0, 0) {
            -1 => return Err(std::io::Error::last_os_error().into()),
            0 => break,
            _ => {}
        }
        if CALLBACK_FAILED.replace(false) {
            end_capture(hwnd);
            show_error("The editor encountered an error. Capture cancelled.".into());
            continue;
        }
        let active=SCREEN.with(|state| state.borrow().is_some());
        if msg.hwnd==hwnd {
            match msg.message {
                WM_HOTKEY | tray::CAPTURE => {
                    if !active {
                        if let Err(e)=begin_capture(hwnd) { show_error(e); }
                    } else {SetForegroundWindow(hwnd);}
                    continue;
                }
                tray::END => {end_capture(hwnd);continue;}
                id if id==WM_APP+4 => {tray.menu();continue;}
                id if id==WM_APP+5 => {tray.restore();continue;}
                _=>{}
            }
        }
        let mut export_key = None;
        if active && msg.hwnd==hwnd && msg.message == WM_KEYDOWN {
            let key = msg.wParam as u16;
            let shift = GetKeyState(VK_SHIFT as i32) < 0;
            let ctrl = GetKeyState(VK_CONTROL as i32) < 0;
            if SCREEN.with(|state| state.borrow_mut().as_mut().is_some_and(|s|s.editor.key(key, ctrl, shift))) {
                SendMessageW(hwnd, WM_SETCURSOR, hwnd as usize, HTCLIENT as isize);
                InvalidateRect(hwnd, null_mut(), 0);
                continue;
            }
            if key == VK_ESCAPE { end_capture(hwnd); continue; }
            if (key == VK_C || key == VK_S) && ctrl {
                export_key = Some(key);
            }
        }
        if export_key.is_none() {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
            if msg.message == WM_LBUTTONUP && msg.hwnd == hwnd {
                export_key = SCREEN.with(|state| state.borrow_mut().as_mut()?.editor.export_key.take());
            }
        }
        if CALLBACK_FAILED.get() {
            end_capture(hwnd);
            CALLBACK_FAILED.set(false);
            show_error("The editor encountered an error. Capture cancelled.".into());
            continue;
        }
        if let Some(key) = export_key {
            let crop = match SCREEN.with(|state| state.borrow().as_ref().map_or(Ok(None),|s|s.crop())) {
                Ok(crop)=>crop,
                Err(err)=>{show_error(err);continue;}
            };
            if let Some((width, height, pixels)) = crop {
                ShowWindow(hwnd, SW_HIDE);
                match export(key == VK_C, width, height, pixels) {
                    Ok(true)=>{end_capture(hwnd);continue;}
                    Ok(false)=>{}
                    Err(err)=>show_error(err),
                }
                ShowWindow(hwnd, SW_SHOW);
                SetForegroundWindow(hwnd);
            }
        }
    }
    end_capture(hwnd);
    drop(tray);
    if IsWindow(hwnd) != 0 { DestroyWindow(hwnd); }
    SCREEN.with(|state| state.borrow_mut().take());
    Ok(())
}

fn show_error(err:Box<dyn std::error::Error>) {
    rfd::MessageDialog::new().set_title("Printerino")
        .set_description(err.to_string()).set_level(rfd::MessageLevel::Error).show();
}

fn main() {
    // SAFETY: The UI thread owns the complete Win32 application lifetime.
    if let Err(err)=unsafe {run()} {show_error(err);}
}

#[test]
fn preview_and_crop_preserve_original_pixels() -> Result<()> {
    // SAFETY: Use only synthetic pixels in owned test layers. Release the reference DC immediately.
    unsafe {
        let desktop = GetDC(null_mut());
        let original = Layer::new(desktop, 120, 120);
        ReleaseDC(null_mut(), desktop);
        let original = original?;
        PatBlt(original.dc, 0, 0, 120, 120, WHITENESS);
        SetPixel(original.dc, 20, 90, 0);
        SetPixel(original.dc, 60, 60, 0x00332211);
        let background = original.blurred(120, 120)?;
        let preview = Layer::new(original.dc, 120, 120)?;
        let mut screen = Screen {
            pointer: CapturedPointer::snapshot(LoadCursorW(null_mut(),IDC_ARROW),52,52),
            frame: Layer::new(original.dc, 120, 120)?, pencil: Pencil::new()?,
            editor: Default::default(), original, background, width: 120, height: 120,
            area: Area { start: (70, 70), end: (50, 50), dragging: true },
        };
        screen.present(preview.dc, RECT { left: 0, top: 0, right: 120, bottom: 120 });
        assert_eq!(GetPixel(preview.dc, 60, 60), 0x00332211);
        assert_eq!(GetPixel(preview.dc, 50, 50), 0xffffff);
        let outside = GetPixel(preview.dc, 20, 90);
        assert!(outside > 0 && outside < 0xffffff);
        screen.area.dragging = false;
        let valid_area=screen.area;
        screen.area.start=(i32::MIN,i32::MAX);
        assert!(screen.crop().is_err());
        screen.area=valid_area;
        let (w, h, pixels) = screen.crop()?.unwrap();
        assert_eq!((w, h), (20, 20));
        assert_eq!(&pixels[840..844], &[17, 34, 51, 255]);
        screen.editor.key(VK_TAB, false, false);
        assert!(!screen.editor.show_pointer);
        screen.editor.key(VK_M, false, false);
        let with_pointer = screen.crop()?.unwrap().2;
        assert_ne!(with_pointer, pixels);
        screen.present(preview.dc, screen.area.bounds());
        for (i, rgba) in with_pointer.as_chunks::<4>().0.iter().enumerate() {
            let rgb = GetPixel(preview.dc,50+(i%20) as i32,50+(i/20) as i32);
            assert_eq!(&rgb.to_le_bytes()[..3], &rgba[..3]);
        }
        screen.editor.key(VK_M, false, false);
        assert_eq!(screen.crop()?.unwrap().2, pixels);
        screen.editor.key(VK_2, false, false);
        screen.editor.pointer(&mut screen.area, 120, 120, (52,60), WM_LBUTTONDOWN);
        screen.editor.pointer(&mut screen.area, 120, 120, (68,60), WM_LBUTTONUP);
        assert_eq!(screen.editor.cursor(screen.area, 120, 120, (60,60), screen.pencil.0), screen.pencil.0);
        screen.present(preview.dc, screen.area.bounds());
        assert_eq!(GetPixel(preview.dc, 60, 60), 0x4040ff);
        let (_, _, marked) = screen.crop()?.unwrap();
        assert_eq!(&marked[840..844], &[255,64,64,255]);
        screen.editor.key(VK_Z, true, false);
        assert_eq!(screen.crop()?.unwrap().2, pixels);
    }
    Ok(())
}

#[test]
fn selection_in_all_directions() {
    for (start, end) in [
        ((2, 3), (9, 7)), ((9, 7), (2, 3)),
        ((2, 7), (9, 3)), ((9, 3), (2, 7)),
    ] {
        let r = Area { start, end, dragging: false }.bounds();
        assert_eq!((r.left, r.top, r.right, r.bottom), (2, 3, 9, 7));
    }
}
