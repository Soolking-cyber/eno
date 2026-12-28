GRANT EXECUTE ON FUNCTION public.facebook_connect_state(uuid), public.facebook_connect_id(uuid),
  public.facebook_connect_add(uuid, text, jsonb), public.facebook_connect_remove(uuid, uuid) TO eno_rust_facebook_test;
