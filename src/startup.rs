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

fn registered_command() -> io::Result<Option<Vec<u16>>> {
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
        ERROR_FILE_NOT_FOUND => Ok(None),
        ERROR_SUCCESS => Ok(Some(checked_units(&data, bytes)?.to_vec())),
        _ => Err(io::Error::from_raw_os_error(code as i32)),
    }
}

fn checked_units(data: &[u16], bytes: u32) -> io::Result<&[u16]> {
    let count = bytes as usize / 2;
    if !bytes.is_multiple_of(2)
        || count == 0
        || count > data.len()
        || data[count - 1] != 0
        || data[..count - 1].contains(&0)
    {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Malformed startup entry",
        ));
    }
    Ok(&data[..count])
}

pub fn enabled() -> io::Result<bool> {
    let Some(saved) = registered_command()? else {
        return Ok(false);
    };
    Ok(saved == command(&std::env::current_exe()?)?)
}

// Only migrate the single quoted executable format written by Printerino.
// Never execute, open or require the old path to still exist.
fn needs_repair(saved: Option<&[u16]>, current: &Path) -> io::Result<bool> {
    use std::os::windows::ffi::OsStringExt;
    let Some(saved) = saved else { return Ok(false) };
    let [34, path @ .., 34, 0] = saved else {
        return Ok(false);
    };
    if path.contains(&34) || path.contains(&0) {
        return Ok(false);
    }
    let old = std::path::PathBuf::from(std::ffi::OsString::from_wide(path));
    if !old.is_absolute()
        || !old
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
    {
        return Ok(false);
    }
    Ok(saved != command(current)?)
}

pub fn repair() -> io::Result<()> {
    let saved = registered_command()?;
    if needs_repair(saved.as_deref(), &std::env::current_exe()?)? {
        set(true)?;
    }
    Ok(())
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
        assert!(checked_units(&[65, 0], bytes).is_err());
    }
    assert!(checked_units(&[65, 66], 4).is_err());
    assert!(checked_units(&[65, 0, 0], 6).is_err());
    assert_eq!(checked_units(&[65, 0], 4).unwrap(), &[65, 0]);
}

#[test]
fn startup_migration_preserves_opt_in_and_handles_renames() {
    let current = Path::new(r"D:\Apps de João\Printerino 2.exe");
    assert!(!needs_repair(None, current).unwrap());
    assert!(!needs_repair(Some(&command(current).unwrap()), current).unwrap());
    for old in [
        r"C:\Old\printerino.exe",
        r"D:\Apps de João\Old.EXE",
        r"C:\Old\Printerino 2.exe",
    ] {
        assert!(needs_repair(Some(&command(Path::new(old)).unwrap()), current).unwrap());
    }
    for custom in [
        r#""C:\Old\app.exe" --custom"#,
        r#""relative.exe""#,
        r#""C:\run.cmd""#,
        "",
    ] {
        assert!(!needs_repair(Some(&wide(custom)), current).unwrap());
    }
    assert!(needs_repair(
        Some(&command(current).unwrap()),
        Path::new(&"x".repeat(261))
    )
    .is_err());
}
