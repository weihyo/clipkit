use std::fmt;

use crate::MAX_PIXELS_BYTES;
#[cfg(feature = "image")]
use crate::{ClipboardError, Result};

/// Encoding of the native image bytes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[non_exhaustive]
pub enum ImageEncoding {
    /// Portable Network Graphics.
    Png,
    /// Tagged Image File Format.
    Tiff,
    /// Windows bitmap without a file header.
    Dib,
    /// Bitmap file with a header.
    Bmp,
    /// JPEG compressed image.
    Jpeg,
    /// WebP compressed image.
    WebP,
}

impl ImageEncoding {
    pub(super) const fn supported() -> &'static [Self] {
        #[cfg(target_os = "macos")]
        return &[Self::Png, Self::Tiff, Self::Jpeg];
        #[cfg(windows)]
        return &[Self::Png, Self::Dib];
        #[cfg(target_os = "linux")]
        return &[Self::Png, Self::Tiff, Self::Bmp, Self::Jpeg, Self::WebP];
    }

    pub(super) fn for_name(name: &str) -> Self {
        match name {
            "public.tiff" | "image/tiff" => Self::Tiff,
            "CF_DIB" | "CF_DIBV5" => Self::Dib,
            "image/bmp" => Self::Bmp,
            "public.jpeg" | "image/jpeg" => Self::Jpeg,
            "image/webp" => Self::WebP,
            _ => Self::Png,
        }
    }
}

/// An owned, still-encoded image. Safe to move out of a read closure.
pub struct ClipboardImage {
    encoding: ImageEncoding,
    bytes: Vec<u8>,
    decoded_bytes: u64,
    #[cfg(feature = "image")]
    alternatives: Vec<(ImageEncoding, Vec<u8>)>,
}

impl fmt::Debug for ClipboardImage {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("ClipboardImage")
            .field("encoding", &self.encoding)
            .field("len", &self.bytes.len())
            .finish_non_exhaustive()
    }
}

impl ClipboardImage {
    /// Wrap native bytes without decoding them. Validation happens on decode.
    #[must_use]
    pub const fn from_bytes(encoding: ImageEncoding, bytes: Vec<u8>) -> Self {
        Self {
            encoding,
            bytes,
            decoded_bytes: MAX_PIXELS_BYTES,
            #[cfg(feature = "image")]
            alternatives: Vec::new(),
        }
    }

    /// Set the maximum number of bytes in a decoded pixel buffer.
    #[must_use]
    pub const fn with_decode_limit(mut self, limit: u64) -> Self {
        self.decoded_bytes = limit;
        self
    }

    #[cfg(feature = "image")]
    pub(super) fn add_fallback(&mut self, other: Self) {
        self.alternatives.push((other.encoding, other.bytes));
    }

    /// Encoding of the preferred representation.
    #[must_use]
    pub const fn encoding(&self) -> ImageEncoding {
        self.encoding
    }

    /// Borrow the encoded bytes.
    #[must_use]
    pub fn bytes(&self) -> &[u8] {
        &self.bytes
    }

    /// Take the original encoded bytes.
    #[must_use]
    pub fn into_bytes(self) -> Vec<u8> {
        self.bytes
    }

    /// Decode without forcing conversion to RGBA. Limit the decoded allocation
    /// separately from the compressed selection. When alternatives were
    /// explicitly requested, try them on invalid or unsupported data only.
    ///
    /// # Errors
    /// Rejects corrupt images or dimensions exceeding the pixel budget.
    #[cfg(feature = "image")]
    pub fn decode(&self) -> Result<image::DynamicImage> {
        let mut result = decode(self.encoding, &self.bytes, self.decoded_bytes);
        for (encoding, bytes) in &self.alternatives {
            if !matches!(
                result,
                Err(ClipboardError::InvalidData | ClipboardError::Unsupported)
            ) {
                break;
            }
            result = decode(*encoding, bytes, self.decoded_bytes);
        }
        result
    }
}

#[cfg(feature = "image")]
fn decode(encoding: ImageEncoding, bytes: &[u8], limit: u64) -> Result<image::DynamicImage> {
    use image::{ImageDecoder, ImageFormat, ImageReader, codecs::bmp::BmpDecoder};
    let input = std::io::Cursor::new(bytes);
    let format = match encoding {
        ImageEncoding::Jpeg => ImageFormat::Jpeg,
        ImageEncoding::WebP => ImageFormat::WebP,
        ImageEncoding::Png => ImageFormat::Png,
        ImageEncoding::Tiff => ImageFormat::Tiff,
        ImageEncoding::Bmp => ImageFormat::Bmp,
        ImageEncoding::Dib => {
            // V4 and V5 store bitfields inside the header. Normalize to
            // V3 so the headerless BMP decoder does not skip another
            // three masks at the start of the pixel array.
            let normalized;
            let input = if let [size @ (108 | 124), 0, 0, 0, ..] = bytes
                && bytes.get(16..20) == Some(&3u32.to_le_bytes())
            {
                let pixels = bytes
                    .get(usize::from(*size)..)
                    .ok_or(ClipboardError::InvalidData)?;
                normalized = [&56u32.to_le_bytes()[..], &bytes[4..56], pixels].concat();
                std::io::Cursor::new(normalized.as_slice())
            } else {
                input
            };
            let decoder =
                BmpDecoder::new_without_file_header(input).map_err(|e| image_error(&e))?;
            check_pixels(decoder.dimensions(), decoder.color_type(), limit)?;
            return image::DynamicImage::from_decoder(decoder).map_err(|e| image_error(&e));
        }
    };
    let mut reader = ImageReader::with_format(input, format);
    let mut limits = image::Limits::default();
    limits.max_alloc = Some(limit);
    reader.limits(limits);
    let decoder = reader.into_decoder().map_err(|e| image_error(&e))?;
    check_pixels(decoder.dimensions(), decoder.color_type(), limit)?;
    image::DynamicImage::from_decoder(decoder).map_err(|e| image_error(&e))
}

