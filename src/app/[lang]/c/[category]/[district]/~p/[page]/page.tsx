import CategoryDistrictPage, { generateMetadata } from '../../page'

/**
 * `/c/<category>/<district>?page=N`, N ≥ 2 — the proxy renders it here (src/lib/category-pages.ts); `~p` has no public address.
 * The page is the district page itself, with `page` in its params: the same resolve (404, the 308 to the canonical place), grid
 * and head, its rows the API's own offset. Regenerated on the district page's window (the literal must be repeated here).
 */
export const revalidate = 86400

export function generateStaticParams() {
  return []
}

export { generateMetadata }
export default CategoryDistrictPage
