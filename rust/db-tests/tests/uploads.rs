//! Uploads through the whole server, with the service's own login and exactly the rights of `scripts/db-gate/grants.toml`. The auth server,
//! Next and the storage are one stand-in, and the photo process and ffmpeg are scripts.
//!
//! Each right the uploads brought or lean on is taken away once, to see that something fails without it.

mod common;

use std::{
    os::unix::fs::PermissionsExt,
    sync::{Arc, Mutex},
    time::Duration,
};

use aws_lc_rs::digest::{SHA256, digest};
use axum::{
    Router,
    body::{Body, Bytes, to_bytes},
    extract::State,
    http::{HeaderMap, Method, Request, StatusCode, Uri},
    response::{IntoResponse, Response},
};
use eno_db::{Db, DbConfig};
use js_compat::base64::encode_url;
use serde_json::{Value, json};
use sqlx::{AssertSqlSafe, Connection, Executor};
use tower::ServiceExt;

/// A seller, a partner, an account the app stores test with (a partner too), a desk of eno, and somebody who may not post.
const PEOPLE: [(&str, &str, bool, &str); 5] = [
    ("c1", "c1@up.example.test", false, "good_standing"),
    ("c2", "c2@up.example.test", true, "good_standing"),
    ("c3", "play-review@eno.forum", true, "good_standing"),
    ("c4", "desk@up.example.test", false, "good_standing"),
    ("c5", "c5@up.example.test", false, "suspended"),
];
/// What the script makes of every photo: the head of a WebP of 100 by 50 pixels.
const MADE: &[u8] = b"RIFF\x16\0\0\0WEBPVP8L\x0a\0\0\0/c@\x0c\0\0\0\0\0\0";
/// Draws 100 by 50 black pixels, is slow when told, and fails when told.
const PROGRAM: &str = r#"#!/bin/sh
asked=$(tr -d '\000' | tr -c '[:print:]' ' ')
say() { printf "\\$(printf %03o ${#1})\\000\\000\\000%s" "$1"; }
case "$asked" in *GONE*) exit 3;; *SLOW*) sleep 2;; *LONG*) exec sleep 20;; esac
case "$asked" in
  *'"Raw"'*) say '{"Refused":"no"}'; exit;;
  *'"Listing"'*) say '{"Listed":{"width":100,"height":50,"channels":3}}'; head -c 5072 /dev/zero;;
  *) say '{"Drawn":{"width":100,"height":50,"channels":3}}';;
esac
printf 'RIFF\026\000\000\000WEBPVP8L\012\000\000\000/c@\014\000\000\000\000\000\000'
"#;

/// Makes what the clip says: an MP4 of a second, or nothing. Asked for the length of one, it tells it.
const ENCODER: &str = r#"#!/bin/sh
in=; prev=
for last; do [ "$prev" = -i ] && in=$last; prev=$last; done
case " $* " in *" -c:v "*) ;; *) echo '  Duration: 00:00:01.00, start' >&2; exit 1;; esac
grep -q BROKEN "$in" && exit 1
{ printf '\000\000\000\030ftypisom'; head -c 2000 /dev/zero; } >"$last"
"#;

/// A program in the folder for temporary files.
fn script(name: &str, text: &str) -> String {
    let program = std::env::temp_dir().join(format!("eno-{name}-{}", std::process::id()));
    std::fs::write(&program, text).expect("write");
    std::fs::set_permissions(&program, std::fs::Permissions::from_mode(0o700)).expect("mode");
    program.display().to_string()
}

fn id(person: &str) -> String {
    format!("00000000-0000-4000-8000-0000000000{person}")
}

fn token(person: &str) -> String {
    let part = |value: Value| encode_url(value.to_string().as_bytes());
    let claims = json!({ "exp": 4_102_444_800_u64, "sub": id(person) });
    let head = part(json!({ "alg": "HS256" }));
    format!("{head}.{}.{}", part(claims), part(json!("s")))
}

type Asked = Arc<Mutex<Vec<String>>>;

