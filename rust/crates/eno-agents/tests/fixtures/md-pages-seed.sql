TRUNCATE "TeacherProfile", "Listing", "Seller", "Profile", "Category" CASCADE;
INSERT INTO "Profile" (id, email, "updatedAt") VALUES ('00000000-0000-4000-8000-000000000001', 'desk@example.com', now()), ('00000000-0000-4000-8000-000000000002', 'teacher@example.com', now()), ('00000000-0000-4000-8000-000000000003', 'shop@example.com', now());
INSERT INTO "Seller" (id, name, "ownerId") VALUES ('s-desk', 'Desk', '00000000-0000-4000-8000-000000000001'), ('s-tp', 'Profiled', '00000000-0000-4000-8000-000000000002'), ('s-norm', 'Norm', '00000000-0000-4000-8000-000000000003'), ('s-row', 'Row', NULL), ('s-free', 'Free', NULL);
INSERT INTO "TeacherProfile" (id, "profileId", "fullName", headline, nationality, "currentCity", "consentPublicAt", "updatedAt") VALUES ('tp1', '00000000-0000-4000-8000-000000000002', 'N', 'H', 'GB', 'HCMC', now(), now());
INSERT INTO "Category" (id, name, "nameVi", slug, icon, color) VALUES ('c-r', 'Rentals', 'Thue', 'rentals', 'i', 'c'), ('c-t', 'Teachers', 'GV', 'teachers', 'i', 'c');
INSERT INTO "Listing" (id, title, description, price, location, city, images, "categoryId", "sellerId", "updatedAt", status, verified, "listingType") VALUES
 ('l-ok', 't', 'd', 1, 'l', 'c', '[]', 'c-r', 's-norm', now(), 'active', true, 'rent'),
 ('l-sold', 't', 'd', 1, 'l', 'c', '[]', 'c-r', 's-norm', now(), 'sold', true, 'rent'),
 ('l-unv', 't', 'd', 1, 'l', 'c', '[]', 'c-r', 's-norm', now(), 'active', false, 'rent'),
 ('l-hid', 't', 'd', 1, 'l', 'c', '[]', 'c-r', 's-norm', now(), 'hidden', true, 'rent'),
 ('l-tcat', 't', 'd', 0, 'l', 'c', '[]', 'c-t', 's-free', now(), 'active', true, 'rent'),
 ('l-trow', 't', 'd', 0, 'l', 'c', '[]', 'c-t', 's-row', now(), 'active', true, 'teacher'),
 ('l-rowshop', 't', 'd', 1, 'l', 'c', '[]', 'c-r', 's-row', now(), 'active', true, 'rent'),
 ('l-tpshop', 't', 'd', 1, 'l', 'c', '[]', 'c-r', 's-tp', now(), 'active', true, 'rent'),
 ('l-desk', 't', 'd', 1, 'l', 'c', '[]', 'c-r', 's-desk', now(), 'active', true, 'rent'),
 ('7f9c2ba4-e88f-4827-9b3c-000000000001', 't', 'd', 1, 'l', 'c', '[]', 'c-r', 's-norm', now(), 'active', true, 'rent');
