#![forbid(unsafe_code)]

use crate::storage;
use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use std::io;
use tiny_skia::{
    Color, FillRule, LineCap, LineJoin, Mask, Paint, PathBuilder, Pixmap, Rect as SkRect,
    Stroke as SkStroke, Transform,
};

pub const FACES: [&str; 3] = ["Lato", "PT Serif", "Space Mono"];

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub fn width(self) -> i32 {
        (self.right - self.left).max(0)
    }

    pub fn height(self) -> i32 {
        (self.bottom - self.top).max(0)
    }

    pub fn contains(self, x: i32, y: i32) -> bool {
        (self.left..self.right).contains(&x) && (self.top..self.bottom).contains(&y)
    }

    pub fn is_empty(self) -> bool {
        self.left >= self.right || self.top >= self.bottom
    }

    pub fn inflate(self, dx: i32, dy: i32) -> Self {
        Self {
            left: self.left.saturating_sub(dx),
            top: self.top.saturating_sub(dy),
            right: self.right.saturating_add(dx),
            bottom: self.bottom.saturating_add(dy),
        }
    }
}

/// RGBA8 image buffer with validated dimensions.
#[derive(Clone)]
pub struct RgbaImage {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

impl RgbaImage {
    pub fn new(width: usize, height: usize, data: Vec<u8>) -> io::Result<Self> {
        storage::validate(width, height, &data)?;
        Ok(Self {
            width,
            height,
            data,
        })
    }

    #[cfg(test)]
    pub fn filled(width: usize, height: usize, rgba: [u8; 4]) -> io::Result<Self> {
        let len = storage::rgba_len(width, height)?;
        let mut data = storage::buffer(len)?;
        for px in data.chunks_exact_mut(4) {
            px.copy_from_slice(&rgba);
        }
        Ok(Self {
            width,
            height,
            data,
        })
    }

    /// Creates a darkened, softly blurred backdrop for the selection overlay.
    pub fn blurred_backdrop(&self) -> io::Result<Self> {
        let (w, h) = (self.width, self.height);
        let sw = (w / 2).max(1);
        let sh = (h / 2).max(1);
        let mut small = storage::buffer(storage::rgba_len(sw, sh)?)?;
        for y in 0..sh {
            let sy0 = (y * 2).min(h - 1);
            let sy1 = (sy0 + 1).min(h - 1);
            for x in 0..sw {
                let sx0 = (x * 2).min(w - 1);
                let sx1 = (sx0 + 1).min(w - 1);
                let mut sum = [0u32; 3];
                for &(px, py) in &[(sx0, sy0), (sx1, sy0), (sx0, sy1), (sx1, sy1)] {
                    let i = (py * w + px) * 4;
                    sum[0] += u32::from(self.data[i]);
                    sum[1] += u32::from(self.data[i + 1]);
                    sum[2] += u32::from(self.data[i + 2]);
                }
                let dst = (y * sw + x) * 4;
                // Darken by ~45% to match the Windows dimmed backdrop.
                small[dst] = ((sum[0] / 4) * 145 / 255) as u8;
                small[dst + 1] = ((sum[1] / 4) * 145 / 255) as u8;
                small[dst + 2] = ((sum[2] / 4) * 145 / 255) as u8;
                small[dst + 3] = 255;
            }
        }
        let mut out = storage::buffer(storage::rgba_len(w, h)?)?;
        for y in 0..h {
            let sy = (y / 2).min(sh - 1);
            for x in 0..w {
                let sx = (x / 2).min(sw - 1);
                let si = (sy * sw + sx) * 4;
                let oi = (y * w + x) * 4;
                // Blend blurred half-scale sample with a touch of the original.
                for c in 0..3 {
                    let b = u32::from(small[si + c]);
                    let o = u32::from(self.data[oi + c]);
                    out[oi + c] = ((b * 180 + o * 75) / 255) as u8;
                }
                out[oi + 3] = 255;
            }
        }
        Ok(Self {
            width: w,
            height: h,
            data: out,
        })
    }

