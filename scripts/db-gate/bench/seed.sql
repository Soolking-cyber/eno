-- Synthetic rows in production's shape (numbers published in the repo's own notes): 141,000 listings of which 9,154 are
-- live, 376 sellers of which 289 have a live listing, the biggest with 4,204. No row is copied from anywhere.
-- The same input gives the same rows: every value is a hash of its row number.
SET synchronous_commit = off;
CREATE FUNCTION pg_temp.h(text) RETURNS bigint LANGUAGE sql IMMUTABLE AS $$ SELECT ('x' || substr(md5($1), 1, 15))::bit(60)::bigint $$;
CREATE FUNCTION pg_temp.cuid(text) RETURNS text LANGUAGE sql IMMUTABLE AS $$ SELECT 'cm' || substr(md5($1), 1, 23) $$;
-- Text comes out of 1,000 prepared paragraphs: hashing every word of 141,000 listings takes many minutes.
CREATE TEMP TABLE pool AS SELECT g AS n, string_agg((ARRAY['căn','hộ','cho','thuê','điện','thoại','xe','máy','mới','còn','bảo','hành','giá','tốt','quận','nội','thất','đầy','đủ',
    'near','metro','large','window','clean','original','box','warranty','fast','delivery','quiet','street','balcony','kitchen','support','English'])
    [1 + (pg_temp.h(g || '/' || i) % 35)::int], ' ' ORDER BY i) AS t FROM generate_series(0, 999) g, generate_series(1, 260) i GROUP BY g;
ALTER TABLE pool ADD PRIMARY KEY (n);
ANALYZE pool;
CREATE FUNCTION pg_temp.words(seed text, n int) RETURNS text LANGUAGE sql STABLE AS $$ SELECT left(t, n * 5) || ' ' || left(md5(seed), 4) FROM pool WHERE pool.n = pg_temp.h(seed) % 1000 $$;

INSERT INTO "Category" (id, name, "nameVi", slug, icon, color, description)
SELECT pg_temp.cuid('cat' || i), s, s || ' vi', s, 'icon-' || i, '#0a66c2', 'About ' || s
FROM unnest(ARRAY['electronics','real-estate','vehicles','fashion','furniture-appliances','services','jobs','travel','food','hobbies','pets','kids','beauty','sports','books','teachers']) WITH ORDINALITY AS c(s, i);

INSERT INTO auth.users (id, email) SELECT md5('user' || i)::uuid, 'user' || i || '@example.invalid' FROM generate_series(1, 376) i;
INSERT INTO "Profile" (id, email, "displayName", "accountType", "avatarUrl", "lastSeenAt", "createdAt", "updatedAt", "unsubscribeToken")
SELECT md5('user' || i)::uuid, 'user' || i || '@example.invalid', 'Person ' || i, CASE WHEN i % 3 = 0 THEN 'business' ELSE 'personal' END,
  CASE WHEN i % 2 = 0 THEN 'https://img.example.invalid/a/' || i || '.webp' END, timestamp '2026-12-01' + i * interval '37 minutes', timestamp '2026-07-01', timestamp '2026-12-01', md5('token' || i)::uuid
FROM generate_series(1, 376) i;

INSERT INTO "Seller" (id, name, location, bio, phone, "ownerId", "trustScore", "officialPartner", "verifiedSeller", "memberSince", "responseMetricAt")
SELECT pg_temp.cuid('seller' || i), 'Shop ' || i, 'Hồ Chí Minh', pg_temp.words('bio' || i, 30), '+8490' || lpad(i::text, 7, '0'),
  CASE WHEN i % 4 <> 0 THEN md5('user' || i)::uuid END, 60 + (i % 41), i <= 40, i <= 90, timestamp '2026-06-01' + i * interval '9 hours', timestamp '2026-12-20 01:02:03.456'
FROM generate_series(1, 376) i;
INSERT INTO "Handle" (handle, "sellerId", "createdAt") SELECT 'shop' || i, pg_temp.cuid('seller' || i), timestamp '2026-08-01' FROM generate_series(1, 120) i;

-- Live rows per seller: 4,204 for the first, then a long tail down to 1, 9,154 in all.
CREATE TEMP TABLE live_plan AS
WITH tail AS (SELECT i, greatest(1, round(850 / power(i - 1, 1.02)))::int AS n FROM generate_series(2, 289) i),
     fixed AS (SELECT i, n + CASE WHEN i = 2 THEN 4950 - (SELECT sum(n) FROM tail) ELSE 0 END AS n FROM tail)
SELECT 1 AS seller, 4204 AS n UNION ALL SELECT i, n::int FROM fixed;

CREATE TEMP TABLE plan AS
WITH live AS (SELECT seller, true AS live FROM live_plan, generate_series(1, n)),
     dead AS (SELECT 1 + (power((pg_temp.h('dead' || g) % 100000) / 100000.0, 3) * 375)::int AS seller, false AS live FROM generate_series(1, 141000 - 9154) g)
SELECT row_number() OVER (ORDER BY pg_temp.h(seller::text || live || ctr)) AS i, seller, live
FROM (SELECT *, row_number() OVER () AS ctr FROM (SELECT * FROM live UNION ALL SELECT * FROM dead) u) x;

-- Thirty indexes, two of them trigram, are far quicker to build once than to fill row by row.
CREATE TEMP TABLE listing_indexes AS SELECT indexrelid::regclass::text AS name, pg_get_indexdef(indexrelid) AS def FROM pg_index i
  WHERE indrelid = '"Listing"'::regclass AND NOT EXISTS (SELECT 1 FROM pg_constraint c WHERE c.conindid = i.indexrelid);
