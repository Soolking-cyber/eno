//! `src/lib/kyc/notify-outcome.ts`; unit `area:admin-identity#1`, note `area-admin-identity-1.md`.
//!
//! Tells a seller what the reviewer decided: bell, push and email. Each of the three fails alone. ⛔ The push never carries the reviewer's
//! note: it passes through a push service and lands on a lock screen.

// Done: the skeleton's exceptions of the crate end here.
#![warn(unused, clippy::all, clippy::todo)]

use std::{future::Future, time::Duration};

use eno_base::edition::Edition;
use eno_core::cx::Cx;
use eno_db::{Db, DbError, DbTime, cuid};
use eno_send::emails_layout::EmailLang;
use eno_send::mail::{MailMessage, send_mail};
use js_compat::text::{utf16_len, utf16_truncate};
use tokio::time::timeout;
use uuid::Uuid;

use crate::emails_identity_verification::{
    IdentityEmail, IdentityOutcome, TeacherMarkLine, Tier, identity_rejection_sentence,
    render_identity_outcome_email, teacher_mark_sentence,
};
use crate::push::{PushDelivery, PushInput, PushText, send_push_to_profile};
use crate::teachers_identity_mark::{MarkInput, mark_state};
use crate::teachers_identity_mark_card::{MarkReason, MarkState};

/// Decisions 48 and 50. The push has a limit of its own, so that a hanging one does not cost the email.
const PUSH_LIMIT: Duration = Duration::from_secs(15);
const MAIL_LIMIT: Duration = Duration::from_secs(30);

/// ⛔ No `Debug`: the note is private.
#[derive(Clone)]
pub struct OutcomeDetail {
    pub reason: Option<String>,
    pub note: Option<String>,
    pub tier: Tier,
}

/// Never fails. The bell is written when this returns; push and email go on after the answer. Call it inside [`Db::run_to_end`], together
/// with the decision: a visitor who leaves would cut it short.
pub async fn notify_identity_outcome(
    ctx: &Cx,
    profile: Uuid,
    outcome: IdentityOutcome,
    d: OutcomeDetail,
) {
    let live = Live(ctx.clone());
    let app = ctx.config.get("NEXT_PUBLIC_APP_URL");
    if let Some(letters) = ring(&live, &ctx.db, app, profile, outcome, &d).await {
        let limit = PUSH_LIMIT + MAIL_LIMIT;
        ctx.db.spawn_tracked("identity outcome", limit, async move {
            deliver(&live, letters, PUSH_LIMIT).await;
        });
    }
}

/// What this file asks of others. The tests answer in their place.
trait Others {
    fn mark(
        &self,
        teacher: &MarkInput,
        now: DbTime,
    ) -> impl Future<Output = Result<MarkState, DbError>> + Send;
    /// A push that fails says nothing.
    fn push(&self, profile: Uuid, push: PushInput) -> impl Future<Output = ()> + Send;
    fn mail(&self, mail: &MailMessage) -> impl Future<Output = bool> + Send;
}

struct Live(Cx);

impl Others for Live {
    async fn mark(&self, teacher: &MarkInput, now: DbTime) -> Result<MarkState, DbError> {
        mark_state(&self.0.db, teacher, now).await
    }

    async fn push(&self, profile: Uuid, push: PushInput) {
        let _ = send_push_to_profile(&self.0, profile, push, &PushDelivery::default()).await;
    }

    async fn mail(&self, mail: &MailMessage) -> bool {
        send_mail(&self.0, mail).await
    }
}

/// What is left to send when the bell is written.
struct Letters {
    profile: Uuid,
    outcome: IdentityOutcome,
    push: PushInput,
    mail: Option<MailMessage>,
}

#[derive(sqlx::FromRow)]
struct Reader {
    email: Option<String>,
    locale: Option<String>,
    /// `None`: no teacher profile.
    full_name: Option<String>,
    mark_on: Option<bool>,
    mark_withdrawn_at: Option<DbTime>,
    /// Whether the public can see the teacher profile.
    live: bool,
}

async fn reader(db: &Db, profile: Uuid) -> Result<Option<Reader>, DbError> {
    let row = sqlx::query_as(
        r#"SELECT p.email, p.locale, t."fullName" AS full_name, t."identityMarkOn" AS mark_on,
                  t."identityMarkWithdrawnAt" AS mark_withdrawn_at,
                  (t.status = 'live' AND l.status = 'active' AND l.verified) IS TRUE AS live
           FROM "Profile" p
           LEFT JOIN "TeacherProfile" t ON t."profileId" = p.id
           LEFT JOIN "Listing" l ON l.id = t."listingId"
           WHERE p.id = $1"#,
    )
    .bind(profile)
    .fetch_optional(db)
    .await?;
    Ok(row)
}

