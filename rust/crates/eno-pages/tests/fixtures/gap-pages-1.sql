TRUNCATE "Profile","Seller","Category","Listing","Brand","Handle","Conversation","Message",whatsapp_inbound,"Feedback","Report",
  "DisputeMessage","School","SchoolAlias","SchoolReview","SchoolEmployment","SchoolReport","SchoolSuggestion","SchoolProofKey",
  "SchoolAwardYear",identity_verifications,"SellerVerification" CASCADE;
INSERT INTO "Profile"("id","email","displayName","unsubscribeToken","updatedAt","createdAt","enforcementState") VALUES
 ('00000000-0000-0000-0000-000000000000','desk@example.com','Desk','t0',now(),'2020-01-01','good_standing'),
 ('00000000-0000-0000-0000-000000000001','a@example.com','Buyer A','t1',now(),'2020-01-02','good_standing'),
 ('00000000-0000-0000-0000-000000000002','b@example.com','','t2',now(),'2020-01-03','warned'),
 ('00000000-0000-0000-0000-000000000003',NULL,NULL,'t3',now(),now(),'good_standing'),
 ('00000000-0000-0000-0000-000000000004',NULL,'Person Four','t4',now(),'2021-12-31 23:30:00','suspended'),
 ('00000000-0000-0000-0000-000000000005',NULL,'Owner Five','t5',now(),'2023-03-03 03:03:03.003','good_standing'),
 ('00000000-0000-0000-0000-000000000006',NULL,'Buyer Six','t6',now(),'2022-05-05 05:05:05.555','good_standing'),
 ('00000000-0000-0000-0000-000000000007','hidden@example.com','Hidden Desk','t7',now(),'2020-01-07','good_standing');
INSERT INTO "Seller"("id","ownerId","name") VALUES
 ('eno-support-desk','00000000-0000-0000-0000-000000000000','eno support'),
 ('s1','00000000-0000-0000-0000-000000000005','Shop One'),
 ('s2',NULL,'Gone Shop'),('s3',NULL,''),('sdesk','00000000-0000-0000-0000-000000000007','Hidden desk');
INSERT INTO "Category"("id","name","nameVi","slug","icon","color") VALUES
 ('c1','Electronics','Dien tu','electronics','i','#000'),('c2','Rentals','Thue','rentals','i','#000'),
 ('c3','Home','Nha','home','i','#000'),('ct','Teachers','GV','teachers','i','#000');
INSERT INTO "Listing"("id","title","description","price","location","images","categoryId","sellerId","updatedAt","verified","status","brandSlug","listingType","postedAt","city") VALUES
 ('l1','Phone','d',1,'x','[]','c1','s1',now(),true,'active','apple','sell',now(),'c'),
 ('l2','Phone 2','d',1,'x','[]','c2','s1',now(),true,'active','apple','rent',now(),'c'),
 ('l3','Phone 3','d',1,'x','[]','c2','s1',now(),true,'active','apple','rent','2020-01-01','c'),
 ('l4','Car','d',1,'x','[]','c2','s1',now(),true,'active','zed','rent','2020-01-01','c'),
 ('l5','Tie A','d',1,'x','[]','c3','s1',now(),true,'active','anh','sell','2020-01-01','c'),
 ('l6','Tie B','d',1,'x','[]','c1','s1',now(),true,'active','anh','sell','2020-01-01','c'),
 ('l7','Teacher','d',1,'x','[]','ct','s3',now(),true,'active','teach','sell',now(),'c'),
 ('l8','Waiting','d',1,'x','[]','c1','s1',now(),false,'active','apple','sell',now(),'c'),
 ('l9','Waiting teacher','d',1,'x','[]','ct','s3',now(),false,'active',NULL,'sell',now(),'c'),
 ('l10','Hidden','d',1,'x','[]','c1','s2',now(),false,'hidden',NULL,'sell','2020-01-01','c');
INSERT INTO "Listing"("id","title","description","price","location","images","categoryId","sellerId","updatedAt","verified","status","brandSlug","city") VALUES
 ('l13','Untie','d',1,'x','[]','c3','s1',now(),true,'active','anh','c'),
 ('l11','Desk','d',1,'x','[]','c1','sdesk',now(),true,'active','zulu','c'),
 ('l12','Desk waiting','d',1,'x','[]','c1','sdesk',now(),false,'active',NULL,'c');
