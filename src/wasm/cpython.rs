use crate::Result;
use crate::store::Query;
use crate::wasm::{MAX_MEMORY, MAX_OUTPUT, configure_deadline, engine, runtime::Kernel, vfs};
use crate::{local, runtime, store};
use deser::Serialize;
use rusqlite::{Connection, OptionalExtension};
use std::{
    cell::RefCell,
    env,
    fs::{self, File},
    io::{BufRead, BufReader, Read, Seek, Write},
    os::fd::{AsRawFd, OwnedFd},
    os::unix::fs::PermissionsExt,
    os::unix::net::{UnixListener, UnixStream},
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        Arc, LazyLock, Mutex,
        atomic::{AtomicBool, AtomicU64, Ordering},
    },
    time::{Duration, Instant, UNIX_EPOCH},
};
use wasmtime::{Linker, Module, Store, StoreLimits, StoreLimitsBuilder, UpdateDeadline};
use wasmtime_wasi::cli::{InputFile, OutputFile};
use wasmtime_wasi::p1::{self, WasiP1Ctx};
use wasmtime_wasi::p2::pipe::MemoryOutputPipe;
use wasmtime_wasi::{FsPerms, I32Exit, WasiCtxBuilder};
use zip::ZipArchive;

const DEFAULT_CPYTHON_URL: &str = "https://github.com/brettcannon/cpython-wasi-build/releases/download/v3.15.2/python-3.15.2-wasi_sdk-33.zip";
const DEFAULT_CPYTHON_SHA256: &str =
    "b8a63559c56760bbdc310dedb74fd69d10bcbafae26b705bea0ad353ad256888";
const MAX_BUNDLE_ENTRY: u64 = 64 << 20;
const MAX_BUNDLE_TOTAL: u64 = 256 << 20;
const DEFAULT_CPYTHON_FUEL: u64 = 5_000_000_000;
const WORKER_BOOT_FUEL: u64 = u64::MAX / 4;
const COMPILEALL_FUEL: u64 = 50_000_000_000;
const DEFAULT_CPYTHON_MEMORY: usize = 134_217_728;
const WORKER_MAX_JOBS: usize = 64;
const RPC_MARKER: &str = "\x1eWALNUT_RPC:";
const READY_MARKER: &str = "\x1eWALNUT_READY";
const DONE_MARKER: &str = "\x1eWALNUT_DONE:";

const WALNUT_PY: &str = r#"import base64, json, math, sys
_SEQ = 0
_RAW_IN = None
_RAW_OUT = None
def _call(kind, **kw):
    global _SEQ
    _SEQ += 1
    payload = {"seq": _SEQ, "kind": kind}
    payload.update(kw)
    out = _RAW_OUT if _RAW_OUT is not None else sys.stdout
    inp = _RAW_IN if _RAW_IN is not None else sys.stdin
    out.write("\x1eWALNUT_RPC:" + json.dumps(payload, separators=(",", ":")) + "\n")
    out.flush()
    line = inp.readline()
    if not line:
        raise RuntimeError("walnut host pipe closed")
    resp = json.loads(line)
    if isinstance(resp, dict) and "__walnut_fatal__" in resp:
        raise RuntimeError(resp["__walnut_fatal__"])
    return resp
def _as_text(resp):
    if isinstance(resp, dict) and "error" in resp:
        return "error: " + str(resp["error"])
    if isinstance(resp, str):
        return resp
    return json.dumps(resp)
class QueryError(RuntimeError):
    pass
def query(sql, params=()):
    if not isinstance(sql, str):
        raise TypeError("query needs one SQL string")
    if isinstance(params, dict):
        items = list(params.items())
    elif isinstance(params, (list, tuple)):
        items = list(enumerate(params))
    else:
        raise TypeError("params must be a list, a tuple, or a dictionary")
    for i, (key, value) in enumerate(items):
        if isinstance(value, bool) or value is None or isinstance(value, str):
            continue
        if isinstance(value, int):
            if not -9223372036854775808 <= value <= 9223372036854775807:
                raise OverflowError("parameter " + repr(key) + " is too large for SQLite")
        elif isinstance(value, float):
            if not math.isfinite(value):
                raise ValueError("parameter " + repr(key) + " is not a finite number")
        elif isinstance(value, (bytes, bytearray)):
            items[i] = (key, {"b": base64.b64encode(bytes(value)).decode("ascii")})
        else:
            raise TypeError("parameter " + repr(key) + ": use int, float, str, bytes, or None")
    resp = _call("sql_query", query=sql, params=dict(items) if isinstance(params, dict) else [item[1] for item in items])
    if isinstance(resp, dict) and set(resp) == {"error"}:
        raise QueryError(resp["error"])
    names = resp["columns"]
    rows = resp["rows"]
    for i, row in enumerate(rows):
        for j, cell in enumerate(row):
            if type(cell) is dict:
                row[j] = base64.b64decode(cell["b"])
        rows[i] = dict(zip(names, row))
    return rows
def sql(query):
    return _as_text(_call("sql_exec", query=query))
def reads(query):
    return _as_text(_call("sql_read", query=query))
def luna(question, text="", **kw):
    return _call("luna_judge", question=question, text=text, **kw)
def outbox(payload, key="", kind="webhook"):
    return _call("outbox_emit", outbox_kind=kind, payload=payload, key=key)
def clock_now():
    return _call("clock_now")
def rand_u64():
    return _call("rand_u64")
def request(operation, arguments=None):
    return {"operation": operation, "arguments": arguments}
def host(operation, arguments=None):
    if arguments is None:
        arguments = {}
    if not isinstance(arguments, dict):
        raise TypeError("expected a dictionary of host arguments")
    if operation == "reads":
        return _as_text(_call("sql_read", query=arguments.get("code", "")))
    if operation == "sql":
        return _as_text(_call("sql_exec", query=arguments.get("code", "")))
    if operation in ("luna", "decide", "choose", "decide_batch"):
        kw = dict(arguments)
        kw["mode"] = operation
        return _as_text(_call("luna_judge", **kw))
    return _as_text(_call("host_call", operation=operation, arguments=arguments))
def read(path, offset=0, size=None):
    args = {"path": path, "offset": offset}
    if size is not None:
        args["size"] = size
    data = host("read_bytes", args)
    if not data.startswith("bytes:"):
        raise ValueError(data)
    return base64.b64decode(data[6:])
def _mcp(operation, arguments):
    resp = _call("host_call", operation=operation, arguments=arguments)
    if isinstance(resp, dict) and set(resp) == {"error"}:
        raise RuntimeError(resp["error"])
    return resp
def mcp(server, tool, arguments=None):
    return _mcp("mcp_call", {"server": server, "tool": tool, "arguments": arguments or {}})
def mcp_read(server, uri):
    return _mcp("mcp_read", {"server": server, "uri": uri})
"#;

const WORKER_PY: &str = r#"import ast, io, json, linecache, math, os, sys, traceback
import walnut
_RAW_IN = sys.stdin
_RAW_OUT = sys.stdout
_RAW_ERR = sys.stderr
walnut._RAW_IN = _RAW_IN
walnut._RAW_OUT = _RAW_OUT
_RW = os.environ.get("WALNUT_RW") == "1"
_BASE_MODULES = set(sys.modules.keys())
class _CappedIO(io.StringIO):
    def __init__(self, limit=256000):
        super().__init__()
        self._limit = limit
        self._bytes = 0
    def write(self, s):
        self._bytes += len(s.encode("utf-8"))
        if self._bytes > self._limit:
            raise ValueError("Python output exceeds 256000 bytes")
        return super().write(s)
def _norm(v, depth=0):
    if depth > 12:
        raise ValueError("Python result exceeds output limits")
    if v is None or isinstance(v, (bool, int, str)):
        return v
    if isinstance(v, float):
        if not math.isfinite(v):
            raise ValueError("expected a finite number")
        return v
    if isinstance(v, (list, tuple)):
        if len(v) > 4000:
            raise ValueError("sequence exceeds 4000 entries")
        return [_norm(x, depth + 1) for x in v]
    if isinstance(v, dict):
        if len(v) > 4000:
            raise ValueError("dictionary exceeds 4000 entries")
        out = {}
        for k, val in v.items():
            if not isinstance(k, str):
                raise TypeError("use string keys")
            out[k] = _norm(val, depth + 1)
        return out
    raise TypeError("use a JSON-compatible final expression")
_RAW_OUT.write("\x1eWALNUT_READY\n")
_RAW_OUT.flush()
while True:
    _line = _RAW_IN.readline()
    if not _line:
        break
    _job = json.loads(_line)
    _src = _job["code"]
    _inp = _job.get("input")
    _out = _CappedIO()
    _err = _CappedIO()
    walnut._SEQ = 0
    linecache.cache["<walnut>"] = (len(_src), None, _src.splitlines(True), "<walnut>")
    _ns = {"__name__": "__main__", "walnut": walnut, "host": walnut.host, "request": walnut.request, "read": walnut.read, "mcp": walnut.mcp, "mcp_read": walnut.mcp_read}
    if _inp is not None:
        _ns["value"] = json.loads(_inp)
    _ok = True
    _encoded = None
    _err_msg = None
    _lazy_lines = set()
    sys.stdin = io.StringIO("")
    sys.stdout = _out
    sys.stderr = _err
    try:
        if os.path.isdir("/workspace/.pylib"):
            _imp = sys.modules.get("importlib")
            if _imp is not None:
                _imp.invalidate_caches()
        if _RW:
            os.chdir("/workspace")
        _tree = ast.parse(_src, "<walnut>", "exec")
        _lazy = {t.id for n in ast.walk(_tree) for t in (*getattr(n, "targets", []), getattr(n, "target", None)) if isinstance(getattr(n, "value", None), ast.Call) and isinstance(n.value.func, ast.Name) and n.value.func.id == "request" and isinstance(t, ast.Name)}
        _lazy_lines = {n.lineno for n in ast.walk(_tree) if isinstance(n, ast.Name) and n.id in _lazy}
        _val = None
        _has_expr = False
        if _tree.body and isinstance(_tree.body[-1], ast.Expr):
            _last = _tree.body.pop()
            if _tree.body:
                exec(compile(_tree, "<walnut>", "exec"), _ns)
            _val = eval(compile(ast.Expression(_last.value), "<walnut>", "eval"), _ns)
            _has_expr = _val is not None
        else:
            exec(compile(_tree, "<walnut>", "exec"), _ns)
        if _has_expr:
            _encoded = json.dumps(_norm(_val), ensure_ascii=False, separators=(",", ":"))
            if len(_encoded.encode("utf-8")) > 256000:
                raise ValueError("Python result exceeds output limits")
    except SystemExit as _se:
        if _se.code is not None and _se.code != 0:
            _ok = False
            _err_msg = "Python exited with code " + str(_se.code)
    except Exception as _fault:
        _ok = False
        _num = getattr(_fault, "lineno", None) if isinstance(_fault, SyntaxError) else None
        if _num is None:
            for _frame, _at in traceback.walk_tb(_fault.__traceback__):
                if _frame.f_code.co_filename == "<walnut>":
                    _num = _at
            _frame = None
        _bad = linecache.getline("<walnut>", _num).strip() if _num else ""
        _err_msg = (f"line {_num}: {_bad[:320]}\n" if _num else "") + type(_fault).__name__ + ": " + str(_fault)[:1000]
        if not isinstance(_fault, SyntaxError) and ("request(" in _bad or _num in _lazy_lines):
            _err_msg += "\nrequest() returns a descriptor. Make it the final expression, or use host()."
    finally:
        sys.stdin = _RAW_IN
        sys.stdout = _RAW_OUT
        sys.stderr = _RAW_ERR
        for _k in list(sys.modules.keys()):
            if _k not in _BASE_MODULES:
                sys.modules.pop(_k, None)
        _ns.clear()
        if _RW:
            try:
                os.chdir("/workspace")
            except OSError:
                pass
    _resp = {"ok": _ok, "stdout": _out.getvalue(), "stderr": _err.getvalue(), "result": _encoded, "error": _err_msg}
    _RAW_OUT.write("\x1eWALNUT_DONE:" + json.dumps(_resp, ensure_ascii=False, separators=(",", ":")) + "\n")
    _RAW_OUT.flush()
