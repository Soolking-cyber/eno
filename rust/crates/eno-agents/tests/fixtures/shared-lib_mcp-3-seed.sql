-- As scripts/rust-login-reads.sql makes it.
CREATE OR REPLACE FUNCTION public.desk_seller_ids(emails text[]) RETURNS SETOF text
LANGUAGE sql STABLE SECURITY DEFINER SET search_path = pg_catalog, pg_temp AS $$
  SELECT s.id FROM public."Seller" s JOIN public."Profile" p ON p.id = s."ownerId" WHERE p.email = ANY (emails) ORDER BY s.id
$$;
SET session_replication_role = replica;
TRUNCATE "Profile","Seller","Category","Listing","TeacherProfile","Conversation","Message","Notification","DealConfirmation","ForumUserBlock","TrustEvent","EnforcementAction",rl_window,rl_cooldown,kv_store CASCADE;
INSERT INTO "Profile"("id","email","displayName","unsubscribeToken","updatedAt","createdAt","lastSeenAt") VALUES ('00000000-0000-4000-8000-000000000001','mai@example.test','Mai','u1','2025-03-04T05:06:07','2025-03-04T05:06:07','2099-01-01');
INSERT INTO "Profile"("id","email","displayName","unsubscribeToken","updatedAt","createdAt","lastSeenAt") VALUES ('00000000-0000-4000-8000-000000000002','q@example.test','Quan','u2','2025-03-04T05:06:07','2025-03-04T05:06:07','2099-01-01');
INSERT INTO "Profile"("id","email","displayName","unsubscribeToken","updatedAt","createdAt","lastSeenAt") VALUES ('00000000-0000-4000-8000-000000000003','ai-review@eno.vn','Seat','u3','2025-03-04T05:06:07','2025-03-04T05:06:07','2099-01-01');
INSERT INTO "Profile"("id","email","displayName","unsubscribeToken","updatedAt","createdAt","lastSeenAt") VALUES ('00000000-0000-4000-8000-000000000004','ai-review-2@eno.vn','SeatTwo','u4','2025-03-04T05:06:07','2025-03-04T05:06:07','2099-01-01');
INSERT INTO "Profile"("id","email","displayName","unsubscribeToken","updatedAt","createdAt","lastSeenAt") VALUES ('00000000-0000-4000-8000-000000000005','desk@example.test','Desk','u5','2025-03-04T05:06:07','2025-03-04T05:06:07','2099-01-01');
INSERT INTO "Seller"("id","name","ownerId","memberSince","avatarColor") VALUES ('s1','Shop s1','00000000-0000-4000-8000-000000000002','2025-03-04T05:06:07','#2');
INSERT INTO "Seller"("id","name","ownerId","memberSince","avatarColor") VALUES ('s2','Shop s2',NULL,'2025-03-04T05:06:07','#2');
INSERT INTO "Seller"("id","name","ownerId","memberSince","avatarColor") VALUES ('s3','Shop s3','00000000-0000-4000-8000-000000000004','2025-03-04T05:06:07','#2');
INSERT INTO "Category"("id","slug","name","nameVi","icon","color") VALUES ('c-bikes','bikes','bikes','bikes','i','c');
INSERT INTO "Listing"("id","title","description","price","images","location","city","categoryId","subcategorySlug","sellerId","verified","negotiable","listingType","updatedAt") VALUES ('l1','Bike l1','d',5000000,'[]','x','x','c-bikes','bicycle','s1',true,true,'sell','2025-03-04T05:06:07');
INSERT INTO "Listing"("id","title","description","price","images","location","city","categoryId","subcategorySlug","sellerId","verified","negotiable","listingType","updatedAt") VALUES ('l2','Bike l2','d',5000000,'[]','x','x','c-bikes','bicycle','s1',true,false,'sell','2025-03-04T05:06:07');
INSERT INTO "Listing"("id","title","description","price","images","location","city","categoryId","subcategorySlug","sellerId","verified","negotiable","listingType","updatedAt") VALUES ('l3','Bike l3','d',5000000,'[]','x','x','c-bikes','bicycle','s2',true,true,'sell','2025-03-04T05:06:07');
INSERT INTO "Listing"("id","title","description","price","images","location","city","categoryId","subcategorySlug","sellerId","verified","negotiable","listingType","updatedAt") VALUES ('l4','Bike l4','d',0,'[]','x','x','c-bikes','bicycle','s1',true,true,'wanted','2025-03-04T05:06:07');
INSERT INTO "Listing"("id","title","description","price","images","location","city","categoryId","subcategorySlug","sellerId","verified","negotiable","listingType","updatedAt") VALUES ('l5','Bike l5','d',18000000,'[]','x','x','c-bikes','bicycle','s3',true,true,'sell','2025-03-04T05:06:07');
INSERT INTO "Seller"("id","name","ownerId","memberSince","avatarColor") VALUES ('sd','Desk','00000000-0000-4000-8000-000000000005','2025-03-04T05:06:07','#2');
