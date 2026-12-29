-- People: 1 and 2 are verified adults, 3 is nobody in particular, 4 is of the team, 5 is a review seat, 6 a teacher, 7 owns the hidden desk,
-- 8 was born in 2010 and 9 in 2009. Every shop is `s` and its owner's number.
DO $$ BEGIN
  IF to_regclass('public.call_config_away') IS NOT NULL THEN DROP TABLE IF EXISTS public.call_config; ALTER TABLE public.call_config_away RENAME TO call_config; END IF;
  IF EXISTS (SELECT 1 FROM information_schema.columns WHERE table_name = 'call_config' AND column_name = 'video_away') THEN ALTER TABLE public.call_config RENAME COLUMN video_away TO video; END IF;
  IF to_regclass('public."Notification_away"') IS NOT NULL THEN ALTER TABLE public."Notification_away" RENAME TO "Notification"; END IF;
  ALTER TABLE public.call_config DROP CONSTRAINT IF EXISTS call_config_mode_check, DROP CONSTRAINT IF EXISTS call_config_relay_check;
END $$;
DELETE FROM public.call_session;
DELETE FROM public.call_lock;
DELETE FROM public.call_negotiation;
DELETE FROM public.call_signal_key;
DELETE FROM public.call_abandon;
DELETE FROM public.call_consent;
DELETE FROM public.call_config;
DELETE FROM realtime.messages;
DELETE FROM public.rl_window;
DELETE FROM public.identity_verifications;
DELETE FROM public."ForumUserBlock";
DELETE FROM public."Notification";
DELETE FROM public."Conversation";
DELETE FROM public."TeacherProfile";
DELETE FROM public."Listing";
DELETE FROM public."Seller";
DELETE FROM public."Category";
DELETE FROM public."Profile";
INSERT INTO public."Profile" (id, email, "displayName", "avatarUrl", "createdAt", "updatedAt")
SELECT ('00000000-0000-4000-8000-00000000000' || n)::uuid, email, name, avatar, '2026-01-02 03:04:05.678', now() FROM (VALUES
  (1, 'one@example.test', 'Lan', 'https://example.test/a.png'), (2, 'two@example.test', 'Bình 😀', ''), (3, 'three.x@example.test', NULL, NULL),
  (4, 'staff@example.test', '', NULL), (5, 'App-Review@eno.vn', 'Seat', NULL), (6, NULL, NULL, NULL), (7, 'desk@example.test', 'Desk', NULL),
  (8, '@example.test', NULL, NULL), (9, '😀x@example.test', NULL, NULL)) p(n, email, name, avatar);
INSERT INTO public.identity_verifications (id, "profileId", tier, method, status, "decidedAt", "subjectHash", "birthYear", nationality)
SELECT 'v' || n, ('00000000-0000-4000-8000-00000000000' || n)::uuid, 'B', 'manual', 'verified', '2026-01-02', lpad(n::text, 64, '0'), born, 'FRA'
FROM (VALUES (1, NULL), (2, 1990), (5, NULL), (6, 2007), (8, 2010), (9, 2009)) v(n, born);
INSERT INTO public."Seller" (id, name, "ownerId")
SELECT 's' || n, 'Shop', ('00000000-0000-4000-8000-00000000000' || n)::uuid FROM generate_series(1, 9) n;
INSERT INTO public."Seller" (id, name) SELECT id, 'Desk' FROM unnest(ARRAY['free', 'eno-support-desk', 'eno-support-desk-forum', 'eno-rental-desk', 'eno-rental-desk-forum', 'eno-jobs-desk']) id;
INSERT INTO public."Category" (id, name, "nameVi", slug, icon, color) VALUES ('plain', 'Things', 'Đồ', 'things', 'i', 'c'), ('visa', 'Visa', 'Visa', 'services', 'i', 'c');
INSERT INTO public."Listing" (id, title, description, price, location, city, images, "categoryId", "subcategorySlug", "listingType", "sellerId", "updatedAt")
SELECT id, 'T', 'D', 1, 'L', 'C', '[]', category, sub, type, seller, now() FROM (VALUES
  ('l2', 'plain', NULL, 'sell', 's2'), ('l2b', 'plain', NULL, 'rent', 's2'), ('visa', 'visa', 'visa-legal', 'sell', 's2'), ('permits', 'visa', 'legal-permits', 'sell', 's2'),
  ('teacher', 'plain', NULL, 'teacher', 's6'), ('l7', 'plain', NULL, 'sell', 's7'), ('l5', 'plain', NULL, 'job', 's5'), ('l4', 'plain', NULL, 'sell', 's4'),
  ('l6', 'plain', NULL, 'sell', 's6'), ('free', 'plain', NULL, 'sell', 'free'), ('desk', 'plain', NULL, 'rent', 'eno-rental-desk'), ('l2c', 'plain', NULL, 'sell', 's2')) l(id, category, sub, type, seller);
