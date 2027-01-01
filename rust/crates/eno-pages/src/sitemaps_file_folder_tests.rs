#![allow(clippy::unwrap_used, clippy::panic, clippy::print_stdout)]

use std::io::Read as _;

use std::sync::Arc;

use eno_base::edition::EditionConfig;
use eno_base::lang_pinned::{VI_PILOT, folder_path_tag};
use eno_bridge::Bridge;
use eno_core::cx::{Config, Cx};
use eno_core::district_slug::DistrictDirectory;
use eno_core::edition_scope::EditionScope;
use eno_db::sqlx::{self, AssertSqlSafe, Connection as _, PgConnection};
use eno_db::{Db, DbConfig, DbTime, RoleCheck};
use eno_fetch::Fetch;
use eno_listings::hcmc_rent_index_load_rent_index::{RentIndexLoader, RentIndexLookup, StaleMode};
use eno_listings::model_pages::ModelPages;
use serde_json::Value;

use super::*;
use crate::sitemap_xml_build::{RootForm, build_root_sitemap};
use crate::sitemaps_file_build::listing_entries;
use crate::sitemaps_pages_xml_build::{PagesSitemapDeps, RentIndexMode, build_pages_sitemap};

/// What the TypeScript answered (`w/shared-app_sitemaps_file_-1/oracle/pure.ts`).
pub(crate) const RECORDED: &str =
    include_str!("../tests/fixtures/shared-app_sitemaps_file_-1.jsonl");

fn folder(code: &str) -> FolderLang {
    live_folder_of(code, &VI_PILOT).unwrap()
}

fn by(codes: &[&str]) -> Vec<FolderLang> {
    let named: Vec<FolderLang> = codes.iter().map(|c| folder(c)).collect();
    let live = VI_PILOT.folders.iter().copied();
    live.filter(|l| named.contains(l)).collect()
}

/// The lists of the recording, by name.
fn lists(name: &str) -> ViPilot {
    let mut lists = VI_PILOT.clone();
    match name {
        "real" => {}
        "none" => {
            lists.folders.clear();
            lists.indexed_folders.clear();
        }
        "two" => {
            lists.folders = by(&["ko", "zh-hans"]);
            lists.indexed_folders = by(&["zh-hans"]);
            lists.folder_missing.clear();
        }
        "unindexed" => {
            lists.indexed_folders.clear();
            lists.folder_missing.clear();
        }
        "all" => lists.indexed_folders = lists.folders.clone(),
        "missing" => {
            lists.folder_missing = [
                (
                    folder("tr"),
                    ["/c/rentals".to_owned(), folder_path_tag("/help/buying")]
                        .into_iter()
                        .collect(),
                ),
                (folder("ko"), ["/about".to_owned()].into_iter().collect()),
            ]
            .into_iter()
            .collect();
        }
        other => panic!("{other}"),
    }
    lists
}

fn strings(v: &Value) -> Vec<String> {
    serde_json::from_value(v.clone()).unwrap()
}

/// The numbers of `lists` and `filter` cases that agreed.
fn check(recorded: &str) -> (usize, usize) {
    let (mut named, mut filtered) = (0, 0);
    for line in recorded.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let kind = case["kind"].as_str().unwrap();
        if kind == "lists" {
            let lists = lists(case["name"].as_str().unwrap());
            let only: Vec<&str> = bing_only_folders(&lists)
                .into_iter()
                .map(folder_of)
                .collect();
            assert_eq!(only, strings(&case["only"]), "{line}");
            for pair in case["files"].as_array().unwrap() {
                let file = pair[0].as_str().unwrap();
                let got = folder_sitemap_file(file, &lists).map(folder_of);
                assert_eq!(got, pair[1].as_str(), "{} {file:?}", case["name"]);
            }
            named += 1;
        } else if kind == "filter" {
            let lists = lists(case["name"].as_str().unwrap());
            let origin = case["origin"].as_str().unwrap();
            let entries = strings(&case["entries"]);
            let folder = folder(case["folder"].as_str().unwrap());
            let got = folder_sitemap_entries(&entries, folder, origin, &lists).ok();
            let want = case["kept"].as_array().map(|at| {
                at.iter()
                    .map(|i| entries[usize::try_from(i.as_u64().unwrap()).unwrap()].clone())
                    .collect::<Vec<_>>()
            });
            assert_eq!(got, want, "{line}");
            let few = &entries[..5.min(entries.len())];
            let got = bing_folder_entries(few, origin, &lists).ok();
            let want = (!case["bing"].is_null()).then(|| strings(&case["bing"]));
            assert_eq!(got, want, "{line}");
            filtered += 1;
        }
    }
    (named, filtered)
}

#[test]
fn filters_as_typescript() {
    assert_eq!(check(RECORDED), (6, 22));
}

/// `SITEMAPS_FILE_FULL` = `oracle/full/pure.jsonl.gz`.
#[test]
#[ignore = "needs the full recording"]
fn filters_as_typescript_in_full() {
    let path = std::env::var("SITEMAPS_FILE_FULL").unwrap();
    let mut text = String::new();
    flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap())
        .read_to_string(&mut text)
        .unwrap();
    assert_eq!(check(&text), (6, 4000));
}

