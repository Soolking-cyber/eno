use std::{
    sync::{
        LazyLock,
        atomic::{AtomicU32, Ordering},
    },
    time::{SystemTime, UNIX_EPOCH},
};

const BLOCK: u32 = 36 * 36 * 36 * 36;

static COUNTER: AtomicU32 = AtomicU32::new(0);
/// Prisma puts the process id and host name here. Containers often share both, so this process draws its own.
static PROCESS: LazyLock<u32> = LazyLock::new(random_block);

/// An id for the 72 columns that are `@default(cuid())` in Prisma, where the database has no default.
///
/// The shape is Prisma's: `c`, eight characters of time, then a counter, the process and eight random ones, 25 in
/// all. Code on both sides matches ids by that shape, and the time in front keeps new rows together in the index.
#[must_use]
pub fn cuid() -> String {
    let millis = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_millis());
    let count = COUNTER.fetch_add(1, Ordering::Relaxed) % BLOCK;
    let mut id = String::with_capacity(25);
    id.push('c');
    push_base36(&mut id, u64::try_from(millis).unwrap_or(0), 8);
    for block in [count, *PROCESS, random_block(), random_block()] {
        push_base36(&mut id, u64::from(block), 4);
    }
    id
}

fn push_base36(out: &mut String, value: u64, width: u32) {
    for place in (0..width).rev() {
        let digit = (value / 36_u64.pow(place)) % 36;
        out.push(char::from_digit(u32::try_from(digit).unwrap_or(0), 36).unwrap_or('0'));
    }
}

fn random_block() -> u32 {
    loop {
        // The system generator fails only before the machine has any entropy; an id must not be guessable then.
        if let Ok(value) = getrandom::u32() {
            // Drop the tail that would make low values likelier.
            if value < u32::MAX - u32::MAX % BLOCK {
                return value % BLOCK;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashSet;

    use super::*;

    #[test]
    fn has_the_shape_both_apps_match() {
        let id = cuid();
        assert_eq!(id.len(), 25);
        assert!(id.starts_with('c'));
        assert!(
            id.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit())
        );
    }

    #[test]
    fn carries_the_time_in_base_36() {
        let mut out = String::new();
        push_base36(&mut out, 1_766_620_800_000, 8);
        // JavaScript: (1766620800000).toString(36)
        assert_eq!(u64::from_str_radix(&out, 36), Ok(1_766_620_800_000));
    }

    #[test]
    fn never_repeats_across_threads() {
        let threads: Vec<_> = (0..8)
            .map(|_| std::thread::spawn(|| (0..20_000).map(|_| cuid()).collect::<Vec<_>>()))
            .collect();
        let mut seen = HashSet::new();
        for thread in threads {
            for id in thread.join().unwrap_or_default() {
                assert!(seen.insert(id));
            }
        }
        assert_eq!(seen.len(), 160_000);
    }
}
