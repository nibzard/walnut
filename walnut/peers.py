import base64
import json
import re
import sqlite3
import uuid
from contextlib import closing, contextmanager
from pathlib import Path

from . import team
from .workspace import Workspace

KINDS = {"message", "task", "skill", "fact", "artifact"}


def identity(db):
    return db.execute("SELECT id FROM _team_identity").fetchone()[0]


@contextmanager
def remote(path):
    with closing(sqlite3.connect(Path(path).resolve().as_uri() + "?mode=ro", uri=True, timeout=2)) as db:
        db.execute("PRAGMA trusted_schema=OFF")
        yield db


def link(store, name, path, accepts="message", recipients="owner", reply=False):
    if not re.fullmatch(r"[a-zA-Z][a-zA-Z0-9_-]{0,47}", name) or set(accepts.split(",")) - KINDS:
        raise ValueError("use an alias and a comma-separated subset of message,task,skill,fact,artifact")
    if not all(re.fullmatch(r"[a-zA-Z0-9._-]{1,80}", r) for r in recipients.split(",")):
        raise ValueError("use a comma-separated recipient list")
    if reply and "task" not in accepts.split(","):
        raise ValueError("--reply requires inbound tasks")
    path = Path(path).expanduser().resolve(strict=True)
    with remote(path) as other:
        peer = identity(other)
    if peer == identity(store.db):
        raise ValueError("link a distinct workspace, not a copy of this database")
    with store.tx():
        store.db.execute("INSERT INTO _team_peers VALUES (?,?,?,?)", (name, peer, str(path), accepts))
        store.db.execute("INSERT INTO _team_policy VALUES (?,?,?)", (peer, recipients, int(reply)))


def queue(store, sender, target, kind, body):
    name, _, recipient = target.partition(":")
    peer = store.db.execute("SELECT peer FROM _team_peers WHERE name=?", (name,)).fetchone()
    if not peer or not recipient or kind not in KINDS:
        raise ValueError("use a linked alias:recipient and a supported message type")
    key = uuid.uuid4().hex
    store.db.execute(
        "INSERT INTO _team_outbox(id,peer,sender,recipient,kind,body) VALUES (?,?,?,?,?,?)",
        (key, peer[0], sender, recipient, kind, body),
    )
    return key


def share(store, target, kind, key):
    db = store.db
    if kind == "skill":
        value = db.execute("SELECT skill,section,body FROM skills WHERE skill=?", (key,)).fetchall()
    elif kind == "fact":
        value = db.execute(
            "SELECT topic,fact,source,confidence,expires,author FROM _team_facts WHERE id=?", (int(key),)
        ).fetchone()
    elif kind == "artifact":
        name, fmt, data = db.execute(
            "SELECT name,format,content FROM _artifacts WHERE id=?", (int(key),)
        ).fetchone() or (None, None, None)
        value = [name, fmt, base64.b64encode(data).decode()] if data is not None else None
    else:
        raise ValueError("share a skill, fact or artifact")
    if not value:
        raise ValueError("unknown item")
    return queue(store, "owner", target, kind, json.dumps(value))


def accept(store, origin):
    db = store.db
    row = db.execute(
        "SELECT sender,kind,body FROM _team_inbox WHERE origin=? AND accepted IS NULL", (origin,)
    ).fetchone()
    if not row:
        raise ValueError("unknown or already accepted item")
    sender, kind, body = row
    data = json.loads(body)
    if kind == "skill":
        db.executemany("INSERT INTO skills VALUES (?,?,?)", data)
        saved = data[0][0]
    elif kind == "fact":
        topic, fact, source, confidence, expires, author = data
        saved = db.execute(
            "INSERT INTO _team_facts(author,topic,fact,source,confidence,expires) VALUES (?,?,?,?,?,?)",
            (sender + "/" + author, topic, fact, source, confidence, expires),
        ).lastrowid
    elif kind == "artifact":
        name, fmt, content = data
        saved = Workspace(store).save(
            name, fmt, base64.b64decode(content, validate=True), source_url=f"walnut:{sender}/{origin}"
        )
    else:
        raise ValueError("unsupported item")
    db.execute("UPDATE _team_inbox SET accepted=unixepoch() WHERE origin=?", (origin,))
    return saved


def sync(store):
    db = store.db
    here = identity(db)
    received = 0
    errors = []
    for name, peer, path, allowed, recipients in db.execute(
        "SELECT name,peer,path,accepts,recipients FROM _team_peers JOIN _team_policy USING(peer)"
    ).fetchall():
        try:
            with remote(path) as other:
                if (
                    identity(other) != peer
                    or not other.execute(
                        "SELECT 1 FROM _team_peers WHERE peer=? AND path=?", (here, str(Path(store.path).resolve()))
                    ).fetchone()
                ):
                    raise ValueError("peer identity or reciprocal link missing")
                for key, sender, recipient, kind, body in other.execute(
                    "SELECT id,sender,recipient,kind,body FROM _team_outbox WHERE peer=? AND delivered IS NULL ORDER BY rowid",
                    (here,),
                ):
                    if kind not in allowed.split(",") or recipient not in recipients.split(","):
                        continue
                    origin = peer + "/" + key
                    try:
                        with store.tx():
                            if not db.execute(
                                "SELECT 1 FROM _team_peers JOIN _team_policy USING(peer) WHERE peer=? AND accepts=? AND recipients=?",
                                (peer, allowed, recipients),
                            ).fetchone():
                                break
                            author = name + ":" + sender
                            if not db.execute(
                                "INSERT INTO _team_inbox VALUES (?,?,?,?,?,NULL) ON CONFLICT DO NOTHING",
                                (origin, author, recipient, kind, body),
                            ).rowcount:
                                continue
                            if kind == "message":
                                team.send(store, author, recipient, body, origin=origin)
                            if kind == "task":
                                team.spawn(store, author, origin, {"agent": recipient, "task": body})
                            if kind in ("task", "message"):
                                db.execute("UPDATE _team_inbox SET accepted=unixepoch() WHERE origin=?", (origin,))
                        received += 1
                    except (ValueError, sqlite3.Error) as error:
                        errors.append(f"{name}/{key}: {error}")
                pending = db.execute(
                    "SELECT id FROM _team_outbox WHERE peer=? AND delivered IS NULL", (peer,)
                ).fetchall()
                ack = [
                    (key,)
                    for (key,) in pending
                    if other.execute("SELECT 1 FROM _team_inbox WHERE origin=?", (here + "/" + key,)).fetchone()
                ]
                if ack:
                    with store.tx():
                        db.executemany("UPDATE _team_outbox SET delivered=unixepoch() WHERE id=?", ack)
        except (ValueError, OSError, sqlite3.Error) as error:
            errors.append(f"{name}: {error}")
    return {"received": received, "errors": errors}
