//! Opt-in native Windows checks. Use only on a disposable, unsynchronized desktop.

#![cfg(all(windows, feature = "image"))]

use std::path::Path;

use clipkit::{
    Clipboard, ClipboardBatch, ClipboardError, ClipboardImage, ImageEncoding, WriteError,
};

#[test]
#[ignore = "replaces the Windows clipboard; requires a disposable desktop"]
fn test_windows_busy_write_and_native_format_round_trips() -> Result<(), Box<dyn std::error::Error>>
{
    assert_eq!(std::env::var("CLIPKIT_TEST_DESKTOP")?, "windows");
    let mut clipboard = Clipboard::new()?;
    let text = "first\r\n中文 🪴";
    let html = "<html><body><!--StartFragment--><b>中文</b><!--EndFragment--></body></html>";
    let rtf = r"{\rtf1 test}";
    clipboard.write(&ClipboardBatch::new().text(text).html(html).rtf(rtf))?;

    // Hold the clipboard on another thread for the entire retry window.
    let lock = clipboard_win::Clipboard::new_attempts(10).map_err(|_| "cannot hold clipboard")?;
    let busy =
        std::thread::spawn(|| Clipboard::new()?.write(&ClipboardBatch::new().text("blocked")))
            .join()
            .map_err(|_| "writer panicked")?;
    drop(lock);
    assert_eq!(busy, Err(WriteError::NotWritten(ClipboardError::Busy)));
    assert_eq!(
        clipboard.read(|a| Ok((a.read_text()?, a.read_html()?, a.read_rtf()?)))?,
        (
            Some(text.to_owned()),
            Some(html.to_owned()),
            Some(rtf.to_owned())
        )
    );

    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let paths = [root.join("README.md"), root.join("Cargo.toml")];
    clipboard.write(&ClipboardBatch::new().files(&paths).text("fallback"))?;
    assert_eq!(
        clipboard.read(|a| Ok((a.read_files()?, a.read_text()?)))?,
        (Some(paths.to_vec()), Some("fallback".into()))
    );

    let image = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
        2,
        1,
        image::Rgba([21, 41, 92, 123]),
    ));
    clipboard.write(&ClipboardBatch::new().image(&image)?)?;
    let (png, dib) = clipboard.read(|a| Ok((a.read_image()?, a.read_raw("CF_DIBV5")?)))?;
    let png = png.ok_or("missing PNG")?;
    assert_eq!(png.encoding(), ImageEncoding::Png);
    assert_eq!(png.decode()?, image);
    assert_eq!(
        ClipboardImage::from_bytes(ImageEncoding::Dib, dib.ok_or("missing DIBV5")?).decode()?,
        image
    );
    clipboard.write(
        &ClipboardBatch::new()
            .validated_png(png.into_bytes())?
            .sensitive(),
    )?;
    assert_eq!(
        clipboard.write_if(&ClipboardBatch::new().text("obsolete"), || false),
        Err(WriteError::NotWritten(ClipboardError::Cancelled))
    );
    let (dib, sensitive) = clipboard.read(|a| Ok((a.read_raw("CF_DIBV5")?, a.is_sensitive()?)))?;
    assert!(sensitive);
    assert_eq!(
        ClipboardImage::from_bytes(ImageEncoding::Dib, dib.ok_or("missing fallback bitmap")?)
            .decode()?,
        image
    );
    clipboard.clear()?;
    Ok(())
}
