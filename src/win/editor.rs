use super::*;
use resize::{Direction, Resize};

type Pos = (i32, i32);
const COLORS: [u32; 6] = [0x4040ff, 0x23daff, 0x69de28, 0xff8020, 0xffffff, 0x000000];
const BUTTONS: [&str; 11] = ["Select area (0)", "Pencil (1)", "Line (2)", "Arrow (3)",
    "Rectangle (4)", "Ellipse (5)", "Text (T)", "Undo (Ctrl+Z)", "Mouse pointer (Ctrl+M)",
    "Copy screenshot to clipboard (Ctrl+C)", "Save screenshot as… (Ctrl+S)"];
const COPY: usize = 9;
const SAVE: usize = 10;
const STEP: i32 = 40;
const PALETTE: i32 = 8 + 9*STEP + 24;
const EXPORT: i32 = PALETTE + COLORS.len() as i32*26 + 12;
const WIDTH: i32 = EXPORT + 2*STEP + 8;
const HEIGHT: i32 = 56;
const TEXT_Y: i32 = 62;

fn button_x(i:usize) -> i32 {
    match i {
        0..=6 => 8 + i as i32*STEP,
        7..=8 => 20 + i as i32*STEP,
        _ => EXPORT + (i-COPY) as i32*STEP,
    }
}

pub(super) unsafe fn rounded(dc:HDC, x:i32, y:i32, w:i32, h:i32, radius:i32, color:u32) {
    // SAFETY: The caller lends a valid DC. Stock objects are restored and never deleted.
    let pen = SelectObject(dc,GetStockObject(NULL_PEN));
    let brush = SelectObject(dc,GetStockObject(DC_BRUSH));
    SetDCBrushColor(dc,color);
    RoundRect(dc,x,y,x+w+1,y+h+1,2*radius,2*radius);
    SelectObject(dc,brush);
    SelectObject(dc,pen);
}
#[derive(Default)]
pub struct Editor {
    resizing: Option<Resize>,
    moving: Option<TextDrag>,
    dpi: u32,
    pressed: Option<usize>,
    pub export_key: Option<u16>,
    pub show_pointer: bool,
    style: lettering::Style,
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
    label: Option<lettering::Label>,
    tool: usize,
    color: u32,
    points: Vec<Pos>,
}

impl Editor {
    pub fn dpi(&self) -> u32 { self.dpi }

    fn grip_at(&self, r: RECT, p: Pos) -> Option<usize> {
        if self.tool != 6 || !(r.left..r.right).contains(&p.0) || !(r.top..r.bottom).contains(&p.1) {
            return None;
        }
        self.strokes.iter().rposition(|stroke| {
            let Some(label) = &stroke.label else {return false};
            let Some(&(x,y)) = stroke.points.first() else {return false};
            if !lettering::anchor_inside(x,y,r) {return false;}
            let g = lettering::grip(x,y,r);
            !label.text.is_empty() && (g.left..g.right).contains(&p.0) && (g.top..g.bottom).contains(&p.1)
        })
    }

    pub fn release_drag(&mut self, area: &mut Area) {
        if let Some(drag)=self.moving.take() {
            if let Some(pos)=self.strokes.get_mut(drag.index).and_then(|s|s.points.first_mut()) {
                *pos=drag.anchor;
            }
        }
        self.resizing=None;
        area.dragging=false;
        self.drawing=false;
        self.selecting=false;
        self.pressed=None;
    }
    pub fn with_dpi(dpi:u32) -> Self { Self {dpi:dpi.clamp(96,768),..Self::default()} }

    fn reserve_edit(&mut self)->bool {
        self.history.len()<4096 && self.history.try_reserve(1).is_ok()
            && self.strokes.len()<2048 && self.strokes.try_reserve(1).is_ok()
    }
    fn finish(&mut self) {
        self.selecting=false;
        let Some(i)=self.active.take() else {return};
        let Some(label)=self.strokes.get(i).and_then(|s|s.label.as_ref()) else {return};
        if label.text.is_empty() {
            self.strokes.remove(i);
            if let Some(old)=self.before.take() {self.history.push(Change::Removed(i,old));}
        } else if let Some(old)=self.before.take() {
            let Some(previous)=old.label.as_ref() else {return};
            if old.color!=self.strokes[i].color || previous.text!=label.text || previous.style!=label.style {
                self.history.push(Change::Edited(i,old));
            }
        } else {self.history.push(Change::Added);}
    }

