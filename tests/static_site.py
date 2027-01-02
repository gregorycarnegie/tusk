"""Smoke-test the built dist directory in Chrome: python tests/static_site.py.

Uses only Python's standard library and an installed Chrome/chromedriver
(set CHROMEDRIVER to use another). A fake reader, clipboard and Net2 stand in
for the hardware and the server, so the test needs neither.

The scenarios at the bottom run in order in one page, each carrying on from
where the last one left it.

Pass a directory of Net2 XML files to also verify those templates in Chrome.
"""

import base64
import contextlib
import csv
import functools
import hashlib
import http.server
import io
import json
import os
import shutil
import socket
import subprocess
import sys
import tempfile
import threading
import time
import urllib.request
import xml.etree.ElementTree as ET
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]


def net2_id(file: bytes, name: str) -> str:
    """The ID Net2 gives an image on import: SHA-1 of the file and the ASCII lowercase name."""
    digest = hashlib.sha1(file + name.lower().encode("ascii")).hexdigest().upper()[:38]
    return "-".join(
        [digest[:8], digest[8:16], digest[16:24], digest[24:32], digest[32:]]
    )


def tiff_pixels(data: str):
    """Width, height and RGBA rows of a one-strip LZW TIFF from a Net2 export."""
    tiff = base64.b64decode(data)
    assert tiff[:4] == b"II*\0", "Not a little-endian TIFF"
    ifd = int.from_bytes(tiff[4:8], "little")
    tags = {}
    for i in range(int.from_bytes(tiff[ifd : ifd + 2], "little")):
        entry = tiff[ifd + 2 + 12 * i : ifd + 14 + 12 * i]
        tags[int.from_bytes(entry[:2], "little")] = int.from_bytes(
            entry[8:12], "little"
        ) & (0xFFFF if entry[2:4] == b"\3\0" else 0xFFFFFFFF)
    assert (tags[259], tags[317], tags[338]) == (5, 2, 2), (
        "Expected LZW, predictor 2, alpha"
    )
    width, height = tags[256], tags[257]
    strip = tiff[tags[273] : tags[273] + tags[279]]
    bits, pos, size, table, prev, out = (
        int.from_bytes(strip, "big"),
        0,
        9,
        [],
        -1,
        bytearray(),
    )
    while True:
        code = bits >> (len(strip) * 8 - pos - size) & ((1 << size) - 1)
        pos += size
        if code == 256:
            table, size, prev = [bytes([i]) for i in range(256)] + [b"", b""], 9, -1
            continue
        if code == 257:
            break
        entry = table[code] if code < len(table) else table[prev] + table[prev][:1]
        if prev >= 0:
            table.append(table[prev] + entry[:1])
        out += entry
        prev = code
        if len(table) + 1 == 1 << size and size < 12:
            size += 1
    row = width * 4
    for start in range(0, height * row, row):
        for i in range(start + 4, start + row):
            out[i] = (out[i] + out[i - 4]) & 255
    return width, height, bytes(out)


def tiff_at(data: str, points):
    """RGBA at fractional (x, y) points of an exported TIFF."""
    width, height, rgba = tiff_pixels(data)
    spots = [(int(x * width), int(y * height)) for x, y in points]
    return [list(rgba[(y * width + x) * 4 : (y * width + x) * 4 + 4]) for x, y in spots]


# The reader, its permission prompt and the clipboard. `reader.card` puts a
# card on the reader or lifts it; `reader.uid` swaps in another card. Errors
# the page throws collect in `errors`. `$` is document.getElementById.
FAKE_READER = r"""
window.$ = id => document.getElementById(id);
window.errors = [];
addEventListener('error', e => errors.push(e.message));
addEventListener('unhandledrejection', e => errors.push(String(e.reason)));
window.reader = {
    vendorId: 0x1071, opened: false, card: true, unplugged: false, led: null, assignedSignals: 0,
    async open() { this.opened = true; },
    async sendReport(id, bytes) {
        if (this.unplugged) throw new DOMException('unplugged', 'NotFoundError');
        const key = new TextEncoder().encode('Elephant');
        const op = bytes[3] ^ ((bytes[2] & 128) ? key[bytes[2] % 8] : 0);
        if (op === 0x24) {
            const led = bytes[4] ^ ((bytes[2] & 128) ? key[(bytes[2] + 1) % 8] : 0);
            if (led === 6 && this.led !== 6) this.assignedSignals++;
            this.led = led;
        }
        if (op !== 0xd7 && op !== 0x14) return;
        const frame = uid => {
            const reply = new Uint8Array(37);
            reply.set([2, 37, 0, 16]);
            if (uid) reply.set(uid, 4);
            reply[36] = 255 - (reply.slice(0, 36).reduce((a, b) => a + b, 0) % 256);
            return reply;
        };
        // The Mifare frame captured in src/reader/protocol.rs; an empty read is a valid ACK.
        let reply = new Uint8Array([
            2,37,165,113,53,9,5,85,101,112,104,97,110,116,69,108,
            101,112,104,97,110,116,69,108,101,112,104,97,110,116,69,108,
            101,112,104,97,249
        ]);
        if (op !== 0xd7 || !this.card) reply = frame();
        else if (this.uid) reply = frame(this.uid);
        setTimeout(() => this.oninputreport?.({data: new DataView(reply.buffer)}), 5);
    }
};
window.cancelPicker = true;
Object.defineProperty(navigator, 'hid', {configurable: true, value: {
    async getDevices() { return localStorage.authorized ? [reader] : []; },
    async requestDevice() {
        if (cancelPicker) return [];
        localStorage.authorized = 'true';
        return [reader];
    }
}});
Object.defineProperty(navigator, 'clipboard', {value: {
    async writeText(text) { window.copied = text; }
}});
"""

# A Net2 Local API at https://net2.test. Users 7 and 12 have no portrait or
# card, 8 has both, and 9's access has expired; people added through the API
# get IDs from 40. Every request is recorded in net2.calls. Set net2.token to
# anything else to expire the session.
FAKE_NET2 = r"""
window.net2 = {
    calls: [], queries: [], token: 'T0K',
    cards: {8: ['11111111']}, lost: [], images: {}, created: [],
    departments: [{id: 3, name: 'Year 7'}], edited: {}, permissions: {}, purged: [],
    temporary: {},
};
const realFetch = window.fetch.bind(window);
window.fetch = async (url, init = {}) => {
    const api = 'https://net2.test/api/v1';
    if (!String(url).startsWith(api)) return realFetch(url, init);
    const path = String(url).slice(api.length), method = init.method || 'GET';
    const auth = init.headers && init.headers.get('Authorization');
    const kind = init.headers && init.headers.get('Content-Type');
    const body = !init.body ? null : kind === 'application/json'
        ? JSON.parse(init.body) : Object.fromEntries(new URLSearchParams(init.body));
    net2.calls.push({method, path, body, auth, kind});
    const reply = (status, data) =>
        new Response(data === undefined ? null : JSON.stringify(data), {status});
    const route = (pattern, verb = method) => verb === method && path.match(pattern);

    // Signing in, and renewing with the refresh token.
    if (path === '/authorization/tokens') {
        if (body.grant_type === 'refresh_token') {
            if (body.refresh_token !== 'R3FRESH') return reply(400, {error: 'invalid_grant'});
            net2.token = 'T1K';
            return reply(200, {access_token: 'T1K', refresh_token: 'R3FRESH'});
        }
        if (body.password !== 'right &=%') return reply(400, {message: 'invalid_client'});
        // As the real Net2 with MFA on: a 403 challenge until a code passed
        // within its MFA "days", which never happens with 0 days.
        if (net2.mfa && !(net2.mfaPassed && net2.mfa !== 'zero days')) {
            return reply(403, {error: 'mfa_required', userChallengeTypes: net2.mfaTypes || ['Email'], userChallengeToken: 'CH4LL'});
        }
        return reply(200, {access_token: net2.token, refresh_token: 'R3FRESH'});
    }
    if (path === '/authorization/mfa-request') {
        // App sign-in fails until the operator set the app up in Net2 itself.
        if (body.challengeType === 'App') {
            return net2.appReady ? reply(202, {challengeType: 1, obfuscatedEmail: '', authenticatorAppSetupImage: null})
                : new Response(null, {status: 400});
        }
        return reply(202, {challengeType: 0, obfuscatedEmail: 'g***e@g***.com', authenticatorAppSetupImage: null});
    }
    if (path === '/authorization/mfa-challenge') {
        if (body.challengeToken !== 'CH4LL' || body.code !== '123456') return reply(400, {message: 'Invalid code'});
        net2.mfaPassed = true;
        return new Response(null, {status: 200});
    }
    if (auth !== 'Bearer ' + net2.token) return reply(401, {Message: 'Authorization has been denied'});
    if (method === 'PUT' && path === net2.failPath) return reply(400, {message: 'Test failure'});

    const users = {
        7: {id: 7, firstName: 'Ada', lastName: 'Lovelace', hasImage: false},
        8: {id: 8, firstName: 'Jane', lastName: 'Doe', hasImage: true, expiryDate: '0001-01-01T00:00:00'},
        9: {id: 9, firstName: 'Old', lastName: 'Leaver', hasImage: false, expiryDate: '2020-07-31T23:59:00'},
        12: {id: 12, firstName: 'John', lastName: 'Roe', hasImage: false},
        ...net2.edited,
    };
    for (const id of net2.purged) delete users[id];
    let m;

    // Lists.
    if (route(/^\/departments$/, 'GET')) return reply(200, net2.departments);
    if (route(/^\/departments$/, 'POST')) {
        net2.departments.push({id: 50 + net2.departments.filter(d => d.id >= 50).length, name: body.name});
        return reply(201, net2.departments.at(-1));
    }
    if ((m = route(/^\/departments\/(\d+)$/, 'PUT'))) {
        net2.departments.find(d => d.id === Number(m[1])).name = body.name;
        return reply(200, body);
    }
    if (path === '/departments/3/users') return reply(200, [users[8], users[9], users[12]]);
    if (path === '/accesslevels') return reply(200, [{id: 2, name: 'Car park'}, {id: 1, name: 'Working hours'}]);
    if (path === '/users/customfieldnames') return reply(200, [{id: 14, name: 'Admission number', maxLength: 50}]);
    if (path === '/events/latestunknowntokens?max=20') return reply(200, [
        {id: 90, tokenNumber: 78901234, eventDate: '2027-07-23T08:30:00', where: 'Reception'},
    ]);
    if (path.startsWith('/events?')) return reply(200, [
        {userID: 8, deviceName: 'Reception', eventTime: '2027-07-23T08:00:00', eventDescription: 'Access permitted'},
        {userID: 9, deviceName: 'Side entrance', eventTime: '2027-07-23T09:00:00', eventDescription: 'Wrong person'},
    ]);
    if (path === '/doors') return reply(200, [{id: 42, name: 'Reception'}]);
    if (path.startsWith('/commands/door/')) return reply(200, {output: {
        status: path.endsWith('/open') ? 'CompletedFalied' : 'CompletedOk',
    }});

    // People: read, add, and their department, door permissions and portrait.
    if (route(/^\/users$/, 'GET')) return reply(200, Object.values(users).concat(net2.created));
    if (route(/^\/users$/, 'POST')) {
        const user = {...body, id: 40 + net2.created.length, hasImage: false};
        net2.created.push(user);
        if (net2.deferCreate) await new Promise(resolve => { net2.finishCreate = resolve; });
        if (net2.loseCreateReply) throw new TypeError('Lost creation reply');
        return reply(201, user);
    }
    if ((m = route(/^\/users\/(\d+)$/, 'GET'))) return users[m[1]] ? reply(200, users[m[1]]) : reply(404);
    if ((m = route(/^\/users\/(\d+)$/, 'PUT'))) {
        if (net2.persistManaged) net2.edited[m[1]] = body;
        return reply(200, body);
    }
    if ((m = route(/^\/users\/(\d+)\?purge=true$/, 'DELETE'))) {
        net2.purged.push(Number(m[1]));
        return reply(204);
    }
    if (route(/^\/users\/\d+\/departments$/, 'PUT')) return reply(204);
    if ((m = route(/^\/users\/(\d+)\/departments$/, 'GET'))) return reply(200, net2.userDepartments?.[m[1]] ?? []);
    if ((m = route(/^\/users\/(\d+)\/doorpermissionset$/))) {
        if (method === 'PUT') {
            // A real Net2 can answer 204 and keep less than it was sent.
            if (!net2.ignoreLevels) net2.permissions[m[1]] = body;
            return reply(204);
        }
        return reply(200, net2.permissions[m[1]]);
    }
    if ((m = route(/^\/users\/(\d+)\/image$/, 'GET'))) {
        const photo = net2.previewImages?.[m[1]];
        if (!photo) return reply(404);
        if (init.headers.get('Accept') !== 'image/*') return reply(406);
        const bytes = Uint8Array.from(atob(photo), c => c.charCodeAt(0));
        const image = new Response(bytes, {headers: {'Content-Type': 'image/png'}});
        if (net2.holdPreviewImage) return new Promise(resolve => net2.releasePreviewImage = () => resolve(image));
        return image;
    }
    if ((m = route(/^\/users\/(\d+)\/image$/, 'PUT'))) {
        net2.images[m[1]] = body.base64Data;
        return reply(204);
    }

    // Temporary access.
    if ((m = route(/^\/temporaryAccess\/users\/(\d+)$/, 'POST'))) {
        net2.temporary[m[1]] = body;
        return reply(200, {});
    }
    if ((m = route(/^\/temporaryAccess\/users\/(\d+)$/, 'GET'))) {
        return reply(200, {UserHasTemporaryAccess: m[1] in net2.temporary});
    }
    if (route(/^\/temporaryAccess\/users$/, 'DELETE')) {
        body.forEach(id => delete net2.temporary[id]);
        return reply(204);
    }

    // Cards: list, add, and mark lost.
    if ((m = route(/^\/users\/(\d+)\/tokens$/))) {
        const cards = net2.cards[m[1]] = net2.cards[m[1]] || [];
        if (method === 'POST') {
            if (net2.deferCard) await new Promise(resolve => { net2.finishCard = resolve; });
            cards.push(body.tokenValue);
            if (net2.loseCardReply) throw new TypeError('Lost card reply');
            return reply(201, body);
        }
        return reply(200, cards.map((tokenValue, i) =>
            ({id: i + 1, tokenType: 'ProxCard', tokenValue, isLost: net2.lost.includes(tokenValue)})));
    }
    if ((m = route(/^\/users\/(\d+)\/tokens\/(\d+)$/, 'PUT'))) {
        // As the real Net2 does: the body must name the token in the path.
        if (body.id !== Number(m[2])) {
            return reply(400, {message: 'Id of the token must match the token you are updating'});
        }
        if (body.isLost) net2.lost.push(net2.cards[m[1]][m[2] - 1]);
        return reply(200, body);
    }

    // Who holds a card, through the raw SQL endpoint.
    if ((m = route(/^\/customquery\/querydb\?query=(.*)$/, 'GET'))) {
        const sql = decodeURIComponent(m[1]);
        net2.queries.push(sql);
        if (sql.includes('[LastAccessTime]')) {
            return reply(200, [{lastaccesstime: '2027-07-23T08:00:00', lastarea: 'Library'}]);
        }
        const card = sql.match(/WHERE \[c\]\.\[CardNumber\] = (\d+) /)[1];
        return reply(200, Object.entries(net2.cards)
            .filter(([, cards]) => cards.includes(card))
            .map(([id]) => ({
                lost: net2.lost.includes(card), userid: +id, firstname: users[id].firstName,
                middlename: null, surname: users[id].lastName, department: 'Year 7',
            })));
    }
    return reply(404);
};
"""

