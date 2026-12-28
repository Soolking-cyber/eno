//! `src/lib/notification-scope.ts`; unit `shared:lib#34`, note `shared-lib-34.md`.
//!
//! Which `Notification` rows a bell lists and counts. A caller filters with `"recipientId" = $1 AND "type" <> ALL($2)`.
//! A delete does not use the scope: it excludes [`RECORD_ONLY_NOTIFICATION_TYPES`] alone.
#![warn(unused, clippy::all, clippy::todo)]

/// Types the marketplace bell must not show.
pub const SERVICES_ONLY_NOTIFICATION_TYPES: [&str; 2] =
    ["visa_result", "availability_request_forum"];

/// Types a services-edition bell must not show.
pub const MARKETPLACE_ONLY_NOTIFICATION_TYPES: [&str; 2] = ["teacher_jobs", "teacher_jobs_invite"];

/// Rows no bell shows or deletes: a record kept with the account.
pub const RECORD_ONLY_NOTIFICATION_TYPES: [&str; 2] =
    ["trustpilot_invited", "job_apply_by_noticed"];

/// The Prisma `where` of `notificationScope`, as the two values a query binds.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct NotificationScope<'a> {
    pub recipient_id: &'a str,
    /// `type.notIn`, in the order of TypeScript.
    pub hidden_types: [&'static str; 4],
}

#[must_use]
pub fn hidden_notification_types(is_marketplace: bool) -> [&'static str; 4] {
    let [a, b] = if is_marketplace {
        SERVICES_ONLY_NOTIFICATION_TYPES
    } else {
        MARKETPLACE_ONLY_NOTIFICATION_TYPES
    };
    let [c, d] = RECORD_ONLY_NOTIFICATION_TYPES;
    [a, b, c, d]
}

#[must_use]
pub fn notification_scope(user_id: &str, is_marketplace: bool) -> NotificationScope<'_> {
    NotificationScope {
        recipient_id: user_id,
        hidden_types: hidden_notification_types(is_marketplace),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{Value, json};

    const FIXTURE: &str = include_str!(concat!(
        env!("CARGO_MANIFEST_DIR"),
        "/tests/fixtures/notification_scope.jsonl"
    ));

    #[test]
    fn the_scope_of_typescript() {
        let mut n = 0;
        for line in FIXTURE.lines() {
            let case: Value = serde_json::from_str(line).unwrap_or(Value::Null);
            let user = case["user"].as_str().unwrap_or("?");
            let got = notification_scope(user, case["marketplace"] == true);
            let as_where =
                json!({"recipientId": got.recipient_id, "type": {"notIn": got.hidden_types}});
            assert_eq!(as_where, case["out"], "{line}");
            assert_eq!(json!(RECORD_ONLY_NOTIFICATION_TYPES), case["record"]);
            assert_eq!(json!(SERVICES_ONLY_NOTIFICATION_TYPES), case["services"]);
            assert_eq!(json!(MARKETPLACE_ONLY_NOTIFICATION_TYPES), case["market"]);
            n += 1;
        }
        assert_eq!(n, 10);
    }
}
