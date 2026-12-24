CREATE TABLE IF NOT EXISTS walnut_memory (id INTEGER PRIMARY KEY AUTOINCREMENT, fact TEXT NOT NULL UNIQUE) STRICT;
CREATE TABLE IF NOT EXISTS soul (text TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS skills (skill TEXT NOT NULL, section TEXT NOT NULL, body TEXT NOT NULL, PRIMARY KEY (skill, section));
CREATE TABLE IF NOT EXISTS outbox (id INTEGER PRIMARY KEY, kind TEXT NOT NULL, payload JSON NOT NULL, key TEXT UNIQUE,
  status TEXT NOT NULL DEFAULT 'pending', attempts INT NOT NULL DEFAULT 0, error TEXT, at REAL DEFAULT ((julianday('now') - 2440587.5) * 86400.0),
  claim TEXT, claimed_until REAL, CHECK (status IN ('pending','sent','failed','unknown')), CHECK (attempts >= 0),
  CHECK ((claim IS NULL) = (claimed_until IS NULL)));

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
CREATE TABLE IF NOT EXISTS _turn_roots (
 turn INTEGER PRIMARY KEY REFERENCES _log(id) ON DELETE CASCADE,
 path TEXT NOT NULL, device INTEGER NOT NULL, inode INTEGER NOT NULL, interactive INTEGER NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS _log_session ON _log (session, id);
CREATE INDEX IF NOT EXISTS _log_session_turn ON _log (session, turn);
CREATE INDEX IF NOT EXISTS _log_summary ON _log (session) WHERE kind = 'summary';
CREATE INDEX IF NOT EXISTS _log_turn_kind ON _log (turn, kind);
CREATE VIRTUAL TABLE IF NOT EXISTS _recall USING fts5(question, answer, tokenize='porter unicode61');
CREATE TABLE IF NOT EXISTS _wakeups (
    turn_id INTEGER PRIMARY KEY REFERENCES _log(id),
    due_at INTEGER NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS _wakeups_due ON _wakeups(due_at,turn_id);
CREATE TABLE IF NOT EXISTS _usage (id INTEGER PRIMARY KEY, session TEXT, kind TEXT, model TEXT, tok_in INT, cached INT, tok_out INT, secs REAL, at REAL, cache_write_tokens INT);
CREATE INDEX IF NOT EXISTS _usage_session_kind ON _usage (session, kind, id);
CREATE TABLE IF NOT EXISTS _undo (id INTEGER PRIMARY KEY, turn INT NOT NULL, sql TEXT NOT NULL);
CREATE INDEX IF NOT EXISTS _undo_turn ON _undo (turn, id);
CREATE TABLE IF NOT EXISTS _local_edits (
 id INTEGER PRIMARY KEY, turn INTEGER NOT NULL, root TEXT NOT NULL, file TEXT NOT NULL,
 before TEXT, after_sha256 TEXT NOT NULL
) STRICT;
CREATE INDEX IF NOT EXISTS _local_edits_turn ON _local_edits (turn);
CREATE TABLE IF NOT EXISTS _runs (session TEXT PRIMARY KEY, owner TEXT, until REAL);
CREATE TABLE IF NOT EXISTS _config (k TEXT PRIMARY KEY, v);
CREATE TABLE IF NOT EXISTS _secrets (name TEXT PRIMARY KEY, value TEXT NOT NULL, hosts TEXT NOT NULL);
CREATE TABLE IF NOT EXISTS _providers (name TEXT PRIMARY KEY, url TEXT NOT NULL, secret TEXT) STRICT;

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
 session TEXT, turn INTEGER UNIQUE, result TEXT, error TEXT, attempts INTEGER DEFAULT 0,
 created INTEGER DEFAULT(unixepoch()), finished INTEGER, request_key TEXT, model TEXT, UNIQUE(budget,owner,request_key)
) STRICT;
CREATE INDEX IF NOT EXISTS _team_queue ON _team_tasks(state,budget,id);
CREATE INDEX IF NOT EXISTS _team_children ON _team_tasks(parent);
CREATE INDEX IF NOT EXISTS _team_session ON _team_tasks(session,id);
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
CREATE TABLE IF NOT EXISTS _team_board_reads (
 session TEXT PRIMARY KEY, last_id INTEGER NOT NULL
) STRICT;
CREATE VIEW IF NOT EXISTS _team_board AS
SELECT CAST(substr(m.recipient,7) AS INTEGER) AS budget, m.created, 'post' AS kind, m.sender AS author, m.body AS text, m.id AS ref
FROM _team_messages m WHERE m.kind='board' AND m.recipient LIKE 'board:%'
UNION ALL
SELECT t.budget, coalesce(t.finished,t.created), 'task.'||t.state, t.agent, coalesce(t.result,t.error,t.task), t.id
FROM _team_tasks t
UNION ALL
SELECT coalesce(t.budget, b.id), coalesce(t.finished,t.created,0), 'evidence', coalesce(t.agent, b.owner), e.source||': '||substr(e.excerpt,1,200), e.id
FROM _team_evidence e
LEFT JOIN _team_tasks t ON t.turn=e.turn
LEFT JOIN _team_budgets b ON t.id IS NULL AND b.scope='turn:'||e.turn
WHERE coalesce(t.budget, b.id) IS NOT NULL;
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
CREATE TABLE IF NOT EXISTS _team_refusals (
 origin TEXT PRIMARY KEY, reason TEXT NOT NULL CHECK (reason IN ('kind','recipient')), at INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE IF NOT EXISTS _team_roots (
 task INTEGER PRIMARY KEY REFERENCES _team_tasks, path TEXT, device INTEGER, inode INTEGER
) STRICT;
CREATE TABLE IF NOT EXISTS _team_branches (
 task INTEGER PRIMARY KEY REFERENCES _team_tasks, branch TEXT NOT NULL DEFAULT '', verify_sql TEXT
) STRICT;
CREATE TABLE IF NOT EXISTS _team_evidence (
 id INTEGER PRIMARY KEY, turn INTEGER, result INTEGER REFERENCES _log, source TEXT, sha256 TEXT, excerpt TEXT,
 UNIQUE(turn,source,sha256)
) STRICT;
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

CREATE TABLE IF NOT EXISTS _skill_inputs (
 turn INTEGER, call_id TEXT, value INTEGER NOT NULL,
 PRIMARY KEY(turn,call_id), FOREIGN KEY(turn,call_id) REFERENCES _skill_runs
) STRICT;
CREATE TABLE IF NOT EXISTS _read_examples (
 draft INTEGER REFERENCES _team_drafts, turn INTEGER REFERENCES _log, template TEXT NOT NULL, value INTEGER NOT NULL,
 source TEXT NOT NULL, ddl TEXT NOT NULL, PRIMARY KEY(draft,turn)
) STRICT;
CREATE INDEX IF NOT EXISTS _read_turn ON _read_examples(turn);
CREATE INDEX IF NOT EXISTS _read_template ON _read_examples(template,ddl);
CREATE TABLE IF NOT EXISTS _specializations (
 skill TEXT PRIMARY KEY, template TEXT NOT NULL, source TEXT NOT NULL, ddl TEXT NOT NULL,
 first_draft INTEGER, second_draft INTEGER, checked_turn INTEGER, checks INTEGER, seconds REAL,
 retired TEXT
) STRICT;

CREATE TABLE IF NOT EXISTS _query_checks (skill TEXT PRIMARY KEY, schema_hash TEXT NOT NULL) STRICT;

CREATE TABLE IF NOT EXISTS _proposals (
 id INTEGER PRIMARY KEY, skill TEXT NOT NULL, spec TEXT NOT NULL, schema_hash TEXT NOT NULL,
 turn INTEGER NOT NULL, frozen INTEGER NOT NULL, seconds REAL NOT NULL,
 verified INTEGER, holdout TEXT, verification_seconds REAL
) STRICT;
CREATE UNIQUE INDEX IF NOT EXISTS _verified_skill ON _proposals(skill) WHERE verified IS NOT NULL;
CREATE TABLE IF NOT EXISTS _bindings (
 turn INTEGER, call_id TEXT, proposal INTEGER REFERENCES _proposals, input TEXT NOT NULL,
 PRIMARY KEY(turn,call_id), FOREIGN KEY(turn,call_id) REFERENCES _skill_runs
) STRICT;
CREATE VIEW IF NOT EXISTS _replay_schema AS
SELECT walnut_sha256(json_group_array(json_array(name,sql) ORDER BY name)) digest
FROM sqlite_schema WHERE type IN ('table','view') AND name NOT GLOB '_*' AND name NOT GLOB 'sqlite_*';
CREATE INDEX IF NOT EXISTS _recent_requests ON _log(id) WHERE kind='user';
CREATE INDEX IF NOT EXISTS _log_paste_files ON _log(id) WHERE kind='paste_files';
CREATE VIEW IF NOT EXISTS _learning_policy AS
WITH settings AS (
  SELECT CASE WHEN json_valid(body) THEN body END AS doc
  FROM skills WHERE skill='learning_policy' AND section='policy'
)
SELECT CASE WHEN json_type(doc,'$.filter')='text' AND length(doc->>'filter')<=1024 THEN doc->>'filter' END AS pattern,
       max(2,coalesce(CAST(doc->>'reuses' AS INTEGER),2)) AS reuses,
       max(2,coalesce(CAST(doc->>'training' AS INTEGER),2)) AS training,
       max(1,coalesce(CAST(doc->>'holdout' AS INTEGER),1)) AS holdout,
       max(2,coalesce(CAST(doc->>'outputs' AS INTEGER),2)) AS outputs
FROM (SELECT (SELECT doc FROM settings) AS doc);

CREATE VIEW IF NOT EXISTS _executions AS
SELECT r.id,r.turn,u.body->>'$' AS request,item.value->>'arguments'->>'language' AS language,
       item.value->>'arguments'->>'code' AS code,s.skill,s.version,
       coalesce(b.input,CAST(i.value AS TEXT)) AS input,r.body->>'output' AS output,
       coalesce(s.ok,r.body->>'output' NOT LIKE 'error:%') AS ok,s.seconds AS skill_seconds,
       (SELECT sum(v.tok_in+v.tok_out) FROM _usage_turns t JOIN _usage v ON v.id=t.usage
        WHERE t.turn=r.turn) AS turn_tokens
FROM _log r JOIN _log u ON u.id=r.turn
JOIN _log m ON m.id=(SELECT id FROM _log WHERE session=r.session AND turn=r.turn
    AND kind IN ('model','direct') AND id<r.id ORDER BY id DESC LIMIT 1)
JOIN json_each(m.body) item ON item.value->>'call_id'=r.body->>'call_id'
LEFT JOIN _skill_runs s ON s.result_id=r.id AND s.turn=r.turn
LEFT JOIN _bindings b ON b.turn=s.turn AND b.call_id=s.call_id
LEFT JOIN _skill_inputs i ON i.turn=s.turn AND i.call_id=s.call_id
WHERE r.kind='result' AND item.value->>'type'='function_call' AND item.value->>'name'='exec'
  AND json_valid(item.value->>'arguments')
  AND EXISTS(SELECT 1 FROM _log WHERE session=r.session AND turn=r.turn AND kind='end')
  AND NOT EXISTS(SELECT 1 FROM _team_tasks WHERE turn=r.turn AND state!='done');

CREATE VIEW IF NOT EXISTS _replay_examples AS
SELECT id,turn,request,language,code FROM _executions
WHERE ok AND language IN ('reads','python','lua','wasm','wat');

CREATE VIEW IF NOT EXISTS _proposal_states AS
SELECT p.id,p.skill,p.turn,p.frozen,p.schema_hash,p.verified,
       CASE WHEN p.verified IS NOT NULL AND NOT EXISTS(SELECT 1 FROM skills WHERE skill=p.skill) THEN 'reserved'
            WHEN p.verified IS NOT NULL THEN 'verified'
            WHEN EXISTS(SELECT 1 FROM skills WHERE skill=p.skill) OR EXISTS(SELECT 1 FROM _specializations WHERE skill=p.skill)
              OR EXISTS(SELECT 1 FROM _proposals v WHERE v.skill=p.skill AND v.verified IS NOT NULL) THEN 'name taken'
            WHEN p.schema_hash=(SELECT digest FROM _replay_schema) THEN 'pending'
            ELSE 'stale' END AS state
FROM _proposals p;

CREATE VIEW IF NOT EXISTS _verified_programs AS
SELECT p.id,p.skill,p.spec->>'language' AS language,p.spec->>'code' AS code,
       p.schema_hash,
       (SELECT count(*)=1 AND max(section=p.spec->>'language' AND body=p.spec->>'code')
        FROM skills WHERE skill=p.skill AND section IN ('reads','sql','python','lua','wasm','wat')) AS current
FROM _proposals p WHERE p.verified IS NOT NULL;

CREATE TABLE IF NOT EXISTS fs_blobs (
  sha256 TEXT PRIMARY KEY,
  size INTEGER NOT NULL,
  data BLOB NOT NULL
) STRICT;

CREATE TABLE IF NOT EXISTS fs_entries (
  path TEXT PRIMARY KEY,
  kind TEXT NOT NULL CHECK(kind IN ('file', 'dir', 'symlink')),
  blob_sha256 TEXT REFERENCES fs_blobs(sha256),
  mode INTEGER NOT NULL DEFAULT 420,
  size INTEGER NOT NULL DEFAULT 0,
  mtime INTEGER NOT NULL,
  target TEXT
) STRICT;

CREATE TABLE IF NOT EXISTS _wasm_artifacts (
  digest TEXT PRIMARY KEY,
  name TEXT UNIQUE,
  abi TEXT NOT NULL CHECK(abi IN ('udf-json-v1', 'vtab-json-v1', 'walnut-component-v1', 'wasi-cli-v2', 'cpython-wasi-v1')),
  source_lang TEXT NOT NULL,
  source_sha256 TEXT NOT NULL,
  source TEXT,
  wasm BLOB NOT NULL,
  precompiled BLOB,
  precompiled_key TEXT,
  fuel_limit INTEGER NOT NULL DEFAULT 50000000,
  memory_bytes INTEGER NOT NULL DEFAULT 33554432,
  schema_hash TEXT,
  created INTEGER NOT NULL DEFAULT (unixepoch())
) STRICT;

CREATE TABLE IF NOT EXISTS _wasm_effects (
  turn INTEGER NOT NULL,
  call_id TEXT NOT NULL,
  seq INTEGER NOT NULL,
  kind TEXT NOT NULL,
  request_hash TEXT NOT NULL,
  request TEXT NOT NULL,
  response TEXT,
  ok INTEGER,
  fuel_used INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (turn, call_id, seq),
  CHECK ((response IS NULL) = (ok IS NULL)),
  CHECK (ok IN (0, 1))
) STRICT;

CREATE TABLE IF NOT EXISTS _wasm_branches (
  id TEXT PRIMARY KEY,
  parent_turn INTEGER NOT NULL,
  session TEXT NOT NULL,
  label TEXT NOT NULL,
  state TEXT NOT NULL CHECK(state IN ('active', 'committed', 'discarded')),
  base_schema_hash TEXT NOT NULL,
  path TEXT,
  diff_summary TEXT,
  created INTEGER NOT NULL DEFAULT (unixepoch()),
  finished INTEGER
) STRICT;

CREATE TABLE IF NOT EXISTS _mcp_oauth (
  server TEXT PRIMARY KEY REFERENCES _mcp_servers ON DELETE CASCADE,
  issuer TEXT NOT NULL,
  auth_url TEXT NOT NULL,
  token_url TEXT NOT NULL,
  client_id TEXT NOT NULL,
  client_secret TEXT,
  scope TEXT,
  access_token TEXT NOT NULL,
  refresh_token TEXT,
  expires_at REAL
) STRICT;

CREATE TABLE IF NOT EXISTS _mcp_servers (
  name TEXT PRIMARY KEY CHECK (name GLOB '[a-z0-9]*' AND name NOT GLOB '*[^a-z0-9_-]*'),
  argv TEXT CHECK (json_type(argv)='array' AND json_array_length(argv)>0),
  url TEXT CHECK (url GLOB 'http://*' OR url GLOB 'https://*'),
  env TEXT NOT NULL DEFAULT '{}' CHECK (json_type(env)='object'),
  headers TEXT NOT NULL DEFAULT '{}' CHECK (json_type(headers)='object'),
  policy TEXT NOT NULL DEFAULT 'ask' CHECK (policy IN ('ask','reads','allow')),
  auto INTEGER NOT NULL DEFAULT 0 CHECK (auto IN (0,1)),
  title TEXT, version TEXT, protocol TEXT, instructions TEXT, error TEXT, refreshed_at REAL,
  CHECK ((argv IS NULL) <> (url IS NULL))
) STRICT;
CREATE TABLE IF NOT EXISTS _mcp_tools (
  server TEXT NOT NULL REFERENCES _mcp_servers ON DELETE CASCADE, name TEXT NOT NULL, title TEXT, description TEXT,
  input_schema TEXT, output_schema TEXT, read_only INTEGER NOT NULL, destructive INTEGER NOT NULL, idempotent INTEGER NOT NULL,
  PRIMARY KEY (server, name)
) STRICT;
CREATE TABLE IF NOT EXISTS _mcp_resources (
  server TEXT NOT NULL REFERENCES _mcp_servers ON DELETE CASCADE, uri TEXT NOT NULL, name TEXT, description TEXT, mime_type TEXT,
  PRIMARY KEY (server, uri)
) STRICT;
CREATE TABLE IF NOT EXISTS _mcp_chats (
  session TEXT NOT NULL, server TEXT NOT NULL REFERENCES _mcp_servers ON DELETE CASCADE, attached INTEGER NOT NULL CHECK (attached IN (0,1)),
  PRIMARY KEY (session, server)
) STRICT;
CREATE TABLE IF NOT EXISTS _mcp_delegates (
  session TEXT NOT NULL, server TEXT NOT NULL REFERENCES _mcp_servers ON DELETE CASCADE, agent TEXT NOT NULL,
  allowed INTEGER NOT NULL CHECK (allowed IN (0,1)), at REAL NOT NULL DEFAULT (unixepoch('subsec')),
  PRIMARY KEY (session, server, agent)
) STRICT;
CREATE TABLE IF NOT EXISTS _mcp_prompts (
  server TEXT NOT NULL REFERENCES _mcp_servers ON DELETE CASCADE, name TEXT NOT NULL, skill TEXT NOT NULL UNIQUE,
  section TEXT NOT NULL, upstream TEXT NOT NULL, imported TEXT NOT NULL, refreshed_at REAL NOT NULL,
  PRIMARY KEY (server, name)
) STRICT;

CREATE TABLE IF NOT EXISTS _tool_times (
    result INTEGER PRIMARY KEY REFERENCES _log(id) ON DELETE CASCADE,
    seconds REAL NOT NULL
) STRICT;

CREATE TABLE IF NOT EXISTS _artifacts (
    id INTEGER PRIMARY KEY,
    session TEXT,
    turn_id INTEGER REFERENCES _log(id),
    name TEXT NOT NULL,
    format TEXT NOT NULL,
    content BLOB NOT NULL,
    digest TEXT NOT NULL,
    source_url TEXT,
    created_at TEXT NOT NULL DEFAULT CURRENT_TIMESTAMP
) STRICT;
CREATE INDEX IF NOT EXISTS _artifacts_turn ON _artifacts (turn_id);
CREATE TABLE IF NOT EXISTS _provenance (
    artifact_id INTEGER REFERENCES _artifacts(id),
    input_id INTEGER REFERENCES _artifacts(id),
    PRIMARY KEY (artifact_id, input_id)
) STRICT;
CREATE TABLE IF NOT EXISTS _inputs (
    table_name TEXT PRIMARY KEY,
    artifact_id INTEGER REFERENCES _artifacts(id),
    headings TEXT NOT NULL
) STRICT;
