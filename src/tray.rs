use super::*;
use windows_sys::Win32::UI::Shell::*;

pub const CAPTURE:u32=WM_APP+1;
pub const END:u32=WM_APP+2;
pub const EVENT:u32=WM_APP+3;
const HOTKEY:i32=1;
const GHOST: u16 = 101;
const LAST_ICON: u16 = 105;

fn next_tray_icon() -> u16 {
    let Some(root) = std::env::var_os("LOCALAPPDATA") else { return GHOST };
    let folder = std::path::PathBuf::from(root).join("Printerino");
    if !folder.is_absolute() || std::fs::create_dir_all(&folder).is_err() {
        return GHOST;
    }
    let path = folder.join("next-icon");
    let mut bytes = [0; 2];
    let current = std::fs::File::open(&path)
        .and_then(|mut file| std::io::Read::read_exact(&mut file, &mut bytes))
        .map(|_| u16::from_le_bytes(bytes))
        .ok()
        .filter(|id| (GHOST..=LAST_ICON).contains(id))
        .unwrap_or(GHOST);
    let next = if current == LAST_ICON { GHOST } else { current + 1 };
    if storage::save(&path, &next.to_le_bytes()).is_err() {
        return GHOST;
    }
    current
}

fn wide(s:&str)->Vec<u16> { s.encode_utf16().chain([0]).collect() }

pub unsafe fn icon(instance:HINSTANCE, small:bool)->HICON {
    // SAFETY: The integer resource ID fits in a WORD. LR_SHARED retains ownership in Windows.
    let size=GetSystemMetrics(if small {SM_CXSMICON} else {SM_CXICON});
    let resource = if small { next_tray_icon() } else { GHOST };
    LoadImageW(instance,resource as *const u16,IMAGE_ICON,size,size,LR_SHARED)
}

pub unsafe fn restart_message()->u32 {
    // SAFETY: Registration copies the terminated string during this call.
    RegisterWindowMessageW(wide("TaskbarCreated").as_ptr())
}

pub struct Tray {
    data:NOTIFYICONDATAW,

    pub registered:bool,
}

impl Tray {
    pub unsafe fn new(hwnd: HWND, instance:HINSTANCE)->Result<Self> {
        // SAFETY: This zero-initializable Win32 record stores only scalar fields,
        // owned arrays and handles borrowed from the live window and module.
        let mut data:NOTIFYICONDATAW=zeroed();
        data.cbSize=size_of::<NOTIFYICONDATAW>() as u32;
        data.hWnd=hwnd;
        data.uID=1;
        data.uFlags=NIF_ICON|NIF_MESSAGE|NIF_TIP;
        data.uCallbackMessage=EVENT;
        data.hIcon=icon(instance,true);

        let mut tray=Self {data,registered:false};
        tray.register();
        if tray.data.hIcon.is_null() || Shell_NotifyIconW(NIM_ADD,&tray.data)==0 {
            return Err("Could not create the Printerino tray icon.".into());
        }
        Ok(tray)
    }

    pub unsafe fn register(&mut self) {
        // SAFETY: The window and hotkey are bound to the same UI thread.
        if !self.registered {
            self.registered=RegisterHotKey(self.data.hWnd,HOTKEY,MOD_NOREPEAT,VK_SNAPSHOT as u32)!=0;
        }
        let tip=if self.registered {"Printerino — Print Screen to capture"}
            else {"Printerino — Click to capture (Print Screen unavailable)"};
        self.data.szTip=[0;128];
        for (slot,c) in self.data.szTip[..127].iter_mut().zip(tip.encode_utf16()) {*slot=c;}
    }

    // SAFETY: Reuse the live record only while the window exists.
    pub unsafe fn restore(&self) {Shell_NotifyIconW(NIM_ADD,&self.data);}

    pub unsafe fn warn(&self) {
        // SAFETY: The terminated strings remain live until the dialog returns.
        MessageBoxW(self.data.hWnd,wide("Print Screen is unavailable. Close other screenshot tools or turn off the Print Screen shortcut for Snipping Tool in Windows Settings, then choose Retry Print Screen from the tray menu. You can still click the tray icon to capture.").as_ptr(),
            wide("Printerino").as_ptr(),MB_OK|MB_ICONINFORMATION);
    }

    pub unsafe fn menu(&mut self) {
        // SAFETY: TrackPopupMenu borrows the menu synchronously. No editor
        // borrow is held during nested dispatch, and the menu is destroyed once.
        let hwnd=self.data.hWnd;
        let menu=CreatePopupMenu();
        if menu.is_null() {return;}
        AppendMenuW(menu,MF_STRING,1,wide("Capture area").as_ptr());
        if !self.registered {AppendMenuW(menu,MF_STRING,2,wide("Retry Print Screen").as_ptr());}
        AppendMenuW(menu,MF_SEPARATOR,0,null_mut());
        let startup = startup::enabled();
        let checked = if matches!(startup, Ok(true)) { MF_CHECKED } else { 0 };
        AppendMenuW(menu,MF_STRING | checked,4,wide("Start with Windows").as_ptr());
        AppendMenuW(menu,MF_SEPARATOR,0,null_mut());
        AppendMenuW(menu,MF_STRING,3,wide("Quit Printerino").as_ptr());
        let mut pos=zeroed();
        if GetCursorPos(&mut pos)==0 {DestroyMenu(menu);return;}
        SetForegroundWindow(hwnd);
        let action=TrackPopupMenu(menu,TPM_RETURNCMD|TPM_RIGHTBUTTON,pos.x,pos.y,0,hwnd,null_mut());
        DestroyMenu(menu);
        PostMessageW(hwnd,WM_NULL,0,0);
        match action {
            1=>{SetTimer(hwnd,1,200,None);}
            2=>{
                self.register();
                Shell_NotifyIconW(NIM_MODIFY,&self.data);
                if !self.registered {self.warn();}
            }
            3=>PostQuitMessage(0),
            4=>if let Err(err)=startup.and_then(|enabled| startup::set(!enabled)) {
                show_error(err.into());
            },
            _=>{}
        }
    }
}

impl Drop for Tray {
    fn drop(&mut self) {
        // SAFETY: Release the thread hotkey and tray registration before the HWND.
        unsafe {
            if self.registered {UnregisterHotKey(self.data.hWnd,HOTKEY);}
            Shell_NotifyIconW(NIM_DELETE,&self.data);
        }
    }
}
