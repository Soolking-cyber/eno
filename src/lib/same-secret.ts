/**
 * Compares a secret with a value from a request, taking the same time wherever they differ.
 * Plain JavaScript on purpose: the proxy, pages and routes share it, and none of them needs `node:crypto` for it.
 */
export function sameSecret(given: string | null | undefined, secret: string): boolean {
  if (typeof given !== 'string' || !secret) return false
  let diff = given.length ^ secret.length
  for (let i = 0; i < secret.length; i++) diff |= (given.charCodeAt(i) || 0) ^ secret.charCodeAt(i)
  return diff === 0
}