/// The files with an address for each language of a listing; the last is the listings of Bing's file while only five folders are open.
const WITH_LISTINGS: [&str; 3] = ["listings-0.xml", "sitemap.xml", "bing listings"];

fn unzip(bytes: &[u8]) -> String {
    let mut text = String::new();
    flate2::read::GzDecoder::new(bytes)
        .read_to_string(&mut text)
        .unwrap();
    text
}

/// The number of pages in a file, and a hash of its lines in the order of their bytes (rows alike come in any order from Postgres).
fn told(xml: &str) -> (usize, String) {
    let mut lines: Vec<&str> = xml.split('\n').collect();
    lines.sort_unstable();
    let hash = lines
        .join("\n")
        .bytes()
        .fold(0xcbf2_9ce4_8422_2325_u64, |h, byte| {
            (h ^ u64::from(byte)).wrapping_mul(0x0100_0000_01b3)
        });
    (xml.matches("<url>").count(), format!("{hash:x}"))
}

/// The rows and the whole `pages.xml` of the pages.xml unit's recording, and what `oracle/whole.ts` made of it: each folder, then Bing's.
fn whole() -> (Value, Vec<(String, usize, String)>) {
    let recorded = include_bytes!("../tests/fixtures/shared-pages-xml-whole.json.gz");
    let files = include_str!("../tests/fixtures/shared-app_sitemaps_file_-1-whole.jsonl").lines();
    let files = files.map(|line| {
        let file: Value = serde_json::from_str(line).unwrap();
        (
            file["file"].as_str().unwrap().to_owned(),
            usize::try_from(file["urls"].as_u64().unwrap()).unwrap(),
            file["sorted"].as_str().unwrap().to_owned(),
        )
    });
    let files: Vec<_> = files.collect();
    assert_eq!(files.len(), VI_PILOT.folders.len() + 4);
    // All folders are open to Google, so nothing is left for Bing's file.
    let few = files.iter().filter(|(_, urls, _)| *urls < 100);
    assert_eq!(
        few.map(|f| f.0.as_str()).collect::<Vec<_>>(),
        [BING_FOLDERS_FILE]
    );
    (serde_json::from_str(&unzip(recorded)).unwrap(), files)
}

#[test]
fn the_files_cut_from_a_whole_pages_xml() {
    let (recorded, files) = whole();
    let xml = recorded["xml"].as_str().unwrap();
    let entries: Vec<String> = xml
        .split_inclusive('\n')
        .filter(|line| line.starts_with("  <url>"))
        .map(str::to_owned)
        .collect();
    for (file, urls, hash) in files {
        if WITH_LISTINGS.contains(&&*file) {
            continue;
        }
        let kept = if file == BING_FOLDERS_FILE {
            bing_folder_entries(&entries, "https://eno.vn", &VI_PILOT)
        } else {
            folder_sitemap_entries(&entries, folder(&file), "https://eno.vn", &VI_PILOT)
        };
        let got = told(&urlset_xml(&kept.unwrap(), &file));
        assert_eq!(got, (urls, hash), "{file}");
    }
}

/// The rows of these recordings, one after the other, and no others.
async fn fill(url: &str, recordings: &[&Value]) {
    // `Db` takes reads only outside a transaction.
    let mut rows = PgConnection::connect(url).await.unwrap();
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
        "PartnerPurchaseLink",
        "TeacherProfile",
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
    for (tables_of, t) in recordings
        .iter()
        .flat_map(|recording| tables.map(|t| (*recording, t)))
    {
        // A recording names the tables it has rows of.
        let Some(recorded) = tables_of.get(t) else {
            continue;
        };
        let sql = format!(
            r#"INSERT INTO "{t}" SELECT * FROM json_populate_recordset(NULL::"{t}", $1::text::json)"#
        );
        sqlx::query(AssertSqlSafe(sql))
            .bind(recorded.to_string())
            .execute(&mut rows)
            .await
            .unwrap();
    }
}

fn marketplace(db: Db) -> (Cx, EditionConfig) {
    let config = Config::new(
        [
            ("NEXT_PUBLIC_APP_URL", "https://eno.vn"),
            ("NEXT_PUBLIC_ENO_EDITION", "marketplace"),
            ("HIDDEN_DESK_OWNER_EMAILS", "support@eno.forum"),
        ]
        .map(|(k, v)| (k.to_owned(), v.to_owned())),
    );
    let edition = EditionConfig::from_env(|name| config.get(name).map(str::to_owned)).unwrap();
    let cx = Cx {
        db,
        fetch: Fetch::public().unwrap(),
        bridge: Bridge::new("http://127.0.0.1:1", &"b".repeat(32)).unwrap(),
        storage: None,
        config: Arc::new(config),
    };
    (cx, edition)
}

