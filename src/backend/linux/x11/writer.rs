use std::{
    collections::HashMap,
    io::{Read as _, Write as _},
    os::unix::net::UnixStream,
    sync::mpsc,
    thread::JoinHandle,
    time::{Duration, Instant},
};

use x11rb::{
    CURRENT_TIME, NONE,
    connection::RequestConnection,
    protocol::{
        Event,
        xproto::{
            Atom, AtomEnum, ChangeWindowAttributesAux, ConnectionExt as _, EventMask, PropMode,
            Property, SELECTION_NOTIFY_EVENT, SelectionNotifyEvent, SelectionRequestEvent,
            Timestamp, Window,
        },
    },
    wrapper::ConnectionExt as _,
};

use super::{Display, atom};
use crate::{
    ClipboardError, Result, WriteError,
    backend::{
        WriteCheck, check_write,
        incr::Sender,
        linux::{Bytes, Payloads, control_pair, deadline},
    },
};

struct Transfer {
    target: Atom,
    data: Bytes,
    chunks: Sender,
    deadline: Instant,
}

struct Service {
    display: Display,
    window: Window,
    acquired: Timestamp,
    timestamp: Atom,
    data: HashMap<Atom, Bytes>,
    atoms: HashMap<String, Atom>,
    timeout: Duration,
    chunk_size: usize,
    transfers: HashMap<(Window, Atom), Transfer>,
}

impl Service {
    fn new() -> Result<Self> {
        let display = Display::open()?;
        let conn = &display.conn;
        let window = display.window()?;
        let timestamp = atom(conn, "TIMESTAMP")?;
        let chunk_size = conn
            .maximum_request_bytes()
            .saturating_sub(256)
            .min(256 * 1024);
        if chunk_size == 0 {
            return Err(ClipboardError::Unavailable);
        }

        Ok(Self {
            display,
            window,
            acquired: CURRENT_TIME,
            timestamp,
            data: HashMap::new(),
            atoms: HashMap::new(),
            timeout: Duration::from_secs(1),
            chunk_size,
            transfers: HashMap::new(),
        })
    }

    fn claim(
        &mut self,
        command: Command,
        cancel: &UnixStream,
    ) -> std::result::Result<(), WriteError> {
        let Command {
            payloads,
            current,
            end,
            timeout,
            ..
        } = command;
        let mut data = HashMap::new();
        for (name, bytes) in payloads {
            u32::try_from(bytes.len()).map_err(|_| ClipboardError::TooLarge)?;
            // Only cache a bounded number of custom names for this connection.
            let target = if let Some(&target) = self.atoms.get(&name) {
                target
            } else {
                let target = atom(&self.display.conn, &name)?;
                if self.atoms.len() < 128 {
                    self.atoms.insert(name, target);
                }
                target
            };
            data.insert(target, bytes);
        }
        // Use a server timestamp and keep responding to the previous selection
        // until the replacement has been confirmed.
        self.display
            .conn
            .change_property8(
                PropMode::REPLACE,
                self.window,
                self.display.property,
                AtomEnum::STRING,
                &[],
            )
            .map_err(|_| ClipboardError::Unavailable)?;
        let acquired = loop {
            let event = self.display.next(cancel, Some(end))?;
            if let Event::PropertyNotify(event) = event
                && event.window == self.window
                && event.atom == self.display.property
            {
                break event.time;
            }
            self.handle(&event);
        };
        check_write(current)?;
        if Instant::now() >= end {
            return Err(ClipboardError::Timeout.into());
        }
        self.display
            .conn
            .set_selection_owner(self.window, self.display.clipboard, acquired)
            .map_err(|_| WriteError::Unknown)?
            .check()
            .map_err(|_| WriteError::Unknown)?;
        if self.display.owner().map_err(|_| WriteError::Unknown)? != self.window {
            return Err(WriteError::Unknown);
        }
        self.acquired = acquired;
        self.timeout = timeout;
        self.data = data;
        Ok(())
    }