"#;

const SQLITE3_PY: &str = r#"import base64 as _base64
import datetime as _datetime
import math as _math
import os as _os
import re as _re
import warnings as _warnings
import walnut as _walnut

apilevel = "2.0"
paramstyle = "qmark"
threadsafety = 1
version = "Walnut sqlite3 1.0"
version_info = (1, 0)
sqlite_version = _os.environ.get("WALNUT_SQLITE_VERSION", "")
sqlite_version_info = tuple(int(_part) for _part in sqlite_version.split(".") if _part.isdigit())
PARSE_DECLTYPES = 1
PARSE_COLNAMES = 2


class Warning(Exception):
    pass


class Error(Exception):
    pass


class InterfaceError(Error):
    pass


class DatabaseError(Error):
    pass


class DataError(DatabaseError):
    pass


class OperationalError(DatabaseError):
    pass


class IntegrityError(DatabaseError):
    pass


class InternalError(DatabaseError):
    pass


class ProgrammingError(DatabaseError):
    pass


class NotSupportedError(DatabaseError):
    pass


_CLASSES = {
    "ProgrammingError": ProgrammingError,
    "IntegrityError": IntegrityError,
    "OperationalError": OperationalError,
}
_CONSTRAINT = _re.compile(r"constraint failed|PRIMARY KEY must be unique")
_TX = _re.compile(r"\s*(?:BEGIN|COMMIT|END)(?:\s+(?:TRANSACTION|WORK))?(?:\s+[A-Za-z_][A-Za-z0-9_]*)?\s*$", _re.I)
_ROLLBACK = _re.compile(r"\s*ROLLBACK\b", _re.I)
_WORDS = {"create": 4, "trigger": 6, "temp": 5, "temporary": 5, "end": 7, "explain": 3}
_STEPS = ((1, 0, 2, 3, 4, 2, 2, 2), (1, 1, 2, 3, 4, 2, 2, 2), (1, 2, 2, 2, 2, 2, 2, 2), (1, 3, 3, 2, 4, 2, 2, 2), (1, 4, 2, 2, 2, 4, 5, 2), (6, 5, 5, 5, 5, 5, 5, 5), (6, 6, 5, 5, 5, 5, 5, 7), (1, 7, 5, 5, 5, 5, 5, 5))


def _statements(script):
    parts = []
    state = 0
    start = 0
    seen = False
    i = 0
    n = len(script)
    while i < n:
        c = script[i]
        end = -1
        if c == ";":
            token = 0
        elif c.isspace():
            token = 1
        elif script.startswith("--", i):
            token = 1
            end = script.find("\n", i)
        elif script.startswith("/*", i):
            token = 1
            end = script.find("*/", i + 2)
            end = end + 2 if end >= 0 else -1
        elif c in "'\"`[":
            token = 2
            end = script.find("]" if c == "[" else c, i + 1)
            end = end + 1 if end >= 0 else -1
        elif c.isalnum() or c in "_$" or ord(c) > 127:
            end = i + 1
            while end < n and (script[end].isalnum() or script[end] in "_$" or ord(script[end]) > 127):
                end += 1
            word = script[i:end].lower()
            token = _WORDS.get(word, 2)
        else:
            token = 2
        state = _STEPS[state][token]
        i = end if end >= 0 else i + 1
        if token > 1:
            seen = True
        if token == 0 and state == 1:
            if seen:
                parts.append(script[start:i - 1])
            start = i
            seen = False
    if seen:
        parts.append(script[start:])
    return parts


_INT_MIN = -(1 << 63)
_INT_MAX = (1 << 63) - 1
adapters = {}
converters = {}


def register_adapter(type_, adapter, *, adapter_origin=None):
    if not isinstance(type_, type) or not callable(adapter):
        raise TypeError("register_adapter takes a type and a callable")
    adapters[type_] = adapter


def register_converter(unicodename, converter):
    converters[unicodename.lower()] = converter


adapters[_datetime.date] = lambda value: value.isoformat()
adapters[_datetime.datetime] = lambda value: value.isoformat(" ")


def _encode(value, place):
    if value is None or isinstance(value, str):
        return value
    if isinstance(value, bool):
        return int(value)
    if isinstance(value, int):
        if not _INT_MIN <= value <= _INT_MAX:
            raise OverflowError("Python int too large to convert to SQLite INTEGER")
        return value
    if isinstance(value, float):
        return value if _math.isfinite(value) else None
    if isinstance(value, (bytes, bytearray, memoryview)):
        return {"$blob": _base64.b64encode(bytes(value)).decode("ascii")}
    adapter = adapters.get(type(value))
    if adapter is not None:
        adapted = adapter(value)
        if isinstance(adapted, (type(None), int, float, str, bytes, bytearray, memoryview)):
            return _encode(adapted, place)
        raise ProgrammingError(
            f"Error binding parameter {place}: the adapter of {type(value).__name__} returned "
            f"{type(adapted).__name__}, which SQLite cannot bind"
        )
    raise ProgrammingError(
        f"Error binding parameter {place}: type '{type(value).__name__}' is not supported. "
        "Bind None, int, float, str or bytes, or use json.dumps(value)"
    )


def _bind(parameters):
    if isinstance(parameters, dict):
        bound = {}
        for key, value in parameters.items():
            if not isinstance(key, str):
                raise TypeError("binding names must be strings")
            bound[key] = _encode(value, key)
        return bound
    if isinstance(parameters, (list, tuple)):
        return [_encode(value, index + 1) for index, value in enumerate(parameters)]
    raise ProgrammingError(
        f"parameters are of unsupported type '{type(parameters).__name__}' (expected list, tuple or dict)"
    )


def _exchange(arguments):
    try:
        response = _walnut._call("db_query", arguments=arguments)
    except RuntimeError as error:
        raise OperationalError(str(error)) from None
    if "error" in response:
        raise _CLASSES.get(response.get("class"), OperationalError)(response["error"])
    return response


def _convert(value, text_factory):
    if isinstance(value, dict):
        if "$blob" in value:
            return _base64.b64decode(value["$blob"])
        return _math.inf * value.get("$inf", 0)
    if type(value) is str and text_factory is not str:
        return text_factory(value, "utf-8") if text_factory is bytes else text_factory(value)
    return value


class Row:
    def __init__(self, cursor, row):
        self.description = cursor.description
        self._names = tuple(item[0] for item in self.description)
        self._row = tuple(row)

    def __len__(self):
        return len(self._row)

    def __getitem__(self, key):
        if isinstance(key, (int, slice)):
            return self._row[key]
        try:
            index = self._names.index(key)
        except ValueError:
            raise IndexError("No item with that key") from None
        return self._row[index]

    def keys(self):
        return list(self._names)

    def __iter__(self):
        return iter(self._row)

    def __repr__(self):
        return f"<Row {tuple(self._row)!r}>"


class Cursor:
    def __init__(self, connection):
        if not isinstance(connection, Connection):
            raise TypeError(f"Cursor() argument 1 must be sqlite3.Connection, not {type(connection).__name__}")
        self.connection = connection
        self.arraysize = 1
        self.description = None
        self.lastrowid = None
        self.row_factory = None
        self.rowcount = -1
        self._rows = ()
        self._pos = 0
        self._closed = False

    def _load(self, response):
        if self._closed:
            raise ProgrammingError("Cannot operate on a closed cursor.")
        columns = response["columns"]
        self.description = [(name, None, None, None, None, None, None) for name in columns] or None
        self.lastrowid = response["lastrowid"]
        self.rowcount = response["rowcount"]
        self._rows = response["rows"]
        self._pos = 0
        self.connection._changes += max(self.rowcount, 0)
        for table in response["warnings"]:
            _warnings.warn(f"the change of {table} has no undo")

    def execute(self, sql, parameters=()):
        if not isinstance(sql, str):
            raise TypeError(f"execute() argument 1 must be str, not {type(sql).__name__}")
        if not sql.strip():
            self.description = None
            self.rowcount = -1
            self._rows = ()
            self._pos = 0
            return self
        self._load(_exchange({"sql": sql, "params": [_bind(parameters)], "many": False}))
        return self

    def executemany(self, sql, seq_of_parameters):
        if self._closed:
            raise ProgrammingError("Cannot operate on a closed cursor.")
        if not isinstance(sql, str):
            raise TypeError(f"executemany() argument 1 must be str, not {type(sql).__name__}")
        rows = [_bind(parameters) for parameters in seq_of_parameters]
        if not rows:
            self.description = None
            self.rowcount = 0
            self._rows = ()
            self._pos = 0
            return self
        self._load(_exchange({"sql": sql, "params": rows, "many": True}))
        return self

    def _make(self, row):
        text_factory = self.connection.text_factory
        row = [_convert(value, text_factory) for value in row]
        row_factory = self.row_factory or self.connection.row_factory
        if row_factory is None:
            return tuple(row)
        return row_factory(self, tuple(row))

    def fetchone(self):
        if self._pos >= len(self._rows):
            return None
        row = self._rows[self._pos]
        self._pos += 1
        return self._make(row)

    def fetchmany(self, size=None):
        if size is None:
            size = self.arraysize
        if size < 0:
            raise ProgrammingError("size must be nonnegative")
        rows = []
        while len(rows) < size:
            row = self.fetchone()
            if row is None:
                break
            rows.append(row)
        return rows

    def fetchall(self):
        return list(self)

    def __iter__(self):
        return self

    def __next__(self):
        row = self.fetchone()
        if row is None:
            raise StopIteration
        return row

    def close(self):
        self._closed = True
        self.description = None
        self._rows = ()
        self._pos = 0

    def setinputsizes(self, sizes):
        pass

    def setoutputsize(self, size, column=None):
        pass

    def __enter__(self):
        return self

    def __exit__(self, *args):
        self.close()
        return False


