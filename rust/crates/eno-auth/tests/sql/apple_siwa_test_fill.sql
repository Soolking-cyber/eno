-- The rows of one case. The statements that take a parameter read them from its JSON.
DELETE FROM public.apple_siwa_token
-- next
DELETE FROM public.siwa_marker
-- next
DELETE FROM auth.identities
-- next
DELETE FROM auth.flow_state
-- next
DELETE FROM public."Profile"
-- next
DELETE FROM auth.users
-- next
INSERT INTO public.apple_siwa_token (user_id, client_id, apple_sub, token_enc, queued_at, next_attempt_at, updated_at, attempts, last_error)
     SELECT u, c, COALESCE(s, '001.abc'), enc, now() - q * interval '1 hour', now() + n * interval '1 hour', now() - COALESCE(t, 5) * interval '1 hour', COALESCE(a, 0), e
     FROM jsonb_to_recordset($1::text::jsonb -> 'rows') r(u uuid, c text, s text, enc text, q float8, n float8, t float8, a smallint, e text)
-- next
INSERT INTO public."Profile" (id, "unsubscribeToken", "updatedAt") SELECT x::uuid, x, now() FROM jsonb_array_elements_text($1::text::jsonb -> 'profiles') x
-- next
INSERT INTO auth.users (id) SELECT x::uuid FROM jsonb_array_elements_text($1::text::jsonb -> 'users') x
-- next
INSERT INTO auth.identities (id, user_id, provider_id, provider) SELECT gen_random_uuid(), (x ->> 0)::uuid, x ->> 1, x ->> 2 FROM jsonb_array_elements($1::text::jsonb -> 'identities') x
-- next
INSERT INTO auth.flow_state (auth_code, provider_type, user_id) SELECT x ->> 0, x ->> 1, (x ->> 2)::uuid FROM jsonb_array_elements($1::text::jsonb -> 'flows') x
