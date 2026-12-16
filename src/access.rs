use std::{fmt, path::PathBuf};

use crate::{ClipboardError, ClipboardImage, ImageEncoding, Limits, Result};

/// Portable representations in order of preference within each format.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[non_exhaustive]
pub enum StandardFormat {
    /// Plain text, including empty strings.
    Text,
    /// HTML markup.
    Html,
    /// Rich Text Format.
    Rtf,
    /// Local files in native order.
    Files,
    /// Encoded image.
    Image,
    /// A custom byte representation.
    Raw,
}

impl StandardFormat {
    pub(crate) const fn names(self) -> &'static [&'static str] {
        #[cfg(target_os = "macos")]
        match self {
            Self::Text => &["public.utf8-plain-text"],
            Self::Html => &["public.html"],
            Self::Rtf => &["public.rtf"],
            Self::Files => &["public.file-url"],
            Self::Image => &["public.png", "public.tiff", "public.jpeg"],
            Self::Raw => &[],
        }
        #[cfg(windows)]
        match self {
            Self::Text => &["CF_UNICODETEXT"],
            Self::Html => &["HTML Format"],
            Self::Rtf => &["Rich Text Format"],
            Self::Files => &["CF_HDROP"],
            Self::Image => &["PNG", "CF_DIBV5", "CF_DIB"],
            Self::Raw => &[],
        }
        #[cfg(target_os = "linux")]
        match self {
            Self::Text => &[
                "text/plain;charset=utf-8",
                "UTF8_STRING",
                "text/plain;charset=UTF-8",
                "text/plain",
                "TEXT",
                "STRING",
            ],
            Self::Html => &["text/html", "text/html;charset=utf-8"],
            Self::Rtf => &["text/rtf", "application/rtf", "text/richtext"],
            Self::Files => &[
                "text/uri-list",
                "x-special/gnome-copied-files",
                "x-special/mate-copied-files",
            ],
            Self::Image => &[
                "image/png",
                "image/tiff",
                "image/bmp",
                "image/jpeg",
                "image/webp",
            ],
            Self::Raw => &[],
        }
    }
}

/// One event or active read. Implementations retain the native lock or offer
/// only for this access and check the version again in finish.
pub(super) trait Source {
    fn begin(&mut self) -> Result<Vec<String>>;
    fn fetch(&mut self, name: &str, limit: usize) -> Result<Vec<u8>>;

    #[cfg(not(target_os = "linux"))]
    fn files(&mut self, _limit: usize) -> Result<(Vec<PathBuf>, usize)> {
        Err(ClipboardError::Unsupported)
    }

    fn finish(&mut self) -> Result<()> {
        Ok(())
    }
}

pub(super) fn read_source<T>(
    source: &mut dyn Source,
    limits: Limits,
    read: impl FnOnce(&mut ClipboardAccess<'_>) -> Result<T>,
) -> Result<T> {
    let formats = source.begin()?;
    let result = read(&mut ClipboardAccess {
        source,
        formats,
        remaining: limits.read_bytes,
        decoded_bytes: limits.decoded_bytes,
    });
    source.finish()?;
    result
}

/// Short-lived, lazy view of one selection. Missing formats return `Ok(None)`.
pub struct ClipboardAccess<'a> {
    source: &'a mut dyn Source,
    formats: Vec<String>,
    remaining: usize,
    decoded_bytes: u64,
}

impl fmt::Debug for ClipboardAccess<'_> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClipboardAccess")
            .field("count", &self.formats.len())
            .finish_non_exhaustive()
    }
}

