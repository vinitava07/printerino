#![forbid(unsafe_code)]

pub mod canvas;
pub mod editor;
pub mod export;

use canvas::{Canvas, FontSet, Rect, RgbaImage};
use editor::{Area, Editor};
use std::io;

/// Captured mouse pointer bitmap positioned relative to the captured screen.
pub struct CapturedPointer {
    pub image: RgbaImage,
    pub left: i32,
    pub top: i32,
}

/// Complete state of an active screenshot capture session.
pub struct Screen {
    pub original: RgbaImage,
    pub background: RgbaImage,
    pub pointer: Option<CapturedPointer>,
    pub area: Area,
    pub editor: Editor,
    pub fonts: FontSet,
}

impl Screen {
    pub fn new(
        original: RgbaImage,
        pointer: Option<CapturedPointer>,
        dpi: u32,
    ) -> io::Result<Self> {
        let background = original.blurred_backdrop()?;
        let fonts = FontSet::load()?;
        Ok(Self {
            original,
            background,
            pointer,
            area: Area::default(),
            editor: Editor::with_dpi(dpi),
            fonts,
        })
    }

    pub fn width(&self) -> i32 {
        self.original.width as i32
    }

    pub fn height(&self) -> i32 {
        self.original.height as i32
    }

    /// Renders the full overlay (blurred backdrop, sharp crop, annotations, guides, HUD, toolbar).
    pub fn render(&self) -> io::Result<Canvas> {
        let mut canvas = Canvas::from_rgba(&self.background)?;
        let r = self.area.bounds();
        let (w, h) = (r.width(), r.height());
        if w > 0 && h > 0 {
            canvas.blit_opaque(&self.original, r.left, r.top, r);
            if self.editor.show_pointer {
                if let Some(p) = &self.pointer {
                    canvas.blit_alpha(&p.image, p.left, p.top, r);
                }
            }
            self.editor.render(&mut canvas, &self.fonts, r, (0, 0), true);
            for (outline, dark) in editor::guides(r, self.editor.dpi(), self.area.dragging) {
                canvas.frame_rect(outline, if dark { 0x000000 } else { 0xffffff }, 1);
            }
        }
        let label = if w > 0 && h > 0 {
            let mouse = if !self.editor.show_pointer {
                "OFF"
            } else if self.pointer.is_none() {
                "unavailable"
            } else {
                "ON"
            };
            if let Some(hint) = self.editor.hint() {
                format!("  {hint}    |    Mouse {mouse}    |    {w} × {h} px  ")
            } else {
                format!(
                    "  {w} × {h} px    |    Mouse {mouse}    |    Ctrl+C  Copy    Ctrl+S  Save    Esc  Cancel  "
                )
            }
        } else {
            "  Drag to select an area    |    Esc  Cancel  ".to_owned()
        };
        let tw = self.fonts.measure_line(0, 14, false, &label);
        let th = self.fonts.line_height(0, 14);
        let x = 16;
        let y = 16;
        let overlaps = w > 0
            && h > 0
            && r.left < x + tw + 12
            && r.right > x
            && r.top < y + th + 12
            && r.bottom > y;
        let top = if overlaps { r.bottom + 8 } else { y };
        canvas.fill_rounded_rect(
            x as f32,
            top as f32,
            (tw + 12) as f32,
            (th + 12) as f32,
            9.0,
            0x261c16,
        );
        let full = Rect {
            left: 0,
            top: 0,
            right: self.width(),
            bottom: self.height(),
        };
        canvas.draw_text_line(
            &self.fonts,
            0,
            14,
            false,
            false,
            false,
            x + 6,
            top + 6,
            0xf6eee6,
            &label,
            full,
        );
        if w > 0 && h > 0 && !self.area.dragging {
            self.editor
                .draw_toolbar(&mut canvas, &self.fonts, r, self.width(), self.height());
        }
        Ok(canvas)
    }

