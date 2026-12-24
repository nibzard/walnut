PRAGMA user_version;
SELECT item, cents FROM ledger ORDER BY rowid;
SELECT body FROM skills WHERE skill = 'research';
SELECT instr(body, 'sqlite3.connect()') > 0 FROM skills WHERE skill = 'python';
SELECT instr(body, 'walnut.query') > 0 FROM skills WHERE skill = 'python';
SELECT instr(body, 'open(path)') > 0 FROM skills WHERE skill = 'python';
SELECT walnut_sha256(body) = 'c59b0f2691b1aa6046966dda8cd2a20573174903fba02bd51e72324cfc0f82b4' FROM skills WHERE skill = 'python';
SELECT body->>'output' FROM _log WHERE kind = 'result' AND id > 8 ORDER BY id;
SELECT kind, ok, count(*) FROM _wasm_effects GROUP BY kind, ok;