    pub fn crop_region(&self, r: Rect) -> io::Result<Self> {
        if r.left < 0
            || r.top < 0
            || r.right > self.width as i32
            || r.bottom > self.height as i32
            || r.is_empty()
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Selection outside the captured screen",
            ));
        }
        let w = r.width() as usize;
        let h = r.height() as usize;
        let mut out = storage::buffer(storage::rgba_len(w, h)?)?;
        let row_bytes = w * 4;
        for row in 0..h {
            let src_y = r.top as usize + row;
            let src_off = (src_y * self.width + r.left as usize) * 4;
            let dst_off = row * row_bytes;
            out[dst_off..dst_off + row_bytes]
                .copy_from_slice(&self.data[src_off..src_off + row_bytes]);
        }
        Ok(Self {
            width: w,
            height: h,
            data: out,
        })
    }
}

/// Bundled TrueType fonts loaded directly from static bytes.
pub struct FontSet {
    fonts: [FontRef<'static>; 3],
}

impl FontSet {
    pub fn load() -> io::Result<Self> {
        let lato = FontRef::try_from_slice(include_bytes!("../../fonts/Lato.ttf"))
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidData, "Could not load Lato font"))?;
        let serif = FontRef::try_from_slice(include_bytes!("../../fonts/PTSerif.ttf")).map_err(
            |_| io::Error::new(io::ErrorKind::InvalidData, "Could not load PT Serif font"),
        )?;
        let mono =
            FontRef::try_from_slice(include_bytes!("../../fonts/SpaceMono.ttf")).map_err(|_| {
                io::Error::new(io::ErrorKind::InvalidData, "Could not load Space Mono font")
            })?;
        Ok(Self {
            fonts: [lato, serif, mono],
        })
    }

    pub fn face(&self, index: usize) -> &FontRef<'static> {
        self.fonts.get(index).unwrap_or(&self.fonts[0])
    }

    pub fn line_height(&self, face: usize, size: i32) -> i32 {
        let scaled = self.face(face).as_scaled(PxScale::from(size.max(8) as f32));
        (scaled.height() + scaled.line_gap()).ceil().clamp(1.0, 1024.0) as i32
    }

    pub fn measure_line(&self, face: usize, size: i32, bold: bool, text: &str) -> i32 {
        if text.is_empty() {
            return 0;
        }
        let scaled = self.face(face).as_scaled(PxScale::from(size.max(8) as f32));
        let mut x = 0.0f32;
        let mut prev = None;
        for ch in text.chars() {
            let id = scaled.glyph_id(ch);
            if let Some(p) = prev {
                x += scaled.kern(p, id);
            }
            x += scaled.h_advance(id) + if bold { 0.6 } else { 0.0 };
            prev = Some(id);
        }
        x.ceil() as i32
    }

    pub fn hit_test_line(&self, face: usize, size: i32, bold: bool, line: &str, target_x: i32) -> usize {
        let scaled = self.face(face).as_scaled(PxScale::from(size.max(8) as f32));
        let mut x = 0.0f32;
        let mut prev = None;
        for (i, ch) in line.char_indices() {
            let id = scaled.glyph_id(ch);
            if let Some(p) = prev {
                x += scaled.kern(p, id);
            }
            let adv = scaled.h_advance(id) + if bold { 0.6 } else { 0.0 };
            if (target_x as f32) < x + adv * 0.5 {
                return i;
            }
            x += adv;
            prev = Some(id);
        }
        line.len()
    }
}

/// Converts a Windows-style `0x00BBGGRR` COLORREF into `[r, g, b, 255]`.
pub fn bgr_to_rgba(bgr: u32) -> [u8; 4] {
    [
        (bgr & 0xff) as u8,
        ((bgr >> 8) & 0xff) as u8,
        ((bgr >> 16) & 0xff) as u8,
        255,
    ]
}

fn color_from_bgr(bgr: u32) -> Color {
    let [r, g, b, a] = bgr_to_rgba(bgr);
    Color::from_rgba8(r, g, b, a)
}

fn paint_bgr(bgr: u32) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(color_from_bgr(bgr));
    p.anti_alias = true;
    p
}

