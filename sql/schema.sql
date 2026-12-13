CREATE TABLE IF NOT EXISTS walnut_memory (id INTEGER PRIMARY KEY AUTOINCREMENT, fact TEXT NOT NULL UNIQUE) STRICT;
CREATE TABLE IF NOT EXISTS soul (text TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS skills (skill TEXT NOT NULL, section TEXT NOT NULL, body TEXT NOT NULL, PRIMARY KEY (skill, section));
CREATE TABLE IF NOT EXISTS outbox (id INTEGER PRIMARY KEY, kind TEXT NOT NULL, payload JSON NOT NULL, key TEXT UNIQUE,
  status TEXT NOT NULL DEFAULT 'pending', attempts INT NOT NULL DEFAULT 0, error TEXT, at REAL DEFAULT ((julianday('now') - 2440587.5) * 86400.0));

CREATE TABLE IF NOT EXISTS _skill_runs (
  turn INTEGER, call_id TEXT, skill TEXT, language TEXT, code TEXT, version TEXT, usage_id INTEGER,
  result_id INTEGER, ok INTEGER, seconds REAL, PRIMARY KEY(turn, call_id)
) STRICT;
CREATE TABLE IF NOT EXISTS _decisions (
  turn INTEGER, call_id TEXT, item ANY, model TEXT, question TEXT, input TEXT, answer TEXT,
  PRIMARY KEY(turn, call_id, item)
) STRICT;
CREATE INDEX IF NOT EXISTS _decision_cache ON _decisions(model, question, input) WHERE answer IS NOT NULL;
CREATE TABLE IF NOT EXISTS _skill_seeds (skill TEXT PRIMARY KEY);
CREATE TABLE IF NOT EXISTS _log (id INTEGER PRIMARY KEY, session TEXT NOT NULL, turn INT NOT NULL, kind TEXT NOT NULL, body JSON, at REAL);
CREATE INDEX IF NOT EXISTS _log_session ON _log (session, id);
CREATE INDEX IF NOT EXISTS _log_session_turn ON _log (session, turn);
CREATE INDEX IF NOT EXISTS _log_summary ON _log (session) WHERE kind = 'summary';
CREATE TABLE IF NOT EXISTS _wakeups (
    turn_id INTEGER PRIMARY KEY REFERENCES _log(id),
    due_at INTEGER NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS _wakeups_due ON _wakeups(due_at,turn_id);
CREATE TABLE IF NOT EXISTS _usage (id INTEGER PRIMARY KEY, session TEXT, kind TEXT, model TEXT, tok_in INT, cached INT, tok_out INT, secs REAL, at REAL);
CREATE TABLE IF NOT EXISTS _undo (id INTEGER PRIMARY KEY, turn INT NOT NULL, sql TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS _runs (session TEXT PRIMARY KEY, owner TEXT, until REAL);
CREATE TABLE IF NOT EXISTS _config (k TEXT PRIMARY KEY, v);
CREATE TABLE IF NOT EXISTS _secrets (name TEXT PRIMARY KEY, value TEXT NOT NULL, hosts TEXT NOT NULL);

CREATE TABLE IF NOT EXISTS _team_agents (
 name TEXT PRIMARY KEY, role TEXT NOT NULL, kind TEXT NOT NULL, active INTEGER DEFAULT 1, created INTEGER DEFAULT(unixepoch())
) STRICT;
CREATE TABLE IF NOT EXISTS _team_budgets (
 id INTEGER PRIMARY KEY, owner TEXT NOT NULL, scope TEXT NOT NULL UNIQUE, max_agents INTEGER, max_depth INTEGER,
 max_tokens INTEGER, tokens INTEGER DEFAULT 0, deadline INTEGER
) STRICT;
CREATE TABLE IF NOT EXISTS _team_rates (
 budget INTEGER PRIMARY KEY REFERENCES _team_budgets, cents_per_million INTEGER NOT NULL, max_cents INTEGER
) STRICT;
CREATE TABLE IF NOT EXISTS _team_tasks (
 id INTEGER PRIMARY KEY, budget INTEGER NOT NULL REFERENCES _team_budgets, parent INTEGER REFERENCES _team_tasks,
 depth INTEGER NOT NULL, owner TEXT NOT NULL, agent TEXT NOT NULL, task TEXT NOT NULL, state TEXT DEFAULT 'queued',
 session TEXT UNIQUE, turn INTEGER UNIQUE, result TEXT, error TEXT, attempts INTEGER DEFAULT 0,
 created INTEGER DEFAULT(unixepoch()), finished INTEGER, request_key TEXT, UNIQUE(budget,owner,request_key)
) STRICT;
CREATE INDEX IF NOT EXISTS _team_queue ON _team_tasks(state,budget,id);
CREATE INDEX IF NOT EXISTS _team_children ON _team_tasks(parent);
CREATE TABLE IF NOT EXISTS _team_dependencies (
 task INTEGER REFERENCES _team_tasks, needs INTEGER REFERENCES _team_tasks, PRIMARY KEY(task,needs)
) STRICT;
CREATE TABLE IF NOT EXISTS _team_waits (
 turn INTEGER, call TEXT, task INTEGER REFERENCES _team_tasks, PRIMARY KEY(turn,call,task)
) STRICT;
CREATE TABLE IF NOT EXISTS _team_messages (
 id INTEGER PRIMARY KEY, sender TEXT, recipient TEXT, body TEXT, kind TEXT DEFAULT 'message',
 origin TEXT UNIQUE, created INTEGER DEFAULT(unixepoch()), seen INTEGER
) STRICT;
CREATE INDEX IF NOT EXISTS _team_mail ON _team_messages(recipient,seen,id);
CREATE TABLE IF NOT EXISTS _team_events (
 id INTEGER PRIMARY KEY, topic TEXT, sender TEXT, body TEXT, created INTEGER DEFAULT(unixepoch())
) STRICT;
CREATE TABLE IF NOT EXISTS _team_subscriptions (
 agent TEXT REFERENCES _team_agents, topic TEXT, PRIMARY KEY(agent,topic)
) STRICT;
CREATE TABLE IF NOT EXISTS _team_facts (
 id INTEGER PRIMARY KEY, author TEXT, turn INTEGER, topic TEXT, fact TEXT, source TEXT,
 confidence REAL, expires INTEGER, disputes INTEGER REFERENCES _team_facts, created INTEGER DEFAULT(unixepoch())
) STRICT;
CREATE TABLE IF NOT EXISTS _team_reviews (
 id INTEGER PRIMARY KEY, fact INTEGER REFERENCES _team_facts, reviewer TEXT, turn INTEGER,
 verdict TEXT, source TEXT, created INTEGER DEFAULT(unixepoch())
) STRICT;
CREATE TABLE IF NOT EXISTS _team_schedules (schedule INTEGER PRIMARY KEY, agent TEXT REFERENCES _team_agents) STRICT;
CREATE TABLE IF NOT EXISTS _team_identity (id TEXT PRIMARY KEY) STRICT;
INSERT INTO _team_identity SELECT lower(hex(randomblob(16))) WHERE NOT EXISTS (SELECT 1 FROM _team_identity);
CREATE TABLE IF NOT EXISTS _team_peers (name TEXT PRIMARY KEY, peer TEXT UNIQUE, path TEXT UNIQUE, accepts TEXT) STRICT;
CREATE TABLE IF NOT EXISTS _team_policy (peer TEXT PRIMARY KEY, recipients TEXT, reply INTEGER DEFAULT 0) STRICT;
CREATE TABLE IF NOT EXISTS _team_outbox (
 id TEXT PRIMARY KEY, peer TEXT, sender TEXT, recipient TEXT, kind TEXT, body TEXT, delivered INTEGER, error TEXT
) STRICT;
CREATE TABLE IF NOT EXISTS _team_inbox (
 origin TEXT PRIMARY KEY, sender TEXT, recipient TEXT, kind TEXT, body TEXT, accepted INTEGER
) STRICT;

CREATE TABLE IF NOT EXISTS _team_roots (
 task INTEGER PRIMARY KEY REFERENCES _team_tasks, path TEXT, device INTEGER, inode INTEGER
) STRICT;
CREATE TABLE IF NOT EXISTS _team_evidence (
 id INTEGER PRIMARY KEY, turn INTEGER, result INTEGER REFERENCES _log, source TEXT, sha256 TEXT, excerpt TEXT,
 UNIQUE(turn,source,sha256)
) STRICT;
CREATE INDEX IF NOT EXISTS _team_sources ON _team_evidence(turn);
CREATE TABLE IF NOT EXISTS _team_ratings (
 budget INTEGER PRIMARY KEY REFERENCES _team_budgets, rating INTEGER CHECK(rating IN (-1,1)), lesson TEXT
) STRICT;
CREATE TABLE IF NOT EXISTS _team_drafts (
 id INTEGER PRIMARY KEY, turn INTEGER, result INTEGER REFERENCES _log, query TEXT UNIQUE, promoted TEXT
) STRICT;
CREATE TABLE IF NOT EXISTS _team_reuse (
 draft INTEGER REFERENCES _team_drafts, turn INTEGER REFERENCES _log, PRIMARY KEY(draft,turn)
) STRICT;
CREATE TABLE IF NOT EXISTS _usage_turns (
 usage INTEGER PRIMARY KEY REFERENCES _usage, turn INTEGER
) STRICT;
CREATE INDEX IF NOT EXISTS _usage_by_turn ON _usage_turns(turn);
CREATE TABLE IF NOT EXISTS _monty (
    turn INTEGER NOT NULL, call_id TEXT NOT NULL, step INTEGER NOT NULL,
    request_id TEXT NOT NULL UNIQUE, request TEXT NOT NULL,
    snapshot BLOB NOT NULL, signature BLOB NOT NULL, result TEXT,
    PRIMARY KEY (turn,call_id)
) STRICT;
CREATE TABLE IF NOT EXISTS _legacy_skills(skill TEXT PRIMARY KEY,body TEXT NOT NULL);
