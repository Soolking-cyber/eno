SELECT l."sellerId" AS "seller_id!", l."id" AS "id!", l."title" AS "title!", l."titleVi" AS "title_vi?", l."price" AS "price!",
  l."priceUnit" AS "price_unit!", l."currency" AS "currency!", l."negotiable" AS "negotiable!", l."previousPrice" AS "previous_price?",
  l."priceDropAt" AS "price_drop_at?: DbTime", l."urgentUntil" AS "urgent_until?: DbTime", l."location" AS "location!",
  l."district" AS "district?", l."city" AS "city!", l."lat" AS "lat?", l."lng" AS "lng?", l."images" AS "images!",
  l."video" AS "video?", l."buildingKey" AS "building_key?", l."subcategorySlug" AS "subcategory_slug?",
  l."brandSlug" AS "brand_slug?", l."model" AS "model?", l."condition" AS "condition?", l."marketPosition" AS "market_position?",
  l."verified" AS "verified!", l."postedAt" AS "posted_at!: DbTime", l."savedCount" AS "saved_count!",
  l."contactCount" AS "contact_count!", l."createdAt" AS "created_at!: DbTime", l."affiliateUrl" AS "affiliate_url?",
  l."listingType" AS "listing_type!", l."attributes" AS "attributes?", l."identityMarkNotice" AS "identity_mark_notice?",
  l."facetTokens" AS "facet_tokens?", l."areaM2" AS "area_m2?", c."id" AS "kind_id!", c."name" AS "kind_name!",
  c."nameVi" AS "kind_name_vi!", c."slug" AS "kind_slug!", c."icon" AS "kind_icon!", c."color" AS "kind_color!",
  s."trustScore" AS "shop_trust_score!", s."officialPartner" AS "shop_official_partner!", s."ownerId" AS "shop_owner_id?",
  p."accountType" AS "owner_account_type?"
FROM "Listing" l
JOIN "Category" c ON c.id = l."categoryId"
JOIN "Seller" s ON s.id = l."sellerId"
LEFT JOIN "Profile" p ON p.id = s."ownerId"
WHERE l.verified AND l.status = 'active' AND l."categoryId" = $1 AND l."listingType" = $2 AND l.price >= $3 AND l.price <= $4
  AND l."sellerId" <> ALL ($5) AND l."categoryId" <> $6
ORDER BY l."rankScore" DESC, l.id DESC
LIMIT 24
