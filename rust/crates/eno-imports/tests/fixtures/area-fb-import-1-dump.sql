SELECT json_build_object(
 'jobs', (SELECT json_agg(x) FROM (SELECT id, status, "leaseId" IS NOT NULL AS leased, "leaseUntil" > now() AS until, attempts FROM "FacebookImportJob" WHERE "updatedAt" > '2026-06-01' ORDER BY id COLLATE "C") x),
 'items', (SELECT json_agg(x) FROM (SELECT CASE WHEN length(id) > 20 THEN 'NEW' ELSE id END AS id, "jobId", "fbItemId", status, "categorySlug", "subcategorySlug", "listingType", title, description, "titleVi", "descriptionVi", price, district, city, attributes, specs, reason, "listingId", "publishingSince" > '2026-06-01' AS since FROM "FacebookImportItem" WHERE "updatedAt" > '2026-06-01' ORDER BY "fbItemId", "jobId", id) x),
 'listings', (SELECT json_agg(x) FROM (SELECT id, "externalId", CASE WHEN length("sellerId") > 20 THEN 'NEW' ELSE "sellerId" END AS seller FROM "Listing" WHERE "updatedAt" > '2026-06-01' ORDER BY id) x),
 'sellers', (SELECT json_agg(x) FROM (SELECT CASE WHEN length(id) > 20 THEN 'NEW' ELSE id END AS id, name, phone, "ownerId", "trustScore", "trustTier" FROM "Seller" WHERE id NOT IN ('s2','s3','s9') ORDER BY name) x)
)::text AS state