    fn undo(&mut self) {
        self.selecting=false;
        if let Some(i)=self.active.take() {
            if i>=self.strokes.len() {return;}
            if let Some(old)=self.before.take() {
                let Some(label)=old.label.as_ref() else {return};
                self.style=label.style;
                self.color=COLORS.iter().position(|c|*c==old.color).unwrap_or_default();
                self.strokes[i]=old;
            } else {self.strokes.remove(i);}
            return;
        }
        match self.history.pop() {
            Some(Change::Moved(i,p)) => if let Some(pos)=self.strokes.get_mut(i).and_then(|s|s.points.first_mut()) {*pos=p;},
            Some(Change::Added) => {self.strokes.pop();}
            Some(Change::Edited(i,s)) => if let Some(dest)=self.strokes.get_mut(i) {*dest=s;},
            Some(Change::Removed(i,s)) if i<=self.strokes.len() => self.strokes.insert(i,s),
            _ => {}
        }
    }

    fn update_style(&mut self) {
        if let Some(i)=self.active {
            if let Some(s)=self.strokes.get_mut(i) {
                if let Some(label)=s.label.as_mut() {
                    s.color=COLORS[self.color];
                    label.style=self.style;
                }
            }
        }
    }

    pub fn input(&mut self, c:char) -> bool {
        let Some(i)=self.active else {return false};
        if c.is_control() {return false;}
        let Some(label)=self.strokes.get_mut(i).and_then(|s|s.label.as_mut()) else {return false};
        label.insert(c.encode_utf8(&mut [0;4]));
        true
    }

