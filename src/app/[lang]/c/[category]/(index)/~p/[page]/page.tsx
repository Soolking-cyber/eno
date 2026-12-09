import CategoryPage, { generateMetadata } from '../../page'

/**
 * `/c/<category>?page=N`, N ≥ 2 — the proxy renders it here (src/lib/category-pages.ts); `~p` has no public address. The page
 * is the category page itself, with `page` in its params: the same layout, grid and head, its rows the API's own offset.
 * Rendered on first request and regenerated on the category page's window (the literal must be repeated: Next reads it here).
 */
export const revalidate = 21600

export function generateStaticParams() {
  return []
}

export { generateMetadata }
export default CategoryPage
