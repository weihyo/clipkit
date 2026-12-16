use std::{
    io::{ErrorKind, Read},
    os::{fd::AsFd, unix::net::UnixStream},
    sync::{Arc, mpsc},
    time::{Duration, Instant},
};

use rustix::fs::{OFlags, fcntl_getfl, fcntl_setfl};
use wayland_client::{
    Connection, Dispatch, QueueHandle,
    globals::{GlobalListContents, registry_queue_init},
    protocol::{wl_registry, wl_seat},
};
use wl_clipboard_rs::{
    copy,
    paste::Seat,
    watch::{ClipboardEvent, ClipboardType, Offer, Watcher},
};

use super::{Payloads, WriteCheck, control_pair, deadline, wait};
use crate::{
    ClipboardAccess, ClipboardChange, ClipboardError, Limits, Result, WatchEvent, WatchOptions,
    WatcherShutdown, WriteError,
    access::{Source, read_source},
};

// wl-clipboard-rs can watch an unspecified seat but its copy default is
// *all* seats. Resolve one name before constructing either side.
struct SeatName(Option<String>);

impl Dispatch<wl_registry::WlRegistry, GlobalListContents> for SeatName {
    fn event(
        _: &mut Self,
        _: &wl_registry::WlRegistry,
        _: wl_registry::Event,
        _: &GlobalListContents,
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
    }
}

impl Dispatch<wl_seat::WlSeat, ()> for SeatName {
    fn event(
        state: &mut Self,
        _: &wl_seat::WlSeat,
        event: wl_seat::Event,
        (): &(),
        _: &Connection,
        _: &QueueHandle<Self>,
    ) {
        if let wl_seat::Event::Name { name } = event {
            state.0 = Some(name);
        }
    }
}

pub(super) fn detect() -> Result<String> {
    let connection = Connection::connect_to_env().map_err(|_| ClipboardError::Unavailable)?;
    let (globals, mut queue) =
        registry_queue_init::<SeatName>(&connection).map_err(|_| ClipboardError::Unavailable)?;
    let _seat: wl_seat::WlSeat = globals
        .bind(&queue.handle(), 2..=2, ())
        .map_err(|_| ClipboardError::Unavailable)?;
    let mut name = SeatName(None);
    queue
        .roundtrip(&mut name)
        .map_err(|_| ClipboardError::Unavailable)?;
    let name = name.0.ok_or(ClipboardError::Unavailable)?;
    watcher(&name)?;
    Ok(name)
}

pub(super) fn watcher(seat: &str) -> Result<Watcher> {
    Watcher::new(ClipboardType::Regular, Seat::Specific(seat))
        .map_err(|_| ClipboardError::Unavailable)
}

struct Selection<'a> {
    formats: Vec<String>,
    offer: Option<Offer<'a>>,
    cancel: &'a UnixStream,
    deadline: Instant,
    timeout: Duration,
}

impl<'a> Selection<'a> {
    fn new(event: ClipboardEvent<'a>, cancel: &'a UnixStream, limits: Limits) -> Self {
        let (formats, offer) = match event {
            ClipboardEvent::Changed {
                mime_types, offer, ..
            } => (mime_types, Some(offer)),
            ClipboardEvent::Cleared { .. } => (Vec::new(), None),
        };
        Self {
            formats,
            offer,
            cancel,
            deadline: Instant::now(),
            timeout: limits.transfer_timeout,
        }
    }
}

impl Source for Selection<'_> {
    fn begin(&mut self) -> Result<Vec<String>> {
        self.deadline = deadline(self.timeout)?;
        Ok(std::mem::take(&mut self.formats))
    }

    fn fetch(&mut self, name: &str, limit: usize) -> Result<Vec<u8>> {
        let pipe = self
            .offer
            .as_mut()
            .ok_or(ClipboardError::ChangedDuringRead)?
            .receive(name)
            .map_err(|_| ClipboardError::Transfer)?;
        receive(pipe, self.cancel, self.deadline, limit)
    }
}

fn receive(
    mut pipe: impl Read + AsFd,
    cancel: &UnixStream,
    deadline: Instant,
    limit: usize,
) -> Result<Vec<u8>> {
    let flags = fcntl_getfl(&pipe).map_err(|_| ClipboardError::Transfer)?;
    fcntl_setfl(&pipe, flags | OFlags::NONBLOCK).map_err(|_| ClipboardError::Transfer)?;
    let mut data = Vec::new();
    let mut chunk = [0; 8192];
    loop {
        wait(&pipe, cancel, Some(deadline))?;
        match pipe.read(&mut chunk) {
            Ok(0) => return Ok(data),
            Ok(n) if n > limit - data.len() => return Err(ClipboardError::TooLarge),
            Ok(n) => data.extend_from_slice(&chunk[..n]),
            Err(error)
                if matches!(error.kind(), ErrorKind::WouldBlock | ErrorKind::Interrupted) => {}
            Err(_) => return Err(ClipboardError::Transfer),
        }
    }
}

