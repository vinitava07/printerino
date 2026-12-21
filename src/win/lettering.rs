use super::*;

const FACES: [&str; 3] = ["Lato", "PT Serif", "Space Mono"];

pub struct Fonts(Vec<HANDLE>);

impl Fonts {
    pub unsafe fn load() -> Result<Self> {
        // SAFETY: Only bundled, immutable font bytes are passed here. Windows copies
        // the bytes synchronously and writes the count to a live u32.
        let files: [&[u8]; 3] = [
            include_bytes!("../../fonts/Lato.ttf"),
            include_bytes!("../../fonts/PTSerif.ttf"),
            include_bytes!("../../fonts/SpaceMono.ttf"),
        ];
        let mut fonts = Self(Vec::with_capacity(files.len()));
        for file in files {
            let count = std::cell::Cell::new(0u32);
            let handle = AddFontMemResourceEx(file.as_ptr().cast(), u32::try_from(file.len())?,
                null_mut(), count.as_ptr());
            if handle.is_null() { return Err("Could not load the bundled fonts".into()); }
            fonts.0.push(handle);
            if count.get()==0 {return Err("The font contains no usable faces".into());}
        }
        Ok(fonts)
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        // SAFETY: Every successful registration contributes one owned handle.
        for h in self.0.drain(..) { unsafe { RemoveFontMemResourceEx(h); } }
    }
}

#[derive(Clone, Copy, PartialEq)]
pub struct Style {
    face: usize,
    size: i32,
    bold: bool,
    italic: bool,
    underline: bool,
}

impl Default for Style {
    fn default() -> Self {
        Self { face: 0, size: 28, bold: false, italic: false, underline: false }
    }
}

#[derive(Clone)]
pub struct Label {
    pub pos: usize,
    pub anchor: usize,
    pub text: String,
    pub style: Style,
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

    pub(super) unsafe fn ui_font() -> HFONT {
        Self { size:14, ..Self::default() }.font()
    }

    unsafe fn font(self) -> HFONT {
        // SAFETY: Choose a bundled face and retain the terminated name through CreateFontW.
        let name: Vec<u16> = FACES.get(self.face).unwrap_or(&FACES[0]).encode_utf16().chain([0]).collect();
        CreateFontW(-self.size, 0, 0, 0, if self.bold {700} else {400},
            self.italic as u32, self.underline as u32, 0, 0, 0, 0,
            ANTIALIASED_QUALITY as u32, 0, name.as_ptr())
    }

    pub unsafe fn controls(self, dc: HDC, x: i32, y: i32) {
        // SAFETY: The panel lends its DC. Unselect each temporary font before deletion.
        let size = format!("{} px", self.size);
        let labels = [FACES[self.face], "−", &size, "+", "B", "I", "U", "OK"];
        let flags = [false,false,false,false,self.bold,self.italic,self.underline,true];
        SetBkMode(dc, TRANSPARENT as i32);
        SetTextColor(dc, 0xffffff);
        editor::rounded(dc,x,y,472,46,13,0x483d38);
        editor::rounded(dc,x+1,y+1,470,44,12,0x241e1b);
        let (x,y)=(x+8,y+5);
        for (i, label) in labels.iter().enumerate() {
            let left = x + if i == 0 {0} else {120 + (i as i32 - 1)*48};
            let mut rect = RECT {left, top:y, right:left+if i==0 {120} else {48}, bottom:y+36};
            let bg = if i==7 {0xffca79} else if flags[i] {0x714024} else {0x403127};
            editor::rounded(dc,left+2,y+2,rect.right-left-4,32,8,bg);
            SetTextColor(dc,if i==7 {0x311e0c} else {0xf6eee6});
            let font = Style { face: if i==0 {self.face} else if i==5 {1} else {0}, size:if i==2 {13} else {15},
                bold:i==4, italic:i==5, underline:i==6 }.font();
            let old = SelectObject(dc,font);
            let text: Vec<u16> = label.encode_utf16().collect();
            DrawTextW(dc,text.as_ptr(),text.len() as i32,&mut rect,DT_CENTER|DT_VCENTER|DT_SINGLELINE);
            SelectObject(dc,old);
            DeleteObject(font);
        }
    }
}

