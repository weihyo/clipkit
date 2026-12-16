use std::{fmt, path::PathBuf, sync::Arc};

use crate::{ClipboardError, Result, StandardFormat};

pub(super) struct Entry {
    pub(crate) format: StandardFormat,
    pub(crate) name: String,
    // Share the caller's allocation with delayed owners and UTF-8 aliases.
    pub(crate) bytes: Arc<Vec<u8>>,
}

/// Owned representations of one logical copy. Duplicate formats are errors,
/// not implicit replacements. Debug output omits all payloads.
#[derive(Default)]
#[must_use]
pub struct ClipboardBatch {
    pub(crate) entries: Vec<Entry>,
    pub(crate) paths: Vec<PathBuf>,
    invalid: bool,
}

impl fmt::Debug for ClipboardBatch {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClipboardBatch")
            .field("formats", &self.entries.len())
            .finish_non_exhaustive()
    }
}

impl ClipboardBatch {
    /// Start an empty batch. Add at least one representation before writing.
    pub const fn new() -> Self {
        Self {
            entries: Vec::new(),
            paths: Vec::new(),
            invalid: false,
        }
    }

    fn push(&mut self, format: StandardFormat, name: &str, bytes: Vec<u8>) {
        self.entries.push(Entry {
            format,
            name: name.into(),
            bytes: Arc::new(bytes),
        });
    }

    /// Add plain text. Interior NULs are not portable.
    pub fn text(mut self, text: impl Into<String>) -> Self {
        let text = text.into();
        self.invalid |= text.contains('\0');
        #[cfg(windows)]
        let bytes = text
            .encode_utf16()
            .chain([0])
            .flat_map(u16::to_le_bytes)
            .collect();
        #[cfg(not(windows))]
        let bytes = text.into_bytes();
        self.push(StandardFormat::Text, StandardFormat::Text.names()[0], bytes);
        self
    }

    /// Add an HTML fragment or document.
    pub fn html(mut self, html: impl Into<String>) -> Self {
        let html = html.into();
        self.invalid |= html.contains('\0');
        #[cfg(windows)]
        let html = crate::cf_html::encode(&html);
        self.push(
            StandardFormat::Html,
            StandardFormat::Html.names()[0],
            html.into_bytes(),
        );
        self
    }

    /// Add UTF-8 or ASCII rich text.
    pub fn rtf(mut self, rtf: impl Into<String>) -> Self {
        let rtf = rtf.into();
        self.invalid |= rtf.contains('\0');
        #[cfg(windows)]
        let rtf = rtf + "\0";
        self.push(
            StandardFormat::Rtf,
            StandardFormat::Rtf.names()[0],
            rtf.into_bytes(),
        );
        self
    }

    /// Add a nonempty, ordered list of absolute local paths.
    pub fn files(mut self, paths: impl IntoIterator<Item = impl Into<PathBuf>>) -> Self {
        self.invalid |= !self.paths.is_empty();
        self.paths = paths.into_iter().map(Into::into).collect();
        self.invalid |= self.paths.is_empty();
        self
    }

    /// Supply already encoded PNG bytes. No codec is invoked.
    pub fn png(mut self, png: Vec<u8>) -> Self {
        self.invalid |= !png.starts_with(b"\x89PNG\r\n\x1a\n");
        self.push(StandardFormat::Image, StandardFormat::Image.names()[0], png);
        self
    }

    /// Validate a static PNG of at most [`crate::MAX_READ_BYTES`] bytes.
    /// See [`Self::validated_png_with_limit`] to change the encoded size limit.
    ///
    /// # Errors
    /// Rejects corrupt or oversized images before changing the clipboard.
    #[cfg(feature = "image")]
    pub fn validated_png(self, png: Vec<u8>) -> Result<Self> {
        self.validated_png_with_limit(png, crate::MAX_READ_BYTES)
    }

