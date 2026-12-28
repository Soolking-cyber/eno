//! `src/lib/whatsapp-bridge.ts`; unit `shared:lib#67`, note `shared-lib-67.md`.
//!
//! Only the way back out. Turning WhatsApp messages into support threads (`deliverInboundWhatsApp`) belongs to the services edition,
//! which this deploy no longer serves.
#![warn(unused, clippy::all, clippy::todo)]

use eno_db::{Db, DbError};

/// The WhatsApp number (without `+`) that last wrote into this conversation. ⛔ `None` means that nobody opened that way, and then
/// nothing may be sent: a number in a profile is no consent.
pub async fn whatsapp_recipient_for(
    db: &Db,
    conversation_id: &str,
) -> Result<Option<String>, DbError> {
    sqlx::query_scalar(
        r#"SELECT "waId" FROM whatsapp_inbound WHERE "conversationId" = $1 ORDER BY "createdAt" DESC, wamid LIMIT 1"#,
    )
    .bind(conversation_id)
    .fetch_optional(db)
    .await
    .map_err(DbError::from)
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use eno_db::{DbConfig, RoleCheck};
    use serde::Deserialize;
    use sqlx::{Connection, PgConnection};

    use super::*;

    #[derive(Deserialize)]
    struct Recorded {
        rows: Vec<Row>,
        answers: Vec<(String, Option<String>)>,
    }

    #[derive(Deserialize)]
    struct Row {
        wamid: String,
        conversation: String,
        wa: String,
        at: String,
    }

    /// `ENO_LIB67_DB="$(fleetdb shared-lib-67)"`; the table is emptied.
    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn the_number_typescript_finds() {
        let url = std::env::var("ENO_LIB67_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
        let config = DbConfig::new(&url).unwrap().role_check(RoleCheck::Off);
        let db = Db::connect(&config).await.unwrap();
        let mut admin = PgConnection::connect(&url).await.unwrap();
        let recorded: Recorded = serde_json::from_str(include_str!(
            "../tests/fixtures/shared-lib-67-recipient.json"
        ))
        .unwrap();
        sqlx::query("TRUNCATE whatsapp_inbound")
            .execute(&mut admin)
            .await
            .unwrap();
        for row in &recorded.rows {
            sqlx::query(
                r#"INSERT INTO whatsapp_inbound (wamid, "profileId", "conversationId", "waId", "createdAt")
                   VALUES ($1, '00000000-0000-4000-8000-000000000001', $2, $3, $4::text::timestamp)"#,
            )
            .bind(&row.wamid)
            .bind(&row.conversation)
            .bind(&row.wa)
            .bind(&row.at)
            .execute(&mut admin)
            .await
            .unwrap();
        }
        assert_eq!(recorded.answers.len(), 6);
        for (conversation, number) in recorded.answers {
            let found = whatsapp_recipient_for(&db, &conversation).await.unwrap();
            assert_eq!(found, number, "{conversation}");
        }
    }
}