pub fn anchor_inside(x:i32,y:i32,r:RECT)->bool {
    (r.left..r.right).contains(&x) && (r.top..r.bottom).contains(&y)
}

pub fn grip(x:i32,y:i32,r:RECT)->RECT {
    let mut left=x;
    let mut top=y-17;
    if top<r.top && x>=r.left+30 {
        left=x-30;
        top=y;
    }
    left=left.clamp(r.left,(r.right-24).max(r.left));
    top=top.clamp(r.top,(r.bottom-14).max(r.top));
    RECT{left,top,right:left+24,bottom:top+14}
}

impl Label {
    fn valid(&self) -> bool {
        self.text.is_char_boundary(self.pos) && self.text.is_char_boundary(self.anchor)
    }

    fn range(&self) -> std::ops::Range<usize> {
        self.anchor.min(self.pos)..self.anchor.max(self.pos)
    }

    pub fn insert(&mut self, value: &str) {
        if !self.valid() {return;}
        let range = self.range();
        let Some(len) = (self.text.len()-range.len()).checked_add(value.len()) else {return};
        if len > 8192 || value.contains('\0') {return;}
        let mut next=String::new();
        if next.try_reserve_exact(len).is_err() {return;}
        next.push_str(&self.text[..range.start]);
        next.push_str(value);
        let pos=next.len();
        next.push_str(&self.text[range.end..]);
        if next.split('\n').count()>256 {return;}
        self.text=next;
        self.pos=pos;
        self.anchor=pos;
    }

    fn step(&self, right: bool, word: bool) -> usize {
        let mut i = self.pos;
        if right {
            let mut chars = self.text[i..].chars().peekable();
            if let Some(first) = chars.next() {
                i += first.len_utf8();
                if word {
                    let kind = |c:char| c.is_alphanumeric() || c == '_';
                    if !first.is_whitespace() {
                        while let Some(c) = chars.next_if(|c| !c.is_whitespace() && kind(*c)==kind(first)) {
                            i += c.len_utf8();
                        }
                    }
                    while let Some(c) = chars.next_if(|c| c.is_whitespace()) { i += c.len_utf8(); }
                }
            }
        } else {
            let mut chars = self.text[..i].chars().rev().peekable();
            if word {
                while let Some(c) = chars.next_if(|c| c.is_whitespace()) { i -= c.len_utf8(); }
            }
            if let Some(first) = chars.next() {
                i -= first.len_utf8();
                if word {
                    let kind = |c:char| c.is_alphanumeric() || c == '_';
                    while let Some(c) = chars.next_if(|c| !c.is_whitespace() && kind(*c)==kind(first)) {
                        i -= c.len_utf8();
                    }
                }
            }
        }
        i
    }

    pub fn key(&mut self, key:u16, ctrl:bool, shift:bool) -> bool {
        if !self.valid() {return true;}
        let range = self.range();
        let start = self.text[..self.pos].rfind('\n').map_or(0,|i|i+1);
        let end = self.text[self.pos..].find('\n').map_or(self.text.len(),|i|self.pos+i);
        match key {
            VK_A if ctrl => { self.anchor=0; self.pos=self.text.len(); return true; }
            VK_C | VK_X if ctrl => {
                if range.is_empty() { return false; }
                if arboard::Clipboard::new().and_then(|mut cb| cb.set_text(self.text[range].to_owned())).is_ok()
                    && key==VK_X { self.insert(""); }
                return true;
            }
            VK_V if ctrl => {
                if let Ok(text)=arboard::Clipboard::new().and_then(|mut cb|cb.get_text()) {
                    if text.len()>16384 {return true;}
                    self.insert(&text.replace("\r\n","\n").replace('\r',"\n"));
                }
                return true;
            }
            VK_BACK | VK_DELETE => {
                if range.is_empty() { self.pos=self.step(key==VK_DELETE,ctrl); }
                self.insert("");
            }
            VK_HOME => self.pos=if ctrl {0} else {start},
            VK_END => self.pos=if ctrl {self.text.len()} else {end},
            VK_LEFT | VK_RIGHT => {
                let right=key==VK_RIGHT;
                self.pos=if !shift && !ctrl && !range.is_empty() {
                    if right {range.end} else {range.start}
                } else {self.step(right,ctrl)};
            }
            VK_UP | VK_DOWN => {
                let col=self.text[start..self.pos].chars().count();
                let line=if key==VK_UP {
                    if start==0 {0} else {self.text[..start-1].rfind('\n').map_or(0,|i|i+1)}
                } else {(end+1).min(self.text.len())};
                let row=self.text[line..].split('\n').next().unwrap_or_default();
                self.pos=line+row.char_indices().nth(col).map_or(row.len(),|(i,_)|i);
            }
            _ => return false,
        }
        if !shift {self.anchor=self.pos;}
        true
    }

