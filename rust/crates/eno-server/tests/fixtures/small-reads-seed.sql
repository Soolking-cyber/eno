-- After area-concierge-5-seed.sql: what the small reads show beside listings, a chat with an open offer, and a session for each person.
TRUNCATE "Conversation", "Message", "Notification", "Review", "SavedListing", "Translation", "PriceChange", rum_daily, rl_window, rl_cooldown, kv_store CASCADE;
DELETE FROM auth.sessions;
UPDATE "Profile" SET "lastSeenAt" = '2099-01-01', "accountType" = 'individual', "tosAcceptedAt" = '2026-03-04';
INSERT INTO "Profile"("id","email","displayName","unsubscribeToken","updatedAt","createdAt","lastSeenAt") VALUES ('00000000-0000-4000-8000-000000000010','p10@example.test','P10','u10','2026-03-04T05:06:07.089','2026-03-04T05:06:07.089','2099-01-01');
INSERT INTO auth.users(id) SELECT id FROM "Profile" ON CONFLICT DO NOTHING;
INSERT INTO auth.sessions(id, user_id) SELECT id, id FROM "Profile";
UPDATE "Brand" SET "logoPath" = '<?xml version="1.0"?><svg viewBox="0 0 8 8" xmlns="http://w3.org"><path d="M0 0h8v8z"/></svg>', status = 'active' WHERE id = 'b1';
UPDATE "Brand" SET "logoPath" = '<svg/onload=x()><path d="M0 0"/></svg>' WHERE id = 'b2';
UPDATE "Seller" SET "trustScore" = 120, "reviewCount" = 3, rating = 4.7, bio = 'Homes', location = 'Quận 1', "responseRate" = 90, "responseTime" = 'within an hour', "responseMetricAt" = '2026-03-04' WHERE id = 's1';
UPDATE "Profile" SET "avatarUrl" = 'https://x.test/face.webp' WHERE id = '00000000-0000-4000-8000-000000000001';
UPDATE "Profile" SET "accountType" = 'business', "avatarUrl" = 'https://x.test/owner.webp' WHERE id = '00000000-0000-4000-8000-000000000003';
UPDATE "Seller" SET "taxCode" = '0300588569', "taxRegisteredName" = 'SHOP  3', "taxActive" = true, "taxCheckedAt" = now() - interval '1 day', "verifiedUntil" = now() + interval '30 days',
  "verifiedIdentityHash" = 'dc5891d319314fd9f71846197dab05f3aad86c9dbfcf942947d67e85c656d877' WHERE id = 's3';
INSERT INTO "Handle"("handle","sellerId") VALUES ('shop-one','s1');
INSERT INTO "Conversation"("id","listingId","buyerProfileId","sellerId","sellerProfileId","lastMessageAt","lastMessageText","buyerUnread","sellerUnread","createdAt") VALUES
  ('chat-one','e1','00000000-0000-4000-8000-000000000001','s3','00000000-0000-4000-8000-000000000003','2026-03-10T00:00:02','Offer',2,0,'2026-03-10T00:00:00'),
  ('chat-two','r1','00000000-0000-4000-8000-000000000003','s1','00000000-0000-4000-8000-000000000001','2026-03-09T00:00:01','Hello, I would like to see the studio on Saturday morning if that is fine with you, and to know what the deposit is please',0,1,'2026-03-09T00:00:00'),
  ('chat-old','e2','00000000-0000-4000-8000-000000000001','s3','00000000-0000-4000-8000-000000000003','2026-03-08T00:00:01','Seen',0,0,'2026-03-08T00:00:00');
INSERT INTO "Message"("id","conversationId","senderProfileId","body","kind","offerAmount","offerStatus","createdAt") VALUES
  ('m-1','chat-one','00000000-0000-4000-8000-000000000001','Is the phone still for sale?','text',NULL,NULL,'2026-03-10T00:00:00'),
  ('m-2','chat-one','00000000-0000-4000-8000-000000000003','It is','text',NULL,NULL,'2026-03-10T00:00:01'),
  ('m-3','chat-one','00000000-0000-4000-8000-000000000003','How about this','offer',15000000,'pending','2026-03-10T00:00:02'),
  ('m-4','chat-two','00000000-0000-4000-8000-000000000003','Hello, I would like to see the studio on Saturday morning if that is fine with you, and to know what the deposit is please','text',NULL,NULL,'2026-03-09T00:00:01'),
  ('m-5','chat-old','00000000-0000-4000-8000-000000000003','Seen','text',NULL,NULL,'2026-03-08T00:00:01');
