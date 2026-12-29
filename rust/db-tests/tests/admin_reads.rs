//! What the admin pages read, on real tables, with the service's own login and exactly the rights of `scripts/db-gate/grants.toml`, through the
//! whole server. Who is an admin is said by the auth server for every request, and again by the database for what it counts.

mod common;
mod signed_in;

use eno_db::{Db, DbConfig};
use signed_in::*;
use sqlx::{AssertSqlSafe, Executor};

const CHATS: &str = "/api/admin/partner-inbox";
const LEADS: &str = "/api/admin/partners";
const BRANDS: &str = "/api/admin/brands";
const WORDS: &str = "/api/admin/i18n-health";
const PATHS: [&str; 4] = [CHATS, LEADS, BRANDS, WORDS];

const REFUSED: &str = r#"{"error":"Forbidden"}"#;

async fn sql(statements: &[&str]) {
    run(statements.iter().map(|sql| (*sql).to_owned())).await;
}

/// One chat of three waits at eno's store: one is deleted there, one is with somebody its owner has blocked. Two leads of four are new.
async fn rows() {
    seed().await;
    let staff = email(STAFF);
    let list = format!("INSERT INTO public.admin_address VALUES ('{staff}')");
    // As the auth server keeps it, whatever its letters.
    let mail = format!(
        "UPDATE auth.users SET email = CASE id WHEN '{STAFF}' THEN upper('{staff}') ELSE 'x' || id END WHERE id IN ('{STAFF}', '{ALPHA}')"
    );
    let blocks = format!(
        r#"INSERT INTO "ForumUserBlock" ("blockerProfileId", "blockedProfileId") VALUES ('{BLOCKED}', '{DESK}')"#
    );
    let chats = format!(
        r#"INSERT INTO "Conversation" (id, "buyerProfileId", "sellerId", "sellerProfileId", "lastMessageText", "sellerUnread", "lastMessageAt", "sellerDeletedAt") VALUES
           ('own-waits', '{ALPHA}', 'own-eno', '{BLOCKED}', 'chat-never-shown', 3, now(), NULL),
           ('own-gone', '{BETA}', 'own-eno', '{BLOCKED}', 'x', 4, now() - interval '1 day', now()),
           ('own-blocked', '{DESK}', 'own-eno', '{BLOCKED}', 'x', 5, now(), NULL),
           ('own-read', '{STAFF}', 'own-eno', '{BLOCKED}', 'x', 0, now(), NULL)"#
    );
    sql(&[
        "DELETE FROM public.admin_address",
        r#"DELETE FROM "Feedback" WHERE id LIKE 'own-%'"#,
        r#"DELETE FROM "Brand" WHERE id LIKE 'own-%'"#,
        &list,
        &mail,
        &format!(
            r#"INSERT INTO "Seller" (id, name, "ownerId") VALUES ('own-eno', 'eno', '{BLOCKED}')"#
        ),
        r#"INSERT INTO "Handle" (handle, "sellerId") VALUES ('eno-trading', 'own-eno')"#,
        &blocks,
        &chats,
        r#"INSERT INTO "Feedback" (id, kind, message, status) VALUES ('own-1', 'business', 'lead-never-shown', 'open'), ('own-2', 'business', 'x', 'open'),
           ('own-3', 'business', 'x', 'contacted'), ('own-4', 'bug', 'x', 'open')"#,
        r#"INSERT INTO "Brand" (id, slug, name, normalized, aliases, "iconSlug", "logoPath", "listingCount", status, "curatedAt") VALUES
           ('own-b', 'own-b', 'Own', 'own', '["alias"]', 'apple', 'M0 0', 7, 'hidden', NULL)"#,
    ])
    .await;
}

