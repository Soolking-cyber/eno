TRUNCATE "Notification","Message","Conversation","PartnerPurchaseLink","Listing","Seller","Category","Profile" CASCADE;
INSERT INTO "Category"(id,name,"nameVi",slug,icon,color) VALUES ('cj','n','n','jobs','i','c'),('ct','n','n','teachers','i','c'),('cs','n','n','services','i','c');
INSERT INTO "Profile"(id,email,"updatedAt","unsubscribeToken") VALUES ('00000000-0000-4000-8000-000000999999','desk@example.test',now(),'desk');
INSERT INTO "Seller"(id,name,"ownerId") VALUES ('desk','desk','00000000-0000-4000-8000-000000999999');
