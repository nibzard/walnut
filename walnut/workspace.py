import csv
import hashlib
import io
import json
import zipfile

from openpyxl import load_workbook

from .db import ident

LIMIT = 8_000_000
ROWS = 20_000
COLUMNS = 100
SCHEMA = """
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
CREATE TABLE IF NOT EXISTS _wakeups (
    turn_id INTEGER PRIMARY KEY REFERENCES _log(id),
    due_at INTEGER NOT NULL
) STRICT;
"""


class Workspace:
    def __init__(self, store):
        self.store = store
        self.db = store.db
        with store.tx():
            for sql in SCHEMA.split(";")[:-1]:
                self.db.execute(sql)

    def save(self, name, format, content, session=None, turn=None, source_url=None, inputs=()):
        if not name.strip() or len(name) > 200 or len(content) > LIMIT:
            raise ValueError("use a name of 1–200 characters and content of at most 8 MB")
        with self.store.tx():
            artifact = self.db.execute(
                "INSERT INTO _artifacts(session, turn_id, name, format, content, digest, source_url) "
                "VALUES (?, ?, ?, ?, ?, ?, ?)",
                (session, turn, name, format, content, hashlib.sha256(content).hexdigest(), source_url),
            ).lastrowid
            self.db.executemany("INSERT INTO _provenance VALUES (?, ?)", ((artifact, id) for id in set(inputs)))
        return artifact

    def artifacts(self):
        return self.db.execute(
            "SELECT id, name, format, source_url FROM _artifacts ORDER BY id DESC LIMIT 50"
        ).fetchall()

    def provenance(self, artifact):
        return self.db.execute(
            "SELECT a.id, a.name, a.format, a.source_url, a.session, a.turn_id, a.digest, a.created_at, "
            "(SELECT group_concat(input_id) FROM _provenance WHERE artifact_id = a.id) "
            "FROM _artifacts a WHERE a.id = ?", (artifact,),
        ).fetchall()

    def read(self, artifact):
        row = self.db.execute("SELECT content FROM _artifacts WHERE id = ?", (artifact,)).fetchone()
        if row is None:
            raise ValueError(f"unknown artifact {artifact}")
        return row[0]

    def wait(self, turn, due_at):
        self.db.execute("INSERT INTO _wakeups VALUES (?, ?) ON CONFLICT(turn_id) DO UPDATE SET due_at = excluded.due_at",
                        (turn, due_at))

    def sleeping(self, turn, now):
        return self.db.execute("SELECT 1 FROM _wakeups WHERE turn_id = ? AND due_at > ?", (turn, now)).fetchone()

    def awake(self, now):
        return self.db.execute(
            "SELECT l.session, w.turn_id FROM _wakeups w JOIN _log l ON l.id = w.turn_id "
            "WHERE w.due_at <= ? ORDER BY w.due_at, w.turn_id", (now,),
        ).fetchall()

    def finish(self, turn):
        self.db.execute("DELETE FROM _wakeups WHERE turn_id = ?", (turn,))

    def ingest(self, path):
        with path.open("rb") as stream:
            data = stream.read(LIMIT + 1)
        format = path.suffix.lower().lstrip(".")
        if format not in {"csv", "xlsx", "md", "txt", "json"}:
            raise ValueError("use CSV, XLSX, Markdown, plain text, or JSON")
        with self.store.tx():
            artifact = self.save(path.name, format, data)
            tables = [self.load_table(artifact, index, rows) for index, rows in enumerate(sheets(format, data), 1)]
            if tables:
                self.store.install_undo()
        return artifact, tables

    def load_table(self, artifact, index, rows):
        table = f"input_{artifact}_{index}"
        headings = next(rows, ())
        if not 0 < len(headings) <= COLUMNS:
            raise ValueError(f"expected 1–{COLUMNS} columns")
        columns = ", ".join(f"c{i} ANY" for i in range(1, len(headings) + 1))
        self.db.execute(f"CREATE TABLE {ident(table)} ({columns}) STRICT")
        self.db.execute("INSERT INTO _inputs VALUES (?, ?, ?)", (table, artifact, json.dumps([str(h) if h is not None else "" for h in headings])))

        def data():
            for number, row in enumerate(rows, 1):
                if number > ROWS or len(row) > len(headings):
                    raise ValueError(f"sheet exceeds {ROWS} rows or has data beyond its headings")
                yield tuple(value if value is None or isinstance(value, (int, float, str)) else str(value)
                            for value in row) + (None,) * (len(headings) - len(row))

        self.db.executemany(f"INSERT INTO {ident(table)} VALUES ({','.join('?' for _ in headings)})", data())
        return table


def sheets(format, data):
    if format == "csv":
        yield iter(csv.reader(io.StringIO(data.decode("utf-8-sig"), newline="")))
    elif format == "xlsx":
        with zipfile.ZipFile(io.BytesIO(data)) as archive:
            if sum(item.file_size for item in archive.infolist()) > 32_000_000:
                raise ValueError("expanded workbook exceeds 32 MB")
        book = load_workbook(io.BytesIO(data), read_only=True, data_only=True)
        try:
            if len(book.worksheets) > 20:
                raise ValueError("workbook exceeds 20 sheets")
            for sheet in book.worksheets:
                sheet.reset_dimensions()
                if sheet.max_column is not None and sheet.max_column > COLUMNS:
                    raise ValueError(f"sheet exceeds {COLUMNS} columns")
                yield iter(sheet.values)
        finally:
            book.close()