async fn all(line: &mut Line, admin: &str) -> Vec<(u16, String)> {
    let mut all = Vec::new();
    for path in PATHS {
        let answer = line.get(path, By::Browser(admin)).await;
        all.push((answer.status, answer.body));
    }
    all
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn admins_read_their_pages_and_nobody_else_does() {
    let test = Test::new("SELECT ''").await;
    rows().await;
    let line = &mut test.line().await;
    let (admin, member) = (test.stand.sign_in(STAFF), test.stand.sign_in(ALPHA));

    for by in [By::Browser(&admin), By::Pieces(&admin)] {
        for path in PATHS {
            let answer = line.get(path, by).await;
            assert_eq!(answer.status, 200, "{path}: {}", answer.body);
            assert_eq!(answer.header("cache-control"), ["private, no-store"]);
            assert!(!answer.body.contains("never-shown"), "{path}");
        }
        assert_eq!(line.get(CHATS, by).await.body, r#"{"unreadChats":1}"#);
        assert_eq!(line.get(LEADS, by).await.body, r#"{"newLeads":2}"#);
    }
    let brands = line.get(BRANDS, By::Browser(&admin)).await.body;
    assert!(brands.contains(r#""id":"own-b","slug":"own-b","name":"Own","normalized":"own","aliases":"[\"alias\"]","iconSlug":"apple","logoPath":"M0 0","listingCount":7,"status":"hidden","curatedAt":null"#), "{brands}");
    let words = line.get(WORDS, By::Browser(&admin)).await.body;
    assert!(words.contains(r#""ru":{"have":0,"#), "{words}");

    // The app's token counts for the two numbers alone.
    for (path, status) in PATHS.into_iter().zip([200, 200, 403, 403]) {
        let answer = line.get(path, By::App(&admin)).await;
        assert_eq!(answer.status, status, "{path}");
    }
    for path in PATHS {
        for by in [
            By::Nobody,
            By::App(&member),
            By::Browser(&member),
            By::Browser("abc"),
        ] {
            let answer = line.get(path, by).await;
            assert_eq!(
                (answer.status, answer.body.as_str()),
                (403, REFUSED),
                "{path} {by:?}"
            );
            assert_eq!(answer.header("cache-control"), ["private, no-store"]);
        }
        // The changes at these addresses are Next's.
        for method in ["POST", "PATCH", "DELETE"] {
            let answer = test.ask(method, path, By::Browser(&admin), "", "{}").await;
            assert_eq!(answer.status, 405, "{method} {path}");
        }
    }

    // An end counts for the very next request: no yes from a moment ago stands for this one.
    for path in PATHS {
        let short = test.stand.sign_in(STAFF);
        assert_eq!(line.get(path, By::Browser(&short)).await.status, 200);
        test.stand.sign_out(&short);
        let answer = line.get(path, By::Browser(&short)).await;
        assert_eq!((answer.status, answer.body.as_str()), (403, REFUSED));
    }

    the_database_looks_itself(line, &admin).await;
    each_right_is_needed(line, &admin).await;
    what_the_login_itself_may_ask().await;

    sql(&[
        "DELETE FROM public.admin_address",
        r#"DELETE FROM "Feedback" WHERE id LIKE 'own-%'"#,
        r#"DELETE FROM "Brand" WHERE id LIKE 'own-%'"#,
        r#"DELETE FROM "Handle" WHERE "sellerId" = 'own-eno'"#,
    ])
    .await;
    run(CLEAR.map(str::to_owned)).await;
}

/// The auth server says yes and the setting names this admin; the database does not know them, or their session.
async fn the_database_looks_itself(line: &mut Line, admin: &str) {
    let staff = email(STAFF);
    let gone = format!("DELETE FROM public.admin_address WHERE address = '{staff}'");
    let back = format!("INSERT INTO public.admin_address VALUES ('{staff}')");
    let ended = format!(
        "CREATE TABLE public.gate_kept AS SELECT * FROM auth.sessions WHERE user_id = '{STAFF}'"
    );
    let end = format!("DELETE FROM auth.sessions WHERE user_id = '{STAFF}'");
    for (away, again) in [
        (vec![gone.as_str()], vec![back.as_str()]),
        (
            vec![ended.as_str(), end.as_str()],
            vec![
                "INSERT INTO auth.sessions SELECT * FROM public.gate_kept",
                "DROP TABLE public.gate_kept",
            ],
        ),
    ] {
        sql(&away).await;
        // The probe is refused before it is paid for.
        let probe = line
            .get(&format!("{WORDS}?probe=1"), By::Browser(admin))
            .await;
        assert_eq!((probe.status, probe.body.as_str()), (403, REFUSED));
        for path in [CHATS, LEADS] {
            for by in [By::Browser(admin), By::App(admin)] {
                let answer = line.get(path, by).await;
                assert_eq!(
                    (answer.status, answer.body.as_str()),
                    (403, REFUSED),
                    "{path}"
                );
            }
        }
        sql(&again).await;
        assert_eq!(line.get(LEADS, By::Browser(admin)).await.status, 200);
    }
}

/// Without any one right that only these reads need, an answer is another one: none was given for nothing.
async fn each_right_is_needed(line: &mut Line, admin: &str) {
    let mut owner = common::owner().await;
    let whole = all(line, admin).await;
    let mut rights = vec![
        "EXECUTE ON FUNCTION public.admin_new_leads(uuid, uuid)".to_owned(),
        "EXECUTE ON FUNCTION public.admin_waiting_chats(uuid, uuid, text[], text[], text[])"
            .to_owned(),
    ];
    for column in [
        "aliases",
        "iconSlug",
        "logoPath",
        "listingCount",
        "curatedAt",
    ] {
        rights.push(format!(r#"SELECT ("{column}") ON "Brand""#));
    }
    for right in rights {
        let taken = format!("REVOKE {right} FROM eno_rust");
        owner.execute(AssertSqlSafe(taken)).await.expect("revoke");
        let without = all(line, admin).await;
        let back = format!("GRANT {right} TO eno_rust");
        owner.execute(AssertSqlSafe(back)).await.expect("grant");
        assert_ne!(whole, without, "{right} is not needed");
    }
    assert_eq!(whole, all(line, admin).await);
}

/// The functions asked past the service, with its own login.
async fn what_the_login_itself_may_ask() {
    let db = Db::open(&DbConfig::new(&common::url("eno_rust")).expect("url")).expect("db");
    let code = async |sql: &str| {
        let done = sqlx::query(AssertSqlSafe(sql.to_owned()))
            .execute(db.one_write())
            .await;
        let code = done
            .err()
            .and_then(|e| e.as_database_error()?.code().map(|c| c.into_owned()));
        code.unwrap_or_default()
    };
    let quoted = |id: String| format!("'{id}'");
    let staffs = quoted(session_id(STAFF, 1));
    for (who, session, refused) in [
        (STAFF, staffs.clone(), ""),
        // A member's own session, a member with an admin's, an admin with a member's, one that is not there, none.
        (ALPHA, quoted(session_id(ALPHA, 1)), "EA403"),
        (ALPHA, staffs, "EA403"),
        (STAFF, quoted(session_id(ALPHA, 1)), "EA403"),
        (STAFF, quoted(session_id(STAFF, 999)), "EA403"),
        (STAFF, "NULL".to_owned(), "EA403"),
    ] {
        for call in [
            format!("SELECT public.admin_new_leads('{who}', {session})"),
            format!(
                "SELECT * FROM public.admin_waiting_chats('{who}', {session}, '{{}}', '{{}}', '{{}}')"
            ),
            format!("SELECT public.admin_forget_probe('{who}', {session}, 'x')"),
        ] {
            assert_eq!(code(&call).await, refused, "{call}");
        }
    }
    for closed in [
        "SELECT * FROM public.admin_address".to_owned(),
        "INSERT INTO public.admin_address VALUES ('x')".to_owned(),
        format!("SELECT public.want_admin('{STAFF}', NULL)"),
        r#"SELECT count(*) FROM "Feedback""#.to_owned(),
        r#"SELECT count("sellerUnread") FROM "Conversation""#.to_owned(),
        r#"DELETE FROM "Translation""#.to_owned(),
    ] {
        assert_eq!(code(&closed).await, "42501", "{closed}");
    }

    // Of the translations only the row of a probe goes: its language, a moment old.
    sql(&[
        r#"DELETE FROM "Translation" WHERE id LIKE 'own-%'"#,
        r#"INSERT INTO "Translation" (id, hash, target, value, "createdAt") VALUES ('own-1', 'own-h', 'ru', 'x', now()), ('own-2', 'own-h', 'de', 'x', now()),
           ('own-3', 'own-old', 'ru', 'x', now() - interval '1 hour')"#,
    ])
    .await;
    for hash in ["own-h", "own-old"] {
        let call = format!(
            "SELECT public.admin_forget_probe('{STAFF}', '{}', '{hash}')",
            session_id(STAFF, 1)
        );
        assert_eq!(code(&call).await, "");
    }
    let left: Vec<String> =
        sqlx::query_scalar(r#"SELECT id FROM "Translation" WHERE id LIKE 'own-%' ORDER BY id"#)
            .fetch_all(&mut common::owner().await)
            .await
            .expect("rows");
    assert_eq!(left, ["own-2", "own-3"]);
    sql(&[r#"DELETE FROM "Translation" WHERE id LIKE 'own-%'"#]).await;
}
