//! `src/lib/page-visits/shared.ts`; unit `area:page-visits#1`, note `area-page-visits-1.md`.

pub fn counted_path(path: &str) -> Option<String> {
    todo!()
}

pub fn visit_key(host: Option<&str>, base_host: &str, path: Option<&str>) -> Option<String> {
    todo!()
}

#[derive(Clone, Debug)]
pub struct PageVisits {}

impl PageVisits {
    pub fn record_visit(&self, page: &str, ip: &str, ua: &str, now_ms: i64) -> bool {
        todo!()
    }
    pub async fn flush(&self, now_ms: i64) -> u64 {
        todo!()
    }
}
