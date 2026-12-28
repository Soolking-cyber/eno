-- $1: the calls in the order they were made. $2: what the function answered. Ages are in tens of seconds.
SELECT regexp_replace(jsonb_build_object(
  'answer', $2::text::jsonb,
  'calls', (SELECT jsonb_agg(to_jsonb(s) || jsonb_build_object(
      'ringing_at', round(extract(epoch FROM now() - ringing_at) / 10), 'accepted_at', round(extract(epoch FROM now() - accepted_at) / 10),
      'ready_at', round(extract(epoch FROM now() - ready_at) / 10), 'connected_at', round(extract(epoch FROM now() - connected_at) / 10),
      'ended_at', round(extract(epoch FROM now() - ended_at) / 10),
      'caller_heartbeat_at', round(extract(epoch FROM now() - caller_heartbeat_at) / 10),
      'callee_heartbeat_at', round(extract(epoch FROM now() - callee_heartbeat_at) / 10)) ORDER BY array_position($1::uuid[], id), id)
    FROM public.call_session s),
  'locks', (SELECT jsonb_agg(jsonb_build_array(profile_id, call_id, round(extract(epoch FROM now() - taken_at) / 10)) ORDER BY profile_id)
    FROM public.call_lock),
  'negotiations', (SELECT jsonb_agg(to_jsonb(n) || jsonb_build_object('updated_at', round(extract(epoch FROM now() - updated_at) / 10))
      ORDER BY array_position($1::uuid[], call_id), neg_id) FROM public.call_negotiation n),
  'keys', (SELECT jsonb_agg(jsonb_build_array(call_id, sender, idem) ORDER BY array_position($1::uuid[], call_id), sender, idem)
    FROM public.call_signal_key),
  'given_up', (SELECT jsonb_agg(jsonb_build_array(start_id, round(extract(epoch FROM now() - created_at) / 10)) ORDER BY start_id)
    FROM public.call_abandon),
  'config', (SELECT jsonb_agg(jsonb_build_array(id, mode, relay, video, cohort, round(extract(epoch FROM now() - swept_at) / 10)))
    FROM public.call_config),
  'telemetry', (SELECT jsonb_agg(seq ORDER BY seq) FROM public.call_telemetry),
  'sent', (SELECT jsonb_agg(jsonb_build_array(topic, extension, event, private, payload) ORDER BY ctid) FROM realtime.messages)
)::text, 'box-[0-9a-f]{8}-[0-9a-f]{4}-4[0-9a-f]{3}-[89ab][0-9a-f]{3}-[0-9a-f]{12}', 'box-*', 'g')
