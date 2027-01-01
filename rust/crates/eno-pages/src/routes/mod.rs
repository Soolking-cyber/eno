//! One file for each route file of the TypeScript app. The server mounts a group when all of its files are ported.

pub mod ads_txt;
pub mod app;
pub mod app_ads_txt;
pub mod cron_indexnow;
pub mod feed_xml;
pub mod feeds_chatgpt;
pub mod feeds_chatgpt_jsonl_gz;
pub mod feeds_facebook_catalog;
pub mod feeds_facebook_rentals;
pub mod feeds_google_shopping;
pub mod indexnow_key_file;
pub mod openapi_json;
pub mod robots_txt;
pub mod schema_feed_jsonl;
pub mod schemamap_xml;
pub mod sitemap_xml;
pub mod sitemaps_file;
pub mod sitemaps_pages_xml;
pub mod sitemaps_vi_xml;
pub mod teacher_cost_csv;