class Connection:
    def __init__(self, database="workspace", *args, **kwargs):
        if str(database).lower() not in ("workspace", ":workspace:", "walnut"):
            raise NotSupportedError(
                f"connect() opens only the workspace of Walnut. It does not open {database!r}. "
                "Keep temporary data in a table of the workspace"
            )
        if kwargs.get("detect_types"):
            raise NotSupportedError("detect_types is not available. Values come back in the class that SQLite holds")
        self.row_factory = None
        self.text_factory = str
        self.isolation_level = None
        self._changes = 0

    def cursor(self, factory=None):
        return (factory or Cursor)(self)

    def execute(self, sql, parameters=()):
        return self.cursor().execute(sql, parameters)

    def executemany(self, sql, seq_of_parameters):
        return self.cursor().executemany(sql, seq_of_parameters)

    def executescript(self, sql_script):
        if not isinstance(sql_script, str):
            raise TypeError(f"executescript() argument must be str, not {type(sql_script).__name__}")
        parts = [part for part in _statements(sql_script) if not _TX.match(part)]
        if any(_ROLLBACK.match(part) for part in parts):
            raise OperationalError("cannot roll back. Walnut commits each effect as one transaction")
        if not parts:
            return self.cursor()
        script = ";\n".join(parts)
        text = _walnut.sql(script)
        if text.startswith("error: "):
            error = text[7:]
            if _CONSTRAINT.search(error):
                raise IntegrityError(error)
            raise OperationalError(error)
        return self.cursor()

    def commit(self):
        pass

    def rollback(self):
        raise OperationalError(
            "cannot roll back. Walnut commits each statement when it runs. "
            "Use executescript(sql) for statements that must succeed together"
        )

    def close(self):
        pass

    @property
    def in_transaction(self):
        return False

    @property
    def total_changes(self):
        return self._changes

    def __enter__(self):
        return self

    def __exit__(self, *args):
        return False

    def create_function(self, *args, **kwargs):
        raise NotSupportedError("create_function is not available. Put the logic in Python")

    def create_aggregate(self, *args, **kwargs):
        raise NotSupportedError("create_aggregate is not available. Put the logic in Python")

    def create_collation(self, *args, **kwargs):
        raise NotSupportedError("create_collation is not available")

    def create_window_function(self, *args, **kwargs):
        raise NotSupportedError("create_window_function is not available")

    def backup(self, *args, **kwargs):
        raise NotSupportedError("backup is not available")

    def load_extension(self, *args, **kwargs):
        raise NotSupportedError("load_extension is not available")

    def iterdump(self):
        raise NotSupportedError("iterdump is not available")

    def serialize(self, *args, **kwargs):
        raise NotSupportedError("serialize is not available")

    def setlimit(self, *args, **kwargs):
        raise NotSupportedError("setlimit is not available")


def connect(database="workspace", *args, **kwargs):
    factory = kwargs.pop("factory", None) or Connection
    return factory(database, *args, **kwargs)


__all__ = [
    "adapters",
    "apilevel",
    "connect",
    "Connection",
    "converters",
    "Cursor",
    "DataError",
    "DatabaseError",
    "Error",
    "IntegrityError",
    "InterfaceError",
    "InternalError",
    "NotSupportedError",
    "OperationalError",
    "paramstyle",
    "PARSE_COLNAMES",
    "PARSE_DECLTYPES",
    "ProgrammingError",
    "register_adapter",
    "register_converter",
    "Row",
    "sqlite_version",
    "sqlite_version_info",
    "threadsafety",
    "version",
    "version_info",
    "Warning",
]
"#;

const SQLITE3_DBAPI2_PY: &str = r#"from sqlite3 import *
"#;

static CPYTHON_CACHE: LazyLock<Mutex<Option<(String, Module)>>> = LazyLock::new(Default::default);
static WORKSPACE_POOL: LazyLock<Mutex<Option<WarmWorker>>> = LazyLock::new(Default::default);
static REPLAY_POOL: LazyLock<Mutex<Option<WarmWorker>>> = LazyLock::new(Default::default);

struct CpythonState {
    limits: StoreLimits,
    wasi: WasiP1Ctx,
}

pub struct CpythonOutcome {
    pub stdout: String,
    pub result_json: Option<String>,
}

fn cache_dir() -> Result<PathBuf> {
    let home = env::home_dir().ok_or("missing home directory")?;
    Ok(home.join(".cache").join("walnut").join("cpython-wasi"))
}

fn bundle_valid(dir: &Path) -> bool {
    dir.join("python.wasm").is_file() && dir.join("lib").is_dir()
}

fn find_bundle(db: &Connection) -> Result<Option<PathBuf>> {
    if let Ok(val) = env::var("WALNUT_CPYTHON_WASM") {
        let p = PathBuf::from(&val);
        if p.is_file() && p.parent().is_some_and(bundle_valid) {
            return Ok(p.parent().map(Path::to_path_buf));
        }
        if bundle_valid(&p) {
            return Ok(Some(p));
        }
    }
    let cfg_dir: Option<String> = db
        .scalar("SELECT v FROM _config WHERE k='cpython_wasm_dir'", [])
        .optional()?;
    if let Some(dir) = cfg_dir {
        let p = PathBuf::from(dir);
        if bundle_valid(&p) {
            return Ok(Some(p));
        }
    }
    let default_dir = cache_dir()?;
    if bundle_valid(&default_dir) {
        return Ok(Some(default_dir));
    }
    Ok(None)
}

fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<()> {
    fs::create_dir_all(dst)?;
    for entry in fs::read_dir(src)? {
        let entry = entry?;
        let ty = entry.file_type()?;
        let target = dst.join(entry.file_name());
        if ty.is_dir() {
            copy_dir_recursive(&entry.path(), &target)?;
        } else if ty.is_file() {
            fs::copy(entry.path(), &target)?;
        }
    }
    Ok(())
}

fn extract_zip_bundle(reader: impl Read + Seek, dst: &Path) -> Result<()> {
    let mut archive = ZipArchive::new(reader)?;
    let mut total = 0u64;
    for i in 0..archive.len() {
        let mut entry = archive.by_index(i)?;
        let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
            continue;
        };
        let out_path = dst.join(&rel);
        if entry.is_dir() {
            fs::create_dir_all(&out_path)?;
        } else {
            if let Some(parent) = out_path.parent() {
                fs::create_dir_all(parent)?;
            }
            let mut out = fs::File::create(&out_path)?;
            let copied = std::io::copy(&mut entry.by_ref().take(MAX_BUNDLE_ENTRY + 1), &mut out)?;
            if copied > MAX_BUNDLE_ENTRY {
                return Err(format!("archive entry {} exceeds 64 MiB", rel.display()).into());
            }
            total += copied;
            if total > MAX_BUNDLE_TOTAL {
                return Err("extracted archive exceeds 256 MiB".into());
            }
        }
    }
    if !bundle_valid(dst) {
        return Err("extracted archive is missing python.wasm and lib/".into());
    }
    Ok(())
}

fn meta_fingerprint(wasm_path: &Path) -> Result<String> {
    let meta = fs::metadata(wasm_path)?;
    let mtime = meta
        .modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0);
    Ok(format!(
        "{}\0{}\0{}",
        crate::wasm::host_precompile_key(),
        meta.len(),
        mtime
    ))
}

fn replace_file(path: &Path, data: &[u8]) -> Result<()> {
    let mut file = tempfile::Builder::new()
        .prefix(".python-")
        .permissions(PermissionsExt::from_mode(0o666))
        .tempfile_in(path.parent().ok_or("the file has no folder")?)?;
    file.write_all(data)?;
    file.persist(path)?;
    Ok(())
}

fn precompile_bundle(dir: &Path) -> Result<(String, Module)> {
    let wasm_path = dir.join("python.wasm");
    let fp = meta_fingerprint(&wasm_path)?;
    let cwasm_path = dir.join("python.cwasm");
    let meta_path = dir.join("python.cwasm.meta");
    if cwasm_path.is_file()
        && meta_path.is_file()
        && fs::read_to_string(&meta_path).ok().as_deref() == Some(fp.as_str())
        && let Ok(module) = unsafe { Module::deserialize_file(engine(), &cwasm_path) }
    {
        return Ok((fp, module));
    }
    let wasm_bytes = fs::read(&wasm_path)?;
    let compiled = engine()
        .precompile_module(&wasm_bytes)
        .map_err(|e| format!("CPython WASI precompile failed: {e:#}"))?;
    replace_file(&cwasm_path, &compiled)?;
    replace_file(&meta_path, fp.as_bytes())?;
    let module = unsafe { Module::deserialize(engine(), &compiled) }
        .map_err(|e| format!("CPython WASI load failed: {e:#}"))?;
    Ok((fp, module))
}

fn cpython_store(
    wasi: WasiP1Ctx,
    mem_limit: usize,
    fuel: u64,
) -> Result<(Linker<CpythonState>, Store<CpythonState>)> {
    let mut linker: Linker<CpythonState> = Linker::new(engine());
    p1::add_to_linker_sync(&mut linker, |s| &mut s.wasi)?;
    let state = CpythonState {
        limits: StoreLimitsBuilder::new()
            .memory_size(mem_limit)
            .table_elements(16384)
            .instances(2)
            .build(),
        wasi,
    };
    let mut store = Store::new(engine(), state);
    store.limiter(|s| &mut s.limits);
    store.set_fuel(fuel)?;
    Ok((linker, store))
}

