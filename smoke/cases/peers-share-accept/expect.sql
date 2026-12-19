SELECT kind, body, delivered IS NOT NULL, error FROM _team_outbox ORDER BY rowid;
SELECT name, accepts FROM _team_peers ORDER BY name;
SELECT recipients, reply FROM _team_policy;
