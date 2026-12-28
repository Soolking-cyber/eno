//! `src/app/api/cron/indexnow/send.ts`; unit `area:cron-indexnow#1`, note `area-cron-indexnow-1.md`.

pub const INDEXNOW_ENDPOINT: &str = "https://www.bing.com/indexnow";

pub fn index_now_endpoint(configured: Option<&str>) -> String {
    todo!()
}

#[derive(Clone, Debug, PartialEq)]
pub enum SendResult {
    Accepted {
        batches: usize,
        statuses: Vec<u16>,
    },
    Deferred {
        batches: usize,
        statuses: Vec<u16>,
        status: Option<u16>,
        detail: String,
    },
    Rejected {
        batches: usize,
        statuses: Vec<u16>,
        status: u16,
        detail: String,
    },
}

pub async fn send_index_now(
    http: &eno_fetch::Fetch,
    endpoint: &str,
    key: &str,
    url_list: &[String],
) -> SendResult {
    todo!()
}