impl ClipboardAccess<'_> {
    /// Native names enumerated for this selection, without fetching payloads.
    #[must_use]
    pub fn formats(&self) -> &[String] {
        &self.formats
    }

    /// Test for a native name without interpreting its value.
    #[must_use]
    pub fn has_raw(&self, name: &str) -> bool {
        self.formats.iter().any(|item| item == name)
    }

    /// Test for a standard format. For custom names use [`Self::has_raw`].
    #[must_use]
    pub fn has(&self, format: StandardFormat) -> bool {
        self.name(format).is_some()
    }

    fn name(&self, format: StandardFormat) -> Option<&'static str> {
        format
            .names()
            .iter()
            .copied()
            .find(|name| self.has_raw(name))
    }

    fn bytes(&mut self, name: &str) -> Result<Vec<u8>> {
        let bytes = self.source.fetch(name, self.remaining)?;
        self.remaining = self
            .remaining
            .checked_sub(bytes.len())
            .ok_or(ClipboardError::TooLarge)?;
        Ok(bytes)
    }

    /// Copy bytes of a native format. Handles are never exposed.
    ///
    /// # Errors
    /// Returns a transfer error or rejects unsafe or oversized representations.
    pub fn read_raw(&mut self, name: &str) -> Result<Option<Vec<u8>>> {
        self.has_raw(name).then(|| self.bytes(name)).transpose()
    }

    fn string(&mut self, format: StandardFormat) -> Result<Option<String>> {
        let Some(name) = self.name(format) else {
            return Ok(None);
        };
        let bytes = self.bytes(name)?;
        #[cfg(windows)]
        match format {
            StandardFormat::Text => {
                let words = bytes
                    .as_chunks::<2>()
                    .0
                    .iter()
                    .copied()
                    .map(u16::from_le_bytes)
                    .take_while(|word| *word != 0)
                    .collect::<Vec<_>>();
                if words.len() >= bytes.len() / 2 {
                    return Err(ClipboardError::InvalidData);
                }
                return String::from_utf16(&words)
                    .map(Some)
                    .map_err(|_| ClipboardError::InvalidData);
            }
            StandardFormat::Html => return crate::cf_html::decode(&bytes).map(Some),
            _ => {}
        }
        #[cfg(target_os = "linux")]
        if name == "STRING" {
            return Ok(Some(bytes.into_iter().map(char::from).collect()));
        }
        let mut text = String::from_utf8(bytes).map_err(|_| ClipboardError::InvalidData)?;
        #[cfg(windows)]
        if let Some(end) = text.find('\0') {
            text.truncate(end);
        }
        #[cfg(not(windows))]
        if text.ends_with('\0') {
            text.pop();
        }
        Ok(Some(text))
    }

    /// Check for a native concealment or history-exclusion hint, not a guarantee
    /// of secrecy. This never filters the selection on the caller's behalf.
    ///
    /// # Errors
    /// Propagates marker read failures and malformed Windows DWORDs.
    pub fn is_sensitive(&mut self) -> Result<bool> {
        #[cfg(target_os = "macos")]
        return Ok(self.has_raw("org.nspasteboard.ConcealedType"));
        #[cfg(windows)]
        {
            if self.has_raw("ExcludeClipboardContentFromMonitorProcessing") {
                return Ok(true);
            }
            if let Some(value) = self.read_raw("CanIncludeInClipboardHistory")? {
                let bytes = value
                    .first_chunk::<4>()
                    .ok_or(ClipboardError::InvalidData)?;
                return Ok(u32::from_le_bytes(*bytes) == 0);
            }
            Ok(false)
        }
        #[cfg(target_os = "linux")]
        Ok(self.read_raw("x-kde-passwordManagerHint")?.as_deref() == Some(b"secret"))
    }

    /// Read plain text, retaining empty strings.
    ///
    /// # Errors
    /// Returns a decoding or transfer error for unreadable text.
    pub fn read_text(&mut self) -> Result<Option<String>> {
        self.string(StandardFormat::Text)
    }

    /// Read HTML, validating Windows byte offsets.
    ///
    /// # Errors
    /// Returns a decoding or transfer error for unreadable markup.
    pub fn read_html(&mut self) -> Result<Option<String>> {
        self.string(StandardFormat::Html)
    }

    /// Read UTF-8 or ASCII rich text. Use raw access for legacy encodings.
    ///
    /// # Errors
    /// Returns a decoding or transfer error for unreadable RTF.
    pub fn read_rtf(&mut self) -> Result<Option<String>> {
        self.string(StandardFormat::Rtf)
    }

    /// Read local file paths without lossy conversion to display strings.
    ///
    /// # Errors
    /// Returns a transfer or decoding error for a damaged file list.
    pub fn read_files(&mut self) -> Result<Option<Vec<PathBuf>>> {
        let Some(name) = self.name(StandardFormat::Files) else {
            return Ok(None);
        };
        #[cfg(target_os = "linux")]
        {
            crate::uri::paths(&self.bytes(name)?).map(Some)
        }
        #[cfg(not(target_os = "linux"))]
        {
            let _ = name;
            let (paths, size) = self.source.files(self.remaining)?;
            self.remaining = self
                .remaining
                .checked_sub(size)
                .ok_or(ClipboardError::TooLarge)?;
            Ok(Some(paths))
        }
    }

    /// Prefer native PNG. Decode the owned bytes outside the access closure.
    ///
    /// # Errors
    /// Returns a transfer error if the offered bytes cannot be copied.
    pub fn read_image(&mut self) -> Result<Option<ClipboardImage>> {
        let Some(name) = self.name(StandardFormat::Image) else {
            return Ok(None);
        };
        self.image(name).map(Some)
    }

    fn image(&mut self, name: &str) -> Result<ClipboardImage> {
        Ok(
            ClipboardImage::from_bytes(ImageEncoding::for_name(name), self.bytes(name)?)
                .with_decode_limit(self.decoded_bytes),
        )
    }

    /// Copy alternate representations from this same selection. Unlike
    /// [`Self::read_image`], this may transfer more than one image. Decode the
    /// returned candidates after the outer read succeeds. The first readable
    /// representation is preferred and all bytes share this read's budget.
    ///
    /// # Errors
    /// Propagates source changes, timeouts, and errors if no candidate can be read.
    #[cfg(feature = "image")]
    pub fn read_image_with_fallback(&mut self) -> Result<Option<ClipboardImage>> {
        let mut image: Option<ClipboardImage> = None;
        let mut failure = None;
        for &name in StandardFormat::Image.names() {
            if !self.has_raw(name) {
                continue;
            }
            match self.image(name) {
                Ok(candidate) => match &mut image {
                    None => image = Some(candidate),
                    Some(first) => first.add_fallback(candidate),
                },
                Err(
                    error @ (ClipboardError::InvalidData
                    | ClipboardError::Transfer
                    | ClipboardError::Unsupported),
                ) => {
                    failure = Some(error);
                }
                Err(ClipboardError::TooLarge) if image.is_some() => break,
                Err(error) => return Err(error),
            }
        }
        if image.is_none()
            && let Some(error) = failure
        {
            return Err(error);
        }
        Ok(image)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Selection {
        changed: bool,
    }

    impl Source for Selection {
        fn begin(&mut self) -> Result<Vec<String>> {
            Ok(vec![
                StandardFormat::Text.names()[0].into(),
                "extra".into(),
                "marker".into(),
            ])
        }
        fn fetch(&mut self, name: &str, _: usize) -> Result<Vec<u8>> {
            if name == "extra" {
                return Err(ClipboardError::Transfer);
            }
            if name == "marker" {
                return Ok(1u32.to_le_bytes().to_vec());
            }
            Ok(if cfg!(windows) { vec![0, 0] } else { vec![] })
        }
        fn finish(&mut self) -> Result<()> {
            if self.changed {
                Err(ClipboardError::ChangedDuringRead)
            } else {
                Ok(())
            }
        }
    }

    #[test]
    fn test_read_marker_checks_value_and_charges_each_transfer() -> Result<()> {
        let mut source = Selection { changed: false };
        read_source(&mut source, Limits::default(), |access| {
            access.remaining = 6;
            assert!(access.has_raw("marker"));
            assert_eq!(access.read_raw("marker")?, Some(vec![1, 0, 0, 0]));
            assert_eq!(access.read_raw("marker"), Err(ClipboardError::TooLarge));
            Ok(())
        })
    }

    #[test]
    fn test_read_superseded_result_is_discarded_and_next_read_succeeds() {
        let mut source = Selection { changed: true };
        let read = |access: &mut ClipboardAccess<'_>| {
            let text = access.read_text()?;
            assert_eq!(access.read_raw("extra"), Err(ClipboardError::Transfer));
            Ok((text, access.read_html()?))
        };
        assert_eq!(
            read_source(&mut source, Limits::default(), read),
            Err(ClipboardError::ChangedDuringRead)
        );
        source.changed = false;
        assert_eq!(
            read_source(&mut source, Limits::default(), read),
            Ok((Some(String::new()), None))
        );
    }
}
