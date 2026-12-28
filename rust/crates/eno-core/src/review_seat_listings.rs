//! `src/lib/review-seat-listings.ts`; unit `shared:lib#47`, note `shared-lib-47.md`.
//!
//! The database half of the rules for review seats (`eno_base::review_seat_accounts`). Every read that fails is an error, never "no seat":
//! the caller refuses then.
#![warn(unused, clippy::all, clippy::todo)]

use eno_base::review_seat_accounts::is_review_seat_email;
use eno_db::{Db, DbError};
use uuid::Uuid;

#[derive(Clone, Copy, Debug, Default)]
pub struct SeatOpts<'a> {
    /// The actor's address if the caller has read the profile, `Some(None)` when it has none. `None`: read it here.
    pub actor_email: Option<Option<&'a str>>,
    /// The seller of the thread's teacher listing: a teacher, with no read.
    pub teacher_seller: Option<Uuid>,
    /// Also when the teacher acts toward the seat, as in a call.
    pub either_way: bool,
}

/// Whether this act would put a review seat in front of a teacher. Every act of a seat in a thread asks this before it writes, rings or
/// notifies anything.
pub async fn review_seat_meets_teacher(
    db: &Db,
    actor: Uuid,
    other: Option<Uuid>,
    o: SeatOpts<'_>,
) -> Result<bool, DbError> {
    let Some(other) = other.filter(|&other| other != actor) else {
        return Ok(false);
    };
    let actor_seat = async {
        match o.actor_email {
            Some(email) => Ok(is_review_seat_email(email)),
            None => is_seat(db, actor).await,
        }
    };
    let other_seat = async { Ok(o.either_way && is_seat(db, other).await?) };
    let (actor_seat, other_seat) = tokio::try_join!(actor_seat, other_seat)?;
    if actor_seat && is_teacher(db, other, o.teacher_seller).await? {
        return Ok(true);
    }
    Ok(other_seat && is_teacher(db, actor, o.teacher_seller).await?)
}

/// Whether a review seat owns this shop, by the address on its profile, which a seat cannot change. A shop without an owner is no seat's.
pub async fn owner_is_review_seat(db: &Db, owner: Option<Uuid>) -> Result<bool, DbError> {
    match owner {
        Some(owner) => is_seat(db, owner).await,
        None => Ok(false),
    }
}

