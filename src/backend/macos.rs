use super::{WriteCheck, check_write};
use std::path::PathBuf;

use objc2::{rc::autoreleasepool, runtime::ProtocolObject};
use objc2_app_kit::{NSPasteboard, NSPasteboardItem, NSPasteboardWriting};
use objc2_foundation::{NSArray, NSData, NSString, NSURL};

use crate::{
    Backend, ClipboardAccess, ClipboardBatch, ClipboardChange, ClipboardError, Result,
    StandardFormat, WatchEvent, WatchOptions, WatcherShutdown, WriteError,
    access::{Source, read_source},
};

struct Pasteboard<'a> {
    board: &'a NSPasteboard,
    version: isize,
}

impl Source for Pasteboard<'_> {
    fn begin(&mut self) -> Result<Vec<String>> {
        self.finish()?;
        Ok(self.board.types().map_or_else(Vec::new, |types| {
            types.iter().map(|name| name.to_string()).collect()
        }))
    }

    fn fetch(&mut self, name: &str, limit: usize) -> Result<Vec<u8>> {
        let data = self
            .board
            .dataForType(&NSString::from_str(name))
            .ok_or(ClipboardError::Transfer)?;
        if data.len() > limit {
            return Err(ClipboardError::TooLarge);
        }
        Ok(data.to_vec())
    }

    fn files(&mut self, limit: usize) -> Result<(Vec<PathBuf>, usize)> {
        let items = self
            .board
            .pasteboardItems()
            .ok_or(ClipboardError::Transfer)?;
        let name = NSString::from_str("public.file-url");
        let mut size = 0usize;
        let mut paths = Vec::new();
        for item in &items {
            let Some(value) = item.stringForType(&name) else {
                continue;
            };
            size = size.saturating_add(value.len());
            if size > limit {
                return Err(ClipboardError::TooLarge);
            }
            let url = NSURL::URLWithString(&value).ok_or(ClipboardError::InvalidData)?;
            if url.isFileURL()
                && url.host().is_none_or(|host| {
                    host.is_empty() || host.to_string().eq_ignore_ascii_case("localhost")
                })
                && let Some(path) = url.path()
            {
                paths.push(PathBuf::from(path.to_string()));
            }
        }
        Ok((paths, size))
    }

    fn finish(&mut self) -> Result<()> {
        if self.board.changeCount() == self.version {
            Ok(())
        } else {
            Err(ClipboardError::ChangedDuringRead)
        }
    }
}

impl super::Driver for super::Platform {
    fn new(_: Backend) -> Result<Self> {
        autoreleasepool(|_| {
            let _ = NSPasteboard::generalPasteboard();
            Ok(Self {
                limits: crate::Limits::default(),
            })
        })
    }