INSERT INTO "Brand"("id","slug","name","normalized","status","iconSlug","logoPath") VALUES
 ('b1','apple','Apple','apple','active','apple',NULL),('b2','zed','zed','zed','active',NULL,'<svg/>'),
 ('b3','anh','Ánh','anh','active',NULL,NULL),('b4','teach','Teach','teach','active',NULL,NULL),
 ('b5','off','Off','off','merged',NULL,NULL),('b6','zulu','Zulu','zulu','active',NULL,NULL),('b7','bare','bare','bare','active',NULL,NULL);
INSERT INTO "Handle"("handle","profileId","sellerId") VALUES
 ('person_a','00000000-0000-0000-0000-000000000004',NULL),('shop_b',NULL,'s1'),
 ('profile_shop','00000000-0000-0000-0000-000000000005',NULL),('apple',NULL,'s3'),
 ('hidden_shop',NULL,'sdesk'),('hidden_owner','00000000-0000-0000-0000-000000000007',NULL),('gone_shop',NULL,'s2');
INSERT INTO "Conversation"("id","listingId","buyerProfileId","sellerId","lastMessageAt","lastMessageText","sellerUnread") VALUES
 ('d1',NULL,'00000000-0000-0000-0000-000000000001','eno-support-desk','2026-01-10','last one',3),
 ('d2',NULL,'00000000-0000-0000-0000-000000000002','eno-support-desk','2026-01-09','we wrote',0),
 ('d3',NULL,'00000000-0000-0000-0000-000000000003','eno-support-desk','2026-01-08',NULL,0),
 ('d4',NULL,'00000000-0000-0000-0000-000000000004','eno-support-desk','2026-01-07','gone text',1),
 ('d5',NULL,'00000000-0000-0000-0000-000000000005','eno-support-desk','2026-01-06','fallback text',0),
 ('d6',NULL,'00000000-0000-0000-0000-000000000006','eno-support-desk','2026-01-05','many',7),
 ('o1','l1','00000000-0000-0000-0000-000000000002','s1','2026-01-11','offer',2),
 ('o2',NULL,'00000000-0000-0000-0000-000000000003','s3','2026-01-11',NULL,0);
INSERT INTO "Message"("id","conversationId","senderProfileId","body","kind","offerAmount","offerStatus","deletedAt","createdAt") VALUES
 ('m1','d1','00000000-0000-0000-0000-000000000001','hello','text',NULL,NULL,NULL,'2026-01-10 01:00'),
 ('m2','d1','00000000-0000-0000-0000-000000000000','hi','text',NULL,NULL,NULL,'2026-01-10 02:00'),
 ('m3','d1','00000000-0000-0000-0000-000000000001','removed words','text',NULL,NULL,'2026-01-10 04:00','2026-01-10 03:00'),
 ('m4','d2','00000000-0000-0000-0000-000000000000','we wrote','text',NULL,NULL,NULL,'2026-01-09'),
 ('m5','d4','00000000-0000-0000-0000-000000000004','gone','text',NULL,NULL,'2026-01-07','2026-01-07'),
 ('m6','d5','00000000-0000-0000-0000-000000000005','','text',NULL,NULL,NULL,'2026-01-06'),
 ('o1a','o1','00000000-0000-0000-0000-000000000002','💰 Offered 5₫','offer',5,'pending',NULL,'2026-01-11 01:00'),
 ('o1b','o1','00000000-0000-0000-0000-000000000005','no','text',NULL,NULL,'2026-01-12','2026-01-11 02:00');
INSERT INTO "Message"("id","conversationId","senderProfileId","body","createdAt")
 SELECT 'x'||lpad(i::text,3,'0'),'d6','00000000-0000-0000-0000-000000000006','n'||i, timestamp '2026-01-05' - (300-i)*interval '1 second' FROM generate_series(1,250) i;
INSERT INTO whatsapp_inbound("wamid","profileId","conversationId","waId","createdAt") VALUES
 ('w1','00000000-0000-0000-0000-000000000001','d1','84000000001','2026-01-10 01:00'),
 ('w2','00000000-0000-0000-0000-000000000001','d1','84000000002','2026-01-10 03:00'),
 ('w3','00000000-0000-0000-0000-000000000003','d3','84000000003','2026-01-08');