    fn text_click(&mut self,p:Pos,shift:bool) {
        self.selecting=true;
        if let Some(i)=self.active {
            let Some(s)=self.strokes.get_mut(i) else {return};
            let Some(&(x,y))=s.points.first() else {return};
            let Some(label)=s.label.as_mut() else {return};
            if let Some(pos)=label.hit(p.0-x,p.1-y,false) {
                label.pos=pos;
                if !shift {label.anchor=pos;}
                return;
            }
        }
        self.finish();
        if !self.reserve_edit() {return;}
        self.selecting=true;
        for (i,s) in self.strokes.iter_mut().enumerate().rev() {
            let Some(&(x,y))=s.points.first() else {continue};
            let Some(label)=s.label.as_ref() else {continue};
            if p.1<y || p.0<x-2 {continue;}
            if let Some(pos)=label.hit(p.0-x,p.1-y,false) {
                self.before=Some(s.clone());
                self.active=Some(i);
                self.color=COLORS.iter().position(|c|*c==s.color).unwrap_or_default();
                self.style=label.style;
                let Some(label)=s.label.as_mut() else {return};
                label.pos=pos;
                label.anchor=pos;
                return;
            }
        }
        self.active=Some(self.strokes.len());
        self.strokes.push(Stroke {tool:6,color:COLORS[self.color],points:vec![p],
            label:Some(lettering::Label {text:String::new(),style:self.style,pos:0,anchor:0})});
    }
    pub fn hint(&self) -> Option<&'static str> {
        self.hover.map(|i| BUTTONS[i]).or_else(|| {
            if self.active.is_some() { Some("Enter to confirm   Shift+Enter for a new line   Esc to cancel") }
            else if self.tool == 6 { Some("Click to type or edit   |   Drag the blue handle to move text") }
            else { None }
        })
    }

    pub fn drawing(&self) -> bool { self.drawing }

    pub fn cursor(&self, area: Area, width: i32, height: i32, p: Pos, pencil: HCURSOR) -> HCURSOR {
        let r = area.bounds();
        let (x,y,scale) = self.layout(r,width,height);
        let (dx,dy) = ((p.0-x)*96/scale, (p.1-y)*96/scale);
        let selected = !area.dragging && r.left < r.right && r.top < r.bottom;
        let over_bar = selected && !self.hidden && (0..WIDTH).contains(&dx)
            && (0..HEIGHT).contains(&dy);
        let inside = (r.left..r.right).contains(&p.0) && (r.top..r.bottom).contains(&p.1);
        let controls = selected && !self.hidden && self.tool == 6 && (0..472).contains(&dx)
            && (TEXT_Y..TEXT_Y+46).contains(&dy);
        let edge = self.resizing.or_else(|| {
            if selected { Resize::hit(r,p,self.dpi,self.tool!=0) } else { None }
        });
        let cursor = if self.drawing {return pencil}
            else if self.moving.is_some() {IDC_SIZEALL}
            else if self.selecting {IDC_IBEAM}
            else if over_bar || controls {IDC_HAND}
            else if selected && self.grip_at(r,p).is_some() {IDC_SIZEALL}
            else if let Some(edge)=edge {
                match edge.direction() {
                    Direction::Horizontal=>IDC_SIZEWE,
                    Direction::Move=>IDC_SIZEALL,
                    Direction::Vertical=>IDC_SIZENS,
                    Direction::DownRight=>IDC_SIZENWSE,
                    Direction::UpRight=>IDC_SIZENESW,
                }
            } else if inside && selected && self.tool==0 {IDC_SIZEALL}
            else if inside && selected && self.tool==6 {IDC_IBEAM}
            else if inside && selected && self.tool!=0 {return pencil}
            else {IDC_CROSS};
        // SAFETY: Only shared system cursor identifiers are passed to Windows.
        unsafe { LoadCursorW(null_mut(),cursor) }
    }

    fn layout(&self,r:RECT,width:i32,height:i32) -> (i32,i32,i32) {
        let scale = (self.dpi.max(96) as i32).min(width*96/WIDTH).max(1);
        let w = WIDTH*scale/96;
        let h = (TEXT_Y+56)*scale/96;
        let x = r.left.clamp(0,(width-w).max(0));
        let y = if r.bottom+h<=height { r.bottom+9*scale/96 }
            else if r.top>=h { r.top-h }
            else { (r.bottom-h).max(0) };
        (x,y,scale)
    }

    pub fn key(&mut self, key: u16, ctrl: bool, shift: bool) -> bool {
        if self.moving.is_some() || self.resizing.is_some() {return key!=VK_ESCAPE;}
        if self.drawing { return false; }
        if key == VK_M && (ctrl || self.active.is_none()) {
            self.show_pointer = !self.show_pointer;
            return true;
        }
        if let Some(i)=self.active {
            let Some(label)=self.strokes.get_mut(i).and_then(|s|s.label.as_mut()) else {
                self.active=None;
                self.selecting=false;
                return true;
            };
            match key {
                VK_ESCAPE => self.undo(),
                VK_RETURN if !shift => self.finish(),
                VK_RETURN => label.insert("\n"),
                VK_Z if ctrl => self.undo(),
                VK_B | VK_I | VK_U if ctrl => {
                    self.style.change(if key == VK_B {4} else if key == VK_I {5} else {6});
                    self.update_style();
                }
                VK_TAB => self.hidden = !self.hidden,
                _ => return label.key(key,ctrl,shift),
            }
            return true;
        }
        match key {
            VK_Z if ctrl => self.undo(),
            VK_T | VK_6 if !ctrl => self.tool = 6,
            VK_TAB => { self.hidden = !self.hidden; self.hover = None; }
            VK_0..=VK_5 => self.tool = (key - VK_0) as usize,
            _ => return false,
        }
        true
    }

    pub fn pointer(&mut self, area: &mut Area, width: i32, height: i32, p: Pos, msg: u32) -> bool {
        if msg==WM_LBUTTONDOWN {
            self.release_drag(area);
            self.export_key=None;
        }
        let r = area.bounds();
        if let Some(edge)=self.resizing {
            edge.update(area,p,width,height,msg!=WM_LBUTTONUP);
            if msg==WM_LBUTTONUP {self.resizing=None;}
            return true;
        }
        if let Some(drag)=self.moving {
            if let Some(pos)=self.strokes.get_mut(drag.index).and_then(|s|s.points.first_mut()) {
                *pos=((drag.anchor.0+p.0-drag.origin.0).clamp(r.left,(r.right-16).max(r.left)),
                      (drag.anchor.1+p.1-drag.origin.1).clamp(r.top,(r.bottom-16).max(r.top)));
                if msg==WM_LBUTTONUP && *pos!=drag.anchor {
                    self.history.push(Change::Moved(drag.index,drag.anchor));
                }
            }
            if msg==WM_LBUTTONUP {self.moving=None;}
            return true;
        }
        let selected = r.right > r.left && r.bottom > r.top;
        let (x,y,scale) = self.layout(r,width,height);
        let (dx,dy) = ((p.0-x)*96/scale, (p.1-y)*96/scale);
        let over = selected && !area.dragging && !self.drawing && !self.hidden
            && (0..WIDTH).contains(&dx) && (0..HEIGHT).contains(&dy);
        let hover = (0..BUTTONS.len()).find(|&i| over && (button_x(i)..button_x(i)+STEP).contains(&dx));
        let changed = self.hover != hover;
        self.hover = hover;
        if msg == WM_LBUTTONUP {
            if let Some(button) = self.pressed.take() {
                if hover == Some(button) {
                    self.export_key = Some(if button == COPY { VK_C } else { VK_S });
                }
                return true;
            }
        }
        if msg == WM_LBUTTONDOWN {
            self.pressed = None;
            if selected && !self.hidden && self.tool == 6 && (0..472).contains(&dx)
                && (TEXT_Y..TEXT_Y+46).contains(&dy) {
                if !(8..464).contains(&dx) { return true; }
                let dx = dx - 8;
                let button = if dx < 120 {0} else {1 + (dx-120) as usize / 48};
                if button == 7 { self.finish(); } else {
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
                    Some(i) => { self.finish(); self.tool = i; }
                    None if (PALETTE..EXPORT-12).contains(&dx) => {
                        self.color = ((dx - PALETTE) / 26) as usize;
                        self.update_style();
                    }
                    None => {}
                }
                return true;
            }
            if self.grip_at(r,p).is_some() {
                self.finish();
                if let Some(index)=self.grip_at(r,p) {
                    if self.history.len()<4096 && self.history.try_reserve(1).is_ok() {
                        self.moving=Some(TextDrag{index,origin:p,anchor:self.strokes[index].points[0]});
                    }
                }
                return true;
            }
            if let Some(edge)=Resize::hit(r,p,self.dpi,self.tool!=0) {
                self.resizing=Some(edge);
                area.dragging=true;
                return true;
            }
            if self.tool == 0 && (r.left..r.right).contains(&p.0) && (r.top..r.bottom).contains(&p.1) {
                self.resizing = Some(Resize::move_from(r, p));
                area.dragging = true;
                return true;
            }
            if self.tool == 0 || !selected {
                self.finish();
                self.history.clear();
                self.strokes.clear();
                *area = Area { start: p, end: p, dragging: true };
            } else if (r.left..r.right).contains(&p.0) && (r.top..r.bottom).contains(&p.1) {
                if self.tool == 6 {
                    // SAFETY: Query only the Shift state during this UI click.
                    self.text_click(p,unsafe {GetKeyState(VK_SHIFT as i32)<0});
                    return true;
                }
                if !self.reserve_edit() {return false;}
                self.history.push(Change::Added);
                self.drawing = true;
                self.strokes.push(Stroke { label: None, tool: self.tool, color: COLORS[self.color], points: vec![p] });
            }
        }
        if self.selecting && msg!=WM_LBUTTONDOWN {
            if msg==WM_LBUTTONUP {self.selecting=false;}
            if let Some(i)=self.active {
                let Some(s)=self.strokes.get_mut(i) else {return false};
                let Some(&(x,y))=s.points.first() else {return false};
                let Some(label)=s.label.as_mut() else {return false};
                let Some(pos)=label.hit(p.0-x,p.1-y,true) else {return false};
                label.pos=pos;
                return true;
            }
        }
        if area.dragging {
            area.end = p;
            area.dragging = msg != WM_LBUTTONUP;
            return true;
        }
        if self.drawing {
            if !selected {self.drawing=false;return false;}
            let end = (p.0.clamp(r.left, r.right-1), p.1.clamp(r.top, r.bottom-1));
            let Some(stroke)=self.strokes.last_mut() else {self.drawing=false;return false};
            if stroke.tool != 1 { stroke.points.truncate(1); }
            if stroke.points.last()!=Some(&end) {
                if stroke.points.len()>=32768 || stroke.points.try_reserve(1).is_err() {self.drawing=false;return false;}
                stroke.points.push(end);
            }
            self.drawing = msg != WM_LBUTTONUP;
            return true;
        }
        changed
    }

    // Quarter-pixel coordinates keep stroke widths consistent across display scales.
    unsafe fn icon(dc:HDC, i:usize, x:i32, y:i32, ink:u32) {
        // SAFETY: Restore the borrowed DC before releasing the selected pen.
        let saved=SaveDC(dc);
        if saved==0 {return;}
        SetWindowExtEx(dc,4,4,null_mut());
        let (x,y)=(4*x,4*y);
        let pen=CreatePen(PS_SOLID,7,ink);
        SelectObject(dc,pen);
        SelectObject(dc,GetStockObject(NULL_BRUSH));
        let path=|coords:&[Pos]| {
            let points:Vec<_>=coords.iter().map(|&(a,b)|POINT{x:x+a,y:y+b}).collect();
            Polyline(dc,points.as_ptr(),points.len() as i32);
        };
        match i {
            0 => for a in [-1,1] {for b in [-1,1] {
                path(&[(a*16,b*36),(a*28,b*36),(a*34,b*34),(a*36,b*28),(a*36,b*16)]);
            }},
            1 => {
                path(&[(-36,36),(-31,15),(17,-33),(23,-36),(29,-34),(35,-28),
                        (36,-21),(33,-17),(-15,31),(-36,36)]);
                path(&[(8,-24),(24,-8)]);
            }
            2 => path(&[(-31,31),(31,-31)]),
            3 => {
                path(&[(-30,30),(30,-30)]);
                path(&[(-14,-30),(30,-30),(30,14)]);
            }
            4 => {RoundRect(dc,x-36,y-29,x+37,y+30,16,16);}
            5 => {Ellipse(dc,x-34,y-34,x+35,y+35);}
            6 => {
                path(&[(-30,-19),(-30,-32),(30,-32),(30,-19)]);
                path(&[(0,-32),(0,32)]);
                path(&[(-13,32),(13,32)]);
            }
            7 => {
                path(&[(-12,-36),(-34,-14),(-12,8)]);
                path(&[(-33,-14),(11,-14)]);
                let curve=[POINT{x:x+11,y:y-14},POINT{x:x+43,y:y-14},
                    POINT{x:x+43,y:y+31},POINT{x:x+11,y:y+31}];
                PolyBezier(dc,curve.as_ptr(),4);
                path(&[(11,31),(-12,31)]);
            }
            8 => {
                path(&[(-33,-35),(34,-8),(5,3),(-7,33),(-33,-35)]);
                path(&[(5,3),(34,33)]);
            }
            COPY => {
                path(&[(-25,13),(-30,13),(-35,10),(-36,5),(-36,-28),(-34,-34),
                    (-28,-36),(5,-36),(11,-34),(13,-29),(13,-25)]);
                RoundRect(dc,x-14,y-14,x+37,y+37,16,16);
            }
            SAVE => {
                path(&[(0,-36),(0,11)]);
                path(&[(-18,-6),(0,12),(18,-6)]);
                path(&[(-34,12),(-34,26),(-32,32),(-26,34),(26,34),(32,32),(34,26),(34,12)]);
            }
            _ => {}
        }
        RestoreDC(dc,saved);
        DeleteObject(pen);
    }
    pub unsafe fn toolbar(&self, dc: HDC, r: RECT, width: i32, height: i32) {
        if self.hidden { return; }
        // SAFETY: Keep the temporary layer alive through the final blit.
        let saved = SaveDC(dc);
        if saved==0 {return;}
        let (x,y,scale) = self.layout(r,width,height);
        let h = if self.tool == 6 { TEXT_Y+46 } else { HEIGHT };
        let (w,out_h)=(WIDTH*scale/96,h*scale/96);
        let factor=4.max((scale+47)/48);
        if let Ok(buffer) = Layer::new(dc,WIDTH*factor,h*factor) {
            let tmp = buffer.dc;
            StretchBlt(tmp,0,0,WIDTH*factor,h*factor,dc,x,y,w,out_h,SRCCOPY);
            let map = SaveDC(tmp);
            if map==0 {RestoreDC(dc,saved);return;}
            SetMapMode(tmp,MM_ANISOTROPIC);
            SetWindowExtEx(tmp,1,1,null_mut());
            SetViewportExtEx(tmp,factor,factor,null_mut());
            self.panel(tmp,0,0);
            RestoreDC(tmp,map);
            SetStretchBltMode(dc,HALFTONE);
            SetBrushOrgEx(dc,0,0,null_mut());
            StretchBlt(dc,x,y,w,out_h,tmp,0,0,WIDTH*factor,h*factor,SRCCOPY);
        } else {
            self.panel(dc,x,y);
        }
        RestoreDC(dc,saved);
    }

    unsafe fn panel(&self,dc:HDC,x:i32,y:i32) {
        // SAFETY: Draw within the saved toolbar context with bounded button positions.
        rounded(dc,x,y,WIDTH,HEIGHT,14,0x483d38);
        rounded(dc,x+1,y+1,WIDTH-2,HEIGHT-2,13,0x241e1b);
        if self.tool == 6 { self.style.controls(dc,x,y+TEXT_Y); }
        for at in [button_x(7)-6, PALETTE-6, EXPORT-6] {
            rounded(dc,x+at,y+16,1,24,0,0x483d38);
        }
        SelectObject(dc, GetStockObject(NULL_BRUSH));
        for i in 0..BUTTONS.len() {
            let left = x + button_x(i);
            let enabled = i == self.tool || (i == 8 && self.show_pointer);
            let hover = self.hover == Some(i);
            let fill = if self.pressed == Some(i) { Some(0xb49a51) }
                else if i==SAVE { Some(if hover {0xffeed0} else {0xffca79}) }
                else if enabled { Some(if hover {0x8b5933} else {0x714024}) }
                else if hover { Some(0x544134) }
                else if i==COPY { Some(0x403127) }
                else { None };
            if let Some(bg)=fill {rounded(dc,left+2,y+10,36,36,10,bg);}
            let ink = if i==SAVE {0x311e0c} else if enabled {0xffdb92} else {0xeee6df};
            Self::icon(dc,i,left+STEP/2,y+28,ink);
        }
        for (i,&color) in COLORS.iter().enumerate() {
            let cx = x+PALETTE+i as i32*26+13;
            if i==self.color {
                rounded(dc,cx-12,y+16,24,24,12,0xffffff);
                rounded(dc,cx-10,y+18,20,20,10,0x241e1b);
            } else if color==0 {
                rounded(dc,cx-9,y+19,18,18,9,0x746456);
            }
            rounded(dc,cx-8,y+20,16,16,8,color);
        }
    }
    pub unsafe fn render(&self, dc: HDC, r: RECT, offset: Pos, preview: bool) -> bool {
        // SAFETY: The capture owns the target. Do not modify an unsaved DC.
        let saved = SaveDC(dc);
        if saved==0 {return false;}
        let mut ok=SetViewportOrgEx(dc, offset.0, offset.1, null_mut())!=0
            && IntersectClipRect(dc, r.left, r.top, r.right, r.bottom)!=0
            && !SelectObject(dc, GetStockObject(NULL_BRUSH)).is_null();
        for (index, s) in self.strokes.iter().enumerate() {
            if !ok {break;}
            let (Some(&(x,y)),Some(&(u,v)))=(s.points.first(),s.points.last()) else {ok=false;break;};
            if let Some(label) = &s.label {
                let guide=(preview && self.tool==6 && lettering::anchor_inside(x,y,r)).then(||lettering::grip(x,y,r));
                ok=label.draw(dc,x,y,s.color,guide,preview && self.active == Some(index));
                continue;
            }
            let pen = CreatePen(PS_SOLID, 3, s.color);
            if pen.is_null() {ok=false;break;}
            let old = SelectObject(dc, pen);
            if old.is_null() {DeleteObject(pen);ok=false;break;}

            let (l,t,bx,by) = (x.min(u), y.min(v), x.max(u)+1, y.max(v)+1);
            match s.tool {
                4 => { ok &= Rectangle(dc, l,t,bx,by)!=0; }
                5 => { ok &= Ellipse(dc, l,t,bx,by)!=0; }
                _ => {
                    ok &= MoveToEx(dc,x,y,null_mut())!=0;
                    if s.points.len() == 1 { ok &= LineTo(dc,x+1,y)!=0; }
                    for &(a,b) in &s.points[1..] { ok &= LineTo(dc,a,b)!=0; }
                    if s.tool == 3 {
                        let (dx,dy) = ((u-x) as f64,(v-y) as f64);
                        let len = (dx.hypot(dy)*0.45).min(18.);
                        for angle in [-0.5,0.5] {
                            let a = dy.atan2(dx) + angle;
                            ok &= MoveToEx(dc,u,v,null_mut())!=0;
                            ok &= LineTo(dc,u-(a.cos()*len).round() as i32,v-(a.sin()*len).round() as i32)!=0;
                        }
                    }
                }
            }
            ok &= !SelectObject(dc,old).is_null();
            DeleteObject(pen);
        }
        RestoreDC(dc,saved)!=0 && ok
    }
}

