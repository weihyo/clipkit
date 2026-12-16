use std::{
    os::{fd::AsFd, unix::net::UnixStream},
    sync::Arc,
    time::{Duration, Instant},
};

use rustix::event::{PollFd, PollFlags, Timespec, poll};

use super::WriteCheck;
use crate::{
    Backend, ClipboardAccess, ClipboardBatch, ClipboardError, Result, StandardFormat, WatchEvent,
    WatchOptions, WatcherShutdown, WriteError, uri::file_uri,
};

#[cfg(feature = "wayland")]
mod wayland;
mod x11;

type Bytes = Arc<Vec<u8>>;
type Payloads = Vec<(String, Bytes)>;
pub(super) use x11::{Display, Owner};

fn deadline(timeout: Duration) -> Result<Instant> {
    Instant::now()
        .checked_add(timeout)
        .ok_or(ClipboardError::InvalidInput)
}

pub(super) fn detect() -> Result<Backend> {
    #[cfg(feature = "wayland")]
    if std::env::var_os("WAYLAND_DISPLAY").is_some_and(|name| !name.is_empty())
        && let Ok(seat) = wayland::detect()
    {
        return Ok(Backend::Wayland(seat));
    }
    if std::env::var_os("DISPLAY").is_none_or(|name| name.is_empty()) {
        return Err(ClipboardError::Unavailable);
    }
    x11::probe()?;
    Ok(Backend::X11)
}

impl super::Driver for super::Platform {
    fn new(backend: Backend) -> Result<Self> {
        let reader = match &backend {
            Backend::X11 => Some(Box::new(x11::probe()?)),
            #[cfg(feature = "wayland")]
            Backend::Wayland(seat) => {
                wayland::watcher(seat)?;
                None
            }
        };
        Ok(Self {
            reader,
            backend,
            owner: None,
            limits: crate::Limits::default(),
        })
    }

    fn read<T>(&mut self, read: impl FnOnce(&mut ClipboardAccess<'_>) -> Result<T>) -> Result<T> {
        match &self.backend {
            Backend::X11 => x11::read(&mut self.reader, self.limits, read),
            #[cfg(feature = "wayland")]
            Backend::Wayland(seat) => wayland::read(seat, self.limits, read),
        }
    }

    fn write(
        &mut self,
        batch: &ClipboardBatch,
        current: WriteCheck,
    ) -> std::result::Result<(), WriteError> {
        let timeout = self.limits.transfer_timeout;
        let end = deadline(timeout)?;
        let data = prepare(batch)?;
        match &self.backend {
            Backend::X11 => x11::publish(&mut self.owner, data, current, end, timeout),
            #[cfg(feature = "wayland")]
            Backend::Wayland(seat) => wayland::publish(seat, data, current, end),
        }
    }

    fn clear(&mut self) -> std::result::Result<(), WriteError> {
        match &self.backend {
            Backend::X11 => {
                x11::clear()?;
                self.owner = None;
                Ok(())
            }
            #[cfg(feature = "wayland")]
            Backend::Wayland(seat) => wayland::clear(seat),
        }
    }

    fn watch(
        backend: &Backend,
        options: WatchOptions,
        shutdown: &WatcherShutdown,
        on_event: &mut dyn FnMut(WatchEvent<'_>),
    ) -> Result<()> {
        match backend {
            Backend::X11 => x11::watch(options, shutdown, on_event),
            #[cfg(feature = "wayland")]
            Backend::Wayland(seat) => wayland::watch(seat, options, shutdown, on_event),
        }
    }
}

fn prepare(batch: &ClipboardBatch) -> Result<Payloads> {
    let mut data = Vec::new();
    let mut add = |name: &str, bytes: Bytes| -> Result<()> {
        if matches!(name, "INCR" | "MULTIPLE" | "TIMESTAMP" | "TARGETS")
            || data.iter().any(|(key, _)| key == name)
        {
            return Err(ClipboardError::InvalidInput);
        }
        data.push((name.to_owned(), bytes));
        Ok(())
    };
    for entry in &batch.entries {
        add(&entry.name, entry.bytes.clone())?;
        if entry.format == StandardFormat::Text {
            for alias in ["UTF8_STRING", "text/plain"] {
                add(alias, entry.bytes.clone())?;
            }
            if entry.bytes.is_ascii() {
                add("STRING", entry.bytes.clone())?;
            } else {
                let text =
                    std::str::from_utf8(&entry.bytes).map_err(|_| ClipboardError::InvalidInput)?;
                if let Ok(latin) = text
                    .chars()
                    .map(u8::try_from)
                    .collect::<std::result::Result<Vec<_>, _>>()
                {
                    add("STRING", Arc::new(latin))?;
                }
            }
        }
    }
    if !batch.paths.is_empty() {
        let uris: Vec<_> = batch.paths.iter().map(|path| file_uri(path)).collect();
        add(
            "text/uri-list",
            Arc::new((uris.join("\r\n") + "\r\n").into_bytes()),
        )?;
        add(
            "x-special/gnome-copied-files",
            Arc::new(format!("copy\n{}", uris.join("\n")).into_bytes()),
        )?;
        add("application/x-kde-cutselection", Arc::new(b"0".to_vec()))?;
    }
    Ok(data)
}

fn control_pair() -> Result<(UnixStream, UnixStream)> {
    UnixStream::pair().map_err(|_| ClipboardError::Unavailable)
}

/// Closing the control socket wakes both an idle watcher and a blocked transfer.
/// Always recompute time remaining after signals and partial reads.
fn wait(input: &impl AsFd, cancel: &UnixStream, deadline: Option<Instant>) -> Result<()> {
    let mut fds = [
        PollFd::new(input, PollFlags::IN),
        PollFd::new(cancel, PollFlags::IN),
    ];
    loop {
        let timeout = deadline
            .map(|end| {
                let left = end
                    .checked_duration_since(Instant::now())
                    .ok_or(ClipboardError::Timeout)?;
                Timespec::try_from(left).map_err(|_| ClipboardError::Timeout)
            })
            .transpose()?;
        match poll(&mut fds, timeout.as_ref()) {
            Ok(0) => return Err(ClipboardError::Timeout),
            Ok(_) if !fds[1].revents().is_empty() => return Err(ClipboardError::Stopped),
            Ok(_) => return Ok(()),
            Err(rustix::io::Errno::INTR) => {}
            Err(_) => return Err(ClipboardError::Transfer),
        }
    }
}
