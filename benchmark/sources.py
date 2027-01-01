import hashlib
import io
import json
import os
import shutil
import sqlite3
import subprocess
import sys
import tempfile
import threading
import zipfile
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from xml.sax.saxutils import escape

sys.path.insert(0, str(Path(__file__).resolve().parents[1] / "smoke"))
from fake_provider import serve

RESULTS = []
BINARY = None
EXAMPLES = Path(__file__).resolve().parents[1] / "examples"
FORMS = "use CSV, XLSX, Markdown, plain text, JSON, XML, HTML, SVG, YAML, TOML, log, Python, or SQL"
WARNING = "This file can contain active content. Inspect it as text before opening it in a browser."
USAGE = "usage: walnut <import PATH...|artifacts [ID]|export ID PATH>"
COLUMNS = "expected 1–100 columns"
SHEET_LIMIT = "sheet exceeds 20000 rows or 100 columns"
MAIN = "http://schemas.openxmlformats.org/spreadsheetml/2006/main"
DOC = "http://schemas.openxmlformats.org/officeDocument/2006/relationships"
PKG = "http://schemas.openxmlformats.org/package/2006/relationships"


def call(code, name="step"):
    return {"exec": {"language": "python", "code": code}, "id": name}


def check(name, ok, detail=""):
    RESULTS.append(bool(ok))
    print(f"PASS {name}" if ok else f"FAIL {name} :: {detail}", flush=True)


def skip(name, why):
    print(f"SKIP {name} :: {why}", flush=True)


def digest(data):
    return hashlib.sha256(data).hexdigest()


def column(index):
    name = ""
    while index >= 0:
        name = chr(65 + index % 26) + name
        index = index // 26 - 1
    return name


def sheet_xml(cells):
    rows = {}
    for (row, col), value in cells.items():
        rows.setdefault(row, []).append(
            f'<c r="{column(col)}{row + 1}"' + (f' t="inlineStr"><is><t>{escape(value)}</t></is>' if isinstance(value, str) else f"><v>{value}</v>")
            + "</c>")
    body = "".join(f'<row r="{row + 1}">{"".join(items)}</row>' for row, items in sorted(rows.items()))
    return f'<worksheet xmlns="{MAIN}"><sheetData>{body}</sheetData></worksheet>'


def archive(members):
    buffer = io.BytesIO()
    with zipfile.ZipFile(buffer, "w", zipfile.ZIP_DEFLATED) as zipped:
        for name, data in members.items():
            info = zipfile.ZipInfo(name, (1980, 1, 1, 0, 0, 0))
            info.compress_type = zipfile.ZIP_DEFLATED
            zipped.writestr(info, data)
    return buffer.getvalue()


def workbook(sheets):
    numbers = range(1, len(sheets) + 1)
    listed = "".join(f'<sheet name="S{number}" sheetId="{number}" r:id="rId{number}"/>' for number in numbers)
    linked = "".join(f'<Relationship Id="rId{number}" Type="{DOC}/worksheet" Target="/xl/worksheets/sheet{number}.xml"/>'
                     for number in numbers)
    typed = "".join(f'<Override PartName="/xl/worksheets/sheet{number}.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.worksheet+xml"/>'
                    for number in numbers)
    members = {
        "[Content_Types].xml": '<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">'
                               '<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>'
                               '<Default Extension="xml" ContentType="application/xml"/>'
                               '<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/>'
                               + typed + "</Types>",
        "_rels/.rels": f'<Relationships xmlns="{PKG}"><Relationship Id="rId1" Type="{DOC}/officeDocument" Target="xl/workbook.xml"/></Relationships>',
        "xl/workbook.xml": f'<workbook xmlns="{MAIN}" xmlns:r="{DOC}"><sheets>{listed}</sheets></workbook>',
        "xl/_rels/workbook.xml.rels": f'<Relationships xmlns="{PKG}">{linked}</Relationships>',
    }
    members.update({f"xl/worksheets/sheet{number}.xml": sheet_xml(cells) for number, cells in enumerate(sheets, 1)})
    return archive(members)


def damaged(data):
    data = bytearray(data)
    info = zipfile.ZipFile(io.BytesIO(data)).getinfo("xl/worksheets/sheet1.xml")
    data[info.header_offset + 14] ^= 1
    return bytes(data)