#[test]
fn export_buttons_preserve_selected_text_and_require_release_inside() {
    let mut editor = Editor::default();
    let mut area = Area { start:(20,20), end:(500,300), dragging:false };
    editor.key(VK_T,false,false);
    editor.text_click((50,50),false);
    editor.selecting = false;
    editor.input('A');
    editor.key(VK_A,true,false);
    for (button,key) in [(COPY,VK_C),(SAVE,VK_S)] {
        let p = (20 + button_x(button) + STEP/2,324);
        editor.pointer(&mut area,800,600,p,WM_LBUTTONDOWN);
        editor.pointer(&mut area,800,600,(10,10),WM_LBUTTONUP);
        assert_eq!(editor.export_key,None);
        editor.pointer(&mut area,800,600,p,WM_LBUTTONDOWN);
        assert_eq!(editor.export_key,None);
        editor.pointer(&mut area,800,600,p,WM_LBUTTONUP);
        assert_eq!(editor.export_key.take(),Some(key));
        let label = editor.strokes[editor.active.unwrap()].label.as_ref().unwrap();
        assert_eq!((label.anchor,label.pos),(0,1));
    }
}

#[test]
fn toolbar_hits_and_hints() {
    let mut editor = Editor::default();
    let mut area = Area { start: (20,20), end: (500,300), dragging: false };
    for (i, name) in BUTTONS.iter().enumerate() {
        let p = (20 + button_x(i) + STEP/2, 324);
        editor.pointer(&mut area, 800, 600, p, WM_MOUSEMOVE);
        assert_eq!(editor.hint(), Some(*name));
        editor.pointer(&mut area, 800, 600, p, WM_LBUTTONDOWN);
        assert_eq!(editor.tool, i.min(6));
    }
    for i in 0..COLORS.len() {
        editor.pointer(&mut area, 800, 600, (20+PALETTE+i as i32*26+13,324), WM_LBUTTONDOWN);
        assert_eq!(editor.color, i);
        assert_eq!(editor.hover, None);
        assert!(editor.hint().unwrap().contains("type"));
    }
}


