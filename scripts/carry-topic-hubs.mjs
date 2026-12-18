#!/usr/bin/env node
/**
 * THE SUBJECTS OF ENO.VN'S GUIDES, FROM REACH (owner, 2026-12-18: "yes" to one "Start here" links block on every guide page, then "both").
 *
 * Reach's Library sorts every English and Vietnamese guide on eno.vn into a subject (its hub: phones and electronics, motorbike rentals…), and a person marks
 * one guide of each subject "Start here" in Reach's Plan. This reads both, READ-ONLY, from Reach's database on the box and writes
 * src/generated/topic-hubs.json, which SeoArticle reads (src/lib/topic-hubs.ts): on each guide of a subject, "Keep reading" opens with the subject's
 * "Start here" guide and its listings page; on the "Start here" guide, it lists the subject's guides.
 *
 * - Only a subject whose "Start here" guide a PERSON marked (library_pages.intent_set = 'basics'): Reach's own guess changes with the month's clicks.
 *   Two marked: the one Google shows most (28 days), as Reach's topic map picks it.
 * - Only pages that answered 200 when the Library last read them, tools aside, and never a noindex one: a guide the owner hid (UNLISTED_GUIDES in
 *   src/lib/guides/registry.ts, the GoPlus guides since 2026-12-16) is "not an in-text link from another guide" and no list names it.
 * - A car or motorbike guide about BUYING ("2008 Toyota Camry for sale", "Mua xe Camry 2008 cũ") is left out: the subject's "Start here" guide and
 *   listings page are about renting. Told by its address (BUYING): its links cannot tell, the buying guides link the rental page too.
 * - A subject whose "Start here" guide does not fit most of its guides (start: false) shows its listings card alone, and no list: schools (the
 *   marked guide is for school leaders, the others for parents), phones and electronics (the marked guide is where to buy an iPhone; most of the 40-odd
 *   are Android phones, laptops, TVs), services (the marked guide is home-services apps; phone repair is in it too). Travel shows nothing: its guides are tours, an eSIM, dialling codes and holidays, and no one card fits them.
 * - A listings card only where its page has what the card names: teachers have none (/c/teachers lists teachers, while half the guides are for
 *   teachers looking for jobs); the rental cards name the city (their pages are Ho Chi Minh City's, some guides are Hanoi's).
 * - The listings page per language: a Vietnamese guide links Vietnamese pages only (here-link.tsx, A1-LANG), so a subject with no Vietnamese listings
 *   page gets no listings card in Vietnamese; a partner's shop is never one (a shop is linked only where a guide's own brief names it).
 * - Words: English from Reach's product names; Vietnamese below. Data, not code, so the UI-string harvest never sends them to 21 languages: the block
 *   is shown on English and Vietnamese originals only.
 *
 * ⛔ Never while an eno.vn deploy builds on the box (owner, 2026-12-17: the box froze): it checks and stops.
 * Run after a guide carry: node scripts/carry-topic-hubs.mjs [--dry-run]
 */
import { execFileSync } from 'node:child_process'
import { readFileSync, writeFileSync } from 'node:fs'
import os from 'node:os'
import path from 'node:path'

const OUT = 'src/generated/topic-hubs.json'
const SSH = ['-o', 'IdentitiesOnly=yes', '-o', 'ConnectTimeout=15', '-i', path.join(os.homedir(), '.ssh/CS-Linux-20260920135129228.pem'), '-p', '24700', 'root@162.4.176.233']
const dry = process.argv.includes('--dry-run')