    /// Exports only the selected rectangle with flattened annotations and optional pointer.
    pub fn crop(&self) -> io::Result<Option<(usize, usize, Vec<u8>)>> {
        let r = self.area.bounds();
        if r.left < 0 || r.top < 0 || r.right > self.width() || r.bottom > self.height() {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "Selection outside the captured screen",
            ));
        }
        if self.area.dragging || r.is_empty() {
            return Ok(None);
        }
        let cropped = self.original.crop_region(r)?;
        let (w, h) = (cropped.width, cropped.height);
        let mut canvas = Canvas::from_rgba(&cropped)?;
        if self.editor.show_pointer {
            if let Some(p) = &self.pointer {
                let clip = Rect {
                    left: 0,
                    top: 0,
                    right: w as i32,
                    bottom: h as i32,
                };
                canvas.blit_alpha(
                    &p.image,
                    p.left.saturating_sub(r.left),
                    p.top.saturating_sub(r.top),
                    clip,
                );
            }
        }
        self.editor
            .render(&mut canvas, &self.fonts, r, (-r.left, -r.top), false);
        Ok(Some((w, h, canvas.into_rgba())))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use editor::{ExportAction, Key, PointerEvent};

    #[test]
    fn portable_crop_annotations_and_undo() -> io::Result<()> {
        let mut orig = RgbaImage::filled(160, 120, [255, 255, 255, 255])?;
        // Distinct pixel inside crop at (60, 60) -> (10, 10) in crop.
        let i = (60 * 160 + 60) * 4;
        orig.data[i..i + 4].copy_from_slice(&[17, 34, 51, 255]);
        let ptr_img = RgbaImage::filled(4, 4, [200, 10, 10, 255])?;
        let ptr = CapturedPointer {
            image: ptr_img,
            left: 55,
            top: 55,
        };
        let mut screen = Screen::new(orig, Some(ptr), 96)?;
        screen.area = Area {
            start: (50, 50),
            end: (90, 90),
            dragging: false,
        };
        let (w, h, base) = screen.crop()?.unwrap();
        assert_eq!((w, h), (40, 40));
        let idx = (10 * 40 + 10) * 4;
        assert_eq!(&base[idx..idx + 4], &[17, 34, 51, 255]);

        // Pointer toggle
        assert!(screen.editor.key(Key::Char('m'), false, false));
        let with_ptr = screen.crop()?.unwrap().2;
        assert_ne!(with_ptr, base);
        assert!(screen.editor.key(Key::Char('m'), false, false));
        assert_eq!(screen.crop()?.unwrap().2, base);

        // Draw line across (60, 60) and undo
        assert!(screen.editor.key(Key::Char('2'), false, false));
        screen.editor.pointer(
            &screen.fonts,
            &mut screen.area,
            160,
            120,
            (52, 60),
            PointerEvent::Down,
            false,
        );
        screen.editor.pointer(
            &screen.fonts,
            &mut screen.area,
            160,
            120,
            (72, 60),
            PointerEvent::Up,
            false,
        );
        let marked = screen.crop()?.unwrap().2;
        assert_ne!(marked, base);
        assert!(screen.editor.key(Key::Char('z'), true, false));
        assert_eq!(screen.crop()?.unwrap().2, base);

        // Text input and render
        assert!(screen.editor.key(Key::Char('t'), false, false));
        screen.editor.pointer(
            &screen.fonts,
            &mut screen.area,
            160,
            120,
            (54, 54),
            PointerEvent::Down,
            false,
        );
        for c in "Hi".chars() {
            assert!(screen.editor.input(c));
        }
        assert!(screen.editor.key(Key::Return, false, false));
        let with_text = screen.crop()?.unwrap().2;
        assert_ne!(with_text, base);

        // Preview renders without error
        let frame = screen.render()?;
        assert_eq!((frame.width(), frame.height()), (160, 120));
        assert_eq!(screen.editor.export_action, None);
        let _ = ExportAction::Copy;
        Ok(())
    }

    #[test]
    fn portable_encode_formats() {
        let px: Vec<u8> = (0..16 * 12)
            .flat_map(|i| [i as u8, (i * 3) as u8, 128, 255])
            .collect();
        for ext in ["png", "jpg", "bmp", "tiff"] {
            let bytes = export::encode_image(ext, 16, 12, &px).unwrap();
            assert!(!bytes.is_empty());
        }
        assert!(export::encode_image("exe", 16, 12, &px).is_err());
    }
}
