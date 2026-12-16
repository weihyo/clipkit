//! Public API contracts that never need access to a desktop.

use clipkit::{Backend, ClipboardBatch, ClipboardError, ClipboardWatcher, WatchOptions};

#[test]
fn test_stop_before_start_is_idempotent_and_never_opens_the_desktop() {
    #[cfg(target_os = "linux")]
    let backend = Backend::X11;
    #[cfg(not(target_os = "linux"))]
    let backend = Backend::Native;
    let watcher =
        ClipboardWatcher::new_with_backend(backend, WatchOptions::default().emit_initial(true));
    let shutdown = watcher.shutdown_handle();
    shutdown.stop();
    shutdown.stop();
    let mut events = 0;
    assert_eq!(watcher.run(|_| events += 1), Ok(()));
    assert_eq!(events, 0);
}

#[test]
fn test_invalid_batch_is_rejected_before_accessing_the_clipboard() {
    for batch in [
        ClipboardBatch::new(),
        ClipboardBatch::new().text("one").text("two"),
        ClipboardBatch::new().files(["relative"]),
        ClipboardBatch::new().raw("bad\0name", vec![1]),
        ClipboardBatch::new().text("bad\0text"),
        ClipboardBatch::new().png(vec![0; 4]),
    ] {
        assert_eq!(batch.validate(), Err(ClipboardError::InvalidInput));
    }
    let batch = ClipboardBatch::new().text("").html("<b>private</b>");
    assert_eq!(batch.validate(), Ok(()));
    assert!(!format!("{batch:?}").contains("private"));
}

#[cfg(feature = "image")]
#[test]
fn test_cached_png_rejects_corrupt_stream_and_obeys_pixel_budget()
-> Result<(), Box<dyn std::error::Error>> {
    use clipkit::{ClipboardImage, ImageEncoding};
    let mut output = std::io::Cursor::new(Vec::new());
    image::DynamicImage::new_rgba8(3, 2).write_to(&mut output, image::ImageFormat::Png)?;
    let mut bytes = output.into_inner();
    ClipboardBatch::new()
        .validated_png(bytes.clone())?
        .validate()?;
    let limit = bytes.len();
    ClipboardBatch::new()
        .validated_png_with_limit(bytes.clone(), limit)?
        .validate()?;
    assert!(matches!(
        ClipboardBatch::new().validated_png_with_limit(bytes.clone(), limit - 1),
        Err(ClipboardError::TooLarge)
    ));
    let payload = ClipboardImage::from_bytes(ImageEncoding::Png, bytes.clone());
    assert_eq!(
        payload.with_decode_limit(23).decode(),
        Err(ClipboardError::TooLarge)
    );
    assert!(
        ClipboardBatch::new()
            .validated_png(bytes[..bytes.len() - 1].to_vec())
            .is_err()
    );
    let pos = bytes
        .windows(4)
        .position(|chunk| chunk == b"IDAT")
        .ok_or("no IDAT")?;
    bytes[pos + 4] ^= 0xff;
    assert!(
        ClipboardBatch::new()
            .validated_png_with_limit(bytes, usize::MAX)
            .is_err()
    );
    Ok(())
}
