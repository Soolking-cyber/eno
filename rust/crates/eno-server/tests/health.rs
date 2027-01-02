#![allow(clippy::unwrap_used)]
use axum::{
    body::{Body, to_bytes},
    http::{Request, StatusCode},
};
use eno_guard::Guard;
use eno_server::{
    BUILD_SHA, Pilot, app, classroom, counters, database, own_reads, partner_reads, pilot,
    settings, sign_in_helpers, ucp_checkout, uploads,
};
use tower::ServiceExt;

const SECRET: &str = "s3cret";

fn guard() -> Guard {
    let env = |name: &str| match name {
        "EDGE_SECRET" => Some(SECRET.to_owned()),
        "NEXT_PUBLIC_APP_REVIEW_GATES" => Some(String::new()),
        _ => None,
    };
    Guard::new(settings(env).unwrap()).unwrap()
}

fn ours() -> Pilot {
    pilot(|_| None).unwrap()
}

async fn get(path: &str, secret: Option<&str>) -> (StatusCode, String, String) {
    let mut request = Request::get(path).header("host", "eno.vn");
    if let Some(secret) = secret {
        request = request.header("x-eno-edge", secret);
    }
    let res = app(guard(), ours(), None)
        .unwrap()
        .oneshot(request.body(Body::empty()).unwrap())
        .await
        .unwrap();
    let status = res.status();
    let cache = res.headers().get("cache-control");
    let cache = cache
        .map(|v| v.to_str().unwrap().to_owned())
        .unwrap_or_default();
    let body = to_bytes(res.into_body(), 4096).await.unwrap();
    (status, cache, String::from_utf8(body.to_vec()).unwrap())
}

fn no_store(status: StatusCode, body: &str) -> (StatusCode, String, String) {
    (status, "no-store".to_owned(), body.to_owned())
}

#[tokio::test]
async fn internal_health_names_the_build_and_needs_no_secret() {
    let healthy = format!(r#"{{"ok":true,"sha":"{BUILD_SHA}"}}"#);
    let ready = format!(r#"{{"ok":true,"sha":"{BUILD_SHA}","failing":[]}}"#);
    assert_eq!(
        get("/healthz", None).await,
        no_store(StatusCode::OK, &healthy)
    );
    assert_eq!(get("/readyz", None).await, no_store(StatusCode::OK, &ready));
}

#[tokio::test]
async fn public_health_is_behind_the_guard_and_does_not_name_the_build() {
    let open = no_store(StatusCode::OK, r#"{"ok":true}"#);
    assert_eq!(get("/api/rs/healthz", Some(SECRET)).await, open);
    for secret in [None, Some("wrong"), Some("")] {
        let refused = (StatusCode::FORBIDDEN, String::new(), "Forbidden".to_owned());
        assert_eq!(get("/api/rs/healthz", secret).await, refused);
    }
}

#[tokio::test]
async fn what_is_not_served_here_is_an_uncached_empty_404() {
    // The last one is /healthz once it is clean, and must not reach the route in front of the guard.
    for path in [
        "/api/anything",
        "/",
        "/c/rentals",
        "/sitemap.xml",
        "/api/%2e%2e/healthz",
    ] {
        let answer = get(path, Some(SECRET)).await;
        assert_eq!(answer, no_store(StatusCode::NOT_FOUND, ""), "{path}");
    }
}

#[test]
fn the_server_does_not_start_without_the_edge_secret_or_the_list_of_gates() {
    assert!(settings(|_| Some("x".to_owned())).is_ok());
    assert!(settings(|_| Some(String::new())).is_err());
    for missing in ["EDGE_SECRET", "NEXT_PUBLIC_APP_REVIEW_GATES"] {
        let env = |name: &str| (name != missing).then(|| "x".to_owned());
        assert!(settings(env).is_err_and(|error| error.contains(missing)));
    }
}

/// What the counters need, with nobody there.
fn counters_env(name: &str) -> Option<String> {
    let value = match name {
        "ENO_RS_COUNT_BEACONS" => "true",
        "ENO_NEXT_URL" => "http://127.0.0.1:1",
        "ENO_INTERNAL_SECRET" => "0123456789012345678901234567890123456789",
        "ADMIN_EMAILS" => "staff@example.com",
        "NEXT_PUBLIC_APP_URL" => "https://eno.vn",
        "NEXT_PUBLIC_ENO_EDITION" => "marketplace",
        "NEXT_PUBLIC_SUPABASE_URL" => "http://127.0.0.1:1",
        "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY" => "public",
        "ENO_RS_CALLS_RELAY" => "none",
        "NEXT_PUBLIC_APP_REVIEW_GATES" => "ugc-safety",
        _ => return None,
    };
    Some(value.to_owned())
}

/// Everything set, and nobody there: port 1 answers neither for the database nor for an outside service.
fn everything() -> axum::Router {
    let env = |name: &str| match name {
        "ENO_RS_DATABASE_URL" => Some("postgres://eno_rust@127.0.0.1:1/x".to_owned()),
        "ENO_RS_FAKE_SERVICES" => Some("http://127.0.0.1:1".to_owned()),
        "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
        "NODE_ENV" => Some("production".to_owned()),
        "ENO_RS_PARTNER_KEYS" => Some("on".to_owned()),
        "ENO_RS_UCP_CHECKOUT" | "HIDDEN_DESK_OWNER_EMAILS" => checkout_env(name),
        "ENO_RS_SANDBOX_KEY" => Some("0123456789abcdef".repeat(4)),
        "CF_TURN_KEY_ID" | "CF_TURN_KEY_API_TOKEN" => Some("nobody asks".to_owned()),
        "ENO_RS_SIGN_IN" => Some("on".to_owned()),
        "SUPABASE_INTERNAL_FETCH" => Some("true".to_owned()),
        "ENO_RS_OTP_CHANNELS" => Some("none".to_owned()),
        "RESEND_API_KEY" | "SUPABASE_SECRET_KEY" | "TURNSTILE_SECRET_KEY" => {
            Some("nobody asks".to_owned())
        }
        "ENO_RS_CLASSROOM" | "ENO_RS_PARTNER_WRITES" | "ENO_RS_SELLER_IDENTITY" => {
            Some("on".to_owned())
        }
        "IDENTITY_HASH_PEPPER" | "ENO_RS_IDENTITY_FILES_KEY" => Some("nobody asks".to_owned()),
        _ => uploads_env(name)
            .or_else(|| sign_in_env(name))
            .or_else(|| account_env(name)),
    };
    app(guard(), pilot(env).unwrap(), database(env).unwrap()).unwrap()
}

/// The steps of an account, all named.
fn account_env(name: &str) -> Option<String> {
    match name {
        "ENO_RS_ACCOUNT" => Some("type,export,delete".to_owned()),
        "ENO_RS_ERASURE_FILES_KEY" | "SUPABASE_SECRET_KEY" => Some("nobody asks".to_owned()),
        _ => counters_env(name),
    }
}

/// Without the gate Rust would say that nobody has blocked anybody: then the shops to hide are Next's, and `eno-route.sh on`, which waits for
/// the 401 of the probe, refuses.
#[tokio::test]
async fn the_hidden_shops_are_answered_only_with_their_gate() {
    for (gates, status, next) in [
        ("ios-hide-visa,ugc-safety", 401, None),
        ("ios-hide-visa", 200, Some("@eno_rs_to_next")),
    ] {
        let env = |name: &str| match name {
            "ENO_RS_DATABASE_URL" => Some("postgres://eno_rust@127.0.0.1:1/x".to_owned()),
            "NODE_ENV" => Some("production".to_owned()),
            "NEXT_PUBLIC_APP_REVIEW_GATES" => Some(gates.to_owned()),
            _ => counters_env(name),
        };
        let app = app(guard(), pilot(env).unwrap(), database(env).unwrap()).unwrap();
        let blocks = ask(app.clone(), "GET", "/api/blocks?only=ids").await;
        assert_eq!(blocks.status(), status, "{gates}");
        let to = blocks.headers().get("x-accel-redirect");
        assert_eq!(to.map(|to| to.to_str().unwrap()), next, "{gates}");
        assert_eq!(ask(app, "GET", "/api/disputes").await.status(), 401);
    }
}

/// The same for uploads. The photo process is a file that is there, and no photo comes.
fn uploads_env(name: &str) -> Option<String> {
    match name {
        "ENO_RS_FILES_KEY" => Some("files".to_owned()),
        "ENO_RS_PRIVATE_FILES_KEY" => Some("private files".to_owned()),
        "ANTHROPIC_API_KEY" => Some("nobody asks".to_owned()),
        "ENO_PHOTO_HELPER" | "FFMPEG_BIN" => {
            Some(std::env::current_exe().unwrap().display().to_string())
        }
        "PATH" => std::env::var("PATH").ok(),
        _ => counters_env(name),
    }
}

async fn ask(app: axum::Router, method: &str, path: &str) -> axum::response::Response {
    let request = Request::builder().method(method).uri(path);
    let request = request
        .header("host", "eno.vn")
        .header("x-eno-edge", SECRET)
        .body(Body::empty());
    app.oneshot(request.unwrap()).await.unwrap()
}

/// A catalogue is longer than what other addresses take: it goes on to Next whoever sends it, through the guard and its limit on every body.
#[tokio::test]
async fn a_long_body_to_an_mcp_server_goes_on_to_next() {
    let app = everything();
    let key = format!("Bearer eno_live_{}", "a1".repeat(16));
    for path in [
        "/api/mcp",
        "/api/mcp/ads",
        "/api/mcp/chatgpt",
        "/api/mcp/docs",
    ] {
        for credential in [None, Some(&*key), Some("Bearer aaaa.bbbb")] {
            for size in [65_537, 11 << 20] {
                let mut request = Request::post(path)
                    .header("host", "eno.vn")
                    .header("x-eno-edge", SECRET)
                    .header("content-type", "application/json");
                if let Some(credential) = credential {
                    request = request.header("authorization", credential);
                }
                let request = request.body(Body::from(" ".repeat(size))).unwrap();
                let answer = app.clone().oneshot(request).await.unwrap();
                let about = format!("{path} {size} {}", credential.is_some());
                assert_eq!(answer.status(), StatusCode::OK, "{about}");
                let to = answer.headers().get("x-accel-redirect");
                assert_eq!(to.unwrap(), "@eno_rs_to_next", "{about}");
            }
        }
    }
}

/// The addresses of a group: `paths` in routes.toml, on one line.
fn ported() -> Vec<&'static str> {
    include_str!("../../../routes.toml")
        .lines()
        .filter_map(|line| line.strip_prefix("paths = [\"")?.strip_suffix("\"]"))
        .flat_map(|list| list.split("\", \""))
        .filter(|path| *path != "/api/rs/healthz")
        .collect()
}

#[tokio::test]
async fn every_group_of_routes_toml_is_here_with_its_probe() {
    let probes: Vec<_> = include_str!("../../../routes.toml")
        .lines()
        .filter_map(|line| line.strip_prefix("probe = \"")?.strip_suffix('"'))
        .collect();
    let groups = include_str!("../../../routes.toml")
        .lines()
        .filter(|line| *line == "[[group]]")
        .count();
    // A group that only writes has no probe: `eno-route.sh` proves it by a write that the guard refuses.
    let writers = include_str!("../../../routes.toml")
        .lines()
        .filter(|line| line.starts_with("methods = ") && !line.contains("\"GET\""))
        .count();
    assert_eq!(probes.len(), groups - writers);
    let app = everything();
    for path in probes {
        let answer = ask(app.clone(), "GET", path).await;
        // Apple's document is a 404 of its own without a team, and a page's Markdown twin without Next; that they are mounted is
        // seen below.
        if !path.ends_with("apple-app-site-association") && !path.starts_with("/md/twin?") {
            assert_ne!(answer.status(), StatusCode::NOT_FOUND, "{path}");
        }
    }
    for path in ported() {
        let answer = ask(app.clone(), "PROBE", path).await;
        assert_eq!(answer.status(), StatusCode::METHOD_NOT_ALLOWED, "{path}");
        assert!(answer.headers().contains_key("allow"), "{path}");
    }
}

/// nginx asks Next for the same after 15 s of silence, unless the group says `once`. A group that is not in the file yet is not looked for.
#[test]
fn a_slow_get_of_the_classroom_is_asked_once() {
    let groups = include_str!("../../../routes.toml").split("[[group]]");
    for group in groups.skip(1) {
        let line = |start: &str| group.lines().find(|line| line.starts_with(start));
        let paths = line("paths = ").unwrap();
        let slow = SLOW_GETS
            .iter()
            .any(|path| paths.contains(&format!("\"{}\"", path.replace("probe", "{id}"))));
        if slow && line("methods = ").unwrap().contains("\"GET\"") {
            assert!(line("once = true").is_some(), "{paths}");
        }
    }
}

/// The strings of a list in routes.toml that stands on one line.
fn listed<'a>(group: &'a str, key: &str) -> Vec<&'a str> {
    let line = group.lines().find_map(|line| line.strip_prefix(key));
    let list = line.and_then(|line| line.strip_prefix(" = [\"")?.strip_suffix("\"]"));
    list.unwrap().split("\", \"").collect()
}

