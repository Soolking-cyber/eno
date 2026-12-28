TRUNCATE "Report","Notification","compliance_audit","Listing","Seller","Profile","Category" CASCADE;
INSERT INTO "Category"(id,name,"nameVi",slug,icon,color) VALUES ('cel','Electronics','Điện tử','electronics','i','c'),('csv','Services','Dịch vụ','services','i','c');
INSERT INTO "Profile"(id,email,"unsubscribeToken","updatedAt","enforcementState") VALUES
 ('00000000-0000-4000-8000-000000000001','ok@example.test','u1','2026-01-01','good_standing'),
 ('00000000-0000-4000-8000-000000000002','desk@example.test','u2','2026-01-01','good_standing'),
 ('00000000-0000-4000-8000-000000000003','APP-Review@eno.vn','u3','2026-01-01','good_standing'),
 ('00000000-0000-4000-8000-000000000004','held@example.test','u4','2026-01-01','held'),
 ('00000000-0000-4000-8000-000000000005','rep@example.test','u5','2026-01-01','good_standing');
INSERT INTO "Seller"(id,name,"ownerId","trustTier") VALUES
 ('s-ok','Shop OK','00000000-0000-4000-8000-000000000001','new'),
 ('s-desk','Desk','00000000-0000-4000-8000-000000000002','new'),
 ('s-seat','Seat','00000000-0000-4000-8000-000000000003','new'),
 ('s-held','Held','00000000-0000-4000-8000-000000000004','new'),
 ('s-res','Restricted',NULL,'restricted'),
 ('b6b7b817-6af9-4d37-a762-cf54f6ec74e6','Whitelisted',NULL,'new');
