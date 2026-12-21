#![forbid(unsafe_code)]

use super::canvas::{Canvas, FontSet, Rect, FACES};

pub type Pos = (i32, i32);

const COLORS: [u32; 6] = [0x4040ff, 0x23daff, 0x69de28, 0xff8020, 0xffffff, 0x000000];
const BUTTONS: [&str; 11] = [
    "Select area (0)",
    "Pencil (1)",
    "Line (2)",
    "Arrow (3)",
    "Rectangle (4)",
    "Ellipse (5)",
    "Text (T)",
    "Undo (Ctrl+Z)",
    "Mouse pointer (Ctrl+M)",
    "Copy screenshot to clipboard (Ctrl+C)",
    "Save screenshot as… (Ctrl+S)",
];
const COPY: usize = 9;
const SAVE: usize = 10;
const STEP: i32 = 40;
const PALETTE: i32 = 8 + 9 * STEP + 24;
const EXPORT: i32 = PALETTE + COLORS.len() as i32 * 26 + 12;
const WIDTH: i32 = EXPORT + 2 * STEP + 8;
const HEIGHT: i32 = 56;
const TEXT_Y: i32 = 62;

fn button_x(i: usize) -> i32 {
    match i {
        0..=6 => 8 + i as i32 * STEP,
        7..=8 => 20 + i as i32 * STEP,
        _ => EXPORT + (i - COPY) as i32 * STEP,
    }
}

#[derive(Clone, Copy, Default, Debug, PartialEq, Eq)]
pub struct Area {
    pub start: Pos,
    pub end: Pos,
    pub dragging: bool,
}