FAKE_BROWSER = FAKE_READER + FAKE_NET2

# What the number shows with no card on the reader.
BLANK = "--------"


def csv_text(rows: list[list[str]]) -> str:
    text = io.StringIO(newline="")
    csv.writer(text).writerows(rows)
    return text.getvalue()


def csv_rows(text: str) -> list[list[str]]:
    return list(csv.reader(io.StringIO(text)))


def free_port() -> int:
    with socket.socket() as sock:
        sock.bind(("127.0.0.1", 0))
        return sock.getsockname()[1]


class Browser:
    """One Chrome session, driven over WebDriver."""

    def __init__(self, port: int, downloads: Path):
        self.port = port
        self.downloads = downloads
        self.session = None

    def request(self, method: str, path: str, data: dict | None = None):
        body = None if data is None else json.dumps(data).encode()
        req = urllib.request.Request(
            f"http://127.0.0.1:{self.port}{path}",
            data=body,
            method=method,
            headers={"Content-Type": "application/json"},
        )
        with urllib.request.urlopen(req, timeout=20) as response:
            return json.load(response)["value"]

    def command(self, path: str, data: dict):
        return self.request("POST", f"/session/{self.session}/{path}", data)

    def cdp(self, cmd: str, params: dict | None = None):
        return self.command("goog/cdp/execute", {"cmd": cmd, "params": params or {}})

    def js(self, script: str):
        return self.command("execute/sync", {"script": script, "args": []})

    def wait(self, expression: str, timeout: float = 8):
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline:
            if self.js("return " + expression):
                return
            time.sleep(0.05)
        raise AssertionError(
            f"Timed out: {expression}; errors: {self.js('return window.errors')}"
        )

    # Elements by id.

    def text(self, id: str) -> str:
        return self.js(f"return $('{id}').textContent")

    def click(self, *ids: str):
        for id in ids:
            self.js(f"$('{id}').click()")

    def shown(self, id: str):
        """Wait for a tool, panel or row to appear."""
        self.wait(f"!$('{id}').hidden")

    def wait_text(self, id: str, expected: str):
        self.wait(f"$('{id}').textContent === {json.dumps(expected)}")

    def wait_contains(self, id: str, part: str):
        self.wait(f"$('{id}').textContent.includes({json.dumps(part)})")

    def wait_starts(self, id: str, start: str):
        self.wait(f"$('{id}').textContent.startsWith({json.dumps(start)})")

    # The reader.

    def tap(self, uid: str | None = None):
        """Put a card on the reader: the captured one, or one with this UID."""
        uid = f"reader.uid = {list(bytes.fromhex(uid))};" if uid else ""
        self.js(f"{uid} reader.card = true")

    def lift(self):
        self.js("reader.card = false")
        self.wait_text("number", BLANK)

    # Files in and out.

    def upload(self, field: str, name: str, content: str):
        """Choose a text file in a file picker, as the operator would."""
        self.js(f"""
            const transfer = new DataTransfer();
            transfer.items.add(new File([{json.dumps(content)}], {json.dumps(name)}, {{type: 'text/csv'}}));
            const input = $('{field}');
            input.files = transfer.files;
            input.dispatchEvent(new Event('change', {{bubbles: true}}));
        """)
        self.wait(f"!$('{field}').disabled")

    def choose_files(self, field: str, files: str):
        """Choose files built in the page. `files` is JS: a list of [blob, name]."""
        self.js(f"""
            const transfer = new DataTransfer();
            for (const [blob, name] of {files}) transfer.items.add(new File([blob], name));
            const input = $('{field}');
            input.files = transfer.files;
            input.dispatchEvent(new Event('change'));
        """)

    def download_path(self, name: str) -> Path:
        path = self.downloads / name
        deadline = time.monotonic() + 8
        while time.monotonic() < deadline:
            if path.exists():
                return path
            time.sleep(0.05)
        raise AssertionError(f"Download missing: {path}")

    def downloaded(self, name: str) -> list[list[str]]:
        return csv_rows(self.download_path(name).read_text(encoding="utf-8-sig"))

    def fits_desktop_and_phone(
        self, name: str, height: int, scroll_to: str | None = None
    ):
        """No sideways scrolling at either width. Keeps screenshots in target/."""
        for width, label in [(1100, "desktop"), (390, "mobile")]:
            self.cdp(
                "Emulation.setDeviceMetricsOverride",
                {
                    "width": width,
                    "height": height,
                    "deviceScaleFactor": 1,
                    "mobile": False,
                },
            )
            if scroll_to:
                self.js(f"$('{scroll_to}').scrollIntoView()")
            assert self.js(
                "return document.documentElement.scrollWidth <= innerWidth"
            ), (name, label)
            png = base64.b64decode(
                self.request("GET", f"/session/{self.session}/screenshot")
            )
            (ROOT / "target" / f"{name}-{label}.png").write_bytes(png)
        self.cdp("Emulation.clearDeviceMetricsOverride")


class QuietHandler(http.server.SimpleHTTPRequestHandler):
    """Serves the site without a log line per request."""

    def log_message(self, format: str, *args: object) -> None:
        pass


class QuietServer(http.server.ThreadingHTTPServer):
    """Chrome drops connections when the test reloads the page; that is not
    a failure worth a traceback."""

    def handle_error(self, request, client_address):
        if not isinstance(sys.exc_info()[1], ConnectionError):
            super().handle_error(request, client_address)


@contextlib.contextmanager
def serve(dist: Path):
    """The built site under /tusk/, as GitHub Pages serves it, and a
    scratch directory beside it."""
    with tempfile.TemporaryDirectory() as directory:
        shutil.copytree(dist, Path(directory) / "tusk")
        handler = functools.partial(QuietHandler, directory=directory)
        server = QuietServer(("127.0.0.1", 0), handler)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        try:
            yield f"http://127.0.0.1:{server.server_port}/tusk/", Path(directory)
        finally:
            server.shutdown()
            server.server_close()


@contextlib.contextmanager
def chrome(downloads: Path):
    """Headless Chrome with the fakes in every page, saving downloads to
    `downloads`."""
    port = free_port()
    driver = subprocess.Popen(
        [os.environ.get("CHROMEDRIVER", "chromedriver"), f"--port={port}"],
        stdout=subprocess.DEVNULL,
        stderr=subprocess.DEVNULL,
        creationflags=getattr(subprocess, "CREATE_NO_WINDOW", 0),
    )
    browser = Browser(port, downloads)
    try:
        for _ in range(100):
            try:
                browser.request("GET", "/status")
                break
            except OSError:
                if driver.poll() is not None:
                    raise RuntimeError("chromedriver exited before starting")
                time.sleep(0.05)
        browser.session = browser.request(
            "POST",
            "/session",
            {
                "capabilities": {
                    "alwaysMatch": {
                        "browserName": "chrome",
                        "goog:chromeOptions": {
                            "args": [
                                "--headless=new",
                                "--no-sandbox",
                                "--disable-dev-shm-usage",
                            ]
                        },
                    }
                }
            },
        )["sessionId"]
        browser.cdp("Page.addScriptToEvaluateOnNewDocument", {"source": FAKE_BROWSER})
        browser.cdp(
            "Browser.setDownloadBehavior",
            {"behavior": "allow", "downloadPath": str(downloads)},
        )
        yield browser
    finally:
        try:
            if browser.session:
                browser.request("DELETE", f"/session/{browser.session}")
        finally:
            driver.terminate()
            driver.wait(timeout=10)


# The scenarios, in the order they run.


def reading_and_copying_a_card(b: Browser):
    b.wait_text("message", "Not connected")
    assert b.js("return $('copy-number').disabled")
    b.click("connect")
    b.wait_text("message", "No reader selected")
    b.js("cancelPicker = false")
    b.click("connect")
    b.wait_text("number", "34935097")
    assert b.text("hex") == "5B7D4039"
    for control, expected in [("copy-number", "34935097"), ("copy-hex", "5B7D4039")]:
        b.click(control)
        b.wait(
            f"window.copied === '{expected}' && $('{control}').dataset.copied === 'true'"
        )
    # The theme survives a reload, and the reader reconnects by itself.
    b.click("theme")
    theme = b.js("return document.documentElement.dataset.theme")
    b.command("refresh", {})
    b.wait_text("number", "34935097")
    assert b.js("return document.documentElement.dataset.theme") == theme
    b.lift()
    assert b.js("return $('copy-number').disabled && $('hex').hidden")


def batch_assign_from_a_spreadsheet(b: Browser):
    # The real file picker handler and download, in the built site.
    b.js("location.hash = 'batch'")
    b.shown("batch-tool")
    source_rows = [
        ["Surname", "First name", "Card Number", "Notes", "User ID"],
        ["Doe", "John", "", 'Comma, quote " and\nnewline', "001"],
        ["Dawkins", "Jane", "", "", "002", ""],
        ["<img src=x onerror=alert(1)>", "Éva", "00012345", "keep", "003"],
        ["Student", "Absent", "", "skip", "004"],
    ]
    b.upload("batch-file", "students.csv", csv_text(source_rows))
    assert b.js("return $('batch-format').value") == "decimal"
    assert b.text("batch-prompt") == "Next: John Doe"
    assert b.js("return document.querySelectorAll('#batch-rows img').length") == 0

    b.click("batch-start")
    b.tap()
    b.wait_contains("batch-progress", "1 assigned")
    b.wait("reader.assignedSignals === 1")
    assert b.js(
        "return !dispatchEvent(new Event('beforeunload', {cancelable: true}))"
    ), "unsaved work warns"
    time.sleep(0.8)  # A held card must not go to the next people too.
    assert "Jane Dawkins" in b.text("batch-prompt")
    # Once, as Net2 does: repeated, the real reader stayed lit for minutes.
    assert (
        b.js("return reader.assignedSignals") == 1 and b.js("return reader.led") == 10
    )
    b.lift()
    b.wait("reader.led === 10")
    signals = b.js("return reader.assignedSignals")
    b.tap()
    b.wait_contains("batch-notice", "already belongs to John Doe")
    assert b.js("return reader.led") == 10
    assert b.js("return reader.assignedSignals") == signals
    b.tap("5B7D403B")
    b.wait_contains("batch-progress", "2 assigned")
    b.wait(f"reader.assignedSignals === {signals + 1}")
    b.fits_desktop_and_phone("batch", 900, scroll_to="batch-session")

    # Paused, a tap changes nothing; skip, undo and skip again, then download.
    b.click("batch-pause")
    b.tap("5B7D403C")
    b.wait_text("number", "34935100")
    assert "2 assigned" in b.text("batch-progress")
    b.click("batch-skip")
    b.wait_contains("batch-prompt", "Queue complete")
    b.click("batch-undo")
    b.wait("reader.led === 10")
    assert b.text("batch-prompt") == "Next: Absent Student"
    b.click("batch-skip", "batch-download")
    expected = [row.copy() for row in source_rows]
    expected[1][2], expected[2][2] = "34935097", "34935099"
    assert b.downloaded("students-cards.csv") == expected
    assert b.js(
        "return dispatchEvent(new Event('beforeunload', {cancelable: true}))"
    ), "saved work does not warn"

    # A file that cannot be a queue keeps the one already loaded.
    b.upload("batch-file", "bad.csv", "Name,Card Number\nWrong,123\n")
    assert "First name" in b.text("batch-error")
    assert "2 assigned" in b.text("batch-progress")

    # Other headings for the same columns are matched; a column no heading
    # names is picked by hand, and the queue is rebuilt from it.
    b.upload("batch-file", "tabs.tsv", "Forename\tFAMILY_NAME\tTag\nAda\tLovelace\t\n")
    assert b.text("batch-error") == "Pick the Card Number column."
    assert b.js("return $('batch-columns').open")
    b.js("""const card = document.querySelectorAll('#batch-map select')[2];
            card.value = '2';
            card.dispatchEvent(new Event('change', {bubbles: true}));""")
    b.wait_text("batch-prompt", "Next: Ada Lovelace")

    # Existing numbers are kept by default; replacing them is asked for.
    sample = (ROOT / "tests" / "fixtures" / "net2-import.csv").read_text(
        encoding="utf-8"
    )
    b.upload("batch-file", "sample.csv", sample)
    assert "1 kept" in b.text("batch-progress")
    b.js("$('batch-replace').checked = true; $('batch-format').value = 'hex'")
    b.upload("batch-file", "hex.csv", sample)
    b.click("batch-start")
    time.sleep(0.6)  # The card already on the reader at the start is not taken.
    assert "0 assigned" in b.text("batch-progress")
    b.lift()
    b.tap()
    b.wait_contains("batch-progress", "1 assigned")
    b.click("batch-download")
    sample_rows = csv_rows(sample)
    sample_rows[1][3] = "5B7D403C"
    assert b.downloaded("hex-cards.csv") == sample_rows


SHEET_OPEN = "$('net2-panel').matches(':popover-open')"


