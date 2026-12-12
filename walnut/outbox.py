"""The outbox: the agent's only way out. It inserts a row inside its transaction (exactly once); this sends it (at least
once, with the row's key as the idempotency key). Secrets are filled in here, for the hosts they are bound to."""
import json
import re
import urllib.parse
import urllib.request

SECRET = re.compile(r"\{\{secret:(\w+)\}\}")


class NoRedirect(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        return None


OPENER = urllib.request.build_opener(NoRedirect())


def webhook(p, key):
    body = p.get("body")
    data = body.encode() if isinstance(body, str) else json.dumps(body).encode()
    headers = {"Content-Type": "application/json", **{
        name: value for name, value in p.get("headers", {}).items() if name.lower() != "idempotency-key"},
        "Idempotency-Key": key}
    req = urllib.request.Request(p["url"], data, headers, method=p.get("method", "POST"))
    with OPENER.open(req, timeout=30) as r:
        return r.status


HANDLERS = {"webhook": webhook}


def fill(payload, secrets):
    """Put each {{secret:NAME}} in, if the payload's url is on a host the secret is bound to."""
    url = urllib.parse.urlsplit(json.loads(payload).get("url", ""))
    host = url.hostname or ""
    if url.scheme not in {"https", "http"} or not host or url.username or url.password:
        raise ValueError("use an HTTP or HTTPS webhook URL")
    if SECRET.search(payload) and url.scheme != "https":
        raise PermissionError("webhook credentials require HTTPS")

    def sub(m):
        if m[1] not in secrets:
            raise KeyError(f"no secret {m[1]}")
        value, hosts = secrets[m[1]]
        if host not in hosts.split(","):
            raise PermissionError(f"secret {m[1]} is not for {host or 'this payload'}")
        return json.dumps(value)[1:-1]

    return json.loads(SECRET.sub(sub, payload))


def deliver(store, say=print, tries=5):
    secrets = {n: (v, h) for n, v, h in store.db.execute("SELECT name, value, hosts FROM _secrets")}
    values = [re.escape(v) for v, _ in secrets.values() if v]
    redact = lambda s: re.sub("|".join(values), "***", s) if values else s
    sent = 0
    for id, kind, payload, key, attempts in store.db.execute(
            "SELECT id, kind, payload, key, attempts FROM outbox WHERE status = 'pending' ORDER BY id").fetchall():
        try:
            HANDLERS[kind](fill(payload, secrets), key or f"walnut-outbox-{id}")
            status, error, sent = "sent", None, sent + 1
        except Exception as e:
            status, error = ("pending" if attempts + 1 < tries else "failed"), redact(f"{type(e).__name__}: {e}")
            say(f"  outbox {id}: {error}")
        with store.tx():
            store.db.execute("UPDATE outbox SET status = ?, attempts = attempts + 1, error = ? WHERE id = ?", (status, error, id))
    return sent
