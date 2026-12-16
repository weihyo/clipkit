use std::{num::NonZeroU32, os::windows::ffi::OsStrExt as _, path::PathBuf, ptr};

use clipboard_win::{Clipboard as Lock, Monitor, formats, raw};
use windows_sys::Win32::{
    Foundation::HWND,
    UI::WindowsAndMessaging::{CreateWindowExW, DestroyWindow, HWND_MESSAGE},
};

use crate::{
    Backend, ClipboardAccess, ClipboardBatch, ClipboardChange, ClipboardError, Result,
    StandardFormat, WatchEvent, WatchOptions, WatcherShutdown, WriteError,
    access::{Source, read_source},
};

struct Selection {
    sequence: Option<NonZeroU32>,
    lock: Option<Lock>,
    formats: Vec<(String, u32)>,
}

impl Selection {
    fn current() -> Self {
        Self {
            sequence: raw::seq_num(),
            lock: None,
            formats: Vec::new(),
        }
    }

    fn size(code: u32, limit: usize) -> Result<usize> {
        let size = raw::size(code).ok_or(ClipboardError::Transfer)?.get();
        if size > limit {
            return Err(ClipboardError::TooLarge);
        }
        Ok(size)
    }
}

impl Source for Selection {
    fn begin(&mut self) -> Result<Vec<String>> {
        let lock = Lock::new_attempts(10).map_err(|_| ClipboardError::Busy)?;
        if self.sequence != raw::seq_num() {
            return Err(ClipboardError::ChangedDuringRead);
        }
        self.formats = raw::EnumFormats::new()
            .filter_map(|code| raw::format_name_big(code).map(|name| (name, code)))
            .collect();
        self.lock = Some(lock);
        Ok(self.formats.iter().map(|(name, _)| name.clone()).collect())
    }

    fn fetch(&mut self, name: &str, limit: usize) -> Result<Vec<u8>> {
        let &(_, code) = self
            .formats
            .iter()
            .find(|(key, _)| key == name)
            .ok_or(ClipboardError::Unsupported)?;
        // Only formats represented by HGLOBAL. In particular, never lock
        // bitmap, palette, metafile or private owner handles as byte arrays.
        if !matches!(
            code,
            formats::CF_UNICODETEXT
                | formats::CF_HDROP
                | formats::CF_DIB
                | formats::CF_DIBV5
                | formats::CF_TEXT
                | 0xc000..=0xffff
        ) {
            return Err(ClipboardError::Unsupported);
        }
        let mut bytes = vec![0; Self::size(code, limit)?];
        let count = raw::get(code, &mut bytes).map_err(|_| ClipboardError::Transfer)?;
        if count != bytes.len() {
            return Err(ClipboardError::Transfer);
        }
        Ok(bytes)
    }

    fn files(&mut self, limit: usize) -> Result<(Vec<PathBuf>, usize)> {
        let size = Self::size(formats::CF_HDROP, limit)?;
        let mut paths = Vec::new();
        raw::get_file_list_path(&mut paths).map_err(|_| ClipboardError::InvalidData)?;
        if paths.is_empty() {
            return Err(ClipboardError::InvalidData);
        }
        Ok((paths, size))
    }

    fn finish(&mut self) -> Result<()> {
        // Delayed rendering may increment the sequence while the lock is
        // held. Other applications cannot acquire it to replace the content.
        self.lock = None;
        Ok(())
    }
}

struct Owner(HWND);

impl Owner {
    fn new() -> Result<Self> {
        // SAFETY: STATIC is a built-in window class. The only non-null input
        // pointer is a static terminated class name. This owner stays local.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                windows_sys::core::w!("STATIC"),
                ptr::null(),
                0,
                0,
                0,
                0,
                0,
                HWND_MESSAGE,
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null(),
            )
        };
        if hwnd.is_null() {
            Err(ClipboardError::Unavailable)
        } else {
            Ok(Self(hwnd))
        }
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        // SAFETY: the creating thread drops this unique owner after CloseClipboard.
        unsafe {
            DestroyWindow(self.0);
        }
    }
}

fn publish(
    batch: &ClipboardBatch,
    current: super::WriteCheck,
) -> std::result::Result<(), WriteError> {
    let mut data = Vec::new();
    let mut files = vec![0u8; 20];
    if !batch.paths.is_empty() {
        // DROPFILES with an offset to a double-NUL terminated UTF-16 list.
        files[0] = 20;
        files[16] = 1;
        for path in &batch.paths {
            files.extend(
                path.as_os_str()
                    .encode_wide()
                    .chain([0])
                    .flat_map(u16::to_le_bytes),
            );
        }
        files.extend([0, 0]);
        data.push((formats::CF_HDROP, StandardFormat::Files, files.as_slice()));
    }
    for entry in &batch.entries {
        let code = match entry.name.as_str() {
            "CF_UNICODETEXT" => formats::CF_UNICODETEXT,
            "CF_DIBV5" => formats::CF_DIBV5,
            "CF_DIB" => formats::CF_DIB,
            name if name.starts_with("CF_") => return Err(ClipboardError::Unsupported.into()),
            name => raw::register_format(name)
                .ok_or(ClipboardError::Unsupported)?
                .get(),
        };
        if entry.bytes.is_empty() || data.iter().any(|&(id, _, _)| id == code) {
            return Err(ClipboardError::InvalidInput.into());
        }
        data.push((code, entry.format, entry.bytes.as_slice()));
    }
    let owner = Owner::new()?;
    let _lock = Lock::new_attempts_for(owner.0, 10).map_err(|_| ClipboardError::Busy)?;
    super::check_write(current)?;
    // clipboard-win releases each allocation to Windows only on success.
    super::windows_batch::publish(
        data,
        || raw::empty().is_ok(),
        |code, bytes| raw::set_without_clear(code, bytes).is_ok(),
    )
}

impl super::Driver for super::Platform {
    fn new(_: Backend) -> Result<Self> {
        Ok(Self {
            limits: crate::Limits::default(),
        })
    }

    fn read<T>(&mut self, read: impl FnOnce(&mut ClipboardAccess<'_>) -> Result<T>) -> Result<T> {
        read_source(&mut Selection::current(), self.limits, read)
    }

    fn clear(&mut self) -> std::result::Result<(), WriteError> {
        publish(&ClipboardBatch::new(), Box::new(|| true))
    }

    fn write(
        &mut self,
        batch: &ClipboardBatch,
        current: super::WriteCheck,
    ) -> std::result::Result<(), WriteError> {
        publish(batch, current)
    }

    fn watch(
        _: &Backend,
        options: WatchOptions,
        shutdown: &WatcherShutdown,
        on_event: &mut dyn FnMut(WatchEvent<'_>),
    ) -> Result<()> {
        let mut monitor = Monitor::new().map_err(|_| ClipboardError::Unavailable)?;
        let channel = monitor.shutdown_channel();
        shutdown.install(move || drop(channel));
        let mut emit = options.emit_initial;
        while !shutdown.stopped() {
            if emit {
                let mut selection = Selection::current();
                if raw::count_formats() == Some(0) {
                    on_event(WatchEvent::Cleared);
                } else {
                    on_event(WatchEvent::Changed(ClipboardChange(
                        &mut selection,
                        options.limits,
                    )));
                }
            }
            match monitor.recv() {
                Ok(true) => emit = true,
                Ok(false) => break,
                Err(_) => {
                    shutdown.disarm();
                    return Err(ClipboardError::Unavailable);
                }
            }
        }
        shutdown.disarm();
        Ok(())
    }
}