def signing_in_to_net2(b: Browser):
    # The sign-in sheet opens from any tab; on Read a card the holder pane
    # offers it too.
    b.js("location.hash = 'reader'")
    b.shown("reading")
    assert b.js(f"return !{SHEET_OPEN} && $('owner').hidden")
    b.click("owner-connect")
    b.wait(SHEET_OPEN)
    b.js("$('net2-panel').hidePopover()")

    b.js("window.confirm = () => true; location.hash = 'portraits'")
    b.shown("portrait-tool")
    # The reader and Net2 links stay in view on every tab.
    assert b.js("return !$('reader-panel').hidden && !$('net2-open').hidden")

    def sign_in(password: str, user: str = "System engineer"):
        fields = {
            "net2-server": "https://NET2.test/",
            "net2-client": "client",
            "net2-user": user,
            "net2-password": password + " &=%",
        }
        b.js(f"""
            if (!{SHEET_OPEN}) $('net2-open').click();
            for (const [id, value] of Object.entries({json.dumps(fields)})) $(id).value = value;
            $('net2-connect').click();
        """)

    sign_in("wrong")
    b.wait_contains("net2-message", "ClientID")
    # The sheet covers the status bar, so it repeats the refusal and stays open.
    assert b.js(f"return {SHEET_OPEN}")
    assert "ClientID" in b.text("net2-problem")
    assert b.js("return $('net2-password').value") == ""
    # A JSON sign-in needs a CORS preflight, which Net2's rate limit refuses.
    assert b.js("return net2.calls[0].kind") == "application/x-www-form-urlencoded"

    # An operator with MFA: Net2 answers the password with a challenge, Tusk
    # asks Net2 to email the code, and the code finishes signing in.
    # App MFA: Net2 refuses until the app is set up in the Net2 desktop app.
    b.js("net2.mfa = 'on'; net2.mfaTypes = ['App']")
    sign_in("right")
    b.wait_contains("net2-problem", "Net2 desktop app")
    assert b.js("return $('net2-mfa').hidden && !$('net2-form').hidden")
    b.js("net2.appReady = true")
    sign_in("right")
    b.wait("!$('net2-mfa').hidden")
    assert "authenticator app" in b.text("net2-mfa-hint")
    b.click("net2-mfa-back")
    assert b.js("return $('net2-mfa').hidden && !$('net2-form').hidden")
    b.js("delete net2.mfaTypes")

    # With 0 days Net2 asks again even after a right code; Tusk says why.
    b.js("net2.calls = []; net2.mfa = 'zero days'")
    sign_in("right")
    b.wait("!$('net2-mfa').hidden")
    b.js("$('net2-code').value = '123456'; $('net2-verify').click()")
    b.wait_contains("net2-problem", "at least 1")
    assert b.js("return $('net2-mfa').hidden && !$('net2-form').hidden")

    b.js("net2.calls = []; net2.mfa = 'on'; net2.mfaPassed = false")
    sign_in("right")
    b.wait("!$('net2-mfa').hidden")
    assert b.js("return $('net2-form').hidden")
    assert "emailed a sign-in code to g***e@g***.com" in b.text("net2-mfa-hint")
    assert b.js("return net2.calls.map(c => [c.path, c.body, c.kind])")[1:] == [
        [
            "/authorization/mfa-request",
            {"challengeToken": "CH4LL", "challengeType": "Email"},
            "application/x-www-form-urlencoded",
        ]
    ]
    b.js("$('net2-code').value = '000000'; $('net2-verify').click()")
    b.wait_contains("net2-problem", "didn’t accept that code")
    assert b.js("return !$('net2-mfa').hidden && $('net2-code').value === ''")
    b.js("$('net2-code').value = ' 123456 '; $('net2-verify').click()")
    b.wait_text("net2-message", "Connected to https://net2.test")
    last = b.js("return net2.calls.findLast(c => c.path === '/authorization/tokens')")
    assert last["body"]["challenge_token"] == "CH4LL", last
    assert last["body"]["password"] == "right &=%"
    b.click("net2-disconnect")
    b.js("net2.mfa = false")

    # Without MFA, sign-in is the one request it always was.
    b.js("net2.calls = []")
    sign_in("right")
    b.wait_text("net2-message", "Connected to https://net2.test")
    assert b.js("return net2.calls.map(c => c.path)") == [
        "/authorization/tokens",
        "/departments",
    ]
    assert "challenge_token" not in b.js("return net2.calls[0].body")
    assert b.js(
        f"return $('net2-form').hidden && $('net2-mfa').hidden && !{SHEET_OPEN}"
    )
    assert b.js("return $('net2-open').hidden && !$('net2-disconnect').hidden")


def uploading_portraits(b: Browser):
    # A JPG goes up as it is. A PNG is converted: Net2 shows nothing for one.
    # A wide WebP is converted and shrunk; junk named like an image is refused.
    b.js("""const wide = document.createElement('canvas');
            wide.width = 3000; wide.height = 600;
            wide.getContext('2d').fillRect(0, 0, 100, 100);
            wide.toBlob(blob => window.webp = blob, 'image/webp');
            const small = document.createElement('canvas');
            small.width = 10; small.height = 10;
            small.toBlob(blob => window.png = blob, 'image/png');
            small.toBlob(blob => blob.arrayBuffer().then(bytes => {
                window.jpeg = blob;
                window.jpegBase64 = btoa(String.fromCharCode(...new Uint8Array(bytes)));
            }), 'image/jpeg');""")
    b.wait("window.webp && window.png && window.jpegBase64")
    b.choose_files(
        "portrait-files",
        """[
        [jpeg, '7.jpg'], [png, '8.png'], [png, '007.png'], [webp, '12.webp'], ['not an image', '9.jpg'],
    ]""",
    )
    b.wait(
        "document.querySelectorAll('#portrait-rows tr').length === 5 && !$('portrait-review').disabled"
    )
    problems = "[...document.querySelectorAll('#portrait-rows tr')].map(row => !!row.querySelector('.problem'))"
    assert b.js(f"return {problems}") == [False, False, True, False, True]
    note = "document.querySelector('#portrait-rows tr:nth-child({}) .{}')"
    assert not b.js(f"return {note.format(1, 'converted')}")
    assert (
        b.js(f"return {note.format(2, 'converted')}.textContent")
        == "Converted to JPG, 10×10"
    )
    assert (
        b.js(f"return {note.format(4, 'converted')}.textContent")
        == "Converted to JPG, 1200×240"
    )
    assert "cannot open" in b.js(f"return {note.format(5, 'problem')}.textContent")

    b.click("portrait-review")
    b.wait_starts("portrait-notice", "Checked")
    assert (
        b.js(
            "return document.querySelector('#portrait-rows tr td:nth-child(3)').textContent"
        )
        == "Ada Lovelace"
    )
    assert b.text("portrait-upload") == "Upload 2 portraits"
    b.click("portrait-upload")
    b.wait_starts("portrait-notice", "Done. 2 of 2")
    assert b.js("return Object.keys(net2.images)") == ["7", "12"]
    # Within Net2's limits the file goes up byte for byte; the WebP as a JPEG.
    assert b.js("return net2.images[7] === jpegBase64")
    assert b.js("return net2.images[12]").startswith("/9j/")


# Each row's result on Add people, and whether it offers Add anyway.
RESULTS = "[...document.querySelectorAll('#people-rows td:last-child > span')].map(span => span.textContent)"
OFFERED = (
    "[...document.querySelectorAll('#people-rows .anyway')].map(label => !label.hidden)"
)


def warns_before_leaving(b: Browser) -> bool:
    return b.js("""
        const event = new Event('beforeunload', {cancelable: true});
        window.dispatchEvent(event);
        return event.defaultPrevented;
    """)


def adding_people(b: Browser):
    b.js("location.hash = 'people'")
    b.shown("people-tool")
    assert b.js("return $('people-signin').hidden"), "signed in already"
    b.upload(
        "people-file",
        "people.csv",
        csv_text(
            [
                [
                    "Forename",
                    "Surname",
                    "Dept",
                    "Access level",
                    "Expiry",
                    "Admission number",
                    "Photo",
                    "Active",
                ],
                [
                    "Riya",
                    "Patel",
                    "year 7",
                    "working hours",
                    "31/07/2027",
                    "A1",
                    r"C:\photos\Riya.PNG",
                    "16/10/2026",
                ],
                ["Ada", "Lovelace", "", "", "", "", "", ""],
                ["Tom", "Hall", "Year 9", "", "", "", "", ""],
                ["Sam", "Lee", "", "", "", "", "sam.jpg", ""],
                ["Kim", "Wu", "", "", "07/31/2027", "", "", ""],
                ["riya", "PATEL", "", "", "", "", "", ""],
                ["Zoe", "King", "", "Night shift", "", "", "", ""],
            ]
        ),
    )
    b.wait("document.querySelectorAll('#people-rows tr').length === 7")
    assert b.js("return $('people-results').disabled")
    assert not warns_before_leaving(b)
    # Net2's own name for custom field 14 is what the column matched.
    pickers = "document.querySelectorAll('#people-map select')"
    assert b.js(
        "return [...document.querySelectorAll('#people-map label')].at(-1).textContent"
    ).startswith("Admission number")
    assert b.js(f"return {pickers}[13].value") == "5"
    assert b.js(f"return {pickers}[1].selectedOptions[0].textContent") == "Not used"
    assert b.js(f"return {pickers}[5].value") == ""
    b.js(
        f"{pickers}[5].value = '7'; {pickers}[5].dispatchEvent(new Event('change', {{bubbles: true}}))"
    )
    preview = "[...document.querySelector('#people-rows tr').children].map(td => td.textContent)"
    assert b.js(f"return {preview}")[3:6] == [
        "working hours",
        "16/10/2026",
        "31/07/2027",
    ]

    b.choose_files("people-photos", "[[png, 'riya.png']]")
    b.click("people-check")
    b.wait_starts("people-notice", "Checked: 1 ready, 6 held back")
    assert b.js(f"return {preview}")[3:6] == [
        "Working hours",
        "2026-10-16",
        "2027-07-31",
    ]
    assert b.js(
        "return [...document.querySelector('#people-rows tr:nth-child(2)').children].slice(3, 6).map(td => td.textContent)"
    ) == ["", "", ""]
    assert (
        b.js(
            "return document.querySelector('#people-rows tr:nth-child(5) td:nth-child(6)').textContent"
        )
        == "07/31/2027"
    )
    results = b.js(f"return {RESULTS}")
    assert results[4].startswith("Expiration date:"), results
    assert results == [
        "Ready",
        "Same name as user 7 in Net2.",
        "Net2 has no department Year 9.",
        "No photo called sam.jpg was chosen.",
        results[4],
        "Same name as row 2.",
        "Net2 has no access level Night shift.",
    ], results
    # Only a name match can be added anyway.
    assert b.js(f"return {OFFERED}") == [False, True, False, False, False, True, False]
    b.fits_desktop_and_phone("people", 1400)

    # The Ada Lovelace in the sheet is someone else: add her anyway.
    b.js("document.querySelector('#people-rows tr:nth-child(2) .anyway input').click()")
    b.wait_text("people-create", "Add 2 people to Net2")
    b.js("window.asked = []; window.confirm = question => (asked.push(question), true)")
    b.click("people-create")
    b.wait_starts("people-notice", "Done. 2 of 2 added")
    assert "1 of them share a name" in b.js("return asked[0]"), b.js("return asked")
    b.js("window.confirm = () => true")

    assert b.js("return net2.created.map(user => user.id)") == [40, 41]
    assert b.js("return net2.created[0]") == {
        "firstName": "Riya",
        "middleName": "",
        "lastName": "Patel",
        "isAlarmUser": False,
        "expiryDate": "2027-07-31T23:59:00",
        "customFields": [{"id": 14, "value": "A1"}],
        "activateDate": "2026-10-16T00:00:00",
        "id": 40,
        "hasImage": False,
    }
    # Then her department, access level and portrait, in that order.
    writes = b.js(
        r"return net2.calls.filter(c => /^\/users\/4\d\//.test(c.path)).map(c => [c.method, c.path, c.body])"
    )
    assert [w[:2] for w in writes] == [
        ["PUT", "/users/40/departments"],
        ["PUT", "/users/40/doorpermissionset"],
        ["PUT", "/users/40/image"],
    ], writes
    assert writes[0][2] == {"id": 3, "name": "Year 7"}, writes
    assert writes[1][2] == {"accessLevels": [1], "individualPermissions": []}, writes
    assert b.js("return net2.images[40]").startswith("/9j/")
    assert b.js(f"return {RESULTS}")[:2] == ["Added as user 40.", "Added as user 41."]

    b.click("people-download")
    people_back = b.downloaded("people-net2.csv")
    assert [row[-1] for row in people_back[:4]] == ["User ID", "40", "41", ""], (
        people_back
    )
    assert warns_before_leaving(b), "the reimport CSV omits outcome messages"
    b.click("people-results")
    assert b.downloaded("people-results.csv") == [
        ["Sheet row", "Name", "User ID", "Result"],
        ["2", "Riya Patel", "40", "Added as user 40."],
        ["3", "Ada Lovelace", "41", "Added as user 41."],
    ]
    assert not warns_before_leaving(b)

    # Run again from the download: nobody is added twice, and the repeated
    # Riya now matches the one just added.
    b.upload("people-file", "people-net2.csv", csv_text(people_back))
    b.wait("document.querySelectorAll('#people-rows tr').length === 7")
    b.click("people-check")
    b.wait_starts("people-notice", "Checked: 0 ready")
    results = b.js(f"return {RESULTS}")
    assert results[:2] == ["Already added: user 40.", "Already added: user 41."], (
        results
    )
    assert results[5] == "Same name as user 40 in Net2.", results
    assert b.js(f"return {OFFERED}")[:2] == [False, False]
    assert b.js("return $('people-create').disabled")


def keeping_people_import_results(b: Browser):
    sheet = [
        ["First name", "Surname", "Department", "Access level", "PIN"],
        ["Mary", "Hall", "Year 7", "Working hours", "9876"],
    ]
    b.upload("people-file", "partial.csv", csv_text(sheet))
    b.click("people-check")
    b.wait_starts("people-notice", "Checked: 1 ready")
    b.js("net2.failPath = '/users/42/doorpermissionset'; net2.deferCreate = true")
    b.click("people-create")
    b.wait("!!net2.finishCreate")
    assert warns_before_leaving(b), "protect the import before Net2 replies"
    assert b.js(
        "return $('people-file').disabled && $('people-create').disabled && $('people-results').disabled"
    )
    b.js("delete net2.deferCreate; net2.finishCreate(); delete net2.finishCreate")
    b.wait_starts("people-notice", "Done. 1 of 1 added")
    result = b.js(f"return {RESULTS}[0]")
    assert "No access levels:" in result and "Test failure" in result, result
    assert warns_before_leaving(b)
    assert "9876" not in b.text("people-rows"), "PINs are not previewed"

    b.js(
        "window.asked = []; window.confirm = question => (asked.push(question), false)"
    )
    b.upload("people-file", "replacement.csv", csv_text(sheet))
    b.wait_starts("people-notice", "Kept the current sheet")
    assert len(b.js("return asked")) == 1
    assert b.js(f"return {RESULTS}[0]") == result
    assert warns_before_leaving(b)
    # Checking again must not overwrite the recorded creation outcome.
    b.click("people-check")
    b.wait_starts("people-notice", "Checked: 0 ready")
    b.click("people-results")
    assert b.downloaded("partial-results.csv") == [
        ["Sheet row", "Name", "User ID", "Result"],
        ["2", "Mary Hall", "42", result],
    ], "report contains outcomes, without PINs or other source columns"
    assert not warns_before_leaving(b)
    b.fits_desktop_and_phone("people-results", 1400)

    # Net2 creates the user but its response is lost: no ID, no automatic retry.
    b.js(
        "window.confirm = () => true; delete net2.failPath; net2.loseCreateReply = true"
    )
    b.upload(
        "people-file",
        "uncertain.csv",
        csv_text(
            [
                ["First name", "Surname"],
                ["Eve", "Young"],
                ["Not", "Attempted"],
            ]
        ),
    )
    b.click("people-check")
    b.wait_starts("people-notice", "Checked: 2 ready")
    b.click("people-create")
    b.wait_starts("people-notice", "Stopped. 0 of 2 added")
    assert b.js("return net2.created.length") == 4
    assert b.js("return $('people-download').disabled && !$('people-results').disabled")
    assert warns_before_leaving(b)
    uncertain = b.js(f"return {RESULTS}[0]")
    b.click("people-results")
    assert b.downloaded("uncertain-results.csv") == [
        ["Sheet row", "Name", "User ID", "Result"],
        ["2", "Eve Young", "", uncertain],
    ]
    assert not warns_before_leaving(b)

    # A failed download must leave the warning in place; accepting replacement clears it.
    b.js("delete net2.loseCreateReply")
    b.click("people-create")
    b.wait_starts("people-notice", "Done. 1 of 1 added")
    b.js(
        "window.realObjectURL = URL.createObjectURL; URL.createObjectURL = () => { throw Error('Download failed'); }"
    )
    b.click("people-results")
    b.wait_text("people-notice", "Could not create a download link.")
    assert warns_before_leaving(b)
    b.js(
        "URL.createObjectURL = realObjectURL; window.asked = []; window.confirm = question => (asked.push(question), true)"
    )
    b.upload("people-file", "replacement.csv", csv_text(sheet))
    assert len(b.js("return asked")) == 1
    assert not warns_before_leaving(b)
    assert b.js("return $('people-results').disabled")


