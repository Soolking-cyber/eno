SELECT line FROM (
SELECT 1 AS t, id AS k, 0::bigint AS n, jsonb_build_array('employment', id, status, "linkedinUrl", "linkedinHash", challenge, "rejectReason", "decidedBy",
  CASE WHEN "decidedAt" > (now() at time zone 'utc') - interval '1 hour' AND "decidedAt" <= (now() at time zone 'utc') THEN to_jsonb('now'::text) ELSE to_jsonb(round(extract(epoch FROM "decidedAt" - (now() at time zone 'utc')) / 86400)) END, CASE WHEN "purgeAt" > (now() at time zone 'utc') - interval '1 hour' AND "purgeAt" <= (now() at time zone 'utc') THEN to_jsonb('now'::text) ELSE to_jsonb(round(extract(epoch FROM "purgeAt" - (now() at time zone 'utc')) / 86400)) END, CASE WHEN "updatedAt" > (now() at time zone 'utc') - interval '1 hour' AND "updatedAt" <= (now() at time zone 'utc') THEN to_jsonb('now'::text) ELSE to_jsonb(round(extract(epoch FROM "updatedAt" - (now() at time zone 'utc')) / 86400)) END)::text AS line FROM "SchoolEmployment"
UNION ALL SELECT 2, id, 0, jsonb_build_array('review', id)::text FROM "SchoolReview"
UNION ALL SELECT 3, '', id, jsonb_build_array('vote', id)::text FROM "SchoolVoteEvent"
) x ORDER BY t, k, n
