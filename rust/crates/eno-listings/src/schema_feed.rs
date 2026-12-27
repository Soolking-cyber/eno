//! `src/lib/schema-feed.ts`, as far as `/schemamap.xml` needs it.

pub const SCHEMA_FEED_PATH: &str = "/schema-feed.jsonl";

/// `schemamapXml`: one feed. The origin is not escaped.
#[must_use]
pub fn schemamap_xml(origin: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<urlset xmlns="http://www.sitemaps.org/schemas/sitemap/0.9" xmlns:sf="http://schema.org/schemas/schemafeed/0.1">
  <url>
    <loc>{origin}{SCHEMA_FEED_PATH}</loc>
    <sf:contentType>structuredData/schema.org</sf:contentType>
  </url>
</urlset>
"#
    )
}