INSERT INTO "Feedback"("id","kind","message","email","url","status","createdAt") VALUES
 ('f1','business',E'Business: Acme \nPhone/Zalo: +84000000000\nPage language: vi\nWebsite: https://a.example\nEmail: m@example.com',NULL,NULL,'open','2026-01-01'),
 ('f2','business',E'Business:   \nWebsite: w\r\nEmail: z@example.com\r\n',NULL,'','contacted','2026-01-02'),
 ('f3','business','Website:nospace',NULL,NULL,'resolved','2026-01-03'),
 ('f4','business',E'x Business: no\nBusiness: ﻿ Yes\u00a0','',NULL,'weird','2026-01-04'),
 ('f5','business','',NULL,'u','declined','2026-01-05'),
 ('f6','business','Email: q@example.com','col@example.com',NULL,'imported','2026-01-02'),
 ('f7','business','',NULL,NULL,'open','2026-01-09 09:09:09.009'),
 ('f8','bug','Business: not a lead',NULL,NULL,'open','2026-01-09');
INSERT INTO "Report"("id","reason","detail","status","targetProfileId","targetSellerId","aiAnalysis","aiAnalyzedAt","resolvedBy","resolvedAt","appealedAt","evidenceUntil","createdAt") VALUES
 ('r1','scam','d','open','00000000-0000-0000-0000-000000000002','s1','{"verdict":"x","n":1}','2026-01-02',NULL,NULL,'2026-01-03','2099-01-01','2026-01-01'),
 ('r2','spam',NULL,'confirmed','00000000-0000-0000-0000-000000000002',NULL,'{broken','2026-01-02','a','2026-01-04',NULL,NULL,'2026-01-01'),
 ('r3','spam',NULL,'confirmed',NULL,'s1','null','2026-01-02',NULL,NULL,NULL,NULL,'2026-01-01'),
 ('r4','other',NULL,'dismissed',NULL,NULL,'{"a":1}',NULL,'withdrawn-by-reporter',NULL,NULL,NULL,'2026-01-01'),
 ('r5','other',NULL,'open',NULL,'',NULL,'2026-01-02',NULL,NULL,NULL,NULL,'2026-01-01');
INSERT INTO "Report"("id","reason","status","reporterProfileId","conversationId","listingId","createdAt") VALUES
 ('r6','scam','dismissed','00000000-0000-0000-0000-000000000005','o1','l1','2026-01-01');
INSERT INTO "School"("id","slug","name","kind","website","status","updatedAt") VALUES
 ('h1','alpha','Alpha School','international_school','https://alpha.example','active',now()),
 ('h2','beta','beta centre','language_centre',NULL,'active',now()),
 ('h3','gamma','Gamma','language_centre',NULL,'hidden',now());
INSERT INTO "SchoolAlias"("alias","schoolId") VALUES ('alpha','h1'),('alpha school','h1'),('beta','h2'),('gam','h3'),('gamma academy','h3');
INSERT INTO "SchoolReview"("id","schoolId","profileId","current","tenure","role","employment","leftYear","district","pros","cons","advice","goodTags","badTags","payAmount","payCurrency","payPeriod","payVnd","fxRate","fxDate","status","flags","replyText","submittedAt","createdAt","updatedAt") VALUES
 ('v1','h1','00000000-0000-0000-0000-000000000001',true,'lt1','teacher','full_time',NULL,NULL,'pros of twenty letters','cons of twenty letters',NULL,'{a,b}','{}',NULL,NULL,NULL,NULL,NULL,NULL,'pending','{f}',NULL,'2026-01-01','2026-01-01','2026-01-01'),
 ('v2','h1','00000000-0000-0000-0000-000000000002',false,'lt1','teacher','full_time',2024,'d1','pros of twenty letters','cons of twenty letters','adv','{}','{z}',130,'USD','month',3250000,25000,'2026-01-01','pending','{}','reply','2026-01-01','2026-01-01','2026-01-05'),
 ('v3','h2','00000000-0000-0000-0000-000000000001',true,'lt1','teacher','full_time',NULL,NULL,'pros of twenty letters','cons of twenty letters',NULL,'{}','{}',NULL,NULL,NULL,NULL,NULL,NULL,'pending','{}',NULL,'2026-01-01','2026-01-01','2025-12-01'),
 ('v4','h2','00000000-0000-0000-0000-000000000002',true,'lt1','teacher','full_time',NULL,NULL,'pros of twenty letters','cons of twenty letters',NULL,'{}','{}',200000,'VND','hour',200000,NULL,NULL,'published','{}',NULL,'2026-01-01','2026-01-01','2026-01-01'),
 ('v5','h3','00000000-0000-0000-0000-000000000004',true,'lt1','teacher','full_time',NULL,NULL,'pros of twenty letters','cons of twenty letters',NULL,'{}','{}',5000000,'VND','month',5000000,NULL,NULL,'pending','{}',NULL,'2026-01-01','2026-01-01','2026-01-01');
