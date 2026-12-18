use std::{io, os::windows::ffi::OsStrExt, path::Path, ptr::null_mut};
use windows_sys::Win32::{Foundation::*, System::Registry::*};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

fn command(path: &Path) -> io::Result<Vec<u16>> {
    let quoted: Vec<_> = [34].into_iter().chain(path.as_os_str().encode_wide())
        .chain([34, 0]).collect();
    if quoted.len() > 260 {
        return Err(io::Error::new(io::ErrorKind::InvalidInput,
            "Move Printerino to a shorter path before enabling startup."));
    }
    Ok(quoted)
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

pub fn enabled() -> io::Result<bool> {
    let mut data = [0u16; 261];
    let mut bytes = std::mem::size_of_val(&data) as u32;
    let code = unsafe {
        RegGetValueW(HKEY_CURRENT_USER, wide(RUN).as_ptr(), wide("Printerino").as_ptr(),
            RRF_RT_REG_SZ, null_mut(), data.as_mut_ptr().cast(), &mut bytes)
    };
    match code {
        ERROR_FILE_NOT_FOUND => Ok(false),
        ERROR_SUCCESS => Ok(&data[..bytes as usize / 2] == command(&std::env::current_exe()?)?),
        _ => Err(io::Error::from_raw_os_error(code as i32)),
    }
}

pub fn set(enable: bool) -> io::Result<()> {
    let key = wide(RUN);
    let name = wide("Printerino");
    let code = if enable {
        let data = command(&std::env::current_exe()?)?;
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr(), REG_SZ,
            data.as_ptr().cast(), (data.len()*2) as u32) }
    } else {
        unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, key.as_ptr(), name.as_ptr()) }
    };
    if code == ERROR_SUCCESS || (!enable && code == ERROR_FILE_NOT_FOUND) {
        Ok(())
    } else {
        Err(io::Error::from_raw_os_error(code as i32))
    }
}

#[test]
fn startup_command_handles_spaces_and_unicode() {
    let path = r"C:\Apps de João\printerino.exe";
    assert_eq!(command(Path::new(path)).unwrap(), wide(&format!("\"{path}\"")));
    assert!(command(Path::new(&"x".repeat(260))).is_err());
}
