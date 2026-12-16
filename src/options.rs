use std::time::Duration;

use crate::{Backend, ImageEncoding, MAX_READ_BYTES};

/// Per-instance budgets. Watchers and active reads have the same defaults.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Limits {
    /// Aggregate encoded bytes in a single read.
    pub read_bytes: usize,
    /// Bytes occupied by decoded image pixels, not the total process heap.
    pub decoded_bytes: u64,
    /// Linux selection transfer budget; progress does not reset it.
    pub transfer_timeout: Duration,
}

impl Default for Limits {
    fn default() -> Self {
        Self {
            read_bytes: MAX_READ_BYTES,
            decoded_bytes: crate::MAX_PIXELS_BYTES,
            transfer_timeout: Duration::from_secs(1),
        }
    }
}

/// How a backend learns about a new selection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum ChangeDetection {
    /// Periodically sample a version number. Intermediate versions may coalesce.
    Polling,
    /// A native notification followed by a version-checked or locked read.
    Notification,
    /// Each notification supplies its own source for reading.
    Offer,
}

/// Backend properties, not a guarantee that a particular application can paste.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub struct Capabilities {
    /// Native change delivery mechanism.
    pub changes: ChangeDetection,
    /// Keep the clipboard handle alive after writing to serve requests.
    pub requires_owner: bool,
    /// Recognized encoded images, in read preference order. Decoding needs `image`.
    pub images: &'static [ImageEncoding],
}

impl Backend {
    /// Inspect the chosen backend without opening a new connection.
    #[must_use]
    pub const fn capabilities(&self) -> Capabilities {
        let (changes, requires_owner) = match self {
            #[cfg(target_os = "macos")]
            Self::Native => (ChangeDetection::Polling, false),
            #[cfg(windows)]
            Self::Native => (ChangeDetection::Notification, false),
            #[cfg(target_os = "linux")]
            Self::X11 => (ChangeDetection::Notification, true),
            #[cfg(all(target_os = "linux", feature = "wayland"))]
            Self::Wayland(_) => (ChangeDetection::Offer, false),
        };
        Capabilities {
            changes,
            requires_owner,
            images: ImageEncoding::supported(),
        }
    }
}
