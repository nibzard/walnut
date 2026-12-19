PRAGMA user_version;
SELECT item, cents FROM ledger ORDER BY rowid;
SELECT section FROM skills WHERE skill = 'local_files';
SELECT body FROM skills WHERE skill = 'research';
SELECT instr(body, 'walnut undo') > 0 FROM skills WHERE skill = 'sql';
SELECT count(*) FROM _log WHERE kind = 'end';
SELECT walnut_sha256(body) FROM skills WHERE skill = 'luna_report';
SELECT walnut_sha256(body) FROM skills WHERE skill = 'report';
SELECT walnut_sha256(body) FROM skills WHERE skill = 'team';
SELECT walnut_sha256(body) FROM skills WHERE skill = 'python'
