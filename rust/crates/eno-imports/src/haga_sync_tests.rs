//! Expected values are what `haga-sync.ts` answered (`w/area-cron-haga-sync-3/oracle/x.ts`): its imports were wrapped, so the
//! rules of other files answer here as they did there, keyed by their arguments. A call with other arguments has no answer
//! and fails the night.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use std::sync::Mutex;

use serde_json::{Map, Value, json};

use super::*;
use crate::haga_partner::Kind;

const GROUPS: &str = include_str!("../tests/fixtures/area-cron-haga-sync-3-groups.json");
const PURE: &str = include_str!("../tests/fixtures/area-cron-haga-sync-3-pure.jsonl");
const NIGHTS: [&str; 6] = [
    include_str!("../tests/fixtures/area-cron-haga-sync-3-nights-1.jsonl"),
    include_str!("../tests/fixtures/area-cron-haga-sync-3-nights-2.jsonl"),
    include_str!("../tests/fixtures/area-cron-haga-sync-3-nights-3.jsonl"),
    include_str!("../tests/fixtures/area-cron-haga-sync-3-nights-4.jsonl"),
    include_str!("../tests/fixtures/area-cron-haga-sync-3-nights-5.jsonl"),
    include_str!("../tests/fixtures/area-cron-haga-sync-3-nights-6.jsonl"),
];

fn s(v: &Value) -> String {
    v.as_str().unwrap_or("").to_owned()
}

fn opt(v: &Value) -> Option<String> {
    v.as_str().map(str::to_owned)
}

fn f(v: &Value) -> f64 {
    v.as_f64().unwrap_or(0.0)
}

fn list(v: &Value) -> &[Value] {
    v.as_array().map_or(&[], Vec::as_slice)
}

fn strings(v: &Value) -> Vec<String> {
    list(v).iter().map(s).collect()
}

fn opt_num(n: Option<f64>) -> Value {
    n.map_or(Value::Null, num)
}

/// Keys sorted, at every depth.
fn canon(v: &Value) -> Value {
    match v {
        Value::Array(a) => a.iter().map(canon).collect(),
        Value::Object(o) => {
            let mut keys: Vec<&String> = o.keys().collect();
            keys.sort();
            Value::Object(
                keys.into_iter()
                    .map(|k| (k.clone(), canon(&o[k])))
                    .collect(),
            )
        }
        other => other.clone(),
    }
}

fn hash(text: &str) -> String {
    let mut h = hex(&Sha256::digest(text.as_bytes()));
    h.truncate(16);
    h
}

/// Long texts as their hash, as the recording did.
fn shrink(v: &Value) -> Value {
    match v {
        Value::String(t) if utf16_len(t) > 80 => Value::String(format!("#{}", hash(t))),
        Value::Array(a) => a.iter().map(shrink).collect(),
        Value::Object(o) => o.iter().map(|(k, v)| (k.clone(), shrink(v))).collect(),
        other => other.clone(),
    }
}

fn read_json(r: &HagaRead) -> Value {
    json!({ "en": r.en, "vi": r.vi })
}

fn read_of_json(v: &Value) -> HagaRead {
    HagaRead {
        en: s(&v["en"]),
        vi: s(&v["vi"]),
    }
}

fn page_json(p: Option<&HagaPage>) -> Value {
    p.map_or(Value::Null, |p| {
        json!({
            "title": p.title, "sku": p.sku, "price": opt_num(p.price), "stock": opt_num(p.stock), "intro": p.intro,
            "image": p.image, "gallery": p.gallery, "crumbs": p.crumbs, "description": p.description,
        })
    })
}

fn page_of(v: &Value) -> Option<HagaPage> {
    v.is_object().then(|| HagaPage {
        title: opt(&v["title"]),
        sku: opt(&v["sku"]),
        price: v["price"].as_f64(),
        stock: v["stock"].as_f64(),
        intro: opt(&v["intro"]),
        image: opt(&v["image"]),
        gallery: strings(&v["gallery"]),
        crumbs: strings(&v["crumbs"]),
        description: opt(&v["description"]),
    })
}

fn record_json(r: &HagaRecord) -> Value {
    json!({
        "slug": r.slug, "url": r.url, "kind": r.kind, "listName": r.list_name,
        "listPrices": r.list_prices.iter().map(|p| num(*p)).collect::<Vec<_>>(),
        "vi": page_json(r.vi.as_ref()), "en": page_json(r.en.as_ref()),
    })
}

fn record_of(v: &Value) -> HagaRecord {
    HagaRecord {
        slug: s(&v["slug"]),
        url: s(&v["url"]),
        kind: if v["kind"] == "used" {
            "used"
        } else {
            "service"
        },
        list_name: s(&v["listName"]),
        list_prices: list(&v["listPrices"]).iter().map(f).collect(),
        vi: page_of(&v["vi"]),
        en: page_of(&v["en"]),
    }
}

fn item_json(i: &ServiceItem) -> Value {
    json!({
        "record": record_json(&i.record), "titleEn": i.title_en, "titleVi": i.title_vi, "price": num(i.price),
        "termsEn": i.terms_en, "termsVi": i.terms_vi,
    })
}

fn item_of(v: &Value) -> ServiceItem {
    ServiceItem {
        record: record_of(&v["record"]),
        title_en: s(&v["titleEn"]),
        title_vi: s(&v["titleVi"]),
        price: f(&v["price"]),
        terms_en: opt(&v["termsEn"]),
        terms_vi: opt(&v["termsVi"]),
    }
}

fn items_json(items: &[ServiceItem]) -> Value {
    items.iter().map(item_json).collect()
}

