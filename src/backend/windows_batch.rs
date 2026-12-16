//! The clipboard must be open before clearing it. After that boundary a
//! failure is partial even when the very first representation fails.

use crate::{StandardFormat, WriteError};

pub(super) fn publish<'a>(
    data: impl IntoIterator<Item = (u32, StandardFormat, &'a [u8])>,
    clear: impl FnOnce() -> bool,
    mut set: impl FnMut(u32, &[u8]) -> bool,
) -> Result<(), WriteError> {
    if !clear() {
        return Err(WriteError::Unknown);
    }
    for (code, format, bytes) in data {
        if !set(code, bytes) {
            return Err(WriteError::Partial(format));
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_failed_clear_does_not_write_and_second_failure_is_partial() {
        let data = [
            (1, StandardFormat::Text, b"one".as_slice()),
            (2, StandardFormat::Html, b"two"),
            (3, StandardFormat::Rtf, b"three"),
        ];
        let mut applied = Vec::new();
        let mut set = |code, _: &[u8]| {
            applied.push(code);
            code != 2
        };
        assert_eq!(publish(data, || false, &mut set), Err(WriteError::Unknown));
        assert_eq!(
            publish(data, || true, set),
            Err(WriteError::Partial(StandardFormat::Html))
        );
        assert_eq!(applied, [1, 2]);
    }
}
