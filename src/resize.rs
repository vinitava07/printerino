#![forbid(unsafe_code)]

use super::{Area, RECT};

type Point = (i32, i32);

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Direction {
    Move,
    Horizontal,
    Vertical,
    DownRight,
    UpRight,
}

#[derive(Clone, Copy)]
pub struct Resize {
    bounds: RECT,
    origin: Point,
    axes: Point,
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

impl Resize {
    pub fn move_from(bounds: RECT, origin: Point) -> Self {
        Self {
            bounds,
            origin,
            axes: (0, 0),
        }
    }

    // Coordinates have been clamped to the signed 16-bit virtual desktop.
    pub fn hit(r: RECT, p: Point, dpi: u32, annotating: bool) -> Option<Self> {
        let pad = 6 * scale(dpi) / 96;
        if r.left >= r.right
            || r.top >= r.bottom
            || !(r.left - pad..=r.right + pad).contains(&p.0)
            || !(r.top - pad..=r.bottom + pad).contains(&p.1)
        {
            return None;
        }
        // Keep the interior usable for drawing and text, even in small crops.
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

    pub fn direction(self) -> Direction {
        match self.axes {
            (0, 0) => Direction::Move,
            (0, _) => Direction::Vertical,
            (_, 0) => Direction::Horizontal,
            (x, y) if x == y => Direction::DownRight,
            _ => Direction::UpRight,
        }
    }

    pub fn update(self, area: &mut Area, p: Point, width: i32, height: i32, dragging: bool) {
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

fn scale(dpi: u32) -> i32 {
    dpi.clamp(96, 384) as i32
}

pub fn guides(r: RECT, dpi: u32, dragging: bool) -> impl Iterator<Item = (RECT, bool)> {
    let size = 6 * scale(dpi) / 96;
    let thickness = (2 * scale(dpi) / 96).clamp(2, 4);
    let border = (1..=thickness + 1).map(move |pad| {
        (
            RECT {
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
                RECT {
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

#[test]
fn all_eight_handles_preserve_opposite_edges() {
    for (x, sx) in [(20, 1), (60, 0), (100, 2)] {
        for (y, sy) in [(30, 1), (70, 0), (110, 2)] {
            let mut a = Area {
                start: (100, 110),
                end: (20, 30),
                dragging: false,
            };
            let hit = Resize::hit(a.bounds(), (x, y), 96, false);
            if sx == 0 && sy == 0 {
                assert!(hit.is_none());
                continue;
            }
            let hit = hit.unwrap();
            hit.update(&mut a, (x + 5, y - 6), 200, 200, false);
            assert_eq!(
                a.start,
                (if sx == 1 { 25 } else { 20 }, if sy == 1 { 24 } else { 30 })
            );
            assert_eq!(
                a.end,
                (
                    if sx == 2 { 105 } else { 100 },
                    if sy == 2 { 104 } else { 110 }
                )
            );
        }
    }
}

#[test]
fn moving_preserves_size_at_desktop_edges() {
    let mut area = Area {
        start: (20, 30),
        end: (100, 110),
        dragging: false,
    };
    let drag = Resize::move_from(area.bounds(), (50, 50));
    drag.update(&mut area, (60, 45), 200, 180, true);
    assert_eq!((area.start, area.end), ((30, 25), (110, 105)));
    drag.update(&mut area, (0, 180), 200, 180, false);
    assert_eq!((area.start, area.end), ((0, 100), (80, 180)));
    assert!(!area.dragging);
}

#[test]
fn drag_is_bounded_and_does_not_jump() {
    let mut a = Area {
        start: (20, 30),
        end: (100, 110),
        dragging: false,
    };
    let drag = Resize::hit(a.bounds(), (105, 115), 144, false).unwrap();
    drag.update(&mut a, (105, 115), 200, 200, true);
    assert_eq!(a.end, (100, 110));
    drag.update(&mut a, (0, 0), 200, 200, true);
    assert_eq!(a.end, (21, 31));
    drag.update(&mut a, (200, 200), 200, 200, false);
    assert_eq!(a.end, (195, 195));
    assert!(!a.dragging);
}
