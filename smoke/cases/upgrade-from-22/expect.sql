PRAGMA user_version;
SELECT item, cents FROM ledger ORDER BY rowid;
SELECT body FROM skills WHERE skill = 'research';
SELECT instr(body, 'walnut.query') > 0 FROM skills WHERE skill = 'python';
SELECT count(*) FROM _log WHERE kind = 'end';
SELECT instr(body, 'open(path)') > 0 FROM skills WHERE skill = 'python';
SELECT walnut_sha256(body) = '0003345319cf6334daf747db2cae66c1f78b41f0c8ccb65254b4b5e62ad4370a' FROM skills WHERE skill = 'python';