INSERT INTO "SchoolEmployment"("id","schoolId","profileId","method","status","linkedinUrl","linkedinHash","challenge","flags","purgeAt","createdAt","updatedAt") VALUES
 ('e1','h1','00000000-0000-0000-0000-000000000002','linkedin','verified',NULL,'h1',NULL,'{}',NULL,'2026-01-01','2026-01-01'),
 ('e2','h1','00000000-0000-0000-0000-000000000001','linkedin','pending','https://l.example/a','h','code','{x}','2099-01-01','2026-01-01','2026-01-03'),
 ('e3','h2','00000000-0000-0000-0000-000000000001','linkedin','pending',NULL,'h2',NULL,'{}','2020-01-01','2026-01-01','2026-01-02'),
 ('e4','h3','00000000-0000-0000-0000-000000000004','linkedin','rejected',NULL,NULL,NULL,'{}',NULL,'2026-01-01','2026-01-01'),
 ('e5','h2','00000000-0000-0000-0000-000000000002','linkedin','pending',NULL,'h3',NULL,'{}','2099-01-01','2026-01-01','2026-01-02');
INSERT INTO "SchoolProofKey"("kind","hash","profileId","rejectedAt") VALUES
 ('linkedin',repeat('a',64),'00000000-0000-0000-0000-000000000001',NULL),('linkedin',repeat('b',64),'00000000-0000-0000-0000-000000000004','2026-01-01');
INSERT INTO "SchoolReport"("id","schoolId","reviewId","kind","reporterProfileId","reason","detail","contactEmail","status","createdAt") VALUES
 ('p1','h1','v2','review_report','00000000-0000-0000-0000-000000000005','r',NULL,NULL,'open','2026-01-02'),
 ('p2','h2',NULL,'school_complaint',NULL,'r','d','s@example.com','open','2026-01-01 23:59:59.999'),
 ('p3','h2','v4','review_report',NULL,'r',NULL,NULL,'dismissed','2026-01-01');
INSERT INTO "SchoolSuggestion"("id","profileId","name","kind","website","districts","note","nameKey","host","status","createdAt","updatedAt") VALUES
 ('g1','00000000-0000-0000-0000-000000000001','Alpha','language_centre',NULL,'{x}','n','alpha',NULL,'pending','2026-01-01',now()),
 ('g2','00000000-0000-0000-0000-000000000002','Gam','language_centre','w','{}','','gam',NULL,'pending','2026-01-02',now()),
 ('g3','00000000-0000-0000-0000-000000000002','Gamma','language_centre',NULL,'{}','','gamma',NULL,'pending','2026-01-03',now()),
 ('g4','00000000-0000-0000-0000-000000000002','No','language_centre',NULL,'{}','','beta',NULL,'added','2026-01-03',now());
INSERT INTO "SchoolAwardYear"("year","finalisedAt","finalisedBy","voters","reviews") VALUES (2026,'2027-01-02','a@example.com',1,1);
INSERT INTO identity_verifications("id","profileId","tier","method","status","subjectHash") VALUES
 ('i1','00000000-0000-0000-0000-000000000001','t','m','pending','h'),('i2',NULL,'t','m','pending','h2'),('i3','00000000-0000-0000-0000-000000000002','t','m','rejected','h3');
INSERT INTO "SellerVerification"("id","sellerId","status","updatedAt") VALUES ('q1','s1','pending',now()),('q2','s3','approved',now());
