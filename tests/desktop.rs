//! Destructive native regression, never enabled on personal desktops.

#![cfg(all(target_os = "linux", feature = "image", feature = "wayland"))]

use std::{path::PathBuf, sync::mpsc, time::Duration};

use clipkit::{
    Backend, Clipboard, ClipboardBatch, ClipboardError, ClipboardWatcher, Limits, WatchEvent,
    WatchOptions, WriteError,
};

type TestResult = Result<(), Box<dyn std::error::Error>>;

#[test]
#[ignore = "changes the clipboard: requires a disposable X server or native Wayland compositor"]
fn test_native_selection_multiformat_large_transfer_and_repeated_png() -> TestResult {
    let backend = Backend::detect()?;
    let expected = std::env::var("CLIPKIT_TEST_DESKTOP")?;
    assert!(matches!(
        (expected.as_str(), &backend),
        ("x11", Backend::X11) | ("wayland", Backend::Wayland(_))
    ));
    let mut writer = Clipboard::new_with_backend(backend.clone())?;
    let mut reader = Clipboard::new_with_backend(backend.clone())?;
    assert_eq!(
        backend.capabilities().requires_owner,
        matches!(backend, Backend::X11)
    );
    writer.set_text("previous")?;
    assert_eq!(
        writer.write_if(&ClipboardBatch::new().text("obsolete"), || false),
        Err(WriteError::NotWritten(ClipboardError::Cancelled))
    );
    assert_eq!(reader.get_text()?.as_deref(), Some("previous"));
    let mut limits = Limits::default();
    limits.read_bytes = 7;
    reader = reader.with_limits(limits);
    assert_eq!(reader.get_text(), Err(ClipboardError::TooLarge));
    reader = reader.with_limits(Limits::default());
    writer.write(
        &ClipboardBatch::new()
            .html("<i>html first</i>")
            .text("plain")
            .sensitive(),
    )?;
    assert_eq!(
        reader.read(|a| Ok((a.read_raw("STRING")?, a.is_sensitive()?)))?,
        (Some(b"plain".to_vec()), true)
    );
    writer.set_text("caf\u{e9}")?;
    assert_eq!(
        reader.read(|a| Ok((a.read_raw("STRING")?, a.is_sensitive()?)))?,
        (Some(b"caf\xe9".to_vec()), false)
    );
    check_related_formats(&backend, &mut writer, &mut reader)?;
    check_fallback(&mut writer, &mut reader)?;
    check_watcher(backend, &mut writer)
}

fn check_related_formats(
    backend: &Backend,
    writer: &mut Clipboard,
    reader: &mut Clipboard,
) -> TestResult {
    let text = "first\n中文 🪴";
    writer.write(
        &ClipboardBatch::new()
            .text(text)
            .html("<p>中文</p>")
            .rtf("{\\rtf1 test}"),
    )?;
    let actual = reader.read(|a| Ok((a.read_text()?, a.read_html()?, a.read_rtf()?)))?;
    assert_eq!(
        actual,
        (
            Some(text.into()),
            Some("<p>中文</p>".into()),
            Some("{\\rtf1 test}".into())
        )
    );

    if matches!(backend, Backend::X11) {
        let mixed = reader.read(|access| {
            let first = access.read_text()?;
            assert_eq!(first.as_deref(), Some(text));
            writer
                .write(&ClipboardBatch::new().text("next").html("<b>next</b>"))
                .map_err(|_| ClipboardError::Transfer)?;
            Ok((first, access.read_html()?))
        });
        assert_eq!(mixed, Err(ClipboardError::ChangedDuringRead));
        assert_eq!(
            reader.read(|access| Ok((access.read_text()?, access.read_html()?)))?,
            (Some("next".into()), Some("<b>next</b>".into()))
        );
    }

    if matches!(backend, Backend::X11) {
        check_incr_snapshot(writer)?;
        assert_eq!(reader.get_text()?.as_deref(), Some("replacement"));
    }

    let paths = ["/tmp/a%20b #?.txt", "/tmp/中文"];
    writer.write(&ClipboardBatch::new().files(paths).text(paths.join("\n")))?;
    assert_eq!(
        reader.read(|access| Ok((access.read_files()?, access.read_text()?)))?,
        (
            Some(paths.map(PathBuf::from).to_vec()),
            Some(paths.join("\n"))
        )
    );
    let large = "1234567é".repeat(300_000);
    writer.write(&ClipboardBatch::new().text(large.clone()))?;
    assert_eq!(reader.get_text()?.as_deref(), Some(large.as_str()));
    Ok(())
}

