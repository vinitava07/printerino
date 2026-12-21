#![forbid(unsafe_code)]
#![cfg(windows)]
// Opt in only. This test replaces the Windows clipboard with a synthetic image.
#[test]
#[ignore = "Replaces clipboard contents. Run explicitly with cargo test --test clipboard -- --ignored"]
fn clipboard_round_trip() -> Result<(),Box<dyn std::error::Error>> {
    if std::env::var("PRINTERINO_REPLACE_CLIPBOARD").as_deref()!=Ok("yes") {
        return Err("This test requires PRINTERINO_REPLACE_CLIPBOARD=yes".into());
    }
    let (width,height)=(1921,1080);
    let bytes:Vec<u8>=(0..width*height).flat_map(|i|[i as u8,(i/11) as u8,(i%2*255) as u8,255]).collect();
    arboard::Clipboard::new()?.set_image(arboard::ImageData{width,height,bytes:std::borrow::Cow::Borrowed(&bytes)})?;
    let actual=arboard::Clipboard::new()?.get_image()?;
    assert_eq!((actual.width,actual.height),(width,height));
    assert!(actual.bytes.as_ref()==&bytes[..]);
    let _clip=clipboard_win::Clipboard::new()?;
    let mut dib=Vec::new();
    clipboard_win::raw::get_vec(clipboard_win::formats::CF_DIBV5,&mut dib)?;
    let decoded=image::codecs::bmp::BmpDecoder::new_without_file_header(std::io::Cursor::new(dib))?;
    let bitmap=image::DynamicImage::from_decoder(decoded)?.into_rgba8();
    assert_eq!(bitmap.dimensions(),(width as u32,height as u32));
    assert!(bitmap.as_raw()==&bytes);
    Ok(())
}
