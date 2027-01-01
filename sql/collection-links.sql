WITH links AS (
  SELECT p.name AS child, f."from" AS fk, parent.name AS parent_key,
    substr(s.sql,1,480) AS schema,
    (EXISTS (SELECT 1 FROM pragma_index_list(p.name,'main') i
      WHERE i."unique" AND NOT i.partial
        AND (SELECT count(*) FROM pragma_index_info(i.name,'main'))=1
        AND (SELECT name FROM pragma_index_info(i.name,'main'))=f."from" COLLATE nocase)
     OR (col.pk=1 AND (SELECT count(*) FROM pragma_table_info(p.name,'main') WHERE pk>0)=1)) AS single
  FROM pragma_table_list p JOIN main.sqlite_schema s ON s.name=p.name
  JOIN pragma_foreign_key_list(p.name,'main') f
  JOIN pragma_table_info(?1,'main') parent
    ON parent.name=f."to" COLLATE nocase OR (f."to" IS NULL AND parent.pk=1)
  JOIN pragma_table_info(p.name,'main') col ON col.name=f."from" COLLATE nocase
  WHERE p.schema='main' AND p.type='table' AND p.name NOT GLOB '_*'
    AND p.name NOT GLOB 'sqlite_*' AND p.name NOT GLOB 'recall*'
    AND p.name NOT IN ('outbox','skills','soul','walnut_memory','fs_blobs','fs_entries',?1)
    AND f."table"=?1 COLLATE nocase AND f.seq=0
    AND NOT EXISTS (SELECT 1 FROM pragma_foreign_key_list(p.name,'main') x WHERE x.id=f.id AND x.seq>0)
    AND (SELECT count(*) FROM pragma_foreign_key_list(p.name,'main') x WHERE x."table"=?1 COLLATE nocase)=1
  ORDER BY single DESC,p.name LIMIT 4
)
SELECT child,schema,single,
  printf('FROM main."%w" AS child WHERE child."%w"=(SELECT value FROM json_each(sample.value) WHERE key=%Q)',child,fk,parent_key),
  (SELECT group_concat(printf('%Q,CASE WHEN typeof(child."%w") IN (''integer'',''real'',''text'') AND length(CAST(child."%w" AS BLOB))<=96 THEN child."%w" END',
    name,name,name,name),',')
   FROM (SELECT name FROM pragma_table_info(links.child,'main')
         WHERE name<>links.fk COLLATE nocase AND length(name)<=64
         AND (lower(name) IN ('name','title','label','status') OR upper(type) IN ('INTEGER','INT','REAL','NUMERIC','FLOAT','DOUBLE'))
         ORDER BY cid LIMIT 6))
FROM links
