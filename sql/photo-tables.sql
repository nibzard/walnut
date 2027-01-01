SELECT p.name,
  (SELECT name FROM pragma_table_info(p.name,'main')
   WHERE lower(name) GLOB '*artifact_id' ORDER BY cid LIMIT 1) AS photo,
  (SELECT name FROM pragma_table_info(p.name,'main')
   WHERE upper(type)='TEXT' ORDER BY lower(name) IN ('name','title','label') DESC,pk>0 DESC,cid LIMIT 1) AS label
FROM pragma_table_list p
WHERE p.schema='main' AND p.type='table' AND p.name NOT GLOB '_*' AND p.name NOT GLOB 'sqlite_*'
  AND p.name NOT IN ('outbox','skills','soul','walnut_memory','fs_blobs','fs_entries')
  AND photo IS NOT NULL AND label IS NOT NULL
ORDER BY p.name LIMIT 16
