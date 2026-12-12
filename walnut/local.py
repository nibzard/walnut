import json
import os
import secrets
import stat
import subprocess
import tempfile
import time
from contextlib import contextmanager, suppress
from pathlib import Path


@contextmanager
def opened(path):
    target = Path(path)
    if target.is_absolute() or any(part.startswith(".") for part in target.parts):
        raise ValueError("use a relative path without hidden names or parent traversal")
    fd = os.open(".", os.O_RDONLY | os.O_DIRECTORY)
    try:
        for index, part in enumerate(target.parts):
            flags = os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_NOCTTY
            if index < len(target.parts) - 1:
                flags |= os.O_DIRECTORY
            child = os.open(part, flags, dir_fd=fd)
            os.close(fd)
            fd = child
        yield fd
    finally:
        os.close(fd)


def fit_page(text, offset, limit, more):
    def page(size):
        if not more and size == len(text):
            return text
        part = text[:size]
        return f"Next byte offset {offset + len(part.encode())}\n{part}"

    low, high = 0, len(text)
    if len(json.dumps(page(high), ensure_ascii=False)) <= limit:
        return page(high)
    while low < high:
        mid = (low + high + 1) // 2
        if len(json.dumps(page(mid), ensure_ascii=False)) <= limit:
            low = mid
        else:
            high = mid - 1
    if not low:
        raise ValueError("increase max_chars or request fewer files")
    return page(low)


def read_local(path, offset=0, *, limit=40000):
    if type(offset) is not int or not 0 <= offset < 2**63:
        raise ValueError("use a non-negative offset within the file")
    with opened(path) as fd:
        mode = os.fstat(fd).st_mode
        if stat.S_ISDIR(mode):
            names = sorted(name for name in os.listdir(fd) if not name.startswith("."))
            page = names[offset : offset + 100]
            return json.dumps({"total": len(names), "entries": page})
        if not stat.S_ISREG(mode):
            raise ValueError("only directories and regular files are supported")
        data = os.pread(fd, 6001, offset)
        if b"\0" in data:
            raise ValueError("use a UTF-8 text file")
        if len(data) > 6000:
            end = 6000
            while end > 5996 and data[end] & 0xC0 == 0x80:
                end -= 1
            return fit_page(data[:end].decode(), offset, limit, True)
        return fit_page(data.decode(), offset, limit, False)


def search_local(query, path=".", context=0):
    if not isinstance(query, str) or not query.strip():
        raise ValueError("give a literal search term")
    if type(context) is not int or not 0 <= context <= 5:
        raise ValueError("use zero to five lines of context")
    term = query.casefold()
    hits = []
    scanned = skipped = 0
    deadline = time.monotonic() + 3
    with opened(path) as root:
        info = os.fstat(root)
        if stat.S_ISREG(info.st_mode):
            if info.st_size > 512_000:
                raise ValueError("use read_local for files over 512000 bytes")
            data = os.read(root, 512_001)
            if b"\0" in data:
                raise ValueError("use a UTF-8 text file")
            lines = data.decode().splitlines()
            for index, line in enumerate(lines):
                if term in line.casefold():
                    start = max(index - context, hits[-1][1] if hits else 0)
                    for n in range(start, min(index + context + 1, len(lines))):
                        hits.append([path, n + 1, lines[n][:180]])
                        if len(hits) == 30:
                            return json.dumps(dict(matches=hits, skipped=0, limited=True))
            return json.dumps(dict(matches=hits, skipped=0, limited=False))
        if not stat.S_ISDIR(info.st_mode) or context:
            raise ValueError("use a file for context or a directory for recursive search")
        for folder, dirs, files, parent in os.fwalk(".", dir_fd=root, follow_symlinks=False):
            if len(hits) >= 30 or time.monotonic() > deadline:
                return json.dumps(dict(matches=hits, skipped=skipped, limited=True))
            dirs[:] = sorted(d for d in dirs if not d.startswith(".") and d not in {"node_modules", "__pycache__"})
            for name in dirs:
                if term in name.casefold() and len(hits) < 30:
                    hits.append([str(Path(path, folder, name)) + "/"])
            for name in sorted(files):
                if len(hits) >= 30 or scanned >= 2000 or time.monotonic() > deadline:
                    return json.dumps(dict(matches=hits, skipped=skipped, limited=True))
                if name.startswith("."):
                    continue
                scanned += 1
                relative = str(Path(path, folder, name))
                if term in name.casefold():
                    hits.append([relative])
                try:
                    info = os.stat(name, dir_fd=parent, follow_symlinks=False)
                    if not stat.S_ISREG(info.st_mode) or info.st_size > 512_000:
                        skipped += 1
                        continue
                    with opened(relative) as fd:
                        data = os.read(fd, 512_001)
                    if b"\0" in data:
                        skipped += 1
                        continue
                    for number, line in enumerate(data.decode().splitlines(), 1):
                        if term in line.casefold():
                            hits.append([relative, number, line[:180]])
                            if len(hits) >= 30:
                                break
                except (OSError, UnicodeError):
                    skipped += 1
    return json.dumps(dict(matches=hits, skipped=skipped, limited=len(hits) >= 30))


