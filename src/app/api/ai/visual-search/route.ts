import { NextRequest, NextResponse } from 'next/server'
import { aiGuard } from '@/lib/ai-guard'
import sharp from 'sharp'
import { Type } from '@google/genai'
import { getGemini, GEMINI_MODEL } from '@/lib/gemini'
import { quickThinking } from '@/lib/gemini-model'
import { TAXONOMY, isPostableCategory } from '@/lib/taxonomy'
import { sniffImageType } from '@/lib/core/media'
import { hasTooManyScans } from '@/lib/jpeg-scans'

export const runtime = 'nodejs'
export const dynamic = 'force-dynamic'

const MAX_BYTES = 12 * 1024 * 1024
const CAT_SLUGS = TAXONOMY.filter((c) => isPostableCategory(c.slug)).map((c) => c.slug)
const TAXONOMY_TEXT = TAXONOMY.filter((c) => isPostableCategory(c.slug)).map((c) => `${c.slug} (${c.name})`).join(', ')

// Visual search: turn a TAKEN / UPLOADED / PASTED photo into a text search query
// (+ best-guess category/brand) by reading the main subject with Gemini Vision,
// then the caller runs the normal keyword search. Reuses the existing Vertex/Gemini
// setup (no embedding store to build/host) — the cheapest accurate path at scale:
// one downscaled 512px Flash call per search, login-only + 10/h per account.
//
// ⚠️ WS6 — NOT MIGRATED. The three /api/ai blockers, identical in shape to /api/ai/classify
// (WS6 audit, 2026-08-06):
//   · `getGemini()` answers `{"error":"ai_unavailable"}` 503 BEFORE aiGuard resolves a caller, so
//     the wrapper's auth-first order would turn a signed-out call against an unconfigured Gemini
//     into `{"error":"auth_required"}` 401.
//   · TWO `strict` limiters must both pass — `ai-visual-search` keyed on the profile (10/h) and the
//     shared `ai-global` ceiling (2000/d, keyed on the literal 'global'). `rateLimit:` is one
//     caller-keyed bucket.
//   · The body is MULTIPART: `req.formData()`, which `body:` (`req.json()`) cannot read, and whose
//     failures are their own codes (`bad_request` for a truncated multipart, then `no_file` /
//     `empty_file` / `too_big`).
export async function POST(req: NextRequest) {
  const ai = getGemini()
  if (!ai) return NextResponse.json({ error: 'ai_unavailable' }, { status: 503 })

  // Login required + strict 10/h per account — Gemini Vision is a paid call, so it
  // can't be left open to anonymous abuse (was profile-or-IP keyed).
  const gate = await aiGuard('visual-search')
  if (!gate.ok) return gate.res

  // A malformed/truncated multipart body (aborted mobile upload, wrong content-type)
  // makes formData() throw — return 400, not an unhandled 500 the wizard mis-reports
  // as "AI unavailable".
  let form: FormData
  try { form = await req.formData() } catch { return NextResponse.json({ error: 'bad_request' }, { status: 400 }) }
  const file = form.get('file')
  if (!(file instanceof File)) return NextResponse.json({ error: 'no_file' }, { status: 400 })
  if (file.size === 0) return NextResponse.json({ error: 'empty_file' }, { status: 400 })
  if (file.size > MAX_BYTES) return NextResponse.json({ error: 'too_big' }, { status: 400 })

  // Downscale aggressively — 512px is plenty to recognize the subject and keeps the
  // vision call fast + cheap.
  let b64: string
  try {
    const raw = Buffer.from(await file.arrayBuffer())
    // ⛔ THE BYTES, NOT THE LABEL, BEFORE ANY SHARP CALL: JPEG, PNG or WebP, as in /api/upload (sniffImageType). The browser
    // helper (lib/visual-search.ts) re-encodes first, and sends the person's own file only when that failed.
    if (!sniffImageType(raw) || hasTooManyScans(raw)) {
      console.warn('[ai/visual-search] rejected bytes', file.type, 'head', raw.subarray(0, 8).toString('hex'))
      return NextResponse.json({ error: 'decode_failed' }, { status: 400 })
    }
    const buf = await sharp(raw, { limitInputPixels: 50_000_000 })
      .rotate()
      .resize({ width: 512, height: 512, fit: 'inside', withoutEnlargement: true })
      .jpeg({ quality: 80 })
      .toBuffer()
    b64 = buf.toString('base64')
  } catch {
    return NextResponse.json({ error: 'decode_failed' }, { status: 400 })
  }

  const prompt = `You identify the main item in a shopper's photo so they can SEARCH for it on eno.vn (a marketplace for expats in Vietnam). People often upload a photo precisely to find out a product's BRAND and MODEL — so identify them whenever you can.

Look only at the single main item in the foreground (ignore background, hands, surface, clutter).

Return "query": the best short search phrase for that item.
- USE YOUR PRODUCT KNOWLEDGE to name the BRAND and MODEL when you recognize the design — you do NOT need a visible logo. This is expected for motorbikes/cars, phones, laptops, cameras, watches and well-known consumer products (e.g. "Triumph Rocket 3", "Honda Wave Alpha", "iPhone 14 Pro", "Toyota Vios", "Sony A7"). You may add the product type when it helps ("Triumph Rocket 3 motorbike").
- If you recognize the brand but not the exact model, give brand + type ("Triumph motorbike"). If you recognize neither, use the plain product type plus one obvious defining attribute ("black motorbike", "blue pen", "wooden chair").
- Be accurate, not reckless: only name a brand/model you genuinely recognize. Don't invent a model number, and don't guess a premium brand from a generic look-alike. But DO make a real effort to identify recognizable products — falling back to a bare "black motorbike" when the bike is clearly identifiable is a failure.
- 1–5 words, no scene words, no condition, no price, no quotes. If you truly cannot tell what the item is, return "".

Also return "category": the single best-matching slug from this list, or "": ${TAXONOMY_TEXT}
And "brand": the canonical brand name when you recognize it (from a logo OR a distinctive design), else "".
Return ONLY JSON.`

  let parsed: { query?: string; category?: string; brand?: string } = {}
  try {
    const res = await ai.models.generateContent({
      model: GEMINI_MODEL,
      contents: [{ role: 'user', parts: [{ inlineData: { mimeType: 'image/jpeg', data: b64 } }, { text: prompt }] }],
      config: {
        // Low temperature → deterministic, certain wording (no creative over-specifying).
        temperature: 0.1,
        ...quickThinking(GEMINI_MODEL, 128),
        responseMimeType: 'application/json',
        responseSchema: {
          type: Type.OBJECT,
          properties: {
            query: { type: Type.STRING },
            category: { type: Type.STRING },
            brand: { type: Type.STRING },
          },
          required: ['query'],
        },
      },
    })
    let txt = (res.text || '').trim()
    if (txt.startsWith('```')) txt = txt.replace(/^```(?:json)?/i, '').replace(/```$/, '').trim()
    parsed = JSON.parse(txt || '{}')
  } catch (e) {
    console.error('[ai/visual-search]', e)
    return NextResponse.json({ error: 'ai_failed' }, { status: 502 })
  }

  const query = (parsed.query || '').trim().slice(0, 80)
  if (!query) return NextResponse.json({ query: '', category: null, brand: null, unclear: true })
  const category = CAT_SLUGS.includes(String(parsed.category)) ? parsed.category : null
  const brand = (parsed.brand || '').trim().slice(0, 40) || null

  return NextResponse.json({ query, category, brand })
}
