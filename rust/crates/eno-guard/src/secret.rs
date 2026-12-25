use std::fmt;

use subtle::ConstantTimeEq;

/// A value that is compared in constant time and cannot be printed.
#[derive(Clone)]
pub struct Secret(Box<[u8]>);

impl Secret {
    /// None for an empty value: an unset secret must never match an empty header.
    #[must_use]
    pub fn new(value: &str) -> Option<Self> {
        (!value.is_empty()).then(|| Self(value.as_bytes().into()))
    }

    /// Only the length can show in the time this takes.
    #[must_use]
    pub fn is(&self, candidate: &[u8]) -> bool {
        self.0.ct_eq(candidate).into()
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret")
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    #[test]
    fn only_the_same_bytes_match_and_nothing_prints_them() {
        let secret = Secret::new("s3cret").unwrap();
        assert!(secret.is(b"s3cret"));
        for wrong in ["", "s3cre", "s3cret ", "S3cret", "s3creu"] {
            assert!(!secret.is(wrong.as_bytes()), "{wrong}");
        }
        assert_eq!(format!("{secret:?}"), "Secret");
        assert!(Secret::new("").is_none());
    }
}