class Lab:
    def __init__(self):
        self.tmp = Path(tempfile.mkdtemp(prefix="walnut-sources-"))
        self.home = self.tmp / "home"
        self.work = self.home / "work"
        self.work.mkdir(parents=True)
        self.out = self.tmp / "out"
        self.out.mkdir()
        self.db = self.tmp / "state.db"
        self.provider = serve()
        self.server = self.provider.__enter__()
        self.run("sql", "select 1")
        self.run("config", "route", "0")
        self.run("config", "luna_review", "0")
        self.server.requests.clear()

    def env(self):
        return dict(PATH=os.environ.get("PATH", os.defpath), LANG="C.UTF-8", HOME=str(self.home), WALNUT_DB=str(self.db),
                    WALNUT_NO_STATUS="1", **self.server.env)

    def run(self, *args, timeout=120):
        try:
            done = subprocess.run([str(BINARY), *args], env=self.env(), cwd=str(self.work), stdin=subprocess.DEVNULL,
                                  capture_output=True, text=True, timeout=timeout)
        except subprocess.TimeoutExpired:
            return -999, "", f"timeout after {timeout} seconds"
        return done.returncode, done.stdout, done.stderr

    def turn(self, *args):
        code, out, err = self.run("run", *args)
        try:
            return code, json.loads(out), err
        except ValueError:
            return code, None, f"{out.strip()} {err.strip()}"

    def rows(self, statement):
        con = sqlite3.connect(f"file:{self.db}?mode=ro", uri=True)
        try:
            return con.execute(statement).fetchall()
        finally:
            con.close()

    def outputs(self):
        return [row[0] for row in self.rows("select body->>'output' from _log where kind='result' order by id")]

    def saved(self):
        return self.rows("select id,name,format from _artifacts order by id"), self.rows("select table_name from _inputs order by rowid")

    def export(self, identity, name):
        return self.run("export", str(identity), str(self.out / name))

    def close(self):
        self.provider.__exit__(None, None, None)
        shutil.rmtree(self.tmp, ignore_errors=True)


def sources():
    hits = []

    class Hook(BaseHTTPRequestHandler):
        def log_message(self, *args):
            pass

        def do_GET(self):
            hits.append(self.path)
            self.send_response(200)
            self.send_header("Content-Type", "text/plain")
            self.send_header("Content-Length", "2")
            self.end_headers()
            self.wfile.write(b"ok")

    server = ThreadingHTTPServer(("127.0.0.1", 0), Hook)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    port = server.server_address[1]
    cases = [
        ("a port other than the default port", f"http://127.0.0.1:{port}/page", "error: use the default HTTP or HTTPS port"),
        ("a loopback address", "http://127.0.0.1/page", "error: source host has no public address"),
        ("a name that resolves to a loopback address", "http://localhost/page", "error: source host has no public address"),
        ("a scheme that is not HTTP or HTTPS", "ftp://example.org/page", "error: use a public HTTP or HTTPS URL"),
        ("credentials in the address", "http://user:secret@example.org/page", "error: use a public HTTP or HTTPS URL"),
    ]
    try:
        lab = Lab()
        try:
            lab.server.replies = [call(f"request('fetch_source', {{'url': {url!r}}})") for _, url, _ in cases]
            code, reply, err = lab.turn("fetch " + " ".join(url for _, url, _ in cases))
            check("Walnut refuses a source that is not public or not on the default port and names the reason",
                  code == 0 and lab.outputs() == [reason for _, _, reason in cases], f"exit {code} {lab.outputs()} {err.strip()}")
            check("no request reaches a loopback server", hits == [], hits)
            check("a refused fetch saves no artifact", lab.saved() == ([], []) and reply["artifacts"] == [], f"{lab.saved()}")
        finally:
            lab.close()
    finally:
        server.shutdown()
    skip("a 301 and a 302 redirect, a redirect loop and a missing page",
         "a loopback server cannot be a source: Walnut refuses a private address before a request, and it needs a public host on port 80")


