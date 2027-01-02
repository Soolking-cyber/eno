#!/usr/bin/env bun
/**
 * Carries the guides a person approved in eno Reach (its Content page, on the box) into this checkout: src/content/guides/<slug>.json, a line in src/lib/guides/registry.ts, the generated
 * index. It only reads the box and only writes these files. Nothing is live until someone commits them and eno-deploy.sh ships that commit, and Reach then marks each one "On eno.vn" by
 * itself when its address answers.
 *
 * ⛔ What a person approved is what gets carried: a guide whose text no longer matches the digest stored with the approval stops the whole run, and so does a guide already in the registry that
 * Reach no longer has as approved or published, because someone took it back and removing it is a person's call. Any problem, including eno.vn's own checks failing over the written files, leaves
 * every file as it was.
 *
 * No release dates in the future: a guide carried today is dated today. A date ahead would let one go live on its day after a person had rejected it. Reach drafts two topics a weeknight,
 * each in English and in Vietnamese (owner, 2026-11-09; since 2026-11-20 five a night, "10 blogs per day since thats our indexing limit"), and a person reads each.
 * --max (default 10, was 6) takes a night's ten approvals in one run and still keeps a bigger batch from landing at once, because
 * a new domain publishing in bulk reads as scaled production (registry.ts); the rest wait for the next run.
 *
 * Twins (the same guide in the two languages) are linked by `pair` on both registry lines, and only once both are in the registry: a twin carried alone ships unpaired, and the run that
 * brings the other one links the two. The link is the registry's, not the guides' text, so it changes neither digest that content.ts checks.
 *
 * ⚠️ It checks Reach when it runs, and eno-deploy.sh does not. Run it right before the deploy: a guide rejected after being carried still ships unless this runs again and stops on it.
 *
 * PICTURES (2026-11-22): a guide may name AI illustrations by id in its `images` field (Reach draws them; the approval digest covers the field). Before any file is written, every
 * picture a carried guide names must be in eno's storage at listings/guides/<id>.webp: the ones missing are read from Reach (read-only), checked against their SHA-256 id, made
 * WebP with sharp, and uploaded without overwrite (the address never changes what it shows). That needs NEXT_PUBLIC_SUPABASE_URL and SUPABASE_SECRET_KEY in the environment
 * (`set -a; . ~/eno.vn/.env; set +a`); a guide with pictures is not carried without them. --dry-run reads, checks and converts everything (so it needs
 * them too when a picture is missing) and uploads nothing. What is enforced about a picture ALREADY in storage: while Reach still holds its PNG,
 * it must be the same picture (compared pixel by pixel at 64×36) at exactly the size the upload makes; once the guide is live and Reach has dropped
 * the PNG, a WebP of exactly that size — from then on what keeps the address honest is that only the admin key can write to the bucket. Reach
 * unreadable stops the run (fail closed).
 * Only eno's server (the admin key) writes to the listings bucket: sellers' uploads go through it, and the tombstone sweeper deletes only what
 * a removal queued, never guides/.
 *
 * Usage: bun scripts/carry-guides.mjs [--dry-run] [--max N] [--from-file rows.json]
 */