def saving_cards_straight_to_net2(b: Browser):
    b.js("""location.hash = 'batch';
            $('batch-source').value = 'net2';
            $('batch-source').dispatchEvent(new Event('change'));""")
    b.wait(
        "!$('batch-net2').hidden && document.querySelectorAll('#batch-department option').length === 2"
    )
    assert b.js("return $('batch-format').disabled && $('batch-csv').hidden")
    assert b.js("return $('batch-token-type').value") == "ProxIsoCardWithoutMagstripe"
    b.js(
        "$('batch-token-type').value = 'Keyfob'; $('batch-token-type').dispatchEvent(new Event('change'))"
    )
    assert b.js("return localStorage.getItem('batch-token-type')") == "Keyfob"

    # A department made in Net2 after signing in appears when the page
    # regains focus, and the one already chosen stays chosen.
    b.js("""$('batch-department').value = '3';
            net2.departments.push({id: 4, name: 'Tusk test'});
            dispatchEvent(new Event('focus'));""")
    b.wait("document.querySelectorAll('#batch-department option').length === 3")
    assert b.js("return $('batch-department').value") == "3"

    # Net2 expires the session; loading renews it once and carries on.
    b.js("""net2.token = 'EXPIRED';
            $('batch-replace').checked = false;
            $('batch-department').value = '3';""")
    b.click("batch-load")
    b.wait_text("batch-prompt", "Next: Jane Doe")
    assert (
        b.js(
            'return net2.calls.filter(c => c.body && c.body.grant_type === "refresh_token").length'
        )
        == 1
    )
    assert (
        b.js(
            'return net2.calls.find(c => c.body && c.body.password === "right &=%").body.scope'
        )
        == "offline_access"
    )
    assert b.text("net2-message") == "Connected to https://net2.test"

    # Expired people are listed but never asked for.
    assert b.text("batch-notice").endswith("1 person whose Net2 access has expired.")
    assert b.text("batch-progress").endswith("· 1 expired")
    assert (
        b.js(
            "return document.querySelector('#batch-rows tr:nth-child(2) td:last-child').textContent"
        )
        == "Expired"
    )

    # Jane already has a card, so she keeps it; John gets the tap.
    b.click("batch-start")
    b.lift()
    b.tap()
    b.wait_contains("batch-notice", "Jane Doe already has card 11111111")
    b.wait("reader.led === 10")
    assert "John Roe" in b.text("batch-prompt")
    b.lift()
    b.js("net2.deferCard = true")
    b.tap()
    b.wait("!!net2.finishCard")
    assert b.js("return reader.led") == 10, "pending saves do not signal success"
    signals = b.js("return reader.assignedSignals")
    b.js("delete net2.deferCard; net2.finishCard(); delete net2.finishCard")
    b.wait_contains("batch-progress", "1 assigned")
    b.wait(f"reader.assignedSignals === {signals + 1}")
    assert b.js("return net2.cards[12]") == ["34935100"]
    posted = b.js(
        "return net2.calls.filter(c => c.method === 'POST' && c.path.startsWith('/users/')).map(c => c.body)"
    )
    assert posted == [
        {"tokenType": "Keyfob", "tokenValue": "34935100", "isLost": False}
    ]
    assert "Queue complete" in b.text("batch-prompt")
    # A card saved to Net2 is not undone here, and nothing is left unsaved.
    assert b.js("return $('batch-undo').disabled")
    assert b.js("return dispatchEvent(new Event('beforeunload', {cancelable: true}))")
    b.click("batch-download")
    assert b.downloaded("Net2 - Year 7-cards.csv") == [
        ["User ID", "First name", "Surname", "Card Number", "Result"],
        ["8", "Jane", "Doe", "", "Kept"],
        ["9", "Old", "Leaver", "", "Expired"],
        ["12", "John", "Roe", "34935100", "Saved to Net2"],
    ]


def reissuing_marks_old_cards_lost(b: Browser):
    # Jane's new card goes in first, then her old one is marked lost, and
    # only that one.
    b.js("$('batch-replace').checked = true; $('batch-retire').checked = true")
    b.click("batch-load")
    b.wait_text("batch-prompt", "Next: Jane Doe")
    b.click("batch-start")
    b.lift()
    b.tap("5B7D4050")
    b.wait_contains("batch-notice", "Old card 11111111 is marked lost.")
    assert b.js("return net2.cards[8].length") == 2
    assert b.js("return net2.lost") == ["11111111"]
    writes = b.js(
        "return net2.calls.filter(c => c.method !== 'GET' && c.path.startsWith('/users/8/')).map(c => [c.method, c.path, c.body])"
    )
    assert [w[:2] for w in writes] == [
        ["POST", "/users/8/tokens"],
        ["PUT", "/users/8/tokens/1"],
    ], writes
    assert writes[1][2] == {
        "id": 1,
        "tokenType": "ProxCard",
        "tokenValue": "11111111",
        "isLost": True,
    }, writes
    assert "John Roe" in b.text("batch-prompt")


def looking_up_who_holds_a_card(b: Browser):
    # Each tap on Read a card is looked up once.
    b.js("location.hash = 'reader'")
    b.lift()
    b.wait("$('owner').hidden")
    asked = b.js("return net2.queries.length")
    b.tap("5B7D403C")
    b.wait_text("owner", "John Roe (user 12) · Year 7")
    assert b.js("return net2.queries.length") == asked + 1
    assert b.js("return net2.queries.at(-1)").endswith(
        "WHERE [c].[CardNumber] = 34935100 ORDER BY [c].[LostCard] ASC"
    )
    b.js("reader.card = false")
    b.wait("$('owner').hidden")
    b.tap("01020304")
    b.wait_text("owner", "Not in Net2")
    assert b.js("return net2.queries.length") == asked + 2
    # Every request but signing in carried the session's token.
    assert b.js(
        "return net2.calls.every(c => c.path === '/authorization/tokens' || c.auth === 'Bearer T0K' || c.auth === 'Bearer T1K')"
    )


def reader_feedback_waits_for_the_saved_card(b: Browser):
    b.js("location.hash = 'batch'; $('batch-retire').checked = false")
    b.shown("batch-tool")
    b.click("batch-load")
    b.wait_text("batch-prompt", "Next: Jane Doe")
    b.click("batch-start")
    b.lift()
    b.wait("reader.led === 10")
    signals = b.js("return reader.assignedSignals")
    b.js("net2.deferCard = true")
    b.tap("5B7D4060")
    b.wait("!!net2.finishCard")
    b.lift()
    b.js("delete net2.deferCard; net2.finishCard(); delete net2.finishCard")
    b.wait_contains("batch-progress", "1 assigned")
    time.sleep(0.4)
    assert b.js("return reader.led") == 10, "a late save must not light an empty reader"
    assert b.js("return reader.assignedSignals") == signals

    b.js("net2.loseCardReply = true")
    b.tap("5B7D4061")
    b.wait_contains("batch-notice", "Paused.")
    time.sleep(0.4)
    assert b.js("return reader.led") == 10, "uncertain writes do not signal success"
    assert b.js("return reader.assignedSignals") == signals
    assert b.js("return $('batch-start').disabled"), (
        "uncertain outcomes need reconciliation"
    )
    b.js("delete net2.loseCardReply")


MANAGED = "[...document.querySelectorAll('#manage-rows tr')].map(tr => [...tr.children].slice(1).map(td => td.textContent))"


def managing_people(b: Browser):
    # Net2 gets more departments; the page reads them again when it regains focus.
    b.js(
        "net2.departments.push({id: 10, name: 'Year 8'}, {id: 11, name: 'Leavers'}, {id: 12, name: 'Staff'})"
    )
    b.js("location.hash = 'manage'")
    b.shown("manage-tool")
    assert b.js("return $('manage-signin').hidden"), "signed in already"
    b.js("dispatchEvent(new Event('focus'))")
    b.wait("$('manage-move-to').options.length === 6")
    assert b.js(
        "return [...$('manage-leavers-to').options].map(o => o.textContent)"
    ) == [
        "The department they are in",
        "Leavers",
        "Staff",
        "Tusk test",
        "Year 7",
        "Year 8",
    ]
    b.js("$('manage-department').value = '3'")
    b.click("manage-load")
    b.wait_starts("manage-notice", "3 people in Year 7")
    # By surname; a placeholder expiry is no expiry.
    assert b.js(f"return {MANAGED}") == [
        ["Jane Doe", "8", "", ""],
        ["Old Leaver", "9", "2020-07-31 (ended)", ""],
        ["John Roe", "12", "", ""],
    ]
    assert b.js("return $('manage-move').disabled && $('manage-leave').disabled")
    b.click("manage-all")
    b.wait_text("manage-move", "Move 3 people")
    b.js("document.querySelector('#manage-rows tr:nth-child(2) input').click()")
    b.wait_text("manage-move", "Move 2 people")
    assert b.js("return $('manage-all').indeterminate")

    # Moving: one department PUT each, and nothing until confirmed.
    b.js(
        "window.asked = []; window.confirm = question => (asked.push(question), false)"
    )
    b.js("$('manage-move-to').value = '10'")
    b.click("manage-move")
    assert b.js("return asked") == ["Move 2 people to Year 8?"]
    b.js("window.confirm = () => true; net2.calls = []")
    b.click("manage-move")
    b.wait_starts("manage-notice", "Done. 2 of 2 done.")
    writes = b.js("return net2.calls.map(c => [c.method, c.path, c.body])")
    assert writes == [
        ["PUT", "/users/8/departments", {"id": 10, "name": "Year 8"}],
        ["PUT", "/users/12/departments", {"id": 10, "name": "Year 8"}],
    ], writes
    assert [row[3] for row in b.js(f"return {MANAGED}")] == [
        "Moved to Year 8.",
        "",
        "Moved to Year 8.",
    ]

    # Leavers: their department, then the whole record back with only the
    # expiry changed. Access that already ended is never given back.
    b.click("manage-all")
    b.js(
        "$('manage-leavers-to').value = '11'; $('manage-leave-date').value = '2027-07-23'; net2.calls = []"
    )
    b.click("manage-leave")
    b.wait_starts("manage-notice", "Done. 3 of 3 done.")
    writes = b.js("return net2.calls.map(c => [c.method, c.path, c.body])")
    assert [w[:2] for w in writes] == [
        ["PUT", "/users/8/departments"],
        ["GET", "/users/8"],
        ["PUT", "/users/8"],
        ["PUT", "/users/9/departments"],
        ["GET", "/users/9"],
        ["PUT", "/users/12/departments"],
        ["GET", "/users/12"],
        ["PUT", "/users/12"],
    ], writes
    assert writes[2][2] == {
        "id": 8,
        "firstName": "Jane",
        "lastName": "Doe",
        "hasImage": True,
        "expiryDate": "2027-07-23T23:59:00",
    }, writes[2]
    assert b.js(f"return {MANAGED}") == [
        [
            "Jane Doe",
            "8",
            "2027-07-23",
            "Moved to Leavers. Access ends after 2027-07-23.",
        ],
        [
            "Old Leaver",
            "9",
            "2020-07-31 (ended)",
            "Moved to Leavers. Access already ends sooner, so it was left as it is.",
        ],
        [
            "John Roe",
            "12",
            "2027-07-23",
            "Moved to Leavers. Access ends after 2027-07-23.",
        ],
    ]

    # A refusal is shown on the person and does not stop the others.
    b.js("net2.failPath = '/users/8'; net2.calls = []")
    b.click("manage-leave")
    b.wait_starts("manage-notice", "Done. 2 of 3 done.")
    assert b.js(f"return {MANAGED}")[0][3].startswith(
        "Moved to Leavers. Access not ended: Net2 refused"
    )
    assert (
        b.js("return document.querySelector('#manage-rows tr td:last-child').className")
        == "problem"
    )
    b.js("delete net2.failPath")
    b.fits_desktop_and_phone("manage", 1000)

    # The year change: renamed from the top down, one new lowest year.
    b.js(
        "$('manage-from').value = '7'; $('manage-to').value = '8'; $('manage-leavers-name').value = 'Leavers 2027'"
    )
    b.js("window.asked = []; window.confirm = question => (asked.push(question), true)")
    b.click("manage-promote")
    b.wait_starts("manage-notice", "Year change done: 3 changes.")
    assert b.js("return asked") == [
        (
            "Make these 3 changes in Net2?\n• Year 8 becomes Leavers 2027\n• Year 7 becomes Year 8\n"
            "• a new, empty Year 7\nEveryone in each department moves with it."
        ),
    ]
    assert b.js("return net2.departments") == [
        {"id": 3, "name": "Year 8"},
        {"id": 4, "name": "Tusk test"},
        {"id": 10, "name": "Leavers 2027"},
        {"id": 11, "name": "Leavers"},
        {"id": 12, "name": "Staff"},
        {"id": 50, "name": "Year 7"},
    ]
    assert "Leavers 2027" in b.js(
        "return [...$('manage-department').options].map(o => o.textContent)"
    )
    # Running it again changes nothing.
    b.js("net2.calls = []")
    b.click("manage-promote")
    b.wait_starts("manage-notice", "Nothing to change: Net2 already has Leavers 2027")
    assert b.js("return net2.calls.filter(c => c.method !== 'GET')") == []
    b.js("window.confirm = () => true")


def unplugging_and_browsers_without_webhid(b: Browser):
    b.js("reader.unplugged = true; reader.opened = false")
    b.wait_starts("message", "Reader unplugged")
    assert b.js("return errors") == []
    # A browser with no WebHID still loads the page and explains the limitation.
    b.cdp(
        "Page.addScriptToEvaluateOnNewDocument",
        {"source": "delete navigator.hid; delete Navigator.prototype.hid;"},
    )
    b.command("refresh", {})
    b.wait_starts("message", "WebHID is not available")
    assert b.js("return $('connect').disabled")