async fn stand_in(
    State(asked): State<Asked>,
    method: Method,
    uri: Uri,
    head: HeaderMap,
    body: Bytes,
) -> Response {
    let path = uri.path();
    let whole = format!("{head:?} {}", String::from_utf8_lossy(&body));
    let who = PEOPLE
        .iter()
        .find(|(name, ..)| whole.contains(&token(name)));
    let who = who.map(|(name, mail, ..)| (id(name), *mail));
    if path.ends_with("/user") {
        return match who {
            Some((id, mail)) => axum::Json(json!({ "id": id, "email": mail, "phone": "", "app_metadata": {}, "user_metadata": {},
                "aud": "authenticated", "created_at": "2026-01-01T00:00:00Z" }))
            .into_response(),
            None => StatusCode::FORBIDDEN.into_response(),
        };
    }
    let Some(path) = path.strip_prefix("/storage/v1/object/") else {
        return axum::Json(json!({ "userId": who.map(|(id, _)| id) })).into_response();
    };
    asked.lock().expect("lock").push(format!("{method} {path}"));
    if let Some(path) = path.strip_prefix("public/") {
        let bytes: &[u8] = match path {
            path if path.contains("1792300000001") => b"\0\0\0\x18ftypmp42\0\0\0\0",
            path if path.contains("1792300000004") => b"BROKEN",
            path if path.contains("1792300000005") => {
                let clip = std::env::var("ENO_TEST_CLIP").expect("ENO_TEST_CLIP");
                return std::fs::read(clip).expect("the clip").into_response();
            }
            _ => b"no video at all!",
        };
        return bytes.to_vec().into_response();
    }
    assert_eq!(head["apikey"], "files");
    if method == Method::POST && path.starts_with("listing-videos/") {
        assert_eq!(&body[4..8], b"ftyp");
        assert_eq!(head["content-type"], "video/mp4");
        if let Ok(keep) = std::env::var("ENO_TEST_MADE") {
            std::fs::write(keep, &body).expect("keep");
        }
    }
    if let Some(path) = path.strip_prefix("upload/sign/") {
        return axum::Json(json!({ "url": format!("/object/upload/sign/{path}?token=T.T.T") }))
            .into_response();
    }
    axum::Json(json!({ "Key": "x", "Id": "y" })).into_response()
}

struct Site {
    app: Router,
    asked: Asked,
}

impl Site {
    async fn start() -> Self {
        let asked = Asked::default();
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0")
            .await
            .expect("bind");
        let base = format!("http://{}", listener.local_addr().expect("address"));
        let stand = Router::new().fallback(stand_in).with_state(asked.clone());
        tokio::spawn(async move { axum::serve(listener, stand).await });
        let program = script("photos", PROGRAM);
        let encoder = std::env::var("ENO_TEST_FFMPEG").unwrap_or_else(|_| script("clips", ENCODER));
        let env = move |name: &str| {
            let value = match name {
                "EDGE_SECRET" => "edge",
                "NEXT_PUBLIC_APP_REVIEW_GATES" => "",
                "NEXT_PUBLIC_APP_URL" => "https://eno.vn",
                "NEXT_PUBLIC_ENO_EDITION" => "marketplace",
                "NEXT_PUBLIC_SUPABASE_URL" | "ENO_NEXT_URL" => &base,
                "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY" => "key",
                "ENO_INTERNAL_SECRET" => return Some("i".repeat(64)),
                "ENO_RS_FILES_KEY" => "files",
                // Set, or no photo is taken; what it would read is known here already.
                "ANTHROPIC_API_KEY" => "nobody asks",
                "ENO_RS_FAKE_SERVICES" | "ANTHROPIC_BASE_URL" => "http://127.0.0.1:1",
                "ENO_PHOTO_HELPER" => &program,
                "FFMPEG_BIN" => &encoder,
                "PATH" => return std::env::var("PATH").ok(),
                "ADMIN_EMAILS" => "staff@up.example.test",
                "HIDDEN_DESK_OWNER_EMAILS" => "desk@up.example.test",
                _ => return None,
            };
            Some(value.to_owned())
        };
        let guard = eno_guard::Guard::new(eno_server::settings(&env).expect("settings"));
        let db = Db::open(&DbConfig::new(&common::url("eno_rust")).expect("url")).expect("db");
        let pilot = eno_server::pilot(&env).expect("pilot");
        let app = eno_server::app(guard.expect("guard"), pilot, Some(db)).expect("app");
        Self { app, asked }
    }

    async fn post(
        &self,
        path: &str,
        person: &str,
        kind: &str,
        body: impl Into<Body>,
    ) -> (u16, Value) {
        let request = Request::post(path)
            .header("host", "eno.vn")
            .header("x-eno-edge", "edge")
            .header("cf-connecting-ip", "203.0.113.9")
            .header("authorization", format!("Bearer {}", token(person)))
            .header("content-type", kind);
        let answer = self
            .app
            .clone()
            .oneshot(request.body(body.into()).expect("request"))
            .await;
        let answer = answer.expect("answer");
        let status = answer.status().as_u16();
        let body = to_bytes(answer.into_body(), 99_999).await.expect("body");
        (status, serde_json::from_slice(&body).unwrap_or_default())
    }