    unsafe fn width(dc:HDC, s:&str) -> i32 {
        if s.is_empty() {return 0;}
        // SAFETY: Input is a bounded UTF-8 label. Count and pointer refer to the same UTF-16 slice.
        let units:Vec<_>=s.encode_utf16().collect();
        let mut size=zeroed();
        GetTextExtentPoint32W(dc,units.as_ptr(),units.len() as i32,&mut size);
        size.cx
    }

    pub fn hit(&self, x:i32, y:i32, drag:bool) -> Option<usize> {
        // SAFETY: The temporary DC stays on this thread. Each advance array
        // has exactly one writable slot per UTF-16 code unit, including pairs.
        unsafe {
            let dc=CreateCompatibleDC(null_mut());
            if dc.is_null() {return None;}
            let font=self.style.font();
            if font.is_null() {DeleteDC(dc);return None;}
            let old=SelectObject(dc,font);
            let mut metrics=zeroed();
            let measured=!old.is_null() && GetTextMetricsW(dc,&mut metrics)!=0;
            let h=metrics.tmHeight.clamp(1,1024);
            let mut offset=0;
            let mut result=None;
            for (row,line) in self.text.split('\n').enumerate() {
                if !measured {break;}
                let top=row as i32*h;
                if (top..top+h).contains(&y) {
                    if drag || (-2..=Self::width(dc,line)+5).contains(&x) {
                        let units:Vec<_>=line.encode_utf16().collect();
                        let mut widths=vec![0;units.len()];
                        let mut size=zeroed();
                        let mut fit=0;
                        if !units.is_empty() && GetTextExtentExPointW(dc,units.as_ptr(),units.len() as i32,
                                i32::MAX,&mut fit,widths.as_mut_ptr(),&mut size)==0 {break;}
                        let mut prev=0;
                        let mut idx=line.len();
                        let mut unit=0;
                        for (i,c) in line.char_indices() {
                            unit+=c.len_utf16();
                            let next=widths[unit-1];
                            if i64::from(x) < (i64::from(prev)+i64::from(next))/2 {idx=i;break;}
                            prev=next;
                        }
                        result=Some(offset+idx);
                    }
                    break;
                }
                offset+=line.len()+1;
            }
            if !old.is_null() {SelectObject(dc,old);}
            DeleteDC(dc);
            DeleteObject(font);
            result.or_else(||drag.then_some(if y<0 {0} else {self.text.len()}))
        }
    }

