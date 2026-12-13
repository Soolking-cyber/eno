import { describe, expect, it } from 'vitest'
import { titleModel } from './title-model'

/** Real titles of live listings that had no model (2026-12-14), one per shape the importers write. */
describe('titleModel', () => {
  it.each([
    ['iPhone 14 Pro 256GB Pre-Owned Likenew', 'apple', 'iPhone 14 Pro'],
    ['SAMSUNG GALAXY S22 ULTRA 5G 512/12', 'samsung', 'Galaxy S22 Ultra'],
    ['Samsung Tab S10 FE Wifi Tablet, SM-X520, 128GB, Silver', 'samsung', 'Galaxy Tab S10 FE'],
    ['MOBILE PHONE (TEL) REDMI A7 PRO 6.9"/UNISOC T7250/4G/128G/13MP', 'xiaomi', 'Redmi A7 Pro'],
    ['Mobile phone (TEL) POCO M7 6.9"/SNAP 685/6G/128G/50MP+QVGA', 'xiaomi', 'Poco M7'],
    ['TABLET XIAOMI PAD 8 PRO 11.2"/SNAP 8 ELITE/8G/128G', 'xiaomi', 'Pad 8 Pro'],
    ['Mobile phone OPPO CPH2637 - Reno12 F 5G 8GB, Green', 'oppo', 'Reno12 F'],
    ['Mobile phone OPPO CPH2799-8GB+128GB - A6 Pro Blue', 'oppo', 'A6 Pro'],
    ['OPPO Find X9 Ultra 12GB 512GB - Used, in good condition', 'oppo', 'Find X9 Ultra'],
    ['Smartphone Honor X9d 5G (12GB+512GB) Gold (Sunrise Gold)', 'honor', 'X9d'],
    ['Mobile phone Honor 400 Lite 5G (12+256GB) Green', 'honor', 'Honor 400 Lite'],
    ['Sony Xperia 1 VIII 5G 12GB 256GB - Activated', 'sony', 'Xperia 1 VIII'],
    ['Samsung Galaxy Tab A11+ 5G 8GB 256GB', 'samsung', 'Galaxy Tab A11 Plus'],
    ['vivo X100 Ultra 16GB 512GB', 'vivo', 'X100 Ultra'],
    ['iPhone 13 128GB, pin 100%, kèm hộp', 'apple', 'iPhone 13'],
  ])('a phone: %s', (title, brandSlug, model) => { expect(titleModel(title, 'phones-tablets')).toEqual({ brandSlug, model }) })

  it.each([
    ['Dell Latitude 5430 i7 1265U 16GB 256GB 14-inch Pre-Owned Like New', 'dell', 'Latitude 5430'],
    ['Dell Inspiron 14 Laptop 5441 71092476 - Activated', 'dell', 'Inspiron 14 5441'],
    ['Lenovo ThinkPad T14s Gen 3 i5 1235U 16GB 256GB 14-inch', 'thinkpad', 'ThinkPad T14s Gen 3'],
    ['Lenovo LOQ 15ARP10E 83S0004FVN Laptop - Activated', 'lenovo', 'LOQ 15'],
    ['ASUS TUF Gaming A16 FA608UM‑RV266W Laptop - Activated', 'asus', 'TUF Gaming A16'],
    ['Laptop HP 15s-fq5159TU-7C0S0PA _ Used', 'hp', 'HP 15s'],
    ['Microsoft Surface Pro 7+ i5 1135G7 16GB 256GB 12.3-inch', 'microsoft', 'Surface Pro 7+'],
    ['Microsoft Surface Laptop Go 3 i5 8GB 256GB', 'microsoft', 'Surface Laptop Go 3'],
    ['Apple MacBook Air M1 256GB 2020 Pre-owned', 'apple', 'MacBook Air M1'],
  ])('a laptop: %s', (title, brandSlug, model) => { expect(titleModel(title, 'laptops-pcs')).toEqual({ brandSlug, model }) })

  it.each([
    ['SMART WATCH(WATCH)HUAWEI ATM-B29 GT6 Pro 46mm/STRAP Woven/ADU/BROWN_Demo', 'huawei', 'Watch GT 6 Pro'],
    ['Smart Watch (WATCH) HUAWEI SYA-B29 FIT 4 Pro/Nylon Strap/Green', 'huawei', 'Watch Fit 4 Pro'],
    ['(BAND) Xiaomi Smart Band 9 Pro Demo Black - Used', 'xiaomi', 'Smart Band 9 Pro'],
    ['Garmin Forerunner 265S Smartwatch - Used, Scratched', 'garmin', 'Forerunner 265S'],
    ['Samsung Galaxy Watch Ultra 2025 Smartwatch - Activated', 'samsung', 'Galaxy Watch Ultra'],
    ['Smart Bracelet Xiaomi Band 9 Pro Used', 'xiaomi', 'Smart Band 9 Pro'],
    ['Garmin Forerunner 265, orange strap', 'garmin', 'Forerunner 265'],
  ])('a watch: %s', (title, brandSlug, model) => { expect(titleModel(title, 'smartwatch')).toEqual({ brandSlug, model }) })

  it.each([
    ['Phone screen model JKI-FHD0650-L2, 6.5 inch (IP11 Pro Max)', 'phones-tablets'],
    ['Magic Keyboard for 12.9-inch iPad Pro (4th generation)', 'phones-tablets'],
    ['Case for iPhone 15 Pro Max', 'phones-tablets'],
    ['Phone Viettel T2 - 4G (WORKS WITH ALL SIM TYPES)', 'phones-tablets'],
    ['Smartphone Honor, 8GB 256GB', 'phones-tablets'],
    ['Realme 8GB 128GB', 'phones-tablets'],
    ['Laptop Dell i5 16GB 512GB', 'laptops-pcs'],
    ['Surface Pro 12 inch - Activated', 'laptops-pcs'],
    ['Microsoft Surface Pro 13-inch i5', 'laptops-pcs'],
    ['Surface Pro 12.3-inch, used', 'laptops-pcs'],
    ['Ốp lưng OPPO Reno12 F', 'phones-tablets'],
    ['Bao da Samsung Galaxy Tab S10', 'phones-tablets'],
    ['Kính cường lực Redmi Note 13', 'phones-tablets'],
    ['Pin iPhone 13', 'phones-tablets'],
    ['Realme 12 Pro+ 5G', 'phones-tablets'],
    ['vivo Y500 Max 5G', 'phones-tablets'],
    ['Điện thoại Realme 5G 8GB 128GB', 'phones-tablets'],
    ['HP Victus 16 GB RAM RTX 4050', 'laptops-pcs'],
    ['Lenovo IdeaPad 8 GB 256 GB', 'laptops-pcs'],
    ['Dell XPS 13 2022 i7 16GB', 'laptops-pcs'],
    ['Dell Inspiron 15 2023 i5', 'laptops-pcs'],
    ['Dell Inspiron 2023 i5', 'laptops-pcs'],
    ['Dell Latitude 2022 i7', 'laptops-pcs'],
    ['Dây đeo Garmin Forerunner 265', 'smartwatch'],
    ['Strap for Garmin Forerunner 265', 'smartwatch'],
    ['iPhone 13 128GB', 'laptops-pcs'],
    ['iPhone 13 128GB', 'phone-cases'],
  ])('stays empty: %s', (title, sub) => { expect(titleModel(title, sub)).toBeNull() })
})