def manage_release_workflows(b: Browser):
    b.js("""net2.calls = []; net2.persistManaged = true;
        net2.edited[8] = {id: 8, firstName: 'Jane', lastName: 'Doe', hasImage: true,
            pin: '1234', expiryDate: '2024-07-23T23:59:00'};
        net2.permissions[8] = {accessLevels: [1], individualPermissions: [{id: 42, timezoneId: 3}]};
        $('manage-department').value = '';""")
    b.click("manage-load")
    b.wait_contains("manage-notice", "people in All users")
    b.js(
        "[...$('manage-rows').rows].find(row => row.children[2].textContent === '8').querySelector('input').click()"
    )
    assert (
        b.js(
            "return document.querySelector('#manage-rows tr:has(input:checked)').children[2].textContent"
        )
        == "8"
    )
    b.js("$('manage-undo-date').value = '2027-11-23'")
    b.click("manage-undo")
    b.wait_contains("manage-rows", "Access ends after 2027-11-23.")
    b.js("$('manage-undo-date').value = ''")
    b.click("manage-undo")
    b.wait_contains("manage-rows", "Expiry cleared.")
    assert b.js("return [net2.edited[8].pin, net2.edited[8].expiryDate]") == [
        "1234",
        None,
    ]

    b.click("manage-load-levels")
    b.wait_text("manage-notice", "2 access levels available.")
    b.js("$('manage-level').value = '2'")
    b.click("manage-set-level")
    b.wait_contains("manage-rows", "Access level is now Car park.")
    assert b.js("return net2.permissions[8]") == {
        "accessLevels": [2],
        "individualPermissions": [{"id": 42, "timezoneId": 3}],
    }
    b.click("manage-remove-level")
    b.wait_contains("manage-rows", "Removed Car park.")
    assert b.js("return net2.permissions[8]") == {
        "accessLevels": [],
        "individualPermissions": [{"id": 42, "timezoneId": 3}],
    }
    b.js("net2.ignoreLevels = true")
    b.click("manage-set-level")
    b.wait_contains("manage-rows", "Net2 did not save the change to Car park.")
    assert b.js("return net2.permissions[8].accessLevels") == []
    b.js("net2.ignoreLevels = false")

    # Temporary access: given, checked and revoked one person at a time.
    b.js("$('manage-temp-until').value = '2027-11-24T17:30'; net2.calls = []")
    b.click("manage-temp-give")
    b.wait_contains("manage-rows", "Temporary Car park until 2027-11-24 17:30.")
    assert b.js("return net2.calls.map(c => [c.method, c.path, c.body])") == [
        [
            "POST",
            "/temporaryAccess/users/8",
            {
                "userIds": [8],
                "accessLevelId": 2,
                "expiryDateTime": "2027-11-24T17:30:00",
            },
        ]
    ]
    b.click("manage-temp-check")
    b.wait_contains("manage-rows", "Has temporary access.")
    b.click("manage-temp-revoke")
    b.wait_contains("manage-rows", "Temporary access revoked.")
    assert b.js(
        "return [net2.calls.at(-1).method, net2.calls.at(-1).path, net2.calls.at(-1).body]"
    ) == [
        "DELETE",
        "/temporaryAccess/users",
        [8],
    ]
    b.click("manage-temp-check")
    b.wait_contains("manage-rows", "No temporary access.")

    b.lift()
    signals = b.js("return reader.assignedSignals")
    b.tap("5B7D4062")
    b.wait_text("manage-card", "Card 34935138 is on the reader.")
    b.js("window.confirm = () => false; net2.calls = []")
    b.click("manage-replace")
    assert b.js("return net2.calls") == []
    b.js("window.confirm = () => true")
    b.click("manage-replace")
    b.wait_contains("manage-rows", "Saved card 34935138.")
    b.wait(f"reader.assignedSignals === {signals + 1}")
    b.lift()
    assert b.js("return net2.cards[8].at(-1)") == "34935138"
    assert b.js(
        "return net2.cards[8].slice(0,-1).every(card => net2.lost.includes(card))"
    )

    b.click("manage-activity")
    b.wait_contains("manage-site-status", "Library. Showing 1 recent Net2 events.")
    b.wait_contains("manage-site-table", "Access permitted")
    assert "Wrong person" not in b.text("manage-site-table")

    b.click("manage-load-unknown")
    b.wait_starts("manage-site-status", "1 available.")
    b.js("$('manage-unknown').value = '78901234'; net2.calls = []")
    b.click("manage-assign-unknown")
    b.wait_text("manage-site-status", "Saved card 78901234 for Jane Doe.")
    assert b.js("return net2.calls.map(c => [c.method, c.path])") == [
        ["POST", "/users/8/tokens"]
    ]
    assert b.js("return !net2.lost.includes('34935138')")

    b.click("manage-load-doors")
    b.wait_starts("manage-site-status", "1 available.")
    b.js("$('manage-door').value = '42'; net2.calls = []")
    b.click("manage-open-door")
    b.wait_text("manage-site-status", "Net2 reported that the command failed.")
    b.click("manage-hold-door")
    b.wait_text("manage-site-status", "Net2 completed the command.")
    b.click("manage-normal-door")
    b.wait_text("manage-site-status", "Net2 completed the command.")
    assert b.js("return net2.calls.map(c => [c.method, c.path, c.body])") == [
        ["POST", "/commands/door/open", {"doorId": 42}],
        ["POST", "/commands/door/holdopen", {"doorId": 42}],
        ["POST", "/commands/door/reinstate", {"doorId": 42}],
    ]

    b.js("""net2.calls = [];
        document.querySelector('#manage-rows tr:has(input:checked) input').click();
        [...$('manage-rows').rows].find(row => row.children[2].textContent === '9').querySelector('input').click();
        $('manage-retention').value = '1'""")
    b.click("manage-preview-purge")
    b.wait_contains("manage-notice", "1 person eligible")
    assert b.js("$('manage-purge').click(); return $('manage-purge').disabled")
    assert b.js("return net2.calls") == []
    b.click("manage-download-purge")
    review = b.downloaded("net2-purge-review.csv")
    assert review[1][:2] == ["9", "2020-07-31"], review
    b.js("""net2.edited[9] = {id: 9, firstName: 'Old', lastName: 'Leaver',
        hasImage: false, expiryDate: null};""")
    b.click("manage-purge")
    b.wait_contains("manage-rows", "User changed since the review.")
    assert b.js("return net2.purged") == []
    b.js("delete net2.edited[9]")
    b.click("manage-preview-purge", "manage-download-purge", "manage-purge")
    b.wait_contains("manage-rows", "Purged user and history.")
    assert b.js("return net2.purged") == [9]


def designing_a_net2_card(b: Browser):
    def change(id, value, event="change"):
        b.js(
            f"$('{id}').value = {json.dumps(value)}; $('{id}').dispatchEvent(new Event('{event}'))"
        )

    def background(index):
        return b.js(
            f"return getComputedStyle($('designer-art').querySelector('[data-layer=\"{index}\"]')).backgroundColor"
        )

    b.cdp(
        "Emulation.setDeviceMetricsOverride",
        {
            "width": 1100,
            "height": 950,
            "deviceScaleFactor": 1,
            "mobile": False,
        },
    )
    b.click("designer-tab")
    b.shown("designer-tool")
    b.wait_text("designer-size", "85.6 × 53.98 mm")
    b.upload(
        "designer-file",
        "badge.xml",
        """<?xml version="1.0" encoding="utf-16"?>
        <CardDocument UnitType="mm" xmlns:vendor="urn:net2:vendor"><Images/><DisplayItems>
            <DisplayItem ItemType="Paxton.Net2.CardDesigner.CardItem">
                <Property name="LocationX" value="-42.8"/><Property name="LocationY" value="-26.99"/>
                <Property name="Width" value="85.6"/><Property name="Height" value="53.98"/>
            </DisplayItem>
            <DisplayItem ItemType="Paxton.Net2.CardDesigner.VendorItem">
                <Property name="VendorExtension" value="keep"/>
            </DisplayItem>
            <DisplayItem ItemType="Paxton.Net2.CardDesigner.TextItem">
                <Property name="LocationX" value="5"/><Property name="LocationY" value="5"/>
                <Property name="Width" value="40"/><Property name="Height" value="8"/>
                <Property name="Text" value="Badge &amp; title"/>
                <Property name="FontSize" value="13.5"/>
                <Property name="BackColour" value="-2146290602"/>
            </DisplayItem>
        </DisplayItems>
        <vendor:Extension vendor:Value="Keep&#x9;this&#xD;&#xA;&quot;&amp;">
            <!--literal <!DOCTYPE text-->
            <?vendor keep?>
            <Payload xmlns="urn:net2:payload"><text xmlns=""><![CDATA[A < B & C]]></text></Payload>
            <vendor:Detail xmlns:vendor="urn:net2:detail">Line&#xD;break</vendor:Detail>
        </vendor:Extension></CardDocument>""",
    )
    b.wait_contains("designer-notice", "limited preview")
    b.js("""const layer = document.querySelector('#designer-art [data-layer="2"]');
        layer.dispatchEvent(new MouseEvent('contextmenu', {bubbles: true, cancelable: true, button: 2, clientX: 260, clientY: 310}));
    """)
    b.wait("$('designer-context').matches(':popover-open')")
    assert b.js("return $('designer-text').value") == "Badge & title"
    b.click("designer-edit-properties")
    b.wait(
        "!$('designer-context').matches(':popover-open') && document.activeElement.id === 'designer-properties'"
    )
    picker = "$('designer-font-size')"
    assert b.js(
        f"return [...{picker}.options].filter(option => !option.disabled).map(option => Number(option.value))"
    ) == [
        6,
        7,
        8,
        9,
        10,
        11,
        12,
        14,
        16,
        18,
        20,
        22,
        24,
        28,
        36,
        48,
        72,
    ]
    assert b.js(f"return {picker}.selectedOptions[0].textContent") == "13.5"
    change("designer-font-size", "24")
    assert b.js(f"return {picker}.value") == "24"
    b.click("designer-undo")
    assert b.js(f"return {picker}.selectedOptions[0].textContent") == "13.5"
    assert b.text("designer-color-label") == "Text colour"
    b.shown("designer-background-option")
    b.shown("designer-transparent-option")
    assert b.js("return $('designer-background').value") == "#123456"
    assert background(2) == "rgba(18, 52, 86, 0.5)"
    change("designer-background", "#e5c08b")
    assert background(2) == "rgba(229, 192, 139, 0.5)"
    b.click("designer-transparent")
    assert background(2) == "rgba(229, 192, 139, 0)"
    b.click("designer-undo")
    assert background(2) == "rgba(229, 192, 139, 0.5)"
    b.click("designer-redo", "designer-transparent")
    assert background(2) == "rgb(229, 192, 139)"
    title = "Élodie & <style> – 留"
    change("designer-text", title)
    b.wait_text("designer-art", title)
    assert b.js("return $('designer-art').querySelector('style') === null")
    b.js("$('designer-card').scrollIntoView({block: 'center'})")

    def drag(selector, axis, shift=False):
        x, y = (
            b.js(f"""const r = document.querySelector({json.dumps(selector)}).getBoundingClientRect();
            return [r.left + r.width / 2, r.top + r.height / 2]""")
        )
        assert b.js(
            f"return !!document.elementFromPoint({x}, {y})?.closest({json.dumps(selector)})"
        )
        for kind, dx, buttons in [
            ("mousePressed", 0, 1),
            ("mouseMoved", 25, 1),
            ("mouseReleased", 25, 0),
        ]:
            b.cdp(
                "Input.dispatchMouseEvent",
                {
                    "type": kind,
                    "button": "left",
                    "buttons": buttons,
                    "modifiers": 8 if shift else 0,
                    "clickCount": 1,
                    "x": x + dx,
                    "y": y,
                },
            )
        return float(b.js(f"return $('{axis}').value"))

    moved = drag('#designer-art [data-layer="2"]', "designer-x")
    assert moved > 5
    b.click("designer-undo")
    assert b.js("return $('designer-x').value") == "5"
    b.js(
        """window.dispatchEvent(new KeyboardEvent('keydown', {key: 'z', ctrlKey: true, shiftKey: true, cancelable: true}));"""
    )
    assert float(b.js("return $('designer-x').value")) == moved
    assert drag("#designer-handle", "designer-width") > 40
    assert b.js("return $('designer-height').value") == "8"
    b.click("designer-undo")
    shifted = drag("#designer-handle", "designer-width", shift=True)
    height = float(b.js("return $('designer-height').value"))
    assert shifted > 40 and height > 8 and abs(shifted - height * 5) < 0.001
    b.click("designer-aspect")
    locked = drag("#designer-handle", "designer-width")
    height = float(b.js("return $('designer-height').value"))
    assert locked > shifted and abs(locked - height * 5) < 0.002
    change("designer-height", "10")
    assert abs(float(b.js("return $('designer-width').value")) - 50) < 0.001
    change("designer-width", "60")
    assert abs(float(b.js("return $('designer-height').value")) - 12) < 0.001
    change("designer-height", "999")
    assert b.js("return $('designer-width').value") == "1000"
    assert abs(float(b.js("return $('designer-height').value")) - 200) < 0.01
    b.click("designer-undo")
    assert b.js("return $('designer-width').value") == "60"
    assert abs(float(b.js("return $('designer-height').value")) - 12) < 0.001
    b.click("designer-aspect")
    b.click("designer-tool-name", "designer-add")
    assert b.js(f"return {picker}.value") == "10"
    change("designer-font-size", "22")
    assert b.js("return $('designer-transparent').checked")
    change("designer-background", "#283c50")
    assert background(3) == "rgb(40, 60, 80)"
    assert not b.js("return $('designer-transparent').checked")
    b.click("designer-transparent")
    assert background(3) == "rgba(40, 60, 80, 0)"
    change("designer-field", "last")
    change("designer-last", "Sample only", "input")
    b.wait_contains("designer-art", "Sample only")
    b.click("designer-backward")
    b.wait("$('designer-layers').dataset.selected === '2'")

    png = (
        "iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMB/"
        "6X3lS8AAAAASUVORK5CYII="
    )
    image_files = f'[[Uint8Array.from(atob({json.dumps(png)}), ch => ch.charCodeAt(0)), "logo.png"]]'
    b.click("designer-tool-image", "designer-add")
    assert b.js(
        "return $('designer-background-option').hidden && $('designer-transparent-option').hidden"
    )
    b.choose_files("designer-image-file", image_files)
    b.wait("$('designer-art').querySelector('img')?.naturalWidth === 1")
    b.click("designer-undo")
    b.wait("!$('designer-art').querySelector('img')")
    b.click("designer-redo")
    b.wait("$('designer-art').querySelector('img')?.naturalWidth === 1")
    b.click("designer-tool-photo", "designer-add")
    b.choose_files("designer-photo-file", image_files)
    b.wait(
        "Array.from($('designer-art').querySelectorAll('img')).filter(img => img.naturalWidth === 1).length === 2"
    )
    b.click("designer-delete")
    assert "Photo field" not in b.text("designer-layers")

    b.js("window.confirm = () => false")
    b.click("designer-new")
    assert title in b.text("designer-art")
    b.upload("designer-file", "bad.xml", '<?xml version="1.0"?><CardDocument>')
    b.wait_contains("designer-notice", "malformed XML")
    b.upload("designer-file", "dtd.xml", "<!DOCTYPE CardDocument><CardDocument/>")
    b.wait_contains("designer-notice", "must not contain a document type declaration")
    b.js("$('designer-export').scrollIntoView({block: 'center'})")
    link = b.command("element", {"using": "css selector", "value": "#designer-export"})
    b.command(f"element/{next(iter(link.values()))}/click", {})
    b.wait_starts("designer-notice", "XML download requested.")
    raw = b.download_path("badge.xml").read_bytes()
    assert raw.startswith(b"\xff\xfe")
    b.click("designer-export-zip")
    b.wait_starts("designer-notice", "ZIP download requested.")
    with zipfile.ZipFile(b.download_path("badge.zip")) as archive:
        assert archive.namelist() == ["badge.xml"]
        assert archive.read("badge.xml") == raw
    b.js("""for (const target of [window, $('designer-layers'), $('designer-inline')]) {
            target.dispatchEvent(new Event('keydown', {bubbles: true}));
            const event = new KeyboardEvent('keydown', {bubbles: true});
            Object.defineProperty(event, 'key', {value: undefined});
            target.dispatchEvent(event);
        }""")
    assert b.js("return errors") == []
    b.js("""window.realSavePicker = window.showSaveFilePicker;
        window.showSaveFilePicker = async options => {
            window.xmlSaveOptions = options;
            const folder = await navigator.storage.getDirectory();
            window.xmlTestFile = await folder.getFileHandle('badge.xml', {create: true});
            return xmlTestFile;
        };""")
    b.shown("designer-save-as")
    b.click("designer-save-as")
    b.wait_text("designer-notice", "XML saved.")
    assert (
        bytes(
            b.js(
                "return xmlTestFile.getFile().then(async file => Array.from(new Uint8Array(await file.arrayBuffer())))"
            )
        )
        == raw
    )
    assert b.js("return xmlSaveOptions.suggestedName === 'badge.xml'")
    b.js(
        "window.showSaveFilePicker = () => Promise.reject(new DOMException('', 'AbortError'))"
    )
    b.click("designer-save-as")
    b.wait_text("designer-notice", "Save cancelled.")
    b.js("""window.showSaveFilePicker = async () => ({createWritable: async () => ({
            write: async () => {},
            close: () => Promise.reject(new DOMException('Blocked by browser security.', 'AbortError')),
        })});""")
    b.click("designer-save-as")
    b.wait_text(
        "designer-notice",
        "Could not finish saving the XML file. Blocked by browser security. (AbortError)",
    )
    assert b.js("return !$('designer-toolbar').disabled")
    b.js("window.showSaveFilePicker = realSavePicker")
    parser = ET.XMLParser(target=ET.TreeBuilder(insert_comments=True, insert_pis=True))
    root = ET.fromstring(raw, parser)
    extension = root.find("{urn:net2:vendor}Extension")
    assert extension is not None, "Exported badge is missing its extension"
    assert extension.attrib["{urn:net2:vendor}Value"] == 'Keep\tthis\r\n"&'
    assert (
        extension[0].tag is ET.Comment and extension[0].text == "literal <!DOCTYPE text"
    )
    assert (
        extension[1].tag is ET.ProcessingInstruction
        and extension[1].text == "vendor keep"
    )
    assert extension.findtext("{urn:net2:payload}Payload/text") == "A < B & C"
    assert extension.findtext("{urn:net2:detail}Detail") == "Line\rbreak"
    assert "<![CDATA[A < B & C]]>" in raw.decode("utf-16")
    display_items = root.find("DisplayItems")
    assert display_items is not None, "Exported badge is missing DisplayItems"
    properties = [
        {p.attrib["name"]: p.attrib["value"] for p in layer} for layer in display_items
    ]
    assert properties[1]["VendorExtension"] == "keep"
    assert properties[2]["LiveFormat"] == "300014"
    assert properties[2]["FontSize"] == "22"
    assert int(properties[2]["BackColour"]) == 0x283C50
    assert properties[3]["Text"] == title
    assert properties[3]["FontSize"] == "13.5"
    assert int(properties[3]["BackColour"]) == 0xFFE5C08B - (1 << 32)
    assert float(properties[3]["LocationX"]) > 5 and float(properties[3]["Width"]) == 60
    assert abs(float(properties[3]["Height"]) - 12) < 0.001
    asset = root.find("./Images/Image")
    assert asset is not None and asset.text, "Exported badge is missing its image"
    # Net2 rehashes imported images, so the PNG goes out as a TIFF that keeps its ID.
    assert asset.attrib["Id"] == properties[4]["ImageId"]
    assert asset.attrib["Id"] == net2_id(
        base64.b64decode(asset.text), asset.attrib["Name"]
    )
    assert tiff_pixels(asset.text) == (1, 1, bytes([255] * 4))
    assert "Sample only" not in raw.decode("utf-16")
    b.click("designer-new")
    b.wait("$('designer-layers').children.length === 1")

    big_endian = b"\xfe\xff" + raw.decode("utf-16").encode("utf-16-be")
    encoded = json.dumps(base64.b64encode(big_endian).decode())
    b.choose_files(
        "designer-file",
        f'[[Uint8Array.from(atob({encoded}), ch => ch.charCodeAt(0)), "reopened.xml"]]',
    )
    b.wait_contains("designer-art", title)
    # The exported TIFF logo previews again.
    b.wait("$('designer-art').querySelector('img')?.naturalWidth === 1")
    assert (
        background(2) == "rgba(40, 60, 80, 0)" and background(3) == "rgb(229, 192, 139)"
    )
    b.click("designer-layer-2")
    assert b.js(f"return {picker}.value") == "22"
    b.js("window.scrollTo(0, 0)")
    b.fits_desktop_and_phone("designer", 950)