import { execFileSync } from 'node:child_process'
import { createHash } from 'node:crypto'
import { existsSync, readdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from 'node:fs'
import { homedir } from 'node:os'
import { join } from 'node:path'
import { fileURLToPath } from 'node:url'

const ROOT = join(fileURLToPath(import.meta.url), '..', '..')
const REGISTRY = join(ROOT, 'src/lib/guides/registry.ts')
const CONTENT = join(ROOT, 'src/content/guides')
const GENERATED = join(ROOT, 'src/lib/guides/content.generated.ts')
/** Guides merged into an older page and redirected (src/lib/guides/merged.ts): never carried again, whatever Reach says. */
const MERGED = join(ROOT, 'src/lib/guides/merged-guides.json')
const OPEN = '  // <generated-guides>'
const CLOSE = '  // </generated-guides>'
const FIELDS = ['slug', 'lang', 'published', 'updated', 'released', 'reviewed', 'reviewedDigest', 'pair']
const SLUG = /^[a-z0-9]+(?:-[a-z0-9]+)*$/
const BEING_WRITTEN = ['idea', 'writing', 'draft', 'failed']

/**
 * Texts Reach still holds that eno.vn has since corrected here, with the owner's approval (the Decree 393 corrections, 2026-12-24), by their exact digest. Reach has no way to take a
 * finished correction to a live guide, so without this the next carry would put the old law back. Any other text approved in Reach is new and comes over as usual: read a rewrite of
 * one of these against eno.vn's text first, because the writer started from the old one. Drop a line once Reach holds the corrected text (the eleven of 24 December did on the 25th).
 */
/** @type {Set<string>} */
export const SUPERSEDED = new Set([
  'c92108bd139298fe', // district-1-ho-chi-minh-city (search texts, 2027-01-03)
  '3522b0f7b1e97805', // nen-mua-laptop-14-inch-hay-15-6-inch (search texts, 2027-01-03)
  '23c04d65403a915d', // iphone-mau-cam-bi-chuyen-hong (search titles, 2027-01-03)
  '5a4f8fb26709e0ed', // orange-iphone-turning-pink (search titles, 2027-01-03)
  'dd7ec3113917e1d2', // vietnam-cities-compared (search titles, 2027-01-03)
  '2b7c55744abf31f9', // 2005-hyundai-avante-for-sale (brought into 2027, 2027-01-01)
  '21138a155c0bf1a0', // 2008-toyota-camry-for-sale (brought into 2027, 2027-01-01)
  'e5d94da3eeebcb6a', // 2019-lexus-rx-350-for-sale (brought into 2027, 2027-01-01)
  'fc0904dbd4ba8b08', // 55-inch-4k-tv-price-vietnam (brought into 2027, 2027-01-01)
  '974779275fd4c488', // agentic-commerce-la-gi (brought into 2027, 2027-01-01)
  'ce9ac0b4d9aca697', // agentic-commerce-vietnam (brought into 2027, 2027-01-01)
  'd728e8dc43f9f752', // ai-ban-hang (brought into 2027, 2027-01-01)
  '990c9c7ee89d6b49', // ai-for-selling-online-small-shop-vietnam (brought into 2027, 2027-01-01)
  'a79ee9b47bbfda46', // alpha-housing-hanoi-apartments (brought into 2027, 2027-01-01)
  'f6e579831cd16a49', // apartment-for-rent-in-tay-ho (brought into 2027, 2027-01-01)
  'ca09a57f32fd1ae8', // apartment-rental-websites-hanoi (brought into 2027, 2027-01-01)
  'a0549a907e069599', // apartments-for-rent-ho-chi-minh-city-by-district (brought into 2027, 2027-01-01)
  '5fd22117eb85c966', // app-giup-viec-don-dep-sua-chua-tai-nha (brought into 2027, 2027-01-01)
  'ca645e2ab4d0c669', // apple-watch-series-10-cu (brought into 2027, 2027-01-01)
  '0a35fe5168c87bcc', // ban-xe-may-cu-sai-gon-nguoi-nuoc-ngoai (brought into 2027, 2027-01-01)
  'cfccb73420ba7275', // bang-lai-xe-quoc-te-lai-xe-o-viet-nam (brought into 2027, 2027-01-01)
  '9df7351c253eaac3', // best-apartment-rental-websites-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '0b0313261da677e1', // best-classifieds-site-in-vietnam-for-expats (brought into 2027, 2027-01-01)
  'a98f726fdb622ffd', // best-classifieds-sites-vietnam-foreigners (brought into 2027, 2027-01-01)
  '2fe02f5e735c8656', // best-schools-to-work-for-in-ho-chi-minh-city (brought into 2027, 2027-01-01)
  'd0e5330e1ef116df', // best-site-to-buy-a-second-hand-car-in-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '9a50c14de8728ed4', // buy-used-car-ho-chi-minh-city (brought into 2027, 2027-01-01)
  'd52bc1f73e0513aa', // buy-used-motorbike-vietnam (brought into 2027, 2027-01-01)
  '8ac90d818bc60dcd', // cac-loai-samsung (brought into 2027, 2027-01-01)
  'b6c3c97aa45b4718', // cac-thanh-pho-lon-viet-nam-nen-song-o-dau (brought into 2027, 2027-01-01)
  'da85582449e4f087', // can-ho-dich-vu-hay-can-ho-thuong-tphcm (brought into 2027, 2027-01-01)
  '5a4c5d60abe9f0fc', // can-ho-dich-vu-tphcm-la-gi-gia-thue (brought into 2027, 2027-01-01)
  '42678a6da7f56782', // cellphones-gia-dien-thoai-laptop-bao-hanh-doi-tra (brought into 2027, 2027-01-01)
  'd40a5e67d0e2d2ee', // cellphones-vietnam-phones-and-laptops (brought into 2027, 2027-01-01)
  'ff8990047efc91f6', // central-vietnam-realty-da-nang-rentals (brought into 2027, 2027-01-01)
  'c028e47892d32fc3', // cheapest-phones-in-vietnam-after-2g (brought into 2027, 2027-01-01)
  '1b740f399a0f5cf4', // check-seller-before-paying-vietnam (brought into 2027, 2027-01-01)
  '6b4d4400ecfaa99e', // cho-do-cu-quan-1-binh-thanh-sai-gon (brought into 2027, 2027-01-01)
  '549cb144ce57f945', // cho-nguoi-nuoc-ngoai-thue-nha-tphcm (brought into 2027, 2027-01-01)
  'aa37bb087aae0692', // cho-thue-can-ho-nguoi-nuoc-ngoai-tphcm (brought into 2027, 2027-01-01)
  'e65cec387c386ddf', // cho-thue-can-ho-tphcm (brought into 2027, 2027-01-01)
  '3d7a1896346fe896', // choosing-an-english-centre-in-ho-chi-minh-city (brought into 2027, 2027-01-01)
  'ee7553e1f93b964e', // chuyen-do-ra-khoi-viet-nam-container-m3-duong-bien (brought into 2027, 2027-01-01)
  '82a729f0c65cb73a', // chuyen-nha-district-2-district-7-binh-thanh (brought into 2027, 2027-01-01)
  '73f06eee87d2a5ba', // chuyen-nha-tphcm-5-dieu-kiem-tra-truoc-khi-thue (brought into 2027, 2027-01-01)
  '3bc513bf53079082', // chuyen-nha-tphcm-bang-cong-ty-chuyen-nha (brought into 2027, 2027-01-01)
  '5d152f21e68c2f66', // chuyen-nha-tphcm-checklist-chi-phi-xe-tai (brought into 2027, 2027-01-01)
  '555ad91314e527fd', // chuyen-nha-tphcm-chung-cu-gia-cuoc-xe-tai (brought into 2027, 2027-01-01)
  '1d4d9b118b94625b', // chuyen-nha-tphcm-nhung-loi-can-tranh (brought into 2027, 2027-01-01)
  '72be9f86cf13b582', // chuyen-nha-tron-goi-ha-noi (brought into 2027, 2027-01-01)
  '53c3711297caa4e3', // classifieds-sites-vietnam (brought into 2027, 2027-01-01)
  'e37dda73a734c0d8', // cua-hang-ban-iphone-gan-day (brought into 2027, 2027-01-01)
  '8ccbc878af64ee85', // cua-hang-noi-that-quan-7-binh-thanh (brought into 2027, 2027-01-01)
  '9fde18503f3230e9', // dang-ho-so-giao-vien-tieng-anh-o-dau (brought into 2027, 2027-01-01)
  '72c0f0b246c2977d', // dang-tin-cho-thue-can-ho-mien-phi (brought into 2027, 2027-01-01)
  '7acd4a632df75b87', // dang-tin-rao-vat-mien-phi (brought into 2027, 2027-01-01)
  'ce38a05af94003e6', // danh-gia-noi-lam-viec-giao-vien-tphcm (brought into 2027, 2027-01-01)
  '75f88a2a168d19b1', // di-chuyen-ban-tho-trong-nha (brought into 2027, 2027-01-01)
  'c2b17388923774b5', // dich-vu-chuyen-nha-tron-goi-tphcm (brought into 2027, 2027-01-01)
  '5c55c41fe480b564', // dien-thoai-duoi-100-do (brought into 2027, 2027-01-01)
  '1778b28dacf7d115', // dien-thoai-gia-re-nhat-viet-nam (brought into 2027, 2027-01-01)
  '8f5184c75538d3ea', // dien-thoai-vui-gia-may-cu-bao-hanh-sua-chua (brought into 2027, 2027-01-01)
  '576d79e68f2a622c', // dien-thoai-vui-phones-and-repairs (brought into 2027, 2027-01-01)
  'f0a67771143ec65f', // district-1-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '423329b614e4806b', // district-7-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '2d604676132eb81b', // don-nha-thanh-ly-tu-quan-ao (brought into 2027, 2027-01-01)
  '7219f09b55b613ee', // dung-motorbikes-rental-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '91072c7449c7b661', // english-teacher-profile-sites-vietnam (brought into 2027, 2027-01-01)
  'f01a9dec450e85a9', // english-teaching-jobs-in-ho-chi-minh-city (brought into 2027, 2027-01-01)
  'c68334ab11d58338', // english-teaching-jobs-in-vietnam (brought into 2027, 2027-01-01)
  '1c300999bcb36f86', // esim-du-lich-viet-nam-hay-sim-noi-dia (brought into 2027, 2027-01-01)
  '3cd12cf4e0f378a7', // evisa-saigon-work-permit-and-trc-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '836cde457edb80d3', // f966-samsung-la-may-gi (brought into 2027, 2027-01-01)
  '824e2f00ecd837ae', // f966-samsung (brought into 2027, 2027-01-01)
  '19f569fcf9cb0c2f', // facebook-marketplace-alternatives-vietnam (brought into 2027, 2027-01-01)
  '41a21903b7986e37', // ford-everest-ambiente-for-sale (brought into 2027, 2027-01-01)
  'cf0030ad9ccb80b1', // free-classifieds-vietnam (brought into 2027, 2027-01-01)
  '19290b13970a1b0e', // free-rental-listing-sites-vietnam (brought into 2027, 2027-01-01)
  'dc1d7275edc2a9b8', // freedos-laptop (brought into 2027, 2027-01-01)
  'ddd6426ffbe94210', // furniture-shops-in-district-7-and-binh-thanh (brought into 2027, 2027-01-01)
  '8bcba93dd67b4a05', // germ-clothing (brought into 2027, 2027-01-01)
  'b732e8199cc21bf6', // gia-thue-can-ho-1-phong-ngu-quan-1-tphcm (brought into 2027, 2027-01-01)
  'dbbd4d8507cb227c', // gia-thue-can-ho-tp-ho-chi-minh-theo-quan (brought into 2027, 2027-01-01)
  '6d56a350990d2a16', // gia-thue-nha-tphcm-theo-quan (brought into 2027, 2027-01-01)
  '7a46594984bf3be5', // gia-thue-xe-may-theo-thang-o-sai-gon (brought into 2027, 2027-01-01)
  'b70d66b3a99f8385', // giao-vien-ban-ngu-tieng-anh-tphcm (brought into 2027, 2027-01-01)
  '83e2dfd434686bc8', // giay-phep-lao-dong-the-trc-tphcm-evisa-saigon (brought into 2027, 2027-01-01)
  'b26cfbc39f8aa628', // goplus-rentals-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '27f5d5f4c719488b', // goplus-thue-nha (brought into 2027, 2027-01-01)
  '5b440f3b56746095', // ha-giang-loop-tour (brought into 2027, 2027-01-01)
  'a8025656f11130ad', // haga-smartech-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '4dd1a8584b7290be', // haga-smartech-thao-dien-gia-sua-chua-bao-hanh (brought into 2027, 2027-01-01)
  '3c35d5f1f9be7e48', // himoto-motorbike-rental-hanoi (brought into 2027, 2027-01-01)
  'f6aee872fe8c1c0e', // hire-a-foreign-english-teacher-in-vietnam (brought into 2027, 2027-01-01)
  'acdf9d69f8165850', // hiring-foreign-teachers-work-permit-costs-vietnam (brought into 2027, 2027-01-01)
  'aa804e682c89bba5', // hoang-ha-mobile-buying-a-phone-in-vietnam (brought into 2027, 2027-01-01)
  '56e5f943d658ee2f', // hoang-ha-mobile-gia-dien-thoai-laptop-bao-hanh (brought into 2027, 2027-01-01)
  '5f7dd1eca87f3453', // home-services-apps-vietnam (brought into 2027, 2027-01-01)
  '82aef7802d2d12d0', // honda-wave-s-for-sale (brought into 2027, 2027-01-01)
  'b032fd7649096e2f', // hop-dong-thue-la-gi-ben-cho-thue-ben-thue (brought into 2027, 2027-01-01)
  '9b2e7abc1b5c8c50', // hourly-housekeeping-jobs-in-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '876dfbbba02a4ee1', // house-for-rent-in-da-nang (brought into 2027, 2027-01-01)
  '8344999dd39c7b3f', // housing-in-vietnam-for-expats (brought into 2027, 2027-01-01)
  '49efaa1ede6a5fda', // housing-saigon-apartments-for-rent (brought into 2027, 2027-01-01)
  'ffe66641193f5b08', // how-much-is-a-motorbike-rental-per-month-in-saigon (brought into 2027, 2027-01-01)
  '0020ff07b9b2183e', // how-much-is-rent-for-an-apartment-in-ho-chi-minh-city-by-district-right-now (brought into 2027, 2027-01-01)
  '631e76cf90504843', // how-to-avoid-fake-rental-listings-and-deposit-scams-in-vietnam (brought into 2027, 2027-01-01)
  'ac6d72f4bef8ede9', // how-to-buy-furniture-and-appliances-when-you-arrive-in-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '63d4d6a7c63681b9', // how-to-check-a-used-motorbike-s-papers-before-buying-in-vietnam (brought into 2027, 2027-01-01)
  '2f25746dde28ef11', // how-to-find-a-job-in-ho-chi-minh-city-as-a-foreigner (brought into 2027, 2027-01-01)
  '50e5a1c94fc97e44', // how-to-find-an-apartment-in-ho-chi-minh-city (brought into 2027, 2027-01-01)
  'd442ea4cc93125cf', // how-to-move-house-in-ho-chi-minh-city-with-a-moving-company (brought into 2027, 2027-01-01)
  '7aa1f3e7b9570c68', // how-to-rent-an-apartment-in-vietnam-as-a-foreigner-step-by-step (brought into 2027, 2027-01-01)
  '22914a9bfcab7cb2', // hp-pavilion-14-ce3xxx (brought into 2027, 2027-01-01)
  'ca2f791fd733e8d2', // hp-pavilion-15-cs1xxx (brought into 2027, 2027-01-01)
  '851d9cde5d5de35e', // international-driving-permit-vietnam (brought into 2027, 2027-01-01)
  'df75802d5a57f290', // international-schools-in-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '28aa6f4f8fc02aca', // iphone-cu (brought into 2027, 2027-01-01)
  'ae9259cbf5f19984', // iphone-price-in-vietnam-vs-abroad (brought into 2027, 2027-01-01)
  '4d5be242e809a88d', // iphones-for-sale-near-me (brought into 2027, 2027-01-01)
  'b9dbb69d41ec1f39', // is-15-million-dong-a-month-a-fair-price-for-a-1-bedroom-in-district-1 (brought into 2027, 2027-01-01)
  '5248f85e61784fa9', // jhouse-apartments-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '17ee46c33bc66d96', // job-scams-in-vietnam-and-how-to-avoid-them (brought into 2027, 2027-01-01)
  'edcaa143947f244f', // jobs-for-foreigners-in-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '5280aee546487c81', // jobs-in-vietnam-for-english-speakers (brought into 2027, 2027-01-01)
  '1384105f3999493b', // kiem-tra-giay-to-xe-may-cu-truoc-khi-mua (brought into 2027, 2027-01-01)
  'd99e8de2ab86a148', // kiem-tra-nguoi-ban-uy-tin-truoc-khi-chuyen-tien (brought into 2027, 2027-01-01)
  '544772a64a8911e5', // kinh-nghiem-di-ha-giang-loop-cung-duong-gia-tour-bang-lai (brought into 2027, 2027-01-01)
  '56c4c55b8e72783b', // laptop-dell-core-i3-cu (brought into 2027, 2027-01-01)
  '8921f572c2a89180', // laptop-free-dos-co-nen-mua (brought into 2027, 2027-01-01)
  '11da4e55e30c3524', // letfind-me-tim-su-kien-dia-diem-viet-nam (brought into 2027, 2027-01-01)
  '0e2dc4f0a595dcd8', // letfind-me-vietnam-events-and-places (brought into 2027, 2027-01-01)
  '6169c5ed97deb31b', // lua-dao-mua-ban-do-cu-cach-phong-tranh (brought into 2027, 2027-01-01)
  '19277b0077311be9', // lua-dao-thue-nha-dat-coc-cach-phong-tranh (brought into 2027, 2027-01-01)
  'a00fa49ad1356e37', // lua-dao-viec-lam-cach-nhan-biet-va-phong-tranh (brought into 2027, 2027-01-01)
  '4cd10a5384a55e68', // macbook-cu (brought into 2027, 2027-01-01)
  '24ce332c49ac1215', // macbook-screen-replacement-thu-duc (brought into 2027, 2027-01-01)
  'd1dd68ec80308416', // man-hinh-dell-24-inch-cu (brought into 2027, 2027-01-01)
  '9ff186a72c22a0f1', // manage-apartment-from-abroad-vietnam (brought into 2027, 2027-01-01)
  'da161c28e7548caa', // meat-grinder-for-sale-vietnam (brought into 2027, 2027-01-01)
  '3b23b612e4fae9ac', // mitsubishi-pajero-v6-3-0-for-sale (brought into 2027, 2027-01-01)
  '35e39f3b9a26ac05', // monthly-rental-hoi-an (brought into 2027, 2027-01-01)
  'fb46678f38123b52', // moving-an-altar-within-the-house (brought into 2027, 2027-01-01)
  'b79fd0694871171b', // moving-company-or-a-truck-you-load-yourself-in-ho-chi-minh-city-which-is-better (brought into 2027, 2027-01-01)
  'd727a88e9ccc3d8c', // moving-house-checklist-for-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '558d91966bbfff85', // moving-house-in-district-2-district-7-and-binh-thanh (brought into 2027, 2027-01-01)
  '5bc7507ba524f7fd', // moving-house-in-hanoi (brought into 2027, 2027-01-01)
  'ed4cdbe1ec90e62c', // moving-house-in-ho-chi-minh-city-mistakes-to-avoid (brought into 2027, 2027-01-01)
  '80980bbc15a01479', // moving-house-in-ho-chi-minh-city-what-expats-need-to-know (brought into 2027, 2027-01-01)
  'df5f25f8de1f97d6', // moving-service-thing-to-check-before-hiring (brought into 2027, 2027-01-01)
  'a4433cf1bd3668ee', // moving-truck-sizes-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '5117c11c2564585f', // mua-ban-hyundai-avante-2005-cu (brought into 2027, 2027-01-01)
  'da6b5f06b7b51e97', // mua-ban-o-to-cu-gia-kiem-tra-sang-ten (brought into 2027, 2027-01-01)
  '4c75c8ced399a1b3', // mua-ban-pajero-v6-3-0-cu (brought into 2027, 2027-01-01)
  'a09417b44e667704', // mua-dien-thoai-gia-re-o-dau (brought into 2027, 2027-01-01)
  '084079317f9734fc', // mua-dien-thoai-laptop-cu-o-dau-uy-tin (brought into 2027, 2027-01-01)
  '506efc376926e02d', // mua-do-noi-that-cu-o-dau (brought into 2027, 2027-01-01)
  '58e2780e8b4abd65', // mua-ford-everest-ambiente-cu (brought into 2027, 2027-01-01)
  'ac3e8208df86d37e', // mua-honda-wave-s-cu (brought into 2027, 2027-01-01)
  '6450a0fcb12abffb', // mua-iphone-o-viet-nam-co-re-hon-khong (brought into 2027, 2027-01-01)
  'a686cf437f855d17', // mua-laptop-hp-pavilion-14-ce3-cu-kiem-tra-cau-hinh-pin (brought into 2027, 2027-01-01)
  '5ef3cc24befc6f9e', // mua-laptop-hp-pavilion-15-cs1xxx-cu (brought into 2027, 2027-01-01)
  '6563d8818c274910', // mua-lexus-rx350-2019-cu (brought into 2027, 2027-01-01)
  '167db4f7f3f0a26e', // mua-may-xay-thit (brought into 2027, 2027-01-01)
  '6fb002ffb030bf78', // mua-noi-that-do-dien-may-tphcm (brought into 2027, 2027-01-01)
  'f59afdb6b63bbe9b', // mua-o-to-cu-tphcm-trang-nao-tot-nhat (brought into 2027, 2027-01-01)
  '0a9c1bc9a8a9b625', // mua-quan-ao-germe-o-dau (brought into 2027, 2027-01-01)
  '093d9b074854652e', // mua-tivi-4k-55-inch (brought into 2027, 2027-01-01)
  '662ead2d64cfa8d8', // mua-tivi-tcl-55-inch (brought into 2027, 2027-01-01)
  '88312784122b546d', // mua-xe-camry-2008-cu (brought into 2027, 2027-01-01)
  '2c8addaec47f72f4', // mua-xe-luot-tphcm-gia-sang-ten (brought into 2027, 2027-01-01)
  '08bc87396b8cc320', // mua-xe-may-cu-o-dau (brought into 2027, 2027-01-01)
  '232c72808a99afe8', // mua-xe-o-to-cu-tphcm (brought into 2027, 2027-01-01)
  '383e3bebe7841154', // muaban-net-alternative (brought into 2027, 2027-01-01)
  'fa52d8b619a73222', // native-english-tutor-ho-chi-minh-city (brought into 2027, 2027-01-01)
  'dacd4f67ccff901c', // nha-hat-vinpearl-ocean-city-ve-dat-nuoc-thien-hung-ca (brought into 2027, 2027-01-01)
  '3788616f78df2f32', // nha-o-cho-nguoi-nuoc-ngoai-tai-viet-nam (brought into 2027, 2027-01-01)
  '49c165810b7d975e', // o-to-luot-sai-gon-used-cars-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '86bb4f46193a6e89', // olx-carousell-o-viet-nam (brought into 2027, 2027-01-01)
  'c8ced431613a8f12', // olx-carousell-vietnam (brought into 2027, 2027-01-01)
  '43bbaeb66bc6d5e3', // pet-friendly-apartment-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '608042cf2d4dccbb', // phong-tro-cho-thue (brought into 2027, 2027-01-01)
  '2bbcd804e2ad23b8', // phong-tro-sinh-vien-gan-rmit-quan-7 (brought into 2027, 2027-01-01)
  '7b3d3378bfb7d4ab', // plumber-prices-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '50b32b81f99753b7', // private-driver-and-car-rental-in-district-2-and-district-7 (brought into 2027, 2027-01-01)
  '3f1420842c3267fb', // quan-1-tphcm-thue-can-ho (brought into 2027, 2027-01-01)
  '0b95d387e00e9a59', // quan-ly-cho-thue-can-ho-khi-o-nuoc-ngoai (brought into 2027, 2027-01-01)
  '25d58d53da18186f', // rent-car-motorbike-hanoi (brought into 2027, 2027-01-01)
  '197030a32a427147', // rent-prices (brought into 2027, 2027-01-01)
  '37e0c262d222a994', // rent-your-apartment-to-foreigners-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '89279ca96651c6f5', // rental-car-classes-vietnam-seats-luggage-licence (brought into 2027, 2027-01-01)
  '3108673da73dc558', // renting-a-car-in-vietnam-mistakes-to-avoid (brought into 2027, 2027-01-01)
  'ca8dad39bffa5960', // renting-a-motorbike-in-ho-chi-minh-city (brought into 2027, 2027-01-01)
  'a6985e6154e2d9bd', // renting-an-apartment-in-hanoi (brought into 2027, 2027-01-01)
  '84ca1515811429cd', // renting-to-foreigners-ho-chi-minh-city (brought into 2027, 2027-01-01)
  'e0d24deb2357f890', // review-trung-tam-tieng-anh-tphcm (brought into 2027, 2027-01-01)
  'bd2d043752a2d800', // rooms-for-rent-in-vietnam (brought into 2027, 2027-01-01)
  '5120e3c03fc9c049', // saigon-cribs-apartments-for-rent (brought into 2027, 2027-01-01)
  'e2fd981b4eecc9dc', // saigon-cribs-thue-can-ho-tphcm-gia-dieu-khoan (brought into 2027, 2027-01-01)
  '8e9999149bb81dd8', // saigonmoving (brought into 2027, 2027-01-01)
  '1e098321850b7f56', // samsung-cu (brought into 2027, 2027-01-01)
  '4917e13a1674650a', // samsung-z-fold-7-cu (brought into 2027, 2027-01-01)
  '3f45bec9509bb010', // scooter-hire-near-me (brought into 2027, 2027-01-01)
  'ca403dcc789c4d8a', // scooter-models-vietnam-engine-fuel-seat-height (brought into 2027, 2027-01-01)
  'f896cf933dd95979', // second-hand-marketplace-scams-in-vietnam-and-how-to-avoid-them (brought into 2027, 2027-01-01)
  '7ced6d9a9294db81', // second-hand-markets-in-district-1-and-binh-thanh (brought into 2027, 2027-01-01)
  '29d498a44b0a280a', // self-drive-car-rental-hanoi (brought into 2027, 2027-01-01)
  'bac04c1aa7d512b5', // sell-used-motorbike-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '5d5a24fa7276c773', // selling-an-old-wardrobe-when-moving-house-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '3ece8e6976279bd5', // selling-up-before-leaving-vietnam (brought into 2027, 2027-01-01)
  '55ab569e755ae5aa', // serviced-apartment-vs-apartment-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '163da285774a5bf1', // serviced-apartment (brought into 2027, 2027-01-01)
  '614ebd995e89d5c5', // shipping-household-goods-out-of-vietnam (brought into 2027, 2027-01-01)
  'ee5022c72caa02e4', // short-term-apartment-rental-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '402324499a92a77b', // smartphone-under-100 (brought into 2027, 2027-01-01)
  'c7da1b396d870345', // so-sanh-xe-tay-ga-chieu-cao-yen-muc-tieu-hao-xang (brought into 2027, 2027-01-01)
  '392c12f1d034fd2a', // student-room-near-rmit-saigon (brought into 2027, 2027-01-01)
  'ff290ae6bbc5610b', // sunwah-pearl-apartments-for-rent (brought into 2027, 2027-01-01)
  '1ee6022af4797e9f', // tcl-55-inch-tv-vietnam (brought into 2027, 2027-01-01)
  'b0e2543e05a710cf', // teaching-teachers-jobs (brought into 2027, 2027-01-01)
  '2e5e0a4add59cd35', // thanh-ly-do-truoc-khi-roi-viet-nam-ban-noi-that-xe-may (brought into 2027, 2027-01-01)
  '5cfffaa59f0a0701', // thanh-ly-ghe-van-phong (brought into 2027, 2027-01-01)
  '1ce075c1034c21c9', // thay-man-hinh-macbook-quan-thu-duc (brought into 2027, 2027-01-01)
  '846234731e07aaf3', // thay-the-facebook-marketplace-o-viet-nam (brought into 2027, 2027-01-01)
  'e85a93e2d27f66c0', // thay-the-muaban-net-dang-tin-mien-phi (brought into 2027, 2027-01-01)
  '858bd77bd25fb881', // the-extra-mile-motorbike-rental (brought into 2027, 2027-01-01)
  '22aff78c279bfd91', // tho-sua-ong-nuoc (brought into 2027, 2027-01-01)
  '131561f0db57ee80', // thue-can-ho-alpha-housing-hanoi (brought into 2027, 2027-01-01)
  'dc6c5fdc44e1d5fd', // thue-can-ho-da-nang-cvr-gia-thue-dieu-kien (brought into 2027, 2027-01-01)
  'ce0981e3cf563994', // thue-can-ho-jhouse-ho-chi-minh-gia-dieu-khoan (brought into 2027, 2027-01-01)
  '1f8d0d9f37bb466c', // thue-can-ho-ngan-han-sai-gon-1-3-thang (brought into 2027, 2027-01-01)
  '8d39354291925b0d', // thue-can-ho-nuoi-thu-cung-tphcm (brought into 2027, 2027-01-01)
  '7beddabde150557a', // thue-can-ho-o-ha-noi (brought into 2027, 2027-01-01)
  'a65fd98f5e5573ca', // thue-can-ho-sunwah-pearl-binh-thanh (brought into 2027, 2027-01-01)
  '90ca5a7aa599e486', // thue-can-ho-tay-ho (brought into 2027, 2027-01-01)
  'e9a4b20fff3b2518', // thue-can-ho-tphcm-housing-saigon (brought into 2027, 2027-01-01)
  '0c4aefd9ccbd05ef', // thue-can-ho-viet-nam-cho-nguoi-nuoc-ngoai (brought into 2027, 2027-01-01)
  '064d20d48f0d4c14', // thue-chung-cu-tphcm (brought into 2027, 2027-01-01)
  '595c456b83777c21', // thue-nha-da-nang-gia-theo-khu-vuc (brought into 2027, 2027-01-01)
  '18907c297059699b', // thue-nha-hoi-an-theo-thang (brought into 2027, 2027-01-01)
  'ede275aa98b0bcd5', // thue-nha-quan-7-phu-my-hung (brought into 2027, 2027-01-01)
  'c3b6f2f3c19345e6', // thue-o-to-viet-nam-bang-lai-bao-hiem-loi-thuong-gap (brought into 2027, 2027-01-01)
  '8be796647bbffad9', // thue-xe-co-tai-xe-quan-2-quan-7 (brought into 2027, 2027-01-01)
  '56a04691c2e315d7', // thue-xe-may-dung-motorbikes-sai-gon (brought into 2027, 2027-01-01)
  '0cc574ded4308c7b', // thue-xe-may-himoto-ha-noi (brought into 2027, 2027-01-01)
  '79cb8db2535a2c87', // thue-xe-may-o-to-tu-lai-ha-noi (brought into 2027, 2027-01-01)
  'c102ad1a3b54e6aa', // thue-xe-may-sai-gon-kinh-nghiem (brought into 2027, 2027-01-01)
  'c7d885c82c3f6a95', // thue-xe-may-sai-gon-the-extra-mile-gia-tien-coc (brought into 2027, 2027-01-01)
  '51fd45ce4882af44', // thue-xe-may-theo-thang-sai-gon (brought into 2027, 2027-01-01)
  'be1ac431fdbb1709', // thue-xe-tai-chuyen-nha-tphcm-kich-thuoc-gio-cam (brought into 2027, 2027-01-01)
  '91f3b7e235d29346', // thue-xe-tai-tu-boc-hay-cong-ty-chuyen-nha-tphcm (brought into 2027, 2027-01-01)
  '40711562819c25e7', // thue-xe-tay-ga-gan-day-giao-xe-tan-noi (brought into 2027, 2027-01-01)
  '092fd46a25980404', // thue-xe-tu-lai-can-bang-lai-hang-gi (brought into 2027, 2027-01-01)
  '5eb77feba5ca34eb', // thue-xe-tu-lai-ha-noi (brought into 2027, 2027-01-01)
  '86f6cde061bfd449', // tim-viec-day-tieng-anh-o-viet-nam (brought into 2027, 2027-01-01)
  '250bf9de4c3acc65', // tim-viec-giup-viec-nha-theo-gio-tai-tphcm (brought into 2027, 2027-01-01)
  '97be378c86baa74b', // tim-viec-lam-tphcm-cho-nguoi-nuoc-ngoai (brought into 2027, 2027-01-01)
  '7dc1baef9c3a44ba', // trang-rao-vat-cho-nguoi-nuoc-ngoai-o-viet-nam (brought into 2027, 2027-01-01)
  '81bc949419eff09e', // trang-rao-vat-cho-nguoi-nuoc-ngoai-viet-nam (brought into 2027, 2027-01-01)
  '704cf35770b11bc5', // trang-rao-vat-viet-nam (brought into 2027, 2027-01-01)
  '5265059eb4ed6ed8', // trang-web-thue-can-ho-ha-noi (brought into 2027, 2027-01-01)
  '5770c7e7b201fa4e', // trang-web-thue-can-ho-tphcm-uy-tin (brought into 2027, 2027-01-01)
  '74c0e90c481a4d79', // trang-web-thue-nha-cho-nguoi-nuoc-ngoai (brought into 2027, 2027-01-01)
  'e6fd0035c4e376f8', // truong-quoc-te-tphcm (brought into 2027, 2027-01-01)
  'a433952d7772e6a0', // tu-lanh-cu (brought into 2027, 2027-01-01)
  '1aff78da735a601b', // tuyen-giao-vien-nuoc-ngoai-day-tieng-anh (brought into 2027, 2027-01-01)
  'e5cfbd0c0ca50a49', // tuyen-giao-vien-nuoc-ngoai (brought into 2027, 2027-01-01)
  '03cb1de92f4ea410', // types-of-samsung-phones (brought into 2027, 2027-01-01)
  '7c9788b1d7d07f66', // used-50cc-motorbike-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '88377b01d4126ac9', // used-apple-watch-series-10-vietnam (brought into 2027, 2027-01-01)
  'fcb8dc0e329a62cc', // used-cars-for-sale-vietnam (brought into 2027, 2027-01-01)
  '92992c5f13fa8ddd', // used-dell-24-inch-monitor (brought into 2027, 2027-01-01)
  '8836e1ccbc5ac040', // used-dell-core-i3-laptop (brought into 2027, 2027-01-01)
  '9e0adf016bba9c29', // used-fridge-prices-vietnam (brought into 2027, 2027-01-01)
  '0747a5b12fb269bd', // used-furniture-vietnam (brought into 2027, 2027-01-01)
  '4b26287c8023f09b', // used-iphone-prices-vietnam-by-model (brought into 2027, 2027-01-01)
  'da59daf464a21622', // used-macbook-prices-vietnam-by-model (brought into 2027, 2027-01-01)
  'afb7adcdf23fedfa', // used-office-chairs-vietnam (brought into 2027, 2027-01-01)
  '827b46f355f679e2', // used-samsung-prices-vietnam-by-model (brought into 2027, 2027-01-01)
  '5f87db3b58f7ef2d', // used-samsung-z-fold-7-price-in-vietnam (brought into 2027, 2027-01-01)
  '45f2fe755680ccb8', // used-xiaomi-prices-vietnam-by-model (brought into 2027, 2027-01-01)
  'f1d130912176afbf', // viec-lam-cho-nguoi-nuoc-ngoai-tai-tphcm (brought into 2027, 2027-01-01)
  'd5d3e038afbf609d', // viec-lam-giao-vien-tieng-anh-tai-viet-nam-2026 (brought into 2027, 2027-01-01)
  '7f72ab2d7bebbd58', // viec-lam-giao-vien-tieng-anh-tphcm (brought into 2027, 2027-01-01)
  '591ffbe13db89a43', // viec-lam-tieng-anh-o-viet-nam-cho-nguoi-nuoc-ngoai (brought into 2027, 2027-01-01)
  '7ab373fdc0891281', // vietnam-cities-compared (brought into 2027, 2027-01-01)
  '41cf809176bbeb09', // vietnam-esim-or-a-local-sim-card-which-is-better (brought into 2027, 2027-01-01)
  '8fd6c83b6d2519dc', // vietnam-listings-in-your-language (brought into 2027, 2027-01-01)
  'adf3e9857db7c0b1', // vinpearl-theatre-ocean-city (brought into 2027, 2027-01-01)
  'ecbbffcf093e7970', // what-is-a-lease (brought into 2027, 2027-01-01)
  'c463b159f4cfcb47', // where-to-buy-a-cheap-phone-in-vietnam (brought into 2027, 2027-01-01)
  'c41cc493c1346ac5', // where-to-buy-used-electronics-vietnam (brought into 2027, 2027-01-01)
  'f3e78ca72ad5ad77', // where-to-rent-a-motorbike-monthly-in-saigon (brought into 2027, 2027-01-01)
  'a4734e3b9b7cfb74', // xe-may-50cc-cu (brought into 2027, 2027-01-01)
  'ad13a20954c03637', // xiaomi-cu (brought into 2027, 2027-01-01)
  '435fd3154d0e6693', // apartments-for-rent-in-thao-dien-and-district-7 (brought into 2027, 2027-01-01)
  '1b90abd7d2c31a97', // binh-tan-apartment-rents-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '5f8f0f0d463c5f06', // binh-thanh-apartment-rents-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '1de1dd0f2ac2f0cc', // cac-quan-tphcm-nen-thue-nha-o-dau (brought into 2027, 2027-01-01)
  'fad29ac5d1638135', // can-ho-studio-la-gi-dien-tich-gia-thue (brought into 2027, 2027-01-01)
  '998fe12670206b22', // district-10-apartment-rents-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '8cfccbcf7962ceb7', // district-12-apartment-rents-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '3f0850d1e389d05c', // district-2-apartment-rents-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '13e65ee1c10c32c5', // district-3-apartment-rents-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '79331577606d5200', // district-4-apartment-rents-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '61501da110faf068', // district-6-apartment-rents-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '3045bb22e61cb136', // furnished-apartments-for-rent-ho-chi-minh-city (brought into 2027, 2027-01-01)
  'd906425175c85837', // gia-thue-can-ho-binh-tan-tphcm (brought into 2027, 2027-01-01)
  '99d6fac64a887f09', // gia-thue-can-ho-binh-thanh-theo-dien-tich (brought into 2027, 2027-01-01)
  'ae6dc93c79ed9d17', // gia-thue-can-ho-district-6-trung-vi (brought into 2027, 2027-01-01)
  '70dceb373ea0fa06', // gia-thue-can-ho-go-vap-tphcm (brought into 2027, 2027-01-01)
  'c6f6c6b89a7d5cc1', // gia-thue-can-ho-nha-be-tphcm-theo-dien-tich (brought into 2027, 2027-01-01)
  '7875518edc4b3cf4', // gia-thue-can-ho-phu-nhuan-tphcm (brought into 2027, 2027-01-01)
  '046040d19e56ad0d', // gia-thue-can-ho-quan-10-tphcm (brought into 2027, 2027-01-01)
  '7e352dcad736e69f', // gia-thue-can-ho-quan-12-tphcm (brought into 2027, 2027-01-01)
  '5b7a99138d9cdba9', // gia-thue-can-ho-quan-2-tphcm-trung-vi (brought into 2027, 2027-01-01)
  '89d1757be5a814bc', // gia-thue-can-ho-quan-3-tphcm (brought into 2027, 2027-01-01)
  'b87c1873a87ee59c', // gia-thue-can-ho-quan-4-tphcm (brought into 2027, 2027-01-01)
  'bbbcb31f78ec9382', // gia-thue-can-ho-tan-binh-tphcm (brought into 2027, 2027-01-01)
  '1c06f4b15f590e83', // gia-thue-can-ho-tan-phu-tphcm (brought into 2027, 2027-01-01)
  'a4dad329b463f491', // gia-thue-can-ho-thu-duc (brought into 2027, 2027-01-01)
  '43a47d689308dc5b', // gia-thue-can-ho-tp-ho-chi-minh-theo-quan (brought into 2027, 2027-01-01)
  'b434769361cec0fb', // gia-thue-nha-tphcm-theo-quan (brought into 2027, 2027-01-01)
  '22c1b08e23013318', // go-vap-apartment-rents-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '78f66c23b98e3b2c', // ho-chi-minh-city-districts (brought into 2027, 2027-01-01)
  '3db7e6da3abd54ed', // how-much-is-rent-for-an-apartment-in-ho-chi-minh-city-by-district-right-now (brought into 2027, 2027-01-01)
  'aaf4bd754c473f85', // nha-be-apartment-rents-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '78b27b1d199ea7ac', // phu-nhuan-apartment-rents-ho-chi-minh-city (brought into 2027, 2027-01-01)
  'cdc0f75dcb9defb5', // rent-prices (brought into 2027, 2027-01-01)
  '0862833224e173f9', // studio-apartment (brought into 2027, 2027-01-01)
  '71f027a5ce2a7842', // tan-binh-apartment-rents-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '1fcbf25479c83d7c', // tan-phu-apartment-rents-ho-chi-minh-city (brought into 2027, 2027-01-01)
  'd5e9eb7d43e00cfc', // thu-duc-apartment-rents-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '9f82722528fee5d8', // thue-can-ho-full-noi-that-tphcm-gia-theo-dien-tich (brought into 2027, 2027-01-01)
  '60a15b52867a9457', // thue-can-ho-thao-dien-quan-7-gia-thue (brought into 2027, 2027-01-01)
  'a9e0597aeb0853c2', // 7-seat-car-rental-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '51f3fd5ef573c1c4', // an-khanh-travel-car-rental-saigon (brought into 2027, 2027-01-01)
  '64deb2b9217f607e', // average-salary-in-vietnam (brought into 2027, 2027-01-01)
  'b3cf806826bfa38e', // buy-phone-in-vietnam (brought into 2027, 2027-01-01)
  '887009cda9a12814', // cach-tinh-tien-dien-phong-tro (brought into 2027, 2027-01-01)
  '975cba841a141989', // can-ho-mini-tan-binh (brought into 2027, 2027-01-01)
  'bd078f0236c7356a', // car-rental-with-driver-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '07459d8a181fbb45', // carbi-self-drive-car-rental-saigon (brought into 2027, 2027-01-01)
  '86e52c82ceb735c8', // cu-chi-tunnels (brought into 2027, 2027-01-01)
  '66c64a809163e1cc', // dang-ky-tam-tru-cho-nguoi-thue-nha (brought into 2027, 2027-01-01)
  'a8de388c96199965', // dang-tin-cho-thue-can-ho-mien-phi (brought into 2027, 2027-01-01)
  '483a3d1ead7e40a1', // dia-dao-cu-chi-gia-ve-cach-di (brought into 2027, 2027-01-01)
  'db36e3e9af7031f7', // dich-vu-don-dep-nha-tphcm-gia-va-cach-dat (brought into 2027, 2027-01-01)
  'f6fc919e16b151d6', // electricity-tiers-rented-home-vietnam (brought into 2027, 2027-01-01)
  '1b27d5e16d0750b8', // esl-jobs-vietnam (brought into 2027, 2027-01-01)
  'c0b65e9416c77fc6', // fpt-telecom-home-internet-for-expats (brought into 2027, 2027-01-01)
  'c8277aa374699530', // free-rental-listing-sites-vietnam (brought into 2027, 2027-01-01)
  '0ed15cf20769fe38', // gia-dien-sinh-hoat-moi-kwh-viet-nam-cho-nguoi-thue (brought into 2027, 2027-01-01)
  '147242ae6f436f15', // gia-nuoc-sinh-hoat-tp-hcm-2026 (brought into 2027, 2027-01-01)
  '29a5bb73cb3c4722', // gia-ve-vinwonders-phu-quoc-nha-trang-nam-hoi-an (brought into 2027, 2027-01-01)
  '27784b8b63a4a616', // gia-xe-may-dien-vinfast-2026 (brought into 2027, 2027-01-01)
  '4e5a151504c8efc8', // giup-viec-cham-nguoi-benh (brought into 2027, 2027-01-01)
  'fd5c5c6dfcee157c', // giup-viec-nha (brought into 2027, 2027-01-01)
  '0ea17438edf90a49', // hiring-a-housekeeper-in-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '01bb37435a81c8df', // home-carer-for-elderly-or-sick-relative-vietnam (brought into 2027, 2027-01-01)
  '18a590ab6fbabc69', // hop-dong-thue-phong-tro (brought into 2027, 2027-01-01)
  '32ae15d1186c5b7a', // hourly-housekeeping-jobs-in-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '3690840523ac7a82', // how-to-book-a-cleaning-service-in-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '2f92bf539c3983aa', // how-to-calculate-electricity-bill-for-rented-room-vietnam (brought into 2027, 2027-01-01)
  'c08c19d7dfde2ea7', // job-offer-checklist-what-to-check-before-you-sign-in-vietnam (brought into 2027, 2027-01-01)
  '492beff175d46a85', // kinh-nghiem-thue-xe-may-viet-nam (brought into 2027, 2027-01-01)
  'd84bec2bbdc9c9f0', // landlord-rental-income-tax-vietnam-2026 (brought into 2027, 2027-01-01)
  '5591a6328cd6db4b', // lap-mang-internet-fpt-cho-nguoi-nuoc-ngoai (brought into 2027, 2027-01-01)
  '85e46b0417f758b0', // laptop-lenovo-cu (brought into 2027, 2027-01-01)
  '6cbde342a79cde40', // luat-hoang-phi-dich-vu-chi-phi-thanh-lap-cong-ty (brought into 2027, 2027-01-01)
  'ff4b34b3cdc34fbe', // luat-hoang-phi-law-firm-vietnam (brought into 2027, 2027-01-01)
  '8d7c9c26b195f5b4', // luong-giao-vien-tieng-anh-tphcm (brought into 2027, 2027-01-01)
  '2042b2365a204b8e', // luong-trung-binh-o-viet-nam-theo-thanh-pho-nganh-nghe (brought into 2027, 2027-01-01)
  '16a75d5387251269', // mini-apartments-for-rent-in-tan-binh-ho-chi-minh-city (brought into 2027, 2027-01-01)
  'de120fb86cc6eae8', // mua-dien-thoai-o-dau-uy-tin (brought into 2027, 2027-01-01)
  '7e025341cabc9faa', // my-son-sanctuary (brought into 2027, 2027-01-01)
  '247fd4a8a31cea30', // ngay-nghi-le-viet-nam-2027-tet (brought into 2027, 2027-01-01)
  '11fa2912e40731e3', // notarisation-certified-translation-fees-vietnam (brought into 2027, 2027-01-01)
  'adaf51a98d959e36', // phi-cong-chung-chung-thuc-giay-to-ban-dich (brought into 2027, 2027-01-01)
  'bc3c0ad7840eec5b', // que-huong-car-rental-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '688097569c8d49d5', // renting-a-motorbike-in-vietnam (brought into 2027, 2027-01-01)
  'dc97ade78e5af335', // room-rental-contract-vietnam-template (brought into 2027, 2027-01-01)
  '3f32435fb177fea8', // roommate-shared-house-room-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '70b48d858884662d', // tap-water-tiers-ho-chi-minh-city (brought into 2027, 2027-01-01)
  '23410dd7c0b00fe5', // temple-of-literature-hanoi (brought into 2027, 2027-01-01)
  '3eb9f0aef3ddb1de', // temporary-residence-registration-renters-vietnam (brought into 2027, 2027-01-01)
  '536da01fcd560b0f', // thanh-dia-my-son-gia-ve-cach-di (brought into 2027, 2027-01-01)
  '330fefc94620971a', // thi-truong-o-to-cu-viet-nam-quy-mo-xu-huong-gia-ban (brought into 2027, 2027-01-01)
  '354c6f7a88fa3d2c', // thu-moi-lam-viec-can-kiem-tra-gi-truoc-khi-ky (brought into 2027, 2027-01-01)
  '53af44ab5b2f987e', // thu-tuc-sang-ten-xe-may-cu (brought into 2027, 2027-01-01)
  '01270d869f93f9aa', // thue-cho-thue-nha-2026-cach-ke-khai (brought into 2027, 2027-01-01)
  '6bee0260cf2a8509', // thue-o-to-viet-nam-can-kiem-tra-gi (brought into 2027, 2027-01-01)
  '1bab805ca6a69a5b', // thue-xe-16-cho-co-tai-xe (brought into 2027, 2027-01-01)
  '8a33a0de00298f82', // thue-xe-7-cho-tphcm (brought into 2027, 2027-01-01)
  '1619430071ce4b5f', // thue-xe-o-to-tu-lai-hay-co-tai-xe-tphcm (brought into 2027, 2027-01-01)
  '1d10663b6e6f52cc', // thue-xe-tu-lai-an-khanh-travel-gia-tien-coc (brought into 2027, 2027-01-01)
  '02726a77223b2818', // thue-xe-tu-lai-carbi-go-vap-tphcm-gia-tien-coc (brought into 2027, 2027-01-01)
  '4beb950b21368d8a', // thue-xe-tu-lai-tphcm-gia-thue-dieu-kien (brought into 2027, 2027-01-01)
  '31006b4c0e86497d', // tim-nguoi-o-ghep-thue-phong-tro-tphcm (brought into 2027, 2027-01-01)
  '18ae9732c7f1fdc0', // tim-viec-giup-viec-nha-theo-gio-tai-tphcm (brought into 2027, 2027-01-01)
  'b73970fb0dbf43a8', // transfer-motorbike-ownership-vietnam (brought into 2027, 2027-01-01)
  '961103ae7b7f78f3', // used-lenovo-laptop-prices-vietnam (brought into 2027, 2027-01-01)
  '65f2f7d49e430357', // van-mieu-quoc-tu-giam-gia-ve-gio-mo-cua (brought into 2027, 2027-01-01)
  'd8bc6d49a41d9e42', // viec-lam-giao-vien-tieng-anh-nguoi-nuoc-ngoai-tai-viet-nam (brought into 2027, 2027-01-01)
  '46822e187a9df121', // vietnam-public-holidays-2027 (brought into 2027, 2027-01-01)
  '4931dd83e0edf674', // vietnam-used-car-market (brought into 2027, 2027-01-01)
  '7c56895a66962cab', // vietnamese-english-teacher-salary-ho-chi-minh-city (brought into 2027, 2027-01-01)
  'c18788704927e5fa', // vinfast-electric-scooter-prices-vietnam (brought into 2027, 2027-01-01)
  'feb9190cec6b65ee', // vinwonders-ticket-prices-vietnam (brought into 2027, 2027-01-01)
  '6cbc0f63588027c0', // what-to-check-before-renting-a-car-in-vietnam (brought into 2027, 2027-01-01)
  '2c4b8ddb6295adba', // xe-16-cho (brought into 2027, 2027-01-01)
  '45060fb0bfcfa742', // car-rental-with-driver-ho-chi-minh-city (an ASEAN licence, not nationality, on a short stay, 2026-12-30)
  '37361db5c58bbac7', // thue-xe-o-to-tu-lai-hay-co-tai-xe-tphcm (translated again on 30 Dec from its new English; here with NĐ-CP, the Vietnamese listings link and the licence lines put right)
  'dfa13f85fc5c60c2', // thue-xe-co-tai-xe-quan-2-quan-7 (Long Thanh airport is not open yet, 2026-12-30)
  'd55f44136390b52d', // private-driver-and-car-rental-in-district-2-and-district-7 (Long Thanh airport is not open yet, 2026-12-30)
  '16885b0bd9932ce9', // binh-thanh-apartment-rents-ho-chi-minh-city (its first line answers the search, 2026-12-29)
  'd1b8cf6831b66993', // district-10-apartment-rents-ho-chi-minh-city (its first line answers the search, 2026-12-29)
  '3b337fbdf47e57c9', // district-12-apartment-rents-ho-chi-minh-city (its first line answers the search, 2026-12-29)
  '1b7389a05b07881a', // district-2-apartment-rents-ho-chi-minh-city (its first line answers the search, 2026-12-29)
  '771abbaba34a0fb0', // district-3-apartment-rents-ho-chi-minh-city (its first line answers the search, 2026-12-29)
  '7fb24b3107bd310f', // district-4-apartment-rents-ho-chi-minh-city (its first line answers the search, 2026-12-29)
  'dbfda34ea643c1c2', // district-6-apartment-rents-ho-chi-minh-city (its first line answers the search, 2026-12-29)
  'e56b260cc8c1c0f8', // nha-be-apartment-rents-ho-chi-minh-city (its first line answers the search, 2026-12-29)
  '8dd3952497a32b28', // phu-nhuan-apartment-rents-ho-chi-minh-city (its first line answers the search, 2026-12-29)
  'e6fdcc90764d3e9a', // tan-binh-apartment-rents-ho-chi-minh-city (its first line answers the search, 2026-12-29)
  'b21460a203ef013c', // tan-phu-apartment-rents-ho-chi-minh-city (its first line answers the search, 2026-12-29)
  '7efe8ef05d0c0be9', // apartments-for-rent-in-thao-dien-and-district-7 (its first line answers the search, 2026-12-29)
  '780b03f13e95c9e1', // sunwah-pearl-apartments-for-rent (its first line answers the search, 2026-12-29)
  '5e03d3ebcfb5fd87', // 2008-toyota-camry-for-sale (its first line answers the search, 2026-12-29)
  'fe3069eae6c9c03d', // 2019-lexus-rx-350-for-sale (its first line answers the search, 2026-12-29)
  'a7b6a510ff322f44', // used-iphone-prices-vietnam-by-model (its first line answers the search, 2026-12-29)
  'dd328231eec8b068', // pet-friendly-apartment-ho-chi-minh-city (its first line answers the search, 2026-12-29)
  '4b8d08f5ee6728e3', // international-schools-in-ho-chi-minh-city (its first line answers the search, 2026-12-29)
  '7b3915f1388ca338', // native-english-tutor-ho-chi-minh-city (its first line answers the search, 2026-12-29)
  '4e735373cfe12bbb', // english-teaching-jobs-in-ho-chi-minh-city (its first line answers the search, 2026-12-29)
  '1089641c89165ddc', // hp-vs-lenovo-used-laptop (its first line answers the search, 2026-12-29)
  'd66f3743c04d45d7', // manage-apartment-from-abroad-vietnam (its first line answers the search, 2026-12-29)
  'd1c760e29677aed1', // gia-thue-can-ho-binh-thanh-theo-dien-tich (its first line answers the search, 2026-12-29)
  '48a96a18e7fd9979', // gia-thue-can-ho-nha-be-tphcm-theo-dien-tich (its first line answers the search, 2026-12-29)
  '80e9ca039d7959be', // gia-thue-can-ho-phu-nhuan-tphcm (its first line answers the search, 2026-12-29)
  'bc5e316331fb891f', // gia-thue-can-ho-quan-10-tphcm (its first line answers the search, 2026-12-29)
  'f20612854fc5cd98', // gia-thue-can-ho-quan-12-tphcm (its first line answers the search, 2026-12-29)
  '99d5885f00afeab3', // gia-thue-can-ho-quan-2-tphcm-trung-vi (its first line answers the search, 2026-12-29)
  '2bc31040e8be95ba', // gia-thue-can-ho-quan-3-tphcm (its first line answers the search, 2026-12-29)
  '7e3986c93f852f08', // gia-thue-can-ho-quan-4-tphcm (its first line answers the search, 2026-12-29)
  '6ae3338944089e75', // gia-thue-can-ho-tan-binh-tphcm (its first line answers the search, 2026-12-29)
  '44eaba2c8d879214', // gia-thue-can-ho-tan-phu-tphcm (its first line answers the search, 2026-12-29)
  '5ee83606e20ce678', // thue-can-ho-thao-dien-quan-7-gia-thue (its first line answers the search, 2026-12-29)
  '340f0f3ebc97965a', // thue-can-ho-sunwah-pearl-binh-thanh (its first line answers the search, 2026-12-29)
  '2be3e5328f78d5ed', // mua-xe-camry-2008-cu (its first line answers the search, 2026-12-29)
  '0261fd91b13dc971', // mua-lexus-rx350-2019-cu (its first line answers the search, 2026-12-29)
  'f5903b046dd52917', // iphone-cu (its first line answers the search, 2026-12-29)
  'c03e99bc6977a828', // thue-can-ho-nuoi-thu-cung-tphcm (its first line answers the search, 2026-12-29)
  '2877703912b9a569', // cho-thue-can-ho-tphcm (its first line answers the search, 2026-12-29)
  '6fa2345b47dec211', // viec-lam-giao-vien-tieng-anh-tphcm (its first line answers the search, 2026-12-29)
  'fafdc6c888f34fd3', // thue-can-ho-quan-8 (place names with their marks, the district's own page, 2026-12-26)
  'e0ba75d158ae8061', // thue-chung-cu-tphcm (a one-bedroom section, 2026-12-26)
  'ff624b7a75deeb75', // free-rental-listing-sites-vietnam (eno.vn has 23 languages, not 11, 2026-12-27)
  '972fc2d1526874f3', // rent-apartment-direct-from-owner-ho-chi-minh-city (the same, 2026-12-27)
  'ce6f25364941d9a5', // dang-tin-cho-thue-can-ho-mien-phi (the same, 2026-12-27)
  '3e2933c734334b10', // thue-can-ho-chinh-chu-tphcm (the same, 2026-12-27)
  '857e711fda783ff5', // thue-xe-dien-vinfast-tphcm (28 corrections against its English page, 2026-12-27)
  '94b971d1137814f6', // chuyen-nha-tphcm-chung-cu-gia-cuoc-xe-tai (a link to Saigon Moving, 2026-12-27)
  'df785a62bd7964e8', // cho-do-cu-quan-1-binh-thanh-sai-gon (place names with their marks, 2026-12-27)
  '9b1e235bb5b6f17b', // cho-thue-can-ho-tphcm (place names with their marks, 2026-12-27)
  'e8ddeced68d244b4', // chuyen-nha-district-2-district-7-binh-thanh (place names with their marks, 2026-12-27)
  '9deb277b48824d3d', // chuyen-nha-tphcm-bang-cong-ty-chuyen-nha (place names with their marks, 2026-12-27)
  '5acf4a3bfd08bc7b', // chuyen-nha-tphcm-checklist-chi-phi-xe-tai (place names with their marks, 2026-12-27)
  '4c3d3e48e8978c2c', // don-nha-thanh-ly-tu-quan-ao (place names with their marks, 2026-12-27)
  'cc6764e9f3f4d63b', // gia-nuoc-sinh-hoat-tp-hcm-2026 (place names with their marks, 2026-12-27)
  '8f32e97de25b83f4', // gia-thue-can-ho-nha-be-tphcm-theo-dien-tich (place names with their marks, 2026-12-27)
  '396f4872978c3e61', // gia-thue-can-ho-quan-10-tphcm (place names with their marks, 2026-12-27)
  '451634f7cfb56871', // gia-thue-can-ho-tp-ho-chi-minh-theo-quan (place names with their marks, 2026-12-27)
  '1bb9db6f4f84853f', // lua-dao-thue-nha-dat-coc-cach-phong-tranh (place names with their marks, 2026-12-27)
  '98a1ceebd6a3e4a6', // nen-o-quan-nao-tphcm-gia-dinh-co-con-nho (place names with their marks, 2026-12-27)
  '2c1942500d49c9f5', // quan-1-tphcm-thue-can-ho (place names with their marks, 2026-12-27)
  '9a9a1dbda830f737', // thue-can-ho-alpha-housing-hanoi (place names with their marks, 2026-12-27)
  '627388d5fb287a97', // thue-can-ho-da-nang-cvr-gia-thue-dieu-kien (place names with their marks, 2026-12-27)
  '614f415393de7ab9', // thue-can-ho-jhouse-ho-chi-minh-gia-dieu-khoan (place names with their marks, 2026-12-27)
  '145821e196f84d71', // viec-lam-giao-vien-tieng-anh-tphcm (place names with their marks, 2026-12-27)
  'd5a3541b075a19d0', // thue-xe-dien-vinfast-tphcm (other electric brands and monthly rental, 2026-12-27)
])
/** The same value as src/lib/teach-guides/digest.ts (carry.test.ts) and Reach's digestOf (its test/content.test.ts). */
export const digestOf = (doc) => createHash('sha256').update(JSON.stringify(doc)).digest('hex').slice(0, 16)

const blockOf = (source) => {
  const start = source.indexOf(OPEN)
  const end = source.indexOf(CLOSE)
  if (start < 0 || end < start) throw new Error('registry.ts has lost its generated-guides markers')
  return { start: start + OPEN.length, end }
}

/** The registry's entries, as written by renderRegistry. A line this script did not write stops it rather than be lost. */
export function readRegistry(source) {
  const { start, end } = blockOf(source)
  return source.slice(start, end).split('\n').map((l) => l.trim()).filter(Boolean).map((line) => {
    // The whole line, or a field in another form would vanish the next time the block is written.
    if (!/^\{ \w+: '[^']*'(?:, \w+: '[^']*')* \},$/.test(line)) throw new Error(`registry.ts has a line this script cannot read: ${line}`)
    const entry = Object.fromEntries([...line.matchAll(/(\w+): '([^']*)'/g)].map((m) => [m[1], m[2]]))
    if (!entry.slug || Object.keys(entry).some((k) => !FIELDS.includes(k))) throw new Error(`registry.ts has a line this script cannot read: ${line}`)
    return entry
  })
}

export function renderRegistry(source, entries) {
  const { start, end } = blockOf(source)
  const lines = entries.map((e) => `  { ${FIELDS.filter((k) => e[k]).map((k) => `${k}: '${e[k]}'`).join(', ')} },\n`).join('')
  return `${source.slice(0, start)}\n${lines}${source.slice(end)}`
}

/**
 * What to do, decided from what Reach says and what the registry holds. Writes nothing. Rows come oldest approval first. `files` are the slugs that have a text in
 * src/content/guides: a new guide whose address already has one, owned by no registry line, stops the run rather than write over it. (Every registry line is a Reach
 * article and Reach's addresses are unique, so a line with the same address is the same guide.)
 */
export function planCarry(rows, entries, { today, max = 6, files = new Set(), mergedSlugs = new Set(), superseded = SUPERSEDED }) {
  const problems = []
  const mergedOut = []
  const newerHere = []
  const rewriting = []
  const bySlug = new Map(rows.map((r) => [r.slug, r]))
  for (const e of entries) {
    const r = bySlug.get(e.slug)
    if (!r) problems.push(`${e.slug} is in the registry but not in Reach.`)
    else if (r.status === 'approved' || r.status === 'published') continue
    // A live guide being rewritten: Reach kept the text that is live, and the registry holds that text, so it stays until a new version is approved. Any other text was carried and then sent back.
    else if (BEING_WRITTEN.includes(r.status) && r.liveDigest && (e.reviewedDigest === r.liveDigest || superseded.has(r.liveDigest))) rewriting.push(e.slug)
    else problems.push(`${e.slug} is in the registry, but Reach has it as "${r.status}": a person took it back. Decide whether to remove it.`)
  }
  const todo = []
  for (const r of rows) {
    const held = entries.find((e) => e.slug === r.slug)
    // A rewrite approved while the first text was live: Reach sees the address answer and says published, but the new words are still to come over.
    if (r.status !== 'approved' && !(r.status === 'published' && held)) continue
    // Merged into an older page (src/lib/guides/merged.ts): its address redirects there, so a re-approval in Reach carries nothing back. Said, never a stop.
    if (mergedSlugs.has(r.slug)) { if (r.status === 'approved') mergedOut.push(r.slug); continue }
    if (held && held.lang !== r.lang) { problems.push(`${r.slug} is ${held.lang} in the registry and ${r.lang} in Reach: its address would change. Decide which is right.`); continue }
    if (!SLUG.test(r.slug)) { problems.push(`${r.slug} is not an address eno.vn can pin to its language.`); continue }
    if (r.lang !== 'en' && r.lang !== 'vi') { problems.push(`${r.slug} has no language eno.vn serves: ${r.lang}.`); continue }
    if (r.doc?.slug !== r.slug) { problems.push(`${r.slug}: its text says it is "${r.doc?.slug}".`); continue }
    if (!r.digest || digestOf(r.doc) !== r.digest) { problems.push(`${r.slug}: its text is not what the person approved. Approve it again in Reach.`); continue }
    if (!/^\d{4}-\d{2}-\d{2}$/.test(r.approvedOn || '') || r.approvedOn > today) { problems.push(`${r.slug}: no usable approval date (${r.approvedOn}).`); continue }
    if (held?.reviewedDigest === r.digest) continue // already carried
    if (held && superseded.has(r.digest)) { newerHere.push(r.slug); continue }
    if (!held && files.has(r.slug)) {
      // Never removed here: whose text it is, is a person's call.
      problems.push(`${r.slug}: src/content/guides/${r.slug}.json already exists and no registry line owns it, so carrying this guide would write over it. No registry line means it is not live on eno.vn. If an earlier carry was killed before it could put its files back, that file is its leftover: delete it (git checkout it instead if git tracks it) and run this again. If it is someone's guide added by hand, the two need different addresses: change the Reach article's address (reject it in Reach and add the topic again under another one).`)
      continue
    }
    todo.push({ row: r, held })
  }
  const carry = todo.slice(0, max)
  const merged = [...entries]
  for (const { row, held } of carry) {
    // As the teach library records a re-approval: the day it first went live stays its publish date, and the new day is its update.
    const firstLive = held && (held.released ?? (held.reviewed > held.published ? held.reviewed : held.published))
    const line = held ? { ...held, released: firstLive, updated: row.approvedOn, reviewed: row.approvedOn, reviewedDigest: row.digest } : { slug: row.slug, lang: row.lang, published: today, reviewed: row.approvedOn, reviewedDigest: row.digest }
    if (held) merged[merged.indexOf(held)] = line
    else merged.push(line)
  }
  // Reach says which guide is whose twin. A line is linked only when both twins are in the registry after this run, each in its own language, and each names the other.
  // ⛔ Every pair written is reciprocal or there is none: content.ts refuses a one-way link, and every later build and carry with it. Two lines are linked only when both are
  // in the registry after this run, in two languages, and each names the other; otherwise neither line keeps a pair, both changed in the same run. Reach names each
  // guide's twin. An export that names no twin at all (from a Reach before twins) leaves the registry's own links as they are, held to the same rule.
  const reachNamesTwins = rows.some((r) => 'pair' in r)
  const lines = new Map(merged.map((e) => [e.slug, e]))
  const named = (slug) => (reachNamesTwins ? bySlug.get(slug)?.pair : lines.get(slug)?.pair) || null
  const linked = (a, b) => !!a && !!b && a !== b && lines.has(a) && lines.has(b) && lines.get(a).lang !== lines.get(b).lang && named(a) === b && named(b) === a
  for (const r of rows) {
    if (r.twins > 1 && lines.has(r.slug)) problems.push(`${r.slug} has ${r.twins} twins in Reach, and an article has at most one. Fix it in Reach before carrying.`)
  }
  const paired = []
  for (const [i, e] of merged.entries()) {
    const want = linked(e.slug, named(e.slug)) ? named(e.slug) : undefined
    if (want === e.pair) continue
    const { pair: _was, ...line } = e
    merged[i] = want ? { ...line, pair: want } : line
    paired.push(e.slug)
  }
  return { problems, rewriting, carry: carry.map((c) => c.row), waiting: todo.slice(max).map((c) => c.row.slug), entries: merged, paired, merged: mergedOut, newerHere }
}

export const guideAddress = (r) => `https://eno.vn/${r.lang === 'vi' ? 'huong-dan' : 'guides'}/${r.slug}`

/** Writes the plan and runs `check` over the real files. If anything fails every file goes back as it was: left behind, the next run would read them as already carried and report nothing. */
export function applyCarry(plan, { registry, contentDir, generated, check }) {
  const source = readFileSync(registry, 'utf8')
  const files = [registry, generated, ...plan.carry.map((r) => join(contentDir, `${r.slug}.json`))]
  const before = new Map(files.map((f) => [f, existsSync(f) ? readFileSync(f, 'utf8') : null]))
  try {
    for (const r of plan.carry) writeFileSync(join(contentDir, `${r.slug}.json`), `${JSON.stringify(r.doc, null, 2)}\n`)
    writeFileSync(registry, renderRegistry(source, plan.entries))
    check()
  } catch (e) {
    for (const [f, was] of before) {
      if (was === null) rmSync(f, { force: true })
      else writeFileSync(f, was)
    }
    throw e
  }
}

/** Read-only on the box: the session itself refuses writes. */
function readFromBox() {
  const key = process.env.ENO_SSH_KEY || join(homedir(), '.ssh/CS-Linux-20260920135129228.pem')
  // Each guide's twin, whichever way Reach's twin_of points (its db/006_article_pairs.sql). A Reach without that migration yet answers with no twins rather than failing the run
  // every eno.vn deploy starts with. psql decides from the catalog, because any query that reads the column from the whole row would parse every guide's text as well.
  const row = `'slug', a.slug, 'lang', a.lang, 'status', a.status, 'digest', a.digest, 'liveDigest', a.live->>'digest',
      'approvedOn', to_char(a.approved_at at time zone 'Asia/Ho_Chi_Minh', 'YYYY-MM-DD'), 'doc', case when a.status in ('approved', 'published') then a.doc end`
  const sql = `select exists (select 1 from information_schema.columns where table_schema = 'public' and table_name = 'articles' and column_name = 'twin_of') as twins \\gset
\\if :twins
select coalesce(json_agg(json_build_object(${row},
      'pair', (select t.slug from articles t where t.library = 'guides' and t.id <> a.id and (t.id = a.twin_of or t.twin_of = a.id) order by t.created_at, t.id limit 1),
      'twins', (select count(*) from articles t where t.library = 'guides' and t.id <> a.id and (t.id = a.twin_of or t.twin_of = a.id))) order by a.approved_at nulls last, a.slug), '[]')
    from articles a where a.library = 'guides';
\\else
select coalesce(json_agg(json_build_object(${row}) order by a.approved_at nulls last, a.slug), '[]') from articles a where a.library = 'guides';
\\endif
`
  const out = execFileSync('ssh', ['-o', 'IdentitiesOnly=yes', '-i', key, '-p', '24700', '-o', 'ConnectTimeout=20', 'root@162.4.176.233',
    "runuser -u reach -- env PGOPTIONS='-c default_transaction_read_only=on' psql -h /var/run/postgresql -p 5440 -d reach -At -v ON_ERROR_STOP=1 -f -"], { input: sql, encoding: 'utf8', stdio: ['pipe', 'pipe', 'ignore'], maxBuffer: 64 * 1024 * 1024 })
  return JSON.parse(out)
}

/** The picture ids a guide names (its `images` field: the hero and the figures). */
export function pictureIds(doc) {
  const im = doc && typeof doc === 'object' ? doc.images : null
  if (!im) return []
  return [im.hero?.id, ...(Array.isArray(im.figures) ? im.figures.map((f) => f?.id) : [])].filter((id) => typeof id === 'string')
}

const PICTURE_ID = /^[0-9a-f]{64}$/

/** The PNGs Reach still holds for these ids, read-only on the box: { id: base64 | null }. */
function picturesFromBox(ids) {
  if (!ids.every((id) => PICTURE_ID.test(id))) throw new Error('a picture id is not a SHA-256 id')
  const key = process.env.ENO_SSH_KEY || join(homedir(), '.ssh/CS-Linux-20260920135129228.pem')
  const sql = `select coalesce(json_object_agg(id, encode(png, 'base64')), '{}') from article_images where id = any(array[${ids.map((id) => `'${id}'`).join(',')}]);
`
  const out = execFileSync('ssh', ['-o', 'IdentitiesOnly=yes', '-i', key, '-p', '24700', '-o', 'ConnectTimeout=20', 'root@162.4.176.233',
    "runuser -u reach -- env PGOPTIONS='-c default_transaction_read_only=on' psql -h /var/run/postgresql -p 5440 -d reach -At -v ON_ERROR_STOP=1 -f -"], { input: sql, encoding: 'utf8', stdio: ['pipe', 'pipe', 'ignore'], maxBuffer: 256 * 1024 * 1024 })
  return JSON.parse(out)
}

/**
 * Every picture the carried guides name, in eno's storage before a guide file is written. Returns the ids uploaded. Nothing in storage is
 * ever replaced: an id is the SHA-256 of the picture Reach made, so an existing object is that picture already.
 */
export async function carryPictures(rows, { dryRun = false, fetchImpl = fetch, fromBox = picturesFromBox, env = process.env } = {}) {
  // Each id with the size its guides declare: the picture must be that size (the page reserves its box from it).
  const declared = new Map()
  for (const r of rows) {
    const im = r.doc && typeof r.doc === 'object' ? r.doc.images : null
    for (const p of im ? [im.hero, ...(Array.isArray(im.figures) ? im.figures : [])] : []) {
      if (!p || typeof p.id !== 'string') continue
      const was = declared.get(p.id)
      if (was && (was.w !== p.w || was.h !== p.h)) throw new Error(`picture ${p.id} is declared with two sizes`)
      declared.set(p.id, { w: p.w, h: p.h })
    }
  }
  const ids = [...declared.keys()]
  if (!ids.length) return []
  if (!ids.every((id) => PICTURE_ID.test(id))) throw new Error('a guide names a picture by something that is not a SHA-256 id')
  const base = String(env.NEXT_PUBLIC_SUPABASE_URL || '').replace(/\/+$/, '')
  if (!/^https:\/\//.test(base)) throw new Error('guides with pictures need NEXT_PUBLIC_SUPABASE_URL (set -a; . ~/eno.vn/.env; set +a)')
  const sharp = (await import('sharp')).default
  /** Two encodings of one picture: both shrunk to 64×36 and compared pixel by pixel (mean and worst block), so the encoder or its version does not matter. */
  const samePicture = async (a, b) => {
    const thumb = (x) => sharp(x).resize(64, 36, { fit: 'fill' }).removeAlpha().raw().toBuffer()
    const [ta, tb] = await Promise.all([thumb(a), thumb(b)])
    let diff = 0
    let worst = 0
    for (let i = 0; i < ta.length; i++) { const d = Math.abs(ta[i] - tb[i]); diff += d; if (d > worst) worst = d }
    return diff / ta.length <= 6 && worst <= 96
  }
  /** The size the upload makes of a declared picture: at most 1600 wide, proportions kept (src/lib/guides/guide-images.ts storedSize). */
  const storedSize = ({ w, h }) => (w <= 1600 ? { w, h } : { w: 1600, h: Math.round((h * 1600) / w) })
  const sameSize = (got, declared) => { const want = storedSize(declared); return Math.abs(got.w - want.w) <= 1 && Math.abs(got.h - want.h) <= 1 }
  // Reach's PNGs, read-only — dry run too, so its "would upload" means the real run can. The bytes must be the picture approved (its
  // SHA-256 is its id) at the size its guides declare. Reach drops a PNG once its guide is live (the WebP was checked when it went up).
  // ⛔ FAIL CLOSED: Reach unreadable stops the run (a stored picture would otherwise go unchecked against what was approved). Retry with the
  // box reachable; a --from-file run needs it too when its guides have pictures.
  let held
  try { held = fromBox(ids) } catch (e) { throw new Error(`guides with pictures need Reach to check them, and it could not be read: ${String(e.message).split('\n')[0]}`) }
  const pngs = new Map()
  for (const id of ids) {
    if (typeof held[id] !== 'string') continue
    const png = Buffer.from(held[id], 'base64')
    if (createHash('sha256').update(png).digest('hex') !== id) throw new Error(`picture ${id}: Reach's bytes do not match their id`)
    const meta = await sharp(png).metadata()
    const want = declared.get(id)
    if (meta.width !== want.w || meta.height !== want.h) throw new Error(`picture ${id} is ${meta.width}×${meta.height}, its guide says ${want.w}×${want.h}`)
    pngs.set(id, png)
  }
  /** What storage holds at an address is the approved picture: the same picture as Reach's PNG, or (PNG gone) a WebP of the declared shape. */
  const checkStored = async (id, url) => {
    const got = Buffer.from(await (await fetchImpl(url, { method: 'GET' })).arrayBuffer())
    const meta = await sharp(got).metadata().catch(() => null)
    const ok = meta?.format === 'webp' && sameSize({ w: meta.width, h: meta.height }, declared.get(id)) && (!pngs.has(id) || (await samePicture(got, pngs.get(id))))
    if (!ok) throw new Error(`picture ${id} in storage is not the picture this guide declares`)
  }
  const missing = []
  for (const id of ids) {
    const url = `${base}/storage/v1/object/public/listings/guides/${id}.webp`
    const r = await fetchImpl(url, { method: 'HEAD' })
    if (r.status === 200) { await checkStored(id, url); continue }
    if (r.status !== 404 && r.status !== 400) throw new Error(`eno's storage answered ${r.status} for picture ${id}`)
    if (!pngs.has(id)) throw new Error(`picture ${id} is neither in eno's storage nor in Reach`)
    missing.push(id)
  }
  console.log(`pictures: ${ids.length - missing.length} of ${ids.length} in storage and checked${missing.length ? `, ${dryRun ? 'would upload' : 'uploading'} ${missing.length}` : ''}`)
  if (!missing.length) return []
  const key = env.SUPABASE_SECRET_KEY
  if (!key) throw new Error('uploading pictures needs SUPABASE_SECRET_KEY (set -a; . ~/eno.vn/.env; set +a)')
  // Every one converted BEFORE the first upload. An upload that lands before a later step fails is an unreferenced picture: harmless,
  // and the next run finds and checks it.
  const ready = []
  for (const id of missing) ready.push({ id, webp: await sharp(pngs.get(id)).resize({ width: 1600, withoutEnlargement: true }).webp({ quality: 74 }).toBuffer() })
  if (dryRun) return [] // everything the real run needs was there and converted: only the uploads are left out
  for (const { id, webp } of ready) {
    const up = await fetchImpl(`${base}/storage/v1/object/listings/guides/${id}.webp`, {
      method: 'POST', body: webp,
      headers: { authorization: `Bearer ${key}`, apikey: key, 'content-type': 'image/webp', 'cache-control': 'max-age=31536000', 'x-upsert': 'false' },
    })
    if (up.ok) continue
    const text = await up.text().catch(() => '')
    if (!/already exists|duplicate/i.test(text)) throw new Error(`uploading picture ${id} failed: ${up.status} ${text.slice(0, 200)}`)
    await checkStored(id, `${base}/storage/v1/object/public/listings/guides/${id}.webp`) // someone else's upload won the race: it must be this picture
  }
  return missing
}

async function main() {
  const args = process.argv.slice(2)
  const value = (flag) => { const i = args.indexOf(flag); return i < 0 ? undefined : args[i + 1] }
  const today = new Intl.DateTimeFormat('en-CA', { timeZone: 'Asia/Ho_Chi_Minh' }).format(new Date())
  const max = Number(value('--max') ?? 10)
  if (!Number.isInteger(max) || max < 1) throw new Error('--max must be a whole number, 1 or more')
  const file = value('--from-file')
  const rows = file ? JSON.parse(readFileSync(file, 'utf8')) : readFromBox()
  const source = readFileSync(REGISTRY, 'utf8')
  const files = new Set(readdirSync(CONTENT).filter((f) => f.endsWith('.json')).map((f) => f.slice(0, -5)))
  const mergedSlugs = new Set(Object.keys(JSON.parse(readFileSync(MERGED, 'utf8'))))
  const plan = planCarry(rows, readRegistry(source), { today, max, files, mergedSlugs })
  if (plan.problems.length) {
    console.error(`Nothing written:\n- ${plan.problems.join('\n- ')}`)
    process.exit(1)
  }
  if (plan.rewriting.length) console.log(`being rewritten, and their current text stays live: ${plan.rewriting.join(', ')}`)
  if (plan.merged.length) console.log(`approved in Reach but merged into another page on eno.vn (src/lib/guides/merged-guides.json), so not carried: ${plan.merged.join(', ')}`)
  if (plan.newerHere.length) console.log(`corrected on eno.vn since (SUPERSEDED), so Reach's older text is not carried: ${plan.newerHere.join(', ')}`)
  if (!plan.carry.length && !plan.paired.length) {
    console.log('No approved guide waiting to be carried.')
    return
  }
  for (const r of plan.carry) console.log(`${args.includes('--dry-run') ? 'would carry' : 'carrying'} ${guideAddress(r)}`)
  for (const slug of plan.paired) {
    const e = plan.entries.find((x) => x.slug === slug)
    console.log(`${args.includes('--dry-run') ? 'would ' : ''}${e.pair ? `link ${slug} to its twin ${e.pair}` : `unlink ${slug}`}`)
  }
  if (plan.waiting.length) console.log(`waiting for the next run: ${plan.waiting.join(', ')}`)
  try {
    await carryPictures(plan.carry, { dryRun: args.includes('--dry-run') })
  } catch (e) {
    console.error(`Nothing written: ${e.message}`)
    process.exit(1)
  }
  if (args.includes('--dry-run')) return
  try {
    applyCarry(plan, {
      registry: REGISTRY, contentDir: CONTENT, generated: GENERATED,
      check: () => {
        execFileSync(process.execPath, [join(ROOT, 'scripts/gen-guides.mjs')], { stdio: 'inherit' })
        // eno.vn's own rules over the real files: its schema, its word rule and the digest, and the two public lists a guide's own words land in. A failure here would fail CI, so it stops here instead.
        execFileSync('bunx', ['--bun', 'vitest', 'run', 'src/lib/guides', 'src/components/marketplace/library-guide.test.tsx', 'src/app/llms.txt', 'src/app/sitemaps'], { cwd: ROOT, stdio: 'inherit' })
      },
    })
  } catch (e) {
    console.error(`Stopped, and nothing is kept: ${e.message}\nThe files were put back; git status should show none of these guides.`)
    process.exit(1)
  }
  console.log('Carried. Commit these files; the guides go live when that commit is deployed.')
}

// Compared as real paths: through a symlink the two differ, and the script would exit 0 having done nothing.
if (process.argv[1] && fileURLToPath(import.meta.url) === realpathSync(process.argv[1])) await main()
