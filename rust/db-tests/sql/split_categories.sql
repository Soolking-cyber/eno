SELECT c."id" AS "id!", c."name" AS "name!", c."nameVi" AS "name_vi!", c."slug" AS "slug!", c."icon" AS "icon!", c."color" AS "color!"
FROM "Category" c
WHERE c.id = ANY ($1)