INSERT INTO "Listing"(id,title,"titleVi",description,price,location,city,images,"categoryId","subcategorySlug","sellerId",status,verified,"identityHold","verificationNotes",attributes,"brandSlug","searchText","createdAt","updatedAt",featured,currency) VALUES
 ('l01','iPhone 15','Điện thoại iPhone','d',1000000,'x','HCM','["https://a.test/1.jpg","https://a.test/2.jpg"]','cel',NULL,'s-ok','active',true,false,NULL,NULL,'apple','iphone 15 dien thoai','2026-01-10','2026-01-10',false,'VND'),
 ('l02','Desk lamp',NULL,'d',2.5,'x','HCM','[]','cel',NULL,'s-ok','hidden',true,false,NULL,NULL,'apple','desk lamp 100%','2026-01-09','2026-01-09',true,'USD'),
 ('l03','Chair','','d',3,'x','HCM','["https://loremflickr.com/1?lock=77"]','cel',NULL,'s-ok','hidden',false,false,'photo:held',NULL,NULL,'chair a_b','2026-01-09','2026-01-09',false,'VND'),
 ('l04','Gone',NULL,'d',4,'x','HCM','[]','cel',NULL,'s-ok','removed',false,false,NULL,NULL,'apple','gone','2026-01-08','2026-01-08',false,'VND'),
 ('l05','Visa unchecked',NULL,'d',5,'x','HCM','[""]','csv','visa-legal','s-ok','hidden',true,false,NULL,NULL,NULL,'visa','2026-01-07','2026-01-07',false,'VND'),
 ('l06','Visa pending',NULL,'d',6,'x','HCM','["x"]','csv','visa-legal','s-ok','active',false,false,'licence:held','{"providerLegalName":"Example Travel Co Ltd","providerLicenceNo":"79-123/2019/TCDL-GP LHQT"}',NULL,'visa','2026-01-06','2026-01-06',false,'VND'),
 ('l07','Permit held owner',NULL,'d',7,'x','HCM','[]','csv','legal-permits','s-held','active',false,false,'licence:held','{"providerLegalName":"Example Law Co Ltd","providerLicenceNo":"0312345678"}',NULL,'permit','2026-01-05','2026-01-05',false,'VND'),
 ('l08','Visa half',NULL,'d',8,'x','HCM','[]','csv','visa-legal','s-ok','active',false,false,'licence:held','{"providerLicenceNo":"  79-123/2019/TCDL-GP LHQT "}',NULL,'visa','2026-01-04','2026-01-04',false,'VND'),
 ('l09','Visa hidden',NULL,'d',9,'x','HCM','[]','csv','visa-legal','s-ok','hidden',false,false,'licence:held','{"providerLegalName":"Example Travel Co Ltd","providerLicenceNo":"79-999/2020/TCDL-GP LHQT"}',NULL,'visa','2026-01-03','2026-01-03',false,'VND'),
 ('l10','Visa approved',NULL,'d',10,'x','HCM','[]','csv','visa-legal','s-ok','active',true,false,NULL,'{"providerLegalName":"Example Travel Co Ltd","providerLicenceNo":"79-555/2021/TCDL-GP LHQT"}',NULL,'visa','2026-01-02','2026-01-02',false,'VND'),
 ('l11','Permit approved parked',NULL,'d',11,'x','HCM','[]','csv','legal-permits','s-ok','active',false,true,NULL,'{"providerLegalName":"Example Law Co Ltd","providerLicenceNo":"0398765432"}',NULL,'permit','2026-01-02','2026-01-02',false,'VND'),
 ('l12','Desk visa',NULL,'d',12,'x','HCM','[]','csv','visa-legal','s-desk','active',true,false,NULL,NULL,NULL,'visa desk','2026-01-01T10:00:00.123','2026-01-01',false,'VND'),
 ('l13','Seat item',NULL,'d',13,'x','HCM','[]','cel',NULL,'s-seat','active',false,false,NULL,NULL,NULL,'seat','2026-01-01','2026-01-01',false,'VND'),
 ('l14','Sold thing','','d',1.5,'x','HCM','not json','cel',NULL,'s-res','sold',false,false,'keep me',NULL,'sony','sold thing','2025-12-31','2025-12-31',false,'VND'),
 ('l15','Visa reported',NULL,'d',15,'x','HCM','[]','csv','visa-legal','s-ok','active',false,false,'licence:held','{"providerLegalName":"Example Travel Co Ltd","providerLicenceNo":"79-777/2022/TCDL-GP LHQT"}',NULL,'visa','2025-12-30','2025-12-30',false,'VND'),
 ('l16','Visa refused number',NULL,'d',16,'x','HCM','[]','csv','visa-legal','s-ok','active',false,false,'licence:held','{"providerLegalName":"Example Travel Co Ltd","providerLicenceNo":"001234567890"}',NULL,'visa','2025-12-29','2025-12-29',false,'VND'),
 ('l17','Visa whitelisted',NULL,'d',17,'x','HCM','[]','csv','visa-legal','b6b7b817-6af9-4d37-a762-cf54f6ec74e6','active',true,false,NULL,'{"providerLegalName":"Example Travel Co Ltd","providerLicenceNo":"79-444/2023/TCDL-GP LHQT"}',NULL,'visa','2025-12-28','2025-12-28',false,'VND'),
 ('l18','Permit of the whitelisted',NULL,'d',18,'x','HCM','[]','csv','legal-permits','b6b7b817-6af9-4d37-a762-cf54f6ec74e6','active',true,false,NULL,'{"providerLegalName":"Example Law Co Ltd","providerLicenceNo":"0312345679"}',NULL,'visa','2025-12-27','2025-12-27',false,'VND'),
 ('l19','Visa of the restricted',NULL,'d',19,'x','HCM','[]','csv','visa-legal','s-res','active',false,false,'licence:held','{"providerLegalName":"Example Travel Co Ltd","providerLicenceNo":"79-333/2024/TCDL-GP LHQT"}',NULL,'visa','2025-12-26','2025-12-26',false,'VND');
UPDATE "Listing" SET "soldAt"='2026-01-01', "salePrice"=5, "soldChannel"='eno', "saleBuyerHistory"='[]' WHERE id IN ('l02','l14');
UPDATE "Listing" SET "verificationMethod"='licence:v1:1eef917b15e189734c86835f80b87f80d97c44158ebb78fcdf1ae91c49db0938', "verifiedAt"='2026-01-01' WHERE id='l10';
UPDATE "Listing" SET "verificationMethod"='licence:v1:f1e4907bfba6104355cff0f768695b36218efe8415573e41d76c981a05b60053', "verifiedAt"='2026-01-01' WHERE id='l11';
INSERT INTO "Report"(id,reason,"listingId",status,"reporterProfileId") VALUES
 ('r1','x','l01','open','00000000-0000-4000-8000-000000000005'),('r2','x','l01','open',NULL),('r3','x','l02','dismissed',NULL),('r4','x','l15','open',NULL),('r5','x','l04','open',NULL),('r6','x','l14','open','00000000-0000-4000-8000-000000000005');