#[test]
fn text_export_and_undo() -> Result<()> {
    // SAFETY: The test owns its temporary drawing context and keeps bundled fonts registered.
    unsafe {
        let _fonts = lettering::Fonts::load()?;
        let desktop = GetDC(null_mut());
        let surface = Layer::new(desktop, 600, 400);
        ReleaseDC(null_mut(),desktop);
        let surface = surface?;
        let mut area = Area {start:(10,10),end:(490,260),dragging:false};
        let mut e = Editor::default();
        e.key(VK_T,false,false);
        e.pointer(&mut area,600,400,(25,20),WM_LBUTTONDOWN);
        for c in "Olá 123".chars() { assert!(e.input(c)); }
        e.key(VK_RETURN,false,true);
        e.input('ç');
        e.key(VK_B,true,false);
        e.pointer(&mut area,600,400,(50,340),WM_LBUTTONDOWN);
        assert_eq!(e.strokes[0].label.as_ref().unwrap().text,"Olá 123\nç");
        let draw = |editor: &Editor, preview| {
            PatBlt(surface.dc,0,0,600,400,BLACKNESS);
            editor.render(surface.dc,area.bounds(),(0,0),preview);
            let mut pixels = Vec::new();
            for y in 20..100 {
                for x in 25..200 { pixels.push(GetPixel(surface.dc,x,y)); }
            }
            pixels
        };
        let exported = draw(&e,false);
        assert!(exported.iter().any(|p| *p != 0));
        let editing = draw(&e,true);
        assert_ne!(exported,editing);
        e.key(VK_RETURN,false,false);
        let confirmed = draw(&e,true);
        assert_ne!(confirmed,editing);
        assert_ne!(confirmed,exported);
        assert_eq!(exported,draw(&e,false));
        e.key(VK_1,false,false);
        assert_eq!(exported,draw(&e,true));
        e.key(VK_Z,true,false);
        assert!(e.strokes.is_empty());
    }
    Ok(())
}



