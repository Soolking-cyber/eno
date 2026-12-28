//! `src/lib/listing-surfaces.ts`; unit `shared:lib#28`, note `shared-lib-28.md`.
#![warn(unused, clippy::all, clippy::todo)]

use std::time::Duration;

use eno_base::teachers_constants::TEACHERS_CATEGORY_SLUG;
use eno_bridge::{Pattern, Purge};

use crate::{cx::Cx, listing_index::reindex_listing};

/// More listings than this refresh every listing page with one entry.
pub const REVALIDATE_CAP: usize = 3000;
const ONE_REINDEX: Duration = Duration::from_secs(15);

/// After a write that shows or hides listings: their pages, the home page and the teachers' page if asked, and the search index. All of it
/// after the answer; what fails is in the log. `op` names the caller there.
pub fn refresh_listing_surfaces(
    ctx: &Cx,
    ids: Vec<String>,
    op: &'static str,
    home: bool,
    teachers: bool,
) {
    if ids.is_empty() {
        return;
    }
    let purge = pages(&ids, home, teachers);
    let cx = ctx.clone();
    ctx.db.spawn_tracked(op, ONE_REINDEX, async move {
        cx.bridge.refresh(&cx.db, purge).await;
    });
    // One after another, as long as that takes: each has its own time limits.
    let limit = ONE_REINDEX.saturating_mul(u32::try_from(ids.len()).unwrap_or(u32::MAX));
    let cx = ctx.clone();
    ctx.db.spawn_tracked(op, limit, async move {
        for id in &ids {
            reindex_listing(&cx, id).await;
        }
    });
}

fn pages(ids: &[String], home: bool, teachers: bool) -> Purge {
    let mut purge = Purge::default();
    if ids.len() > REVALIDATE_CAP {
        purge.pattern(Pattern::Listings);
    } else {
        ids.iter().for_each(|id| purge.listing(id));
    }
    if home {
        purge.path("/");
    }
    if teachers {
        purge.category(TEACHERS_CATEGORY_SLUG);
    }
    purge
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_pages_of_typescript() {
        let mut want = Purge::default();
        want.path("/listings/a");
        want.path("/listings/b");
        assert_eq!(pages(&["a".into(), "b".into()], false, false), want);
        want.path("/");
        want.path("/c/teachers");
        assert_eq!(pages(&["a".into(), "b".into()], true, true), want);

        let many = |n: usize| (0..n).map(|i| i.to_string()).collect::<Vec<_>>();
        let mut all = Purge::default();
        all.pattern(Pattern::Listings);
        assert_eq!(pages(&many(3001), false, false), all);
        assert_ne!(pages(&many(3000), false, false), all);
    }
}