INSERT INTO public."Conversation" (id, "listingId", "buyerProfileId", "sellerId", "sellerProfileId", "visaApplicationId", "lastMessageAt", "sellerDeletedAt")
SELECT id, listing, ('00000000-0000-4000-8000-00000000000' || buyer)::uuid, seller, ('00000000-0000-4000-8000-00000000000' || other)::uuid, visa::uuid, '2026-02-03', '2026-02-04' FROM (VALUES
  ('c12', 'l2', 1, 's2', 2, NULL), ('c32', 'l2', 3, 's2', 2, NULL), ('c42', 'l2', 4, 's2', 2, NULL), ('c82', 'l2', 8, 's2', 2, NULL), ('c92', 'l2', 9, 's2', 2, NULL),
  ('c22', 'l2', 2, 's2', 2, NULL), ('rent', 'l2b', 1, 's2', 2, NULL), ('visa', 'visa', 1, 's2', 2, NULL), ('permits', 'permits', 1, 's2', 2, NULL),
  ('app', 'l2c', 1, 's2', 2, '77777777-7777-4777-8777-777777777777'), ('t1', 'teacher', 1, 's6', 6, NULL), ('t3', 'teacher', 3, 's6', 6, NULL), ('t5', 'teacher', 5, 's6', 6, NULL),
  ('t4', 'teacher', 4, 's6', 6, NULL), ('job6', 'l5', 6, 's5', 5, NULL), ('job1', 'l5', 1, 's5', 5, NULL), ('c17', 'l7', 1, 's7', 7, NULL), ('c14', 'l4', 1, 's4', 4, NULL),
  ('c34', 'l4', 3, 's4', 4, NULL), ('c56', 'l6', 5, 's6', 6, NULL), ('free', 'free', 1, 'free', NULL, NULL), ('desk', 'desk', 1, 'eno-rental-desk', 4, NULL),
  ('rental', NULL, 1, 'eno-rental-desk', 4, NULL), ('rentalf', NULL, 1, 'eno-rental-desk-forum', 4, NULL), ('jobs', NULL, 6, 'eno-jobs-desk', 4, NULL), ('jobs1', NULL, 1, 'eno-jobs-desk', 2, NULL),
  ('support', NULL, 1, 'eno-support-desk', 4, NULL), ('supportf', NULL, 1, 'eno-support-desk-forum', 4, NULL), ('lost', NULL, 1, 's2', 2, NULL), ('bad name!', 'l2c', 9, 's2', 2, NULL)
) c(id, listing, buyer, seller, other, visa);
INSERT INTO public."TeacherProfile" (id, "profileId", "fullName", headline, nationality, "currentCity", "consentPublicAt", "updatedAt")
VALUES ('t6', '00000000-0000-4000-8000-000000000006', 'T', 'H', 'FRA', 'C', now(), now());
INSERT INTO public.call_config (id, mode) VALUES (1, 'all');
