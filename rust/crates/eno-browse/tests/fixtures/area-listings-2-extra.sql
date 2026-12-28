TRUNCATE publish_funnel;
TRUNCATE rl_window;
INSERT INTO "Profile" (id, email, "unsubscribeToken", phone, "enforcementState", "updatedAt") VALUES ('00000000-0000-4000-8000-000000000001', 'p1@example.test', 'u1', NULL, 'good_standing', '2026-01-01'), ('00000000-0000-4000-8000-000000000002', 'p2@example.test', 'u2', NULL, 'held', '2026-01-01'), ('00000000-0000-4000-8000-000000000003', 'p3@example.test', 'u3', NULL, 'good_standing', '2026-01-01');
INSERT INTO "Seller" (id, name, "ownerId", "trustScore") VALUES ('mine', 'Mine', '00000000-0000-4000-8000-000000000001', 100), ('theirs', 'Theirs', '00000000-0000-4000-8000-000000000002', 100);
INSERT INTO "Seller" (id, name, "ownerId", phone, "trustScore") VALUES ('guest', 'Guest', NULL, '+84900000009', 100), ('taken', 'Taken', NULL, '+84900000008', 100);
UPDATE "Seller" SET phone = '+84900000007' WHERE id = 'theirs';