def artifacts():
    lab = Lab()
    try:
        expenses = (EXAMPLES / "expenses.csv").read_bytes()
        book = (EXAMPLES / "expenses.xlsx").read_bytes()
        headings = json.dumps(expenses.decode().splitlines()[0].split(","), separators=(",", ":"))
        code, out, err = lab.run("import", str(EXAMPLES / "expenses.csv"))
        check("walnut import prints the artifact ID and the table of a CSV", code == 0 and out == "1\tinput_1_1\n", f"exit {code} {out!r} {err.strip()}")
        check("a CSV import keeps the headings and text values",
              lab.rows("select * from _inputs") == [("input_1_1", 1, headings)] and lab.rows("select count(*), typeof(c7) from input_1_1") == [(47, "text")],
              f"{lab.rows('select * from _inputs')} {lab.rows('select count(*), typeof(c7) from input_1_1')}")
        code, out, err = lab.run("sql", "SELECT count(*), sum(c7) FROM input_1_1")
        check("walnut sql confirms the count and the sum in the guide", code == 0 and out == "47\t10195.15\n", f"exit {code} {out!r} {err.strip()}")
        code, out, err = lab.run("artifacts")
        check("walnut artifacts lists the saved files", (code, out) == (0, "1\texpenses.csv\tcsv\tNULL\n"), f"exit {code} {out!r} {err.strip()}")
        code, out, err = lab.run("artifacts", "1")
        check("walnut artifacts ID shows the fingerprint of the saved file",
              code == 0 and out.splitlines()[0].split("\t") == ["id", "name", "format", "url", "session", "turn", "sha256", "created", "input_ids"]
              and out.splitlines()[1].split("\t")[1:3] == ["expenses.csv", "csv"] and out.splitlines()[1].split("\t")[6] == digest(expenses),
              f"exit {code} {out!r} {err.strip()}")
        code, out, err = lab.export(1, "copy.csv")
        check("the exported CSV is byte for byte the saved file", code == 0 and (lab.out / "copy.csv").read_bytes() == expenses, f"exit {code} {err.strip()}")
        code, out, err = lab.run("import", str(EXAMPLES / "expenses.xlsx"))
        check("a workbook import creates one table for each sheet",
              (code, out) == (0, "2\tinput_2_1\tinput_2_2\tinput_2_3\n") and [row[0] for row in lab.rows("select table_name from _inputs order by rowid")]
              == ["input_1_1", "input_2_1", "input_2_2", "input_2_3"], f"exit {code} {out!r} {err.strip()}")
        code, out, err = lab.export(2, "copy.xlsx")
        check("the exported workbook is byte for byte the saved file", code == 0 and (lab.out / "copy.xlsx").read_bytes() == book, f"exit {code} {err.strip()}")
        binary = b"start\x00\xff\xfe end\r\nnext \x80\x81 line\n"
        (lab.work / "server.log").write_bytes(binary)
        code, out, err = lab.run("import", "server.log")
        check("a log file with bytes that are not text is saved without a table",
              (code, out) == (0, "3\n") and len(lab.rows("select table_name from _inputs")) == 4, f"exit {code} {out!r} {err.strip()}")
        code, out, err = lab.export(3, "server.log")
        check("the exported log file is byte for byte the saved file", code == 0 and (lab.out / "server.log").read_bytes() == binary, f"exit {code} {err.strip()}")
        report = b"# Report\nTotal 47 rows.\n"
        lab.server.replies = [call("request('save_artifact', {'name': 'report.md', 'format': 'md', 'content': '# Report\\nTotal 47 rows.\\n', 'inputs': [1]})")]
        code, reply, err = lab.turn("save a report")
        check("a file that the model saves is listed in the reply and has its origin",
              code == 0 and lab.outputs() == ["Saved artifact 4"] and reply["artifacts"] == [{"id": 4, "name": "report.md", "format": "md"}]
              and lab.rows("select session,turn_id from _artifacts where id=4") == [("agent-" + reply["session"], reply["turn"])], f"exit {code} {reply} {lab.outputs()}")
        code, out, err = lab.run("artifacts", "4")
        check("walnut artifacts ID names the turn and the inputs of a saved file",
              code == 0 and out.splitlines()[1].split("\t")[5:] == [str(reply["turn"]), digest(report), out.splitlines()[1].split("\t")[7], "1"], f"exit {code} {out!r} {err.strip()}")
        code, out, err = lab.export(4, "report.md")
        check("the exported report is byte for byte the saved content", code == 0 and (lab.out / "report.md").read_bytes() == report, f"exit {code} {err.strip()}")
        chart = '<svg xmlns="http://www.w3.org/2000/svg"/>'
        lab.server.replies = [call(f"request('save_artifact', {{'name': 'chart.svg', 'format': 'svg', 'content': {chart!r}, 'inputs': []}})")]
        code, reply, err = lab.turn("draw a chart")
        code, out, err = lab.export(5, "chart.svg")
        check("walnut export warns before it exports an SVG file", (code, out, err) == (0, "", WARNING + "\n") and (lab.out / "chart.svg").read_text() == chart, f"exit {code} {out!r} {err.strip()}")
        lab.server.replies = [call("request('save_artifact', {'name': 'tool.exe', 'format': 'exe', 'content': 'x', 'inputs': []})")]
        code, reply, err = lab.turn("save a program")
        check("a format that the model cannot save is refused and names the formats",
              code == 0 and lab.outputs()[-1] == "error: use Markdown, plain text, CSV, JSON, SVG, or HTML" and len(lab.saved()[0]) == 5, f"exit {code} {lab.outputs()[-1:]}")
        lab.server.replies = []
        calls = len(lab.server.requests)
        code, out, err = lab.run("run", "--attach", str(EXAMPLES / "invoices.json"), "--text", "count the keys")
        check("walnut run --attach saves the file as an artifact", (code, out) == (0, "done\n")
              and lab.rows("select name,format,session from _artifacts where id=6") == [("invoices.json", "json", None)], f"exit {code} {out!r} {err.strip()}")
        code, out, err = lab.run("run", "--attach", "missing.csv", "--text", "count the keys")
        check("walnut run --attach with a missing file stops before the model is called",
              code == 1 and "cannot read missing.csv: No such file or directory (os error 2)" in err and len(lab.server.requests) == calls + 1, f"exit {code} {out!r} {err.strip()}")
        code, out, err = lab.export(1, "copy.csv")
        check("walnut export does not replace a file that exists",
              code == 1 and "File exists" in err and (lab.out / "copy.csv").read_bytes() == expenses, f"exit {code} {out!r} {err.strip()}")
        check("a refused export leaves no temporary file", sorted(path.name for path in lab.out.iterdir()) == ["chart.svg", "copy.csv", "copy.xlsx", "report.md", "server.log"],
              sorted(path.name for path in lab.out.iterdir()))
        code, out, err = lab.export(99, "none.txt")
        check("an unknown artifact ID gives an error and writes no file", code == 1 and not (lab.out / "none.txt").exists() and err.startswith("Walnut · "), f"exit {code} {out!r} {err.strip()}")
        code, out, err = lab.run("export")
        check("walnut export without arguments prints the usage", code == 1 and USAGE in err, f"exit {code} {err.strip()}")
        code, out, err = lab.run("import", "missing.csv")
        check("an import of a missing file names the path", (code, out, err) == (1, "", "Walnut · cannot read missing.csv: No such file or directory (os error 2)\n"), f"exit {code} {out!r} {err.strip()}")
        (lab.work / "notes.bin").write_bytes(b"\x00\x01")
        code, out, err = lab.run("import", "notes.bin")
        check("an import of an unknown format names the formats and saves nothing", code == 1 and FORMS in err and len(lab.saved()[0]) == 6, f"exit {code} {out!r} {err.strip()}")
        (lab.work / "large.txt").write_bytes(b"x" * 8_000_000)
        code, out, err = lab.run("import", "large.txt")
        check("a file of 8,000,000 bytes is saved", code == 0 and out == "7\n" and lab.rows("select length(content) from _artifacts where id=7") == [(8_000_000,)], f"exit {code} {out!r} {err.strip()}")
        (lab.work / "larger.txt").write_bytes(b"x" * 8_000_001)
        code, out, err = lab.run("import", "larger.txt")
        check("a file with one byte more than 8 MB is refused and saves nothing", code == 1 and "file exceeds 8 MB" in err and len(lab.saved()[0]) == 7, f"exit {code} {out!r} {err.strip()}")
    finally:
        lab.close()