fn plan_of(v: &Value) -> HagaPlan {
    let r = &v["row"];
    HagaPlan {
        row: PlanRow {
            external_id: s(&r["externalId"]),
            title: s(&r["title"]),
            title_vi: s(&r["titleVi"]),
            description: s(&r["description"]),
            description_vi: s(&r["descriptionVi"]),
            price: f(&r["price"]),
            price_unit: s(&r["priceUnit"]),
            currency: s(&r["currency"]),
            negotiable: r["negotiable"] == true,
            listing_type: s(&r["listingType"]),
            condition: opt(&r["condition"]),
            category_slug: s(&r["categorySlug"]),
            subcategory_slug: s(&r["subcategorySlug"]),
            city: s(&r["city"]),
            district: s(&r["district"]),
            location: s(&r["location"]),
            search_text: s(&r["searchText"]),
        },
        images: strings(&v["images"]),
        source_url: s(&v["sourceUrl"]),
    }
}

fn refusal_of(v: &Value) -> Refusal {
    Refusal {
        reason: Box::leak(s(&v["reason"]).into_boxed_str()),
        detail: s(&v["detail"]),
    }
}

fn result_of(v: &Value) -> Result<HagaPlan, Refusal> {
    if v["ok"] == true {
        Ok(plan_of(&v["plan"]))
    } else {
        Err(refusal_of(v))
    }
}

fn groups() -> Vec<HagaServiceGroup> {
    let all: Value = serde_json::from_str(GROUPS).unwrap();
    list(&all)
        .iter()
        .map(|g| HagaServiceGroup {
            key: s(&g["key"]),
            device: g["device"].clone(),
            kinds: list(&g["kinds"])
                .iter()
                .map(|k| serde_json::from_value::<Kind>(k.clone()).unwrap())
                .collect(),
            title: g["title"].clone(),
            intro: g["intro"].clone(),
        })
        .collect()
}

struct Replay {
    groups: Vec<HagaServiceGroup>,
    calls: Value,
    imports: Value,
    missing: Mutex<Vec<String>>,
}

impl Replay {
    fn answer(&self, name: &str, args: Value) -> Value {
        let key = format!(
            "{name}:{}",
            hash(&js_compat::json::stringify(&canon(&args)).unwrap())
        );
        match self.calls.get(&key) {
            Some(v) => v.clone(),
            None => {
                self.missing.lock().unwrap().push(format!("{name} {args}"));
                Value::Null
            }
        }
    }
}