/// Software 2D drawing surface backed by `tiny_skia::Pixmap`.
pub struct Canvas {
    pixmap: Pixmap,
}

impl Canvas {
    pub fn from_rgba(img: &RgbaImage) -> io::Result<Self> {
        let w = u32::try_from(img.width)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "Width out of range"))?;
        let h = u32::try_from(img.height)
            .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "Height out of range"))?;
        let mut pixmap = Pixmap::new(w, h)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Invalid surface size"))?;
        pixmap.data_mut().copy_from_slice(&img.data);
        Ok(Self { pixmap })
    }

    pub fn width(&self) -> i32 {
        self.pixmap.width() as i32
    }

    pub fn height(&self) -> i32 {
        self.pixmap.height() as i32
    }

    pub fn into_rgba(self) -> Vec<u8> {
        let mut data = self.pixmap.take();
        // Ensure every exported pixel is fully opaque.
        for px in data.chunks_exact_mut(4) {
            px[3] = 255;
        }
        data
    }

    /// Writes `0x00RRGGBB` pixels into a `softbuffer` destination slice.
    pub fn write_to_xrgb(&self, dst: &mut [u32]) {
        for (out, px) in dst.iter_mut().zip(self.pixmap.data().chunks_exact(4)) {
            *out = (u32::from(px[0]) << 16) | (u32::from(px[1]) << 8) | u32::from(px[2]);
        }
    }

    pub fn blit_opaque(&mut self, src: &RgbaImage, dst_x: i32, dst_y: i32, src_rect: Rect) {
        let (dw, dh) = (self.width(), self.height());
        let data = self.pixmap.data_mut();
        for sy in src_rect.top..src_rect.bottom {
            let dy = dst_y + (sy - src_rect.top);
            if dy < 0 || dy >= dh || sy < 0 || sy >= src.height as i32 {
                continue;
            }
            let sx0 = src_rect.left.max(0);
            let sx1 = src_rect.right.min(src.width as i32);
            let dx0 = dst_x + (sx0 - src_rect.left);
            let clip_l = (-dx0).max(0);
            let start_sx = sx0 + clip_l;
            let start_dx = dx0 + clip_l;
            let avail = (sx1 - start_sx).min(dw - start_dx);
            if avail <= 0 {
                continue;
            }
            let src_off = (sy as usize * src.width + start_sx as usize) * 4;
            let dst_off = (dy as usize * dw as usize + start_dx as usize) * 4;
            let len = avail as usize * 4;
            data[dst_off..dst_off + len].copy_from_slice(&src.data[src_off..src_off + len]);
        }
    }

    pub fn blit_alpha(&mut self, src: &RgbaImage, dst_x: i32, dst_y: i32, clip: Rect) {
        let (dw, dh) = (self.width(), self.height());
        let data = self.pixmap.data_mut();
        for sy in 0..src.height as i32 {
            let dy = dst_y + sy;
            if dy < clip.top || dy >= clip.bottom || dy < 0 || dy >= dh {
                continue;
            }
            for sx in 0..src.width as i32 {
                let dx = dst_x + sx;
                if dx < clip.left || dx >= clip.right || dx < 0 || dx >= dw {
                    continue;
                }
                let si = (sy as usize * src.width + sx as usize) * 4;
                let a = u32::from(src.data[si + 3]);
                if a == 0 {
                    continue;
                }
                let di = (dy as usize * dw as usize + dx as usize) * 4;
                if a == 255 {
                    data[di..di + 4].copy_from_slice(&src.data[si..si + 4]);
                } else {
                    let inv = 255 - a;
                    for c in 0..3 {
                        let s = u32::from(src.data[si + c]);
                        let d = u32::from(data[di + c]);
                        data[di + c] = ((s * a + d * inv) / 255) as u8;
                    }
                    data[di + 3] = 255;
                }
            }
        }
    }

    pub fn make_clip_mask(&self, clip: Rect) -> Option<Mask> {
        let mut mask = Mask::new(self.pixmap.width(), self.pixmap.height())?;
        let l = clip.left.clamp(0, self.width()) as f32;
        let t = clip.top.clamp(0, self.height()) as f32;
        let r = clip.right.clamp(0, self.width()) as f32;
        let b = clip.bottom.clamp(0, self.height()) as f32;
        if let Some(rect) = SkRect::from_ltrb(l, t, r, b) {
            let path = PathBuilder::from_rect(rect);
            mask.fill_path(&path, FillRule::Winding, false, Transform::identity());
        }
        Some(mask)
    }

    pub fn fill_rect(&mut self, r: Rect, bgr: u32, clip: Option<&Mask>) {
        if r.is_empty() {
            return;
        }
        if let Some(rect) =
            SkRect::from_ltrb(r.left as f32, r.top as f32, r.right as f32, r.bottom as f32)
        {
            let paint = paint_bgr(bgr);
            self.pixmap
                .fill_rect(rect, &paint, Transform::identity(), clip);
        }
    }

    pub fn frame_rect(&mut self, r: Rect, bgr: u32, thickness: i32) {
        let t = thickness.max(1);
        self.fill_rect(
            Rect {
                left: r.left,
                top: r.top,
                right: r.right,
                bottom: (r.top + t).min(r.bottom),
            },
            bgr,
            None,
        );
        self.fill_rect(
            Rect {
                left: r.left,
                top: (r.bottom - t).max(r.top),
                right: r.right,
                bottom: r.bottom,
            },
            bgr,
            None,
        );
        self.fill_rect(
            Rect {
                left: r.left,
                top: r.top,
                right: (r.left + t).min(r.right),
                bottom: r.bottom,
            },
            bgr,
            None,
        );
        self.fill_rect(
            Rect {
                left: (r.right - t).max(r.left),
                top: r.top,
                right: r.right,
                bottom: r.bottom,
            },
            bgr,
            None,
        );
    }

    pub fn fill_rounded_rect(&mut self, x: f32, y: f32, w: f32, h: f32, radius: f32, bgr: u32) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        if let Some(path) = rounded_rect_path(x, y, w, h, radius) {
            let paint = paint_bgr(bgr);
            self.pixmap
                .fill_path(&path, &paint, FillRule::Winding, Transform::identity(), None);
        }
    }

    pub fn stroke_rounded_rect(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        radius: f32,
        bgr: u32,
        width: f32,
        clip: Option<&Mask>,
    ) {
        if w <= 0.0 || h <= 0.0 {
            return;
        }
        if let Some(path) = rounded_rect_path(x, y, w, h, radius) {
            let paint = paint_bgr(bgr);
            let stroke = SkStroke {
                width,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..SkStroke::default()
            };
            self.pixmap
                .stroke_path(&path, &paint, &stroke, Transform::identity(), clip);
        }
    }

    pub fn stroke_polyline(
        &mut self,
        points: &[(f32, f32)],
        bgr: u32,
        width: f32,
        clip: Option<&Mask>,
    ) {
        if points.is_empty() {
            return;
        }
        let mut pb = PathBuilder::new();
        pb.move_to(points[0].0, points[0].1);
        if points.len() == 1 {
            pb.line_to(points[0].0 + 0.5, points[0].1);
        } else {
            for &(x, y) in &points[1..] {
                pb.line_to(x, y);
            }
        }
        if let Some(path) = pb.finish() {
            let paint = paint_bgr(bgr);
            let stroke = SkStroke {
                width,
                line_cap: LineCap::Round,
                line_join: LineJoin::Round,
                ..SkStroke::default()
            };
            self.pixmap
                .stroke_path(&path, &paint, &stroke, Transform::identity(), clip);
        }
    }

    pub fn stroke_ellipse(
        &mut self,
        left: f32,
        top: f32,
        right: f32,
        bottom: f32,
        bgr: u32,
        width: f32,
        clip: Option<&Mask>,
    ) {
        let Some(rect) = SkRect::from_ltrb(left, top, right, bottom) else {
            return;
        };
        let Some(path) = PathBuilder::from_oval(rect) else {
            return;
        };
        let paint = paint_bgr(bgr);
        let stroke = SkStroke {
            width,
            line_cap: LineCap::Round,
            line_join: LineJoin::Round,
            ..SkStroke::default()
        };
        self.pixmap
            .stroke_path(&path, &paint, &stroke, Transform::identity(), clip);
    }

    pub fn draw_text_line(
        &mut self,
        fonts: &FontSet,
        face: usize,
        size: i32,
        bold: bool,
        italic: bool,
        underline: bool,
        x: i32,
        y: i32,
        bgr: u32,
        text: &str,
        clip: Rect,
    ) {
        if text.is_empty() {
            return;
        }
        let scale = PxScale::from(size.max(8) as f32);
        let scaled = fonts.face(face).as_scaled(scale);
        let baseline = y as f32 + scaled.ascent();
        let [r, g, b, _] = bgr_to_rgba(bgr);
        let (dw, dh) = (self.width(), self.height());
        let data = self.pixmap.data_mut();
        let mut pen_x = x as f32;
        let mut prev = None;
        let passes: &[f32] = if bold { &[0.0, 0.8] } else { &[0.0] };

        for ch in text.chars() {
            let id = scaled.glyph_id(ch);
            if let Some(p) = prev {
                pen_x += scaled.kern(p, id);
            }
            for &dx_pass in passes {
                let glyph = id.with_scale_and_position(scale, ab_glyph::point(pen_x + dx_pass, baseline));
                if let Some(outlined) = fonts.face(face).outline_glyph(glyph) {
                    let bounds = outlined.px_bounds();
                    let min_x = bounds.min.x.floor() as i32;
                    let min_y = bounds.min.y.floor() as i32;
                    let slant_base = bounds.max.y - bounds.min.y;
                    outlined.draw(|gx, gy, cov| {
                        if cov <= 0.01 {
                            return;
                        }
                        let slant = if italic {
                            ((slant_base - gy as f32) * 0.2).round() as i32
                        } else {
                            0
                        };
                        let px = min_x + gx as i32 + slant;
                        let py = min_y + gy as i32;
                        if px < clip.left || px >= clip.right || py < clip.top || py >= clip.bottom
                            || px < 0 || px >= dw || py < 0 || py >= dh
                        {
                            return;
                        }
                        let a = (cov.clamp(0.0, 1.0) * 255.0).round() as u32;
                        let inv = 255 - a;
                        let di = (py as usize * dw as usize + px as usize) * 4;
                        data[di] = ((u32::from(r) * a + u32::from(data[di]) * inv) / 255) as u8;
                        data[di + 1] =
                            ((u32::from(g) * a + u32::from(data[di + 1]) * inv) / 255) as u8;
                        data[di + 2] =
                            ((u32::from(b) * a + u32::from(data[di + 2]) * inv) / 255) as u8;
                        data[di + 3] = 255;
                    });
                }
            }
            pen_x += scaled.h_advance(id) + if bold { 0.6 } else { 0.0 };
            prev = Some(id);
        }

        if underline {
            let uy = (baseline + (size as f32 * 0.1).max(1.0)).round() as i32;
            let thick = (size / 16).max(1);
            let urect = Rect {
                left: x.max(clip.left),
                top: uy.max(clip.top),
                right: (pen_x.ceil() as i32).min(clip.right),
                bottom: (uy + thick).min(clip.bottom),
            };
            self.fill_rect(urect, bgr, None);
        }
    }
}

fn rounded_rect_path(x: f32, y: f32, w: f32, h: f32, radius: f32) -> Option<tiny_skia::Path> {
    let r = radius.min(w * 0.5).min(h * 0.5).max(0.0);
    if r <= 0.0 {
        return SkRect::from_xywh(x, y, w, h).map(PathBuilder::from_rect);
    }
    let k = r * 0.552_284_8;
    let x2 = x + w;
    let y2 = y + h;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x2 - r, y);
    pb.cubic_to(x2 - r + k, y, x2, y + r - k, x2, y + r);
    pb.line_to(x2, y2 - r);
    pb.cubic_to(x2, y2 - r + k, x2 - r + k, y2, x2 - r, y2);
    pb.line_to(x + r, y2);
    pb.cubic_to(x + r - k, y2, x, y2 - r + k, x, y2 - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}