async fn is_seat(db: &Db, profile: Uuid) -> Result<bool, DbError> {
    let email =
        sqlx::query_scalar::<_, Option<String>>(r#"SELECT email FROM "Profile" WHERE id = $1"#)
            .bind(profile)
            .fetch_optional(db)
            .await?;
    Ok(is_review_seat_email(email.flatten().as_deref()))
}

/// With a teacher profile in any state.
async fn is_teacher(db: &Db, profile: Uuid, known: Option<Uuid>) -> Result<bool, DbError> {
    if known == Some(profile) {
        return Ok(true);
    }
    let teacher = sqlx::query_scalar::<_, String>(
        r#"SELECT id FROM "TeacherProfile" WHERE "profileId" = $1"#,
    )
    .bind(profile)
    .fetch_optional(db)
    .await?;
    Ok(teacher.is_some())
}

/// Which of these listings a review seat owns, in any state: what an admin publish refuses by name. The addresses are judged here and not
/// in SQL, so that this names every row [`owner_is_review_seat`] would hold.
// No edition scope: an admin's own request named the ids, and the answer never reaches a public page.
pub async fn review_seat_listing_ids(db: &Db, ids: &[String]) -> Result<Vec<String>, DbError> {
    if ids.is_empty() {
        return Ok(Vec::new());
    }
    let rows = sqlx::query_as::<_, (String, Option<String>)>(
        r#"SELECT l.id, p.email
             FROM "Listing" l
             LEFT JOIN "Seller" s ON s.id = l."sellerId"
             LEFT JOIN "Profile" p ON p.id = s."ownerId"
            WHERE l.id = ANY($1)
            ORDER BY l.id"#,
    )
    .bind(ids)
    .fetch_all(db)
    .await?;
    let seats = rows
        .into_iter()
        .filter(|(_, email)| is_review_seat_email(email.as_deref()));
    Ok(seats.map(|(id, _)| id).collect())
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;
    use eno_base::review_seat_accounts::{
        not_a_review_seats_listing_filter, not_a_review_seats_listing_sql,
    };
    use eno_db::{DbConfig, RoleCheck};
    use serde::Deserialize;
    use sqlx::{AssertSqlSafe, Connection, PgConnection};

    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase", deny_unknown_fields)]
    struct Recorded {
        setup: Vec<String>,
        meets: Vec<Meets>,
        owners: Vec<(Option<u32>, bool)>,
        /// Asked ids, and those a seat owns.
        listings: Vec<(Vec<String>, Vec<String>)>,
        /// The listings `NOT_A_REVIEW_SEATS_LISTING` keeps, and those the SQL form keeps.
        kept_by_filter: Vec<String>,
        kept_by_sql: Vec<String>,
    }

    /// Actor, other, whether the caller hands the address over, that address, the teacher seller, either way, and the answer. A person is
    /// the number in the id.
    type Meets = (
        u32,
        Option<u32>,
        bool,
        Option<String>,
        Option<u32>,
        bool,
        bool,
    );

    fn person(number: u32) -> Uuid {
        format!("00000000-0000-4000-8000-{number:012}")
            .parse()
            .unwrap()
    }

    fn db(url: &str) -> Db {
        Db::open(&DbConfig::new(url).unwrap().role_check(RoleCheck::Off)).unwrap()
    }

    /// Nobody listens there: what needs no read answers, everything else is an error.
    #[tokio::test]
    async fn without_a_database() {
        let db = db("postgresql://nobody@127.0.0.1:9/none");
        let [a, b] = [1, 2].map(Uuid::from_u128);
        let ask = |other, o| review_seat_meets_teacher(&db, a, other, o);
        let none = SeatOpts::default();
        assert!(!ask(None, none).await.unwrap());
        assert!(!ask(Some(a), none).await.unwrap());
        assert!(ask(Some(b), none).await.is_err());
        let given = |email| SeatOpts {
            actor_email: Some(email),
            ..none
        };
        assert!(!ask(Some(b), given(None)).await.unwrap());
        assert!(!ask(Some(b), given(Some("a@b.example"))).await.unwrap());
        let seat = given(Some(" AI-Review@eno.vn\n"));
        assert!(ask(Some(b), seat).await.is_err());
        let teacher = SeatOpts {
            teacher_seller: Some(b),
            ..seat
        };
        assert!(ask(Some(b), teacher).await.unwrap());
        let both = SeatOpts {
            either_way: true,
            ..teacher
        };
        assert!(ask(Some(b), both).await.is_err());
        assert!(!owner_is_review_seat(&db, None).await.unwrap());
        assert!(owner_is_review_seat(&db, Some(a)).await.is_err());
        assert!(review_seat_listing_ids(&db, &[]).await.unwrap().is_empty());
        assert!(
            review_seat_listing_ids(&db, &["x".to_owned()])
                .await
                .is_err()
        );
    }

    /// `SHARED_LIB_47_DB="$(fleetdb shared-lib-47)"`: a throwaway database with the site's tables, which are emptied.
    #[tokio::test]
    #[ignore = "needs a throwaway database"]
    async fn the_same_answers_as_typescript() {
        let url = std::env::var("SHARED_LIB_47_DB").unwrap();
        assert!(
            url.contains("@127.0.0.1:5571/eno_gate_u_"),
            "not a throwaway database"
        );
        let recorded = include_str!("../tests/fixtures/shared-lib-47-seat-rows.json");
        let recorded: Recorded = serde_json::from_str(recorded).unwrap();
        let mut admin = PgConnection::connect(&url).await.unwrap();
        for sql in recorded.setup {
            sqlx::query(AssertSqlSafe(sql))
                .execute(&mut admin)
                .await
                .unwrap();
        }
        let db = db(&url);
        assert!(recorded.meets.len() > 200);
        for case in recorded.meets {
            let (actor, other, given, ref email, teacher, either_way, out) = case;
            let o = SeatOpts {
                actor_email: given.then_some(email.as_deref()),
                teacher_seller: teacher.map(person),
                either_way,
            };
            let got = review_seat_meets_teacher(&db, person(actor), other.map(person), o).await;
            assert_eq!(got.unwrap(), out, "{case:?}");
        }
        for (owner, seat) in recorded.owners {
            let got = owner_is_review_seat(&db, owner.map(person)).await.unwrap();
            assert_eq!(got, seat, "{owner:?}");
        }
        for (ids, seats) in recorded.listings {
            let got = review_seat_listing_ids(&db, &ids).await.unwrap();
            assert_eq!(got, seats, "{ids:?}");
        }
        for (condition, kept) in [
            (
                not_a_review_seats_listing_filter(""),
                &recorded.kept_by_filter,
            ),
            (
                not_a_review_seats_listing_filter("l."),
                &recorded.kept_by_filter,
            ),
            (not_a_review_seats_listing_sql(""), &recorded.kept_by_sql),
            (not_a_review_seats_listing_sql("l."), &recorded.kept_by_sql),
        ] {
            let condition = condition.unwrap();
            let from = if condition.contains("l.\"sellerId\"") {
                r#""Listing" l"#
            } else {
                r#""Listing""#
            };
            let sql = format!("SELECT id FROM {from} WHERE {condition} ORDER BY id");
            let got: Vec<String> = sqlx::query_scalar(AssertSqlSafe(sql))
                .fetch_all(&mut admin)
                .await
                .unwrap();
            assert_eq!(&got, kept, "{condition}");
        }
    }
}
