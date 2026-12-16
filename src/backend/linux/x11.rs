use std::{os::unix::net::UnixStream, time::Instant};

use x11rb::{
    CURRENT_TIME, NONE,
    connection::Connection,
    protocol::{
        Event,
        xfixes::{ConnectionExt as _, SelectionEventMask},
        xproto::{
            Atom, AtomEnum, ConnectionExt as _, CreateWindowAux, EventMask, GetPropertyReply,
            Property, Timestamp, Window, WindowClass,
        },
    },
    rust_connection::RustConnection,
};

use super::{control_pair, deadline, wait};
use crate::{
    ClipboardAccess, ClipboardChange, ClipboardError, Limits, Result, WatchEvent, WatchOptions,
    WatcherShutdown,
    access::{Source, read_source},
};

mod writer;
pub(in crate::backend) use writer::Owner;
pub(super) use writer::{clear, publish};

pub(in crate::backend) struct Display {
    conn: RustConnection,
    root: Window,
    clipboard: Atom,
    targets: Atom,
    incr: Atom,
    property: Atom,
}

fn atom(conn: &RustConnection, name: &str) -> Result<Atom> {
    Ok(conn
        .intern_atom(false, name.as_bytes())
        .map_err(|_| ClipboardError::Unavailable)?
        .reply()
        .map_err(|_| ClipboardError::Unavailable)?
        .atom)
}

impl Display {
    fn open() -> Result<Self> {
        let (conn, screen) = x11rb::connect(None).map_err(|_| ClipboardError::Unavailable)?;
        let root = conn
            .setup()
            .roots
            .get(screen)
            .ok_or(ClipboardError::Unavailable)?
            .root;
        Ok(Self {
            root,
            clipboard: atom(&conn, "CLIPBOARD")?,
            targets: atom(&conn, "TARGETS")?,
            incr: atom(&conn, "INCR")?,
            property: atom(&conn, "_CLIPKIT_DATA")?,
            conn,
        })
    }

    fn window(&self) -> Result<Window> {
        let id = self
            .conn
            .generate_id()
            .map_err(|_| ClipboardError::Unavailable)?;
        let aux = CreateWindowAux::new().event_mask(EventMask::PROPERTY_CHANGE);
        self.conn
            .create_window(
                0,
                id,
                self.root,
                0,
                0,
                1,
                1,
                0,
                WindowClass::INPUT_OUTPUT,
                0,
                &aux,
            )
            .map_err(|_| ClipboardError::Unavailable)?
            .check()
            .map_err(|_| ClipboardError::Unavailable)?;
        Ok(id)
    }

    fn owner(&self) -> Result<Window> {
        Ok(self
            .conn
            .get_selection_owner(self.clipboard)
            .map_err(|_| ClipboardError::Unavailable)?
            .reply()
            .map_err(|_| ClipboardError::Unavailable)?
            .owner)
    }

    fn next(&self, cancel: &UnixStream, deadline: Option<Instant>) -> Result<Event> {
        self.conn.flush().map_err(|_| ClipboardError::Unavailable)?;
        loop {
            if deadline.is_some_and(|end| Instant::now() >= end) {
                return Err(ClipboardError::Timeout);
            }
            if let Some(event) = self
                .conn
                .poll_for_event()
                .map_err(|_| ClipboardError::Unavailable)?
            {
                return Ok(event);
            }
            wait(self.conn.stream(), cancel, deadline)?;
        }
    }
}

pub(super) fn probe() -> Result<Display> {
    let display = Display::open()?;
    display
        .conn
        .xfixes_query_version(2, 0)
        .map_err(|_| ClipboardError::Unavailable)?
        .reply()
        .map_err(|_| ClipboardError::Unavailable)?;
    Ok(display)
}

struct Selection<'a> {
    display: &'a Display,
    observer: Window,
    cancel: &'a UnixStream,
    owner: Window,
    timestamp: Timestamp,
    pending: bool,
    formats: Vec<(String, Atom)>,
    deadline: Instant,
    limits: Limits,
}