impl HagaRules for Replay {
    fn service_groups(&self) -> &[HagaServiceGroup] {
        &self.groups
    }
    fn import_table(&self, key: &str) -> Option<String> {
        opt(&self.imports[key])
    }
    fn seller_refusal(&self, seller: Option<&HagaSeller>) -> Option<String> {
        let seller = seller.map_or(Value::Null, |x| {
            json!({ "id": x.id, "ownerId": x.owner_id, "ownerEmail": x.owner_email,
                    "officialPartner": x.official_partner, "trustScore": num(x.trust_score) })
        });
        opt(&self.answer("seller_refusal", json!([seller])))
    }
    fn read_on(&self, at_ms: f64) -> HagaRead {
        read_of_json(&self.answer("read_on", json!([num(at_ms)])))
    }
    fn used_price_block(&self, price: f64, read: &HagaRead, lang: Lang) -> String {
        let lang = if lang == Lang::En { "en" } else { "vi" };
        s(&self.answer(
            "used_price_block",
            json!([num(price), read_json(read), lang]),
        ))
    }
    fn map_used(&self, record: &HagaRecord, read: &HagaRead) -> Result<HagaPlan, Refusal> {
        result_of(&self.answer("map_used", json!([record_json(record), read_json(read)])))
    }
    fn group_services(
        &self,
        records: &[HagaRecord],
    ) -> (Vec<(String, Vec<ServiceItem>)>, Vec<(String, String)>) {
        let records: Vec<Value> = records.iter().map(record_json).collect();
        let out = self.answer("group_services", json!([records]));
        let groups = list(&out["groups"])
            .iter()
            .map(|g| {
                (
                    s(&g["key"]),
                    list(&g["items"]).iter().map(item_of).collect(),
                )
            })
            .collect();
        let refused = list(&out["refused"])
            .iter()
            .map(|r| (s(&r["slug"]), s(&r["reason"])))
            .collect();
        (groups, refused)
    }
    fn map_service_group(
        &self,
        group: &HagaServiceGroup,
        items: &[ServiceItem],
        read: &HagaRead,
    ) -> Result<HagaPlan, Refusal> {
        let args = json!([group.key, group.title, items_json(items), read_json(read)]);
        result_of(&self.answer("map_service_group", args))
    }
    fn map_service_parts(
        &self,
        group: &HagaServiceGroup,
        items: &[ServiceItem],
        read: &HagaRead,
        min_parts: f64,
    ) -> Result<Vec<HagaServicePart>, Refusal> {
        let args = json!([
            group.key,
            items_json(items),
            read_json(read),
            num(min_parts)
        ]);
        let out = self.answer("map_service_parts", args);
        if out["ok"] != true {
            return Err(refusal_of(&out));
        }
        Ok(list(&out["parts"])
            .iter()
            .map(|p| HagaServicePart {
                part: f(&p["part"]),
                of: f(&p["of"]),
                key: s(&p["key"]),
                title: p["title"].clone(),
                items: list(&p["items"]).iter().map(item_of).collect(),
                plan: plan_of(&p["plan"]),
            })
            .collect())
    }
    fn may_reconcile(&self, matched: usize, active_held: usize) -> bool {
        self.answer("may_reconcile", json!([matched, active_held])) == true
    }
    fn source_url_ok(&self, handle: &str, url: &str) -> bool {
        self.answer("source_url_ok", json!([handle, url])) == true
    }
    fn infer_brand(
        &self,
        title: &str,
        title_vi: &str,
        subcategory: &str,
        known: &[String],
    ) -> Option<String> {
        opt(&self.answer("infer_brand", json!([title, title_vi, subcategory, known])))
    }
    fn title_model(&self, title: &str, subcategory: &str) -> Option<(String, String)> {
        Live.title_model(title, subcategory)
    }
    fn starting_rank(&self, posted_at_ms: f64, seller_trust: f64, now_ms: f64) -> f64 {
        let args = json!([num(posted_at_ms), num(seller_trust), num(now_ms)]);
        f(&self.answer("starting_rank", args))
    }
    fn push_licence_cleared(
        &self,
        query: &mut sqlx::QueryBuilder<sqlx::Postgres>,
        alias: &str,
        desk: &[String],
    ) {
        // Stands in for the licence clause, which its own unit tests: every row but the desk's "no" rows.
        query
            .push(format!(r#"{alias}."sellerId" <> ALL("#))
            .push_bind(desk.to_vec())
            .push(")");
    }
}

/// HAGA, the database and everything else of one recorded night.
struct World {
    sc: Value,
    clock: Mutex<f64>,
    events: Mutex<Vec<Value>>,
    made: Mutex<u64>,
}

impl World {
    fn new(sc: Value) -> Self {
        Self {
            clock: Mutex::new(f(&sc["t0"])),
            sc,
            events: Mutex::default(),
            made: Mutex::default(),
        }
    }
    fn event(&self, e: Value) {
        self.events.lock().unwrap().push(shrink(&e));
    }
    fn boom(&self, op: &str) -> Result<(), String> {
        opt(&self.sc["fail"][op]).map_or(Ok(()), Err)
    }
    fn count(&self, id: &str) -> u64 {
        u64::from(!strings(&self.sc["miss"]).iter().any(|m| m == id))
    }
    fn tick(&self, key: &str) {
        *self.clock.lock().unwrap() += f(&self.sc[key]);
    }
}

impl HagaFetch for World {
    async fn fetch(&self, url: &str, post_body: Option<String>) -> Result<HagaResponse, String> {
        self.event(json!(["get", url, post_body]));
        self.tick("tickGet");
        let parsed = Url::parse(url).unwrap();
        let path = parsed.path();
        let answer = |status: u64, text: String, url: &str| {
            Ok(HagaResponse {
                status: u16::try_from(status).unwrap(),
                text,
                url: url.to_owned(),
            })
        };
        let key = if path == "/san-pham-cu/" || path == "/dich-vu-sua-chua/" {
            "lists"
        } else {
            "pages"
        };
        match self.sc[key].get(path) {
            None => answer(404, String::new(), url),
            Some(Value::Number(n)) => answer(n.as_u64().unwrap(), String::new(), url),
            Some(Value::String(t)) => answer(200, t.clone(), url),
            Some(p) => match opt(&p["throw"]) {
                Some(message) => Err(message),
                None => answer(200, s(&p["text"]), &s(&p["url"])),
            },
        }
    }
}

impl HagaEffects for World {
    async fn get_bytes(&self, url: &str) -> Result<Option<Vec<u8>>, String> {
        self.event(json!(["bytes", url]));
        match self.sc["bytes"].get(url) {
            Some(Value::Null) => Ok(None),
            Some(b) if b == "throw" => Err("x".to_owned()),
            Some(b) => Ok(Some(s(b).into_bytes())),
            None => Ok(Some(url.as_bytes().to_vec())),
        }
    }
    async fn sleep(&self, _ms: u64) {}
    fn now(&self) -> f64 {
        *self.clock.lock().unwrap()
    }
    async fn kv_get(&self, key: &str) -> Result<Option<Value>, String> {
        self.event(json!(["kv.get", key]));
        Ok(self.sc["kv"].get(key).cloned())
    }
    async fn kv_set(&self, key: &str, value: &Value) -> Result<(), String> {
        self.event(json!(["kv.set", key, value]));
        self.boom(&format!("kv.set {key}"))
    }
    async fn kv_lock(&self, key: &str, value: &str, ttl_s: u64) -> Result<bool, String> {
        self.event(json!(["kv.lock", key, value, ttl_s]));
        Ok(self.sc["locked"] != true)
    }
    async fn kv_del(&self, key: &str) -> Result<(), String> {
        self.event(json!(["kv.del", key]));
        self.boom("kv.del")
    }
    async fn publish_decision(&self, owner_id: &str) -> Result<Option<String>, String> {
        self.event(json!(["gate", owner_id]));
        Ok(opt(&self.sc["gate"]))
    }
    async fn desk(&self) -> Result<Vec<String>, String> {
        self.event(json!(["desk"]));
        self.boom("desk")?;
        Ok(strings(&self.sc["desk"]))
    }
    async fn photo_verdict(&self, body: &[u8]) -> Result<String, String> {
        let body = String::from_utf8_lossy(body).into_owned();
        self.event(json!(["verdict", body]));
        Ok(opt(&self.sc["verdicts"][&body]).unwrap_or_else(|| "ok".to_owned()))
    }
    async fn upload(&self, body: &[u8], slug: &str) -> Result<Option<String>, String> {
        let body = String::from_utf8_lossy(body).into_owned();
        self.event(json!(["upload", body, slug]));
        self.tick("tickUpload");
        self.boom("upload")?;
        let failed = strings(&self.sc["uploadFail"]).contains(&body);
        Ok((!failed).then(|| format!("https://sb.example/listings/{slug}.webp")))
    }
    async fn queue_photos(&self, ids: &[String]) -> Result<(), String> {
        self.event(json!(["queue", ids]));
        self.boom("queue")
    }
    fn revalidate(&self, ids: &[String]) {
        self.event(json!(["revalidate", ids]));
    }
    fn log(&self, line: &str) {
        self.event(json!(["log", line]));
    }
}

fn row_of(r: &Value) -> HagaRow {
    HagaRow {
        id: s(&r["id"]),
        external_id: s(&r["externalId"]),
        status: s(&r["status"]),
        price: f(&r["price"]),
        title: s(&r["title"]),
        title_vi: opt(&r["titleVi"]),
        description: s(&r["description"]),
        description_vi: opt(&r["descriptionVi"]),
        sold_channel: opt(&r["soldChannel"]),
        sold_at: opt(&r["soldAt"]),
    }
}

fn old_texts(row: &HagaRow) -> Value {
    json!({ "price": num(row.price), "description": row.description, "descriptionVi": row.description_vi })
}

impl HagaDb for World {
    async fn handle_seller_id(&self, _handle: &str) -> Result<Option<String>, String> {
        self.event(json!(["db.handle"]));
        Ok(opt(&self.sc["handle"]))
    }
    async fn seller(&self, id: &str) -> Result<Option<HagaSeller>, String> {
        self.event(json!(["db.seller", id]));
        let x = &self.sc["seller"];
        Ok(x.is_object().then(|| HagaSeller {
            id: s(&x["id"]),
            owner_id: opt(&x["ownerId"]),
            owner_email: opt(&x["ownerEmail"]),
            official_partner: x["officialPartner"] == true,
            trust_score: f(&x["trustScore"]),
        }))
    }
    async fn rows(&self, seller_id: &str) -> Result<Vec<HagaRow>, String> {
        self.event(json!(["db.rows", seller_id]));
        Ok(list(&self.sc["rows"]).iter().map(row_of).collect())
    }
    async fn mark_sold(&self, id: &str) -> Result<u64, String> {
        self.event(json!(["db.sold", id]));
        self.boom("db.sold")?;
        Ok(self.count(id))
    }
    async fn set_price(&self, row: &HagaRow, to: f64, text: &Texts) -> Result<u64, String> {
        let data = json!({ "price": num(to), "description": text.description, "descriptionVi": text.description_vi });
        self.event(json!(["db.price", row.id, old_texts(row), data]));
        self.boom("db.price")?;
        Ok(self.count(&row.id))
    }
    async fn revive(
        &self,
        row: &HagaRow,
        to: f64,
        text: Option<&Texts>,
        desk: &[String],
    ) -> Result<u64, String> {
        let mut data = Map::new();
        data.insert("price".to_owned(), num(to));
        if let Some(t) = text {
            data.insert("description".to_owned(), json!(t.description));
            data.insert("descriptionVi".to_owned(), json!(t.description_vi));
        }
        self.event(json!(["db.revive", row.id, old_texts(row), data, desk]));
        self.boom("db.revive")?;
        Ok(self.count(&row.id))
    }
    async fn write_group(&self, row: &HagaRow, data: &GroupData) -> Result<u64, String> {
        let mut old = old_texts(row);
        old["title"] = json!(row.title);
        old["titleVi"] = json!(row.title_vi);
        let mut new = json!({ "description": data.description, "descriptionVi": data.description_vi, "price": num(data.price) });
        for (key, value) in [
            ("title", &data.title),
            ("titleVi", &data.title_vi),
            ("searchText", &data.search_text),
        ] {
            if let Some(value) = value {
                new[key] = json!(value);
            }
        }
        self.event(json!(["db.group", row.id, old, new]));
        self.boom("db.group")?;
        Ok(self.count(&row.id))
    }
    async fn screen_restock(
        &self,
        ids: &[String],
        merchant: &str,
    ) -> Result<(Vec<String>, Map<String, Value>), String> {
        self.event(json!(["db.screen", ids, merchant]));
        self.boom("db.screen")?;
        let screen = &self.sc["screen"];
        let back = ids
            .iter()
            .filter(|id| !list(&screen["hide"]).iter().any(|h| h["id"] == id.as_str()))
            .cloned()
            .collect();
        // `restockReport`, which has its own tests.
        let mut report = Map::new();
        if !list(&screen["hide"]).is_empty() || !list(&screen["review"]).is_empty() {
            report.insert(
                "restockScreen".to_owned(),
                json!({
                    "hidden": screen["hidden"], "hiddenRows": screen["hide"],
                    "review": list(&screen["review"]).len(), "reviewRows": screen["review"],
                }),
            );
        }
        Ok((back, report))
    }
    async fn categories(&self) -> Result<Vec<(String, String)>, String> {
        self.event(json!(["db.categories"]));
        self.boom("db.categories")?;
        let pair = |c: &Value| (s(&c[0]), s(&c[1]));
        Ok(list(&self.sc["categories"]).iter().map(pair).collect())
    }
    async fn brand_slugs(&self) -> Result<Vec<String>, String> {
        self.event(json!(["db.brands"]));
        Ok(strings(&self.sc["brands"]))
    }
    async fn create_listing(&self, l: &NewListing) -> Result<String, String> {
        let r = &l.row;
        self.event(json!(["db.create", {
            "externalId": r.external_id, "title": r.title, "titleVi": r.title_vi, "description": r.description,
            "descriptionVi": r.description_vi, "price": num(r.price), "priceUnit": r.price_unit, "currency": r.currency,
            "negotiable": r.negotiable, "listingType": r.listing_type, "condition": r.condition,
            "subcategorySlug": r.subcategory_slug, "city": r.city, "district": r.district, "location": r.location,
            "searchText": r.search_text, "brandSlug": l.brand_slug, "model": l.model, "categoryId": l.category_id,
            "sellerId": l.seller_id, "status": "active", "verified": true, "images": l.images, "postedAt": num(l.now_ms),
            "availabilityConfirmedAt": num(l.now_ms), "sellerTrustScore": num(l.seller_trust_score),
            "rankScore": num(l.rank_score),
        }]));
        self.boom("db.create")?;
        let mut made = self.made.lock().unwrap();
        *made += 1;
        Ok(format!("new-{}", *made - 1))
    }
    async fn insert_purchase_link(&self, listing_id: &str, url: &str) -> Result<(), String> {
        self.event(json!(["db.link", listing_id, url]));
        self.boom("db.link")
    }
}

async fn night(line: &str) -> (String, Result<(), String>) {
    let case: Value = serde_json::from_str(line).unwrap();
    let name = s(&case["name"]);
    let rules = Replay {
        groups: groups(),
        calls: case["calls"].clone(),
        imports: case["imports"].clone(),
        missing: Mutex::default(),
    };
    let world = World::new(case["sc"].clone());
    let caps = HagaCaps {
        pace_ms: 0,
        create_cap: case["sc"]["createCap"]
            .as_u64()
            .map_or(CREATE_CAP, |c| usize::try_from(c).unwrap()),
    };
    let apply = case["sc"]["apply"] == true;
    let got = run_haga_sync_with(&rules, &world, &world, apply, caps).await;
    let events = world.events.into_inner().unwrap();
    let missing = rules.missing.into_inner().unwrap();
    let check = || {
        if let Some(m) = missing.first() {
            return Err(format!("a call the TypeScript did not make: {m:.600}"));
        }
        let want = list(&case["events"]);
        for (i, (a, b)) in events.iter().zip(want).enumerate() {
            if a != b {
                return Err(format!("event {i}: {a:.600} != {b:.600}"));
            }
        }
        if events.len() != want.len() {
            return Err(format!("{} events, not {}", events.len(), want.len()));
        }
        match got {
            Err(e) if case["error"] == e.as_str() => Ok(()),
            Err(e) => Err(format!("failed: {e}")),
            Ok(r) => {
                let out = &case["out"];
                let body = js_compat::json::stringify(&shrink(&r.body)).unwrap();
                if out["body"] != body.as_str() {
                    return Err(format!("body {body}\n  != {}", s(&out["body"])));
                }
                (out["ok"] == r.ok && out["status"] == r.status && out["apply"] == r.apply)
                    .then_some(())
                    .ok_or_else(|| "ok, status or apply".to_owned())
            }
        }
    };
    let result = check();
    (name, result)
}

async fn nights(text: &str) -> usize {
    let (mut n, mut bad) = (0, Vec::new());
    for line in text.lines() {
        let (name, result) = night(line).await;
        n += 1;
        if let Err(e) = result {
            bad.push(format!("{name}: {e}"));
        }
    }
    assert!(
        bad.is_empty(),
        "{} of {n} nights differ\n{}",
        bad.len(),
        bad.iter().take(4).cloned().collect::<Vec<_>>().join("\n")
    );
    n
}

#[tokio::test]
async fn nights_as_the_typescript() {
    assert_eq!(nights(&NIGHTS.concat()).await, 11);
}

#[tokio::test]
#[ignore = "needs the full recording: HAGA_FULL=<folder with nights.jsonl and pure.jsonl>"]
async fn nights_as_the_typescript_in_full() {
    let dir = std::env::var("HAGA_FULL").unwrap();
    let text = std::fs::read_to_string(format!("{dir}/nights.jsonl")).unwrap();
    println!("nights: {}", nights(&text).await);
    let text = std::fs::read_to_string(format!("{dir}/pure.jsonl")).unwrap();
    println!("pure: {}", pure(&text));
}

/// One recorded call of a function of this file.
fn pure_case(name: &str, a: &Value) -> Value {
    let groups = groups();
    let part = |p: Option<(String, f64)>| {
        p.map_or(
            Value::Null,
            |(key, part)| json!({ "key": key, "part": num(part) }),
        )
    };
    match name {
        "haga_url" => json!(haga_url(&s(&a[0]))),
        "used_external_id" => json!(used_external_id(&groups, &s(&a[0]))),
        "repair_path" => json!(matches(&REPAIR_PATH, &s(&a[0]))),
        "group_part_of" => part(group_part_of(&groups, &s(&a[0]))),
        "used_path_of" => json!(used_path_of(&s(&a[0]))),
        "stall_of" => {
            let previous = a[0].is_object().then_some(&a[0]);
            stall_of(previous, f(&a[1]), &s(&a[2])).to_json()
        }
        "services_to_read" => {
            let cache = svc_cache_of(Some(a[1].clone()));
            let cap = usize::try_from(a[3].as_u64().unwrap()).unwrap();
            json!(services_to_read(&strings(&a[0]), &cache, f(&a[2]), cap))
        }
        "svc_cache_of" => {
            let raw = (!a[0].is_null()).then(|| a[0].clone());
            json!(js_compat::json::stringify(&svc_cache_of(raw)).unwrap())
        }
        "gone_verdict" => {
            let kind = match a[1].as_str() {
                Some("used") => Some(HagaPageKind::Used),
                Some("service") => Some(HagaPageKind::Service),
                Some("discontinued") => Some(HagaPageKind::Discontinued),
                _ => None,
            };
            let status = u16::try_from(a[0].as_u64().unwrap()).unwrap();
            json!(match gone_verdict(status, kind, a[2] == true) {
                GoneVerdict::Gone => "gone",
                GoneVerdict::Live => "live",
                GoneVerdict::Unknown => "unknown",
            })
        }
        "eno_title" => json!(eno_title(
            &s(&a[0]),
            a[1].as_str(),
            &s(&a[2]),
            &groups[0]
        )),
        "table_lines" => json!(table_lines(&s(&a[0]))),
        "group_section" => group_section(&s(&a[0]), a[1].as_str()).map_or(Value::Null, |x| {
            let lines = |l: &GroupLines| json!({ "readLine": l.read_line, "read": l.read, "table": l.table });
            json!({ "en": lines(&x.en), "vi": lines(&x.vi), "read": { "en": x.read.en, "vi": x.read.vi }, "sha": section_sha(&x) })
        }),
        "swap_section" => {
            let current = group_section(&s(&a[2]), a[3].as_str()).unwrap();
            let next = group_section(&s(&a[4]), a[5].as_str()).unwrap();
            match swap_section(&s(&a[0]), a[1].as_str(), &current, &next) {
                Ok(t) => json!({ "description": t.description, "descriptionVi": t.description_vi }),
                Err(why) => json!({ "why": why }),
            }
        }
        other => panic!("no such function: {other}"),
    }
}

fn pure(text: &str) -> usize {
    let (mut n, mut bad) = (0, Vec::new());
    for line in text.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let (name, a) = (s(&case["fn"]), &case["args"]);
        n += 1;
        if name == "service_failed" {
            let mut cache = a[0].as_object().unwrap().clone();
            for step in list(&case["out"]) {
                let (aside, nights) = service_failed(
                    &mut cache,
                    &s(&step["path"]),
                    &s(&step["why"]),
                    &s(&step["at"]),
                );
                let got = json!({ "setAside": aside, "nights": num(nights) });
                let text = js_compat::json::stringify(&cache).unwrap();
                if got != step["out"] || step["cache"] != text.as_str() {
                    bad.push(format!("{name} {a}: {got} {text} != {step}"));
                    break;
                }
            }
            continue;
        }
        let got = pure_case(&name, a);
        if got != case["out"] {
            bad.push(format!(
                "{name} {a:.300}: {got:.300} != {:.300}",
                case["out"]
            ));
        }
    }
    assert!(
        bad.is_empty(),
        "{} of {n} differ\n{}",
        bad.len(),
        bad.iter().take(8).cloned().collect::<Vec<_>>().join("\n")
    );
    n
}

#[test]
fn pure_functions_as_the_typescript() {
    assert!(pure(PURE) > 100);
}

/// [`PgHagaDb`] on real tables. The recording stood the restock screen in, so it is stood in here too; it has tests of its own below.
struct RealDb(PgHagaDb<Replay>);

impl HagaDb for RealDb {
    async fn handle_seller_id(&self, handle: &str) -> Result<Option<String>, String> {
        self.0.handle_seller_id(handle).await
    }
    async fn seller(&self, id: &str) -> Result<Option<HagaSeller>, String> {
        self.0.seller(id).await
    }
    async fn rows(&self, seller_id: &str) -> Result<Vec<HagaRow>, String> {
        self.0.rows(seller_id).await
    }
    async fn mark_sold(&self, id: &str) -> Result<u64, String> {
        self.0.mark_sold(id).await
    }
    async fn set_price(&self, row: &HagaRow, to: f64, text: &Texts) -> Result<u64, String> {
        self.0.set_price(row, to, text).await
    }
    async fn revive(
        &self,
        row: &HagaRow,
        to: f64,
        text: Option<&Texts>,
        desk: &[String],
    ) -> Result<u64, String> {
        self.0.revive(row, to, text, desk).await
    }
    async fn write_group(&self, row: &HagaRow, data: &GroupData) -> Result<u64, String> {
        self.0.write_group(row, data).await
    }
    async fn screen_restock(
        &self,
        ids: &[String],
        _merchant: &str,
    ) -> Result<(Vec<String>, Map<String, Value>), String> {
        Ok((ids.to_vec(), Map::new()))
    }
    async fn categories(&self) -> Result<Vec<(String, String)>, String> {
        self.0.categories().await
    }
    async fn brand_slugs(&self) -> Result<Vec<String>, String> {
        self.0.brand_slugs().await
    }
    async fn create_listing(&self, listing: &NewListing) -> Result<String, String> {
        self.0.create_listing(listing).await
    }
    async fn insert_purchase_link(&self, listing_id: &str, url: &str) -> Result<(), String> {
        self.0.insert_purchase_link(listing_id, url).await
    }
}

const TABLES: [&str; 7] = [
    "Profile",
    "Seller",
    "Handle",
    "Category",
    "Brand",
    "Listing",
    "PartnerPurchaseLink",
];

/// The rows without the values each run makes for itself: new ids and the times of the write.
fn comparable(rows: &[Value]) -> Vec<String> {
    let mut ids = HashMap::new();
    for row in rows {
        if let Some(id) = row.get("id") {
            ids.insert(s(id), s(&row["externalId"]));
        }
    }
    let mut out: Vec<String> = rows
        .iter()
        .map(|row| {
            let mut row = shrink(row).as_object().cloned().unwrap();
            let seeded = row
                .get("updatedAt")
                .and_then(Value::as_str)
                .is_some_and(|t| t.starts_with("2026-01-01"));
            row.insert("updatedAt".to_owned(), json!(seeded));
            // The recording's session printed floats with 15 digits.
            if let Some(rank) = row.get("rankScore").and_then(Value::as_f64) {
                row.insert("rankScore".to_owned(), json!(eno_db::float15(rank)));
            }
            row.shift_remove("createdAt");
            row.shift_remove("id");
            if let Some(listing) = row.get("listingId").map(s) {
                row.insert("listingId".to_owned(), json!(ids.get(&listing)));
            }
            js_compat::json::stringify(&canon(&Value::Object(row))).unwrap()
        })
        .collect();
    out.sort();
    out
}

async fn dump(db: &Db, table: &str) -> Vec<Value> {
    let sql = format!(r#"SELECT to_jsonb(x)::text FROM "{table}" x ORDER BY 1"#);
    let rows: Vec<String> = sqlx::query_scalar(sqlx::AssertSqlSafe(sql))
        .fetch_all(db)
        .await
        .unwrap();
    rows.iter()
        .map(|r| serde_json::from_str(r).unwrap())
        .collect()
}

/// The tests that empty the tables take turns.
static DATABASE: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

/// The unit's own database, and the same as the job sees it. `HAGA_DB` = the URL of `W/bin/fleetdb`. `HAGA_DB_LOGIN` = the same
/// database with a login that has the rights of `oracle/grants.patch` and no more: the job then runs under it.
async fn databases() -> (Db, Db) {
    let url = std::env::var("HAGA_DB").unwrap();
    let there = "127.0.0.1:5571/";
    assert!(
        url.starts_with(&format!("postgresql://postgres@{there}")),
        "throwaway database only"
    );
    let owner = eno_db::DbConfig::new(&url)
        .unwrap()
        .role_check(eno_db::RoleCheck::Off);
    let owner = Db::connect(&owner).await.unwrap();
    let Ok(login) = std::env::var("HAGA_DB_LOGIN") else {
        return (owner.clone(), owner);
    };
    assert!(
        login.starts_with("postgresql://eno_rust") && login.contains(&format!("@{there}")),
        "throwaway database only"
    );
    // With the role check on: a login that may do more is refused.
    let job = Db::connect(&eno_db::DbConfig::new(&login).unwrap())
        .await
        .unwrap();
    (owner, job)
}

async fn empty(db: &Db) {
    for table in TABLES.iter().rev() {
        let sql = format!(r#"DELETE FROM "{table}""#);
        sqlx::query(sqlx::AssertSqlSafe(sql))
            .execute(db.one_write())
            .await
            .unwrap();
    }
}

/// `HAGA_DB_CASES` = a fuller recording than the committed one.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn database_nights_leave_the_rows_of_the_typescript() {
    let _alone = DATABASE.lock().await;
    let (db, job) = databases().await;
    let text = std::env::var("HAGA_DB_CASES").map_or_else(
        |_| include_str!("../tests/fixtures/area-cron-haga-sync-3-db.jsonl").to_owned(),
        |path| std::fs::read_to_string(path).unwrap(),
    );
    for line in text.lines() {
        let case: Value = serde_json::from_str(line).unwrap();
        let name = s(&case["name"]);
        empty(&db).await;
        for table in TABLES {
            for row in list(&case["seed"][table]) {
                let sql = format!(
                    r#"INSERT INTO "{table}" SELECT * FROM jsonb_populate_record(NULL::"{table}", $1::jsonb)"#
                );
                sqlx::query(sqlx::AssertSqlSafe(sql))
                    .bind(row.to_string())
                    .execute(db.one_write())
                    .await
                    .unwrap();
            }
        }
        let replay = || Replay {
            groups: groups(),
            calls: case["calls"].clone(),
            imports: case["imports"].clone(),
            missing: Mutex::default(),
        };
        let rules = replay();
        let real = RealDb(PgHagaDb {
            db: job.clone(),
            rules: std::sync::Arc::new(replay()),
        });
        let world = World::new(case["sc"].clone());
        // What someone else changes between the night's read and its writes.
        let race: Vec<String> = strings(&case["sc"]["race"]);
        let racing = Racing {
            world: &world,
            db: &db,
            race,
        };
        let caps = HagaCaps {
            pace_ms: 0,
            create_cap: CREATE_CAP,
        };
        let got = run_haga_sync_with(&rules, &real, &racing, true, caps)
            .await
            .unwrap();
        assert_eq!(rules.missing.into_inner().unwrap().first(), None, "{name}");
        assert_eq!(json!(got.status), case["out"]["status"], "{name}");
        let want: Value = serde_json::from_str(case["out"]["body"].as_str().unwrap()).unwrap();
        // New rows have ids of their own, so the parts of the answer that name them are left out.
        for key in ["totals", "used", "writeErrors", "read"] {
            assert_eq!(shrink(&got.body[key]), want[key], "{name}: {key}");
        }
        let applied = |body: &Value| -> Vec<Value> {
            list(&body["journal"])
                .iter()
                .map(|j| json!([j["op"], j["externalId"], j["applied"]]))
                .collect()
        };
        assert_eq!(
            applied(&shrink(&got.body)),
            applied(&want),
            "{name}: journal"
        );
        for table in ["Listing", "PartnerPurchaseLink"] {
            let (got, want) = (
                comparable(&dump(&db, table).await),
                comparable(list(&case["left"][table])),
            );
            assert_eq!(got.len(), want.len(), "{name}: {table}");
            for (a, b) in got.iter().zip(&want) {
                assert_eq!(a, b, "{name}: {table}");
            }
        }
        println!(
            "{name}: {} rows equal",
            case["left"]["Listing"].as_array().map_or(0, Vec::len)
        );
    }
}

/// Runs [`PgHagaDb::screen_restock`] over all of these ids and one that is not there; returns its answer and the rows left.
async fn screened(rows: &[[&str; 4]]) -> (Vec<String>, Value, Vec<(String, String)>) {
    let (db, job) = databases().await;
    empty(&db).await;
    for sql in [
        r#"INSERT INTO "Category" (id, name, "nameVi", slug, icon, color) VALUES ('c', 'c', 'c', 'electronics', 'x', 'x')"#,
        r#"INSERT INTO "Seller" (id, name) VALUES ('s', 'Shop')"#,
    ] {
        sqlx::query(sql).execute(db.one_write()).await.unwrap();
    }
    for [id, status, title, description] in rows {
        sqlx::query(
            r#"INSERT INTO "Listing" (id, status, title, "titleVi", description, "descriptionVi", price, location, city, images,
                   "categoryId", "subcategorySlug", "sellerId", "updatedAt")
               VALUES ($1, $2, $3, $3, $4, $4, 1, 'x', 'x', '[]', 'c', 'phones-tablets', 's', '2026-01-01')"#,
        )
        .bind(id)
        .bind(status)
        .bind(title)
        .bind(description)
        .execute(db.one_write())
        .await
        .unwrap();
    }
    let mut ids: Vec<String> = rows.iter().map(|r| r[0].to_owned()).collect();
    ids.push("r-gone".to_owned());
    ids.push(rows[0][0].to_owned());
    let real = PgHagaDb {
        db: job,
        rules: std::sync::Arc::new(Live),
    };
    let (restock, report) = real.screen_restock(&ids, HAGA_NAME).await.unwrap();
    let left = sqlx::query_as(r#"SELECT id, status FROM "Listing" ORDER BY id"#)
        .fetch_all(&db)
        .await
        .unwrap();
    (restock, Value::Object(report), left)
}

const PRESCRIPTION: &str = "Thuốc kê đơn Amoxicillin";

/// A row that is on again since the night read it is neither screened nor touched.
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_restock_screen_leaves_rows_that_are_not_sold() {
    let _alone = DATABASE.lock().await;
    let (restock, report, left) = screened(&[["r-live", "active", PRESCRIPTION, "Used."]]).await;
    assert_eq!((restock.len(), report), (0, json!({})));
    assert_eq!(left, [("r-live".to_owned(), "active".to_owned())]);
}

/// The answers are the TypeScript's `screenRestock` and `restockReport` on the same rows (`oracle/restock.ts`).
#[tokio::test]
#[ignore = "needs a throwaway database"]
async fn the_restock_screen_as_the_typescript() {
    let _alone = DATABASE.lock().await;
    let doubtful = "Tặng kèm rượu vang và thuốc lá điện tử.";
    let (restock, report, left) = screened(&[
        ["r-doubt", "sold", "iPhone 12", doubtful],
        ["r-clean", "sold", "iPhone 13 128GB", "Used, checked."],
        ["r-rx", "sold", PRESCRIPTION, "Used."],
        ["r-live", "active", PRESCRIPTION, "Used."],
    ])
    .await;
    assert_eq!(restock, ["r-doubt", "r-clean"]);
    assert_eq!(
        report,
        json!({ "restockScreen": {
            "hidden": 1,
            "hiddenRows": [{ "id": "r-rx", "reason": "banned_word", "rule": "banned_word", "matched": "thuoc ke don" }],
            "review": 1,
            "reviewRows": [{ "id": "r-doubt", "reason": "ad_review", "rule": "vape", "matched": "description: thuoc la dien tu" }],
        }})
    );
    let left: Vec<(&str, &str)> = left.iter().map(|(i, s)| (i.as_str(), s.as_str())).collect();
    assert_eq!(
        left,
        [
            ("r-clean", "sold"),
            ("r-doubt", "sold"),
            ("r-live", "active"),
            ("r-rx", "hidden")
        ]
    );
}

/// [`World`] whose second repair-cache read is followed by another writer's statements.
struct Racing<'a> {
    world: &'a World,
    db: &'a Db,
    race: Vec<String>,
}

impl HagaFetch for Racing<'_> {
    async fn fetch(&self, url: &str, post_body: Option<String>) -> Result<HagaResponse, String> {
        self.world.fetch(url, post_body).await
    }
}

