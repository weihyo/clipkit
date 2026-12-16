use std::path::{Path, PathBuf};

use percent_encoding::{NON_ALPHANUMERIC, percent_decode_str, percent_encode};

use crate::{ClipboardError, Result};

pub(super) fn file_uri(path: &Path) -> String {
    const ESCAPE: &percent_encoding::AsciiSet = &NON_ALPHANUMERIC
        .remove(b'/')
        .remove(b'-')
        .remove(b'.')
        .remove(b'_')
        .remove(b'~');
    format!(
        "file://{}",
        percent_encode(path.as_os_str().as_encoded_bytes(), ESCAPE)
    )
}

pub(super) fn paths(bytes: &[u8]) -> Result<Vec<PathBuf>> {
    let list = std::str::from_utf8(bytes).map_err(|_| ClipboardError::InvalidData)?;
    let mut files = Vec::new();
    for line in list.lines() {
        let Some(rest) = line.strip_prefix("file:") else {
            continue;
        };
        let path = if let Some(authority) = rest.strip_prefix("//") {
            let Some(index) = authority.find('/') else {
                continue;
            };
            if index > 0 && !authority[..index].eq_ignore_ascii_case("localhost") {
                continue;
            }
            &authority[index..]
        } else {
            rest
        };
        if !path.starts_with('/') {
            continue;
        }
        let decoded = percent_decode_str(path).collect::<Vec<_>>();
        if decoded.contains(&0) {
            return Err(ClipboardError::InvalidData);
        }
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStringExt as _;
            files.push(PathBuf::from(std::ffi::OsString::from_vec(decoded)));
        }
        #[cfg(not(unix))]
        if let Ok(path) = String::from_utf8(decoded) {
            files.push(PathBuf::from(path));
        }
    }
    Ok(files)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[rstest::rstest]
    #[case("/tmp/report%20final.txt", "file:///tmp/report%2520final.txt")]
    #[case("/tmp/report final.txt", "file:///tmp/report%20final.txt")]
    #[case("/tmp/report#1?.txt", "file:///tmp/report%231%3F.txt")]
    #[case("/tmp/report\r\nnext.txt", "file:///tmp/report%0D%0Anext.txt")]
    #[case("/tmp/中文.txt", "file:///tmp/%E4%B8%AD%E6%96%87.txt")]
    #[case("/tmp/report-1_~.txt", "file:///tmp/report-1_~.txt")]
    fn test_uri_recapture_decodes_local_paths_exactly_once(
        #[case] path: &str,
        #[case] uri: &str,
    ) -> Result<()> {
        assert_eq!(file_uri(Path::new(path)), uri);
        let list =
            format!("copy\nfile://remote/tmp/file\r\n{uri}\r\n#ignored\nfile://localhost/second");
        assert_eq!(
            paths(list.as_bytes())?,
            [PathBuf::from(path), PathBuf::from("/second")]
        );
        Ok(())
    }
}
