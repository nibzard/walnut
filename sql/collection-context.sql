WITH fields AS MATERIALIZED (
  SELECT p.name AS owner, lower(replace(f.name,'_',' ')) AS field
  FROM pragma_table_list p JOIN pragma_table_info(p.name,'main') f
  WHERE p.schema='main' AND p.type='table' AND p.name NOT GLOB '_*'
    AND p.name NOT GLOB 'sqlite_*' AND p.name NOT GLOB 'recall*'
    AND p.name NOT IN ('outbox','skills','soul','walnut_memory','fs_blobs','fs_entries')
), searchable AS (
  SELECT owner,field FROM fields
  UNION ALL
  SELECT fk."table",f.field FROM fields f JOIN pragma_foreign_key_list(f.owner,'main') fk
), collections AS (
  SELECT s.name,substr(s.sql,1,640) AS schema,
    (SELECT count(*) FROM json_each(?1) t
     WHERE instr(lower(replace(s.name,'_',' ')),t.value)>0
       OR EXISTS (SELECT 1 FROM searchable f WHERE f.owner=s.name COLLATE nocase
          AND instr(' '||f.field,' '||t.value)>0)) AS hits
  FROM main.sqlite_schema s JOIN pragma_table_list p ON p.name=s.name AND p.schema='main'
  WHERE p.type='table' AND s.name NOT GLOB '_*' AND s.name NOT GLOB 'sqlite_*'
    AND s.name NOT GLOB 'recall*' AND length(s.name)<=96
    AND s.name NOT IN ('outbox','skills','soul','walnut_memory','fs_blobs','fs_entries')
  ORDER BY hits DESC,s.name LIMIT 16
)
SELECT c.name,c.schema,c.hits,
  (SELECT group_concat(printf('%Q,CASE WHEN typeof("%w") IN (''integer'',''real'',''text'') AND length(CAST("%w" AS BLOB))<=96 THEN "%w" END',name,name,name,name),',')
   FROM (SELECT name FROM pragma_table_xinfo(c.name,'main')
         WHERE hidden=0 AND length(name)<=64 AND (pk>0 OR lower(name) IN ('name','title','label','status')
           OR upper(type) IN ('INTEGER','INT','REAL','NUMERIC','FLOAT','DOUBLE'))
         ORDER BY pk DESC,lower(name) IN ('name','title','label') DESC,cid LIMIT 8))
FROM collections c