impl Area {
    pub fn bounds(self) -> Rect {
        let ((x, y), (u, v)) = (self.start, self.end);
        Rect {
            left: x.min(u),
            top: y.min(v),
            right: x.max(u),
            bottom: y.max(v),
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Direction {
    Move,
    Horizontal,
    Vertical,
    DownRight,
    UpRight,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum CursorKind {
    Cross,
    Hand,
    Move,
    IBeam,
    Pencil,
    ResizeEW,
    ResizeNS,
    ResizeNWSE,
    ResizeNESW,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum ExportAction {
    Copy,
    Save,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum PointerEvent {
    Down,
    Move,
    Up,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    Escape,
    Return,
    Tab,
    Backspace,
    Delete,
    Home,
    End,
    Left,
    Right,
    Up,
    Down,
    Char(char),
}

#[derive(Clone, Copy)]
struct Resize {
    bounds: Rect,
    origin: Pos,
    axes: Pos,
}

fn edge(p: i32, min: i32, max: i32, outside: i32, inside: i32) -> i32 {
    let from_min = p - min;
    let from_max = max - p;
    if from_min.min(from_max) < -outside || from_min.min(from_max) > inside {
        0
    } else if from_min <= from_max {
        -1
    } else {
        1
    }
}

fn dpi_scale(dpi: u32) -> i32 {
    dpi.clamp(96, 384) as i32
}

impl Resize {
    fn move_from(bounds: Rect, origin: Pos) -> Self {
        Self {
            bounds,
            origin,
            axes: (0, 0),
        }
    }

    fn hit(r: Rect, p: Pos, dpi: u32, annotating: bool) -> Option<Self> {
        let pad = 6 * dpi_scale(dpi) / 96;
        if r.left >= r.right
            || r.top >= r.bottom
            || !(r.left - pad..=r.right + pad).contains(&p.0)
            || !(r.top - pad..=r.bottom + pad).contains(&p.1)
        {
            return None;
        }
        let inner = if annotating { 1 } else { pad / 2 };
        let axes = (
            edge(p.0, r.left, r.right, pad, inner),
            edge(p.1, r.top, r.bottom, pad, inner),
        );
        (axes != (0, 0)).then_some(Self {
            bounds: r,
            origin: p,
            axes,
        })
    }

    fn direction(self) -> Direction {
        match self.axes {
            (0, 0) => Direction::Move,
            (0, _) => Direction::Vertical,
            (_, 0) => Direction::Horizontal,
            (x, y) if x == y => Direction::DownRight,
            _ => Direction::UpRight,
        }
    }

    fn update(self, area: &mut Area, p: Pos, width: i32, height: i32, dragging: bool) {
        let mut r = self.bounds;
        let (dx, dy) = (p.0 - self.origin.0, p.1 - self.origin.1);
        if self.axes == (0, 0) {
            let dx = dx.clamp(-r.left, width - r.right);
            let dy = dy.clamp(-r.top, height - r.bottom);
            r.left += dx;
            r.right += dx;
            r.top += dy;
            r.bottom += dy;
        }
        match self.axes.0 {
            -1 => r.left = (r.left + dx).clamp(0, r.right - 1),
            1 => r.right = (r.right + dx).clamp(r.left + 1, width),
            _ => {}
        }
        match self.axes.1 {
            -1 => r.top = (r.top + dy).clamp(0, r.bottom - 1),
            1 => r.bottom = (r.bottom + dy).clamp(r.top + 1, height),
            _ => {}
        }
        *area = Area {
            start: (r.left, r.top),
            end: (r.right, r.bottom),
            dragging,
        };
    }
}

pub fn guides(r: Rect, dpi: u32, dragging: bool) -> impl Iterator<Item = (Rect, bool)> {
    let size = 6 * dpi_scale(dpi) / 96;
    let thickness = (2 * dpi_scale(dpi) / 96).clamp(2, 4);
    let border = (1..=thickness + 1).map(move |pad| {
        (
            Rect {
                left: r.left - pad,
                top: r.top - pad,
                right: r.right + pad,
                bottom: r.bottom + pad,
            },
            pad > thickness,
        )
    });
    let (l, t, b, h) = (r.left, r.top, r.right, r.bottom);
    let (mx, my) = ((l + b) / 2, (t + h) / 2);
    let handles = [
        (l, t),
        (b, t),
        (l, h),
        (b, h),
        (mx, t),
        (mx, h),
        (l, my),
        (b, my),
    ]
    .into_iter()
    .filter(move |&(x, y)| {
        !dragging && (x != mx || b - l > size * 5) && (y != my || h - t > size * 5)
    })
    .flat_map(move |(x, y)| {
        (1..=size).map(move |radius| {
            (
                Rect {
                    left: x - radius,
                    top: y - radius,
                    right: x + radius,
                    bottom: y + radius,
                },
                radius == size,
            )
        })
    });
    border.chain(handles)
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Style {
    pub face: usize,
    pub size: i32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
}

impl Default for Style {
    fn default() -> Self {
        Self {
            face: 0,
            size: 28,
            bold: false,
            italic: false,
            underline: false,
        }
    }
}

impl Style {
    pub fn change(&mut self, button: usize) {
        match button {
            0 => self.face = (self.face + 1) % FACES.len(),
            1 => self.size = (self.size - 2).max(8),
            3 => self.size = (self.size + 2).min(144),
            4 => self.bold = !self.bold,
            5 => self.italic = !self.italic,
            6 => self.underline = !self.underline,
            _ => {}
        }
    }
}

#[derive(Clone)]
pub struct Label {
    pub pos: usize,
    pub anchor: usize,
    pub text: String,
    pub style: Style,
}

fn anchor_inside(x: i32, y: i32, r: Rect) -> bool {
    r.contains(x, y)
}

fn grip(x: i32, y: i32, r: Rect) -> Rect {
    let mut left = x;
    let mut top = y - 17;
    if top < r.top && x >= r.left + 30 {
        left = x - 30;
        top = y;
    }
    left = left.clamp(r.left, (r.right - 24).max(r.left));
    top = top.clamp(r.top, (r.bottom - 14).max(r.top));
    Rect {
        left,
        top,
        right: left + 24,
        bottom: top + 14,
    }
}

impl Label {
    fn valid(&self) -> bool {
        self.text.is_char_boundary(self.pos) && self.text.is_char_boundary(self.anchor)
    }

    fn range(&self) -> std::ops::Range<usize> {
        self.anchor.min(self.pos)..self.anchor.max(self.pos)
    }

    pub fn insert(&mut self, value: &str) {
        if !self.valid() {
            return;
        }
        let range = self.range();
        let Some(len) = (self.text.len() - range.len()).checked_add(value.len()) else {
            return;
        };
        if len > 8192 || value.contains('\0') {
            return;
        }
        let mut next = String::new();
        if next.try_reserve_exact(len).is_err() {
            return;
        }
        next.push_str(&self.text[..range.start]);
        next.push_str(value);
        let pos = next.len();
        next.push_str(&self.text[range.end..]);
        if next.split('\n').count() > 256 {
            return;
        }
        self.text = next;
        self.pos = pos;
        self.anchor = pos;
    }

    fn step(&self, right: bool, word: bool) -> usize {
        let mut i = self.pos;
        if right {
            let mut chars = self.text[i..].chars().peekable();
            if let Some(first) = chars.next() {
                i += first.len_utf8();
                if word {
                    let kind = |c: char| c.is_alphanumeric() || c == '_';
                    if !first.is_whitespace() {
                        while let Some(c) =
                            chars.next_if(|c| !c.is_whitespace() && kind(*c) == kind(first))
                        {
                            i += c.len_utf8();
                        }
                    }
                    while let Some(c) = chars.next_if(|c| c.is_whitespace()) {
                        i += c.len_utf8();
                    }
                }
            }
        } else {
            let mut chars = self.text[..i].chars().rev().peekable();
            if word {
                while let Some(c) = chars.next_if(|c| c.is_whitespace()) {
                    i -= c.len_utf8();
                }
            }
            if let Some(first) = chars.next() {
                i -= first.len_utf8();
                if word {
                    let kind = |c: char| c.is_alphanumeric() || c == '_';
                    while let Some(c) =
                        chars.next_if(|c| !c.is_whitespace() && kind(*c) == kind(first))
                    {
                        i -= c.len_utf8();
                    }
                }
            }
        }
        i
    }

    pub fn key(&mut self, key: Key, ctrl: bool, shift: bool) -> bool {
        if !self.valid() {
            return true;
        }
        let range = self.range();
        let start = self.text[..self.pos].rfind('\n').map_or(0, |i| i + 1);
        let end = self.text[self.pos..]
            .find('\n')
            .map_or(self.text.len(), |i| self.pos + i);
        match key {
            Key::Char('a') | Key::Char('A') if ctrl => {
                self.anchor = 0;
                self.pos = self.text.len();
                return true;
            }
            Key::Char('c') | Key::Char('C') | Key::Char('x') | Key::Char('X') if ctrl => {
                if range.is_empty() {
                    return false;
                }
                let cut = matches!(key, Key::Char('x') | Key::Char('X'));
                if arboard::Clipboard::new()
                    .and_then(|mut cb| cb.set_text(self.text[range].to_owned()))
                    .is_ok()
                    && cut
                {
                    self.insert("");
                }
                return true;
            }
            Key::Char('v') | Key::Char('V') if ctrl => {
                if let Ok(text) = arboard::Clipboard::new().and_then(|mut cb| cb.get_text()) {
                    if text.len() > 16384 {
                        return true;
                    }
                    self.insert(&text.replace("\r\n", "\n").replace('\r', "\n"));
                }
                return true;
            }
            Key::Backspace | Key::Delete => {
                if range.is_empty() {
                    self.pos = self.step(key == Key::Delete, ctrl);
                }
                self.insert("");
            }
            Key::Home => self.pos = if ctrl { 0 } else { start },
            Key::End => self.pos = if ctrl { self.text.len() } else { end },
            Key::Left | Key::Right => {
                let right = key == Key::Right;
                self.pos = if !shift && !ctrl && !range.is_empty() {
                    if right { range.end } else { range.start }
                } else {
                    self.step(right, ctrl)
                };
            }
            Key::Up | Key::Down => {
                let col = self.text[start..self.pos].chars().count();
                let line = if key == Key::Up {
                    if start == 0 {
                        0
                    } else {
                        self.text[..start - 1].rfind('\n').map_or(0, |i| i + 1)
                    }
                } else {
                    (end + 1).min(self.text.len())
                };
                let row = self.text[line..].split('\n').next().unwrap_or_default();
                self.pos = line + row.char_indices().nth(col).map_or(row.len(), |(i, _)| i);
            }
            _ => return false,
        }
        if !shift {
            self.anchor = self.pos;
        }
        true
    }

    pub fn hit(&self, fonts: &FontSet, x: i32, y: i32, drag: bool) -> Option<usize> {
        let h = fonts.line_height(self.style.face, self.style.size);
        let mut offset = 0;
        let mut result = None;
        for (row, line) in self.text.split('\n').enumerate() {
            let top = row as i32 * h;
            if (top..top + h).contains(&y) {
                let line_w = fonts.measure_line(self.style.face, self.style.size, self.style.bold, line);
                if drag || (-2..=line_w + 5).contains(&x) {
                    let idx = fonts.hit_test_line(
                        self.style.face,
                        self.style.size,
                        self.style.bold,
                        line,
                        x,
                    );
                    result = Some(offset + idx);
                }
                break;
            }
            offset += line.len() + 1;
        }
        result.or_else(|| drag.then_some(if y < 0 { 0 } else { self.text.len() }))
    }

    fn draw(
        &self,
        canvas: &mut Canvas,
        fonts: &FontSet,
        x: i32,
        mut y: i32,
        color: u32,
        guide: Option<Rect>,
        active: bool,
        clip: Rect,
    ) {
        if !self.valid() {
            return;
        }
        let h = fonts.line_height(self.style.face, self.style.size);
        if let Some(handle) = guide {
            let mut width = 14;
            let mut bottom = y;
            for line in self.text.split('\n') {
                width = width.max(fonts.measure_line(
                    self.style.face,
                    self.style.size,
                    self.style.bold,
                    line,
                ));
                bottom += h;
            }
            let rect = Rect {
                left: x - 5,
                top: y - 3,
                right: x + width + 6,
                bottom: bottom + 3,
            };
            for (r_box, solid) in [(rect, active), (handle, true)] {
                if solid {
                    canvas.frame_rect(r_box, 0x52301a, 1);
                    canvas.frame_rect(r_box.inflate(-1, -1), 0xffc53a, 1);
                } else {
                    canvas.frame_rect(r_box, 0xffede0, 1);
                }
            }
        }
        let mut offset = 0;
        let sel = self.range();
        for line in self.text.split('\n') {
            let end = offset + line.len();
            let at = |i: usize| {
                x + fonts.measure_line(
                    self.style.face,
                    self.style.size,
                    self.style.bold,
                    &line[..i.clamp(offset, end) - offset],
                )
            };
            canvas.draw_text_line(
                fonts,
                self.style.face,
                self.style.size,
                self.style.bold,
                self.style.italic,
                self.style.underline,
                x,
                y,
                color,
                line,
                clip,
            );
            if active && sel.start < end + 1 && sel.end > offset && !sel.is_empty() {
                let left = at(sel.start);
                let right = at(sel.end) + if sel.end > end { 4 } else { 0 };
                let sel_rect = Rect {
                    left: left.max(clip.left),
                    top: y.max(clip.top),
                    right: right.min(clip.right),
                    bottom: (y + h).min(clip.bottom),
                };
                canvas.fill_rect(sel_rect, 0xb65c19, None);
                canvas.draw_text_line(
                    fonts,
                    self.style.face,
                    self.style.size,
                    self.style.bold,
                    self.style.italic,
                    self.style.underline,
                    x,
                    y,
                    0xffffff,
                    line,
                    sel_rect,
                );
            }
            if active && (offset..=end).contains(&self.pos) {
                let left = at(self.pos);
                let caret = Rect {
                    left: left.max(clip.left),
                    top: y.max(clip.top),
                    right: (left + 2).min(clip.right),
                    bottom: (y + h).min(clip.bottom),
                };
                canvas.fill_rect(caret, color, None);
            }
            y += h;
            offset = end + 1;
        }
    }
}

enum Change {
    Moved(usize, Pos),
    Added,
    Edited(usize, Stroke),
    Removed(usize, Stroke),
}

#[derive(Clone, Copy)]
struct TextDrag {
    index: usize,
    origin: Pos,
    anchor: Pos,
}

#[derive(Clone)]
struct Stroke {
    label: Option<Label>,
    tool: usize,
    color: u32,
    points: Vec<Pos>,
}

#[derive(Default)]
pub struct Editor {
    resizing: Option<Resize>,
    moving: Option<TextDrag>,
    dpi: u32,
    pressed: Option<usize>,
    pub export_action: Option<ExportAction>,
    pub show_pointer: bool,
    style: Style,
    active: Option<usize>,
    before: Option<Stroke>,
    selecting: bool,
    history: Vec<Change>,
    hover: Option<usize>,
    tool: usize,
    color: usize,
    strokes: Vec<Stroke>,
    drawing: bool,
    hidden: bool,
}

impl Editor {
    pub fn with_dpi(dpi: u32) -> Self {
        Self {
            dpi: dpi.clamp(96, 768),
            ..Self::default()
        }
    }

    pub fn dpi(&self) -> u32 {
        self.dpi.max(96)
    }

    pub fn is_typing(&self) -> bool {
        self.active.is_some()
    }

    fn grip_at(&self, r: Rect, p: Pos) -> Option<usize> {
        if self.tool != 6 || !r.contains(p.0, p.1) {
            return None;
        }
        self.strokes.iter().rposition(|stroke| {
            let Some(label) = &stroke.label else {
                return false;
            };
            let Some(&(x, y)) = stroke.points.first() else {
                return false;
            };
            if !anchor_inside(x, y, r) {
                return false;
            }
            let g = grip(x, y, r);
            !label.text.is_empty() && g.contains(p.0, p.1)
        })
    }

    pub fn release_drag(&mut self, area: &mut Area) {
        if let Some(drag) = self.moving.take() {
            if let Some(pos) = self
                .strokes
                .get_mut(drag.index)
                .and_then(|s| s.points.first_mut())
            {
                *pos = drag.anchor;
            }
        }
        self.resizing = None;
        area.dragging = false;
        self.drawing = false;
        self.selecting = false;
        self.pressed = None;
    }

    fn reserve_edit(&mut self) -> bool {
        self.history.len() < 4096
            && self.history.try_reserve(1).is_ok()
            && self.strokes.len() < 2048
            && self.strokes.try_reserve(1).is_ok()
    }

    pub fn finish(&mut self) {
        self.selecting = false;
        let Some(i) = self.active.take() else {
            return;
        };
        let Some(label) = self.strokes.get(i).and_then(|s| s.label.as_ref()) else {
            return;
        };
        if label.text.is_empty() {
            self.strokes.remove(i);
            if let Some(old) = self.before.take() {
                self.history.push(Change::Removed(i, old));
            }
        } else if let Some(old) = self.before.take() {
            let Some(previous) = old.label.as_ref() else {
                return;
            };
            if old.color != self.strokes[i].color
                || previous.text != label.text
                || previous.style != label.style
            {
                self.history.push(Change::Edited(i, old));
            }
        } else {
            self.history.push(Change::Added);
        }
    }

    pub fn undo(&mut self) {
        self.selecting = false;
        if let Some(i) = self.active.take() {
            if i >= self.strokes.len() {
                return;
            }
            if let Some(old) = self.before.take() {
                let Some(label) = old.label.as_ref() else {
                    return;
                };
                self.style = label.style;
                self.color = COLORS
                    .iter()
                    .position(|c| *c == old.color)
                    .unwrap_or_default();
                self.strokes[i] = old;
            } else {
                self.strokes.remove(i);
            }
            return;
        }
        match self.history.pop() {
            Some(Change::Moved(i, p)) => {
                if let Some(pos) = self.strokes.get_mut(i).and_then(|s| s.points.first_mut()) {
                    *pos = p;
                }
            }
            Some(Change::Added) => {
                self.strokes.pop();
            }
            Some(Change::Edited(i, s)) => {
                if let Some(dest) = self.strokes.get_mut(i) {
                    *dest = s;
                }
            }
            Some(Change::Removed(i, s)) if i <= self.strokes.len() => self.strokes.insert(i, s),
            _ => {}
        }
    }

    fn update_style(&mut self) {
        if let Some(i) = self.active {
            if let Some(s) = self.strokes.get_mut(i) {
                if let Some(label) = s.label.as_mut() {
                    s.color = COLORS[self.color];
                    label.style = self.style;
                }
            }
        }
    }

    pub fn input(&mut self, c: char) -> bool {
        let Some(i) = self.active else {
            return false;
        };
        if c.is_control() {
            return false;
        }
        let Some(label) = self.strokes.get_mut(i).and_then(|s| s.label.as_mut()) else {
            return false;
        };
        label.insert(c.encode_utf8(&mut [0; 4]));
        true
    }

    fn text_click(&mut self, fonts: &FontSet, p: Pos, shift: bool) {
        self.selecting = true;
        if let Some(i) = self.active {
            let Some(s) = self.strokes.get_mut(i) else {
                return;
            };
            let Some(&(x, y)) = s.points.first() else {
                return;
            };
            let Some(label) = s.label.as_mut() else {
                return;
            };
            if let Some(pos) = label.hit(fonts, p.0 - x, p.1 - y, false) {
                label.pos = pos;
                if !shift {
                    label.anchor = pos;
                }
                return;
            }
        }
        self.finish();
        if !self.reserve_edit() {
            return;
        }
        self.selecting = true;
        for (i, s) in self.strokes.iter_mut().enumerate().rev() {
            let Some(&(x, y)) = s.points.first() else {
                continue;
            };
            let Some(label) = s.label.as_ref() else {
                continue;
            };
            if p.1 < y || p.0 < x - 2 {
                continue;
            }
            if let Some(pos) = label.hit(fonts, p.0 - x, p.1 - y, false) {
                self.before = Some(s.clone());
                self.active = Some(i);
                self.color = COLORS
                    .iter()
                    .position(|c| *c == s.color)
                    .unwrap_or_default();
                self.style = label.style;
                let Some(label) = s.label.as_mut() else {
                    return;
                };
                label.pos = pos;
                label.anchor = pos;
                return;
            }
        }
        self.active = Some(self.strokes.len());
        self.strokes.push(Stroke {
            tool: 6,
            color: COLORS[self.color],
            points: vec![p],
            label: Some(Label {
                text: String::new(),
                style: self.style,
                pos: 0,
                anchor: 0,
            }),
        });
    }

    pub fn hint(&self) -> Option<&'static str> {
        self.hover.map(|i| BUTTONS[i]).or_else(|| {
            if self.active.is_some() {
                Some("Enter to confirm   Shift+Enter for a new line   Esc to cancel")
            } else if self.tool == 6 {
                Some("Click to type or edit   |   Drag the blue handle to move text")
            } else {
                None
            }
        })
    }

    pub fn cursor(&self, area: Area, width: i32, height: i32, p: Pos) -> CursorKind {
        let r = area.bounds();
        let (x, y, scale) = self.layout(r, width, height);
        let (dx, dy) = ((p.0 - x) * 96 / scale, (p.1 - y) * 96 / scale);
        let selected = !area.dragging && !r.is_empty();
        let over_bar =
            selected && !self.hidden && (0..WIDTH).contains(&dx) && (0..HEIGHT).contains(&dy);
        let inside = r.contains(p.0, p.1);
        let controls = selected
            && !self.hidden
            && self.tool == 6
            && (0..472).contains(&dx)
            && (TEXT_Y..TEXT_Y + 46).contains(&dy);
        let edge = self.resizing.or_else(|| {
            if selected {
                Resize::hit(r, p, self.dpi(), self.tool != 0)
            } else {
                None
            }
        });
        if self.drawing {
            CursorKind::Pencil
        } else if self.moving.is_some() {
            CursorKind::Move
        } else if self.selecting {
            CursorKind::IBeam
        } else if over_bar || controls {
            CursorKind::Hand
        } else if selected && self.grip_at(r, p).is_some() {
            CursorKind::Move
        } else if let Some(edge) = edge {
            match edge.direction() {
                Direction::Horizontal => CursorKind::ResizeEW,
                Direction::Move => CursorKind::Move,
                Direction::Vertical => CursorKind::ResizeNS,
                Direction::DownRight => CursorKind::ResizeNWSE,
                Direction::UpRight => CursorKind::ResizeNESW,
            }
        } else if inside && selected && self.tool == 0 {
            CursorKind::Move
        } else if inside && selected && self.tool == 6 {
            CursorKind::IBeam
        } else if inside && selected && self.tool != 0 {
            CursorKind::Pencil
        } else {
            CursorKind::Cross
        }
    }

    fn layout(&self, r: Rect, width: i32, height: i32) -> (i32, i32, i32) {
        let scale = (self.dpi() as i32).min(width * 96 / WIDTH).max(1);
        let w = WIDTH * scale / 96;
        let h = (TEXT_Y + 56) * scale / 96;
        let x = r.left.clamp(0, (width - w).max(0));
        let y = if r.bottom + h <= height {
            r.bottom + 9 * scale / 96
        } else if r.top >= h {
            r.top - h
        } else {
            (r.bottom - h).max(0)
        };
        (x, y, scale)
    }

    pub fn key(&mut self, key: Key, ctrl: bool, shift: bool) -> bool {
        if self.moving.is_some() || self.resizing.is_some() {
            return key != Key::Escape;
        }
        if self.drawing {
            return false;
        }
        if matches!(key, Key::Char('m') | Key::Char('M')) && (ctrl || self.active.is_none()) {
            self.show_pointer = !self.show_pointer;
            return true;
        }
        if let Some(i) = self.active {
            let Some(label) = self.strokes.get_mut(i).and_then(|s| s.label.as_mut()) else {
                self.active = None;
                self.selecting = false;
                return true;
            };
            match key {
                Key::Escape => self.undo(),
                Key::Return if !shift => self.finish(),
                Key::Return => label.insert("\n"),
                Key::Char('z') | Key::Char('Z') if ctrl => self.undo(),
                Key::Char('b') | Key::Char('B') if ctrl => {
                    self.style.change(4);
                    self.update_style();
                }
                Key::Char('i') | Key::Char('I') if ctrl => {
                    self.style.change(5);
                    self.update_style();
                }
                Key::Char('u') | Key::Char('U') if ctrl => {
                    self.style.change(6);
                    self.update_style();
                }
                Key::Tab => self.hidden = !self.hidden,
                _ => return label.key(key, ctrl, shift),
            }
            return true;
        }
        match key {
            Key::Char('z') | Key::Char('Z') if ctrl => self.undo(),
            Key::Char('t') | Key::Char('T') | Key::Char('6') if !ctrl => self.tool = 6,
            Key::Tab => {
                self.hidden = !self.hidden;
                self.hover = None;
            }
            Key::Char(c @ '0'..='5') if !ctrl => self.tool = (c as u8 - b'0') as usize,
            _ => return false,
        }
        true
    }

    pub fn pointer(
        &mut self,
        fonts: &FontSet,
        area: &mut Area,
        width: i32,
        height: i32,
        p: Pos,
        event: PointerEvent,
        shift: bool,
    ) -> bool {
        if event == PointerEvent::Down {
            self.release_drag(area);
            self.export_action = None;
        }
        let r = area.bounds();
        if let Some(edge) = self.resizing {
            edge.update(area, p, width, height, event != PointerEvent::Up);
            if event == PointerEvent::Up {
                self.resizing = None;
            }
            return true;
        }
        if let Some(drag) = self.moving {
            if let Some(pos) = self
                .strokes
                .get_mut(drag.index)
                .and_then(|s| s.points.first_mut())
            {
                *pos = (
                    (drag.anchor.0 + p.0 - drag.origin.0).clamp(r.left, (r.right - 16).max(r.left)),
                    (drag.anchor.1 + p.1 - drag.origin.1).clamp(r.top, (r.bottom - 16).max(r.top)),
                );
                if event == PointerEvent::Up && *pos != drag.anchor {
                    self.history.push(Change::Moved(drag.index, drag.anchor));
                }
            }
            if event == PointerEvent::Up {
                self.moving = None;
            }
            return true;
        }
        let selected = !r.is_empty();
        let (x, y, scale) = self.layout(r, width, height);
        let (dx, dy) = ((p.0 - x) * 96 / scale, (p.1 - y) * 96 / scale);
        let over = selected
            && !area.dragging
            && !self.drawing
            && !self.hidden
            && (0..WIDTH).contains(&dx)
            && (0..HEIGHT).contains(&dy);
        let hover = (0..BUTTONS.len())
            .find(|&i| over && (button_x(i)..button_x(i) + STEP).contains(&dx));
        let changed = self.hover != hover;
        self.hover = hover;
        if event == PointerEvent::Up {
            if let Some(button) = self.pressed.take() {
                if hover == Some(button) {
                    self.export_action = Some(if button == COPY {
                        ExportAction::Copy
                    } else {
                        ExportAction::Save
                    });
                }
                return true;
            }
        }
        if event == PointerEvent::Down {
            self.pressed = None;
            if selected
                && !self.hidden
                && self.tool == 6
                && (0..472).contains(&dx)
                && (TEXT_Y..TEXT_Y + 46).contains(&dy)
            {
                if !(8..464).contains(&dx) {
                    return true;
                }
                let dx = dx - 8;
                let button = if dx < 120 {
                    0
                } else {
                    1 + (dx - 120) as usize / 48
                };
                if button == 7 {
                    self.finish();
                } else {
                    self.style.change(button);
                    self.update_style();
                }
                return true;
            }
            if over {
                match hover {
                    Some(7) => self.undo(),
                    Some(8) => self.show_pointer = !self.show_pointer,
                    Some(COPY | SAVE) => self.pressed = hover,
                    Some(i) => {
                        self.finish();
                        self.tool = i;
                    }
                    None if (PALETTE..EXPORT - 12).contains(&dx) => {
                        self.color = ((dx - PALETTE) / 26) as usize;
                        self.update_style();
                    }
                    None => {}
                }
                return true;
            }
            if self.grip_at(r, p).is_some() {
                self.finish();
                if let Some(index) = self.grip_at(r, p) {
                    if self.history.len() < 4096 && self.history.try_reserve(1).is_ok() {
                        self.moving = Some(TextDrag {
                            index,
                            origin: p,
                            anchor: self.strokes[index].points[0],
                        });
                    }
                }
                return true;
            }
            if let Some(edge) = Resize::hit(r, p, self.dpi(), self.tool != 0) {
                self.resizing = Some(edge);
                area.dragging = true;
                return true;
            }
            if self.tool == 0 && r.contains(p.0, p.1) {
                self.resizing = Some(Resize::move_from(r, p));
                area.dragging = true;
                return true;
            }
            if self.tool == 0 || !selected {
                self.finish();
                self.history.clear();
                self.strokes.clear();
                *area = Area {
                    start: p,
                    end: p,
                    dragging: true,
                };
            } else if r.contains(p.0, p.1) {
                if self.tool == 6 {
                    self.text_click(fonts, p, shift);
                    return true;
                }
                if !self.reserve_edit() {
                    return false;
                }
                self.history.push(Change::Added);
                self.drawing = true;
                self.strokes.push(Stroke {
                    label: None,
                    tool: self.tool,
                    color: COLORS[self.color],
                    points: vec![p],
                });
            }
        }
        if self.selecting && event != PointerEvent::Down {
            if event == PointerEvent::Up {
                self.selecting = false;
            }
            if let Some(i) = self.active {
                let Some(s) = self.strokes.get_mut(i) else {
                    return false;
                };
                let Some(&(x, y)) = s.points.first() else {
                    return false;
                };
                let Some(label) = s.label.as_mut() else {
                    return false;
                };
                let Some(pos) = label.hit(fonts, p.0 - x, p.1 - y, true) else {
                    return false;
                };
                label.pos = pos;
                return true;
            }
        }
        if area.dragging {
            area.end = p;
            area.dragging = event != PointerEvent::Up;
            return true;
        }
        if self.drawing {
            if !selected {
                self.drawing = false;
                return false;
            }
            let end = (
                p.0.clamp(r.left, r.right - 1),
                p.1.clamp(r.top, r.bottom - 1),
            );
            let Some(stroke) = self.strokes.last_mut() else {
                self.drawing = false;
                return false;
            };
            if stroke.tool != 1 {
                stroke.points.truncate(1);
            }
            if stroke.points.last() != Some(&end) {
                if stroke.points.len() >= 32768 || stroke.points.try_reserve(1).is_err() {
                    self.drawing = false;
                    return false;
                }
                stroke.points.push(end);
            }
            self.drawing = event != PointerEvent::Up;
            return true;
        }
        changed
    }

    pub fn render(
        &self,
        canvas: &mut Canvas,
        fonts: &FontSet,
        r: Rect,
        offset: Pos,
        preview: bool,
    ) {
        let clip_rect = Rect {
            left: r.left + offset.0,
            top: r.top + offset.1,
            right: r.right + offset.0,
            bottom: r.bottom + offset.1,
        };
        let mask = canvas.make_clip_mask(clip_rect);
        for (index, s) in self.strokes.iter().enumerate() {
            let (Some(&(x, y)), Some(&(u, v))) = (s.points.first(), s.points.last()) else {
                continue;
            };
            if let Some(label) = &s.label {
                let guide = (preview && self.tool == 6 && anchor_inside(x, y, r)).then(|| {
                    let g = grip(x, y, r);
                    Rect {
                        left: g.left + offset.0,
                        top: g.top + offset.1,
                        right: g.right + offset.0,
                        bottom: g.bottom + offset.1,
                    }
                });
                label.draw(
                    canvas,
                    fonts,
                    x + offset.0,
                    y + offset.1,
                    s.color,
                    guide,
                    preview && self.active == Some(index),
                    clip_rect,
                );
                continue;
            }
            let (ox, oy) = (offset.0 as f32, offset.1 as f32);
            let (l, t, bx, by) = (
                x.min(u) as f32 + ox,
                y.min(v) as f32 + oy,
                x.max(u) as f32 + ox,
                y.max(v) as f32 + oy,
            );
            match s.tool {
                4 => canvas.stroke_rounded_rect(
                    l,
                    t,
                    (bx - l).max(1.0),
                    (by - t).max(1.0),
                    0.0,
                    s.color,
                    3.0,
                    mask.as_ref(),
                ),
                5 => canvas.stroke_ellipse(l, t, bx.max(l + 1.0), by.max(t + 1.0), s.color, 3.0, mask.as_ref()),
                _ => {
                    let pts: Vec<(f32, f32)> = s
                        .points
                        .iter()
                        .map(|&(px, py)| (px as f32 + ox, py as f32 + oy))
                        .collect();
                    canvas.stroke_polyline(&pts, s.color, 3.0, mask.as_ref());
                    if s.tool == 3 {
                        let (dx, dy) = ((u - x) as f64, (v - y) as f64);
                        let len = (dx.hypot(dy) * 0.45).min(18.0);
                        for angle in [-0.5f64, 0.5] {
                            let a = dy.atan2(dx) + angle;
                            let tip = (u as f32 + ox, v as f32 + oy);
                            let wing = (
                                (u as f64 - a.cos() * len) as f32 + ox,
                                (v as f64 - a.sin() * len) as f32 + oy,
                            );
                            canvas.stroke_polyline(&[tip, wing], s.color, 3.0, mask.as_ref());
                        }
                    }
                }
            }
        }
    }

    pub fn draw_toolbar(
        &self,
        canvas: &mut Canvas,
        fonts: &FontSet,
        r: Rect,
        width: i32,
        height: i32,
    ) {
        if self.hidden {
            return;
        }
        let (x, y, scale) = self.layout(r, width, height);
        let s = scale as f32 / 96.0;
        let sx = |v: i32| x as f32 + v as f32 * s;
        let sy = |v: i32| y as f32 + v as f32 * s;

        canvas.fill_rounded_rect(sx(0), sy(0), WIDTH as f32 * s, HEIGHT as f32 * s, 14.0 * s, 0x483d38);
        canvas.fill_rounded_rect(
            sx(1),
            sy(1),
            (WIDTH - 2) as f32 * s,
            (HEIGHT - 2) as f32 * s,
            13.0 * s,
            0x241e1b,
        );
        for at in [button_x(7) - 6, PALETTE - 6, EXPORT - 6] {
            canvas.fill_rounded_rect(sx(at), sy(16), 1.0 * s, 24.0 * s, 0.0, 0x483d38);
        }
        for i in 0..BUTTONS.len() {
            let left = button_x(i);
            let enabled = i == self.tool || (i == 8 && self.show_pointer);
            let hover = self.hover == Some(i);
            let fill = if self.pressed == Some(i) {
                Some(0xb49a51)
            } else if i == SAVE {
                Some(if hover { 0xffeed0 } else { 0xffca79 })
            } else if enabled {
                Some(if hover { 0x8b5933 } else { 0x714024 })
            } else if hover {
                Some(0x544134)
            } else if i == COPY {
                Some(0x403127)
            } else {
                None
            };
            if let Some(bg) = fill {
                canvas.fill_rounded_rect(
                    sx(left + 2),
                    sy(10),
                    36.0 * s,
                    36.0 * s,
                    10.0 * s,
                    bg,
                );
            }
            let ink = if i == SAVE {
                0x311e0c
            } else if enabled {
                0xffdb92
            } else {
                0xeee6df
            };
            draw_icon(canvas, i, sx(left + STEP / 2), sy(28), s, ink);
        }
        for (i, &color) in COLORS.iter().enumerate() {
            let cx = PALETTE + i as i32 * 26 + 13;
            if i == self.color {
                canvas.fill_rounded_rect(sx(cx - 12), sy(16), 24.0 * s, 24.0 * s, 12.0 * s, 0xffffff);
                canvas.fill_rounded_rect(sx(cx - 10), sy(18), 20.0 * s, 20.0 * s, 10.0 * s, 0x241e1b);
            } else if color == 0 {
                canvas.fill_rounded_rect(sx(cx - 9), sy(19), 18.0 * s, 18.0 * s, 9.0 * s, 0x746456);
            }
            canvas.fill_rounded_rect(sx(cx - 8), sy(20), 16.0 * s, 16.0 * s, 8.0 * s, color);
        }

        if self.tool == 6 {
            canvas.fill_rounded_rect(sx(0), sy(TEXT_Y), 472.0 * s, 46.0 * s, 13.0 * s, 0x483d38);
            canvas.fill_rounded_rect(
                sx(1),
                sy(TEXT_Y + 1),
                470.0 * s,
                44.0 * s,
                12.0 * s,
                0x241e1b,
            );
            let size_text = format!("{} px", self.style.size);
            let labels = [
                FACES[self.style.face],
                "−",
                &size_text,
                "+",
                "B",
                "I",
                "U",
                "OK",
            ];
            let flags = [
                false,
                false,
                false,
                false,
                self.style.bold,
                self.style.italic,
                self.style.underline,
                true,
            ];
            let full_clip = Rect {
                left: 0,
                top: 0,
                right: canvas.width(),
                bottom: canvas.height(),
            };
            for (i, label) in labels.iter().enumerate() {
                let left = 8 + if i == 0 { 0 } else { 120 + (i as i32 - 1) * 48 };
                let bw = if i == 0 { 120 } else { 48 };
                let bg = if i == 7 {
                    0xffca79
                } else if flags[i] {
                    0x714024
                } else {
                    0x403127
                };
                canvas.fill_rounded_rect(
                    sx(left + 2),
                    sy(TEXT_Y + 7),
                    (bw - 4) as f32 * s,
                    32.0 * s,
                    8.0 * s,
                    bg,
                );
                let ink = if i == 7 { 0x311e0c } else { 0xf6eee6 };
                let face = if i == 0 {
                    self.style.face
                } else if i == 5 {
                    1
                } else {
                    0
                };
                let fsize = ((if i == 2 { 13 } else { 15 }) as f32 * s).round() as i32;
                let tw = fonts.measure_line(face, fsize, i == 4, label);
                let th = fonts.line_height(face, fsize);
                let tx = (sx(left) + (bw as f32 * s - tw as f32) * 0.5).round() as i32;
                let ty = (sy(TEXT_Y + 5) + (36.0 * s - th as f32) * 0.5).round() as i32;
                canvas.draw_text_line(
                    fonts,
                    face,
                    fsize,
                    i == 4,
                    i == 5,
                    i == 6,
                    tx,
                    ty,
                    ink,
                    label,
                    full_clip,
                );
            }
        }
    }
}

fn draw_icon(canvas: &mut Canvas, i: usize, cx: f32, cy: f32, s: f32, ink: u32) {
    let q = s * 0.25;
    let w = (1.75 * s).max(1.2);
    let mut path = |coords: &[(i32, i32)]| {
        let pts: Vec<(f32, f32)> = coords
            .iter()
            .map(|&(a, b)| (cx + a as f32 * q, cy + b as f32 * q))
            .collect();
        canvas.stroke_polyline(&pts, ink, w, None);
    };
    match i {
        0 => {
            for a in [-1, 1] {
                for b in [-1, 1] {
                    path(&[
                        (a * 16, b * 36),
                        (a * 28, b * 36),
                        (a * 34, b * 34),
                        (a * 36, b * 28),
                        (a * 36, b * 16),
                    ]);
                }
            }
        }
        1 => {
            path(&[
                (-36, 36),
                (-31, 15),
                (17, -33),
                (23, -36),
                (29, -34),
                (35, -28),
                (36, -21),
                (33, -17),
                (-15, 31),
                (-36, 36),
            ]);
            path(&[(8, -24), (24, -8)]);
        }
        2 => path(&[(-31, 31), (31, -31)]),
        3 => {
            path(&[(-30, 30), (30, -30)]);
            path(&[(-14, -30), (30, -30), (30, 14)]);
        }
        4 => canvas.stroke_rounded_rect(
            cx - 36.0 * q,
            cy - 29.0 * q,
            72.0 * q,
            58.0 * q,
            8.0 * q,
            ink,
            w,
            None,
        ),
        5 => canvas.stroke_ellipse(
            cx - 34.0 * q,
            cy - 34.0 * q,
            cx + 34.0 * q,
            cy + 34.0 * q,
            ink,
            w,
            None,
        ),
        6 => {
            path(&[(-30, -19), (-30, -32), (30, -32), (30, -19)]);
            path(&[(0, -32), (0, 32)]);
            path(&[(-13, 32), (13, 32)]);
        }
        7 => {
            path(&[(-12, -36), (-34, -14), (-12, 8)]);
            path(&[
                (-33, -14),
                (15, -14),
                (34, -6),
                (38, 8),
                (34, 23),
                (15, 31),
                (-12, 31),
            ]);
        }
        8 => {
            path(&[(-33, -35), (34, -8), (5, 3), (-7, 33), (-33, -35)]);
            path(&[(5, 3), (34, 33)]);
        }
        COPY => {
            path(&[
                (-25, 13),
                (-30, 13),
                (-35, 10),
                (-36, 5),
                (-36, -28),
                (-34, -34),
                (-28, -36),
                (5, -36),
                (11, -34),
                (13, -29),
                (13, -25),
            ]);
            canvas.stroke_rounded_rect(
                cx - 14.0 * q,
                cy - 14.0 * q,
                50.0 * q,
                50.0 * q,
                8.0 * q,
                ink,
                w,
                None,
            );
        }
        SAVE => {
            path(&[(0, -36), (0, 11)]);
            path(&[(-18, -6), (0, 12), (18, -6)]);
            path(&[
                (-34, 12),
                (-34, 26),
                (-32, 32),
                (-26, 34),
                (26, 34),
                (32, 32),
                (34, 26),
                (34, 12),
            ]);
        }
        _ => {}
    }
}