fn precompile_stdlib(dir: &Path, module: &Module) -> Result<()> {
    let marker = dir.join("lib").join(".pyc_ready");
    if marker.is_file() {
        return Ok(());
    }
    let stdout_pipe = MemoryOutputPipe::new(64_000);
    let stderr_pipe = MemoryOutputPipe::new(64_000);
    let mut wasi_builder = WasiCtxBuilder::new();
    wasi_builder
        .stdout(stdout_pipe)
        .stderr(stderr_pipe)
        .args(&["python", "-m", "compileall", "-q", "/lib"])
        .env("PYTHONHOME", "/")
        .preopened_dir(dir.join("lib"), "/lib", FsPerms::ReadWrite)?;
    let (linker, mut store) = cpython_store(
        wasi_builder.build_p1(),
        DEFAULT_CPYTHON_MEMORY,
        COMPILEALL_FUEL,
    )?;
    configure_deadline(&mut store, Duration::from_secs(120));
    let instance = linker.instantiate(&mut store, module)?;
    let start = instance.get_typed_func::<(), ()>(&mut store, "_start")?;
    let res = start.call(&mut store, ());
    if let Err(err) = res
        && !matches!(err.downcast_ref::<I32Exit>(), Some(I32Exit(0)))
    {
        return Err(format!("CPython stdlib compileall failed: {err}").into());
    }
    fs::write(marker, b"1")?;
    Ok(())
}

fn load_cpython_module(dir: &Path) -> Result<Module> {
    let wasm_path = dir.join("python.wasm");
    let fp = meta_fingerprint(&wasm_path)?;
    let cache_key = format!("{}\0{fp}", wasm_path.display());
    {
        let guard = store::lock(&CPYTHON_CACHE);
        if let Some((cached_key, module)) = guard.as_ref()
            && *cached_key == cache_key
        {
            return Ok(module.clone());
        }
    }
    let (_, module) = precompile_bundle(dir)?;
    let _ = precompile_stdlib(dir, &module);
    *store::lock(&CPYTHON_CACHE) = Some((cache_key, module.clone()));
    Ok(module)
}

fn finalize_bundle(target: &Path) -> Result<String> {
    let (_, module) = precompile_bundle(target)?;
    precompile_stdlib(target, &module)?;
    Ok(crate::sha256(fs::read(target.join("python.wasm"))?))
}

fn install_bundle(fill: impl FnOnce(&Path) -> Result<()>) -> Result<(PathBuf, String)> {
    let target = cache_dir()?;
    let parent = target
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    fs::create_dir_all(parent)?;
    let holder = tempfile::Builder::new()
        .prefix(".cpython-wasi-")
        .tempdir_in(parent)?;
    let stage = holder.path().join("stage");
    fs::create_dir(&stage)?;
    fill(&stage)?;
    let sha = finalize_bundle(&stage)?;
    if let Ok(sock) = daemon_sock_path() {
        stop_daemon(&sock);
    }
    let old = holder.path().join("old");
    if target.exists() {
        fs::rename(&target, &old)?;
    }
    if let Err(error) = fs::rename(&stage, &target) {
        if old.exists() {
            let _ = fs::rename(&old, &target);
        }
        return Err(error.into());
    }
    drop(holder);
    Ok((target, sha))
}

fn check_digest(bytes: &[u8], expected: Option<&str>) -> Result<()> {
    let Some(expected) = expected else {
        return Ok(());
    };
    let actual = crate::sha256(bytes);
    if !actual.eq_ignore_ascii_case(expected) {
        return Err(format!(
            "CPython archive sha256 {actual} does not match the expected {expected}"
        )
        .into());
    }
    Ok(())
}

fn install_from_url(url: Option<&str>, sha256: Option<&str>) -> Result<(PathBuf, String)> {
    let dl_url = url.unwrap_or(DEFAULT_CPYTHON_URL);
    let expected = sha256.or(url.is_none().then_some(DEFAULT_CPYTHON_SHA256));
    let mut response = crate::tls::download(120)?
        .get(dl_url)
        .call()
        .map_err(|e| format!("CPython WASI download failed: {e}"))?;
    if response.status() != 200 {
        return Err(format!(
            "CPython WASI download failed: HTTP {} from {dl_url}",
            response.status()
        )
        .into());
    }
    let mut bytes = Vec::new();
    response
        .body_mut()
        .as_reader()
        .take(128 << 20)
        .read_to_end(&mut bytes)?;
    check_digest(&bytes, expected)?;
    install_bundle(|stage| extract_zip_bundle(std::io::Cursor::new(&bytes), stage))
}

fn ensure_bundle(db: &Connection, session: &str) -> Result<PathBuf> {
    if let Some(dir) = find_bundle(db)? {
        return Ok(dir);
    }
    if store::cfg(db, "cpython_auto_install", 1)? == 0 {
        return Err(
            "CPython-WASI is not installed; run `walnut wasm install-cpython` or set WALNUT_CPYTHON_WASM"
                .into(),
        );
    }
    runtime::say(session, "  installing CPython-WASI runtime (one-time)...");
    let (dir, _) = install_from_url(None, None)?;
    Ok(dir)
}

pub fn install_cli(args: &[String]) -> Result<()> {
    let mut src_path: Option<String> = None;
    let mut url: Option<String> = None;
    let mut sha256: Option<String> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--path" if i + 1 < args.len() => {
                src_path = Some(args[i + 1].clone());
                i += 2;
            }
            "--url" if i + 1 < args.len() => {
                url = Some(args[i + 1].clone());
                i += 2;
            }
            "--sha256"
                if i + 1 < args.len()
                    && args[i + 1].len() == 64
                    && args[i + 1].bytes().all(|b| b.is_ascii_hexdigit()) =>
            {
                sha256 = Some(args[i + 1].clone());
                i += 2;
            }
            _ => return Err(INSTALL_CPYTHON_USAGE.into()),
        }
    }
    let (target, sha) = if let Some(path_str) = src_path {
        let p = Path::new(&path_str);
        if p.is_file() {
            let bytes = fs::read(p)?;
            check_digest(&bytes, sha256.as_deref())?;
            install_bundle(|stage| extract_zip_bundle(std::io::Cursor::new(&bytes), stage))?
        } else if sha256.is_some() {
            return Err("--sha256 needs a .zip file or a URL".into());
        } else if bundle_valid(p) {
            install_bundle(|stage| {
                fs::copy(p.join("python.wasm"), stage.join("python.wasm"))?;
                copy_dir_recursive(&p.join("lib"), &stage.join("lib"))
            })?
        } else {
            return Err("expected a .zip file or directory with python.wasm and lib/".into());
        }
    } else {
        install_from_url(url.as_deref(), sha256.as_deref())?
    };
    println!(
        "installed CPython-WASI at {} (sha256 {sha:.12})",
        target.display()
    );
    Ok(())
}

pub fn install_pkg_cli(db: &mut Connection, args: &[String]) -> Result<()> {
    if args.is_empty() {
        return Err(INSTALL_PKG_USAGE.into());
    }
    let tx = db.immediate()?;
    let (installed, total_bytes) = crate::undo::track(&tx, 0, &crate::undo::FS, |tx| {
        let mut installed = 0usize;
        let mut total_bytes = 0usize;
        for arg in args {
            let file = fs::File::open(arg)?;
            let mut archive = ZipArchive::new(file)?;
            for i in 0..archive.len() {
                let mut entry = archive.by_index(i)?;
                if entry.is_dir() {
                    continue;
                }
                let Some(rel) = entry.enclosed_name().map(|p| p.to_path_buf()) else {
                    continue;
                };
                let rel_s = rel.to_string_lossy().replace('\\', "/");
                if rel_s.split('/').any(|s| {
                    s.ends_with(".dist-info") || s.ends_with(".egg-info") || s == "__pycache__"
                }) {
                    continue;
                }
                let lower = rel_s.to_ascii_lowercase();
                if [".so", ".pyd", ".dylib", ".dll"]
                    .iter()
                    .any(|ext| lower.ends_with(ext))
                    || lower.contains(".so.")
                {
                    return Err(format!(
                        "native extension binary is not permitted in WASI sandbox: {rel_s}"
                    )
                    .into());
                }
                let mut data = Vec::new();
                let remaining = 32 * 1024 * 1024 - total_bytes;
                entry
                    .by_ref()
                    .take(remaining as u64 + 1)
                    .read_to_end(&mut data)?;
                total_bytes += data.len();
                if data.len() > remaining {
                    return Err("pure-Python package install exceeds 32 MiB limit".into());
                }
                let vpath = format!("/.pylib/{rel_s}");
                vfs::write_bytes(tx, &vpath, &data)?;
                installed += 1;
            }
        }
        Ok((installed, total_bytes))
    })?;
    tx.commit()?;
    println!("installed {installed} files ({total_bytes} bytes) under /workspace/.pylib");
    Ok(())
}

fn os_pipe() -> Result<(File, File)> {
    let (reader, writer) = std::io::pipe()?;
    Ok((
        File::from(OwnedFd::from(reader)),
        File::from(OwnedFd::from(writer)),
    ))
}

#[derive(deser::Deserialize)]
struct WorkerDone {
    ok: bool,
    stdout: String,
    stderr: String,
    result: Option<String>,
    error: Option<String>,
}

#[derive(Serialize)]
struct WorkerJob<'a> {
    code: &'a str,
    input: Option<&'a str>,
}

struct WorkerCtrl {
    deadline: Mutex<Option<Instant>>,
    cause: Mutex<Option<&'static str>>,
    fuel_budget: AtomicU64,
    reset_fuel: AtomicBool,
    start_fuel: AtomicU64,
    last_spent: AtomicU64,
    stop: AtomicBool,
    #[cfg(feature = "benchmark")]
    bench_mem_bytes: std::sync::atomic::AtomicUsize,
    #[cfg(feature = "benchmark")]
    bench_fuel_end: AtomicU64,
}