impl Drop for Selection<'_> {
    fn drop(&mut self) {
        // The connection can outlive an active read. Do not accumulate
        // XFixes events while no caller is consuming them.
        let _ = self.display.conn.destroy_window(self.observer);
        let _ = self.display.conn.flush();
    }
}

impl<'a> Selection<'a> {
    fn subscribe(display: &'a Display, cancel: &'a UnixStream, limits: Limits) -> Result<Self> {
        let observer = display.window()?;
        let events = SelectionEventMask::SET_SELECTION_OWNER
            | SelectionEventMask::SELECTION_WINDOW_DESTROY
            | SelectionEventMask::SELECTION_CLIENT_CLOSE;
        display
            .conn
            .xfixes_select_selection_input(observer, display.clipboard, events)
            .map_err(|_| ClipboardError::Unavailable)?
            .check()
            .map_err(|_| ClipboardError::Unavailable)?;
        Ok(Self {
            observer,
            owner: display.owner()?,
            display,
            cancel,
            timestamp: CURRENT_TIME,
            pending: false,
            formats: Vec::new(),
            deadline: Instant::now(),
            limits,
        })
    }

    const fn observe(&mut self, event: &Event) -> bool {
        if let Event::XfixesSelectionNotify(change) = event
            && change.window == self.observer
            && change.selection == self.display.clipboard
        {
            self.owner = change.owner;
            self.timestamp = change.selection_timestamp;
            // Even the same owner can publish twice in one server clock tick.
            self.pending = true;
            return true;
        }
        false
    }

    fn next_transfer_event(&mut self) -> Result<Event> {
        let event = self.display.next(self.cancel, Some(self.deadline))?;
        if self.observe(&event) {
            return Err(ClipboardError::ChangedDuringRead);
        }
        Ok(event)
    }

    fn load(&mut self, target: Atom, limit: usize) -> Result<Vec<u8>> {
        // A late SelectionNotify or chunk after timeout can never satisfy a
        // later request: each conversion has its own requestor window.
        let window = self.display.window()?;
        let result = self.convert(window, target, limit);
        let _ = self.display.conn.destroy_window(window);
        let _ = self.display.conn.flush();
        result
    }

    fn convert(&mut self, window: Window, target: Atom, limit: usize) -> Result<Vec<u8>> {
        let property = self.display.property;
        self.display
            .conn
            .convert_selection(
                window,
                self.display.clipboard,
                target,
                property,
                self.timestamp,
            )
            .map_err(|_| ClipboardError::Transfer)?;
        loop {
            if let Event::SelectionNotify(event) = self.next_transfer_event()?
                && event.requestor == window
                && event.target == target
                && event.selection == self.display.clipboard
            {
                if event.property != property {
                    return Err(ClipboardError::Transfer);
                }
                break;
            }
        }
        let first = self.property(window, limit.max(4))?;
        let expected = if target == self.display.targets {
            32
        } else {
            8
        };
        if first.type_ != self.display.incr {
            if first.format != expected {
                return Err(ClipboardError::InvalidData);
            }
            if first.value.len() > limit {
                return Err(ClipboardError::TooLarge);
            }
            return Ok(first.value);
        }
        let announced = first
            .value32()
            .and_then(|mut it| it.next())
            .ok_or(ClipboardError::InvalidData)?;
        if announced as usize > limit {
            return Err(ClipboardError::TooLarge);
        }
        let mut data = Vec::with_capacity((announced as usize).min(1024 * 1024));
        loop {
            if let Event::PropertyNotify(event) = self.next_transfer_event()?
                && event.window == window
                && event.atom == property
                && event.state == Property::NEW_VALUE
            {
                let part = self.property(window, limit - data.len())?;
                if part.format != expected {
                    return Err(ClipboardError::InvalidData);
                }
                if part.value.is_empty() {
                    return Ok(data);
                }
                data.extend_from_slice(&part.value);
            }
        }
    }

