PRAGMA user_version;
SELECT name, peer IS NOT NULL, path, accepts FROM _team_peers;
SELECT recipients, reply FROM _team_policy;
SELECT recipient, kind, body, delivered IS NULL FROM _team_outbox;
SELECT count(*) FROM _team_identity;
SELECT name FROM sqlite_schema WHERE name IN ('_team_inbox', '_team_refusals');
