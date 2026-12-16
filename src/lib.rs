//! Synchronous system clipboard access, with no GUI or executor dependency.
//!
//! Read all representations of a copy in one closure. Return owned data and
//! perform side effects **after** the outer result succeeds: the source may
//! change even after the last individual format was read.
//!
//! ```no_run
//! use clipkit::{Clipboard, ClipboardError};
//!
//! let mut clipboard = Clipboard::new()?;
//! let (text, html) = clipboard.read(|access| {
//!     Ok((access.read_text()?, access.read_html()?))
//! })?;
//! # Ok::<(), ClipboardError>(())
//! ```

#[expect(
    clippy::redundant_pub_crate,
    reason = "Only the native drivers and watcher construct access views"
)]
mod access;
#[expect(
    clippy::redundant_pub_crate,
    reason = "The driver contract is shared by private platform modules, not consumers"
)]
mod backend;
#[expect(
    clippy::redundant_pub_crate,
    reason = "Drivers need the validated entries, but callers must use the batch builder"
)]
mod batch;
#[cfg(any(windows, test))]
#[expect(
    clippy::redundant_pub_crate,
    reason = "The access and batch modules share the private Windows wire format"
)]
mod cf_html;
mod options;
#[cfg_attr(
    feature = "image",
    expect(
        clippy::redundant_pub_crate,
        reason = "Only the batch builder uses the native image encoders"
    )
)]
mod picture;
#[cfg(any(target_os = "linux", test))]
#[expect(
    clippy::redundant_pub_crate,
    reason = "The Linux drivers and access module share file URI conversion"
)]
mod uri;
mod watch;

const MAX_PIXELS_BYTES: u64 = 256 * 1024 * 1024;

use std::fmt;

use backend::Driver as _;

pub use access::{ClipboardAccess, StandardFormat};
pub use batch::ClipboardBatch;
pub use options::{Capabilities, ChangeDetection, Limits};
pub use picture::{ClipboardImage, ImageEncoding};
pub use watch::{ClipboardChange, ClipboardWatcher, WatchEvent, WatchOptions, WatcherShutdown};

/// Maximum aggregate encoded bytes fetched in one read.
pub const MAX_READ_BYTES: usize = 64 * 1024 * 1024;

type Result<T> = std::result::Result<T, ClipboardError>;

/// Failures never include clipboard contents, paths or native error messages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum ClipboardError {
    /// No usable display, protocol or system connection.
    #[error("clipboard unavailable")]
    Unavailable,
    /// The clipboard could not be opened after bounded retries.
    #[error("clipboard busy")]
    Busy,
    /// The clipboard owner or version changed while reading.
    #[error("clipboard changed during read")]
    ChangedDuringRead,
    /// The total selection transfer deadline elapsed.
    #[error("clipboard transfer timed out")]
    Timeout,
    /// The encoded or decoded data exceeds a safety limit.
    #[error("clipboard data too large")]
    TooLarge,
    /// A representation was present but malformed.
    #[error("invalid clipboard data")]
    InvalidData,
    /// The batch is empty, has conflicting formats or contains invalid input.
    #[error("invalid clipboard batch")]
    InvalidInput,
    /// This backend cannot transfer the requested representation.
    #[error("unsupported clipboard format")]
    Unsupported,
    /// The individual representations are valid but cannot be written together.
    #[error("unsupported clipboard format combination")]
    UnsupportedCombination,
    /// A native operation failed without a more specific cause.
    #[error("clipboard operation failed")]
    Transfer,
    /// The caller revoked a write before the native mutation.
    #[error("clipboard write cancelled")]
    Cancelled,
    /// The watcher was stopped during a transfer.
    #[error("clipboard watcher stopped")]
    Stopped,
}

