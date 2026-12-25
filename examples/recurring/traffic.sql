-- ABOUTME: Find pages that lost more than 20 percent and at least 100 clicks.
-- ABOUTME: Ask the owner to check missing or invalid click counts.
WITH pages AS (
  SELECT c1 AS page, CAST(c2 AS INTEGER) AS baseline, CAST(c3 AS INTEGER) AS clicks,
         coalesce(c2,'') = '' OR coalesce(c3,'') = ''
         OR c2 GLOB '*[^0-9]*' OR c3 GLOB '*[^0-9]*' AS invalid
  FROM input
)
SELECT CASE WHEN invalid THEN 'Check the click counts for ' || coalesce(page,'an unnamed page') END AS question,
       page, baseline - clicks AS lost
FROM pages
WHERE invalid OR ((baseline - clicks) * 5 > baseline AND baseline - clicks >= 100)
ORDER BY invalid DESC, page