/// `eno-route.sh on` asks the container for every method of a group at every path of it, in this way, and refuses the group if one is missing.
#[tokio::test]
async fn every_path_of_a_group_has_every_method_of_the_group() {
    let app = everything();
    let groups = include_str!("../../../routes.toml").split("\n[[group]]\n");
    let mut missing = Vec::new();
    for group in groups.skip(1) {
        for path in listed(group, "paths") {
            let answer = ask(app.clone(), "PROBE", &path.replace(['{', '}'], "")).await;
            let allow = answer.headers().get("allow");
            let allow = allow.map_or("", |allow| allow.to_str().unwrap());
            let has: Vec<_> = allow.split(',').map(str::trim).collect();
            // The guard answers OPTIONS, not the route.
            let mut asked = listed(group, "methods");
            asked.retain(|method| *method != "OPTIONS" && !has.contains(method));
            missing.extend(asked.iter().map(|method| format!("{method} {path}")));
        }
    }
    assert!(missing.is_empty(), "not in the router: {missing:?}");
}

/// The writes: `OPTIONS` as Next answers it, no GET, and a write of another website refused before the route runs.
#[tokio::test]
async fn a_ported_write_is_guarded_and_answers_methods_as_next_does() {
    let app = everything();
    for path in WRITES {
        let options = ask(app.clone(), "OPTIONS", path).await;
        assert_eq!(options.status(), StatusCode::NO_CONTENT, "{path}");
        assert_eq!(options.headers()["allow"], "OPTIONS, POST", "{path}");
        for method in ["GET", "HEAD", "PUT", "PATCH", "DELETE", "PROBE"] {
            let refused = ask(app.clone(), method, path).await;
            assert_eq!(refused.status(), StatusCode::METHOD_NOT_ALLOWED, "{method}");
        }
        // What `eno-route.sh on` sends to prove the switch: no edge secret, a foreign Origin.
        let request = Request::post(path)
            .header("host", "eno.vn")
            .header("origin", "https://probe.invalid")
            .body(Body::empty());
        let answer = app.clone().oneshot(request.unwrap()).await.unwrap();
        assert_eq!(answer.status(), StatusCode::FORBIDDEN, "{path}");
    }
}

/// The button to a shop is with the counters, for it counts. Without a listing it leads home, which is what its probe asks for.
#[tokio::test]
async fn the_button_to_a_shop_is_here_with_the_counters() {
    let answer = ask(everything(), "GET", "/api/buy/probe").await;
    assert_eq!(answer.status(), StatusCode::FOUND);
    assert_eq!(answer.headers()["location"], "/");
    assert_eq!(answer.headers()["cache-control"], "private, no-store");
}

/// A counter without its settings would answer 204 and count nothing, so with half of them none is here, and the rest of the server is.
#[tokio::test]
async fn the_counters_are_here_with_all_their_settings_or_not_at_all() {
    let with = |missing: &'static str| {
        move |name: &str| {
            (name != missing)
                .then(|| counters_env(name))
                .flatten()
                .filter(|value| !value.is_empty())
        }
    };
    assert!(counters(with("")).unwrap().is_some());
    assert!(counters(with("ENO_RS_COUNT_BEACONS")).unwrap().is_none());
    for missing in [
        "ENO_NEXT_URL",
        "ENO_INTERNAL_SECRET",
        "ADMIN_EMAILS",
        "NEXT_PUBLIC_APP_URL",
        "NEXT_PUBLIC_ENO_EDITION",
        "NEXT_PUBLIC_SUPABASE_URL",
        "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY",
    ] {
        let error = counters(with(missing)).err().unwrap();
        assert!(error.contains(missing), "{missing}: {error}");
    }
    let db = |name: &str| {
        (name == "ENO_RS_DATABASE_URL").then(|| "postgres://eno_rust@127.0.0.1:1/x".to_owned())
    };
    // Without a database there is nothing to count in.
    let no_database = app(guard(), pilot(with("")).unwrap(), None).unwrap();
    let half = pilot(with("ADMIN_EMAILS")).unwrap();
    let half = app(guard(), half, database(db).unwrap()).unwrap();
    let off = app(guard(), ours(), database(db).unwrap()).unwrap();
    // Two of them count nothing; what the mascot understands has to know which site it is.
    let uncounted: [&[&str]; 3] = [
        &[],
        &["/api/translate", "/api/search/understand"],
        &["/api/translate"],
    ];
    for (app, here) in [no_database, half, off].into_iter().zip(uncounted) {
        for path in WRITES {
            let there = ask(app.clone(), "PROBE", path).await.status() != StatusCode::NOT_FOUND;
            assert_eq!(there, here.contains(&path), "{path}");
        }
    }
}