#[cfg(feature = "image")]
fn check_pixels((width, height): (u32, u32), color: image::ColorType, limit: u64) -> Result<()> {
    let pixels = u64::from(width) * u64::from(height);
    if pixels == 0 {
        return Err(ClipboardError::InvalidData);
    }
    if pixels > limit / u64::from(color.bytes_per_pixel()) {
        return Err(ClipboardError::TooLarge);
    }
    Ok(())
}

#[cfg(feature = "image")]
const fn image_error(error: &image::ImageError) -> ClipboardError {
    match error {
        image::ImageError::Limits(_) => ClipboardError::TooLarge,
        image::ImageError::Unsupported(_) => ClipboardError::Unsupported,
        _ => ClipboardError::InvalidData,
    }
}

// Check the compressed stream row by row. Do not allocate a full pixel
// buffer or run a second PNG encoder for a cached screenshot.
#[cfg(all(feature = "image", not(windows)))]
pub(super) fn validate_png(bytes: &[u8]) -> Result<()> {
    let error = |e: png::DecodingError| match e {
        png::DecodingError::LimitsExceeded => ClipboardError::TooLarge,
        _ => ClipboardError::InvalidData,
    };
    let mut decoder = png::Decoder::new(std::io::Cursor::new(bytes));
    decoder.ignore_checksums(false);
    decoder.set_ignore_text_chunk(true);
    decoder.set_ignore_iccp_chunk(true);
    decoder.set_transformations(png::Transformations::EXPAND);
    let mut reader = decoder.read_info().map_err(error)?;
    if reader.info().animation_control.is_some() {
        return Err(ClipboardError::Unsupported);
    }
    if reader
        .output_buffer_size()
        .is_none_or(|n| n as u64 > MAX_PIXELS_BYTES)
    {
        return Err(ClipboardError::TooLarge);
    }
    while reader.next_row().map_err(error)?.is_some() {}
    reader.finish().map_err(error)
}

#[cfg(feature = "image")]
pub(super) fn encode_png(image: &image::DynamicImage) -> Result<Vec<u8>> {
    check_pixels(
        (image.width(), image.height()),
        image.color(),
        MAX_PIXELS_BYTES,
    )?;
    let mut bytes = std::io::Cursor::new(Vec::new());
    image
        .write_to(&mut bytes, image::ImageFormat::Png)
        .map_err(|e| image_error(&e))?;
    Ok(bytes.into_inner())
}

#[cfg(all(feature = "image", any(windows, test)))]
pub(super) fn dib(image: &image::DynamicImage) -> Result<Vec<u8>> {
    // BITMAPV5HEADER, top-down, BI_BITFIELDS with explicit BGRA masks.
    check_pixels(
        (image.width(), image.height()),
        image::ColorType::Rgba8,
        MAX_PIXELS_BYTES,
    )?;
    let height = i32::try_from(image.height()).map_err(|_| ClipboardError::TooLarge)?;
    let mut bytes = vec![0; 124];
    for (offset, value) in [
        (0, 124),
        (4, image.width()),
        (8, (-height).cast_unsigned()),
        (12, (32 << 16) | 1),
        (16, 3),
        (20, image.width() * image.height() * 4),
        (40, 0x00ff_0000),
        (44, 0x0000_ff00),
        (48, 0x0000_00ff),
        (52, 0xff00_0000),
        (56, 0x7352_4742),
        (108, 4),
    ] {
        bytes[offset..offset + 4].copy_from_slice(&value.to_le_bytes());
    }
    let pixels = image.to_rgba8();
    bytes.reserve(pixels.len());
    for pixel in pixels.pixels() {
        let [r, g, b, a] = pixel.0;
        bytes.extend_from_slice(&[b, g, r, a]);
    }
    Ok(bytes)
}

#[cfg(all(test, feature = "image"))]
mod tests {
    use super::*;

    #[test]
    fn test_dib_alpha_orientation_and_excessive_dimensions() -> Result<()> {
        let image = image::DynamicImage::ImageRgba8(image::ImageBuffer::from_fn(1, 2, |_, y| {
            if y == 0 {
                image::Rgba([10, 50, 30, 80])
            } else {
                image::Rgba([70, 60, 10, 255])
            }
        }));
        let mut payload = ClipboardImage::from_bytes(ImageEncoding::Dib, dib(&image)?);
        assert_eq!(payload.decode()?, image);
        payload.bytes[4..8].copy_from_slice(&i32::MAX.to_le_bytes());
        assert!(payload.decode().is_err());
        assert_eq!(
            check_pixels((u32::MAX, u32::MAX), image.color(), MAX_PIXELS_BYTES),
            Err(ClipboardError::TooLarge)
        );
        Ok(())
    }

    #[test]
    fn test_png_rgb_decode_preserves_original_color_type() -> Result<()> {
        let image = image::DynamicImage::new_rgb8(2, 1);
        let payload = ClipboardImage::from_bytes(ImageEncoding::Png, encode_png(&image)?);
        assert_eq!(payload.decode()?, image);
        Ok(())
    }
}