def csv():
    lab = Lab()
    try:
        cases = [
            ("a CSV with a byte order mark, CRLF and quoted fields", b'\xef\xbb\xbfID,Note,Amount\r\n1,"a,b\r\nsecond line",1.50\r\n2,"say ""hi""",2\r\n',
             [("1", "a,b\r\nsecond line", "1.50"), ("2", 'say "hi"', "2")], None),
            ("numbers in a CSV stay text", b"ID,Amount,Date\n007,1.50,2026-01-05\n-3,2e3,TRUE\n", [("007", "1.50", "2026-01-05"), ("-3", "2e3", "TRUE")], None),
            ("a CSV row with more fields than its headings", b"a,b,c\n1,2\n1,2,3,4\n", None, "sheet exceeds 20000 rows or has data beyond its headings"),
            ("a CSV with 101 columns", (",".join(f"h{number}" for number in range(101)) + "\n").encode(), None, COLUMNS),
            ("a CSV with bytes that are not UTF-8", b"a,b\n1,\xff\xfe\n", None, "invalid utf-8 sequence of 1 bytes from index 0"),
            ("an empty CSV", b"", None, COLUMNS),
        ]
        identity = 0
        for name, data, rows, reason in cases:
            before = lab.saved()
            (lab.work / "input.csv").write_bytes(data)
            code, out, err = lab.run("import", "input.csv")
            if reason:
                check(f"{name} is refused with a reason and saves nothing", code == 1 and out == "" and f"Walnut · {reason}" in err and lab.saved() == before,
                      f"exit {code} {out!r} {err.strip()} {lab.saved()}")
                continue
            identity += 1
            code, out, err = lab.export(identity, f"copy-{identity}.csv")
            check(name, code == 0 and lab.rows(f"select * from input_{identity}_1") == rows and (lab.out / f"copy-{identity}.csv").read_bytes() == data,
                  f"exit {code} {lab.rows(f'select * from input_{identity}_1')}")
    finally:
        lab.close()


