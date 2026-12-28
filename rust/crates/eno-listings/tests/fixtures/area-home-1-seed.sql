TRUNCATE "Listing", "Seller", "Profile", "Category", "Translation" CASCADE;
INSERT INTO "Profile" (id, email, "accountType", "avatarUrl", "unsubscribeToken", "updatedAt") SELECT ('00000000-0000-4000-8000-' || lpad(n::text, 12, '0'))::uuid, mail, kind, face, 't' || n, '2026-01-01' FROM (VALUES
  (1, 'desk@example.test', 'business', NULL), (2, 'biz@example.test', 'business', 'https://eno.vn/a.webp'), (3, 'trusted@example.test', 'individual', NULL), (4, 'personal@example.test', 'individual', 'https://eno.vn/b.webp'),
  (5, 'biz2@example.test', 'business', NULL), (6, 'run@example.test', 'business', NULL)) v(n, mail, kind, face);
INSERT INTO "Seller" (id, "ownerId", name, "trustScore", "reviewCount", "officialPartner", "avatarUrl", "memberSince") SELECT id, CASE WHEN owner IS NOT NULL THEN ('00000000-0000-4000-8000-' || lpad(owner::text, 12, '0'))::uuid END, 'Shop ' || id, trust, 2, id = 'biz', logo, '2026-01-01' FROM (VALUES
  ('desk', 1, 200, NULL), ('biz', 2, 80, 'https://eno.vn/l.webp'), ('trusted', 3, 110, NULL), ('personal', 4, 109, NULL), ('biz2', 5, 80, ''), ('cmt78nvif0000gpq48kvzmxjw', 6, 200, NULL), ('ownerless', NULL, 120, NULL), ('ownerless-low', NULL, 80, NULL)) v(id, owner, trust, logo);
