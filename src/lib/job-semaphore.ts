import 'server-only'

/**
 * A per-instance cap on how many of an expensive job run at once.
 *
 * ⛔ THIS IS NOT A RATE LIMIT AND DOES NOT REPLACE ONE. A rate limit bounds the daily
 * bill; it says nothing about thirty requests arriving in the same minute. This bounds
 * what ONE instance will accept concurrently, which is the resource actually being
 * protected when a single job saturates a core for minutes.
 *
 * ⚠️ PER-PROCESS, AND THAT IS THE HONEST SCOPE. A counter in one process cannot bound
 * a horizontally-scaled fleet. It is deliberately not backed by Postgres: the point is
 * to protect THIS instance's CPU, and a shared counter would add a database round trip
 * to the hot path of the thing that is already overloading the database's neighbour.
 *
 * ⛔ RELEASE ON EVERY EXIT OR IT IS WORSE THAN NOTHING. A counter that only climbs
 * refuses every subsequent job for the life of the instance. `run()` exists so callers
 * cannot forget — it releases in a finally, covering throws and early returns alike.
 */
export function createJobSemaphore(max: number) {
  let inFlight = 0
  return {
    get inFlight() { return inFlight },
    get busy() { return inFlight >= max },
    /** Runs `fn` if there is room, else returns null WITHOUT running it. */
    async run<T>(fn: () => Promise<T>): Promise<T | null> {
      const release = this.tryAcquire()
      if (!release) return null
      try { return await fn() } finally { release() }
    },
    /**
     * Takes a slot and hands back its release, or null when full.
     *
     * ⛔ FOR WORK THAT OUTLIVES THE REQUEST. `run()` releases when its callback
     * resolves, which is wrong whenever the expensive part is scheduled with Next's
     * `after()` and continues past the response — the slot frees before ffmpeg has
     * started and the limit counts request handling instead of encoding. That is
     * exactly what happened on the transcode route, and all three reviewers caught it.
     * ⚠️ The caller now owns the release and MUST put it in a finally on every path.
     */
    tryAcquire(): null | (() => void) {
      if (inFlight >= max) return null
      inFlight += 1
      let released = false
      // Idempotent: a double release would hand out a slot that was never taken.
      return () => { if (!released) { released = true; inFlight -= 1 } }
    },
  }
}

/**
 * The same cap, plus a smaller one per key (an account): one person's uploads cannot take every slot. `take(key)` hands back
 * an idempotent release, or null when either is full; the caller owns the release on every path (see tryAcquire above).
 */
export function createSharedSlots(max: number, perKey: number) {
  const all = createJobSemaphore(max)
  const held = new Map<string, number>()
  return {
    get inFlight() { return all.inFlight },
    take(key: string): null | (() => void) {
      const mine = held.get(key) ?? 0
      if (mine >= perKey) return null
      const release = all.tryAcquire()
      if (!release) return null
      held.set(key, mine + 1)
      let released = false
      return () => {
        if (released) return
        released = true
        release()
        const left = (held.get(key) ?? 1) - 1
        if (left > 0) held.set(key, left)
        else held.delete(key)
      }
    },
  }
}
