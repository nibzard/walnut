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
