SELECT id, kind, replace(substr(json_extract(body,'$.output'),1,150), char(10), ' | ') FROM _log WHERE kind IN ('result','end') ORDER BY id;
SELECT turn, call_id, seq, kind, ok, length(response) FROM _wasm_effects ORDER BY turn, call_id, seq;
SELECT e.path, e.size, b.sha256 = (SELECT b2.sha256 FROM fs_entries e2 JOIN fs_blobs b2 ON b2.sha256 = e2.blob_sha256 WHERE e2.path = '/expected.txt') AS same_bytes FROM fs_entries e JOIN fs_blobs b ON b.sha256 = e.blob_sha256 WHERE e.path IN ('/expected.txt', '/recovered.py') ORDER BY e.path;
