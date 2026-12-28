//! `src/app/[lang]/iphone-18-vietnam/price-guard.ts`; unit `shared:app/[lang]/iphone-18-vietnam#1`, note `shared-app_lang_iphone-18-vietnam-1.md`.
//!
//! Nothing of it is ported (decisions 2 and 9): the guard, Apple's prices and `onSaleYet` are called only by `lowest-prices.ts`'s two
//! reads and by the landing pages, which stay in TypeScript. `git -C ts grep -nE "iphone-18-vietnam/price-guard|from './price-guard'" -- src`
//! shows the callers.
