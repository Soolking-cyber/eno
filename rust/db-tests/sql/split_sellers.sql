SELECT s."id" AS "id!", s."trustScore" AS "trust_score!", s."officialPartner" AS "official_partner!", s."ownerId" AS "owner_id?"
FROM "Seller" s
WHERE s.id = ANY ($1)
