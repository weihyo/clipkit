//! Windows HTML Clipboard Format offsets are byte positions from the start of
//! the entire payload, not character counts or indices into the document.

use crate::{ClipboardError, Result};

pub(super) fn encode(html: &str) -> String {
    let header = |start, end, fragment, limit| {
        format!(
            "Version:1.0\r\nStartHTML:{start:010}\r\nEndHTML:{end:010}\r\n\
                 StartFragment:{fragment:010}\r\nEndFragment:{limit:010}\r\n"
        )
    };
    // A recaptured document may contain markup outside the selection.
    // Preserve the fragment boundaries rather than pasting that context.
    let (before, after, first, last) = if let Some((_, rest)) =
        html.split_once("<!--StartFragment-->")
        && let Some((fragment, _)) = rest.split_once("<!--EndFragment-->")
    {
        let first = html.len() - rest.len();
        ("", "", first, first + fragment.len())
    } else if html
        .trim_start()
        .get(..5)
        .is_some_and(|tag| tag.eq_ignore_ascii_case("<html"))
    {
        ("", "", 0, html.len())
    } else {
        (
            "<html><body><!--StartFragment-->",
            "<!--EndFragment--></body></html>",
            0,
            html.len(),
        )
    };
    let start = header(0, 0, 0, 0).len();
    let base = start + before.len();
    let offsets = header(
        start,
        base + html.len() + after.len(),
        base + first,
        base + last,
    );
    format!("{offsets}{before}{html}{after}\0")
}

pub(super) fn decode(bytes: &[u8]) -> Result<String> {
    let field = |key: &str| -> Result<(i64, usize)> {
        let mut position = 0;
        for line in bytes.split_inclusive(|b| *b == b'\n').take(16) {
            position += line.len();
            let line = std::str::from_utf8(line).map_err(|_| ClipboardError::InvalidData)?;
            if let Some(value) = line.strip_prefix(key) {
                return Ok((
                    value
                        .trim()
                        .parse()
                        .map_err(|_| ClipboardError::InvalidData)?,
                    position,
                ));
            }
            if !line.contains(':') {
                break;
            }
        }
        Err(ClipboardError::InvalidData)
    };
    let (start, _) = field("StartHTML:")?;
    let (end, _) = field("EndHTML:")?;
    let (first, _) = field("StartFragment:")?;
    let (last, header) = field("EndFragment:")?;
    let offset = |n| usize::try_from(n).map_err(|_| ClipboardError::InvalidData);
    let (first, last) = (offset(first)?, offset(last)?);
    let (start, end) = match (start, end) {
        (-1, -1) => (first, last),
        (start, end) => (offset(start)?, offset(end)?),
    };
    if start < header || start > first || first > last || last > end || end > bytes.len() {
        return Err(ClipboardError::InvalidData);
    }
    let html = std::str::from_utf8(&bytes[start..end]).map_err(|_| ClipboardError::InvalidData)?;
    if !html.is_char_boundary(first - start) || !html.is_char_boundary(last - start) {
        return Err(ClipboardError::InvalidData);
    }
    Ok(html.to_owned())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_html_utf8_offsets_and_document_recopy() -> Result<()> {
        let encoded = encode("<b>中文</b>");
        let html = decode(encoded.as_bytes())?;
        assert_eq!(
            html,
            "<html><body><!--StartFragment--><b>中文</b><!--EndFragment--></body></html>"
        );
        // Recapturing a document must not expand the selection to include its
        // context. Check the wire offsets, not just the decoded HTML.
        assert_eq!(encode(&html), encoded);
        let document =
            "<!doctype html><html>背景<!--StartFragment-->中文<!--EndFragment-->tail</html>";
        let wire = encode(document);
        assert_eq!(decode(wire.as_bytes())?, document);
        let field = |name: &str| {
            wire.lines()
                .find_map(|line| line.strip_prefix(name)?.parse::<usize>().ok())
                .ok_or(ClipboardError::InvalidData)
        };
        assert_eq!(
            wire.get(field("StartFragment:")?..field("EndFragment:")?),
            Some("中文")
        );
        Ok(())
    }

    #[test]
    fn test_html_missing_context_and_bad_fragment_boundaries() -> Result<()> {
        let payload = |first: usize, last: usize| {
            format!(
                "StartHTML:-1\r\nEndHTML:-1\r\nStartFragment:{first:010}\r\nEndFragment:{last:010}\r\n中"
            )
        };
        let end = payload(0, 0).len();
        assert_eq!(decode(payload(end - 3, end).as_bytes())?, "中");
        for (start, limit) in [(end - 1, end), (end, end - 3), (0, end), (end, end + 1)] {
            assert_eq!(
                decode(payload(start, limit).as_bytes()),
                Err(ClipboardError::InvalidData)
            );
        }
        Ok(())
    }
}
