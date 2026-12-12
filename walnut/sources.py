import http.client
import ipaddress
import re
import socket
from html.parser import HTMLParser
from urllib.parse import urljoin, urlsplit


class PageText(HTMLParser):
    def __init__(self):
        super().__init__()
        self.parts = []
        self.hidden = set()

    def handle_starttag(self, tag, attrs):
        if tag in {"script", "style", "noscript"}:
            self.hidden.add(tag)

    def handle_endtag(self, tag):
        self.hidden.discard(tag)
        if tag in {"p", "h1", "h2", "li", "section", "div", "br"}:
            self.parts.append("\n")

    def handle_data(self, data):
        if not self.hidden:
            self.parts.append(data)


def fetch(url):
    for _ in range(5):
        parsed = urlsplit(url)
        if parsed.scheme not in {"https", "http"} or not parsed.hostname or parsed.username or parsed.password:
            raise ValueError("use a public HTTP or HTTPS URL")
        tls = parsed.scheme == "https"
        port = 443 if tls else 80
        if parsed.port not in (None, port):
            raise ValueError("use the default HTTP or HTTPS port")
        addresses = socket.getaddrinfo(parsed.hostname, port, type=socket.SOCK_STREAM)
        public = [address[4][0] for address in addresses if ipaddress.ip_address(address[4][0]).is_global]
        if not public:
            raise ValueError("source host has no public address")
        connection = (http.client.HTTPSConnection if tls else http.client.HTTPConnection)(
            parsed.hostname, port, timeout=15
        )
        connection._create_connection = lambda address, *args, ip=public[0]: socket.create_connection(
            (ip, address[1]), *args
        )
        target = parsed.path or "/"
        if parsed.query:
            target += "?" + parsed.query
        try:
            connection.request("GET", target, headers={"User-Agent": "walnut/0.1"})
            response = connection.getresponse()
            if response.status in {301, 302, 303, 307, 308} and response.getheader("Location"):
                url = urljoin(url, response.getheader("Location"))
                continue
            if response.status != 200:
                raise ValueError(f"source returned HTTP {response.status}")
            content_type = response.headers.get_content_type()
            if not (content_type.startswith("text/") or content_type == "application/json"):
                raise ValueError(f"unsupported source format {content_type}")
            raw = response.read(2_000_001)
            if len(raw) > 2_000_000:
                raise ValueError("source exceeds 2 MB")
            text = raw.decode(response.headers.get_content_charset() or "utf-8", errors="replace")
        finally:
            connection.close()
        if content_type == "text/html":
            parser = PageText()
            parser.feed(text)
            text = "\n".join(
                line for part in "".join(parser.parts).splitlines() if (line := re.sub(r"\s+", " ", part).strip())
            )
        return url, text
    raise ValueError("source exceeded the redirect limit")