/// `oracle/more.ts`: a coffee price that changed, teachers whom search may and may not list, and new iPhones whose shop link was and was
/// not confirmed in time, over the rows of the whole recording. `SITEMAPS_FILE_WHOLE_DB` as below.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn prices_teachers_and_new_phones_as_typescript() {
    let url = std::env::var("SITEMAPS_FILE_WHOLE_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let (recorded, _) = whole();
    let more = include_bytes!("../tests/fixtures/sitemaps-more-rows.json.gz");
    let more: Value = serde_json::from_str(&unzip(more)).unwrap();
    fill(&url, &[&recorded["tables"], &more["tables"]]).await;
    let (cx, edition) = marketplace(db.clone());
    let scope = EditionScope::new(db.clone(), &edition);
    let rent_index = RentIndexLoader::new(db.clone(), Arc::new(scope.clone()));
    let deps = PagesSitemapDeps {
        cx: &cx,
        scope: &scope,
        rent_index: &rent_index,
        model_pages: &ModelPages::new(db.clone(), scope.clone()),
        districts: &DistrictDirectory::new(db.clone(), scope.clone()),
        now: DbTime::from_millis(recorded["now"].as_i64().unwrap()).unwrap(),
    };
    let pages = build_pages_sitemap(&deps, RentIndexMode::Require).await;
    let listings = listing_entries(&db, &scope, "https://eno.vn", 0, &VI_PILOT).await;
    let listings = urlset_xml(&listings.unwrap(), "listings-0.xml");
    for (ours, theirs) in [(pages.unwrap().xml, "pages"), (listings, "listings")] {
        // The rent snapshot takes its time from the clock.
        let lines = |xml: &str| {
            let lines = xml.lines().map(|line| match line.split_once("<lastmod>") {
                Some((page, _)) if page.contains("/hcmc-rent-index<") => page.to_owned(),
                _ => line.to_owned(),
            });
            let mut lines: Vec<String> = lines.collect();
            lines.sort_unstable();
            lines
        };
        let (ours, theirs) = (lines(&ours), lines(more[theirs].as_str().unwrap()));
        let missing: Vec<_> = theirs.iter().filter(|line| !ours.contains(line)).collect();
        let own: Vec<_> = ours.iter().filter(|line| !theirs.contains(line)).collect();
        assert!(
            missing.is_empty() && own.is_empty(),
            "missing {missing:#?}, own {own:#?}"
        );
        assert_eq!(ours.len(), theirs.len());
    }
}

/// The same from the rows, through `build_pages_sitemap`. `SITEMAPS_FILE_WHOLE_DB` is a database of `fleetdb` of its own.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_files_built_from_rows() {
    let url = std::env::var("SITEMAPS_FILE_WHOLE_DB").unwrap();
    assert!(
        url.contains("@127.0.0.1:5571/eno_gate_u_"),
        "not a throwaway database"
    );
    let db = Db::open(&DbConfig::new(&url).unwrap().role_check(RoleCheck::Off)).unwrap();
    let (recorded, files) = whole();
    fill(&url, &[&recorded["tables"]]).await;
    let (cx, edition) = marketplace(db.clone());
    let scope = EditionScope::new(db.clone(), &edition);
    let rent_index = RentIndexLoader::new(db.clone(), Arc::new(scope.clone()));
    let now = DbTime::from_millis(recorded["now"].as_i64().unwrap()).unwrap();
    let deps = PagesSitemapDeps {
        cx: &cx,
        scope: &scope,
        rent_index: &rent_index,
        model_pages: &ModelPages::new(db.clone(), scope.clone()),
        districts: &DistrictDirectory::new(db.clone(), scope.clone()),
        now,
    };
    let pages = async || {
        let built = build_pages_sitemap(&deps, RentIndexMode::Require).await;
        built.map(|pages| pages.entries)
    };
    for (file, urls, hash) in files {
        let origin = "https://eno.vn";
        let mut xml = match file.as_str() {
            BING_FOLDERS_FILE => {
                let pages = pages().await.unwrap();
                let built = bing_folder_document(&pages, &db, &scope, origin, &VI_PILOT).await;
                built.unwrap()
            }
            "listings-0.xml" => {
                let entries = listing_entries(&db, &scope, origin, 0, &VI_PILOT).await;
                urlset_xml(&entries.unwrap(), &file)
            }
            "sitemap.xml" => {
                let root = build_root_sitemap(&cx, &scope, pages()).await.unwrap();
                assert_eq!(root.form, RootForm::Urlset);
                root.xml
            }
            "bing listings" => {
                let mut few = VI_PILOT.clone();
                few.indexed_folders = few.folders.iter().copied().take(5).collect();
                let entries = bing_listing_entries(&db, &scope, origin, &few).await;
                entries.unwrap().concat()
            }
            _ => {
                let pages = pages().await.unwrap();
                folder_document(&pages, folder(&file), origin, &VI_PILOT).unwrap()
            }
        };
        // The rent snapshot takes its time from the clock.
        let RentIndexLookup::Known(index) = rent_index.load(StaleMode::ServeStale).await else {
            panic!("no rent snapshot");
        };
        xml = xml.replace(&index.computed_at, "2026-12-27T03:00:00.000Z");
        assert_eq!(told(&xml), (urls, hash), "{file}");
    }
}