struct WarmWorker {
    bundle: PathBuf,
    mem_limit: usize,
    rw_workspace: bool,
    workspace: tempfile::TempDir,
    _prelude: tempfile::TempDir,
    reader: BufReader<File>,
    writer: Option<File>,
    stderr_pipe: MemoryOutputPipe,
    ctrl: Arc<WorkerCtrl>,
    handle: Option<std::thread::JoinHandle<wasmtime::Result<()>>>,
    jobs: usize,
}

impl Drop for WarmWorker {
    fn drop(&mut self) {
        self.ctrl.stop.store(true, Ordering::Release);
        *store::lock(&self.ctrl.deadline) = Some(Instant::now());
        drop(self.writer.take());
        engine().increment_epoch();
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}

impl WarmWorker {
    fn spawn(bundle: &Path, module: &Module, mem_limit: usize, rw_workspace: bool) -> Result<Self> {
        let prelude = tempfile::TempDir::new()?;
        fs::write(prelude.path().join("walnut.py"), WALNUT_PY)?;
        fs::write(prelude.path().join("_run.py"), WORKER_PY)?;
        let package = prelude.path().join("sqlite3");
        fs::create_dir_all(&package)?;
        fs::write(package.join("__init__.py"), SQLITE3_PY)?;
        fs::write(package.join("dbapi2.py"), SQLITE3_DBAPI2_PY)?;
        let workspace = tempfile::TempDir::new()?;
        let (host_read, guest_write) = os_pipe()?;
        let (guest_read, host_write) = os_pipe()?;
        let stderr_pipe = MemoryOutputPipe::new(64_000);
        let ws_perms = if rw_workspace {
            FsPerms::ReadWrite
        } else {
            FsPerms::ReadOnly
        };
        let mut wasi_builder = WasiCtxBuilder::new();
        wasi_builder
            .stdin(InputFile::new(guest_read))
            .stdout(OutputFile::new(guest_write))
            .stderr(stderr_pipe.clone())
            .args(&["python", "/walnut_prelude/_run.py"])
            .envs(&[
                ("PYTHONHOME", "/"),
                ("PYTHONPATH", "/walnut_prelude:/workspace/.pylib"),
                ("HOME", "/workspace"),
                ("PYTHONNOUSERSITE", "1"),
                ("WALNUT_RW", if rw_workspace { "1" } else { "0" }),
                ("WALNUT_SQLITE_VERSION", rusqlite::version()),
            ])
            .preopened_dir(bundle.join("lib"), "/lib", FsPerms::ReadOnly)?
            .preopened_dir(prelude.path(), "/walnut_prelude", FsPerms::ReadOnly)?
            .preopened_dir(workspace.path(), "/workspace", ws_perms)?
            .preopened_dir(workspace.path(), ".", ws_perms)?;
        let (linker, mut store) =
            cpython_store(wasi_builder.build_p1(), mem_limit, WORKER_BOOT_FUEL)?;
        store.set_epoch_deadline(1);
        let ctrl = Arc::new(WorkerCtrl {
            deadline: Mutex::new(Some(Instant::now() + Duration::from_secs(30))),
            cause: Mutex::new(None),
            fuel_budget: AtomicU64::new(WORKER_BOOT_FUEL),
            reset_fuel: AtomicBool::new(false),
            start_fuel: AtomicU64::new(WORKER_BOOT_FUEL),
            last_spent: AtomicU64::new(0),
            stop: AtomicBool::new(false),
            #[cfg(feature = "benchmark")]
            bench_mem_bytes: std::sync::atomic::AtomicUsize::new(0),
            #[cfg(feature = "benchmark")]
            bench_fuel_end: AtomicU64::new(WORKER_BOOT_FUEL),
        });
        let ctrl_cb = Arc::clone(&ctrl);
        store.epoch_deadline_callback(move |cx| {
            let stopped = |why: &'static str| {
                *store::lock(&ctrl_cb.cause) = Some(why);
                wasmtime::Error::msg(why)
            };
            if ctrl_cb.stop.load(Ordering::Acquire) {
                return Err(stopped("worker stopped"));
            }
            let cur_dl = *store::lock(&ctrl_cb.deadline);
            use wasmtime::AsContext;
            if let Ok(rem) = cx.as_context().get_fuel() {
                if ctrl_cb.reset_fuel.swap(false, Ordering::AcqRel) {
                    ctrl_cb.start_fuel.store(rem, Ordering::Release);
                    ctrl_cb.last_spent.store(0, Ordering::Release);
                } else if cur_dl.is_some() {
                    let spent = ctrl_cb
                        .start_fuel
                        .load(Ordering::Acquire)
                        .saturating_sub(rem);
                    ctrl_cb.last_spent.store(spent, Ordering::Release);
                    if spent >= ctrl_cb.fuel_budget.load(Ordering::Acquire) {
                        return Err(stopped("out of fuel"));
                    }
                }
            }
            if cur_dl.is_some() && runtime::interrupted() {
                return Err(stopped("interrupted"));
            }
            if let Some(dl) = cur_dl
                && Instant::now() >= dl
            {
                return Err(stopped("WASM timeout"));
            }
            Ok(UpdateDeadline::Continue(1))
        });

        let module_owned = module.clone();
        #[cfg(feature = "benchmark")]
        let ctrl_thread = Arc::clone(&ctrl);
        let handle = std::thread::spawn(move || -> wasmtime::Result<()> {
            let instance = linker.instantiate(&mut store, &module_owned)?;
            let start = instance.get_typed_func::<(), ()>(&mut store, "_start")?;
            let res = start.call(&mut store, ());
            #[cfg(feature = "benchmark")]
            {
                if let Some(mem) = instance.get_memory(&mut store, "memory") {
                    ctrl_thread
                        .bench_mem_bytes
                        .store(mem.data_size(&store), Ordering::Release);
                }
                if let Ok(rem) = store.get_fuel() {
                    ctrl_thread.bench_fuel_end.store(rem, Ordering::Release);
                }
            }
            res
        });

        let mut reader = BufReader::new(host_read);
        let mut line = String::new();
        loop {
            line.clear();
            match reader.read_line(&mut line) {
                Ok(0) => {
                    let err = match handle.join() {
                        Ok(Ok(())) => "CPython worker exited before ready".into(),
                        Ok(Err(e)) => {
                            let s = String::from_utf8_lossy(&stderr_pipe.contents()).into_owned();
                            if s.trim().is_empty() {
                                format!("Python boot trap: {e}")
                            } else {
                                format!("Python boot trap: {e}\n{}", s.trim())
                            }
                        }
                        Err(_) => "CPython worker thread panicked".into(),
                    };
                    return Err(err.into());
                }
                Ok(_) => {
                    if line.trim_end_matches(['\r', '\n']) == READY_MARKER {
                        break;
                    }
                }
                Err(e) => return Err(format!("CPython worker pipe error: {e}").into()),
            }
        }
        *store::lock(&ctrl.deadline) = None;
        Ok(Self {
            bundle: bundle.to_path_buf(),
            mem_limit,
            rw_workspace,
            workspace,
            _prelude: prelude,
            reader,
            writer: Some(host_write),
            stderr_pipe,
            ctrl,
            handle: Some(handle),
            jobs: 0,
        })
    }

    fn run_job(
        &mut self,
        code: &str,
        input_json: Option<&str>,
        fuel_limit: u64,
        timeout: Duration,
        mut on_rpc: impl FnMut(&str) -> Result<String>,
    ) -> std::result::Result<CpythonOutcome, (String, bool)> {
        self.jobs += 1;
        let Self { ctrl, .. } = self;
        *store::lock(&ctrl.cause) = None;
        *store::lock(&ctrl.deadline) = Some(Instant::now() + timeout);
        ctrl.fuel_budget.store(fuel_limit, Ordering::Release);
        ctrl.last_spent.store(0, Ordering::Release);
        ctrl.reset_fuel.store(true, Ordering::Release);
        engine().increment_epoch();
        let Some(w) = self.writer.as_mut() else {
            return Err(("CPython worker writer closed".into(), false));
        };
        let job = WorkerJob {
            code,
            input: input_json,
        };
        if send_json(w, &job).is_err() {
            return Err(("CPython worker pipe write failed".into(), false));
        }

        let mut extra_stdout = String::new();
        let mut line = String::new();
        loop {
            line.clear();
            match self.reader.read_line(&mut line) {
                Ok(0) => {
                    let stderr_text =
                        String::from_utf8_lossy(&self.stderr_pipe.contents()).into_owned();
                    let stopped = *store::lock(&ctrl.cause);
                    let detail = match stopped {
                        Some("WASM timeout") => format!(
                            "Python stopped at the time limit of {} seconds. SQL changes before the stop stay. Split the work into smaller calls",
                            timeout.as_secs_f64()
                        ),
                        Some("out of fuel") => format!(
                            "Python stopped at the fuel limit of {fuel_limit} units. SQL changes before the stop stay. Reduce the work, or ask for a higher cpython_fuel"
                        ),
                        Some("interrupted") => "interrupted".into(),
                        Some(_) => "CPython worker stopped".into(),
                        None => match self.handle.take().map(|h| h.join()) {
                            Some(Ok(Ok(()))) => "CPython worker exited".into(),
                            Some(Ok(Err(e))) => match e.downcast_ref::<I32Exit>() {
                                Some(I32Exit(c)) => format!("Python exited with code {c}"),
                                None if stderr_text.trim().is_empty() => {
                                    format!("Python trap: {}", e.root_cause())
                                }
                                None => format!(
                                    "Python trap: {}\n{}",
                                    e.root_cause(),
                                    stderr_text.trim()
                                ),
                            },
                            _ => "CPython worker crashed".into(),
                        },
                    };
                    return Err((detail, false));
                }
                Ok(_) => {
                    if let Some((prefix, rest)) = line.split_once(RPC_MARKER) {
                        if !prefix.is_empty() {
                            extra_stdout.push_str(prefix);
                        }
                        if extra_stdout.len() > MAX_OUTPUT {
                            return Err(("Python output exceeds 256000 bytes".into(), false));
                        }
                        let req_json = rest.trim();
                        let saved_left = store::lock(&ctrl.deadline)
                            .take()
                            .map(|d| d.saturating_duration_since(Instant::now()));
                        let rpc_res = on_rpc(req_json);
                        if let Some(left) = saved_left {
                            *store::lock(&ctrl.deadline) = Some(Instant::now() + left);
                        }
                        match rpc_res {
                            Ok(resp) => {
                                if let Some(w) = self.writer.as_mut()
                                    && (writeln!(w, "{resp}").is_err() || w.flush().is_err())
                                {
                                    return Err(("CPython worker RPC write failed".into(), false));
                                }
                            }
                            Err(e) => {
                                let msg = deser_json::to_string(&e.to_string())
                                    .unwrap_or_else(|_| "\"error\"".into());
                                if let Some(w) = self.writer.as_mut() {
                                    let _ = writeln!(w, "{{\"__walnut_fatal__\":{msg}}}");
                                    let _ = w.flush();
                                }
                            }
                        }
                    } else if let Some((prefix, rest)) = line.split_once(DONE_MARKER) {
                        if !prefix.is_empty() {
                            extra_stdout.push_str(prefix);
                        }
                        *store::lock(&ctrl.deadline) = None;
                        let done: WorkerDone = deser_json::from_str(rest.trim())
                            .map_err(|e| (format!("invalid worker output: {e}"), false))?;
                        if !done.ok {
                            let detail = done
                                .error
                                .filter(|s| !s.trim().is_empty())
                                .unwrap_or_else(|| done.stderr.trim().to_string());
                            return Err((detail, true));
                        }
                        let mut combined = extra_stdout;
                        combined.push_str(&done.stdout);
                        if !done.stderr.trim().is_empty() {
                            if !combined.is_empty() && !combined.ends_with('\n') {
                                combined.push('\n');
                            }
                            combined.push_str(done.stderr.trim());
                        }
                        if combined.len() > MAX_OUTPUT {
                            return Err(("Python output exceeds 256000 bytes".into(), true));
                        }
                        return Ok(CpythonOutcome {
                            stdout: combined.trim().to_string(),
                            result_json: done.result,
                        });
                    } else {
                        extra_stdout.push_str(&line);
                        if extra_stdout.len() > MAX_OUTPUT {
                            return Err(("Python output exceeds 256000 bytes".into(), false));
                        }
                    }
                }
                Err(e) => {
                    return Err((format!("CPython worker read failed: {e}"), false));
                }
            }
        }
    }
}

