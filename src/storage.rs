#![forbid(unsafe_code)]

use std::fs::{self, OpenOptions};
use std::hash::{BuildHasher, RandomState};
use std::io::{self, Write};
use std::path::Path;

// Mouse coordinates in WM_MOUSEMOVE are signed 16-bit values. Limit combined
// memory use of the desktop, preview and blur layers before allocating any.
const MAX_SIDE: usize = i16::MAX as usize;
const MAX_PIXELS: usize = 64 * 1024 * 1024;

pub fn rgba_len(width: usize, height: usize) -> io::Result<usize> {
    if !(1..=MAX_SIDE).contains(&width) || !(1..=MAX_SIDE).contains(&height) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Unsupported screen or image dimensions",
        ));
    }
    width
        .checked_mul(height)
        .filter(|n| *n <= MAX_PIXELS)
        .and_then(|n| n.checked_mul(4))
        .ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                "Image exceeds the capture memory limit",
            )
        })
}

pub fn validate(width: usize, height: usize, pixels: &[u8]) -> io::Result<()> {
    if rgba_len(width, height)? != pixels.len() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Incorrect pixel buffer length",
        ));
    }
    Ok(())
}

pub fn buffer(len: usize) -> io::Result<Vec<u8>> {
    let mut data = Vec::new();
    data.try_reserve_exact(len).map_err(io::Error::other)?;
    data.resize(len, 0);
    Ok(data)
}

// A new file in the destination directory keeps replacement on one volume.
// Never truncate the selected file before the encoder and flush have succeeded.
pub fn save(path: &Path, bytes: &[u8]) -> io::Result<()> {
    replace(path, |out| out.write_all(bytes))
}

fn replace(path: &Path, write: impl FnOnce(&mut fs::File) -> io::Result<()>) -> io::Result<()> {
    if path.file_name().is_none() {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Missing file name",
        ));
    }
    let id = RandomState::new().hash_one(path);
    let temp = path.with_file_name(format!(".printerino-{id:016x}.tmp"));
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&temp)?;
    let result = write(&mut file).and_then(|_| file.sync_all());
    drop(file);
    if let Err(error) = result.and_then(|_| fs::rename(&temp, path)) {
        if let Err(cleanup) = fs::remove_file(&temp) {
            return Err(io::Error::other(format!(
                "{error}. Could not remove temporary file {}: {cleanup}",
                temp.display()
            )));
        }
        return Err(error);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_invalid_sizes_before_allocating() {
        for (w, h) in [(0, 1), (1, 0), (usize::MAX, 4), (32768, 1), (16384, 16384)] {
            assert!(rgba_len(w, h).is_err());
        }
        assert_eq!(rgba_len(7680, 4320).unwrap(), 132710400);
        assert!(validate(2, 1, &[0; 7]).is_err());
        assert!(validate(2, 1, &[0; 9]).is_err());
        assert!(buffer(usize::MAX).is_err());
    }

    #[test]
    fn failed_write_preserves_existing_file() -> io::Result<()> {
        let root =
            std::env::temp_dir().join(format!("printerino-{:x}", RandomState::new().hash_one(0)));
        fs::create_dir(&root)?;
        let path = root.join("test.png");
        save(&path, b"original")?;
        assert!(replace(&path, |file| {
            file.write_all(b"partial")?;
            Err(io::Error::other("simulated disk error"))
        })
        .is_err());
        assert_eq!(fs::read(&path)?, b"original");
        assert_eq!(fs::read_dir(&root)?.count(), 1);
        save(&path, b"complete")?;
        assert_eq!(fs::read(&path)?, b"complete");
        fs::remove_file(path)?;
        fs::remove_dir(root)
    }
}