def edit_local(approve, path, old, new):
    target = Path(path)
    if not target.name or target.name.startswith(".") or not isinstance(new, str) or not isinstance(old, str):
        raise ValueError("give a visible filename and text")
    with opened(target.parent) as parent:

        def current():
            try:
                fd = os.open(target.name, os.O_RDONLY | os.O_NOFOLLOW | os.O_NONBLOCK | os.O_NOCTTY, dir_fd=parent)
            except FileNotFoundError:
                return None, 0o600
            with os.fdopen(fd, "rb") as stream:
                info = os.fstat(fd)
                if not stat.S_ISREG(info.st_mode) or info.st_size > 1_000_000 or info.st_nlink != 1:
                    raise ValueError("edit a single regular text file up to 1 MB")
                data = stream.read(1_000_001)
                if b"\0" in data or len(data) > 1_000_000:
                    raise ValueError("not a supported text file")
                return data.decode(), info.st_mode & 0o777

        before, mode = current()
        if before is None and old:
            raise ValueError("file missing")
        if before is not None and (not old or before.count(old) != 1):
            raise ValueError("old must match exactly once in an existing file")
        after = new if before is None else before.replace(old, new, 1)
        if before == after or "\0" in after:
            raise ValueError("give a text change")
        if not approve(f"Write {ascii(path)} in {ascii(os.getcwd())}\nReplace {ascii(old)}\nWith {ascii(new)}"):
            raise PermissionError("edit declined")
        tmp = ".walnut-" + secrets.token_hex(12)
        fd = os.open(tmp, os.O_CREAT | os.O_EXCL | os.O_WRONLY, 0o600, dir_fd=parent)
        try:
            with os.fdopen(fd, "wb") as stream:
                stream.write(after.encode())
                stream.flush()
                os.fchmod(fd, mode)
                os.fsync(fd)
            if current() != (before, mode):
                raise ValueError("file changed during approval")
            if before is None:
                os.link(tmp, target.name, src_dir_fd=parent, dst_dir_fd=parent)
            else:
                os.replace(tmp, target.name, src_dir_fd=parent, dst_dir_fd=parent)
        finally:
            with suppress(FileNotFoundError):
                os.unlink(tmp, dir_fd=parent)
    return f"Saved {path}"


def command(approve, argv):
    if not isinstance(argv, list) or not argv or not all(isinstance(s, str) for s in argv):
        raise ValueError("give a list of command arguments")
    if not approve(
        f"Run {ascii(argv)} in {ascii(os.getcwd())}\nFull user access outside this folder. Output goes to the model."
    ):
        raise PermissionError("command declined")
    with tempfile.TemporaryFile() as output:
        try:
            result = subprocess.run(argv, stdin=subprocess.DEVNULL, stdout=output, stderr=subprocess.STDOUT, timeout=20)
        except subprocess.TimeoutExpired as error:
            raise ValueError("command timed out after 20 seconds") from error
        output.seek(0)
        data = output.read(6001)
        return (
            f"Exit {result.returncode}\n"
            + data[:6000].decode(errors="replace")
            + ("\n[truncated]" if len(data) > 6000 else "")
        )