pub(super) fn read<T>(
    seat: &str,
    limits: Limits,
    read: impl FnOnce(&mut ClipboardAccess<'_>) -> Result<T>,
) -> Result<T> {
    let (_keep_open, cancel) = control_pair()?;
    let mut watcher = watcher(seat)?;
    let event = watcher
        .next_event()
        .map_err(|_| ClipboardError::Unavailable)?
        .ok_or(ClipboardError::Stopped)?;
    read_source(&mut Selection::new(event, &cancel, limits), limits, read)
}

pub(super) fn watch(
    seat: &str,
    options: WatchOptions,
    shutdown: &WatcherShutdown,
    on_event: &mut dyn FnMut(WatchEvent<'_>),
) -> Result<()> {
    let mut watcher = watcher(seat)?;
    let handle = watcher.cancel_handle();
    let (wake, cancel) = control_pair()?;
    shutdown.install(move || {
        drop(wake);
        handle.cancel();
    });
    let mut initial = true;
    while !shutdown.stopped() {
        let Some(event) = watcher
            .next_event()
            .map_err(|_| ClipboardError::Unavailable)?
        else {
            break;
        };
        if std::mem::take(&mut initial) && !options.emit_initial {
            continue;
        }
        let mut selection = Selection::new(event, &cancel, options.limits);
        if selection.offer.is_none() {
            on_event(WatchEvent::Cleared);
        } else {
            on_event(WatchEvent::Changed(ClipboardChange(
                &mut selection,
                options.limits,
            )));
        }
    }
    Ok(())
}

fn write_error(error: &copy::Error) -> WriteError {
    match error {
        copy::Error::WaylandCommunication(_)
        | copy::Error::Paste(_)
        | copy::Error::TempFileRemove(_)
        | copy::Error::TempDirRemove(_) => WriteError::Unknown,
        copy::Error::TempCopy(_) => ClipboardError::Transfer.into(),
        _ => ClipboardError::Unavailable.into(),
    }
}

pub(super) fn publish(
    seat: &str,
    data: Payloads,
    current: WriteCheck,
    end: Instant,
) -> std::result::Result<(), WriteError> {
    // wl-clipboard-rs can share one allocation for all automatic aliases.
    // Only enable them if we can supply STRING (Latin-1) as well.
    // An explicit STRING takes precedence over the automatic alias.
    let shared_text = data
        .iter()
        .find(|(name, _)| name == "text/plain;charset=utf-8")
        .filter(|(_, bytes)| {
            data.iter()
                .any(|(name, alias)| name == "UTF8_STRING" && Arc::ptr_eq(bytes, alias))
                && data.iter().any(|(name, _)| name == "STRING")
        })
        .map(|(_, bytes)| bytes.clone());
    let mut options = copy::Options::new();
    options
        .foreground(true)
        .seat(copy::Seat::Specific(seat.into()))
        .omit_additional_text_mime_types(shared_text.is_none());
    let mut sources = Vec::new();
    for (name, bytes) in data {
        if shared_text
            .as_ref()
            .is_some_and(|text| Arc::ptr_eq(text, &bytes))
        {
            if name != "text/plain;charset=utf-8" {
                continue;
            }
            // Auto aliases use the first text type, which must not be HTML.
            sources.insert(0, source(name, bytes));
        } else {
            sources.push(source(name, bytes));
        }
    }
    let (ready, result) = mpsc::sync_channel(1);
    std::thread::Builder::new()
        .name("clipkit-wayland".into())
        .spawn(move || {
            let prepared = super::super::check_write(current)
                .and_then(|()| {
                    if Instant::now() >= end {
                        Err(ClipboardError::Timeout)
                    } else {
                        Ok(())
                    }
                })
                .map_err(WriteError::from)
                .and_then(|()| {
                    options
                        .prepare_copy_multi(sources)
                        .map_err(|e| write_error(&e))
                });
            match prepared {
                Ok(owner) => {
                    let _ = ready.send(Ok(()));
                    let _ = owner.serve();
                }
                Err(error) => {
                    let _ = ready.send(Err(error));
                }
            }
        })
        .map_err(|_| ClipboardError::Unavailable)?;
    result
        .recv_timeout(end.saturating_duration_since(Instant::now()))
        .map_err(|_| WriteError::Unknown)?
}

fn source(name: String, bytes: super::Bytes) -> copy::MimeSource {
    copy::MimeSource {
        source: copy::Source::Bytes(Arc::unwrap_or_clone(bytes).into_boxed_slice()),
        mime_type: copy::MimeType::Specific(name),
    }
}

pub(super) fn clear(seat: &str) -> std::result::Result<(), WriteError> {
    copy::clear(
        copy::ClipboardType::Regular,
        copy::Seat::Specific(seat.into()),
    )
    .map_err(|e| write_error(&e))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::Write as _;
    const TRANSFER_LIMIT: Duration = Duration::from_secs(1);

    #[test]
    fn test_receive_stalled_peer_obeys_deadline_and_cancellation() -> Result<()> {
        let (wake, cancel) = control_pair()?;
        let (mut sender, pipe) = control_pair()?;
        sender
            .write_all(b"123")
            .map_err(|_| ClipboardError::Transfer)?;
        assert_eq!(
            receive(&pipe, &cancel, Instant::now() + TRANSFER_LIMIT, 2),
            Err(ClipboardError::TooLarge)
        );
        assert_eq!(
            receive(&pipe, &cancel, Instant::now(), 3),
            Err(ClipboardError::Timeout)
        );
        drop(wake);
        assert_eq!(
            receive(pipe, &cancel, Instant::now() + TRANSFER_LIMIT, 3),
            Err(ClipboardError::Stopped)
        );
        Ok(())
    }
}
