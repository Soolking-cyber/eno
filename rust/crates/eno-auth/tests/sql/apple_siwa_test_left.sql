-- What a case left, with times in whole hours.
SELECT user_id::text AS u, client_id AS c, apple_sub AS s, token_enc AS enc, round(extract(epoch FROM now() - queued_at) / 3600)::int AS q,
  round(extract(epoch FROM next_attempt_at - now()) / 3600)::int AS n, updated_at > now() - interval '30 minutes' AS touched, attempts::int AS a, last_error AS e
  FROM public.apple_siwa_token ORDER BY user_id, client_id