/// Whether a failed write might already have replaced the old contents.
#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error)]
#[non_exhaustive]
pub enum WriteError {
    /// The system clipboard has not been modified.
    #[error("clipboard not written: {0}")]
    NotWritten(#[from] ClipboardError),
    /// The clipboard was cleared or partly populated. Do not retry.
    #[error("clipboard partially written ({0:?})")]
    Partial(StandardFormat),
    /// The request was submitted, but its outcome cannot be established.
    #[error("clipboard write outcome unknown")]
    Unknown,
}

/// A reusable backend choice, not an open native connection.
#[derive(Clone, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum Backend {
    /// The system pasteboard or Windows clipboard.
    #[cfg(not(target_os = "linux"))]
    Native,
    /// The X11 CLIPBOARD selection.
    #[cfg(target_os = "linux")]
    X11,
    /// The regular selection on one named Wayland seat.
    #[cfg(all(target_os = "linux", feature = "wayland"))]
    Wayland(String),
}

/// Linux backend choice, shared by readers, writers and watchers.
#[cfg(target_os = "linux")]
pub type LinuxBackend = Backend;

impl Backend {
    /// Prefer a usable native Wayland seat, then X11 on Linux.
    ///
    /// # Errors
    /// Returns [`ClipboardError::Unavailable`] if no backend is available.
    pub fn detect() -> Result<Self> {
        backend::Platform::detect()
    }
}

/// Keep this alive while other applications may request X11 selection data.
pub struct Clipboard(backend::Platform);

impl fmt::Debug for Clipboard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Clipboard").finish_non_exhaustive()
    }
}

impl Clipboard {
    /// Select and initialize a clipboard backend.
    ///
    /// # Errors
    /// Returns an error if detection or initialization fails.
    pub fn new() -> Result<Self> {
        Self::new_with_backend(Backend::detect()?)
    }

    /// Initialize a specific backend without fallback.
    ///
    /// # Errors
    /// Returns an error if the selected backend cannot be initialized.
    pub fn new_with_backend(backend: Backend) -> Result<Self> {
        backend::Platform::new(backend).map(Self)
    }

    /// Override resource limits for reads and Linux transfers on this instance.
    #[must_use]
    pub const fn with_limits(mut self, limits: Limits) -> Self {
        self.0.limits = limits;
        self
    }

    /// Read plain text without inspecting other representations.
    ///
    /// # Errors
    /// Propagates access or decoding errors. Missing text returns `Ok(None)`.
    pub fn get_text(&mut self) -> Result<Option<String>> {
        #[expect(
            clippy::redundant_closure_for_method_calls,
            reason = "The method item fixes the access lifetime; read needs a higher-ranked closure"
        )]
        self.read(|access| access.read_text())
    }

    /// Replace the selection with plain text.
    ///
    /// # Errors
    /// Returns the same failure stages as [`Self::write`].
    pub fn set_text(&mut self, text: impl Into<String>) -> std::result::Result<(), WriteError> {
        self.write(&ClipboardBatch::new().text(text))
    }

    /// Read the current selection. Keep the closure short; it may hold a system lock.
    ///
    /// # Errors
    /// Propagates access errors and rejects results from a superseded source.
    pub fn read<T>(
        &mut self,
        read: impl FnOnce(&mut ClipboardAccess<'_>) -> Result<T>,
    ) -> Result<T> {
        self.0.read(read)
    }

    /// Publish a nonempty batch. Success does not confirm a paste.
    ///
    /// # Errors
    /// See [`WriteError`] before deciding whether a retry is safe.
    pub fn write(&mut self, batch: &ClipboardBatch) -> std::result::Result<(), WriteError> {
        self.write_if(batch, || true)
    }

    /// Check whether a pending write is still wanted just before native submission.
    /// The check can run on a worker thread and must not block. Returning false
    /// leaves the selection untouched. Submission itself cannot be rolled back.
    ///
    /// # Errors
    /// Returns [`ClipboardError::Cancelled`] inside [`WriteError::NotWritten`] if
    /// the check fails, otherwise the same failure stages as [`Self::write`].
    pub fn write_if(
        &mut self,
        batch: &ClipboardBatch,
        current: impl FnOnce() -> bool + Send + 'static,
    ) -> std::result::Result<(), WriteError> {
        batch.validate()?;
        self.0.write(batch, Box::new(current))
    }

    /// Explicitly remove the current selection.
    ///
    /// # Errors
    /// Returns the failure stage if clearing cannot be confirmed.
    pub fn clear(&mut self) -> std::result::Result<(), WriteError> {
        self.0.clear()
    }
}