    pub unsafe fn draw(&self, dc:HDC, x:i32, mut y:i32, color:u32, guide:Option<RECT>, active:bool) -> bool {
        // SAFETY: Render only valid UTF-8 selections, with initialized metrics,
        // bounded line counts and a font owned for this draw call.
        if !self.valid() {return false;}
        let font=self.style.font();
        if font.is_null() {return false;}
        let old=SelectObject(dc,font);
        if old.is_null() {DeleteObject(font);return false;}
        SetTextColor(dc,color);
        SetBkMode(dc,TRANSPARENT as i32);
        let mut metrics=zeroed();
        if GetTextMetricsW(dc,&mut metrics)==0 || !(1..=1024).contains(&metrics.tmHeight) {
            SelectObject(dc,old);
            DeleteObject(font);
            return false;
        }
        let mut ok=true;
        if let Some(handle)=guide {
            let mut width = 14;
            let mut bottom = y;
            for line in self.text.split('\n') {
                width = width.max(Self::width(dc,line));
                bottom += metrics.tmHeight;
            }
            let rect = RECT { left:x-5, top:y-3, right:x+width+6, bottom:bottom+3 };
            let saved = SaveDC(dc);
            if saved==0 {SelectObject(dc,old); DeleteObject(font);return false;}
            // SAFETY: Both outlines use the existing saved, clipped preview DC.
            // No handle geometry reaches the export path.
            for (mut rect,solid) in [(rect,active),(handle,true)] {
                if solid {
                    let brush = GetStockObject(DC_BRUSH);
                    SetDCBrushColor(dc, 0x52301a);
                    FrameRect(dc, &rect, brush);
                    InflateRect(&mut rect,-1,-1);
                    SetDCBrushColor(dc, 0xffc53a);
                    FrameRect(dc, &rect, brush);
                } else {
                    let pen = CreatePen(PS_DOT, 1, 0xffede0);
                    let prev = SelectObject(dc,pen);
                    SelectObject(dc, GetStockObject(NULL_BRUSH));
                    SetBkMode(dc, OPAQUE as i32);
                    SetBkColor(dc, 0x715849);
                    Rectangle(dc,rect.left,rect.top,rect.right,rect.bottom);
                    SelectObject(dc,prev);
                    DeleteObject(pen);
                }
            }
            RestoreDC(dc,saved);
        }
        let mut offset=0;
        let sel=self.range();
        for line in self.text.split('\n') {
            let end=offset+line.len();
            let at=|i:usize| x+Self::width(dc,&line[..i.clamp(offset,end)-offset]);
            let units:Vec<_>=line.encode_utf16().collect();
            if !units.is_empty() && TextOutW(dc,x,y,units.as_ptr(),units.len() as i32)==0 {ok=false;break;}
            if active && sel.start<end+1 && sel.end>offset && !sel.is_empty() {
                let left=at(sel.start);
                let right=at(sel.end)+if sel.end>end {4} else {0};
                let rect=RECT{left,top:y,right,bottom:y+metrics.tmHeight};
                SetDCBrushColor(dc,0xb65c19);
                FillRect(dc,&rect,GetStockObject(DC_BRUSH));
                SetTextColor(dc,0xffffff);
                if !units.is_empty() { ExtTextOutW(dc,x,y,ETO_CLIPPED,&rect,units.as_ptr(),units.len() as u32,null_mut()); }
                SetTextColor(dc,color);
            }
            if active && (offset..=end).contains(&self.pos) {
                let left=at(self.pos);
                SetDCBrushColor(dc,color);
                FillRect(dc,&RECT{left,top:y,right:left+2,bottom:y+metrics.tmHeight},GetStockObject(DC_BRUSH));
            }
            y+=metrics.tmHeight;
            offset=end+1;
        }
        SelectObject(dc,old);
        DeleteObject(font);
        ok
    }
}
#[test]
fn free_fonts_resolve_by_name() -> Result<()> {
    // SAFETY: Keep registrations alive while testing the owned temporary DC and font handles.
    unsafe {
        let _fonts = Fonts::load()?;
        let dc = CreateCompatibleDC(null_mut());
        for (face, name) in FACES.iter().enumerate() {
            let font = Style {face, ..Style::default()}.font();
            let old = SelectObject(dc,font);
            let mut buf = [0;64];
            GetTextFaceW(dc,64,buf.as_mut_ptr());
            SelectObject(dc,old);
            DeleteObject(font);
            assert_eq!(String::from_utf16_lossy(&buf[..buf.iter().position(|c| *c==0).unwrap()]),*name);
        }
        DeleteDC(dc);
    }
    Ok(())
}

#[test]
fn invalid_edits_leave_text_unchanged() {
    let mut label=Label{text:"é".into(),pos:1,anchor:0,style:Style::default()};
    label.insert("invalid boundary");
    assert_eq!(label.text,"é");
    label.pos=2;
    for bad in ["x".repeat(8193), "\n".repeat(256), "a\0b".into()] {
        label.insert(&bad);
        assert_eq!(label.text,"é");
        assert_eq!((label.pos,label.anchor),(2,0));
    }
    label.insert("😀");
    assert_eq!(label.pos,4);
}
