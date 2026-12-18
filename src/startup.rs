use std::{io, os::windows::ffi::OsStrExt, path::Path, ptr::null_mut};
use windows_sys::Win32::{Foundation::*, System::Registry::*};

const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";

fn command(path: &Path) -> io::Result<Vec<u16>> {
    let quoted: Vec<_> = [34]
        .into_iter()
        .chain(path.as_os_str().encode_wide())
        .chain([34, 0])
        .collect();
    if quoted.len() > 260 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Move Printerino to a shorter path before enabling startup.",
        ));
    }
    Ok(quoted)
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain([0]).collect()
}

pub fn enabled() -> io::Result<bool> {
    let mut data = [0u16; 261];
    let mut bytes = std::mem::size_of_val(&data) as u32;
    // SAFETY: Both terminated names and the writable buffer live through the call.
    // The capacity is supplied in bytes. Verify the returned size before slicing.
    let code = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            wide(RUN).as_ptr(),
            wide("Printerino").as_ptr(),
            RRF_RT_REG_SZ,
            null_mut(),
            data.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    match code {
        ERROR_FILE_NOT_FOUND => Ok(false),
        ERROR_SUCCESS => matches_command(&data, bytes, &command(&std::env::current_exe()?)?),
        _ => Err(io::Error::from_raw_os_error(code as i32)),
    }
}

fn matches_command(data: &[u16], bytes: u32, expected: &[u16]) -> io::Result<bool> {
    let count = bytes as usize / 2;
    if !bytes.is_multiple_of(2) || count == 0 || count > data.len() || data[count - 1] != 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Malformed startup entry",
        ));
    }
    Ok(data[..count] == *expected)
}

pub fn set(enable: bool) -> io::Result<()> {
    let key = wide(RUN);
    let name = wide("Printerino");
    let code = if enable {
        let data = command(&std::env::current_exe()?)?;
        // SAFETY: command limits the terminated UTF-16 buffer to 260 units.
        unsafe {
            RegSetKeyValueW(
                HKEY_CURRENT_USER,
                key.as_ptr(),
                name.as_ptr(),
                REG_SZ,
                data.as_ptr().cast(),
                (data.len() * 2) as u32,
            )
        }
    } else {
        // SAFETY: Both names are live and terminated. Only the named user value is removed.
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
    assert_eq!(
        command(Path::new(path)).unwrap(),
        wide(&format!("\"{path}\""))
    );
    assert!(command(Path::new(&"x".repeat(260))).is_err());
}

#[test]
fn registry_lengths_must_match_the_buffer() {
    for bytes in [0, 1, 3, 6, u32::MAX] {
        assert!(matches_command(&[65, 0], bytes, &[65, 0]).is_err());
    }
    assert!(matches_command(&[65, 66], 4, &[65, 0]).is_err());
    assert!(matches_command(&[65, 0], 4, &[65, 0]).unwrap());
}