/// Without a setting everybody would be a guest here, so then none of them is; what they answer to nobody is what a probe asks for.
#[tokio::test]
async fn the_reads_of_signed_in_people_are_here_with_all_their_settings_or_not_at_all() {
    let paths = [
        ("/api/me", 200, r#"{"user":null}"#),
        ("/api/dashboard", 401, r#"{"dashboard":null}"#),
        ("/api/notifications", 401, r#"{"error":"auth_required"}"#),
        ("/api/conversations", 401, r#"{"error":"auth_required"}"#),
        ("/api/conversations/unread", 200, r#"{"unread":0}"#),
        ("/api/account", 200, r#"{"account":null}"#),
        ("/api/saved-listings", 401, r#"{"error":"auth_required"}"#),
        ("/api/concierge/config", 401, r#"{"error":"auth_required"}"#),
        (
            "/api/listings/probe/goplus-link",
            401,
            r#"{"error":"auth_required"}"#,
        ),
        (
            "/api/conversations/probe/sale-question",
            401,
            r#"{"error":"auth_required"}"#,
        ),
    ];
    for (path, status, body) in paths {
        let answer = ask(everything(), "GET", path).await;
        assert_eq!(answer.status(), status, "{path}");
        assert_eq!(answer.headers()["cache-control"], "private, no-store");
        let got = to_bytes(answer.into_body(), 4096).await.unwrap();
        assert_eq!(got, body, "{path}");
        let written = OWN_WRITES.iter().filter(|(own, ..)| *own == path);
        let written: Vec<_> = written.map(|(_, _, method, _)| *method).collect();
        for method in ["POST", "PUT", "PATCH", "DELETE"] {
            if !written.contains(&method) {
                let refused = ask(everything(), method, path).await;
                assert_eq!(refused.status(), 405, "{method} {path}");
            }
        }
    }
    let with = |missing: &'static str, empty: &'static str| {
        move |name: &str| match name {
            _ if name == missing => None,
            _ if name == empty => Some(" , ".to_owned()),
            "ENO_RS_COUNT_BEACONS" => None,
            _ => counters_env(name),
        }
    };
    assert!(own_reads(with("", "")).is_ok());
    // A server that is not the live one records no choice, so it does not say that it did.
    let db = database(|name| {
        (name == "ENO_RS_DATABASE_URL").then(|| "postgres://eno_rust@127.0.0.1:1/x".to_owned())
    });
    let other = app(guard(), pilot(with("", "")).unwrap(), db.unwrap()).unwrap();
    for (path, expected) in [("/api/consent", 404), ("/api/feedback", 405)] {
        let there = ask(other.clone(), "PROBE", path).await;
        assert_eq!(there.status(), expected, "{path}");
    }
    let nobodys = own_reads(with("", "HIDDEN_DESK_OWNER_EMAILS"))
        .err()
        .unwrap();
    assert!(nobodys.contains("HIDDEN_DESK_OWNER_EMAILS"));
    for missing in [
        "ENO_NEXT_URL",
        "ENO_INTERNAL_SECRET",
        "ADMIN_EMAILS",
        "NEXT_PUBLIC_APP_URL",
        "NEXT_PUBLIC_ENO_EDITION",
        "NEXT_PUBLIC_SUPABASE_URL",
        "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY",
    ] {
        let error = own_reads(with(missing, "")).err().unwrap();
        assert!(error.contains(missing), "{missing}: {error}");
        let db = database(|name| {
            (name == "ENO_RS_DATABASE_URL").then(|| "postgres://eno_rust@127.0.0.1:1/x".to_owned())
        });
        let half = app(guard(), pilot(with(missing, "")).unwrap(), db.unwrap()).unwrap();
        let writes = OWN_WRITES.iter().map(|(path, ..)| *path);
        for path in paths.iter().map(|(path, ..)| *path).chain(writes) {
            let there = ask(half.clone(), "PROBE", path).await;
            assert_eq!(there.status(), StatusCode::NOT_FOUND, "{path}");
        }
        let still = ask(half, "PROBE", "/api/translate").await;
        assert_eq!(still.status(), StatusCode::METHOD_NOT_ALLOWED);
    }
}

/// The key of the relay makes the login of an answer and takes it back at the end. Without it no address of a call is here, and all others are.
#[tokio::test]
async fn a_call_is_here_only_with_the_key_of_the_relay() {
    let there = async |missing: &str| {
        let env = |name: &str| match name {
            _ if name == missing => None,
            "CF_TURN_KEY_ID" | "CF_TURN_KEY_API_TOKEN" => Some("nobody asks".to_owned()),
            "ENO_RS_DATABASE_URL" => Some("postgres://eno_rust@127.0.0.1:1/x".to_owned()),
            _ => counters_env(name),
        };
        let app = app(guard(), pilot(env).unwrap(), database(env).unwrap()).unwrap();
        assert_eq!(ask(app.clone(), "GET", "/api/me").await.status(), 200);
        let mut there = Vec::new();
        for path in ["ringing", "x", "x/state", "x/accept", "x/end"] {
            let path = format!("/api/calls/{path}");
            there.push(ask(app.clone(), "PROBE", &path).await.status() != StatusCode::NOT_FOUND);
        }
        there
    };
    assert_eq!(there("").await, [true; 5]);
    for missing in ["CF_TURN_KEY_ID", "CF_TURN_KEY_API_TOKEN"] {
        assert_eq!(there(missing).await, [false; 5], "{missing}");
    }
}

/// A key's reads save when it was last used, so they have a switch of their own.
#[test]
fn the_reads_of_partners_wait_for_their_switch() {
    let with = |switch: Option<&'static str>, site: Option<&'static str>| {
        partner_reads(move |name| match name {
            "ENO_RS_PARTNER_KEYS" => switch.map(str::to_owned),
            "NEXT_PUBLIC_APP_URL" => site.map(str::to_owned),
            _ => None,
        })
    };
    let site = Some("https://eno.vn");
    assert!(with(Some("on"), site).unwrap().is_some());
    for off in [None, Some(""), Some("off")] {
        assert!(with(off, site).unwrap().is_none(), "{off:?}");
    }
    for (switch, site, named) in [
        (Some("true"), site, "ENO_RS_PARTNER_KEYS"),
        (Some("on"), None, "NEXT_PUBLIC_APP_URL"),
        (Some("on"), Some(""), "NEXT_PUBLIC_APP_URL"),
    ] {
        let error = with(switch, site).err().unwrap();
        assert!(error.contains(named), "{error}");
    }
}

/// The steps of a sign-in that make no session.
const HELPERS: [(&str, &str); 9] = [
    ("GET", "/api/auth/native-config"),
    ("GET", "/api/auth/handoff/url"),
    ("POST", "/api/auth/handoff/open"),
    ("POST", "/api/auth/handoff/claim"),
    ("POST", "/api/auth/handoff/consent"),
    ("POST", "/api/auth/handoff/redeem"),
    ("POST", "/api/auth/carry"),
    ("POST", "/api/auth/carry/take"),
    ("POST", "/api/auth/apple/nonce"),
];
/// Those that only write.
fn steps() -> impl Iterator<Item = &'static str> {
    let helpers = HELPERS.iter().filter(|(method, _)| *method == "POST");
    helpers.map(|(_, path)| *path)
}

/// They read nothing, and the guard refuses what `eno-route.sh on` sends to prove the switch, so no step of a sign-in is taken by it.
#[tokio::test]
async fn a_step_of_a_sign_in_is_no_read_and_is_refused_from_elsewhere() {
    let app = everything();
    for path in steps() {
        for method in ["GET", "HEAD", "PUT", "DELETE", "PROBE"] {
            let refused = ask(app.clone(), method, path).await;
            assert_eq!(refused.status(), 405, "{method} {path}");
        }
        let options = ask(app.clone(), "OPTIONS", path).await;
        assert_eq!(options.status(), 204, "{path}");
        let request = Request::post(path)
            .header("host", "eno.vn")
            .header("origin", "https://probe.invalid")
            .body(Body::empty());
        let answer = app.clone().oneshot(request.unwrap()).await.unwrap();
        assert_eq!(answer.status(), StatusCode::FORBIDDEN, "{path}");
    }
}

fn sign_in_env(name: &str) -> Option<String> {
    match name {
        "ENO_RS_SIGN_IN_HELPERS" => Some("on".to_owned()),
        "ENO_RS_HANDOFF_PAIR_KEY" => Some("5e".repeat(32)),
        "ENO_RS_DATABASE_URL" => Some("postgres://eno_rust@127.0.0.1:1/x".to_owned()),
        "NEXT_PUBLIC_SUPABASE_URL" => Some("https://auth.example.test".to_owned()),
        _ => counters_env(name),
    }
}

/// They wait for their switch and every setting.
#[tokio::test]
async fn the_steps_of_a_sign_in_wait_for_their_switch_and_their_key() {
    let app_with = |changed: &'static str, to: Option<&'static str>| {
        let env = move |name: &str| match name {
            _ if name == changed => to.map(str::to_owned),
            _ => sign_in_env(name),
        };
        app(guard(), pilot(env).unwrap(), database(env).unwrap()).unwrap()
    };
    for (changed, to, there) in [
        ("nothing", None, true),
        ("APPLE_SIWA_BUNDLE_ID", None, true),
        ("ENO_RS_SIGN_IN_HELPERS", None, false),
        ("ENO_RS_SIGN_IN_HELPERS", Some("yes"), false),
        ("ENO_RS_HANDOFF_PAIR_KEY", None, false),
        ("ENO_RS_HANDOFF_PAIR_KEY", Some("5e5e"), false),
        ("NEXT_PUBLIC_SUPABASE_URL", None, false),
    ] {
        let server = app_with(changed, to);
        for (_, path) in HELPERS {
            let found = ask(server.clone(), "PROBE", path).await.status() != StatusCode::NOT_FOUND;
            assert_eq!(found, there, "{path} with {changed} = {to:?}");
        }
    }
    let error = sign_in_helpers(|name| match name {
        "ENO_RS_HANDOFF_PAIR_KEY" => Some("a secret of the site".to_owned()),
        _ => sign_in_env(name),
    });
    let error = error.err().unwrap();
    assert!(error.contains("ENO_RS_HANDOFF_PAIR_KEY"), "{error}");
    assert!(!error.contains("a secret"), "{error}");
    assert!(sign_in_helpers(|_| None).unwrap().is_none());

    // The probes of rust/routes.toml.
    let server = app_with("nothing", None);
    let config = ask(server.clone(), "GET", "/api/auth/native-config").await;
    assert_eq!(config.status(), 200);
    let config = to_bytes(config.into_body(), 4096).await.unwrap();
    assert_eq!(
        config,
        r#"{"url":"https://auth.example.test","anonKey":"public"}"#
    );
    let url = ask(server, "GET", "/api/auth/handoff/url").await;
    assert_eq!(url.status(), 200);
    let url = to_bytes(url.into_body(), 4096).await.unwrap();
    assert_eq!(url, r#"{"ready":false}"#);
}

/// The checkout of UCP: each address with the methods it answers.
const CHECKOUT: [(&str, &[&str]); 4] = [
    ("/api/ucp/checkout-sessions", &["POST"]),
    ("/api/ucp/checkout-sessions/probe", &["GET", "HEAD", "PUT"]),
    ("/api/ucp/checkout-sessions/probe/cancel", &["POST"]),
    ("/api/ucp/checkout-sessions/probe/complete", &["POST"]),
];

fn checkout_env(name: &str) -> Option<String> {
    let value = match name {
        "ENO_RS_UCP_CHECKOUT" => "on",
        "ENO_RS_DATABASE_URL" => "postgres://eno_rust@127.0.0.1:1/x",
        "HIDDEN_DESK_OWNER_EMAILS" => "desk@example.com",
        "NEXT_PUBLIC_APP_URL" => "https://eno.vn",
        "NEXT_PUBLIC_ENO_EDITION" => "marketplace",
        _ => return None,
    };
    Some(value.to_owned())
}

/// It waits for its switch and every setting, and a mistake there takes nothing else away.
#[tokio::test]
async fn the_checkout_of_ucp_waits_for_its_switch() {
    let with = |changed: &'static str, to: Option<&'static str>| {
        move |name: &str| match name {
            _ if name == changed => to.map(str::to_owned),
            _ => checkout_env(name),
        }
    };
    for (changed, to, there) in [
        ("nothing", None, true),
        ("ENO_RS_UCP_CHECKOUT", None, false),
        ("ENO_RS_UCP_CHECKOUT", Some("off"), false),
        ("ENO_RS_UCP_CHECKOUT", Some("true"), false),
        ("HIDDEN_DESK_OWNER_EMAILS", None, false),
        ("HIDDEN_DESK_OWNER_EMAILS", Some(" , "), false),
        ("NEXT_PUBLIC_APP_URL", Some(""), false),
        ("NEXT_PUBLIC_ENO_EDITION", Some("services"), false),
    ] {
        let env = with(changed, to);
        let server = app(guard(), pilot(env).unwrap(), database(env).unwrap()).unwrap();
        for (path, _) in CHECKOUT {
            let found = ask(server.clone(), "PROBE", path).await.status() != StatusCode::NOT_FOUND;
            assert_eq!(found, there, "{path} with {changed} = {to:?}");
        }
        assert_eq!(ask(server, "PROBE", "/api/translate").await.status(), 405);
    }
    for (changed, to) in [
        ("ENO_RS_UCP_CHECKOUT", Some("true")),
        ("NEXT_PUBLIC_APP_URL", None),
        ("NEXT_PUBLIC_ENO_EDITION", None),
    ] {
        let error = ucp_checkout(with(changed, to)).err().unwrap();
        assert!(error.contains(changed), "{error}");
    }
    assert!(ucp_checkout(|_| None).unwrap().is_none());
}

/// A platform that does not name itself is refused before anything is read, so a question of a stranger is a probe that costs nothing.
#[tokio::test]
async fn the_checkout_of_ucp_answers_its_methods_and_nothing_else() {
    let server = app(
        guard(),
        pilot(checkout_env).unwrap(),
        database(checkout_env).unwrap(),
    )
    .unwrap();
    for (path, methods) in CHECKOUT {
        for method in ["GET", "HEAD", "POST", "PUT", "PATCH", "DELETE"] {
            let answer = ask(server.clone(), method, path).await;
            let status = if methods.contains(&method) { 400 } else { 405 };
            assert_eq!(answer.status(), status, "{method} {path}");
        }
        for method in methods.iter().filter(|m| ["POST", "PUT"].contains(m)) {
            let foreign = Request::builder().method(*method).uri(path);
            let foreign = foreign
                .header("host", "eno.vn")
                .header("origin", "https://probe.invalid");
            let foreign = foreign.body(Body::empty()).unwrap();
            let answer = server.clone().oneshot(foreign).await.unwrap();
            assert_eq!(answer.status(), StatusCode::FORBIDDEN, "{method} {path}");
        }
        let options = ask(server.clone(), "OPTIONS", path).await;
        assert_eq!(options.status(), 204, "{path}");
        let allowed = &options.headers()["access-control-allow-methods"];
        assert_eq!(allowed, "GET, POST, PUT, OPTIONS");
    }
    let probe = ask(server.clone(), "GET", CHECKOUT[1].0).await;
    let probe = to_bytes(probe.into_body(), 4096).await.unwrap();
    let probe: serde_json::Value = serde_json::from_slice(&probe).unwrap();
    assert_eq!(probe["messages"][0]["code"], "invalid_profile_url");
}

/// Each step of an account waits until the switch names it; the deletion also for its keys.
#[tokio::test]
async fn a_step_of_an_account_is_here_only_when_it_is_named() {
    let steps = [
        ("type", "/api/profile/account-type"),
        ("export", "/api/account/export"),
        ("delete", "/api/account/delete"),
    ];
    for (switch, lacks) in [
        ("", ""),
        ("type", ""),
        ("export", ""),
        ("delete", ""),
        ("type,export,delete", ""),
        ("type,delete", "SUPABASE_SECRET_KEY"),
        ("delete", "ENO_RS_ERASURE_FILES_KEY"),
        ("everything", ""),
    ] {
        let env = |name: &str| match name {
            _ if name == lacks => None,
            "ENO_RS_ACCOUNT" => Some(switch.to_owned()),
            "ENO_RS_DATABASE_URL" => Some("postgres://eno_rust@127.0.0.1:1/x".to_owned()),
            _ => account_env(name),
        };
        let app = app(guard(), pilot(env).unwrap(), database(env).unwrap()).unwrap();
        for (step, path) in steps {
            let there = ask(app.clone(), "PROBE", path).await.status() != StatusCode::NOT_FOUND;
            let named = lacks.is_empty() && switch.split(',').any(|word| word == step);
            assert_eq!(there, named, "{path} with {switch} without {lacks}");
        }
        // The own reads do not wait for it.
        let account = ask(app, "GET", "/api/account").await;
        assert_eq!(account.status(), 200);
    }
    let app = everything();
    let guest = ask(app.clone(), "GET", "/api/account/export").await;
    assert_eq!(guest.status(), 401);
    let guest = to_bytes(guest.into_body(), 4096).await.unwrap();
    assert_eq!(guest, r#"{"error":"Unauthorized"}"#);
    let guest = ask(app, "POST", "/api/account/delete").await;
    let guest = to_bytes(guest.into_body(), 4096).await.unwrap();
    assert_eq!(guest, r#"{"error":"Unauthorized"}"#);
}

const UPLOADS: [&str; 4] = [
    "/api/upload",
    "/api/upload/video/sign",
    "/api/upload/video/complete",
    "/api/upload/video/transcode",
];

/// Without a setting an upload would fail after the visitor has sent it. Without the photo process only the photos are away.
#[tokio::test]
async fn the_uploads_are_here_with_all_their_settings_or_not_at_all() {
    let with = |missing: &'static str| {
        move |name: &str| match name {
            "ENO_RS_COUNT_BEACONS" => None,
            _ => (name != missing).then(|| uploads_env(name)).flatten(),
        }
    };
    let there = async |var: &dyn Fn(&str) -> Option<String>| {
        let db = database(|_| Some("postgres://eno_rust@127.0.0.1:1/x".to_owned()));
        let app = app(guard(), pilot(var).unwrap(), db.unwrap()).unwrap();
        let mut there = Vec::new();
        for path in UPLOADS {
            there.push(ask(app.clone(), "PROBE", path).await.status() != StatusCode::NOT_FOUND);
        }
        there
    };
    assert_eq!(there(&with("")).await, [true; 4]);
    for missing in [
        "ENO_NEXT_URL",
        "ENO_INTERNAL_SECRET",
        "ENO_RS_FILES_KEY",
        "ADMIN_EMAILS",
        "NEXT_PUBLIC_APP_URL",
        "NEXT_PUBLIC_ENO_EDITION",
        "NEXT_PUBLIC_SUPABASE_URL",
        "NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY",
    ] {
        let error = uploads(with(missing)).err().unwrap();
        assert!(error.contains(missing), "{missing}: {error}");
        assert_eq!(there(&with(missing)).await, [false; 4], "{missing}");
    }
    for photos in ["ENO_PHOTO_HELPER", "ANTHROPIC_API_KEY"] {
        let here = [false, true, true, true];
        assert_eq!(there(&with(photos)).await, here, "{photos}");
    }
    let here = [true, true, true, false];
    assert_eq!(there(&with("FFMPEG_BIN")).await, here);
    let service_key = |name: &str| match name {
        "ENO_RS_FILES_KEY" => Some("sb_secret_x".to_owned()),
        _ => uploads_env(name),
    };
    let error = uploads(service_key).err().unwrap();
    assert!(
        error.contains("ENO_RS_FILES_KEY") && !error.contains("sb_secret"),
        "{error}"
    );
}

const CLASSROOM: [(&str, &str); 13] = [
    ("/api/classroom/avatar/persona-ai", "OPTIONS, POST"),
    ("/api/classroom/avatar/photo", "DELETE, OPTIONS, POST"),
    ("/api/classroom/backgrounds", "GET, HEAD, OPTIONS, POST"),
    ("/api/classroom/backgrounds/probe", "DELETE, OPTIONS"),
    (
        "/api/classroom/backgrounds/probe/image",
        "GET, HEAD, OPTIONS",
    ),
    ("/api/classroom/face", "GET, HEAD, OPTIONS"),
    (
        "/api/classroom/own-voice",
        "DELETE, GET, HEAD, OPTIONS, POST",
    ),
    ("/api/classroom/own-voice/recording", "OPTIONS, POST"),
    ("/api/classroom/own-voice/sample", "GET, HEAD, OPTIONS"),
    ("/api/classroom/own-voice/tutors", "OPTIONS, POST"),
    ("/api/classroom/tutors", "GET, HEAD, OPTIONS, POST"),
    (
        "/api/classroom/tutors/probe",
        "DELETE, GET, HEAD, OPTIONS, PUT",
    ),
    ("/api/classroom/voices/probe/sample", "GET, HEAD, OPTIONS"),
];

/// The addresses of a partner's API key where it writes.
const PARTNER: [(&str, &str); 10] = [
    ("/api/v1/listings", "GET, HEAD, OPTIONS, POST"),
    ("/api/v1/listings/bulk", "GET, HEAD, OPTIONS, POST"),
    ("/api/v1/listings/sync", "GET, HEAD, OPTIONS, POST"),
    ("/api/v1/listings/{id}", "DELETE, GET, HEAD, OPTIONS, PATCH"),
    ("/api/v1/listings/{id}/status", "OPTIONS, POST"),
    ("/api/v1/listings/{id}/confirm", "OPTIONS, POST"),
    ("/api/v1/media", "OPTIONS, POST"),
    ("/api/v1/shop", "GET, HEAD, OPTIONS, PATCH"),
    ("/api/v1/webhooks", "GET, HEAD, OPTIONS, POST"),
    ("/api/v1/webhooks/{id}", "DELETE, OPTIONS"),
];

/// Their GET may work for longer than the 15 s nginx gives a read: `once` in routes.toml, and that asks for a HEAD that does nothing.
const SLOW_GETS: [&str; 2] = [
    "/api/classroom/own-voice",
    "/api/classroom/voices/probe/sample",
];

/// The classroom waits for its switch and every setting.
#[tokio::test]
async fn the_classroom_waits_for_its_switch_and_its_settings() {
    let with = |changed: &'static str, to: Option<&'static str>| {
        move |name: &str| match name {
            _ if name == changed => to.map(str::to_owned),
            "ENO_RS_CLASSROOM" => Some("on".to_owned()),
            _ => uploads_env(name),
        }
    };
    let server = |var: &dyn Fn(&str) -> Option<String>| {
        let db = database(|_| Some("postgres://eno_rust@127.0.0.1:1/x".to_owned()));
        app(guard(), pilot(var).unwrap(), db.unwrap()).unwrap()
    };
    let whole = server(&with("nothing", None));
    for (path, methods) in CLASSROOM {
        let options = ask(whole.clone(), "OPTIONS", path).await;
        assert_eq!(options.status(), 204, "{path}");
        assert_eq!(options.headers()["allow"], methods, "{path}");
        for method in methods.split(", ").filter(|m| *m != "OPTIONS") {
            let nobody = ask(whole.clone(), method, path).await;
            let nothing = method == "HEAD" && SLOW_GETS.contains(&path);
            let status = if nothing { 405 } else { 401 };
            assert_eq!(nobody.status(), status, "{method} {path}");
        }
    }
    for (changed, to) in [
        ("ENO_RS_CLASSROOM", None),
        ("ENO_RS_CLASSROOM", Some("off")),
        ("ENO_RS_CLASSROOM", Some("true")),
        ("ENO_NEXT_URL", None),
        ("ENO_INTERNAL_SECRET", None),
        ("ADMIN_EMAILS", None),
        ("NEXT_PUBLIC_APP_URL", None),
        ("NEXT_PUBLIC_ENO_EDITION", None),
        ("NEXT_PUBLIC_SUPABASE_URL", None),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", None),
    ] {
        match classroom(with(changed, to)) {
            Ok(found) => assert!(found.is_none() && to != Some("true"), "{changed}"),
            Err(error) => assert!(error.contains(changed), "{changed}: {error}"),
        }
        let without = server(&with(changed, to));
        for (path, _) in CLASSROOM {
            let there = ask(without.clone(), "PROBE", path).await;
            assert_eq!(there.status(), 404, "{path} with {changed} = {to:?}");
        }
    }
}

/// Only the upload of a room needs the photo process; the list of the rooms does not.
#[tokio::test]
async fn the_classroom_without_the_photo_process_has_all_but_the_upload() {
    let var = |name: &str| match name {
        "ENO_PHOTO_HELPER" => None,
        "ENO_RS_CLASSROOM" => Some("on".to_owned()),
        _ => uploads_env(name),
    };
    let db = database(|_| Some("postgres://eno_rust@127.0.0.1:1/x".to_owned()));
    let no_photos = app(guard(), pilot(var).unwrap(), db.unwrap()).unwrap();
    for (path, methods) in CLASSROOM {
        let there = ask(no_photos.clone(), "PROBE", path).await;
        assert_eq!(there.status(), 405, "{path}");
        let rooms = path == "/api/classroom/backgrounds";
        let methods = if rooms { "GET, HEAD, OPTIONS" } else { methods };
        assert_eq!(there.headers()["allow"], methods, "{path}");
    }
    let rooms = "/api/classroom/backgrounds";
    let list = ask(no_photos.clone(), "GET", rooms).await;
    assert_eq!(list.status(), 401);
    assert_eq!(ask(no_photos, "POST", rooms).await.status(), 405);
}

/// Without a login for the private files there is no link to a CV or a video, and every other route of a teacher is there.
#[tokio::test]
async fn private_files_are_here_with_their_login_or_not_at_all() {
    let files = [
        "/api/teachers/cv",
        "/api/teachers/video",
        "/api/teachers/me/video",
    ];
    for (key, there) in [
        (Some("private files"), 405),
        (None, 404),
        (Some("sb_secret_x"), 404),
    ] {
        let env = |name: &str| match name {
            "ENO_RS_DATABASE_URL" => Some("postgres://eno_rust@127.0.0.1:1/x".to_owned()),
            "ENO_RS_PRIVATE_FILES_KEY" => key.map(str::to_owned),
            _ => uploads_env(name),
        };
        let app = app(guard(), pilot(env).unwrap(), database(env).unwrap()).unwrap();
        for path in files {
            let answer = ask(app.clone(), "PROBE", path).await;
            assert_eq!(answer.status(), there, "{path}");
        }
        let answer = ask(app, "PROBE", "/api/teachers/contact").await;
        assert_eq!(answer.status(), 405);
    }
}

const JOBS: [&str; 7] = [
    "new-apple",
    "price-stats",
    "school-proof-retention",
    "secondhand-showcase",
    "teacher-draft-retention",
    "video-gc",
    "warm-translations",
];

/// The timers call past nginx, so a job that is here at all could be run. Only the named ones are, and none with half its settings.
#[tokio::test]
async fn a_job_is_here_only_when_it_is_named_and_has_all_its_settings() {
    let env = |jobs: &'static str, missing: &'static str| {
        move |name: &str| match name {
            "ENO_RS_TIMERS" => Some(jobs.to_owned()),
            "CRON_SECRET" if missing != name => Some("word".to_owned()),
            "ENO_RS_FAKE_SERVICES" => Some("http://127.0.0.1:1".to_owned()),
            "NEXT_PUBLIC_SUPABASE_URL" if missing != name => Some("http://127.0.0.1:1".to_owned()),
            _ => (name != missing).then(|| uploads_env(name)).flatten(),
        }
    };
    // No edge secret, as `eno-cron.sh` calls. A 401 is a job that is here.
    let here = async |var: &dyn Fn(&str) -> Option<String>| {
        let db = database(|_| Some("postgres://eno_rust@127.0.0.1:1/x".to_owned()));
        let app = app(guard(), pilot(var).unwrap(), db.unwrap()).unwrap();
        let mut here = Vec::new();
        for job in JOBS {
            for path in [
                format!("/api/cron/{job}"),
                format!("/api/cron/{job}/rehearsal"),
            ] {
                let head = Request::head(&path).header("host", "eno.vn");
                let head = head.body(Body::empty()).unwrap();
                let get = Request::get(&path).header("host", "eno.vn");
                let get = get.header("authorization", "Bearer other");
                let get = get.body(Body::empty()).unwrap();
                let head = app.clone().oneshot(head).await.unwrap().status();
                match app.clone().oneshot(get).await.unwrap().status() {
                    StatusCode::NOT_FOUND => {}
                    status => {
                        assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}");
                        assert_eq!(head, StatusCode::METHOD_NOT_ALLOWED, "{path}");
                        here.push(path);
                    }
                }
            }
        }
        here
    };
    let all = "new-apple,price-stats,school-proof-retention,secondhand-showcase,teacher-draft-retention, video-gc,warm-translations";
    assert_eq!(here(&env(all, "")).await.len(), 14);
    assert!(here(&env("", "")).await.is_empty());
    assert!(here(&uploads_env).await.is_empty());
    let one = ["/api/cron/video-gc", "/api/cron/video-gc/rehearsal"];
    assert_eq!(here(&env("video-gc,", "")).await, one);
    for (jobs, missing) in [
        ("price-stats", "CRON_SECRET"),
        ("price-stats", "NEXT_PUBLIC_ENO_EDITION"),
        ("price-stats", "ENO_NEXT_URL"),
        ("price-stats", "ENO_INTERNAL_SECRET"),
    ] {
        let error = eno_server::timers(env(jobs, missing)).err().unwrap();
        assert!(error.contains(missing), "{missing}: {error}");
        assert!(here(&env(jobs, missing)).await.is_empty(), "{missing}");
    }
    // What one job lacks takes that job away alone, and the reason is there for the log.
    let refused = |var: &dyn Fn(&str) -> Option<String>| eno_server::timers(var).unwrap().1;
    let price_stats = ["/api/cron/price-stats", "/api/cron/price-stats/rehearsal"];
    for (other, missing) in [
        ("video-gc", "ENO_RS_FILES_KEY"),
        ("video-gc", "NEXT_PUBLIC_SUPABASE_URL"),
        ("licence-holds", "licence-holds"),
    ] {
        let both = format!("{other},price-stats").leak();
        assert_eq!(here(&env(both, missing)).await, price_stats, "{missing}");
        let refused = refused(&env(both, missing));
        assert_eq!(refused.len(), 1, "{refused:?}");
        assert!(refused[0].contains(other), "{refused:?}");
        assert!(refused[0].contains(missing), "{refused:?}");
        assert!(here(&env(other, missing)).await.is_empty(), "{missing}");
    }
    assert!(refused(&env(all, "")).is_empty());
    // Two jobs stay with Next.
    let real = |jobs: &'static str| {
        move |name: &str| {
            let var = env(jobs, "")(name);
            var.filter(|_| name != "ENO_RS_FAKE_SERVICES")
        }
    };
    assert_eq!(here(&real(all)).await.len(), 10);
    let stay = refused(&real(all));
    assert_eq!(stay.len(), 2);
    for (job, error) in ["video-gc", "warm-translations"].into_iter().zip(stay) {
        assert!(error.contains(&format!("{job} stays with Next")), "{error}");
        assert!(here(&real(job)).await.is_empty(), "{job}");
    }
    // The files' key is asked for by the one job that has files.
    assert_eq!(here(&env("price-stats", "ENO_RS_FILES_KEY")).await.len(), 2);
}

#[tokio::test]
async fn a_route_that_lacks_what_it_needs_is_not_here() {
    let bare = || app(guard(), ours(), None).unwrap();
    for path in ported() {
        let answer = ask(bare(), "PROBE", path).await;
        let free = [
            "/api/geo",
            "/api/fx",
            "/.well-known/openai-apps-challenge",
            "/robots.txt",
            "/ads.txt",
            "/app-ads.txt",
            "/openapi.json",
            "/api/v1/openapi.json",
            "/api/v1/sandbox/openapi.json",
            "/schemamap.xml",
            "/app",
            "/auth.md",
            "/md/auth",
            "/pricing.md",
            "/md/pricing",
            "/api/native/promo-slides",
            "/webmcp.js",
            "/md/privacy",
            "/md/terms",
            "/md/not-found",
            "/guides/llms.txt",
            "/md/llms-guides",
            "/teach-in-vietnam/llms.txt",
            "/md/llms-teach",
        ];
        let expected = if free.contains(&path) { 405 } else { 404 };
        assert_eq!(answer.status(), expected, "{path}");
    }
}

/// Half a setting of the first launch wave takes its own addresses away and none of the others.
#[tokio::test]
async fn half_a_bridge_stops_only_what_would_use_it() {
    let env = |name: &str| match name {
        "ENO_RS_DATABASE_URL" => Some("postgres://eno_rust@127.0.0.1:1/x".to_owned()),
        "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
        "ENO_NEXT_URL" => Some("http://127.0.0.1:1".to_owned()),
        _ => None,
    };
    let app = app(guard(), pilot(env).unwrap(), database(env).unwrap()).unwrap();
    for (path, status) in [
        ("/.well-known/api-catalog", StatusCode::NOT_FOUND),
        ("/robots.txt", StatusCode::OK),
    ] {
        assert_eq!(
            ask(app.clone(), "GET", path).await.status(),
            status,
            "{path}"
        );
    }
}

/// Next refuses every listing when the list of desks is there and empty. A missing key of the auth server does not stop the others.
#[tokio::test]
async fn without_its_setting_a_public_read_is_not_mounted() {
    let gone = StatusCode::NOT_FOUND;
    let there = StatusCode::METHOD_NOT_ALLOWED;
    for (missing, listings, providers) in [
        ("HIDDEN_DESK_OWNER_EMAILS", gone, there),
        ("NEXT_PUBLIC_SUPABASE_PUBLISHABLE_KEY", there, gone),
        ("", there, there),
    ] {
        let env = |name: &str| match name {
            "ENO_RS_DATABASE_URL" => Some("postgres://eno_rust@127.0.0.1:1/x".to_owned()),
            name if name == missing => Some(String::new()),
            _ => counters_env(name),
        };
        let app = app(guard(), pilot(env).unwrap(), database(env).unwrap()).unwrap();
        for (path, status) in [
            ("/api/category-rails", listings),
            ("/api/home/cards", listings),
            ("/api/recommendations", listings),
            ("/api/search/suggest", listings),
            ("/api/search/resolve", listings),
            ("/api/search/trending", listings),
            ("/api/auth/providers", providers),
            ("/api/v1/status", there),
        ] {
            let answer = ask(app.clone(), "PROBE", path).await;
            assert_eq!(answer.status(), status, "{path} without {missing}");
        }
    }
}

#[test]
fn the_fake_services_can_only_be_on_this_machine() {
    for base in [
        "https://evil.example",
        "http://127.0.0.1:80@evil.example",
        "http://10.0.0.1:80",
        "",
    ] {
        assert!(
            pilot(|name| (name == "ENO_RS_FAKE_SERVICES").then(|| base.to_owned())).is_err(),
            "{base}"
        );
    }
}

const WRITES: [&str; 25] = [
    "/api/auth/email-link",
    "/api/auth/native-session",
    "/api/auth/password",
    "/api/auth/signed-out",
    "/api/auth/verify",
    "/api/ai/classify",
    "/api/ai/concierge",
    "/api/ai/rephrase",
    "/api/ai/visual-search",
    "/api/csp-report",
    "/api/listings/{id}/view",
    "/api/page-speed",
    "/api/page-visits",
    "/api/search/understand",
    "/api/signup-prompt",
    "/api/site-stats",
    "/api/track/view",
    "/api/track/outcome",
    "/api/track/rental-journey",
    "/api/translate",
    "/api/upload",
    "/api/upload/video/sign",
    "/api/upload/video/complete",
    "/api/webmcp",
    "/api/webmcp/used",
];

/// What a signed-in person writes: the methods of the address, one that writes, and what a guest reads.
const OWN_WRITES: [(&str, &str, &str, u16); 59] = [
    ("/api/availability/skip", "OPTIONS, POST", "POST", 401),
    (
        "/api/seller/identity/challenge",
        "OPTIONS, POST",
        "POST",
        401,
    ),
    (
        "/api/seller/identity/documents",
        "OPTIONS, POST",
        "POST",
        401,
    ),
    ("/api/seller/identity/submit", "OPTIONS, POST", "POST", 401),
    (
        "/api/seller/verification",
        "GET, HEAD, OPTIONS, POST",
        "POST",
        401,
    ),
    (
        "/api/seller/verification/documents",
        "OPTIONS, POST",
        "POST",
        401,
    ),
    ("/api/profile/account-type", "OPTIONS, POST", "POST", 401),
    ("/api/account/delete", "OPTIONS, POST", "POST", 401),
    ("/api/listings/{id}/status", "OPTIONS, POST", "POST", 401),
    ("/api/listings/{id}/sold", "OPTIONS, POST", "POST", 401),
    ("/api/listings/{id}", "DELETE, OPTIONS", "DELETE", 401),
    (
        "/api/saved-listings",
        "GET, HEAD, OPTIONS, POST",
        "POST",
        401,
    ),
    (
        "/api/saved-listings/price-alerts",
        "GET, HEAD, OPTIONS, POST",
        "POST",
        401,
    ),
    (
        "/api/notifications",
        "DELETE, GET, HEAD, OPTIONS",
        "DELETE",
        401,
    ),
    ("/api/notifications/{id}", "DELETE, OPTIONS", "DELETE", 401),
    ("/api/notifications/read", "OPTIONS, POST", "POST", 401),
    // A guest may send one: the limit refuses, because there is no database.
    ("/api/feedback", "OPTIONS, POST", "POST", 429),
    ("/api/business-intake", "OPTIONS, POST", "POST", 429),
    ("/api/consent", "OPTIONS, POST", "POST", 204),
    (
        "/api/conversations/{id}/typing",
        "OPTIONS, POST",
        "POST",
        401,
    ),
    (
        "/api/conversations/{id}",
        "DELETE, GET, HEAD, OPTIONS",
        "DELETE",
        401,
    ),
    (
        "/api/conversations",
        "GET, HEAD, OPTIONS, POST",
        "POST",
        401,
    ),
    (
        "/api/conversations/{id}/messages/{mid}",
        "DELETE, OPTIONS",
        "DELETE",
        401,
    ),
    (
        "/api/conversations/{id}/offer",
        "OPTIONS, POST",
        "POST",
        401,
    ),
    ("/api/report", "OPTIONS, POST", "POST", 401),
    (
        "/api/conversations/{id}/messages",
        "OPTIONS, POST",
        "POST",
        401,
    ),
    ("/api/messages/{id}/reactions", "OPTIONS, POST", "POST", 401),
    ("/api/reports/{id}/supplement", "OPTIONS, POST", "POST", 401),
    ("/api/report/appeal", "OPTIONS, POST", "POST", 401),
    (
        "/api/schools/suggest",
        "GET, HEAD, OPTIONS, POST",
        "POST",
        401,
    ),
    ("/api/handle", "OPTIONS, POST", "POST", 401),
    ("/api/profile", "OPTIONS, PATCH", "PATCH", 401),
    ("/api/seller", "OPTIONS, PATCH", "PATCH", 401),
    ("/api/disputes/{id}/messages", "OPTIONS, POST", "POST", 401),
    ("/api/disputes/{id}/withdraw", "OPTIONS, POST", "POST", 401),
    (
        "/api/schools/{id}/review",
        "DELETE, GET, HEAD, OPTIONS, POST",
        "DELETE",
        401,
    ),
    ("/api/schools/{id}/vote", "OPTIONS, POST", "POST", 401),
    ("/api/schools/{id}/complaint", "OPTIONS, POST", "POST", 401),
    (
        "/api/schools/reviews/{id}/vote",
        "OPTIONS, POST",
        "POST",
        401,
    ),
    (
        "/api/schools/reviews/{id}/report",
        "OPTIONS, POST",
        "POST",
        401,
    ),
    (
        "/api/teachers/me/check-in",
        "GET, HEAD, OPTIONS, POST",
        "POST",
        401,
    ),
    (
        "/api/teachers/me/job-dms",
        "GET, HEAD, OPTIONS, POST",
        "POST",
        401,
    ),
    (
        "/api/teachers/me/draft",
        "DELETE, GET, HEAD, OPTIONS, PUT",
        "PUT",
        401,
    ),
    (
        "/api/saved-searches",
        "GET, HEAD, OPTIONS, POST",
        "POST",
        401,
    ),
    (
        "/api/saved-searches/{id}",
        "DELETE, OPTIONS, PATCH",
        "PATCH",
        401,
    ),
    (
        "/api/profile/digest-prefs",
        "GET, HEAD, OPTIONS, POST",
        "POST",
        401,
    ),
    (
        "/api/profile/reminder-prefs",
        "GET, HEAD, OPTIONS, POST",
        "POST",
        401,
    ),
    ("/api/profile/locale", "OPTIONS, POST", "POST", 401),
    ("/api/push/subscribe", "OPTIONS, POST", "POST", 401),
    ("/api/push/unsubscribe", "OPTIONS, POST", "POST", 401),
    ("/api/push/subscription", "OPTIONS, POST", "POST", 401),
    ("/api/push/native-subscribe", "OPTIONS, POST", "POST", 401),
    ("/api/push/native-unsubscribe", "OPTIONS, POST", "POST", 401),
    ("/api/calls/{id}/accept", "OPTIONS, POST", "POST", 401),
    ("/api/calls/{id}/decline", "OPTIONS, POST", "POST", 401),
    ("/api/calls/{id}/end", "OPTIONS, POST", "POST", 401),
    ("/api/calls/{id}/heartbeat", "OPTIONS, POST", "POST", 401),
    ("/api/calls/{id}/signal", "OPTIONS, POST", "POST", 401),
    ("/api/calls/{id}/telemetry", "OPTIONS, POST", "POST", 401),
];

/// Another website is refused before the route runs, and a guest before anything is written.
#[tokio::test]
async fn an_own_write_is_guarded_and_refuses_a_guest() {
    let app = everything();
    for (path, allow, method, guest) in OWN_WRITES {
        for asked in ["OPTIONS", "PROBE"] {
            let answer = ask(app.clone(), asked, path).await;
            assert_eq!(answer.headers()["allow"], allow, "{asked} {path}");
        }
        let foreign = Request::builder().method(method).uri(path);
        let foreign = foreign
            .header("host", "eno.vn")
            .header("x-eno-edge", SECRET)
            .header("origin", "https://probe.invalid")
            .body(Body::empty());
        let answer = app.clone().oneshot(foreign.unwrap()).await.unwrap();
        assert_eq!(answer.status(), StatusCode::FORBIDDEN, "{path}");
        let answer = ask(app.clone(), method, path).await;
        assert_eq!(answer.status(), guest, "{path}");
        assert_eq!(answer.headers()["cache-control"], "private, no-store");
    }
}

/// What Next adds to a route handler, as read from the running TypeScript server.
#[tokio::test]
async fn a_ported_route_answers_methods_and_compression_as_next_does() {
    const VARY: &str =
        "rsc, next-router-state-tree, next-router-prefetch, next-router-segment-prefetch";
    let app = everything();
    for path in ported() {
        let own = OWN_WRITES.iter().any(|(own, ..)| *own == path);
        if own || WRITES.contains(&path) || steps().any(|step| step == path) {
            continue;
        }
        // A test of its own.
        if path.starts_with("/api/ucp/checkout-sessions") {
            continue;
        }
        // Reads the terms, and counts a search that was sent off.
        if path == "/api/search/trending" {
            for method in ["OPTIONS", "PROBE"] {
                let answer = ask(app.clone(), method, path).await;
                let allow = "GET, HEAD, OPTIONS, POST";
                assert_eq!(answer.headers()["allow"], allow, "{method}");
            }
            let sent = ask(app.clone(), "POST", path).await;
            assert_eq!(sent.status(), StatusCode::NO_CONTENT);
            let foreign = Request::post(path)
                .header("host", "eno.vn")
                .header("origin", "https://probe.invalid")
                .body(Body::empty());
            let refused = app.clone().oneshot(foreign.unwrap()).await.unwrap();
            assert_eq!(refused.status(), StatusCode::FORBIDDEN);
            continue;
        }
        // Sends a clip off, and tells what became of it: both to the one who uploaded it.
        if path == "/api/upload/video/transcode" {
            for method in ["OPTIONS", "PROBE"] {
                let answer = ask(app.clone(), method, path).await;
                let allow = "GET, HEAD, OPTIONS, POST";
                assert_eq!(answer.headers()["allow"], allow, "{method}");
            }
            for method in ["GET", "POST"] {
                let guest = ask(app.clone(), method, path).await;
                assert_eq!(guest.status(), StatusCode::UNAUTHORIZED, "{method}");
                let body = to_bytes(guest.into_body(), 4096).await.unwrap();
                assert_eq!(body, r#"{"error":"auth_required"}"#, "{method}");
            }
            let foreign = Request::post(path)
                .header("host", "eno.vn")
                .header("x-eno-edge", SECRET)
                .header("origin", "https://probe.invalid")
                .body(Body::empty());
            let refused = app.clone().oneshot(foreign.unwrap()).await.unwrap();
            assert_eq!(refused.status(), StatusCode::FORBIDDEN);
            continue;
        }
        // The root of the partner API gives every other method a 404 of its own.
        if path == "/api/v1" {
            let probe = ask(app.clone(), "PROBE", path).await;
            let allow = "DELETE, GET, HEAD, OPTIONS, PATCH, POST, PUT";
            assert_eq!(probe.status(), StatusCode::METHOD_NOT_ALLOWED);
            assert_eq!(probe.headers()["allow"], allow);
            let post = ask(app.clone(), "POST", path).await;
            assert_eq!(post.status(), StatusCode::NOT_FOUND);
            continue;
        }
        // What a key writes too: tests/partner_writes.rs has the methods of each.
        if let Some((_, methods)) = PARTNER.iter().find(|(own, _)| *own == path) {
            for asked in ["OPTIONS", "PROBE"] {
                let answer = ask(app.clone(), asked, path).await;
                assert_eq!(answer.headers()["allow"], methods, "{asked} {path}");
            }
            for method in methods.split(", ").filter(|m| *m != "OPTIONS") {
                let nobody = ask(app.clone(), method, path).await;
                let handed_on = nobody.headers().contains_key("x-accel-redirect");
                assert!(nobody.status() == 401 || handed_on, "{method} {path}");
            }
            continue;
        }
        // One handler for every method: what a sample shop may do is in its own answers.
        if path.starts_with("/api/v1/sandbox") && !path.ends_with("openapi.json") {
            for asked in ["OPTIONS", "PROBE"] {
                let answer = ask(app.clone(), asked, path).await;
                let methods = "DELETE, GET, HEAD, OPTIONS, PATCH, POST, PUT";
                assert_eq!(answer.headers()["allow"], methods, "{asked} {path}");
            }
            continue;
        }
        // Each of its addresses has other methods beside the reading one.
        if let Some((_, methods)) = CLASSROOM
            .iter()
            .find(|(own, _)| *own == path.replace("{id}", "probe"))
        {
            let probe = ask(app.clone(), "PROBE", path).await;
            assert_eq!(probe.status(), StatusCode::METHOD_NOT_ALLOWED, "{path}");
            assert_eq!(probe.headers()["allow"], methods, "{path}");
            assert_eq!(probe.headers()["vary"], VARY, "{path}");
            let nobody = ask(app.clone(), "GET", path).await;
            let read = if methods.contains("GET") { 401 } else { 405 };
            assert_eq!(nobody.status(), read, "{path}");
            continue;
        }
        let options = ask(app.clone(), "OPTIONS", path).await;
        // The Markdown of a 404 is what every method of it gets, OPTIONS too.
        if path == "/md/not-found" {
            assert_eq!(options.status(), StatusCode::NOT_FOUND);
            continue;
        }
        assert_eq!(options.status(), StatusCode::NO_CONTENT, "{path}");
        // Any website may ask, by POST too.
        if path == "/ask" || path == "/api/agent-search" {
            let headers = options.headers();
            assert_eq!(
                headers["access-control-allow-methods"],
                "GET, POST, OPTIONS"
            );
            assert_eq!(headers["access-control-allow-origin"], "*");
            continue;
        }
        let mcp = path.starts_with("/api/mcp")
            && !path.contains("server-card")
            && !path.contains("/clients/");
        // Some answer OPTIONS themselves.
        let (name, methods) = if path.ends_with("api-catalog") {
            ("access-control-allow-methods", "GET, HEAD, OPTIONS")
        } else if path.contains("server-card") || path.ends_with("mcp.json") {
            ("access-control-allow-methods", "GET, OPTIONS")
        } else if mcp {
            ("access-control-allow-methods", "POST, OPTIONS")
        } else {
            ("allow", "GET, HEAD, OPTIONS")
        };
        assert_eq!(options.headers()[name], methods, "{path}");
        assert_eq!(options.headers()["vary"], VARY, "{path}");
        let probe = ask(app.clone(), "PROBE", path).await;
        assert_eq!(probe.status(), StatusCode::METHOD_NOT_ALLOWED, "{path}");
        let allow = if mcp {
            "GET, HEAD, OPTIONS, POST"
        } else {
            "GET, HEAD, OPTIONS"
        };
        assert_eq!(probe.headers()["allow"], allow, "{path}");
        for method in ["POST", "PUT", "PATCH", "DELETE"] {
            if mcp && method == "POST" {
                continue;
            }
            let refused = ask(app.clone(), method, path).await;
            assert_eq!(refused.status(), StatusCode::METHOD_NOT_ALLOWED, "{path}");
            assert!(!refused.headers().contains_key("allow"), "{method} {path}");
            assert_eq!(refused.headers()["vary"], VARY, "{path}");
        }
    }
    let get = async |method: &str, accept: &str| {
        let request = Request::builder().method(method).uri("/api/geo");
        let request = request
            .header("x-eno-edge", SECRET)
            .header("accept-encoding", accept)
            .header("host", "eno.vn");
        let answer = app.clone().oneshot(request.body(Body::empty()).unwrap());
        let answer = answer.await.unwrap();
        assert_eq!(answer.headers()["vary"], format!("{VARY}, Accept-Encoding"));
        let packed = answer.headers().contains_key("content-encoding");
        let body = to_bytes(answer.into_body(), 99_999).await.unwrap();
        (packed, body)
    };
    let (packed, plain) = get("GET", "br, identity").await;
    assert!(!packed && plain.starts_with(b"{\"provinces\""));
    assert!(!get("GET", "gzip;q=0").await.0);
    let (packed, small) = get("GET", "br, gzip;q=0.8").await;
    assert!(packed && small.starts_with(b"\x1f\x8b") && small.len() < plain.len());
    assert!(!get("HEAD", "gzip").await.0);
}

/// infra/vn-node/rs/eno-route.sh asks this way whether a route is here before it sends anyone to it.
#[tokio::test]
async fn a_method_nobody_uses_tells_a_known_path_from_an_unknown_one() {
    let probe = async |path: &str| {
        let request = Request::builder().method("PROBE").uri(path);
        let request = request
            .header("host", "eno.vn")
            .header("x-eno-edge", SECRET);
        let request = request.body(Body::empty()).unwrap();
        app(guard(), ours(), None)
            .unwrap()
            .oneshot(request)
            .await
            .unwrap()
    };
    let known = probe("/api/rs/healthz").await;
    assert_eq!(known.status(), StatusCode::METHOD_NOT_ALLOWED);
    assert_eq!(known.headers()["allow"], "GET,HEAD");
    assert_eq!(probe("/api/rs/nope").await.status(), StatusCode::NOT_FOUND);
}

/// Port 1 answers nobody.
#[tokio::test]
async fn a_configured_database_that_is_away_makes_the_slot_unready_and_nothing_else() {
    let db = database(|_| Some("postgres://eno_rust@127.0.0.1:1/x".to_owned())).unwrap();
    assert!(db.is_some());
    let app = app(guard(), ours(), db).unwrap();
    let ask = async |path: &str| {
        let request = Request::get(path).body(Body::empty()).unwrap();
        let res = app.clone().oneshot(request).await.unwrap();
        let status = res.status();
        let body = to_bytes(res.into_body(), 4096).await.unwrap();
        (status, String::from_utf8(body.to_vec()).unwrap())
    };
    let (status, body) = ask("/readyz").await;
    assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE);
    assert!(body.ends_with(r#""failing":["database"]}"#), "{body}");
    assert_eq!(ask("/healthz").await.0, StatusCode::OK);
}

#[tokio::test]
async fn a_wrong_database_setting_stops_the_start_and_shows_no_password() {
    assert!(database(|_| None).unwrap().is_none());
    for url in ["", "nonsense", "postgres://u:hunter2@db.example.com/x"] {
        let error = database(|_| Some(url.to_owned())).unwrap_err();
        assert!(error.starts_with("ENO_RS_DATABASE_URL"), "{error}");
        assert!(!error.contains("hunter2"), "{error}");
    }
}

/// A catalogue without its password: what Next sends, whether the caller takes gzip or not.
#[tokio::test]
async fn the_refusal_of_a_feed_has_the_headers_of_next() {
    let env = |name: &str| match name {
        "ENO_RS_DATABASE_URL" => Some("postgres://eno_rust@127.0.0.1:1/x".to_owned()),
        "NEXT_PUBLIC_ENO_EDITION" => Some("marketplace".to_owned()),
        "FEED_USER" | "FEED_PASSWORD" => Some("feed".to_owned()),
        _ => None,
    };
    let app = app(guard(), pilot(env).unwrap(), database(env).unwrap()).unwrap();
    for coding in ["identity", "gzip, br"] {
        let request = Request::get("/api/feeds/google-shopping")
            .header("host", "eno.vn")
            .header("x-eno-edge", SECRET)
            .header("accept-encoding", coding)
            .body(Body::empty());
        let answer = app.clone().oneshot(request.unwrap()).await.unwrap();
        assert_eq!(answer.status(), StatusCode::UNAUTHORIZED);
        let headers = answer.headers();
        let vary: Vec<_> = headers.get_all("vary").iter().collect();
        let vary: Vec<_> = vary.iter().map(|value| value.to_str().unwrap()).collect();
        assert_eq!(
            vary.join(", "),
            "rsc, next-router-state-tree, next-router-prefetch, next-router-segment-prefetch, Authorization"
        );
        let asks = r#"Basic realm="eno-feeds", charset="UTF-8""#;
        assert_eq!(headers["www-authenticate"], asks);
        assert_eq!(headers["cache-control"], "no-store");
        for name in ["content-type", "content-encoding"] {
            assert!(!headers.contains_key(name), "{name}");
        }
    }
}
