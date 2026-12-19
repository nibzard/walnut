PRAGMA user_version;
SELECT item, cents FROM ledger ORDER BY rowid;
SELECT body FROM skills WHERE skill = 'research';
SELECT instr(body, 'walnut.query') > 0 FROM skills WHERE skill = 'python';
SELECT count(*) FROM _log WHERE kind = 'end';