    fn send(&mut self, requestor: Window, property: Atom, target: Atom) -> Result<()> {
        let conn = &self.display.conn;
        let replace = PropMode::REPLACE;
        if self.transfers.contains_key(&(requestor, property)) {
            return Err(ClipboardError::Busy);
        }
        if target == self.display.targets {
            let mut targets = vec![self.display.targets, self.timestamp];
            targets.extend(self.data.keys());
            conn.change_property32(replace, requestor, property, AtomEnum::ATOM, &targets)
                .map_err(|_| ClipboardError::Transfer)?;
        } else if target == self.timestamp {
            conn.change_property32(
                replace,
                requestor,
                property,
                AtomEnum::INTEGER,
                &[self.acquired],
            )
            .map_err(|_| ClipboardError::Transfer)?;
        } else {
            let data = self.data.get(&target).ok_or(ClipboardError::Unsupported)?;
            if data.len() <= self.chunk_size {
                conn.change_property8(replace, requestor, property, target, data)
                    .map_err(|_| ClipboardError::Transfer)?;
            } else {
                let mask = EventMask::PROPERTY_CHANGE | EventMask::STRUCTURE_NOTIFY;
                conn.change_window_attributes(
                    requestor,
                    &ChangeWindowAttributesAux::new().event_mask(mask),
                )
                .map_err(|_| ClipboardError::Transfer)?;
                let len = u32::try_from(data.len()).map_err(|_| ClipboardError::TooLarge)?;
                conn.change_property32(replace, requestor, property, self.display.incr, &[len])
                    .map_err(|_| ClipboardError::Transfer)?;
                self.transfers.insert(
                    (requestor, property),
                    Transfer {
                        target,
                        data: data.clone(),
                        chunks: Sender::default(),
                        deadline: deadline(self.timeout)?,
                    },
                );
            }
        }
        Ok(())
    }

    fn respond(&mut self, request: SelectionRequestEvent) {
        let mut property = if request.property == NONE {
            request.target
        } else {
            request.property
        };
        if request.selection != self.display.clipboard
            || self
                .send(request.requestor, property, request.target)
                .is_err()
        {
            property = NONE;
        }
        let reply = SelectionNotifyEvent {
            response_type: SELECTION_NOTIFY_EVENT,
            sequence: 0,
            time: request.time,
            requestor: request.requestor,
            selection: request.selection,
            target: request.target,
            property,
        };
        let _ = self
            .display
            .conn
            .send_event(false, request.requestor, EventMask::NO_EVENT, reply);
    }

    fn advance(&mut self, window: Window, property: Atom) {
        let key = (window, property);
        let Some(transfer) = self.transfers.get_mut(&key) else {
            return;
        };
        let bytes = transfer.chunks.deleted(&transfer.data, self.chunk_size);
        let sent = self.display.conn.change_property8(
            PropMode::REPLACE,
            window,
            property,
            transfer.target,
            bytes,
        );
        if bytes.is_empty() || sent.is_err() {
            self.transfers.remove(&key);
            self.unsubscribe_if_idle(window);
        }
    }

    fn unsubscribe_if_idle(&self, window: Window) {
        if !self
            .transfers
            .keys()
            .any(|&(requestor, _)| requestor == window)
        {
            let _ = self.display.conn.change_window_attributes(
                window,
                &ChangeWindowAttributesAux::new().event_mask(EventMask::NO_EVENT),
            );
        }
    }

    fn handle(&mut self, event: &Event) {
        match event {
            Event::SelectionRequest(request) => self.respond(*request),
            Event::PropertyNotify(event) if event.state == Property::DELETE => {
                self.advance(event.window, event.atom);
            }
            Event::DestroyNotify(event) => self
                .transfers
                .retain(|&(window, _), _| window != event.window),
            Event::SelectionClear(_) if self.display.owner().ok() != Some(self.window) => {
                self.data.clear();
            }
            _ => {}
        }
    }