INSERT INTO "Category" (id, name, "nameVi", slug, icon, color) VALUES ('cel', 'Electronics', 'Điện tử', 'electronics', 'i', 'brand'), ('cre', 'Rentals', 'Cho thuê', 'rentals', 'i', 'brand'), ('cte', 'Teachers', 'Giáo viên', 'teachers', 'i', 'brand');
INSERT INTO "Listing" (id, title, "titleVi", description, "descriptionVi", price, "priceUnit", location, district, city, images, "categoryId", "sellerId", verified, status, "affiliateUrl", "urgentUntil", "postedAt", "createdAt", "updatedAt", attributes, "previousPrice", "priceDropAt", "listingType", views)
SELECT id, title, vi, 'Text ' || id, CASE WHEN n % 2 = 0 THEN 'Chữ ' || id END, price, 'VND', 'Thu Duc', CASE WHEN n % 3 = 0 THEN 'District 7' END, 'Ho Chi Minh City', images, cat, seller, ok, status, link, urgent::timestamp, posted::timestamp, '2026-01-01', '2026-01-01', attrs, prev, dropped::timestamp, kind, n
FROM (VALUES
  (1, 'a', 'iPhone 15 used', NULL, 12000000, '["https://x.test/a.webp","b"]', 'cel', 'biz', true, 'active', NULL, NULL, '2026-01-01', NULL, NULL, NULL, 'sell'),
  (2, 'b', 'Bán tủ lạnh Samsung cũ', '', 0.5, '[]', 'cel', 'biz', true, 'active', NULL, '2099-01-01', '2099-01-01', '{"beds":2,"a":1.50,"b":null}', 13000000, '2099-01-01', 'sell'),
  (3, 'c', '가구 판매', 'Bán đồ nội thất', 9999999.125, 'broken', 'cre', 'biz2', true, 'active', '', '2000-01-01', '2026-01-01', '{', 1, '2000-01-01', 'rent'),
  (4, 'sold', 'Sofa', NULL, 1, '[]', 'cel', 'biz', true, 'sold', NULL, NULL, '2026-01-01', NULL, NULL, NULL, 'sell'),
  (5, 'hidden', 'Sofa', NULL, 1, '[]', 'cel', 'biz', false, 'active', NULL, NULL, '2026-01-01', NULL, NULL, NULL, 'sell'),
  (6, 'linked', 'Sofa', NULL, 1, '[]', 'cel', 'biz', true, 'active', 'https://partner.test/x', NULL, '2026-01-01', NULL, NULL, NULL, 'sell'),
  (7, 'blank-link', 'Sofa', 'Ghế sofa', 100, '["x"]', 'cel', 'biz', true, 'active', '', NULL, '2026-01-01', NULL, NULL, NULL, 'sell'),
  (8, 'desk-row', 'Sofa', NULL, 1, '[]', 'cel', 'desk', true, 'active', NULL, NULL, '2026-01-01', NULL, NULL, NULL, 'sell'),
  (9, 'teacher', 'Dạy tiếng Anh', NULL, 1, '[]', 'cte', 'biz', true, 'active', NULL, NULL, '2026-01-01', NULL, NULL, NULL, 'teacher'),
  (10, 'personal', 'Sofa', NULL, 1, '[]', 'cel', 'personal', true, 'active', NULL, NULL, '2026-01-01', NULL, NULL, NULL, 'sell'),
  (11, 'trusted', 'Studio in Thao Dien', 'Studio in Thao Dien', 7000000, '["y"]', 'cre', 'trusted', true, 'active', NULL, NULL, '2099-01-01', NULL, NULL, NULL, 'rent'),
  (12, 'run', 'Sofa', NULL, 1, '[]', 'cel', 'cmt78nvif0000gpq48kvzmxjw', true, 'active', NULL, NULL, '2026-01-01', NULL, NULL, NULL, 'sell'),
  (13, 'own-hi', 'Thảo Điền, Quận 2', NULL, 5, '[]', 'cre', 'ownerless', true, 'active', NULL, NULL, '2026-01-01', NULL, NULL, NULL, 'rent'),
  (14, 'own-lo', 'Sofa', NULL, 1, '[]', 'cel', 'ownerless-low', true, 'active', NULL, NULL, '2026-01-01', NULL, NULL, NULL, 'sell'),
  (15, 'bad-pictures', 'Sofa', NULL, 1, '{}', 'cel', 'biz', true, 'active', NULL, NULL, '2026-01-01', NULL, NULL, NULL, 'sell'),
  (16, 'Under_score-9', 'Продам велосипед', NULL, 3, '["z"]', 'cel', 'biz2', true, 'active', NULL, NULL, '2026-01-01', NULL, NULL, NULL, 'sell'),
  (17, 'xxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxxx', 'Bàn làm việc', NULL, 4, '[]', 'cel', 'biz', true, 'active', NULL, NULL, '2026-01-01', NULL, NULL, NULL, 'sell')
) v(n, id, title, vi, price, images, cat, seller, ok, status, link, urgent, posted, attrs, prev, dropped, kind);
INSERT INTO "Listing" (id, title, description, price, location, city, images, "categoryId", "sellerId", verified, status, "updatedAt", "postedAt", "createdAt")
SELECT 'id' || lpad(g::text, 2, '0'), 'Chair ' || g, 't', g, 'x', 'Ho Chi Minh City', '[]', 'cel', 'biz', true, 'active', '2026-01-01', '2026-01-01', '2026-01-01' FROM generate_series(0, 29) g;
INSERT INTO "Translation" (id, hash, target, value) SELECT CASE WHEN l.machine THEN 'c' || lpad(t.n::text || l.n::text, 24, '0') WHEN l.g THEN 'gemma1_' || t.n || l.n ELSE 'tr_' || t.n || '_' || l.n END,
  t.h, l.lang, l.lang || ': ' || t.s
FROM (VALUES ('iPhone 15 used', '478266721de40bcb36e9b62411e438fcd4a11734', 1), ('Bán tủ lạnh Samsung cũ', 'eae7a28ff5ff8689ce146df3afd4dae0ad97c925', 2), ('가구 판매', '69ba102a4722e90701c12c9087948ec39d59162f', 3), ('Sofa', '7cde12e5f821f92e8df141148b8753711dd1b1b0', 4), ('Studio in Thao Dien', '5088bc2e102f0be5f8a485dac8ac594fb8c9ac36', 5), ('Thảo Điền, Quận 2', '9406e2cd7d33c8334baf9f5c1524d4a81d0a055a', 6), ('Bàn làm việc', '5e085a164aa00724629aa7dca6dcce2b96d47599', 7)) t(s, h, n),
  (VALUES (1, 'en', false, false), (2, 'ko', true, false), (3, 'vi', false, false), (4, 'zh-Hant', true, false), (5, 'th', false, true), (6, 'fil', false, true)) l(n, lang, machine, g)
WHERE (t.n + l.n) % 5 <> 0;
INSERT INTO "Translation" (id, hash, target, value) VALUES ('tr_empty', '7a90bfeaf5c807b77b45f3f0a9654bfe376c8181', 'ko', ''), ('tr_he', '7cde12e5f821f92e8df141148b8753711dd1b1b0', 'he', 'checked he');
