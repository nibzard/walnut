PRAGMA user_version;
SELECT item, cents FROM ledger ORDER BY rowid;
SELECT body FROM skills WHERE skill = 'research';
SELECT instr(body, 'walnut.query') > 0 FROM skills WHERE skill = 'python';
SELECT count(*) FROM _log WHERE kind = 'end';
SELECT instr(body, 'open(path)') > 0 FROM skills WHERE skill = 'python';
SELECT instr(body, 'sqlite3.connect()') > 0 FROM skills WHERE skill = 'python';
SELECT walnut_sha256(body) = '8f4b0779d5969740ad552453a267ff4f48f1bb65bb54d3bf78c41b5e6396ad39' FROM skills WHERE skill = 'python';