    fn read<T>(&mut self, read: impl FnOnce(&mut ClipboardAccess<'_>) -> Result<T>) -> Result<T> {
        autoreleasepool(|_| {
            let board = NSPasteboard::generalPasteboard();
            read_source(
                &mut Pasteboard {
                    board: &board,
                    version: board.changeCount(),
                },
                self.limits,
                read,
            )
        })
    }

    fn clear(&mut self) -> std::result::Result<(), WriteError> {
        autoreleasepool(|_| {
            NSPasteboard::generalPasteboard().clearContents();
            Ok(())
        })
    }

    fn write(
        &mut self,
        batch: &ClipboardBatch,
        current: WriteCheck,
    ) -> std::result::Result<(), WriteError> {
        autoreleasepool(|_| publish_if(&NSPasteboard::generalPasteboard(), batch, current))
    }

    fn watch(
        _: &Backend,
        options: WatchOptions,
        shutdown: &WatcherShutdown,
        on_event: &mut dyn FnMut(WatchEvent<'_>),
    ) -> Result<()> {
        if options.poll_interval.is_zero() {
            return Err(ClipboardError::InvalidInput);
        }
        let mut interval = options.poll_interval;
        let idle = options.idle_poll_interval.max(interval);
        let thread = std::thread::current();
        shutdown.install(move || thread.unpark());
        let mut previous = None;
        while !shutdown.stopped() {
            autoreleasepool(|_| {
                let board = NSPasteboard::generalPasteboard();
                let version = board.changeCount();
                let old = previous.replace(version);
                if old == Some(version) {
                    interval = interval.saturating_mul(2).min(idle);
                    return;
                }
                interval = options.poll_interval;
                if old.is_none() && !options.emit_initial {
                    return;
                }
                if board.types().is_none_or(|types| types.is_empty()) {
                    on_event(WatchEvent::Cleared);
                } else {
                    on_event(WatchEvent::Changed(ClipboardChange(
                        &mut Pasteboard {
                            board: &board,
                            version,
                        },
                        options.limits,
                    )));
                }
            });
            if !shutdown.stopped() {
                std::thread::park_timeout(interval);
            }
        }
        Ok(())
    }
}

fn publish_if(
    board: &NSPasteboard,
    batch: &ClipboardBatch,
    current: WriteCheck,
) -> std::result::Result<(), WriteError> {
    let mut items = vec![NSPasteboardItem::new()];
    for entry in &batch.entries {
        let name = NSString::from_str(&entry.name);
        let data = NSData::with_bytes(&entry.bytes);
        if !items[0].setData_forType(&data, &name) {
            // Only report a combination failure if this exact representation
            // is accepted on its own. Nothing has reached the pasteboard yet.
            if !items[0].types().is_empty() && NSPasteboardItem::new().setData_forType(&data, &name)
            {
                return Err(ClipboardError::UnsupportedCombination.into());
            }
            return Err(ClipboardError::Unsupported.into());
        }
    }
    let file_type = NSString::from_str("public.file-url");
    for (index, path) in batch.paths.iter().enumerate() {
        let metadata = path.metadata().map_err(|_| ClipboardError::InvalidInput)?;
        let path = NSString::from_str(path.to_str().ok_or(ClipboardError::InvalidInput)?);
        let url = NSURL::fileURLWithPath_isDirectory(&path, metadata.is_dir())
            .absoluteString()
            .ok_or(ClipboardError::InvalidInput)?;
        if index != 0 {
            items.push(NSPasteboardItem::new());
        }
        if !items[index].setString_forType(&url, &file_type) {
            if !items[index].types().is_empty()
                && NSPasteboardItem::new().setString_forType(&url, &file_type)
            {
                return Err(ClipboardError::UnsupportedCombination.into());
            }
            return Err(ClipboardError::Unsupported.into());
        }
    }
    let writers: Vec<&ProtocolObject<dyn NSPasteboardWriting>> = items
        .iter()
        .map(|item| ProtocolObject::from_ref(&**item))
        .collect();
    let objects = NSArray::from_slice(&writers);
    check_write(current)?;
    board.clearContents();
    if !board.writeObjects(&objects) {
        return Err(WriteError::Partial(
            batch
                .entries
                .first()
                .map_or(StandardFormat::Files, |e| e.format),
        ));
    }
    if !batch.paths.is_empty() {
        let mut current = Pasteboard {
            board,
            version: board.changeCount(),
        };
        let files = current.files(crate::MAX_READ_BYTES);
        current.finish().map_err(|_| WriteError::Unknown)?;
        if !matches!(files, Ok((paths, _)) if paths == batch.paths) {
            return Err(WriteError::Partial(StandardFormat::Files));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn publish(
        board: &NSPasteboard,
        batch: &ClipboardBatch,
    ) -> std::result::Result<(), WriteError> {
        publish_if(board, batch, Box::new(|| true))
    }

    #[test]
    #[cfg(feature = "image")]
    #[ignore = "requires AppKit's pasteboard server; uses a unique private pasteboard"]
    fn test_private_pasteboard_tiff_and_png_preserve_transparency()
    -> std::result::Result<(), WriteError> {
        autoreleasepool(|_| {
            let board = NSPasteboard::pasteboardWithUniqueName();
            let image = image::DynamicImage::ImageRgba8(image::RgbaImage::from_pixel(
                2,
                1,
                image::Rgba([37, 51, 112, 128]),
            ));
            let mut tiff = std::io::Cursor::new(Vec::new());
            image
                .write_to(&mut tiff, image::ImageFormat::Tiff)
                .map_err(|_| ClipboardError::InvalidData)?;
            for (batch, encoding) in [
                (
                    ClipboardBatch::new().raw("public.tiff", tiff.into_inner()),
                    crate::ImageEncoding::Tiff,
                ),
                (
                    ClipboardBatch::new().image(&image)?,
                    crate::ImageEncoding::Png,
                ),
            ] {
                publish(&board, &batch)?;
                let mut source = Pasteboard {
                    board: &board,
                    version: board.changeCount(),
                };
                let actual = read_source(&mut source, crate::Limits::default(), |access| {
                    access.read_image()?.ok_or(ClipboardError::InvalidData)
                })?;
                assert_eq!(actual.encoding(), encoding);
                assert_eq!(actual.decode()?, image);
            }
            board.clearContents();
            Ok(())
        })
    }

    #[test]
    #[ignore = "requires AppKit's pasteboard server; uses a unique private pasteboard"]
    fn test_private_pasteboard_files_and_interrupted_read() -> std::result::Result<(), WriteError> {
        autoreleasepool(|_| {
            let board = NSPasteboard::pasteboardWithUniqueName();
            let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
            let paths = [root.join("Cargo.toml"), root.join("README.md")];
            let batch = ClipboardBatch::new().files(&paths).text("paths");
            publish(&board, &batch)?;
            let version = board.changeCount();
            assert_eq!(
                publish_if(
                    &board,
                    &ClipboardBatch::new().text("expired"),
                    Box::new(|| false)
                ),
                Err(WriteError::NotWritten(ClipboardError::Cancelled))
            );
            assert_eq!(board.changeCount(), version);
            let missing = ClipboardBatch::new()
                .files([root.join("missing-file")])
                .text("invalid");
            assert_eq!(
                publish(&board, &missing),
                Err(WriteError::NotWritten(ClipboardError::InvalidInput))
            );
            assert_eq!(version, board.changeCount());
            let mut source = Pasteboard {
                board: &board,
                version,
            };
            let actual = read_source(&mut source, crate::Limits::default(), |access| {
                Ok((access.read_files()?, access.read_text()?))
            })?;
            assert_eq!(actual, (Some(paths.to_vec()), Some("paths".into())));
            publish(
                &board,
                &ClipboardBatch::new().text("before").html("<b>before</b>"),
            )?;
            source.version = board.changeCount();
            let mixed = read_source(&mut source, crate::Limits::default(), |access| {
                let text = access.read_text()?;
                assert_eq!(text.as_deref(), Some("before"));
                publish(
                    &board,
                    &ClipboardBatch::new().text("after").html("<b>after</b>"),
                )
                .map_err(|_| ClipboardError::Transfer)?;
                Ok((text, access.read_html()?))
            });
            assert_eq!(mixed, Err(ClipboardError::ChangedDuringRead));
            source.version = board.changeCount();
            assert_eq!(
                read_source(&mut source, crate::Limits::default(), |access| Ok((
                    access.read_text()?,
                    access.read_html()?
                )))?,
                (Some("after".into()), Some("<b>after</b>".into()))
            );
            publish(&board, &ClipboardBatch::new().text("hidden").sensitive())?;
            source.version = board.changeCount();
            assert!(read_source(
                &mut source,
                crate::Limits::default(),
                |access| {
                    assert_eq!(access.read_text()?.as_deref(), Some("hidden"));
                    access.is_sensitive()
                }
            )?);
            board.clearContents();
            Ok(())
        })
    }
}
