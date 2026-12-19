SELECT path, kind, mode, size, coalesce(substr(blob_sha256,1,6),'NULL') FROM fs_entries ORDER BY path;
SELECT sha256, size, data FROM fs_blobs ORDER BY sha256;
SELECT count(*) FROM _undo;
SELECT label, state, parent_turn, diff_summary FROM _wasm_branches ORDER BY rowid;