// An independent requestor may still be consuming the previous selection
// when the same owner window publishes a much shorter replacement.
fn check_incr_snapshot(writer: &mut Clipboard) -> TestResult {
    use x11rb::{
        CURRENT_TIME,
        connection::Connection as _,
        protocol::{
            Event,
            xproto::{
                AtomEnum, ConnectionExt as _, CreateWindowAux, EventMask, Property, WindowClass,
            },
        },
    };
    let original = "old data".repeat(100_000);
    writer.set_text(original.clone())?;
    let (conn, screen) = x11rb::connect(None)?;
    let atom = |name: &[u8]| -> Result<_, Box<dyn std::error::Error>> {
        Ok(conn.intern_atom(false, name)?.reply()?.atom)
    };
    let requestor = conn.generate_id()?;
    let root = conn.setup().roots[screen].root;
    conn.create_window(
        0,
        requestor,
        root,
        0,
        0,
        1,
        1,
        0,
        WindowClass::INPUT_OUTPUT,
        0,
        &CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE),
    )?
    .check()?;
    let property = atom(b"CLIPKIT_TEST")?;
    let incr = atom(b"INCR")?;
    let utf8 = atom(b"UTF8_STRING")?;
    conn.convert_selection(requestor, atom(b"CLIPBOARD")?, utf8, property, CURRENT_TIME)?
        .check()?;
    let start = std::time::Instant::now();
    let mut bytes = Vec::new();
    let mut announced = false;
    loop {
        if start.elapsed() > Duration::from_secs(3) {
            return Err("timed out receiving INCR".into());
        }
        let Some(event) = conn.poll_for_event()? else {
            std::thread::sleep(Duration::from_millis(1));
            continue;
        };
        if !matches!(event, Event::PropertyNotify(change)
            if change.atom == property && change.state == Property::NEW_VALUE)
        {
            continue;
        }
        let chunk = conn
            .get_property(true, requestor, property, AtomEnum::ANY, 0, 256 * 1024)?
            .reply()?;
        if !announced {
            assert_eq!(chunk.type_, incr);
            announced = true;
            continue;
        }
        assert_eq!(chunk.type_, utf8);
        if chunk.value.is_empty() {
            break;
        }
        if bytes.is_empty() {
            writer.set_text("replacement")?;
        }
        bytes.extend_from_slice(&chunk.value);
    }
    assert_eq!(bytes.len(), original.len());
    assert!(bytes == original.as_bytes());
    Ok(())
}

fn check_fallback(writer: &mut Clipboard, reader: &mut Clipboard) -> TestResult {
    let pixels = image::DynamicImage::new_rgba8(3, 2);
    let mut webp = std::io::Cursor::new(Vec::new());
    pixels.write_to(&mut webp, image::ImageFormat::WebP)?;
    writer.write(
        &ClipboardBatch::new()
            .raw("image/png", vec![1, 2, 3])
            .raw("image/webp", webp.into_inner()),
    )?;
    let candidates = reader.read(|a| {
        a.read_image_with_fallback()?
            .ok_or(ClipboardError::InvalidData)
    })?;
    writer.set_text("different selection")?;
    assert_eq!(candidates.decode()?, pixels);
    Ok(())
}

fn check_watcher(backend: Backend, writer: &mut Clipboard) -> TestResult {
    writer.clear()?;
    let watcher =
        ClipboardWatcher::new_with_backend(backend, WatchOptions::default().emit_initial(true));
    let shutdown = watcher.shutdown_handle();
    let (tx, rx) = mpsc::channel();
    let thread = std::thread::spawn(move || {
        watcher.run(|event| {
            let result = match event {
                WatchEvent::Cleared => Ok(None),
                WatchEvent::Changed(change) => change
                    .read(|access| access.read_image()?.ok_or(ClipboardError::InvalidData))
                    .and_then(|image| image.decode().map(Some)),
                _ => return,
            };
            let _ = tx.send(result);
        })
    });
    let result = (|| -> TestResult {
        let receive = || rx.recv_timeout(Duration::from_secs(4));
        assert_eq!(receive()??, None);
        for width in [1, 2] {
            let image = image::DynamicImage::new_rgba8(width, 3);
            writer.write(&ClipboardBatch::new().image(&image)?)?;
            assert_eq!(receive()??, Some(image));
        }
        Ok(())
    })();
    shutdown.stop();
    shutdown.stop();
    thread.join().map_err(|_| "watcher panicked")??;
    result
}