fn take_worker(
    pool: &Mutex<Option<WarmWorker>>,
    bundle: &Path,
    module: &Module,
    mem_limit: usize,
    rw_workspace: bool,
) -> Result<WarmWorker> {
    {
        let mut guard = store::lock(pool);
        if let Some(w) = guard.take()
            && w.bundle == bundle
            && w.mem_limit == mem_limit
            && w.rw_workspace == rw_workspace
            && w.jobs < WORKER_MAX_JOBS
        {
            return Ok(w);
        }
    }
    WarmWorker::spawn(bundle, module, mem_limit, rw_workspace)
}

fn return_worker(pool: &Mutex<Option<WarmWorker>>, worker: WarmWorker) {
    if worker.jobs >= WORKER_MAX_JOBS {
        return;
    }
    let mut guard = store::lock(pool);
    if guard.is_none() {
        *guard = Some(worker);
    }
}

fn recycle(pool: &Mutex<Option<WarmWorker>>, worker: WarmWorker) {
    let _ = vfs::clear_dir(worker.workspace.path());
    return_worker(pool, worker);
}

struct PythonJob<'a> {
    db: Option<&'a Connection>,
    bundle: &'a Path,
    code: &'a str,
    input_json: Option<&'a str>,
    rw_workspace: bool,
    fuel_limit: u64,
    mem_limit: usize,
    timeout: Duration,
}

fn run_with_pool_local(
    pool: &Mutex<Option<WarmWorker>>,
    job: &PythonJob,
    on_rpc: impl FnMut(&str) -> Result<String>,
) -> Result<(CpythonOutcome, Option<vfs::VfsDiff>, u64)> {
    let module = load_cpython_module(job.bundle)?;
    let mut worker = take_worker(pool, job.bundle, &module, job.mem_limit, job.rw_workspace)?;
    let snap = if let Some(conn) = job.db {
        Some(vfs::populate_dir(conn, worker.workspace.path())?)
    } else {
        let _ = vfs::clear_dir(worker.workspace.path());
        None
    };
    let res = worker.run_job(
        job.code,
        job.input_json,
        job.fuel_limit,
        job.timeout,
        on_rpc,
    );
    match res {
        Ok(outcome) => {
            let diff = match snap {
                Some(snap) => Some(snap.diff(worker.workspace.path())?),
                None => None,
            };
            let _ = vfs::clear_dir(worker.workspace.path());
            let fuel_used = worker.ctrl.last_spent.load(Ordering::Acquire);
            return_worker(pool, worker);
            Ok((outcome, diff, fuel_used))
        }
        Err((msg, reusable)) => {
            if reusable {
                recycle(pool, worker);
            }
            Err(msg.into())
        }
    }
}

#[derive(deser::Deserialize, Serialize, Default)]
struct DaemonReq {
    op: String,
    #[deser(skip_serializing_if = Option::is_none)]
    bundle: Option<String>,
    #[deser(skip_serializing_if = Option::is_none)]
    mem_limit: Option<usize>,
    #[deser(skip_serializing_if = Option::is_none)]
    rw: Option<bool>,
    #[deser(skip_serializing_if = Option::is_none)]
    has_files: Option<bool>,
    #[deser(skip_serializing_if = Option::is_none)]
    code: Option<String>,
    #[deser(skip_serializing_if = Option::is_none)]
    input: Option<String>,
    #[deser(skip_serializing_if = Option::is_none)]
    fuel_limit: Option<u64>,
    #[deser(skip_serializing_if = Option::is_none)]
    timeout_ms: Option<u64>,
}

#[derive(deser::Deserialize, Serialize, Default)]
struct DaemonMsg {
    #[deser(skip_serializing_if = Option::is_none)]
    ws: Option<String>,
    #[deser(skip_serializing_if = Option::is_none)]
    rpc: Option<String>,
    #[deser(skip_serializing_if = Option::is_none)]
    resp: Option<String>,
    #[deser(skip_serializing_if = Option::is_none)]
    fatal: Option<String>,
    #[deser(skip_serializing_if = Option::is_none)]
    done: Option<bool>,
    #[deser(skip_serializing_if = Option::is_none)]
    ok: Option<bool>,
    #[deser(skip_serializing_if = Option::is_none)]
    stdout: Option<String>,
    #[deser(skip_serializing_if = Option::is_none)]
    result: Option<String>,
    #[deser(skip_serializing_if = Option::is_none)]
    error: Option<String>,
    #[deser(skip_serializing_if = Option::is_none)]
    fuel_used: Option<u64>,
}

fn send_json(writer: &mut impl Write, msg: &impl Serialize) -> std::io::Result<()> {
    writeln!(
        writer,
        "{}",
        deser_json::to_string(msg).map_err(|e| std::io::Error::other(e.to_string()))?
    )?;
    writer.flush()
}

impl DaemonMsg {
    fn failed(error: impl Into<String>) -> Self {
        Self {
            done: Some(true),
            ok: Some(false),
            error: Some(error.into()),
            ..Default::default()
        }
    }
}

fn daemon_sock_path() -> Result<PathBuf> {
    if let Ok(val) = env::var("WALNUT_CPYTHON_SOCK")
        && !val.trim().is_empty()
    {
        return Ok(PathBuf::from(val.trim()));
    }
    let dir = cache_dir()?;
    Ok(dir.join(format!("cpython-daemon-{}.sock", unsafe {
        libc::geteuid()
    })))
}

#[cfg(target_os = "linux")]
fn peer_uid_ok(stream: &UnixStream) -> bool {
    let mut cred = libc::ucred {
        pid: 0,
        uid: u32::MAX,
        gid: u32::MAX,
    };
    let mut len = std::mem::size_of::<libc::ucred>() as libc::socklen_t;
    let rc = unsafe {
        libc::getsockopt(
            stream.as_raw_fd(),
            libc::SOL_SOCKET,
            libc::SO_PEERCRED,
            &mut cred as *mut libc::ucred as *mut libc::c_void,
            &mut len,
        )
    };
    rc == 0 && cred.uid == unsafe { libc::geteuid() }
}

#[cfg(not(target_os = "linux"))]
fn peer_uid_ok(stream: &UnixStream) -> bool {
    let mut uid: libc::uid_t = 0;
    let mut gid: libc::gid_t = 0;
    let rc = unsafe { libc::getpeereid(stream.as_raw_fd(), &mut uid, &mut gid) };
    rc == 0 && uid == unsafe { libc::geteuid() }
}

fn daemon_ping(sock: &Path) -> bool {
    let Ok(mut stream) = UnixStream::connect(sock) else {
        return false;
    };
    let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(2)));
    if stream.write_all(b"{\"op\":\"ping\"}\n").is_err() || stream.flush().is_err() {
        return false;
    }
    let mut r = BufReader::new(stream);
    let mut line = String::new();
    r.read_line(&mut line).is_ok()
        && deser_json::from_str::<DaemonMsg>(line.trim()).is_ok_and(|m| m.ok == Some(true))
}

fn ensure_sock_dir(sock: &Path) -> Result<()> {
    if let Some(parent) = sock.parent() {
        fs::create_dir_all(parent)?;
        let _ = fs::set_permissions(parent, PermissionsExt::from_mode(0o700));
    }
    Ok(())
}

fn stop_daemon(sock: &Path) {
    if let Ok(mut stream) = UnixStream::connect(sock) {
        let _ = stream.write_all(b"{\"op\":\"stop\"}\n");
        let _ = stream.flush();
        for _ in 0..30 {
            if !sock.exists() {
                break;
            }
            std::thread::sleep(Duration::from_millis(20));
        }
    }
}

