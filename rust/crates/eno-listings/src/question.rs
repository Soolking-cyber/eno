//! What an answer is remembered by. The question itself, whose size the visitor chooses, is not kept.

use std::hash::{Hash, Hasher};

use sha2::{Digest, Sha256};

/// 32 bytes for a question of any size. Two questions never have the same in practice.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct Mark([u8; 32]);

struct Bytes(Sha256);

impl Hasher for Bytes {
    fn write(&mut self, bytes: &[u8]) {
        self.0.update(bytes);
    }

    /// Not asked for: the mark is the whole digest.
    fn finish(&self) -> u64 {
        0
    }
}

impl Mark {
    pub(crate) fn of(question: &impl Hash) -> Self {
        let mut bytes = Bytes(Sha256::new());
        question.hash(&mut bytes);
        Self(bytes.0.finalize().into())
    }
}

#[cfg(test)]
mod tests {
    use eno_base::listing_where::{Column, ListingWhere, Scalar, Test};

    use super::*;

    #[test]
    fn a_mark_tells_questions_apart_and_stays_small() {
        let is = |column, text: &str| {
            ListingWhere::Is(column, Test::Equals(Scalar::Text(text.to_owned())))
        };
        let long = "x".repeat(100_000);
        let questions = [
            is(Column::City, "ab"),
            is(Column::District, "ab"),
            is(Column::City, &long),
            ListingWhere::And(vec![is(Column::City, "a"), is(Column::City, "b")]),
            ListingWhere::Or(vec![is(Column::City, "a"), is(Column::City, "b")]),
            ListingWhere::And(vec![is(Column::City, "b"), is(Column::City, "a")]),
        ];
        for (n, one) in questions.iter().enumerate() {
            assert_eq!(Mark::of(one), Mark::of(&one.clone()));
            for other in questions.iter().skip(n + 1) {
                assert_ne!(Mark::of(one), Mark::of(other));
            }
        }
        assert_eq!(size_of::<Mark>(), 32);
    }
}
