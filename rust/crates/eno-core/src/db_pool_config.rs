//! `src/lib/db-pool-config.ts`; unit `shared:lib#9`, note `shared-lib-9.md`.
//!
//! Nothing here on purpose: only `src/lib/db.ts` calls it, and `eno_db::DbConfig` does that work with limits of its own (decision 5). It
//! has fewer places than `ENO_DB_POOL_MAX` may name and refuses a pooled address, so neither has a counterpart.
