SELECT p."id" AS "id!", p."accountType" AS "account_type?"
FROM "Profile" p
WHERE p.id = ANY ($1)