impl HagaEffects for Racing<'_> {
    async fn get_bytes(&self, url: &str) -> Result<Option<Vec<u8>>, String> {
        self.world.get_bytes(url).await
    }
    async fn sleep(&self, ms: u64) {
        self.world.sleep(ms).await;
    }
    fn now(&self) -> f64 {
        self.world.now()
    }
    async fn kv_get(&self, key: &str) -> Result<Option<Value>, String> {
        if key == KV_SERVICES {
            for statement in &self.race {
                sqlx::query(sqlx::AssertSqlSafe(statement.clone()))
                    .execute(self.db.one_write())
                    .await
                    .map_err(text)?;
            }
        }
        self.world.kv_get(key).await
    }
    async fn kv_set(&self, key: &str, value: &Value) -> Result<(), String> {
        self.world.kv_set(key, value).await
    }
    async fn kv_lock(&self, key: &str, value: &str, ttl_s: u64) -> Result<bool, String> {
        self.world.kv_lock(key, value, ttl_s).await
    }
    async fn kv_del(&self, key: &str) -> Result<(), String> {
        self.world.kv_del(key).await
    }
    async fn publish_decision(&self, owner_id: &str) -> Result<Option<String>, String> {
        self.world.publish_decision(owner_id).await
    }
    async fn desk(&self) -> Result<Vec<String>, String> {
        self.world.desk().await
    }
    async fn photo_verdict(&self, body: &[u8]) -> Result<String, String> {
        self.world.photo_verdict(body).await
    }
    async fn upload(&self, body: &[u8], slug: &str) -> Result<Option<String>, String> {
        self.world.upload(body, slug).await
    }
    async fn queue_photos(&self, ids: &[String]) -> Result<(), String> {
        self.world.queue_photos(ids).await
    }
    fn revalidate(&self, ids: &[String]) {
        self.world.revalidate(ids);
    }
    fn log(&self, line: &str) {
        self.world.log(line);
    }
}