def workbooks():
    lab = Lab()
    try:
        good = workbook([{(0, 0): "ID", (0, 1): "Name", (1, 0): 1, (1, 1): "one", (2, 0): 2.5, (2, 1): "two"}, {(0, 0): "X"}])
        (lab.work / "book.xlsx").write_bytes(good)
        code, out, err = lab.run("import", "book.xlsx")
        check("a workbook with two sheets gives two tables and keeps numbers as numbers",
              (code, out) == (0, "1\tinput_1_1\tinput_1_2\n") and lab.rows("select * from input_1_1") == [(1, "one"), (2.5, "two")] and lab.rows("select * from input_1_2") == [],
              f"exit {code} {out!r} {err.strip()}")
        code, out, err = lab.export(1, "book.xlsx")
        check("the exported workbook is byte for byte the built file", code == 0 and (lab.out / "book.xlsx").read_bytes() == good, f"exit {code} {err.strip()}")
        one = {(0, 0): "X"}
        cases = [
            ("a workbook that is not a ZIP archive", b"this is not a zip file", "invalid Zip archive: Could not find EOCD"),
            ("a ZIP archive without a workbook", archive({"hello.txt": "hello"}), "File not found '_rels/.rels'"),
            ("a workbook with a corrupt member", damaged(good), "CRC32 checksum mismatch"),
            ("a workbook with 21 sheets", workbook([one] * 21), "workbook exceeds 20 sheets"),
            ("a workbook with data in row 20002", workbook([{(0, 0): "X", (20001, 0): "Y"}]), SHEET_LIMIT),
            ("a workbook with data in column 101", workbook([{(0, 0): "X", (1, 100): "Y"}]), SHEET_LIMIT),
            ("a workbook with an empty sheet", workbook([{(0, 0): "X"}, {}]), COLUMNS),
            ("a workbook with more than 32 MB of expanded content", archive({"xl/worksheets/sheet1.xml": b"<worksheet>" + b" " * 32_000_100 + b"</worksheet>"}),
             "expanded workbook exceeds 32 MB"),
        ]
        before = lab.saved()
        for name, data, reason in cases:
            (lab.work / "book.xlsx").write_bytes(data)
            code, out, err = lab.run("import", "book.xlsx")
            check(f"{name} is refused with a reason and saves nothing", code == 1 and out == "" and reason in err and err.startswith("Walnut · ") and lab.saved() == before,
                  f"exit {code} {out!r} {err.strip()}")
        (lab.work / "book.xlsx").write_bytes(good)
        code, out, err = lab.run("import", "book.xlsx")
        check("a valid workbook gets the next ID after refused imports", (code, out) == (0, "2\tinput_2_1\tinput_2_2\n"), f"exit {code} {out!r} {err.strip()}")
    finally:
        lab.close()


if __name__ == "__main__":
    BINARY = Path(sys.argv[1]).resolve(strict=True)
    for scenario in (sources, artifacts, csv, workbooks):
        try:
            scenario()
        except Exception as error:
            check(scenario.__name__, False, f"{type(error).__name__}: {error}")
    print(f"{sum(RESULTS)}/{len(RESULTS)} checks passed")
    sys.exit(0 if RESULTS and all(RESULTS) else 1)