def round_trip_net2_templates(b: Browser, directory: Path):
    files = sorted(directory.rglob("*.xml"))
    assert files, f"No XML templates in {directory}"
    b.click("designer-tab")
    b.shown("designer-tool")
    page = b.cdp("DOM.getDocument")["root"]["nodeId"]
    picker = b.cdp("DOM.querySelector", {"nodeId": page, "selector": "#designer-file"})[
        "nodeId"
    ]
    for file in files:
        raw = file.read_bytes()
        original = ET.fromstring(
            raw.decode(
                "utf-16" if raw.startswith((b"\xff\xfe", b"\xfe\xff")) else "utf-8-sig"
            )
        )
        display_items = original.find("DisplayItems")
        assert display_items is not None, f"{file.name} is missing DisplayItems"
        b.cdp(
            "DOM.setFileInputFiles", {"nodeId": picker, "files": [str(file.resolve())]}
        )
        b.wait(f"$('designer-name').value === {json.dumps(file.stem)}")
        b.wait(f"$('designer-layers').children.length === {len(display_items)}")
        assets = {image.attrib["Id"] for image in original.findall("./Images/Image")}
        image_count = sum(
            p.attrib["value"] in assets
            for p in original.findall(
                "./DisplayItems/DisplayItem/Property[@name='ImageId']"
            )
        )
        b.wait(f"""Array.from($('designer-art').querySelectorAll('img'))
            .filter(img => img.naturalWidth > 0).length === {image_count}""")
        b.click("designer-export")
        exported = ET.parse(b.download_path(file.name)).getroot()
        assert ET.tostring(exported) == ET.tostring(original), file.name
        print(f"passed: {file.name} loaded, rendered its images and round-tripped")


def designing_net2_photo_corners(b: Browser):
    def change(id, value):
        b.js(
            f"$('{id}').value = {json.dumps(value)}; $('{id}').dispatchEvent(new Event('change'))"
        )

    def pixels():
        b.wait("!!document.querySelector('[data-corners-for]')?.naturalWidth")
        return b.js("""const mask = document.querySelector('[data-corners-for]');
            const canvas = document.createElement('canvas');
            canvas.width = mask.naturalWidth;
            canvas.height = mask.naturalHeight;
            const ctx = canvas.getContext('2d');
            ctx.drawImage(mask, 0, 0);
            const positions = [[0, 0], [canvas.width / 2, canvas.height / 2],
                [3.25 * .35 / 31 * canvas.width, 3.25 * .35 / 25 * canvas.height]];
            return positions.map(([x, y]) => Array.from(ctx.getImageData(x, y, 1, 1).data));
        """)

    b.click("designer-tab", "designer-new")
    b.shown("designer-tool")
    b.wait("$('designer-layers').children.length === 1")
    change("designer-color", "#e5c08b")
    b.click("designer-tool-photo", "designer-add")
    assert b.js("return $('designer-corner-fill').value") == "#e5c08b"
    change("designer-corner-style", "rounded")
    change("designer-corner-size", "3.25")
    change("designer-corner-fill", "#40516a")
    change("designer-width", "31")
    change("designer-height", "25")
    assert pixels() == [[64, 81, 106, 255], [0, 0, 0, 0], [0, 0, 0, 0]]
    change("designer-corner-style", "chamfered")
    assert pixels() == [[64, 81, 106, 255], [0, 0, 0, 0], [64, 81, 106, 255]]
    b.click("designer-undo")
    assert pixels()[2] == [0, 0, 0, 0]
    b.click("designer-redo")
    assert pixels()[2] == [64, 81, 106, 255]
    preview = b.js(
        "return document.querySelector('[data-corners-for]').src.split(',')[1]"
    )
    change("designer-name", "corner-mask")
    b.click("designer-export")
    raw = b.download_path("corner-mask.xml").read_bytes()
    xml = ET.fromstring(raw)
    card, photo, *overlays = xml.findall("./DisplayItems/DisplayItem")
    assert card.attrib["ItemType"].endswith(".CardItem")
    assert photo.attrib["ItemType"].endswith(".ContentImageItem")
    photo_props = {p.attrib["name"]: p.attrib["value"] for p in photo}
    assert photo_props["LiveField"] == "ImageData"
    assert photo_props["ImageId"] == " "
    axes = ("LocationX", "LocationY", "Width", "Height")
    x, y, w, h = (float(photo_props[key]) for key in axes)
    size = 3.25
    patches = [
        (x + dx, y + dy, size, size) for dy in (0, h - size) for dx in (0, w - size)
    ]
    assets = {image.get("Id"): image for image in xml.findall("./Images/Image")}
    assert len(overlays) == len(assets) == 4
    for overlay, bounds, corner in zip(overlays, patches, ("TL", "TR", "BL", "BR")):
        assert overlay.attrib["ItemType"].endswith(".ImageItem")
        assert overlay[-1].get("name") == "Locked"
        props = {p.attrib["name"]: p.attrib["value"] for p in overlay}
        assert tuple(float(props[key]) for key in axes) == bounds
        assert props["ImageFill"] == "Stretch" and props["Locked"] == "True"
        asset = assets[props["ImageId"]]
        name = asset.attrib["Name"]
        assert props["Text"] == name == f"Tusk corners chamfered 3.25 #40516a {corner}"
        assert asset.text is not None, f"Missing GIF data for {name}"
        gif = base64.b64decode(asset.text)
        assert gif.startswith(b"GIF89a") and gif[16:19] == bytes.fromhex("40516a")
        fingerprint = (
            hashlib.sha1(gif + name.lower().encode("ascii")).hexdigest().upper()
        )
        assert props["ImageId"].replace("-", "") == fingerprint[:38]

    encoded = json.dumps(base64.b64encode(raw).decode())
    b.choose_files(
        "designer-file",
        f'[[Uint8Array.from(atob({encoded}), ch => ch.charCodeAt(0)), "corners-reopened.xml"]]',
    )
    b.wait("$('designer-name').value === 'corners-reopened'")
    assert b.js("return $('designer-layers').children.length") == 2
    b.js("document.querySelector('#designer-layers [data-index=\"1\"]').click()")
    assert b.js("return $('designer-corner-style').value") == "chamfered"
    assert pixels()[2] == [64, 81, 106, 255]
    assert (
        b.js("return document.querySelector('[data-corners-for]').src.split(',')[1]")
        == preview
    )
    b.fits_desktop_and_phone("designer-corners", 950, "designer-corners")
    change("designer-corner-style", "square")
    assert b.js("return !document.querySelector('[data-corners-for]')")
    b.click("designer-export")
    square = ET.parse(b.download_path("corners-reopened.xml"))
    assert not square.findall("./Images/Image")
    assert len(square.findall("./DisplayItems/DisplayItem")) == 2

    # Reopen an older Tusk export with a full-size overlay and upgrade it.
    items = xml.find("DisplayItems")
    assert items is not None, "Export is missing DisplayItems"
    images = xml.find("Images")
    assert images is not None, "Export is missing Images"
    for overlay in overlays[1:]:
        items.remove(overlay)
    legacy = {p.attrib["name"]: p for p in overlays[0]}
    image_id = legacy["ImageId"].attrib["value"]
    for asset in list(images):
        if asset.get("Id") != image_id:
            images.remove(asset)
    assets[image_id].set("Name", "Tusk corners chamfered 3.25 #40516a")
    assets[image_id].text = preview
    legacy["Text"].set("value", assets[image_id].attrib["Name"])
    overlays[0].remove(legacy["Locked"])
    overlays[0].insert(0, legacy["Locked"])
    for key in axes:
        legacy[key].set("value", photo_props[key])
    encoded = json.dumps(base64.b64encode(ET.tostring(xml, encoding="utf-16")).decode())
    b.choose_files(
        "designer-file",
        f'[[Uint8Array.from(atob({encoded}), ch => ch.charCodeAt(0)), "legacy-corners.xml"]]',
    )
    b.wait("$('designer-name').value === 'legacy-corners'")
    assert b.js("return $('designer-layers').children.length") == 2
    b.click("designer-export")
    upgraded = ET.parse(b.download_path("legacy-corners.xml"))
    upgraded_items = upgraded.findall("./DisplayItems/DisplayItem")
    assert len(upgraded_items) == 6
    assert all(overlay[-1].get("name") == "Locked" for overlay in upgraded_items[2:])


def exporting_stock_net2_toolbox_items(b: Browser):
    expected = [
        ("valid-from", "ActivateDate", "300008", "2953"),
        ("expires-end", "ExpiryDate", "300008", "2954"),
        ("access-level", "AccessLevelName", None, "4256"),
        ("department", "DepartmentName", None, "2950"),
        ("telephone", "Telephone", None, "2951"),
        ("extension", "Extension", None, "2958"),
        ("fax", "Fax", None, "2957"),
        ("alarm", "AlarmUser", "300018", "300003"),
        ("anti-passback", "AntiPassbackUser", "300017", "300002"),
    ]
    custom = [
        "address-1",
        "address-2",
        "town",
        "county",
        "postcode",
        "home-telephone",
        "home-fax",
        "mobile",
        "email",
        "position",
        "start-date",
        "car-registration",
        "personnel",
    ]
    for index, key in zip([*range(1, 13), 14], custom):
        expected.append(
            (key, f"Field{index}_{100 if index <= 2 else 50}", None, str(2960 + index))
        )

    b.click("designer-new")
    b.wait("$('designer-layers').children.length === 1")
    b.js(f"""const choose = (id, value) => {{
            $(id).value = value;
            $(id).dispatchEvent(new Event('change'));
        }};
        choose('designer-name', 'net2-toolbox');
        $('designer-tool-name').click();
        for (const key of {json.dumps([row[0] for row in expected])}) {{
            $('designer-add').click();
            choose('designer-field', key);
        }}
        for (const kind of ['ellipse', 'rectangle', 'blank']) {{
            $('designer-tool-' + kind).click();
            $('designer-add').click();
        }}
    """)
    b.wait_contains("designer-notice", "overlaps a blank area")
    b.wait("!!$('designer-art').querySelector('.designer-layer-blank')")
    b.click("designer-export")
    raw = b.download_path("net2-toolbox.xml").read_bytes()
    layers = ET.fromstring(raw).findall("./DisplayItems/DisplayItem")
    assert len(layers) == 1 + len(expected) + 3
    for layer, (_, binding, format_id, label_id) in zip(layers[1:], expected):
        assert layer.attrib["ItemType"].endswith(".ContentTextItem")
        p = {row.attrib["name"]: row.attrib["value"] for row in layer}
        assert (p["LiveField"], p.get("LiveFormat"), p["LabelId"]) == (
            binding,
            format_id,
            label_id,
        )
    for layer, shape in zip(layers[-3:-1], ("Ellipse", "Rectangle")):
        assert layer.attrib["ItemType"].endswith(".ImageItem")
        shape_type = layer.find("./Property[@name='ShapeType']")
        assert shape_type is not None, f"Exported {shape} is missing ShapeType"
        assert shape_type.attrib["value"] == shape
    assert layers[-1].attrib["ItemType"].endswith(".BlankItem")
    label = layers[-1].find("./Property[@name='LabelId']")
    assert label is not None, "Exported blank area is missing LabelId"
    assert label.attrib["value"] == "300102"

    encoded = json.dumps(base64.b64encode(raw).decode())
    b.choose_files(
        "designer-file",
        f'[[Uint8Array.from(atob({encoded}), ch => ch.charCodeAt(0)), "toolbox-reopened.xml"]]',
    )
    b.wait("$('designer-name').value === 'toolbox-reopened'")
    assert b.js("return $('designer-layers').children.length") == len(layers)
    assert "Ellipse" in b.text("designer-layers") and "Blank area" in b.text(
        "designer-layers"
    )


