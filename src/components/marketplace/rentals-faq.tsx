import Link from 'next/link'
import { Bilingual } from '@/components/marketplace/bilingual'
import { DisclosureItem } from '@/components/ui/disclosure'
import { DISCLOSURE_GROUP } from '@/components/ui/disclosure-group'
import { jsonLdText } from '@/lib/home-item-lists'
import { localizedHref } from '@/lib/lang-pinned'
import { RENTALS_FAQ, RENTALS_FAQ_HEADING, rentalsFaqJsonLd } from '@/lib/rentals-faq'

/**
 * /c/rentals' five questions (src/lib/rentals-faq.ts says why these): the home FAQ's accordion, drawn after the district chips and
 * before the guides, with their FAQPage JSON-LD beside them. Rentals only: the page renders it for that one category.
 */
export function RentalsFaq({ lang }: { lang: 'en' | 'vi' }) {
  return (
    <section aria-labelledby="rentals-faq" {...DISCLOSURE_GROUP} className="mt-12 border-t border-border pt-8">
      <script type="application/ld+json" dangerouslySetInnerHTML={{ __html: jsonLdText(rentalsFaqJsonLd(lang)) }} />
      <h2 id="rentals-faq" className="h-section text-foreground">
        <Bilingual en={RENTALS_FAQ_HEADING.en} vi={RENTALS_FAQ_HEADING.vi} />
      </h2>
      <div className="mt-2">
        {RENTALS_FAQ.map((f) => (
          <DisclosureItem key={f.id} level={3} headingId={`rentals-${f.id}`} trigger={<Bilingual en={f.q.en} vi={f.q.vi} />} triggerClassName="py-2.5 text-sm">
            <div className="pb-4 text-sm leading-relaxed text-body">
              <p>
                <Bilingual en={f.a.en} vi={f.a.vi} />
              </p>
              {f.link ? (
                <p className="mt-2">
                  <Link href={localizedHref(f.link.href, lang)} className="font-semibold text-accent-foreground underline-offset-4 hover:underline">
                    <Bilingual en={f.link.en} vi={f.link.vi} />
                  </Link>
                </p>
              ) : null}
            </div>
          </DisclosureItem>
        ))}
      </div>
    </section>
  )
}