#[test]
fn reopen_and_select_words() -> Result<()> {
    // SAFETY: The test holds registrations for the full editor lifetime.
    let _fonts = unsafe { lettering::Fonts::load()? };
    let mut e=Editor::default();
    e.key(VK_T,false,false);
    for (p,t) in [((20,20),"ação azul"),((20,100),"segunda")] {
        e.text_click(p,false);
        for c in t.chars() {e.input(c);}
        e.finish();
    }
    e.text_click((20,25),false);
    assert_eq!(e.active,Some(0));
    e.key(VK_RIGHT,true,false);
    e.key(VK_RIGHT,true,true);
    e.input('X');
    e.finish();
    assert_eq!(e.strokes[0].label.as_ref().unwrap().text,"ação X");
    assert_eq!(e.strokes[1].label.as_ref().unwrap().text,"segunda");
    e.undo();
    e.text_click((20,25),false);
    e.key(VK_END,false,false);
    e.key(VK_LEFT,true,true);
    e.key(VK_BACK,false,false);
    assert_eq!(e.strokes[0].label.as_ref().unwrap().text,"ação ");
    e.key(VK_ESCAPE,false,false);
    assert_eq!(e.strokes[0].label.as_ref().unwrap().text,"ação azul");
    e.text_click((20,105),false);
    e.key(VK_A,true,false);
    e.key(VK_DELETE,false,false);
    e.finish();
    assert_eq!(e.strokes.len(),1);
    e.undo();
    assert_eq!(e.strokes[1].label.as_ref().unwrap().text,"segunda");
    Ok(())
}