    fn serve(mut self, mut wake: UnixStream, commands: &mpsc::Receiver<Command>) {
        loop {
            let now = Instant::now();
            let expired: Vec<_> = self
                .transfers
                .extract_if(|_, transfer| transfer.deadline <= now)
                .map(|((window, _), _)| window)
                .collect();
            for window in expired {
                self.unsubscribe_if_idle(window);
            }
            let deadline = self
                .transfers
                .values()
                .map(|transfer| transfer.deadline)
                .min();
            match self.display.next(&wake, deadline) {
                Ok(event) => self.handle(&event),
                Err(ClipboardError::Timeout) => {}
                Err(ClipboardError::Stopped) => {
                    if wake.read_exact(&mut [0]).is_err() {
                        break;
                    }
                    let Ok(command) = commands.try_recv() else {
                        break;
                    };
                    let reply = command.reply.clone();
                    let result = self.claim(command, &wake);
                    let _ = reply.send(result);
                }
                Err(_) => break,
            }
        }
    }
}

struct Command {
    payloads: Payloads,
    current: WriteCheck,
    end: Instant,
    timeout: Duration,
    reply: mpsc::SyncSender<std::result::Result<(), WriteError>>,
}

pub(in crate::backend) struct Owner {
    wake: UnixStream,
    commands: mpsc::SyncSender<Command>,
    worker: Option<JoinHandle<()>>,
    done: mpsc::Receiver<()>,
}

impl Owner {
    fn new() -> Result<Self> {
        let (wake, input) = control_pair()?;
        let (commands, rx) = mpsc::sync_channel(1);
        let (finished, done) = mpsc::channel();
        let worker = std::thread::Builder::new()
            .name("clipkit-x11".into())
            .spawn(move || {
                if let Ok(service) = Service::new() {
                    service.serve(input, &rx);
                }
                let _ = finished.send(());
            })
            .map_err(|_| ClipboardError::Unavailable)?;
        Ok(Self {
            wake,
            commands,
            worker: Some(worker),
            done,
        })
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        let _ = self.wake.shutdown(std::net::Shutdown::Both);
        // Normal teardown joins the worker. A wedged X server can strand a
        // synchronous native reply; never block the caller indefinitely on it.
        if self.done.recv_timeout(Duration::from_millis(100)).is_ok()
            && let Some(worker) = self.worker.take()
        {
            let _ = worker.join();
        }
    }
}

pub(in crate::backend::linux) fn publish(
    owner: &mut Option<Owner>,
    payloads: Payloads,
    current: WriteCheck,
    end: Instant,
    timeout: Duration,
) -> std::result::Result<(), WriteError> {
    if owner.is_none() {
        *owner = Some(Owner::new()?);
    }
    let service = owner.as_mut().ok_or(ClipboardError::Unavailable)?;
    let (reply, result) = mpsc::sync_channel(1);
    let command = Command {
        payloads,
        current,
        end,
        timeout,
        reply,
    };
    if service.commands.try_send(command).is_err() {
        *owner = None;
        return Err(ClipboardError::Unavailable.into());
    }
    if service.wake.write_all(&[1]).is_err() {
        *owner = None;
        return Err(WriteError::Unknown);
    }
    result
        .recv_timeout(end.saturating_duration_since(Instant::now()))
        .unwrap_or_else(|_| {
            *owner = None;
            Err(WriteError::Unknown)
        })
}

pub(in crate::backend::linux) fn clear() -> std::result::Result<(), WriteError> {
    let display = Display::open()?;
    display
        .conn
        .set_selection_owner(NONE, display.clipboard, CURRENT_TIME)
        .map_err(|_| WriteError::Unknown)?
        .check()
        .map_err(|_| WriteError::Unknown)?;
    if display.owner().map_err(|_| WriteError::Unknown)? != NONE {
        return Err(WriteError::Unknown);
    }
    Ok(())
}