SELECT format('DROP INDEX %s', name) FROM listing_indexes \gexec

INSERT INTO "Listing" (id, title, "titleVi", description, "descriptionVi", price, "priceUnit", negotiable, location, district, city, lat, lng, condition, images,
  "categoryId", "sellerId", verified, "verifiedAt", "postedAt", views, "savedCount", "contactCount", attributes, "createdAt", "updatedAt", "searchText", status, "listingType",
  "subcategorySlug", "brandSlug", model, year, "sellerTrustScore", "externalId", "rankScore", "areaM2", "previousPrice", "priceDropAt", "affiliateUrl", "facetTokens", "buildingKey")
SELECT pg_temp.cuid('listing' || i), initcap(pg_temp.words('t' || i, 7)), pg_temp.words('v' || i, 8), pg_temp.words('d' || i, 60 + (h % 180)::int), CASE WHEN h % 3 = 0 THEN pg_temp.words('dv' || i, 90) END,
  CASE WHEN c = 7 THEN 0 ELSE round((power(10, 5 + (h % 4000) / 1000.0))::numeric, -3) END, 'VND', h % 5 <> 0,
  'Phường ' || (h % 34), 'Quận ' || (1 + h % 12), (ARRAY['Hồ Chí Minh','Hồ Chí Minh','Hồ Chí Minh','Hà Nội','Đà Nẵng','Ho Chi Minh City'])[1 + (h % 6)::int],
  CASE WHEN h % 7 <> 0 THEN 10.7 + (h % 1000003) / 9999991.0::float8 END, CASE WHEN h % 7 <> 0 THEN 106.6 + (h % 999983) / 9999991.0::float8 END,
  (ARRAY['new','used','like-new',NULL])[1 + (h % 4)::int],
  (SELECT '[' || string_agg('"https://img.example.invalid/listings/' || md5(i::text || k) || '.webp"', ',') || ']' FROM generate_series(1, 2 + (h % 5)::int) k),
  pg_temp.cuid('cat' || c), pg_temp.cuid('seller' || seller), live OR h % 3 = 0, posted, posted, (h % 900)::int, (h % 12)::int, (h % 7)::int,
  '{"bedrooms":' || (h % 4) || ',"bathrooms":' || (1 + h % 3) || ',"color":"' || (h % 9) || '"}', posted, posted + interval '3 days 00:00:00.123',
  lower(pg_temp.words('t' || i, 7) || ' ' || pg_temp.words('v' || i, 8) || ' ho chi minh quan ' || (1 + h % 12)),
  CASE WHEN live THEN 'active' ELSE (ARRAY['hidden','hidden','removed','expired','sold','stale'])[1 + (h % 6)::int] END,
  (ARRAY['sell','sell','rent','service','job'])[1 + (c % 5)], 'sub-' || c || '-' || (h % 8), CASE WHEN h % 2 = 0 THEN 'brand-' || (h % 60) END, CASE WHEN h % 2 = 0 THEN 'M' || (h % 300) END,
  CASE WHEN c = 3 THEN 2005 + (h % 21)::int END, 60 + (seller % 41), 'ext-' || i, (h % 1000003) / 1000003.0::float8, CASE WHEN c = 2 THEN 20 + (h % 1800) / 10.0 END,
  CASE WHEN h % 11 = 0 THEN 9900000 END, CASE WHEN h % 11 = 0 THEN posted END, CASE WHEN h % 13 = 0 THEN 'https://go.example.invalid/' || i END,
  CASE WHEN c = 2 THEN pg_temp.words('f' || i, 14) END, CASE WHEN c = 2 AND h % 2 = 0 THEN 'b-' || (h % 200) END
FROM (SELECT *, pg_temp.h('row' || i) AS h, timestamp '2026-12-20' - (pg_temp.h('p' || i) % 10000000) * interval '1 second' + interval '0.789 seconds' AS posted,
        -- One seller sells mostly one thing; a category is uneven.
        CASE WHEN pg_temp.h('mix' || i) % 10 < 8 THEN 1 + (seller * 7 % 15) ELSE 1 + (power((pg_temp.h('c' || i) % 1000) / 1000.0, 2) * 15)::int END AS c
      FROM plan) p;
SELECT def FROM listing_indexes \gexec

-- Outlines as the app stores them, thinned to 20-250 corners; every sixth area was looked up and not found.
INSERT INTO "GeoBoundary" (key, geojson, found, "fetchedAt")
SELECT CASE WHEN i <= 22 THEN 'district|hồ chí minh|quận ' || i ELSE 'ward|tỉnh ' || (i % 34) || '|xã ' || i END,
  CASE WHEN i % 6 <> 0 THEN jsonb_build_object('type', 'Polygon', 'coordinates', jsonb_build_array((SELECT jsonb_agg(jsonb_build_array(
    round((106 + (i % 97) / 40.0 + 0.05 * cos(2 * pi() * (k % n) / n))::numeric, 7), round((10 + (i % 89) / 15.0 + 0.05 * sin(2 * pi() * (k % n) / n))::numeric, 7)) ORDER BY k)
    FROM generate_series(0, n) k))) END, i % 6 <> 0, now() - (i % 400) * interval '1 day'
FROM (SELECT i, (20 + pg_temp.h('outline' || i) % 230)::int AS n FROM generate_series(1, 3343) i) x;
DROP TABLE pool CASCADE;
VACUUM (ANALYZE);
CHECKPOINT;