#[test]
#[ignore = "Generate an offline toolbar preview"]
fn toolbar_preview() -> Result<()> {
    // SAFETY: The test owns its temporary drawing context and keeps bundled fonts registered.
    unsafe {
        let _fonts=lettering::Fonts::load()?;
        for scale in [96,144,192] {
            let (w,h)=(720*scale/96,236*scale/96);
            let desktop=GetDC(null_mut());
            let layer=Layer::new(desktop,w,h);
            ReleaseDC(null_mut(),desktop);
            let layer=layer?;
            let dc=layer.dc;
            SetDCBrushColor(dc,0xede6df);
            FillRect(dc,&RECT{left:0,top:0,right:w,bottom:h},GetStockObject(DC_BRUSH));
            let mut editor=Editor::with_dpi(scale as u32);
            editor.tool=1;
            let mut area=Area{start:(36*scale/96,0),end:(600,14*scale/96),dragging:false};
            editor.toolbar(dc,area.bounds(),w,h);
            let (x,y,_)=editor.layout(area.bounds(),w,h);
            for i in 0..BUTTONS.len() {
                let p=(x+(button_x(i)+STEP/2)*scale/96,y+28*scale/96);
                editor.pointer(&mut area,w,h,p,WM_MOUSEMOVE);
                assert_eq!(editor.hover,Some(i));
            }
            editor.hover=None;
            editor.tool=6;
            editor.color=3;
            editor.style.change(4);
            area.end.1=93*scale/96;
            editor.toolbar(dc,area.bounds(),w,h);
            let mut data=Vec::new();
            for y in 0..h {
                for x in 0..w {data.extend_from_slice(&GetPixel(dc,x,y).to_le_bytes()[..3]);}
            }
            let path=if scale==96 {"target/toolbar.png".to_owned()} else {format!("target/toolbar-{}.png",scale*100/96)};
            let mut png=png::Encoder::new(std::fs::File::create(path)?,w as u32,h as u32);
            png.set_color(png::ColorType::Rgb);
            png.set_depth(png::BitDepth::Eight);
            png.write_header()?.write_image_data(&data)?;
        }
    }
    Ok(())
}

