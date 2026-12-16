//! ICCCM incremental transfers: only a property deletion advances the
//! sender. The final deletion must produce one empty property, even for an
//! exact multiple of the maximum chunk length.

#[derive(Default)]
pub(super) struct Sender {
    offset: usize,
}

impl Sender {
    pub(super) fn deleted<'a>(&mut self, data: &'a [u8], max: usize) -> &'a [u8] {
        let start = self.offset;
        self.offset = start.saturating_add(max).min(data.len());
        &data[start..self.offset]
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_concurrent_properties_advance_independently_and_terminate_empty() {
        let mut first = Sender::default();
        let mut other = Sender::default();
        assert_eq!(first.deleted(b"abcd", 2), b"ab");
        assert_eq!(other.deleted(b"xyz", 2), b"xy");
        assert_eq!(first.deleted(b"abcd", 2), b"cd");
        assert_eq!(first.deleted(b"abcd", 2), b"");
        assert_eq!(other.deleted(b"xyz", 2), b"z");
        assert_eq!(other.deleted(b"xyz", 2), b"");
    }
}