    /// Photos of somebody who is not signed in.
    async fn guest(&self, ip: &str, photos: &[&str]) -> u16 {
        let request = Request::post("/api/upload")
            .header("host", "eno.vn")
            .header("x-eno-edge", "edge")
            .header("cf-connecting-ip", ip)
            .header("content-type", "multipart/form-data; boundary=b");
        let request = request.body(Body::from(form("", false, photos)));
        let answer = self.app.clone().oneshot(request.expect("request")).await;
        answer.expect("answer").status().as_u16()
    }

    /// Photos for the shop of this person, or for no listing.
    async fn photos(&self, person: &str, checked: bool, photos: &[&str]) -> (u16, Value) {
        self.post(
            "/api/upload",
            person,
            "multipart/form-data; boundary=b",
            form(person, checked, photos),
        )
        .await
    }

    /// The first word of the answer for one photo of the own shop, which two models took for a flyer.
    async fn flyer(&self, person: &str) -> String {
        let (status, said) = self.photos(person, true, &["one"]).await;
        assert_eq!(status, 200, "{said}");
        let refused = said["reasons"][0].as_str().unwrap_or("stored");
        refused.to_owned()
    }

    /// What the browser asks after it has sent a clip off, until there is an answer.
    async fn encoded(&self, person: &str, clip: &str) -> (u16, Value) {
        for _ in 0..600 {
            let request = Request::get(format!("{CLIPS}?path={clip}"))
                .header("host", "eno.vn")
                .header("x-eno-edge", "edge")
                .header("cf-connecting-ip", "203.0.113.9")
                .header("authorization", format!("Bearer {}", token(person)));
            let answer = self
                .app
                .clone()
                .oneshot(request.body(Body::empty()).expect("request"))
                .await
                .expect("answer");
            let status = answer.status().as_u16();
            let said = to_bytes(answer.into_body(), 9999).await.expect("body");
            let said: Value = serde_json::from_slice(&said).unwrap_or_default();
            if said["status"] != "running" {
                return (status, said);
            }
            tokio::time::sleep(Duration::from_millis(200)).await;
        }
        panic!("{clip} runs on");
    }

    async fn json(&self, path: &str, person: &str, body: Value) -> (u16, Value) {
        self.post(path, person, "application/json", body.to_string())
            .await
    }

    fn asked(&self) -> Vec<String> {
        std::mem::take(&mut *self.asked.lock().expect("lock"))
    }
}

fn form(person: &str, checked: bool, photos: &[&str]) -> Vec<u8> {
    let part = |name: &str, text: &str| {
        format!("--b\r\ncontent-disposition: form-data; name=\"{name}\"\r\n\r\n{text}\r\n")
    };
    let mut body = Vec::new();
    if checked {
        let fields = [
            ("check", "listing"),
            ("category", "electronics"),
            ("seller", &format!("up-{person}")),
        ];
        body.extend(
            fields
                .map(|(name, text)| part(name, text))
                .concat()
                .into_bytes(),
        );
    }
    for photo in photos {
        body.extend(b"--b\r\ncontent-disposition: form-data; name=\"files\"; filename=\"1.jpg\"\r\ncontent-type: image/jpeg\r\n\r\n");
        body.extend(b"\xff\xd8\xff\xe0");
        body.extend(photo.as_bytes());
        body.extend(b"\r\n");
    }
    body.extend(b"--b--\r\n");
    body
}

async fn run(statements: impl IntoIterator<Item = String>) {
    let mut db = common::owner().await;
    for sql in statements {
        let done = db.execute(AssertSqlSafe(sql.clone())).await;
        done.unwrap_or_else(|error| panic!("{error}: {sql}"));
    }
}

/// The files noted for deletion, and the list is empty again.
async fn noted() -> Vec<(String, String)> {
    let mut db = common::owner().await;
    let gone = r#"DELETE FROM "StorageTombstone" RETURNING bucket, reason"#;
    sqlx::query_as(gone)
        .fetch_all(&mut db)
        .await
        .expect("notes")
}

/// `work` without this right, which comes back afterwards.
async fn without<T>(right: &str, work: impl Future<Output = T>) -> T {
    run([format!("REVOKE {right} FROM eno_rust")]).await;
    let done = work.await;
    run([format!("GRANT {} TO eno_rust", right)]).await;
    done
}