#[test]
fn interrupted_drag_and_missing_selection_do_not_panic() {
    let mut editor=Editor::default();
    let mut area=Area::default();
    editor.drawing=true;
    assert!(!editor.pointer(&mut area,800,600,(1,1),WM_MOUSEMOVE));
    editor.active=Some(usize::MAX);
    assert!(!editor.input('a'));
    assert!(editor.key(VK_RETURN,false,false));
    assert!(editor.active.is_none());
}

#[test]
fn moving_text_is_independent_and_undoable_after_resize() {
    let mut e=Editor::default();
    let mut area=Area{start:(100,100),end:(600,400),dragging:false};
    e.key(VK_T,false,false);
    for (p,c) in [((150,160),'A'),((310,240),'B')] {
        e.text_click(p,false);
        e.input(c);
        e.finish();
    }
    for (p,msg) in [((155,150),WM_LBUTTONDOWN),((195,170),WM_MOUSEMOVE),((205,180),WM_LBUTTONUP)] {
        e.pointer(&mut area,900,700,p,msg);
    }
    assert_eq!(e.strokes[0].points,[(200,190)]);
    assert_eq!(e.strokes[1].points,[(310,240)]);
    e.pointer(&mut area,900,700,(100,100),WM_LBUTTONDOWN);
    e.pointer(&mut area,900,700,(80,70),WM_LBUTTONUP);
    assert_eq!(area.start,(80,70));
    assert_eq!(e.strokes[0].points,[(200,190)]);
    e.key(VK_Z,true,false);
    assert_eq!(e.strokes[0].points,[(150,160)]);
    assert_eq!(e.strokes.len(),2);
}