    fn property(&self, window: Window, limit: usize) -> Result<GetPropertyReply> {
        let words = u32::try_from(limit.div_ceil(4)).map_err(|_| ClipboardError::TooLarge)?;
        let reply = self
            .display
            .conn
            .get_property(true, window, self.display.property, AtomEnum::ANY, 0, words)
            .map_err(|_| ClipboardError::Transfer)?
            .reply()
            .map_err(|_| ClipboardError::Transfer)?;
        if reply.bytes_after != 0 || reply.value.len() > limit {
            return Err(ClipboardError::TooLarge);
        }
        if reply.type_ == NONE {
            return Err(ClipboardError::Transfer);
        }
        Ok(reply)
    }
}

impl Source for Selection<'_> {
    fn begin(&mut self) -> Result<Vec<String>> {
        self.deadline = deadline(self.limits.transfer_timeout)?;
        self.formats.clear();
        if self.owner == NONE {
            return Ok(Vec::new());
        }
        // Bound atom lookups as well as payload bytes; a target list is
        // untrusted input. Pipeline the requests in one round trip.
        let targets = self.load(self.display.targets, 4096 * 4)?;
        let mut cookies = Vec::new();
        for bytes in targets.as_chunks::<4>().0 {
            let id = Atom::from_ne_bytes(*bytes);
            if id != NONE {
                cookies.push((
                    id,
                    self.display
                        .conn
                        .get_atom_name(id)
                        .map_err(|_| ClipboardError::Transfer)?,
                ));
            }
        }
        for (id, cookie) in cookies {
            let name = cookie
                .reply()
                .map_err(|_| ClipboardError::InvalidData)?
                .name;
            if let Ok(name) = String::from_utf8(name) {
                self.formats.push((name, id));
            }
        }
        Ok(self.formats.iter().map(|(name, _)| name.clone()).collect())
    }

    fn fetch(&mut self, name: &str, limit: usize) -> Result<Vec<u8>> {
        let &(_, target) = self
            .formats
            .iter()
            .find(|(key, _)| key == name)
            .ok_or(ClipboardError::Unsupported)?;
        self.load(target, limit)
    }

    fn finish(&mut self) -> Result<()> {
        // The reply fences earlier XFixes notifications, including same-window
        // replacements. Queue the latest version for the next callback.
        let owner = self.display.owner()?;
        while let Some(event) = self
            .display
            .conn
            .poll_for_event()
            .map_err(|_| ClipboardError::Unavailable)?
        {
            self.observe(&event);
        }
        if self.pending || owner != self.owner {
            return Err(ClipboardError::ChangedDuringRead);
        }
        Ok(())
    }
}

pub(super) fn read<T>(
    reader: &mut Option<Box<Display>>,
    limits: Limits,
    read: impl FnOnce(&mut ClipboardAccess<'_>) -> Result<T>,
) -> Result<T> {
    if reader.is_none() {
        *reader = Some(Box::new(probe()?));
    }
    let display = reader.as_deref().ok_or(ClipboardError::Unavailable)?;
    let (_keep_open, cancel) = control_pair()?;
    let result = Selection::subscribe(display, &cancel, limits)
        .and_then(|mut source| read_source(&mut source, limits, read));
    if matches!(result, Err(ClipboardError::Unavailable)) {
        *reader = None;
    }
    result
}

pub(super) fn watch(
    options: WatchOptions,
    shutdown: &WatcherShutdown,
    on_event: &mut dyn FnMut(WatchEvent<'_>),
) -> Result<()> {
    let (wake, cancel) = control_pair()?;
    shutdown.install(move || drop(wake));
    let display = probe()?;
    let mut selection = Selection::subscribe(&display, &cancel, options.limits)?;
    selection.pending = options.emit_initial;
    while !shutdown.stopped() {
        if std::mem::take(&mut selection.pending) {
            if selection.owner == NONE {
                on_event(WatchEvent::Cleared);
            } else {
                on_event(WatchEvent::Changed(ClipboardChange(
                    &mut selection,
                    options.limits,
                )));
            }
            continue;
        }
        match selection.display.next(&cancel, None) {
            Ok(event) => {
                selection.observe(&event);
            }
            Err(ClipboardError::Stopped) => break,
            Err(error) => return Err(error),
        }
    }
    Ok(())
}