// The subjects (Reach's app/_products.ts keys): per language, the name as a title and inside a sentence, and the listings page (null: none);
// start: false = no "Start here" card or list (above).
const BUYING = /(?:-for-sale$|\/buy-used-|used-cars|^\/huong-dan\/mua-)/
const SUBJECTS = {
  moving: { en: ['Moving house', 'moving house'], vi: ['Chuyển nhà', 'chuyển nhà'], money: { en: null, vi: null } },
  motorbikes: { en: ['Motorbike rentals in Ho Chi Minh City', 'motorbike rentals'], vi: ['Thuê xe máy ở TP.HCM', 'thuê xe máy'], money: { en: '/motorbike-rental-ho-chi-minh-city', vi: '/thue-xe-may-tphcm' }, buying: true },
  cars: { en: ['Car rental in Ho Chi Minh City', 'cars and drivers'], vi: ['Thuê ô tô ở TP.HCM', 'thuê ô tô và tài xế'], money: { en: '/car-rental-ho-chi-minh-city', vi: '/thue-xe-tu-lai-tphcm' }, buying: true },
  teachers: { en: ['English teachers and teaching jobs', 'English teachers and teaching jobs'], vi: ['Giáo viên tiếng Anh', 'giáo viên tiếng Anh'], money: { en: null, vi: null } },
  schools: { en: ['Schools', 'schools'], vi: ['Trường học', 'trường học'], money: { en: '/schools', vi: '/vi/schools' }, start: false },
  jobs: { en: ['Jobs', 'jobs'], vi: ['Việc làm', 'việc làm'], money: { en: '/c/jobs', vi: '/vi/c/jobs' } },
  services: { en: ['Services', 'services'], vi: ['Dịch vụ', 'dịch vụ'], money: { en: '/c/services', vi: '/vi/c/services' }, start: false },
  furniture: { en: ['Furniture and appliances', 'furniture and appliances'], vi: ['Nội thất và đồ gia dụng', 'nội thất và đồ gia dụng'], money: { en: '/c/furniture-appliances', vi: '/vi/c/furniture-appliances' } },
  electronics: { en: ['Phones and electronics', 'phones and electronics'], vi: ['Điện thoại và đồ điện tử', 'điện thoại và đồ điện tử'], money: { en: '/c/electronics', vi: '/vi/c/electronics' }, start: false },
  travel: { en: ['Tickets and travel', 'tickets and travel'], vi: ['Vé và du lịch', 'vé và du lịch'], money: { en: null, vi: null }, start: false },
  rentals: { en: ['Homes for rent', 'homes for rent'], vi: ['Nhà cho thuê', 'nhà cho thuê'], money: { en: '/c/rentals', vi: '/vi/c/rentals' } },
  secondhand: { en: ['Secondhand and classifieds', 'secondhand and classifieds'], vi: ['Đồ cũ và rao vặt', 'đồ cũ và rao vặt'], money: { en: null, vi: null } },
}

const SQL = `select coalesce(json_agg(r order by r.path), '[]') from (
  select l.path, l.lang, coalesce(l.hub_set, l.hub) as hub, coalesce(l.intent_set = 'basics', false) as marked, coalesce(nullif(l.h1, ''), l.title) as title,
    coalesce((select sum(s.impressions) from seo_rows s where s.day >= (select max(day) from seo_days) - 27
      and (s.page = 'https://eno.vn' || l.path or s.page = 'https://www.eno.vn' || l.path)), 0)::int as impressions
  from library_pages l
  where l.status = 200 and l.kind <> 'tool' and l.lang in ('en', 'vi') and coalesce(l.hub_set, l.hub) is not null
    and coalesce(l.seo->>'robots', '') not ilike '%noindex%') r`

function box(args, input) {
  return execFileSync('ssh', [...SSH, ...args], { input, encoding: 'utf8', timeout: 120_000, maxBuffer: 64 * 1024 * 1024 })
}

// A count, or no answer at all: pgrep missing or failing is no "nothing is building".
const building = box(['pgrep -fc "[e]no-deploy[.A-Za-z0-9]*[.]sh"; true']).trim()
if (building !== '0') { console.error(`An eno.vn deploy is running on the box (${building}): try again when it is done.`); process.exit(2) }

const rows = JSON.parse(box(["LC_ALL=C runuser -u reach -- env LC_ALL=C PGOPTIONS='-c default_transaction_read_only=on' psql -h /var/run/postgresql -p 5440 -d reach -At"], SQL).trim())
// Reach answered with too few guides (an empty or half-restored database): keep the last data rather than write a block with no subjects.
if (!Array.isArray(rows) || rows.length < 100) { console.error(`Reach's Library answered ${Array.isArray(rows) ? rows.length : 'no'} guides: not writing.`); process.exit(3) }
const clean = (t, p) => String(t || p).replace(/\s*[|–—-]\s*eno\.vn\s*$/i, '').replace(/\s+/g, ' ').trim().slice(0, 160)

const out = { en: {}, vi: {} }
for (const lang of ['en', 'vi']) {
  for (const [hub, s] of Object.entries(SUBJECTS)) {
    const pages = rows.filter((r) => r.lang === lang && r.hub === hub && !(s.buying && BUYING.test(r.path)))
    const pillar = s.start === false ? null : pages.filter((r) => r.marked).sort((a, b) => b.impressions - a.impressions || (a.path < b.path ? -1 : 1))[0]
    if (s.start !== false && !pillar) continue
    if (!pages.length || (!pillar && !s.money[lang])) continue
    out[lang][hub] = {
      label: s[lang][0],
      subject: s[lang][1],
      pillar: pillar ? { path: pillar.path, title: clean(pillar.title, pillar.path) } : null,
      money: s.money[lang],
      pages: pages.map((r) => ({ path: r.path, title: clean(r.title, r.path) })),
    }
  }
}

const text = `${JSON.stringify(out, null, 1)}\n`
const before = (() => { try { return readFileSync(OUT, 'utf8') } catch { return '' } })()
const count = (o) => Object.values(o).map((h) => h.pages.length).reduce((a, b) => a + b, 0)
console.log(`subjects: en ${Object.keys(out.en).length} (${count(out.en)} pages), vi ${Object.keys(out.vi).length} (${count(out.vi)} pages)${before === text ? ', unchanged' : ''}`)
if (!dry && before !== text) writeFileSync(OUT, text)