def exporting_native_net2_shapes(b: Browser):
    def change(id, value):
        b.js(
            f"$('{id}').value = {json.dumps(value)}; $('{id}').dispatchEvent(new Event('change'))"
        )

    b.click("designer-tab", "designer-new")
    b.wait("$('designer-layers').children.length === 1")
    change("designer-name", "native-shapes")
    b.click("designer-tool-rectangle", "designer-add")
    change("designer-color", "#ff0000")
    change("designer-art-fill", "linear")
    change("designer-secondary-color", "#0000ff")
    change("designer-gradient-direction", "90")
    change("designer-outline-width", "0.5")
    change("designer-outline-color", "#00ff00")
    b.click("designer-tool-ellipse", "designer-add")
    change("designer-outline-width", "1")
    b.click("designer-tool-rectangle", "designer-add")
    change("designer-art-fill", "linear")
    change("designer-gradient-direction", "45")
    # Shapes repaint at the device pixels they cover on screen once the layout settles.
    b.wait("""(node => node.querySelector('canvas').width + 1
        >= node.getBoundingClientRect().width * devicePixelRatio)(
        $('designer-art').querySelector('[data-layer="1"]'))""")
    b.click("designer-export")
    raw = b.download_path("native-shapes.xml").read_bytes()
    result = ET.fromstring(raw)
    fields = [
        {p.attrib["name"]: p.attrib["value"] for p in layer}
        for layer in result.findall("./DisplayItems/DisplayItem")
    ]
    # No image ID is Net2's colour mode; BackColour 0 keeps it to one colour.
    gradient, ellipse, flattened = fields[1:]
    assert {
        key: gradient[key]
        for key in [
            "ImageId",
            "ShapeType",
            "ForeColour",
            "BackColour",
            "GradientFill",
            "BorderSize",
            "BorderColour",
        ]
    } == {
        "ImageId": "",
        "ShapeType": "Rectangle",
        "ForeColour": str(-65536),
        "BackColour": str(-16776961),
        "GradientFill": "Top_Bottom",
        "BorderSize": "0.5",
        "BorderColour": str(-16711936),
    }, gradient
    assert [
        ellipse[key] for key in ["ImageId", "ShapeType", "BackColour", "BorderSize"]
    ] == ["", "Ellipse", "0", "1"]
    assert (
        flattened["ImageId"].strip()
        and result.find(f"./Images/Image[@Id='{flattened['ImageId']}']") is not None
    )

    # The flattened gradient leaves the design unsaved: save it before opening another.
    b.click("designer-save-project")
    b.download_path("native-shapes.tusk")
    encoded = json.dumps(base64.b64encode(raw).decode())
    b.choose_files(
        "designer-file",
        f'[[Uint8Array.from(atob({encoded}), ch => ch.charCodeAt(0)), "native-reopened.xml"]]',
    )
    b.wait("$('designer-name').value === 'native-reopened'")
    b.click("designer-layer-1")
    assert (
        b.js("""return ['designer-art-fill', 'designer-gradient-direction',
        'designer-secondary-color', 'designer-outline-width'].map(id => $(id).value)""")
        == ["linear", "90", "#0000ff", "0.5"]
    )


def exporting_editable_card_artwork(b: Browser):
    def change(id, value):
        b.js(
            f"$('{id}').value = {json.dumps(value)}; $('{id}').dispatchEvent(new Event('change'))"
        )

    def bounds(x, y, w, h):
        for field, value in zip(["x", "y", "width", "height"], [x, y, w, h]):
            change(f"designer-{field}", str(value))

    pixels = tiff_at

    b.click("designer-tab", "designer-new")
    b.wait("$('designer-layers').children.length === 1")
    change("designer-name", "editable-art")
    change("designer-art-fill", "checker")
    b.click("designer-tool-rectangle", "designer-add")
    bounds(4, 6, 12, 10)
    change("designer-shape", "Triangle")
    change("designer-color", "#ff0000")
    change("designer-art-fill", "linear")
    change("designer-secondary-color", "#0000ff")
    b.js("$('designer-repeat-option').open = true")
    change("designer-repeat-columns", "2")
    change("designer-repeat-rows", "1")
    b.click("designer-repeat")
    b.wait("$('designer-layers').children.length === 3")
    assert b.text("designer-layers").count("Triangle") == 2
    b.click("designer-undo")
    b.wait("$('designer-layers').children.length === 2")
    b.click("designer-redo")

    b.click("designer-tool-image", "designer-add")
    bounds(36, 8, 24, 12)
    svg = (
        '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 120 60">'
        '<rect width="60" height="60" fill="red"/>'
        '<rect x="60" width="60" height="60" fill="lime"/></svg>'
    )
    b.choose_files("designer-image-file", f'[[{json.dumps(svg)}, "two-colours.svg"]]')
    b.wait("!!$('designer-art').querySelector('[data-layer=\"3\"] img')?.naturalWidth")
    change("designer-fill", "Cover")
    change("designer-clip", "Ellipse")
    change("designer-clip-inset", "10")
    change("designer-rotation", "90")
    assert (
        b.js(
            """return $('designer-art').querySelector('[data-layer="3"]').style.transform"""
        )
        == "rotate(90deg)"
    )

    b.click("designer-add")
    bounds(64, 8, 10, 10)
    b.choose_files(
        "designer-image-file",
        """(() => {
        const tile = document.createElement('canvas');
        tile.width = tile.height = 10;
        const ctx = tile.getContext('2d');
        ctx.fillStyle = 'rgb(20, 40, 120)';
        ctx.fillRect(0, 0, 10, 10);
        const data = tile.toDataURL('image/webp').split(',')[1];
        return [[Uint8Array.from(atob(data), ch => ch.charCodeAt(0)), 'tile.webp']];
    })()""",
    )
    b.wait("!!$('designer-art').querySelector('[data-layer=\"4\"] img')?.naturalWidth")

    b.click("designer-tool-text", "designer-add")
    bounds(4, 27, 20, 6)
    change("designer-text", "Staff")
    change("designer-rotation", "12")
    b.click("designer-tool-name", "designer-add", "designer-tool-photo", "designer-add")
    b.click("designer-save-project")
    project = b.download_path("editable-art.tusk").read_bytes()
    model = ET.fromstring(project)
    assert model.get("TuskVersion") == "1"
    assert [
        image.get("TuskSourceFormat") for image in model.findall("./Images/Image")
    ] == ["image/svg+xml", "image/webp"]
    assert base64.b64decode(model.findtext("./Images/Image", "")).decode() == svg

    b.click("designer-new")
    b.wait("$('designer-layers').children.length === 1")
    encoded = json.dumps(base64.b64encode(project).decode())
    b.choose_files(
        "designer-file",
        f'[[Uint8Array.from(atob({encoded}), ch => ch.charCodeAt(0)), "editable-art.tusk"]]',
    )
    b.wait("$('designer-layers').children.length === 8")
    b.click("designer-layer-3")
    assert b.js(
        "return [$('designer-clip').value, $('designer-clip-inset').value, $('designer-rotation').value]"
    ) == ["Ellipse", "10", "90"]
    b.click("designer-export")
    raw = b.download_path("editable-art.xml").read_bytes()
    result = ET.fromstring(raw)
    assert all(
        not any(key.startswith("Tusk") for key in node.attrib) for node in result.iter()
    )
    layers = result.findall("./DisplayItems/DisplayItem")
    assert [layer.attrib["ItemType"].rsplit(".", 1)[1] for layer in layers] == [
        "CardItem",
        *["ImageItem"] * 5,
        "ContentTextItem",
        "ContentImageItem",
    ]
    fields = [{p.attrib["name"]: p.attrib["value"] for p in layer} for layer in layers]
    assert float(fields[2]["LocationX"]) == 18
    svg_bounds = [
        round(float(fields[3][key]), 5)
        for key in ["LocationX", "LocationY", "Width", "Height"]
    ]
    assert svg_bounds == [42, 2, 12, 24], svg_bounds
    assert (
        fields[-2]["LiveField"]
        == "FirstInitial, SecondInitial, FirstName, MiddleName, Surname"
    )
    assert fields[-1]["LiveField"] == "ImageData"
    nodes = result.findall("./Images/Image")
    images = {image.attrib["Id"]: image.text or "" for image in nodes}
    assert len(images) == 5
    assert all(
        image.attrib["Id"]
        == net2_id(base64.b64decode(image.text or ""), image.attrib["Name"])
        for image in nodes
    )
    assert pixels(images[fields[0]["ImageId"]], [[0.01, 0.01], [0.03, 0.01]]) == [
        [32, 112, 176, 255],
        [255, 255, 255, 255],
    ]
    clear, left, right = pixels(
        images[fields[1]["ImageId"]], [[0.02, 0.02], [0.3, 0.75], [0.7, 0.75]]
    )
    assert clear[3] == 0 and left[0] > right[0] and left[2] < right[2]
    assert pixels(
        images[fields[3]["ImageId"]], [[0.02, 0.02], [0.5, 0.25], [0.5, 0.75]]
    ) == [
        [0, 0, 0, 0],
        [255, 0, 0, 255],
        [0, 255, 0, 255],
    ]
    assert pixels(images[fields[4]["ImageId"]], [[0.5, 0.5]])[0][3] == 255
    b.click("designer-export-zip")
    with zipfile.ZipFile(b.download_path("editable-art.zip")) as archive:
        assert archive.read("editable-art.xml") == raw

    # A plain Net2 XML keeps formats Tusk cannot export, instead of converting them.
    for node in model.iter():
        for key in [key for key in node.attrib if key.startswith("Tusk")]:
            del node.attrib[key]
    for prop in model.iter("Property"):
        if prop.get("name") == "ImageFill" and prop.get("value") == "Cover":
            prop.set("value", "Fit")
    sources = {image.get("Id"): image.text for image in model.findall("./Images/Image")}
    encoded = json.dumps(
        base64.b64encode(ET.tostring(model, encoding="utf-16")).decode()
    )
    b.choose_files(
        "designer-file",
        f'[[Uint8Array.from(atob({encoded}), ch => ch.charCodeAt(0)), "plain-art.xml"]]',
    )
    b.wait("$('designer-name').value === 'plain-art'")
    b.click("designer-export")
    plain = ET.parse(b.download_path("plain-art.xml")).getroot()
    kept = {image.get("Id"): image.text for image in plain.findall("./Images/Image")}
    assert all(kept.get(id) == data for id, data in sources.items())
    plain_ids = [
        {p.attrib["name"]: p.attrib["value"] for p in layer}.get("ImageId")
        for layer in plain.findall("./DisplayItems/DisplayItem")
    ]
    assert set(sources) <= set(plain_ids)


def designing_fractals_and_radial_repeats(b: Browser):
    def change(id, value):
        b.js(
            f"$('{id}').value = {json.dumps(value)}; $('{id}').dispatchEvent(new Event('change'))"
        )

    b.click("designer-tab", "designer-new", "designer-tool-fractal", "designer-add")
    b.wait("!!$('designer-art').querySelector('[data-layer=\"1\"] canvas')")
    b.shown("designer-fractal-option")
    change("designer-name", "fractal-rosette")
    for field, value in [("x", "45"), ("y", "15"), ("width", "10"), ("height", "10")]:
        change("designer-" + field, value)
    change("designer-fractal-axiom", "F+F+F+F")
    change("designer-fractal-rules", "F=FFFF\n# one rule per line")
    change("designer-fractal-angle", "90")
    change("designer-fractal-iterations", "12")
    b.click("designer-fractal-apply")
    b.wait_contains("designer-notice", "50,000 symbols")
    change("designer-fractal-rules", "F -> FF\n# custom square")
    change("designer-fractal-iterations", "2")
    change("designer-fractal-stroke", "0.5")
    b.click("designer-fractal-apply")
    assert b.text("designer-notice") == ""

    b.js("$('designer-radial-option').open = true")
    for field, value in [("x", "40"), ("y", "20"), ("count", "4")]:
        change("designer-radial-" + field, value)
    b.click("designer-radial-repeat")
    b.wait("$('designer-layers').children.length === 5")
    assert b.js("""return [...$('designer-art').querySelectorAll('[data-layer]')].slice(1)
        .map(layer => layer.style.transform)""") == [
        "",
        "rotate(90deg)",
        "rotate(180deg)",
        "rotate(270deg)",
    ]
    b.click("designer-undo")
    b.wait("$('designer-layers').children.length === 2")

    change("designer-radial-count", "3")
    change("designer-radial-sweep", "-90")
    b.click("designer-radial-rotate", "designer-radial-repeat", "designer-layer-3")
    assert b.js(
        "return [$('designer-x').value, $('designer-y').value, $('designer-rotation').value]"
    ) == ["35", "5", "0"]
    b.click("designer-undo")
    change("designer-radial-count", "4")
    change("designer-radial-sweep", "360")
    b.click("designer-radial-rotate", "designer-radial-repeat", "designer-save-project")
    project = b.download_path("fractal-rosette.tusk").read_bytes()
    model = ET.fromstring(project)
    editable = model.findall("./DisplayItems/DisplayItem")[1:]
    assert len(editable) == 4
    assert all(
        layer.get("TuskRules") == "F -> FF\n# custom square" for layer in editable
    )

    b.click("designer-new")
    encoded = json.dumps(base64.b64encode(project).decode())
    b.choose_files(
        "designer-file",
        f'[[Uint8Array.from(atob({encoded}), ch => ch.charCodeAt(0)), "fractal-rosette.tusk"]]',
    )
    b.wait("$('designer-layers').children.length === 5")
    b.click("designer-layer-1")
    assert (
        b.js("return $('designer-fractal-rules').value") == "F -> FF\n# custom square"
    )
    b.click("designer-export")
    raw = b.download_path("fractal-rosette.xml").read_bytes()
    model = ET.fromstring(raw)
    assert all(
        not any(key.startswith("Tusk") for key in node.attrib) for node in model.iter()
    )
    layers = model.findall("./DisplayItems/DisplayItem")[1:]
    fields = [{p.attrib["name"]: p.attrib["value"] for p in layer} for layer in layers]
    assert [
        (round(float(p["LocationX"]), 5), round(float(p["LocationY"]), 5))
        for p in fields
    ] == [
        (45, 15),
        (35, 25),
        (25, 15),
        (35, 5),
    ]
    images = {
        node.attrib["Id"]: node.text or "" for node in model.findall("./Images/Image")
    }
    assert [
        rgba[3]
        for rgba in tiff_at(images[fields[0]["ImageId"]], [[0.5, 0.025], [0.5, 0.5]])
    ] == [255, 0]