/// Writes the bell and answers what is still to be sent. `None`: the first read failed, and nothing is said at all.
async fn ring(
    others: &impl Others,
    db: &Db,
    app: Option<&str>,
    profile: Uuid,
    outcome: IdentityOutcome,
    d: &OutcomeDetail,
) -> Option<Letters> {
    let reader = match reader(db, profile).await {
        Ok(reader) => reader,
        Err(error) => {
            tracing::error!(%error, "[identity] notify outcome");
            return None;
        }
    };
    let approved = outcome == IdentityOutcome::Approved;
    let locale = reader.as_ref().and_then(|r| r.locale.as_deref());
    let lang = match locale.filter(|l| !l.is_empty()) {
        Some(locale) if locale.starts_with("vi") => EmailLang::Vi,
        Some(_) => EmailLang::En,
        // Who holds a CCCD is Vietnamese.
        None if d.tier == Tier::A => EmailLang::Vi,
        None => EmailLang::En,
    };
    let line = match &reader {
        Some(reader) if approved => mark_line(others, profile, reader).await,
        _ => None,
    };
    let url = match line {
        Some(_) => "/teachers/edit?step=finish",
        None => "/dashboard/verification",
    };
    let say = |en: &'static str, vi: &'static str| match lang {
        EmailLang::En => en,
        EmailLang::Vi => vi,
    };
    let (title, bell, push) = if approved {
        let body = match line {
            Some(line) => teacher_mark_sentence(lang, line),
            None => say(
                "You will not be asked to do this again unless your document expires or is replaced.",
                "Bạn sẽ không phải làm lại bước này trừ khi giấy tờ hết hạn hoặc được thay mới.",
            ),
        };
        let title = say("Your identity is verified", "Danh tính đã được xác minh");
        (title, body.to_owned(), body)
    } else {
        let why = identity_rejection_sentence(lang, d.reason.as_deref(), d.note.as_deref());
        let bell = why.map_or_else(
            || {
                say(
                    "A reviewer could not accept your documents.",
                    "Nhân viên chưa thể chấp nhận giấy tờ của bạn.",
                )
                .to_owned()
            },
            |why| clip(&why, 140),
        );
        let title = say(
            "Identity verification not accepted",
            "Xác minh danh tính chưa được chấp nhận",
        );
        let push = say(
            "Open verification to see why.",
            "Mở phần xác minh để xem lý do.",
        );
        (title, bell, push)
    };

    if let Err(error) = write_bell(db, profile, title, &bell, url).await {
        tracing::error!(%error, "[identity] bell");
    }

    let site_name = Edition::Marketplace.site_name();
    let to = reader.and_then(|r| r.email).filter(|to| !to.is_empty());
    let mail = to.map(|to| {
        let ours = format!("https://{site_name}");
        let mail = render_identity_outcome_email(&IdentityEmail {
            outcome,
            reason: d.reason.as_deref(),
            note: d.note.as_deref(),
            tier: d.tier,
            lang,
            origin: app.unwrap_or(&ours),
            site_name,
            teacher: line,
        });
        MailMessage {
            to,
            subject: mail.subject,
            html: mail.html,
            text: Some(mail.text),
            ..MailMessage::default()
        }
    });
    Some(Letters {
        profile,
        outcome,
        push: PushInput {
            title: PushText::Plain(title.to_owned()),
            body: Some(PushText::Plain(push.to_owned())),
            url: Some(url.to_owned()),
            tag: Some(format!("identity-{profile}")),
            badge: None,
            silent: None,
            ring: None,
        },
        mail,
    })
}

/// ⛔ "Now shows" only on a profile that the public can see, and nothing at all when the mark could not be read.
async fn mark_line(
    others: &impl Others,
    profile: Uuid,
    reader: &Reader,
) -> Option<TeacherMarkLine> {
    let teacher = MarkInput {
        profile_id: profile,
        full_name: Some(reader.full_name.clone()?),
        identity_mark_on: reader.mark_on?,
        identity_mark_withdrawn_at: reader.mark_withdrawn_at,
    };
    let state = others.mark(&teacher, DbTime::now()).await.ok()?;
    teacher_mark_line(&state).filter(|line| *line != TeacherMarkLine::Now || reader.live)
}

/// From the reason that the teacher's own form shows. A reason that lies in the identity itself says nothing about the mark.
pub fn teacher_mark_line(s: &MarkState) -> Option<TeacherMarkLine> {
    if s.shown {
        return Some(TeacherMarkLine::Now);
    }
    match s.reason? {
        MarkReason::Hidden => Some(TeacherMarkLine::Can),
        MarkReason::NoName | MarkReason::NameMismatch => Some(TeacherMarkLine::NotYet),
        MarkReason::Unverified
        | MarkReason::Pending
        | MarkReason::Expired
        | MarkReason::Revoked
        | MarkReason::NoProfile => None,
    }
}

/// At most `max` UTF-16 units; a cut is shown, and made at a space if there is one in the second half.
fn clip(text: &str, max: usize) -> String {
    if utf16_len(text) <= max {
        return text.to_owned();
    }
    let head = utf16_truncate(text, max - 1);
    match head.rfind(' ') {
        Some(space) if utf16_len(&head[..space]) > max / 2 => format!("{}…", &head[..space]),
        _ => format!("{head}…"),
    }
}

/// `verification`: the bell shows a row of this type as it was written, without a machine translation.
async fn write_bell(
    db: &Db,
    profile: Uuid,
    title: &str,
    body: &str,
    url: &str,
) -> Result<(), DbError> {
    sqlx::query(
        r#"INSERT INTO "Notification" (id, "recipientId", type, title, body, "actorName", url, read, "createdAt")
           VALUES ($1, $2, 'verification', $3, $4, $5, $6, false, $7)"#,
    )
    .bind(cuid())
    .bind(profile)
    .bind(title)
    .bind(body)
    .bind(Edition::Marketplace.site_name())
    .bind(url)
    .bind(DbTime::now())
    .execute(db.one_write())
    .await?;
    Ok(())
}

async fn deliver(others: &impl Others, letters: Letters, push_limit: Duration) {
    let Letters {
        profile,
        outcome,
        push,
        mail,
    } = letters;
    let _ = timeout(push_limit, others.push(profile, push)).await;
    let Some(mail) = mail else { return };
    // ⛔ Neither the address nor the note.
    if !others.mail(&mail).await {
        tracing::error!(%profile, ?outcome, "[identity] outcome email not sent");
    }
}

#[cfg(test)]
#[path = "kyc_notify_outcome_tests.rs"]
mod tests;
