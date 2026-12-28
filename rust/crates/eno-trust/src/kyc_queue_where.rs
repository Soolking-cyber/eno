//! `src/lib/kyc/queue-where.ts`; unit `area:admin-identity#1`, note `area-admin-identity-1.md`.

/// The identity checks that wait for a person, over `identity_verifications` without an alias: for the queue and for every count of it.
/// A case whose account was erased stays as proof, but nobody can decide it, so it does not wait.
pub const KYC_QUEUE_WHERE: &str = r#"status = 'pending' AND "profileId" IS NOT NULL"#;