def filling_closed_fractals_from_recipes(b: Browser):
    def change(id, value):
        b.js(
            f"$('{id}').value = {json.dumps(value)}; $('{id}').dispatchEvent(new Event('change'))"
        )

    def centre():
        return b.js("""const canvas = $('designer-art').querySelector('[data-layer="1"] canvas');
            return [...canvas.getContext('2d').getImageData(
                canvas.width / 2, canvas.height / 2, 1, 1).data]""")

    b.click("designer-tab", "designer-new", "designer-tool-fractal", "designer-add")
    b.wait("!!$('designer-art').querySelector('[data-layer=\"1\"] canvas')")
    assert b.js("return $('designer-fractal-recipe').value") == "Koch snowflake"
    b.shown("designer-fractal-fill-option")
    assert centre()[3] == 0
    change("designer-fractal-fill", "evenodd")
    assert b.text("designer-secondary-color-label") == "Fill colour"
    change("designer-secondary-color", "#00ff00")
    assert centre() == [0, 255, 0, 255]

    change("designer-fractal-recipe", "Dragon curve")
    assert b.js(
        "return [$('designer-fractal-axiom').value, $('designer-fractal-fill-option').hidden]"
    ) == ["FX", True]
    assert b.js("return $('designer-secondary-color-option').hidden")
    b.click("designer-undo")
    assert b.js(
        "return [$('designer-fractal-recipe').value, $('designer-fractal-fill').value]"
    ) == ["Koch snowflake", "evenodd"]
    assert centre() == [0, 255, 0, 255]
    # Leave nothing unsaved for the next scenario's New card.
    b.click("designer-save-project")


def previewing_live_net2_data_in_designer(b: Browser):
    def change(id, value):
        b.js(
            f"$('{id}').value = {json.dumps(value)}; $('{id}').dispatchEvent(new Event('change'))"
        )

    b.click("designer-new")
    b.wait("$('designer-layers').children.length === 1")
    change("designer-name", "live-preview")
    b.click("designer-tool-name", "designer-add", "designer-add")
    change("designer-field", "position")
    b.click("designer-add")
    change("designer-field", "personnel")
    for key in (
        "middle-initial",
        "valid-from",
        "expires-end",
        "access-level",
        "department",
        "telephone",
        "extension",
        "fax",
        "alarm",
        "anti-passback",
        "email",
        "address-1",
    ):
        b.click("designer-add")
        change("designer-field", key)
    b.click("designer-tool-photo", "designer-add")
    sample = b.text("designer-art")

    b.js("""net2.calls = []; net2.edited[8] = {
        id: 8, firstName: 'Live', middleName: 'Middle', lastName: 'Person', hasImage: true,
        activateDate: '2026-10-15T00:00:00', expiryDate: '2027-10-14T23:59:00',
        telephone: '012345', extension: '878', fax: '567890', isAlarmUser: true, IsAntiPassbackUser: false,
        doorAccessPermissionSet: {accessLevels: [1]},
        customFields: [{id: 1, value: '15 Preview Road'}, {id: 9, value: 'person@example.net'},
                       {id: 10, value: 'Net2 position'}, {id: 14, value: 'NET2-09876'}],
    };
    net2.userDepartments = {8: [{id: 71, name: 'Preview department'}]};
    net2.previewImages = {8: 'iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAQAAAC1HAwCAAAAC0lEQVR42mP8/x8AAwMB/6X3lS8AAAAASUVORK5CYII='};
    """)
    change("designer-source", "net2")
    b.wait("!$('designer-live-controls').hidden")
    assert b.js("return net2.calls.filter(c => c.path.startsWith('/users'))") == []
    b.click("designer-live-load")
    b.wait("!$('designer-live-person').disabled")
    change("designer-live-person", "8")
    preview_values = [
        "Live Person",
        "Live M. Person",
        "Net2 position",
        "NET2-09876",
        "15/10/2026",
        "14/10/2027",
        "Working hours",
        "Preview department",
        "012345",
        "878",
        "567890",
        "Alarm User",
        "Not Anti-passback User",
        "person@example.net",
        "15 Preview Road",
    ]
    for value in preview_values:
        b.wait_contains("designer-art", value)
    b.wait("$('designer-art').querySelector('img')?.naturalWidth === 1")
    assert b.js(
        "return net2.calls.filter(c => c.path.startsWith('/users')).map(c => [c.method, c.path])"
    ) == [
        ["GET", "/users"],
        ["GET", "/users/8"],
        ["GET", "/users/8/departments"],
        ["GET", "/users/8/image"],
    ]
    b.click("designer-export")
    raw = b.download_path("live-preview.xml").read_text(encoding="utf-16")
    assert not any(
        text in raw
        for text in [
            "Live Person",
            "Net2 position",
            "NET2-09876",
            "Preview department",
            "person@example.net",
            "15 Preview Road",
            "iVBORw0KGgo",
        ]
    )
    assert "ImageData" in raw

    b.js("net2.holdPreviewImage = true")
    change("designer-live-person", "")
    change("designer-live-person", "8")
    b.wait("!!net2.releasePreviewImage")
    b.click("net2-disconnect")
    b.js("net2.releasePreviewImage()")
    b.wait(
        "!$('designer-live-sign-in').hidden && $('designer-live-person').options.length === 1"
    )
    assert "Live Person" not in b.text("designer-art")
    change("designer-source", "sample")
    b.wait_text("designer-art", sample)


def editing_multiple_layers(b: Browser):
    def select_layer(index, **modifiers):
        event = json.dumps({"bubbles": True, **modifiers})
        b.js(
            f"$('designer-layer-{index}').dispatchEvent(new MouseEvent('click', {event}))"
        )

    def selected():
        return b.js(
            "return [...$('designer-layers').querySelectorAll('[aria-selected=true]')]"
            ".map(row => Number(row.dataset.index))"
        )

    def key(name, **modifiers):
        event = json.dumps(
            {"key": name, "bubbles": True, "cancelable": True, **modifiers}
        )
        b.js(
            f"(document.activeElement || window).dispatchEvent(new KeyboardEvent('keydown', {event}))"
        )

    def x(index):
        return b.js(
            f"return parseFloat(document.querySelector('[data-layer=\"{index}\"]').style.left) * 85.6 / 100"
        )

    def position(index):
        left, top = (
            b.js(f"""const {{left, top}} = $('designer-art').querySelector('[data-layer="{index}"]').style;
            return [parseFloat(left) * 85.6 / 100, parseFloat(top) * 53.98 / 100]""")
        )
        return round(left, 3), round(top, 3)

    def pointer(index, dx=0, modifiers=0):
        x, y = b.js(f"""const node = document.querySelector('[data-layer="{index}"]');
            const r = node.getBoundingClientRect();
            const x = r.left + r.width / 2, y = r.top + r.height / 2;
            if (document.elementFromPoint(x, y)?.closest('[data-layer]') !== node) throw Error('Layer is obscured');
            return [x, y]""")
        for kind, offset, buttons in [
            ("mousePressed", 0, 1),
            ("mouseMoved", dx, 1),
            ("mouseReleased", dx, 0),
        ]:
            b.cdp(
                "Input.dispatchMouseEvent",
                {
                    "type": kind,
                    "button": "left",
                    "buttons": buttons,
                    "clickCount": 1,
                    "x": x + offset,
                    "y": y,
                    "modifiers": modifiers,
                },
            )

    b.cdp(
        "Emulation.setDeviceMetricsOverride",
        {
            "width": 1100,
            "height": 950,
            "deviceScaleFactor": 1,
            "mobile": False,
        },
    )
    b.js("window.confirm = () => true")
    b.click("designer-new", "designer-add", "designer-add", "designer-add")
    for index, (left, top, width, height) in enumerate(
        [(8, 12, 12, 6), (30, 17, 8, 8), (52, 24, 16, 10)], 1
    ):
        select_layer(index)
        for field, value in [
            ("x", left),
            ("y", top),
            ("width", width),
            ("height", height),
        ]:
            b.js(
                f"$('designer-{field}').value = {value}; $('designer-{field}').dispatchEvent(new Event('change'))"
            )

    select_layer(1)
    select_layer(3, ctrlKey=True)
    assert selected() == [3, 1]
    select_layer(1, shiftKey=True)
    assert selected() == [3, 2, 1]
    b.js("$('designer-layers').focus()")
    key("ArrowUp", ctrlKey=True)
    key(" ", ctrlKey=True)
    assert selected() == [3, 1]
    b.js("$('designer-card').scrollIntoView({block: 'center'})")
    pointer(2, modifiers=2)  # Ctrl
    assert selected() == [3, 2, 1]
    pointer(2, modifiers=4)  # Cmd
    assert selected() == [3, 1]
    assert b.text("designer-selected") == "2 layers selected"
    assert b.js(
        "return $('designer-selection').hidden && $('designer-selection-group').children.length === 2"
    )

    assert (
        b.js("return $('designer-alignment').getAttribute('aria-label')")
        == "Align to selection"
    )
    for edge, first, last in [
        ("left", (8, 12), (8, 24)),
        ("center", (32, 12), (30, 24)),
        ("right", (56, 12), (52, 24)),
        ("top", (8, 12), (52, 12)),
        ("middle", (8, 20), (52, 18)),
        ("bottom", (8, 28), (52, 24)),
    ]:
        b.click(f"designer-align-{edge}")
        assert (position(1), position(2), position(3)) == (first, (30, 17), last), edge
        b.click("designer-undo")
        assert (position(1), position(3), selected()) == ((8, 12), (52, 24), [3, 1])

    pointer(1, dx=27)
    assert x(1) > 8 and abs(x(3) - x(1) - 44) < 0.001 and abs(x(2) - 30) < 0.001
    b.click("designer-undo")
    assert abs(x(1) - 8) < 0.001 and selected() == [3, 1]
    b.js("$('designer-layer-3').querySelector('[data-lock]').click()")
    b.click("designer-align-right")
    assert (position(1), position(3)) == ((56, 12), (52, 24))
    b.click("designer-undo")
    key("ArrowRight", shiftKey=True)
    key("ArrowRight", shiftKey=True)
    assert abs(x(1) - 10) < 0.001 and abs(x(3) - 52) < 0.001
    key("z", ctrlKey=True)
    assert abs(x(1) - 8) < 0.001 and selected() == [3, 1]

    key("j", ctrlKey=True)
    assert selected() == [5, 2] and abs(x(2) - 9) < 0.001 and abs(x(5) - 53) < 0.001
    key("Delete")
    assert b.js("return $('designer-layers').children.length") == 4
    key("z", ctrlKey=True)
    assert selected() == [5, 2]
    key("a", ctrlKey=True)
    assert selected() == [5, 4, 3, 2, 1]
    key("Escape")
    assert selected() == [0]


def editing_layers_on_the_canvas(b: Browser):
    def key(name, code="", ctrl=False, shift=False):
        b.js(f"""window.dispatchEvent(new KeyboardEvent('keydown', {{key: {json.dumps(name)},
            code: {json.dumps(code)}, ctrlKey: {json.dumps(ctrl)}, shiftKey: {json.dumps(shift)}, cancelable: true}}))""")

    def drag(start, end):
        """Press at one fraction of the card and release at another."""
        rect = b.js(
            "const r = $('designer-card').getBoundingClientRect(); return [r.left, r.top, r.width, r.height]"
        )
        (x0, y0), (x1, y1) = [
            (rect[0] + rect[2] * fx, rect[1] + rect[3] * fy) for fx, fy in (start, end)
        ]
        for kind, x, y, buttons in [
            ("mousePressed", x0, y0, 1),
            ("mouseMoved", x1, y1, 1),
            ("mouseReleased", x1, y1, 0),
        ]:
            b.cdp(
                "Input.dispatchMouseEvent",
                {
                    "type": kind,
                    "button": "left",
                    "buttons": buttons,
                    "clickCount": 1,
                    "x": x,
                    "y": y,
                },
            )

    def value(id):
        return float(b.js(f"return $('{id}').value"))

    b.cdp(
        "Emulation.setDeviceMetricsOverride",
        {
            "width": 1100,
            "height": 950,
            "deviceScaleFactor": 1,
            "mobile": False,
        },
    )
    b.js("window.confirm = () => true")
    b.click("designer-new")
    b.wait("$('designer-layers').children.length === 1")
    b.js("$('designer-card').scrollIntoView({block: 'center'})")
    b.click("designer-tool-rectangle")
    assert b.js("return $('designer-stage').dataset.tool") == "rectangle"
    drag((0.2, 0.2), (0.6, 0.7))
    b.wait("$('designer-layers').children.length === 2")
    assert "Rectangle" in b.text("designer-layers")
    assert b.js("return $('designer-tool-move').getAttribute('aria-pressed')") == "true"
    assert abs(value("designer-width") - 85.6 * 0.4) < 0.5
    assert abs(value("designer-height") - 53.98 * 0.5) < 0.5
    x = value("designer-x")
    key("j", ctrl=True)
    b.wait("$('designer-layers').children.length === 3")
    assert abs(value("designer-x") - (x + 1)) < 0.001
    key("ArrowRight", shift=True)
    key("ArrowRight", shift=True)
    assert abs(value("designer-x") - (x + 3)) < 0.001
    key("z", ctrl=True)
    assert abs(value("designer-x") - (x + 1)) < 0.001, (
        "nudges in a row undo as one step"
    )
    b.click("designer-align-left")
    assert value("designer-x") == 0
    assert (
        b.js("return $('designer-alignment').getAttribute('aria-label')")
        == "Align to card"
    )
    b.js("""document.querySelector('#designer-layers [data-lock="2"]').click()""")
    assert b.js(
        "return $('designer-lock').checked && $('designer-align-left').disabled"
    )
    key("Delete")
    b.wait("$('designer-layers').children.length === 2")
    b.click("designer-tool-text")
    drag((0.1, 0.1), (0.1, 0.1))
    b.wait(
        "!$('designer-inline').hidden && document.activeElement.id === 'designer-inline'"
    )
    b.js("""const field = $('designer-inline');
        field.value = 'Typed on the card';
        field.dispatchEvent(new KeyboardEvent('keydown', {key: 'Enter', bubbles: true, cancelable: true}));""")
    b.wait_contains("designer-art", "Typed on the card")
    assert "Typed on the card" in b.text("designer-layers")
    assert b.js("return $('designer-inline').hidden")


SCENARIOS = [
    reading_and_copying_a_card,
    batch_assign_from_a_spreadsheet,
    signing_in_to_net2,
    uploading_portraits,
    adding_people,
    keeping_people_import_results,
    saving_cards_straight_to_net2,
    reissuing_marks_old_cards_lost,
    looking_up_who_holds_a_card,
    reader_feedback_waits_for_the_saved_card,
    managing_people,
    manage_release_workflows,
    designing_a_net2_card,
    designing_net2_photo_corners,
    exporting_stock_net2_toolbox_items,
    exporting_native_net2_shapes,
    exporting_editable_card_artwork,
    designing_fractals_and_radial_repeats,
    filling_closed_fractals_from_recipes,
    previewing_live_net2_data_in_designer,
    editing_multiple_layers,
    editing_layers_on_the_canvas,
    unplugging_and_browsers_without_webhid,
]


def main():
    dist = ROOT / "dist"
    for name in ["index.html", "tusk.js", "tusk_bg.wasm", ".nojekyll"]:
        assert (dist / name).is_file(), f"Build dist first: missing {name}"
    with serve(dist) as (url, scratch), chrome(scratch / "downloads") as browser:
        browser.command("url", {"url": url})
        for scenario in SCENARIOS:
            scenario(browser)
            assert browser.js("return errors") == [], (
                scenario.__name__,
                browser.js("return errors"),
            )
            print("passed:", scenario.__name__.replace("_", " "))
        if len(sys.argv) > 1:
            round_trip_net2_templates(browser, Path(sys.argv[1]))
    print(f"Static site smoke test passed: {len(SCENARIOS)} scenarios.")


if __name__ == "__main__":
    main()