fn spawn_daemon_detached(sock: &Path) -> Result<()> {
    let exe = env::current_exe()?;
    ensure_sock_dir(sock)?;
    let mut cmd = Command::new(exe);
    cmd.args(["wasm", "daemon", "serve"])
        .env("WALNUT_DB", crate::store::location()?)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null());
    unsafe {
        cmd.pre_exec(|| {
            libc::setsid();
            Ok(())
        });
    }
    let _ = cmd.spawn()?;
    for _ in 0..50 {
        if daemon_ping(sock) {
            return Ok(());
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    Err("CPython daemon did not become ready".into())
}

enum DaemonMode {
    Off,
    Connect,
    AutoStart,
}

fn daemon_mode(db: Option<&Connection>, sock: &Path) -> DaemonMode {
    let flag = |value: &str| env::var("WALNUT_CPYTHON_DAEMON").is_ok_and(|v| v.trim() == value);
    let setting = |db| store::cfg(db, "cpython_daemon", 0).ok().unwrap_or(0) != 0;
    let config = db.is_some_and(setting);
    if flag("0") {
        DaemonMode::Off
    } else if flag("1") || config {
        DaemonMode::AutoStart
    } else if sock.exists() {
        DaemonMode::Connect
    } else {
        DaemonMode::Off
    }
}

static DAEMON_IN_USE: AtomicBool = AtomicBool::new(false);

struct DaemonTurn;

impl DaemonTurn {
    fn take() -> Option<Self> {
        (!DAEMON_IN_USE.swap(true, Ordering::AcqRel)).then(|| Self)
    }
}

impl Drop for DaemonTurn {
    fn drop(&mut self) {
        DAEMON_IN_USE.store(false, Ordering::Release);
    }
}

fn try_run_via_daemon(
    job: &PythonJob,
    mut on_rpc: impl FnMut(&str) -> Result<String>,
) -> Option<Result<(CpythonOutcome, Option<vfs::VfsDiff>, u64)>> {
    let Ok(sock) = daemon_sock_path() else {
        return None;
    };
    let auto_start = match daemon_mode(job.db, &sock) {
        DaemonMode::Off => return None,
        DaemonMode::Connect => false,
        DaemonMode::AutoStart => true,
    };
    let _turn = DaemonTurn::take()?;
    let mut stream = match UnixStream::connect(&sock) {
        Ok(s) => s,
        Err(_) if auto_start => {
            if spawn_daemon_detached(&sock).is_err() {
                return None;
            }
            UnixStream::connect(&sock).ok()?
        }
        Err(_) => return None,
    };
    let _ = stream.set_read_timeout(Some(job.timeout + Duration::from_secs(120)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));
    let has_files = job.db.is_some();
    let req = DaemonReq {
        op: "run".into(),
        bundle: Some(job.bundle.to_string_lossy().into_owned()),
        mem_limit: Some(job.mem_limit),
        rw: Some(job.rw_workspace),
        has_files: Some(has_files),
        code: Some(job.code.to_owned()),
        input: job.input_json.map(str::to_owned),
        fuel_limit: Some(job.fuel_limit),
        timeout_ms: Some(job.timeout.as_millis() as u64),
    };
    send_json(&mut stream, &req).ok()?;
    let mut writer = match stream.try_clone() {
        Ok(w) => w,
        Err(_) => return None,
    };
    let mut reader = BufReader::new(stream);
    let mut ws_path: Option<PathBuf> = None;
    let mut snap = None;
    let mut line = String::new();
    let mut called = false;
    loop {
        line.clear();
        let read = match reader.read_line(&mut line) {
            Err(e) if e.kind() == std::io::ErrorKind::ConnectionReset => Ok(0),
            read => read,
        };
        match read {
            Ok(0) if called => {
                return Some(Err("The Python daemon stopped during the run. Effects before the stop stay. Check them before you run the code again".into()));
            }
            Ok(0) => return None,
            Ok(_) => {
                let Ok(msg) = deser_json::from_str::<DaemonMsg>(line.trim()) else {
                    return Some(Err("invalid daemon message".into()));
                };
                if let Some(ws) = msg.ws {
                    let wp = PathBuf::from(&ws);
                    if let Some(conn) = job.db {
                        match vfs::populate_dir(conn, &wp) {
                            Ok(s) => snap = Some(s),
                            Err(e) => {
                                let _ = writer.write_all(b"{\"ack\":true}\n");
                                let _ = writer.flush();
                                return Some(Err(e));
                            }
                        }
                    }
                    ws_path = Some(wp);
                    if writer.write_all(b"{\"ready\":true}\n").is_err() || writer.flush().is_err() {
                        return Some(Err("daemon ready write failed".into()));
                    }
                } else if let Some(req_json) = msg.rpc {
                    called = true;
                    let reply = match on_rpc(&req_json) {
                        Ok(resp) => DaemonMsg {
                            resp: Some(resp),
                            ..Default::default()
                        },
                        Err(e) => DaemonMsg {
                            fatal: Some(e.to_string()),
                            ..Default::default()
                        },
                    };
                    if send_json(&mut writer, &reply).is_err() {
                        return Some(Err("daemon RPC reply failed".into()));
                    }
                } else if msg.done == Some(true) {
                    if !msg.ok.unwrap_or(false) {
                        if has_files {
                            let _ = writer.write_all(b"{\"ack\":true}\n");
                            let _ = writer.flush();
                        }
                        return Some(Err(msg
                            .error
                            .unwrap_or_else(|| "CPython daemon failed".into())
                            .into()));
                    }
                    let diff = match (ws_path.as_ref(), snap.as_ref()) {
                        (Some(wp), Some(snap)) => Some(snap.diff(wp)),
                        _ => None,
                    };
                    if has_files {
                        let _ = writer.write_all(b"{\"ack\":true}\n");
                        let _ = writer.flush();
                    }
                    let out = CpythonOutcome {
                        stdout: msg.stdout.unwrap_or_default(),
                        result_json: msg.result,
                    };
                    let fuel = msg.fuel_used.unwrap_or(0);
                    return Some(match diff {
                        Some(Ok(d)) => Ok((out, Some(d), fuel)),
                        Some(Err(e)) => Err(e),
                        None => Ok((out, None, fuel)),
                    });
                }
            }
            Err(e) => return Some(Err(format!("daemon read failed: {e}").into())),
        }
    }
}

fn handle_daemon_client(stream: UnixStream) -> bool {
    if !peer_uid_ok(&stream) {
        return true;
    }
    let _ = stream.set_read_timeout(Some(Duration::from_secs(60)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(30)));
    let Ok(mut writer) = stream.try_clone() else {
        return true;
    };
    let mut reader = BufReader::new(stream);
    let mut line = String::new();
    if reader.read_line(&mut line).unwrap_or(0) == 0 {
        return true;
    }
    let Ok(req) = deser_json::from_str::<DaemonReq>(line.trim()) else {
        let _ = send_json(&mut writer, &DaemonMsg::failed("invalid request"));
        return true;
    };
    match req.op.as_str() {
        "ping" | "stop" => {
            let _ = send_json(
                &mut writer,
                &DaemonMsg {
                    ok: Some(true),
                    ..Default::default()
                },
            );
            req.op != "stop"
        }
        "run" => {
            let Some(bundle_s) = req.bundle else {
                let _ = send_json(&mut writer, &DaemonMsg::failed("missing bundle"));
                return true;
            };
            let bundle = PathBuf::from(bundle_s);
            let (pool, mut worker) = match load_cpython_module(&bundle).and_then(|module| {
                let rw = req.rw.unwrap_or(false);
                let pool = if rw { &WORKSPACE_POOL } else { &REPLAY_POOL };
                let mem_limit = req
                    .mem_limit
                    .unwrap_or(DEFAULT_CPYTHON_MEMORY)
                    .clamp(16 << 20, MAX_MEMORY);
                take_worker(pool, &bundle, &module, mem_limit, rw).map(|worker| (pool, worker))
            }) {
                Ok(found) => found,
                Err(e) => {
                    let _ = send_json(&mut writer, &DaemonMsg::failed(e.to_string()));
                    return true;
                }
            };
            let _ = vfs::clear_dir(worker.workspace.path());
            let has_files = req.has_files.unwrap_or(false);
            if has_files {
                let ws = worker.workspace.path().to_string_lossy().into_owned();
                let msg = DaemonMsg {
                    ws: Some(ws),
                    ..Default::default()
                };
                let ready = send_json(&mut writer, &msg).is_ok()
                    && reader.read_line(&mut String::new()).unwrap_or(0) > 0;
                if !ready {
                    recycle(pool, worker);
                    return true;
                }
            }
            let code = req.code.unwrap_or_default();
            let fuel_limit = req.fuel_limit.unwrap_or(DEFAULT_CPYTHON_FUEL).max(100_000);
            let timeout =
                Duration::from_millis(req.timeout_ms.unwrap_or(30_000).clamp(100, 120_000));
            let res = worker.run_job(
                &code,
                req.input.as_deref(),
                fuel_limit,
                timeout,
                |rpc_json| {
                    let msg = DaemonMsg {
                        rpc: Some(rpc_json.to_owned()),
                        ..Default::default()
                    };
                    send_json(&mut writer, &msg)?;
                    let mut rline = String::new();
                    let _ = reader.get_ref().set_read_timeout(None);
                    let read_res = reader.read_line(&mut rline);
                    let _ = reader
                        .get_ref()
                        .set_read_timeout(Some(Duration::from_secs(60)));
                    if read_res? == 0 {
                        return Err("daemon client closed during RPC".into());
                    }
                    let reply: DaemonMsg = deser_json::from_str(rline.trim())?;
                    if let Some(fatal) = reply.fatal {
                        return Err(fatal.into());
                    }
                    Ok(reply.resp.unwrap_or_else(|| "null".into()))
                },
            );
            let (msg, reusable) = match res {
                Ok(outcome) => {
                    let fuel_used = worker.ctrl.last_spent.load(Ordering::Acquire);
                    (
                        DaemonMsg {
                            done: Some(true),
                            ok: Some(true),
                            stdout: Some(outcome.stdout),
                            result: outcome.result_json,
                            fuel_used: Some(fuel_used),
                            ..Default::default()
                        },
                        true,
                    )
                }
                Err((error, reusable)) => (DaemonMsg::failed(error), reusable),
            };
            let _ = send_json(&mut writer, &msg);
            if has_files {
                let _ = reader.read_line(&mut String::new());
            }
            if reusable {
                recycle(pool, worker);
            }
            true
        }
        _ => true,
    }
}

fn serve_daemon(db: &Connection) -> Result<()> {
    let sock = daemon_sock_path()?;
    if sock.exists() {
        if daemon_ping(&sock) {
            return Ok(());
        }
        let _ = fs::remove_file(&sock);
    }
    ensure_sock_dir(&sock)?;
    if let Some(bundle) = find_bundle(db)?
        && let Ok(module) = load_cpython_module(&bundle)
    {
        let mem = cpython_limits(db)?.1;
        if let Ok(w) = WarmWorker::spawn(&bundle, &module, mem, true) {
            return_worker(&WORKSPACE_POOL, w);
        }
    }
    let listener = UnixListener::bind(&sock)?;
    let _ = fs::set_permissions(&sock, PermissionsExt::from_mode(0o600));
    listener.set_nonblocking(true)?;
    let idle_secs = env::var("WALNUT_CPYTHON_DAEMON_IDLE")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .unwrap_or(120)
        .clamp(5, 86400);
    let idle_dur = Duration::from_secs(idle_secs);
    let mut last_active = Instant::now();
    loop {
        match listener.accept() {
            Ok((stream, _)) => {
                let _ = stream.set_nonblocking(false);
                if !handle_daemon_client(stream) {
                    break;
                }
                last_active = Instant::now();
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                if runtime::interrupted() || last_active.elapsed() >= idle_dur {
                    break;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            Err(_) => break,
        }
    }
    let _ = fs::remove_file(&sock);
    Ok(())
}

pub fn daemon_cli(db: &Connection, args: &[String]) -> Result<()> {
    let sock = daemon_sock_path()?;
    match args.first().map(String::as_str) {
        Some("start") => {
            if !daemon_ping(&sock) {
                spawn_daemon_detached(&sock)?;
            }
            println!("cpython-daemon running at {}", sock.display());
        }
        Some("stop") => {
            stop_daemon(&sock);
            let _ = fs::remove_file(&sock);
            println!("cpython-daemon stopped");
        }
        Some("status") => {
            if daemon_ping(&sock) {
                println!("cpython-daemon running at {}", sock.display());
            } else {
                println!("cpython-daemon stopped ({})", sock.display());
            }
        }
        Some("serve") => serve_daemon(db)?,
        _ => return Err(DAEMON_USAGE.into()),
    }
    Ok(())
}

pub const DAEMON_USAGE: &str = "usage: walnut wasm daemon <start|stop|status>";
pub const INSTALL_CPYTHON_USAGE: &str =
    "usage: walnut wasm install-cpython [--path DIR_OR_ZIP | --url URL] [--sha256 HEX]";
pub const INSTALL_PKG_USAGE: &str = "usage: walnut wasm install-pkg <wheel_or_zip> ...";

fn run_with_pool(
    pool: &Mutex<Option<WarmWorker>>,
    job: &PythonJob,
    mut on_rpc: impl FnMut(&str) -> Result<String>,
) -> Result<(CpythonOutcome, Option<vfs::VfsDiff>, u64)> {
    if job.code.chars().count() > 32000 {
        return Err("Python code exceeds 32000 characters".into());
    }
    if let Some(res) = try_run_via_daemon(job, &mut on_rpc) {
        return res;
    }
    run_with_pool_local(pool, job, on_rpc)
}

fn run_with_kernel(
    db: &Connection,
    kernel: &RefCell<Kernel>,
    bundle: &Path,
    code: &str,
    fuel_limit: u64,
    mem_limit: usize,
) -> Result<(CpythonOutcome, Option<vfs::VfsDiff>, u64)> {
    run_with_pool(
        &WORKSPACE_POOL,
        &PythonJob {
            db: Some(db),
            bundle,
            code,
            input_json: None,
            rw_workspace: true,
            fuel_limit,
            mem_limit,
            timeout: Duration::from_secs(30),
        },
        |req_json| Kernel::apply_effect_ref(kernel, req_json, fuel_limit),
    )
}

fn cpython_limits(db: &Connection) -> Result<(u64, usize)> {
    let fuel = store::cfg(db, "cpython_fuel", DEFAULT_CPYTHON_FUEL as i64)?.max(100_000) as u64;
    let memory = (store::cfg(db, "cpython_memory", DEFAULT_CPYTHON_MEMORY as i64)? as usize)
        .clamp(16 << 20, MAX_MEMORY);
    Ok((fuel, memory))
}

fn run_kernel_python(
    db: &mut Connection,
    session: &str,
    turn: i64,
    owner: &str,
    call_id: &str,
    code: &str,
    replay_only: bool,
) -> Result<(CpythonOutcome, Option<vfs::VfsDiff>, u64, i64)> {
    let bundle = if replay_only {
        find_bundle(db)?.ok_or("CPython-WASI is not installed for Python replay")?
    } else {
        ensure_bundle(db, session)?
    };
    let (fuel_limit, mem_limit) = cpython_limits(db)?;
    if !replay_only && runtime::interrupted() {
        return Err("interrupted".into());
    }
    let kernel = RefCell::new(Kernel::new(
        db,
        session,
        turn,
        owner,
        call_id,
        replay_only,
        fuel_limit,
    )?);
    let (outcome, diff, fuel_used) =
        run_with_kernel(db, &kernel, &bundle, code, fuel_limit, mem_limit)?;
    let seq = kernel.borrow().seq;
    Ok((outcome, diff, fuel_used, seq))
}

pub fn run_python_outcome(
    db: &mut Connection,
    session: &str,
    turn: i64,
    owner: &str,
    call_id: &str,
    code: &str,
) -> Result<(CpythonOutcome, bool)> {
    let (outcome, diff, fuel_used, seq) =
        run_kernel_python(db, session, turn, owner, call_id, code, false)?;
    if let Some(diff) = diff {
        vfs::commit_diff(
            db,
            session,
            owner,
            turn,
            call_id,
            seq + 1,
            &diff,
            fuel_used as i64,
        )?;
    }
    Ok((outcome, seq > 0))
}

pub fn format_outcome(db: &Connection, outcome: CpythonOutcome) -> Result<String> {
    match outcome.result_json {
        Some(json) => {
            let formatted: String = db.scalar("SELECT py_json(?,0)", [json])?;
            if outcome.stdout.is_empty() {
                Ok(formatted)
            } else {
                Ok(format!("{}\n{formatted}", outcome.stdout))
            }
        }
        None => Ok(if outcome.stdout.is_empty() {
            "ok".into()
        } else {
            outcome.stdout
        }),
    }
}

pub fn replay_logged_call(
    db: &mut Connection,
    session: &str,
    turn: i64,
    call_id: &str,
    code: &str,
) -> Result<String> {
    if let Some(json) = crate::wasm::fast_req::parse_request_expr(code) {
        return Ok(json);
    }
    let (outcome, _, _, _) = run_kernel_python(db, session, turn, "replay", call_id, code, true)?;
    format_outcome(db, outcome)
}

#[cfg(feature = "benchmark")]
pub struct CpythonBenchMetrics {
    pub output: String,
    pub fuel_used: u64,
    pub peak_memory_bytes: usize,
    pub elapsed_ns: u64,
}

#[cfg(feature = "benchmark")]
pub fn bench_run_python_fresh(
    db: &mut Connection,
    session: &str,
    turn: i64,
    owner: &str,
    call_id: &str,
    code: &str,
) -> Result<CpythonBenchMetrics> {
    let _ = bench_drain_pool();
    let t0 = Instant::now();
    let (outcome, diff, _fuel_used, seq) =
        run_kernel_python(db, session, turn, owner, call_id, code, false)?;
    let (fuel_used, peak_memory_bytes) = bench_drain_pool();
    let elapsed_ns = t0.elapsed().as_nanos() as u64;
    if let Some(diff) = diff {
        vfs::commit_diff(
            db,
            session,
            owner,
            turn,
            call_id,
            seq + 1,
            &diff,
            fuel_used as i64,
        )?;
    }
    let output = format_outcome(db, outcome)?;
    Ok(CpythonBenchMetrics {
        output,
        fuel_used,
        peak_memory_bytes,
        elapsed_ns,
    })
}

#[cfg(feature = "benchmark")]
pub fn bench_warm_cpython_metrics(
    db: &mut Connection,
    session: &str,
    turn: i64,
    owner: &str,
    call_id: &str,
    code: &str,
) -> Result<CpythonBenchMetrics> {
    let t0 = Instant::now();
    let (outcome, diff, fuel_used, seq) =
        run_kernel_python(db, session, turn, owner, call_id, code, false)?;
    if let Some(diff) = diff {
        vfs::commit_diff(
            db,
            session,
            owner,
            turn,
            call_id,
            seq + 1,
            &diff,
            fuel_used as i64,
        )?;
    }
    let elapsed_ns = t0.elapsed().as_nanos() as u64;
    let output = format_outcome(db, outcome)?;
    let peak_memory_bytes = store::lock(&WORKSPACE_POOL)
        .as_ref()
        .map(|w| w.ctrl.bench_mem_bytes.load(Ordering::Acquire))
        .unwrap_or(0);
    Ok(CpythonBenchMetrics {
        output,
        fuel_used,
        peak_memory_bytes,
        elapsed_ns,
    })
}

#[cfg(feature = "benchmark")]
pub fn bench_drain_pool() -> (u64, usize) {
    let w = store::lock(&WORKSPACE_POOL).take();
    if let Some(worker) = w {
        let ctrl = Arc::clone(&worker.ctrl);
        drop(worker);
        let fuel = WORKER_BOOT_FUEL.saturating_sub(ctrl.bench_fuel_end.load(Ordering::Acquire));
        let mem = ctrl.bench_mem_bytes.load(Ordering::Acquire);
        (fuel, mem)
    } else {
        (0, 0)
    }
}

pub fn run_replay(
    db: &mut Connection,
    code: &str,
    input_json: Option<&str>,
    max_chars: usize,
    timeout: Duration,
    mut effect: impl FnMut(&mut Connection, &str) -> Result<String>,
) -> Result<String> {
    let bundle = find_bundle(db)?.ok_or("CPython-WASI is not installed for Python replay")?;
    let (fuel_limit, mem_limit) = cpython_limits(db)?;
    let mut calls = 0usize;
    let db_ptr: *mut Connection = db;
    let (outcome, _, _) = run_with_pool(
        &REPLAY_POOL,
        &PythonJob {
            db: None,
            bundle: &bundle,
            code,
            input_json,
            rw_workspace: false,
            fuel_limit,
            mem_limit,
            timeout,
        },
        |req_json| {
            calls += 1;
            if calls > 16 {
                return Err("too many replay reads".into());
            }
            let conn = unsafe { &mut *db_ptr };
            effect(conn, req_json)
        },
    )?;
    let output = match outcome.result_json {
        Some(json) => {
            if calls == 0 && crate::tools::is_request_json(db, &json)? {
                return Err("replay cannot dispatch requests".into());
            }
            local::dumps(&json, false, false)?
        }
        None if outcome.stdout.trim().is_empty() => "null".to_owned(),
        None => outcome.stdout.clone(),
    };
    if output.chars().count() > max_chars {
        return Err("replay output too large".into());
    }
    Ok(output)
}
