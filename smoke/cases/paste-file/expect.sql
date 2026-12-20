SELECT id, turn, kind, length(body) FROM _log WHERE kind IN ('user','paste','paste_files') ORDER BY id;
SELECT turn, kind, count(*), sum(length(request)), sum(length(coalesce(response,''))) FROM _wasm_effects GROUP BY turn, kind ORDER BY turn, kind;
SELECT count(*) FROM _wasm_effects WHERE kind IN ('sql_read','sql_exec','sql_query');
SELECT count(*) FROM json_each(walnut_requests()) r WHERE r.value->>'$.body' LIKE '%2026-10-01,breakfast,380%';
SELECT count(*) FROM json_each(walnut_requests()) r WHERE r.value->>'$.body' LIKE '%Pasted files in /workspace%';
SELECT r.key, length(r.value->>'$.body') - coalesce((SELECT sum(length(i.value)) FROM json_each(r.value,'$.body.input') i
       WHERE i.value->>'$.role'='developer'), 0) FROM json_each(walnut_requests()) r;
SELECT a.id, a.session, a.turn_id, a.name, a.format, length(a.content), walnut_sha256(b.data) = a.digest,
       (SELECT path FROM fs_entries e WHERE e.blob_sha256 = a.digest ORDER BY path LIMIT 1)
FROM _artifacts a JOIN fs_blobs b ON b.sha256 = a.digest ORDER BY a.id;
SELECT path, size, substr(blob_sha256, 1, 12) FROM fs_entries ORDER BY path;
SELECT table_name, artifact_id, headings FROM _inputs ORDER BY table_name;
SELECT json_group_array(json_array(c1, total)) = json('[["2026-10-01", 1660], ["2026-10-02", 1708], ["2026-10-03", 1756], ["2026-10-04", 1603], ["2026-10-05", 1852], ["2026-10-06", 1900], ["2026-10-07", 1948], ["2026-10-08", 1727], ["2026-10-09", 1914], ["2026-10-10", 1962], ["2026-10-11", 2010], ["2026-10-12", 1851], ["2026-10-13", 2106], ["2026-10-14", 2154], ["2026-10-15", 2022], ["2026-10-16", 1795], ["2026-10-17", 1988], ["2026-10-18", 2036], ["2026-10-19", 1964], ["2026-10-20", 1599], ["2026-10-21", 1860], ["2026-10-22", 1908], ["2026-10-23", 1956], ["2026-10-24", 1723], ["2026-10-25", 1922], ["2026-10-26", 1970], ["2026-10-27", 2018], ["2026-10-28", 1847], ["2026-10-29", 1934], ["2026-10-30", 1982], ["2026-10-31", 2030], ["2026-11-01", 1791], ["2026-11-02", 1996], ["2026-11-03", 2044], ["2026-11-04", 2092], ["2026-11-05", 1795], ["2026-11-06", 2068], ["2026-11-07", 1916], ["2026-11-08", 1964], ["2026-11-09", 1719], ["2026-11-10", 1930], ["2026-11-11", 1978], ["2026-11-12", 1846], ["2026-11-13", 1663], ["2026-11-14", 1942], ["2026-11-15", 1990], ["2026-11-16", 1908], ["2026-11-17", 1787], ["2026-11-18", 2004], ["2026-11-19", 2052], ["2026-11-20", 2100], ["2026-11-21", 1911], ["2026-11-22", 2076], ["2026-11-23", 2124], ["2026-11-24", 2042]]') FROM
  (SELECT c1, sum(cast(c3 AS INTEGER)) AS total FROM input_1_1 GROUP BY c1 ORDER BY c1);
SELECT json_extract(cast(b.data AS TEXT), '$.rows'), json_extract(cast(b.data AS TEXT), '$.days'),
       json_extract(cast(b.data AS TEXT), '$.bytes'), json_extract(cast(b.data AS TEXT), '$.sha256') = '8c0fea67b64c6463ea965c04c82f11702a6adf05cd1881742df44a5a5549c911',
       json_extract(cast(b.data AS TEXT), '$.totals') = json('[["2026-10-01", 1660], ["2026-10-02", 1708], ["2026-10-03", 1756], ["2026-10-04", 1603], ["2026-10-05", 1852], ["2026-10-06", 1900], ["2026-10-07", 1948], ["2026-10-08", 1727], ["2026-10-09", 1914], ["2026-10-10", 1962], ["2026-10-11", 2010], ["2026-10-12", 1851], ["2026-10-13", 2106], ["2026-10-14", 2154], ["2026-10-15", 2022], ["2026-10-16", 1795], ["2026-10-17", 1988], ["2026-10-18", 2036], ["2026-10-19", 1964], ["2026-10-20", 1599], ["2026-10-21", 1860], ["2026-10-22", 1908], ["2026-10-23", 1956], ["2026-10-24", 1723], ["2026-10-25", 1922], ["2026-10-26", 1970], ["2026-10-27", 2018], ["2026-10-28", 1847], ["2026-10-29", 1934], ["2026-10-30", 1982], ["2026-10-31", 2030], ["2026-11-01", 1791], ["2026-11-02", 1996], ["2026-11-03", 2044], ["2026-11-04", 2092], ["2026-11-05", 1795], ["2026-11-06", 2068], ["2026-11-07", 1916], ["2026-11-08", 1964], ["2026-11-09", 1719], ["2026-11-10", 1930], ["2026-11-11", 1978], ["2026-11-12", 1846], ["2026-11-13", 1663], ["2026-11-14", 1942], ["2026-11-15", 1990], ["2026-11-16", 1908], ["2026-11-17", 1787], ["2026-11-18", 2004], ["2026-11-19", 2052], ["2026-11-20", 2100], ["2026-11-21", 1911], ["2026-11-22", 2076], ["2026-11-23", 2124], ["2026-11-24", 2042]]')
FROM fs_entries e JOIN fs_blobs b ON b.sha256 = e.blob_sha256 WHERE e.path = '/totals.json';
SELECT substr(body->>'output', -length('changed [[''2026-10-11'', 250]] days 55 same days 54')) FROM _log
WHERE kind = 'result' AND body->>'call_id' = 'compare';
SELECT body->>'output' FROM _log WHERE kind = 'result' AND body->>'call_id' = 'again';
SELECT '105443';
SELECT walnut_sha256(json_extract(body, '$')) = '8c0fea67b64c6463ea965c04c82f11702a6adf05cd1881742df44a5a5549c911' FROM _log WHERE kind = 'paste' AND turn = (SELECT min(id) FROM _log WHERE kind = 'paste');
SELECT count(*) FROM _undo;