async fn seed() {
    let mut rows = vec![
        r#"DELETE FROM "StorageTombstone""#.to_owned(),
        "DELETE FROM rl_window WHERE name = 'upload-ip'".to_owned(),
        r#"DELETE FROM "Handle" WHERE "sellerId" LIKE 'up-%'"#.to_owned(),
        r#"DELETE FROM "Seller" WHERE id LIKE 'up-%'"#.to_owned(),
    ];
    for (name, mail, partner, standing) in PEOPLE {
        let id = id(name);
        rows.push(format!(r#"DELETE FROM "Profile" WHERE id = '{id}'"#));
        rows.push(format!(
            r#"INSERT INTO "Profile" (id, email, "enforcementState", "updatedAt") VALUES ('{id}', '{mail}', '{standing}', now())"#
        ));
        rows.push(format!(
            r#"INSERT INTO "Seller" (id, name, "ownerId", "officialPartner") VALUES ('up-{name}', '{name}', '{id}', {partner})"#
        ));
    }
    let sha = digest(&SHA256, MADE);
    let sha: String = sha
        .as_ref()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect();
    let read = |model: &str| {
        json!({ "facts": { "kind": "designed_graphic", "advertises": true, "promotes": "seller", "overlayText": "large", "contact": [],
            "websites": [] }, "model": model, "at": "2026-01-01T00:00:00.000Z" })
    };
    let reads = json!({ "reads": [read("gemini-3.5-flash-lite"), read("gemini-4-hydrogen")] });
    rows.push(format!(
        "SELECT kv_set('listing-photo:v2:sha:{sha}', '{reads}'::jsonb, 3600, false)"
    ));
    run(rows).await;
}

#[tokio::test]
async fn uploads_need_exactly_their_rights() {
    seed().await;
    let site = Site::start().await;

    // The desks are kept for ten minutes once they are known, so this comes first.
    let desks = "EXECUTE ON FUNCTION public.desk_seller_ids(text[])";
    assert_eq!(without(desks, site.flyer("c4")).await, "photo_flyer");
    // A photo two models refuse is stored for a partner and a desk alone, and not for the account the app stores test with.
    for (person, said) in [
        ("c1", "photo_flyer"),
        ("c2", "stored"),
        ("c3", "photo_flyer"),
        ("c4", "stored"),
    ] {
        assert_eq!(site.flyer(person).await, said, "{person}");
        assert_eq!(
            site.asked().len(),
            usize::from(said == "stored"),
            "{person}"
        );
    }
    assert!(noted().await.is_empty());
    // Without the question whose shop it is, a partner is checked like everybody.
    let people = "EXECUTE ON FUNCTION public.people_with_address(uuid[], text[])";
    assert_eq!(without(people, site.flyer("c2")).await, "photo_flyer");
    for right in [
        r#"SELECT ("ownerId") ON "Seller""#,
        r#"SELECT ("handle") ON "Handle""#,
    ] {
        assert_eq!(
            without(right, site.flyer("c2")).await,
            "photo_flyer",
            "{right}"
        );
    }
    site.asked();

    // The second photo breaks its process: it is left out, and the others are stored. When none could be made the fault is ours.
    let half = ["one", "GONE", "three"];
    for (checked, stored) in [(false, 2), (true, 0)] {
        let (status, said) = site.photos("c1", checked, &half).await;
        assert_eq!(status, 200, "{said}");
        let reasons = said["reasons"].as_array().expect("reasons");
        assert!(reasons.contains(&json!("unavailable")), "{said}");
        assert_eq!(said["urls"].as_array().map(Vec::len), Some(stored));
        assert_eq!(site.asked().len(), stored);
        assert_eq!(site.photos("c1", checked, &["GONE"]).await.0, 500);
    }
    assert!(noted().await.is_empty() && site.asked().is_empty());
    // One takes longer than a guest may: the same.
    let began = std::time::Instant::now();
    assert_eq!(
        site.guest("198.51.100.9", &["one", "LONG", "three"]).await,
        200
    );
    assert!(began.elapsed() < Duration::from_secs(19));
    assert_eq!(site.asked().len(), 2);
    let one = [(
        "listings".to_owned(),
        "listing_image_rehost_pending".to_owned(),
    )];
    let note = "EXECUTE ON FUNCTION public.note_untold_photos(text[])";
    // No file without a note: nothing is sent to the storage when the note cannot be written.
    site.asked();
    assert_eq!(
        without(note, site.photos("c1", false, &["one"])).await.0,
        500
    );
    assert!(noted().await.is_empty() && site.asked().is_empty());
    // Two stored side by side: the note of the first fails, that of the second is written after it. The visitor is told of neither.
    run([
        "SELECT kv_del(key) FROM kv_store WHERE key LIKE 'listing-photo:v2:sha:%'",
        "ALTER FUNCTION note_untold_photos(text[]) RENAME TO note_as_ever",
        "CREATE SEQUENCE notes_asked",
        "CREATE FUNCTION note_untold_photos(names text[]) RETURNS bigint LANGUAGE plpgsql SECURITY DEFINER SET search_path = public AS $$
         BEGIN IF nextval('notes_asked') = 1 THEN RAISE 'no'; END IF; PERFORM pg_sleep(0.5); RETURN note_as_ever(names); END $$",
        "GRANT EXECUTE ON FUNCTION note_untold_photos(text[]) TO eno_rust",
    ]
    .map(str::to_owned))
    .await;
    let (status, said) = site.photos("c1", true, &["one", "two"]).await;
    run([
        "DROP FUNCTION note_untold_photos(text[])",
        "DROP SEQUENCE notes_asked",
        "ALTER FUNCTION note_as_ever(text[]) RENAME TO note_untold_photos",
    ]
    .map(str::to_owned))
    .await;
    assert_eq!((status, said), (500, json!({ "error": "Upload failed" })));
    assert_eq!((noted().await, site.asked().len()), (one.to_vec(), 1));
    // And no address is told while its note stands.
    let keep = "EXECUTE ON FUNCTION public.keep_told_photos(text[])";
    assert_eq!(
        without(keep, site.photos("c1", false, &["one"])).await.0,
        500
    );
    assert_eq!(noted().await, one);
    let (status, said) = site.photos("c1", false, &["one", "two"]).await;
    assert_eq!((status, said["failed"].as_u64()), (200, Some(0)), "{said}");
    assert!(noted().await.is_empty());
    let mut db = common::owner().await;
    let fresh = "1792300000000-abc123-ill-100x50.webp";
    let names = "SELECT note_untold_photos(ARRAY['../x', 'disputes/a/1792300000000-abc123.webp', '1792300000000-abc123.mp4', $1, $1])";
    for new in [1_i64, 0] {
        let added: i64 = sqlx::query_scalar(names)
            .bind(fresh)
            .fetch_one(&mut db)
            .await
            .expect("note");
        assert_eq!(added, new);
    }
    // Only a note of an upload comes off again, and none that is due.
    let kept = "SELECT keep_told_photos(ARRAY[$1])";
    let mut keeps = async |change: &str, taken: i64| {
        run([format!(r#"UPDATE "StorageTombstone" SET {change}"#)]).await;
        let count: i64 = sqlx::query_scalar(kept)
            .bind(fresh)
            .fetch_one(&mut db)
            .await
            .expect("keep");
        assert_eq!(count, taken, "{change}");
    };
    let hour = "(now() AT TIME ZONE 'utc') + interval '1 hour'";
    keeps("reason = 'account_deleted'", 0).await;
    let due = "reason = 'listing_image_rehost_pending', \"notBefore\" = now() AT TIME ZONE 'utc'";
    keeps(due, 0).await;
    keeps(
        &format!("bucket = 'listing-videos', \"notBefore\" = {hour}"),
        0,
    )
    .await;
    keeps("bucket = 'listings'", 1).await;
    assert!(noted().await.is_empty());
    site.asked();

    // The service is stopped while the second photo is drawn: the first is stored, and its note is there already.
    let app = site.app.clone();
    let stopped = tokio::spawn(async move {
        let request = Request::post("/api/upload")
            .header("host", "eno.vn")
            .header("x-eno-edge", "edge")
            .header("cf-connecting-ip", "203.0.113.9")
            .header("authorization", format!("Bearer {}", token("c1")))
            .header("content-type", "multipart/form-data; boundary=b");
        let request = request.body(Body::from(form("c1", false, &["one", "SLOW"])));
        app.oneshot(request.expect("request")).await
    });
    for _ in 0..40 {
        if !site.asked.lock().expect("lock").is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert_eq!(site.asked().len(), 1);
    assert_eq!(noted().await, one);
    stopped.abort();
    tokio::time::sleep(Duration::from_secs(3)).await;
    noted().await;
    site.asked();

    // Six guests with photos that take all the time there is, of two networks: a person's photo goes through beside them.
    let guests = ["2001:db8:1:1::1", "2001:db8:1:1::2", "2001:db8:1:1:9::3"];
    let guests = guests
        .into_iter()
        .chain(["198.51.100.1", "198.51.100.2", "198.51.100.3"]);
    let guests = futures_util::future::join_all(guests.map(|ip| site.guest(ip, &["LONG"])));
    let person = async {
        tokio::time::sleep(Duration::from_secs(1)).await;
        let began = std::time::Instant::now();
        let status = site.photos("c1", false, &["one"]).await.0;
        (status, began.elapsed())
    };
    let (guests, (status, took)) = tokio::join!(guests, person);
    assert_eq!((guests, status), (vec![500; 6], 200));
    assert!(took < Duration::from_secs(6), "{took:?}");
    // The three addresses of one network are one visitor.
    let count = r#"SELECT sum(count)::bigint FROM rl_window WHERE name = 'upload-ip' AND key = 'v6:2001:db8:1:1'"#;
    let mut owner = common::owner().await;
    let count: i64 = sqlx::query_scalar(count)
        .fetch_one(&mut owner)
        .await
        .expect("count");
    assert_eq!(count, 3);
    site.asked();

    // Somebody who leaves.
    let left = site.photos("c1", false, &["one", "SLOW", "three"]);
    assert!(
        tokio::time::timeout(Duration::from_millis(1500), left)
            .await
            .is_err()
    );
    let mut found = Vec::new();
    for _ in 0..50 {
        found.extend(noted().await);
        if !found.is_empty() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(200)).await;
    }
    assert_eq!(found, one);
    assert_eq!(site.asked().len(), 1);

    // A clip: who may not post gets no address, and a stranger cannot finish what is not theirs.
    let clip = json!({ "type": "video/mp4", "size": 1000 });
    let sign = async |person: &str| {
        site.json("/api/upload/video/sign", person, clip.clone())
            .await
    };
    let (status, said) = sign("c1").await;
    assert_eq!(status, 200, "{said}");
    assert!(
        said["path"]
            .as_str()
            .is_some_and(|path| path.ends_with(".mp4")),
        "{said}"
    );
    assert_eq!(sign("c5").await.0, 403);
    let standing = "EXECUTE ON FUNCTION public.trust_basis_of(uuid)";
    assert_eq!(without(standing, sign("c1")).await.0, 500);
    site.asked();
    let owner = id("c1");
    run([1, 2].map(|n| {
        format!(
            "SELECT kv_set('vown:179230000000{n}-abc123.mp4', '\"{owner}\"'::jsonb, 3600, false)"
        )
    }))
    .await;
    let complete = async |person: &str, n: usize| {
        let body = json!({ "path": format!("179230000000{n}-abc123.mp4") });
        let answer = site.json("/api/upload/video/complete", person, body).await;
        (answer.0, site.asked().len())
    };
    assert_eq!(complete("c2", 1).await, (403, 0));
    assert_eq!(complete("c1", 1).await, (200, 1));
    // What is no video is deleted.
    assert_eq!(complete("c1", 2).await, (415, 2));
    encodes_need_exactly_their_rights(&site).await;
}

const CLIPS: &str = "/api/upload/video/transcode";

fn clip(n: usize) -> String {
    format!("179230000000{n}-abc123.mp4")
}

/// Nobody has sent these off, and c1 has uploaded them.
async fn fresh_clips(ns: &[usize]) {
    let owner = id("c1");
    let mut rows = vec![
        r#"DELETE FROM "Listing" WHERE id = 'up-clip'"#.to_owned(),
        "SELECT kv_del(key) FROM kv_store WHERE key LIKE 'xc:179230000000%'".to_owned(),
        "DELETE FROM rl_window WHERE name LIKE 'upload-video-transcode%'".to_owned(),
    ];
    for n in ns {
        let clip = clip(*n);
        rows.push(format!(
            "SELECT kv_set('vown:{clip}', '\"{owner}\"'::jsonb, 3600, false)"
        ));
    }
    run(rows).await;
}

/// The clip `n` of c1 is encoded, takes the place of the raw one, and is c1's.
async fn is_encoded(site: &Site, n: usize, kind: &str) -> Value {
    let raw = clip(n);
    let ask = json!({ "path": raw, "kind": kind });
    let sent = site.json(CLIPS, "c1", ask).await;
    assert_eq!(sent, (202, json!({ "status": "running" })));
    let (status, said) = site.encoded("c1", &raw).await;
    assert_eq!((status, &said["status"]), (200, &json!("done")), "{said}");
    assert!(said.get("fallback").is_none(), "{said}");
    let url = said["url"].as_str().expect("url");
    let made = url.rsplit('/').next().expect("name").to_owned();
    // The outcome is told before the raw clip goes.
    let wanted = [
        format!("GET public/listing-videos/{raw}"),
        format!("POST listing-videos/{made}"),
        "DELETE listing-videos".to_owned(),
    ];
    let mut asked = Vec::new();
    for _ in 0..50 {
        asked.extend(site.asked());
        if asked.len() >= wanted.len() {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert_eq!(asked, wanted);
    let mut db = common::owner().await;
    let owner: Value = sqlx::query_scalar("SELECT kv_get($1)")
        .bind(format!("vown:{made}"))
        .fetch_one(&mut db)
        .await
        .expect("whose");
    assert_eq!(owner, id("c1"));
    said
}

async fn encodes_need_exactly_their_rights(site: &Site) {
    fresh_clips(&[1, 3, 4]).await;
    site.asked();
    let send = async |person: &str, body: Value| site.json(CLIPS, person, body).await;
    let error = |status: u16, code: &str| (status, json!({ "error": code }));
    let (one, broken) = (clip(1), clip(4));
    let ask = json!({ "path": one });
    // Not somebody else's, neither the encode nor the question what became of it.
    assert_eq!(send("c2", ask.clone()).await, error(403, "forbidden"));
    assert_eq!(site.encoded("c2", &one).await, error(404, "unknown"));
    // Nor one that a listing shows.
    let seen = r#"SELECT ("video") ON "Listing""#;
    assert_eq!(
        without(seen, send("c1", ask.clone())).await,
        error(500, "transcode_failed")
    );
    let reads = "EXECUTE ON FUNCTION public.kv_get(text)";
    assert_eq!(
        without(reads, send("c1", ask.clone())).await,
        error(403, "forbidden")
    );
    let counts = "EXECUTE ON FUNCTION public.rl_check(text, text, integer, integer)";
    // An encode costs more than any other request: without its count there is none.
    let (status, _) = without(counts, send("c1", ask.clone())).await;
    assert!([429, 503].contains(&status), "{status}");
    // Nothing of all this has touched a file.
    assert_eq!(site.asked(), Vec::<String>::new());

    // An intro video never runs while the visitor waits for the answer.
    let writes = "EXECUTE ON FUNCTION public.kv_set(text, jsonb, integer, boolean)";
    let intro = json!({ "path": one, "kind": "teacher_intro" });
    assert_eq!(
        without(writes, send("c1", intro)).await,
        error(503, "retry")
    );
    assert!(site.asked().is_empty());
    let done = is_encoded(site, 1, "listing").await;
    // A second tap gets the same clip and starts nothing.
    let again = send("c1", ask).await;
    assert_eq!(again, (200, json!({ "url": done["url"] })));
    assert!(site.asked().is_empty());
    is_encoded(site, 3, "teacher_intro").await;

    // Not every phone plays the raw one, so a failure is one. A new try takes its place, and deletes it for that.
    let hevc = json!({ "path": broken, "hevc": true });
    let failed = (200, json!({ "status": "failed" }));
    let running = (202, json!({ "status": "running" }));
    assert_eq!(send("c1", hevc.clone()).await, running);
    assert_eq!(site.encoded("c1", &broken).await, failed);
    let deletes = "EXECUTE ON FUNCTION public.kv_del(text)";
    assert_eq!(
        without(deletes, send("c1", hevc.clone())).await,
        error(500, "transcode_failed")
    );
    // The claim of one try holds for fifteen seconds.
    assert_eq!(send("c1", hevc.clone()).await, error(503, "retry"));
    run([format!("SELECT kv_del('xc:{broken}:retry')")]).await;
    assert_eq!(send("c1", hevc).await, running);
    assert_eq!(site.encoded("c1", &broken).await, failed);
    // The raw clip was read twice, and stays.
    let read = format!("GET public/listing-videos/{broken}");
    assert_eq!(site.asked(), [read.clone(), read]);

    // The address of the own storage, as the stand-in has it.
    let url = done["url"].as_str().expect("url");
    let base = url.rsplit_once('/').expect("folder").0;
    fresh_clips(&[1]).await;
    run([format!(
        r#"INSERT INTO "Listing" (id, title, description, price, "categoryId", "sellerId", location, city, images, video, "updatedAt")
           SELECT 'up-clip', 'x', 'x', 1, id, 'up-c1', 'x', 'x', '[]', '{base}/{one}', now() FROM "Category" LIMIT 1"#
    )])
    .await;
    let shown = send("c1", json!({ "path": one })).await;
    assert_eq!(shown, error(409, "already_in_use"));
    assert!(site.asked().is_empty());
    fresh_clips(&[]).await;
}

/// `ENO_TEST_FFMPEG` is a real one and `ENO_TEST_CLIP` a clip; `ENO_TEST_MADE` keeps the last MP4 to look at.
#[tokio::test]
#[ignore = "needs an ffmpeg and a clip"]
async fn a_real_clip_goes_through_the_route() {
    assert!(std::env::var("ENO_TEST_FFMPEG").is_ok());
    seed().await;
    let site = Site::start().await;
    for kind in ["listing", "teacher_intro"] {
        fresh_clips(&[5]).await;
        is_encoded(&site, 5, kind).await;
    }
    fresh_clips(&[]).await;
}

/// The database API takes a token of any role its login may become. Not of this one, whatever is granted to everybody.
#[tokio::test]
async fn only_the_storage_server_may_work_as_the_files_login() {
    let mut db = common::owner().await;
    let members = "SELECT array_agg(rolname::text) FROM pg_roles
        WHERE NOT rolsuper AND rolname <> 'eno_rust_files' AND pg_has_role(oid, 'eno_rust_files', 'MEMBER')";
    let members: Vec<String> = sqlx::query_scalar(members)
        .fetch_one(&mut db)
        .await
        .expect("members");
    assert_eq!(members, ["supabase_storage_admin"]);
    // As PostgREST does it for each request.
    for (login, may) in [("authenticator", false), ("supabase_storage_admin", true)] {
        let mut tx = db.begin().await.expect("begin");
        let login = format!("SET LOCAL SESSION AUTHORIZATION {login}");
        tx.execute(sqlx::raw_sql(sqlx::AssertSqlSafe(login)))
            .await
            .expect("login");
        let role = "SELECT set_config('role', 'eno_rust_files', true)";
        assert_eq!(tx.execute(role).await.is_ok(), may);
    }
}

/// The storage server works as this role, so what its policies say is what its key may do. The real server was asked once by hand.
#[tokio::test]
async fn the_files_login_stays_within_its_two_buckets() {
    let mut db = common::owner().await;
    let mut tx = db.begin().await.expect("begin");
    let setup = "INSERT INTO storage.buckets (id, name) SELECT b, b FROM unnest(ARRAY['listings', 'listing-videos', 'evidence']) b ON CONFLICT DO NOTHING;
        INSERT INTO storage.objects (id, bucket_id, name, created_at) SELECT gen_random_uuid(), b, n, now() - a
          FROM unnest(ARRAY['listings', 'listing-videos', 'evidence']) b, (VALUES ('old', interval '119 minutes'), ('older', interval '121 minutes')) f(n, a);
        CREATE POLICY everybody ON storage.objects USING (true) WITH CHECK (true);
        SET LOCAL ROLE eno_rust_files";
    tx.execute(sqlx::raw_sql(setup)).await.expect("setup");
    for (bucket, add, remove) in [
        ("listings", true, 0),
        ("listing-videos", true, 1),
        ("evidence", false, 0),
    ] {
        let mut one = tx.begin().await.expect("savepoint");
        let new = "INSERT INTO storage.objects (id, bucket_id, name) VALUES (gen_random_uuid(), $1, 'new')";
        assert_eq!(
            sqlx::query(new)
                .bind(bucket)
                .execute(&mut *one)
                .await
                .is_ok(),
            add,
            "{bucket}"
        );
        one.rollback().await.expect("back");
        let seen = "SELECT count(*) FROM storage.objects WHERE bucket_id = $1 AND name = 'old'";
        let seen: i64 = sqlx::query_scalar(seen)
            .bind(bucket)
            .fetch_one(&mut *tx)
            .await
            .expect("see");
        assert_eq!(seen == 1, add, "{bucket}");
        let gone = "DELETE FROM storage.objects WHERE bucket_id = $1 AND name LIKE 'old%'";
        let gone = sqlx::query(gone)
            .bind(bucket)
            .execute(&mut *tx)
            .await
            .expect("remove");
        assert_eq!(gone.rows_affected(), remove, "{bucket}");
    }
    // A clip that has been there for longer than two hours stays.
    let stays = "SELECT count(*) FROM storage.objects WHERE bucket_id = 'listing-videos' AND name = 'older'";
    let stays: i64 = sqlx::query_scalar(stays)
        .fetch_one(&mut *tx)
        .await
        .expect("see");
    assert_eq!(stays, 1);
    let mut change = tx.begin().await.expect("savepoint");
    let renamed = "UPDATE storage.objects SET name = 'x'";
    assert!(sqlx::query(renamed).execute(&mut *change).await.is_err());
}
