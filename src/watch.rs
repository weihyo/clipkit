use std::{
    fmt,
    sync::{Arc, Mutex},
    time::Duration,
};

use crate::{
    Backend, ClipboardAccess, Limits, Result,
    access::{Source, read_source},
    backend::{Driver as _, Platform},
};

/// The native source is valid only during this callback.
pub struct ClipboardChange<'a>(pub(crate) &'a mut dyn Source, pub(crate) Limits);

impl fmt::Debug for ClipboardChange<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClipboardChange").finish_non_exhaustive()
    }
}

impl ClipboardChange<'_> {
    /// Access the event's selection once, without reopening a newer selection.
    ///
    /// # Errors
    /// Rejects superseded selections and propagates read failures.
    pub fn read<T>(self, read: impl FnOnce(&mut ClipboardAccess<'_>) -> Result<T>) -> Result<T> {
        read_source(self.0, self.1, read)
    }
}

/// One native change. Overwritten intermediate versions may be unobservable.
#[derive(Debug)]
#[non_exhaustive]
pub enum WatchEvent<'a> {
    /// A selection, including one with the same formats as its predecessor.
    Changed(ClipboardChange<'a>),
    /// No selection. This is distinct from a selection containing empty text.
    Cleared,
}

/// By default the initial selection is a baseline, not a new copy.
#[derive(Clone, Copy, Debug)]
#[non_exhaustive]
pub struct WatchOptions {
    /// Emit the initial selection or clear event.
    pub emit_initial: bool,
    /// Limits for each event's read.
    pub limits: Limits,
    /// macOS polling interval after activity. Other backends are event driven.
    pub poll_interval: Duration,
    /// macOS maximum idle interval. Set above `poll_interval` to opt into backoff.
    pub idle_poll_interval: Duration,
}

impl Default for WatchOptions {
    fn default() -> Self {
        Self {
            emit_initial: false,
            limits: Limits::default(),
            poll_interval: Duration::from_millis(250),
            idle_poll_interval: Duration::from_millis(250),
        }
    }
}

impl WatchOptions {
    /// Use the same limits as an active clipboard handle.
    #[must_use]
    pub const fn with_limits(mut self, limits: Limits) -> Self {
        self.limits = limits;
        self
    }

    /// Set active and maximum idle intervals on polling backends.
    /// Equal values select fixed polling. A zero active interval is rejected.
    #[must_use]
    pub const fn polling(mut self, active: Duration, idle: Duration) -> Self {
        self.poll_interval = active;
        self.idle_poll_interval = idle;
        self
    }

    /// Choose whether to report the initial state.
    #[must_use]
    pub const fn emit_initial(mut self, emit: bool) -> Self {
        self.emit_initial = emit;
        self
    }
}

#[derive(Default)]
struct StopState {
    stopped: bool,
    wake: Option<Box<dyn FnOnce() + Send>>,
}

/// Thread-safe, idempotent cancellation. A running callback must return on its own.
#[derive(Clone, Default)]
pub struct WatcherShutdown(Arc<Mutex<StopState>>);

impl fmt::Debug for WatcherShutdown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("WatcherShutdown")
            .field("stopped", &self.stopped())
            .finish()
    }
}

impl WatcherShutdown {
    /// Interrupt native waits, including pending Linux transfers.
    pub fn stop(&self) {
        let mut state = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        state.stopped = true;
        if let Some(wake) = state.wake.take() {
            wake();
        }
    }

    pub(crate) fn stopped(&self) -> bool {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .stopped
    }

    pub(crate) fn install(&self, wake: impl FnOnce() + Send + 'static) {
        let mut state = self
            .0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        if state.stopped {
            wake();
        } else {
            state.wake = Some(Box::new(wake));
        }
    }

    pub(crate) fn disarm(&self) {
        self.0
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .wake = None;
    }
}

/// One blocking, single-use watcher. Native resources are local to `run`.
#[derive(Debug)]
pub struct ClipboardWatcher {
    backend: Backend,
    options: WatchOptions,
    shutdown: WatcherShutdown,
}

impl ClipboardWatcher {
    /// Detect a backend for the watcher.
    ///
    /// # Errors
    /// Returns an error if no backend is available.
    pub fn new(options: WatchOptions) -> Result<Self> {
        Ok(Self::new_with_backend(Backend::detect()?, options))
    }

    /// Use an explicit backend, initialized on the thread calling [`Self::run`].
    #[must_use]
    pub fn new_with_backend(backend: Backend, options: WatchOptions) -> Self {
        Self {
            backend,
            options,
            shutdown: WatcherShutdown::default(),
        }
    }

    /// Obtain a stop handle before entering the loop.
    #[must_use]
    pub fn shutdown_handle(&self) -> WatcherShutdown {
        self.shutdown.clone()
    }

    /// Run on the calling thread until stopped or disconnected. Handle individual
    /// read failures in the callback; they do not end the loop.
    ///
    /// # Errors
    /// Returns initialization and terminal event-stream failures.
    pub fn run(self, mut on_event: impl FnMut(WatchEvent<'_>)) -> Result<()> {
        if self.shutdown.stopped() {
            return Ok(());
        }
        let result = Platform::watch(&self.backend, self.options, &self.shutdown, &mut on_event);
        self.shutdown.disarm();
        result
    }
}
