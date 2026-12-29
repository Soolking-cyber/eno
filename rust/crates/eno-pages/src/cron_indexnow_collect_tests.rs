//! The collector over the three reads, against what the TypeScript did with the same answers (`oracle/collect.test.ts`);
//! and over the site's own reads on rows (needs a throwaway database).

use eno_base::lang_pinned::{VI_PILOT, folder_of};
use serde_json::{Value, json};

use super::*;

// Only the fixture reader is used here.
#[allow(dead_code)]
#[path = "cron_indexnow_stand_in.rs"]
mod stand_in;
use stand_in::cases;

struct Recorded(Value);

fn read(answer: &Value) -> Result<&Value, String> {
    answer["throws"]
        .as_str()
        .map_or(Ok(answer), |message| Err(message.to_owned()))
}

fn texts(list: &Value) -> Vec<String> {
    let list = list.as_array().unwrap();
    list.iter()
        .map(|v| v.as_str().unwrap().to_owned())
        .collect()
}

impl Sources for Recorded {
    async fn index(&self) -> Result<Vec<String>, String> {
        read(&self.0["index"]).map(texts)
    }

    async fn pages(&self) -> Result<PagesSitemap, String> {
        let pages = read(&self.0["pages"])?;
        Ok(PagesSitemap {
            xml: pages["xml"].as_str().unwrap().to_owned(),
            frozen: texts(&pages["frozen"]),
            entries: texts(&pages["entries"]),
        })
    }

    async fn listings(&self, k: u32) -> Result<Vec<String>, String> {
        let child = read(&self.0["children"][format!("listings-{k}.xml")])?;
        Ok(vec![child["body"].as_str().unwrap().to_owned()])
    }
}

fn lists(which: &str) -> ViPilot {
    let mut lists = VI_PILOT.clone();
    match which {
        "part" => {
            lists.indexed_folders = lists.folders.clone();
            lists
                .indexed_folders
                .retain(|l| ["ru", "ar", "fr"].contains(&folder_of(*l)));
        }
        "none" => lists.indexed_folders = lists.folders.clone(),
        _ => {}
    }
    lists
}

#[tokio::test]
async fn as_typescript_collects() {
    let all = cases(include_bytes!(
        "../tests/fixtures/cron-indexnow-collect.jsonl.gz"
    ));
    assert_eq!(all.len(), 300);
    for (i, case) in all.into_iter().enumerate() {
        let want = case["out"].clone();
        let which = lists(case["lists"].as_str().unwrap());
        let got = collect_sitemaps(&Recorded(case), "https://eno.vn", &which).await;
        let got = match got {
            Ok(got) => {
                let urls: Vec<(&String, &String)> = got.urls.iter().collect();
                json!({ "urls": urls, "frozen": got.frozen, "children": got.children })
            }
            Err(error) => json!({ "err": error.to_string() }),
        };
        assert_eq!(got, want, "case {i}");
    }
}

/// The rows of the pages.xml unit's recording, through the site's own reads. `CRON_INDEXNOW_WHOLE_DB` is a database of
/// `fleetdb`. The listing files read the desks from the process environment, so it needs `NEXT_PUBLIC_ENO_EDITION` and
/// `HIDDEN_DESK_OWNER_EMAILS` there too, as the server has them. With `CRON_INDEXNOW_TS`, the file `oracle/whole.test.ts` wrote from the same rows, every URL is compared.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_site_read_from_rows() {
    use std::io::Read;

    use eno_bridge::Bridge;
    use eno_core::cx::Config;
    use eno_db::{
        Db, DbConfig, RoleCheck,
        sqlx::{self, AssertSqlSafe, Connection, PgConnection},
    };
    use eno_fetch::Fetch;

    let url = std::env::var("CRON_INDEXNOW_WHOLE_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let mut rows = PgConnection::connect(&url).await.unwrap();
    let mut text = String::new();
    flate2::read::GzDecoder::new(
        &include_bytes!("../tests/fixtures/shared-pages-xml-whole.json.gz")[..],
    )
    .read_to_string(&mut text)
    .unwrap();
    let recorded: Value = serde_json::from_str(&text).unwrap();
    // Parents first.
    let tables = [
        "Category",
        "Profile",
        "Brand",
        "Seller",
        "Handle",
        "ForumCommunity",
        "ForumPost",
        "Listing",
        "PriceChange",
        "School",
        "SchoolAwardYear",
        "SchoolAward",
        "Translation",
    ];
    let all = tables.map(|t| format!("\"{t}\"")).join(", ");
    sqlx::query(AssertSqlSafe(format!("TRUNCATE {all} CASCADE")))
        .execute(&mut rows)
        .await
        .unwrap();
    for t in tables {
        let sql = format!(
            r#"INSERT INTO "{t}" SELECT * FROM json_populate_recordset(NULL::"{t}", $1::text::json)"#
        );
        sqlx::query(AssertSqlSafe(sql))
            .bind(recorded["tables"][t].to_string())
            .execute(&mut rows)
            .await
            .unwrap();
    }
    let settings = [
        ("NEXT_PUBLIC_APP_URL", "https://eno.vn"),
        ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
        ("HIDDEN_DESK_OWNER_EMAILS", "support@eno.forum"),
    ];
    let cx = Cx {
        db,
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"b".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(Config::new(
            settings.map(|(k, v)| (k.to_owned(), v.to_owned())),
        )),
    };
    let got = collect_sitemaps(&SiteSources::new(cx), "https://eno.vn", &VI_PILOT)
        .await
        .unwrap();
    let paths: Vec<&str> = got.children.iter().map(|c| c.path.as_str()).collect();
    assert_eq!(paths, ["/sitemaps/pages.xml", "/sitemaps/listings-0.xml"]);
    assert!(got.frozen.is_empty());
    // Each language of a listing is an address of its own: left out here, the job would tell Bing that all of them are gone.
    let of = |folder: &str| {
        let start = format!("https://eno.vn{folder}/listings/");
        got.urls.keys().filter(|u| u.starts_with(&start)).count()
    };
    assert_eq!([of(""), of("/vi"), of("/ko")], [333, 40, 79]);

    let Ok(file) = std::env::var("CRON_INDEXNOW_TS") else {
        return;
    };
    let want: Value = serde_json::from_str(&std::fs::read_to_string(file).unwrap()).unwrap();
    // The rent snapshot takes its time from the clock of its run.
    let rent = got.urls["https://eno.vn/hcmc-rent-index"].clone();
    let mut ours: Vec<(String, String)> = got
        .urls
        .into_iter()
        .map(|(u, m)| (u, if m == rent { "RENT".to_owned() } else { m }))
        .collect();
    ours.sort();
    let mut theirs: Vec<(String, String)> = serde_json::from_value(want["urls"].clone()).unwrap();
    theirs.sort();
    let missing: Vec<_> = theirs
        .iter()
        .filter(|e| !ours.contains(e))
        .take(8)
        .collect();
    let more: Vec<_> = ours
        .iter()
        .filter(|e| !theirs.contains(e))
        .take(8)
        .collect();
    assert!(
        missing.is_empty() && more.is_empty(),
        "only TypeScript: {missing:?}; only here: {more:?}"
    );
    assert_eq!(json!(got.children), want["children"]);
    println!("compared {} URLs with the TypeScript's", ours.len());
}