    /// Validate a static PNG and add its original bytes without re-encoding.
    /// On Windows also prepare a DIBV5 for applications without PNG support.
    ///
    /// `max_encoded_bytes` applies only to this PNG. It does not change the
    /// decoded pixel limit or the clipboard read budget. Bound the input when
    /// loading it: this method receives an already allocated buffer.
    ///
    /// # Errors
    /// Returns [`ClipboardError::TooLarge`] if the encoded bytes or decoded
    /// pixels exceed their limits. Rejects invalid PNG data before submission.
    #[cfg(feature = "image")]
    pub fn validated_png_with_limit(self, png: Vec<u8>, max_encoded_bytes: usize) -> Result<Self> {
        if png.len() > max_encoded_bytes {
            return Err(ClipboardError::TooLarge);
        }
        if !png.ends_with(b"\x00\x00\x00\x00IEND\xaeB\x60\x82") {
            return Err(ClipboardError::InvalidData);
        }
        #[cfg(windows)]
        {
            let data = crate::ClipboardImage::from_bytes(crate::ImageEncoding::Png, png);
            let decoded = data.decode()?;
            self.png(data.into_bytes()).with_bitmap(&decoded)
        }
        #[cfg(not(windows))]
        {
            crate::picture::validate_png(&png)?;
            Ok(self.png(png))
        }
    }

    /// Ask clipboard managers to conceal this item or exclude it from history.
    /// This is advisory; it does not make the clipboard private.
    pub fn sensitive(self) -> Self {
        #[cfg(target_os = "macos")]
        return self.raw("org.nspasteboard.ConcealedType", Vec::new());
        #[cfg(windows)]
        return self
            .raw(
                "ExcludeClipboardContentFromMonitorProcessing",
                1u32.to_le_bytes().to_vec(),
            )
            .raw("CanIncludeInClipboardHistory", 0u32.to_le_bytes().to_vec())
            .raw("CanUploadToCloudClipboard", 0u32.to_le_bytes().to_vec());
        #[cfg(target_os = "linux")]
        return self.raw("x-kde-passwordManagerHint", b"secret".to_vec());
    }

    /// Encode a PNG and, on Windows, a compatible bitmap before publication.
    ///
    /// # Errors
    /// Returns an error for excessive dimensions or an encoding failure.
    #[cfg(feature = "image")]
    pub fn image(self, image: &image::DynamicImage) -> Result<Self> {
        let batch = self.png(crate::picture::encode_png(image)?);
        #[cfg(windows)]
        return batch.with_bitmap(image);
        #[cfg(not(windows))]
        Ok(batch)
    }

    #[cfg(all(windows, feature = "image"))]
    fn with_bitmap(mut self, image: &image::DynamicImage) -> Result<Self> {
        self.push(
            StandardFormat::Image,
            "CF_DIBV5",
            crate::picture::dib(image)?,
        );
        Ok(self)
    }

    /// Add a named native byte representation, not a native handle.
    pub fn raw(mut self, name: &str, data: Vec<u8>) -> Self {
        self.push(StandardFormat::Raw, name, data);
        self
    }

    /// Validate the batch without connecting to a desktop.
    ///
    /// # Errors
    /// Rejects invalid paths, conflicting names and empty batches. A backend
    /// may impose additional constraints before modifying the selection.
    pub fn validate(&self) -> Result<()> {
        if self.invalid
            || (self.entries.is_empty() && self.paths.is_empty())
            || self
                .paths
                .iter()
                .any(|path| !path.is_absolute() || path.as_os_str().as_encoded_bytes().contains(&0))
        {
            return Err(ClipboardError::InvalidInput);
        }
        for (i, entry) in self.entries.iter().enumerate() {
            if entry.name.is_empty()
                || entry.name.len() > 255
                || entry.name.contains('\0')
                || self.entries[..i]
                    .iter()
                    .any(|other| other.name.eq_ignore_ascii_case(&entry.name))
                || (!self.paths.is_empty()
                    && StandardFormat::Files.names().contains(&entry.name.as_str()))
            {
                return Err(ClipboardError::InvalidInput);
            }
        }
        Ok(())
    }
}