INSERT INTO "Review"("id","sellerId","author","rating","text","authorProfileId","conversationId","basis","createdAt") VALUES
  ('rev-1','s1','Ann',5,'Good','00000000-0000-4000-8000-000000000004',NULL,'rental','2026-03-05'), ('rev-2','s1','Old site',4,'Fine',NULL,NULL,'rental','2026-03-06'),
  ('rev-3','s1','Bo',5,'Quick',NULL,'chat-two',NULL,'2026-03-04'), ('rev-4','s1','Cy',3,'So so',NULL,NULL,NULL,'2026-03-07');
INSERT INTO "SavedListing"("profileId","listingId","createdAt") VALUES ('00000000-0000-4000-8000-000000000001','e1','2026-03-05'), ('00000000-0000-4000-8000-000000000001','r2','2026-03-06'), ('00000000-0000-4000-8000-000000000001','r3','2026-03-07'), ('00000000-0000-4000-8000-000000000001','t1','2026-03-08');
-- A crowd, so that there is something to ask about: homes, motorbikes to rent and to buy, phones. No two at the same time or of the same rank.
INSERT INTO "Category"("id","slug","name","nameVi","icon","color") VALUES ('c-vehicles','vehicles','Vehicles','vehicles vi','i','c');
INSERT INTO "Listing"("id","title","description","price","location","city","district","images","categoryId","sellerId","verified","updatedAt","createdAt","postedAt","rankScore","subcategorySlug","listingType","priceUnit","condition","attributes","facetTokens","searchText")
SELECT kind || n, name || ' ' || n, 'd', low + step * n, 'Ho Chi Minh City', CASE WHEN n % 7 = 0 THEN 'Hà Nội' ELSE 'Hồ Chí Minh' END,
       CASE WHEN n % 7 = 0 THEN NULL ELSE ('{Quận 1,Quận 7,Quận Bình Thạnh,Quận 3,Quận 7}'::text[])[1 + n % 5] END, '["https://x.test/a.webp"]', category, 's2', true,
       '2026-03-04', t.at, t.at, -n - rank, shelf, deal, unit, CASE WHEN category IN ('c-electronics', 'c-vehicles') THEN CASE WHEN n % 3 = 0 THEN 'new' ELSE 'used' END END,
       json_build_object('bedrooms', (1 + n % 3)::text, 'rentalPeriod', CASE WHEN n % 4 = 0 THEN 'daily' ELSE 'monthly' END)::text,
       '|bedrooms:' || 1 + n % 3 || '|rentalPeriod:' || CASE WHEN n % 4 = 0 THEN 'daily' ELSE 'monthly' END || '|', lower(name) || ' ' || n
  FROM (VALUES ('apt', 'Apartment', 'c-rentals', 'apartment-rental', 'rent', 'VND/month', 5000000, 700000, 40, 0.1), ('house', 'House', 'c-rentals', 'house-rental', 'rent', 'VND/month', 12000000, 2000000, 25, 0.2),
               ('mr', 'Honda rental', 'c-rentals', 'motorbike-rental', 'rent', 'VND/day', 100000, 10000, 30, 0.3), ('mb', 'Honda', 'c-vehicles', 'motorbike', 'sell', '', 9000000, 1000000, 4, 0.4),
               ('ph', 'iPhone', 'c-electronics', 'phones-tablets', 'sell', '', 2000000, 500000, 30, 0.5)) AS k(kind, name, category, shelf, deal, unit, low, step, most, rank),
       generate_series(1, k.most) n, LATERAL (SELECT timestamp '2026-02-20' - n * interval '1 hour' - rank * interval '100 minutes' AS at) t;
