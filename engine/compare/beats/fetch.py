"""Gets files from public addresses, and checks them against the sums in `sources.tsv`.

Everything lands in WORK/raw/SET/ under its own name. No path from an archive is ever used as a path on this disk."""

import hashlib
import io
import re
import struct
import threading
import time
import urllib.error
import urllib.request
import zipfile
import zlib
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path

HERE = Path(__file__).resolve().parent
SOURCES = HERE / "sources.tsv"


last_asked, one_by_one = [0.0], threading.Lock()


def ask(url, first=None, last=None):
    """The bytes of an address, or only a part of them. When a server says that we ask too much, we wait as long as it
    wants."""
    headers = {"User-Agent": "beat-test-set"}
    if first is not None:
        headers["Range"] = f"bytes={first}-{'' if last is None else last}"
    for attempt in range(6):
        if "zenodo.org" in url:  # It allows 133 requests in a minute.
            with one_by_one:
                time.sleep(max(0.0, last_asked[0] + 0.6 - time.monotonic()))
                last_asked[0] = time.monotonic()
        try:
            with urllib.request.urlopen(urllib.request.Request(url, headers=headers), timeout=60) as answer:
                if first is not None and answer.status != 206:
                    raise OSError("this server can't send a part of a file")
                return answer.read(), answer.headers
        except urllib.error.HTTPError as error:
            if error.code not in (429, 500, 502, 503, 504) or attempt == 5:
                raise
            pause = error.headers.get("Retry-After", "")
            time.sleep(min(int(pause), 120) + 1 if pause.isdigit() else 20)
        except OSError:
            if attempt == 5:
                raise
            time.sleep(2 + 3 * attempt)


class Remote(io.RawIOBase):
    """A file on a server that can be read in parts, so that a few songs don't cost a whole archive."""

    def __init__(self, url):
        self.url, self.at = url, 0
        _, headers = ask(url, 0, 0)
        self.size = int(headers["Content-Range"].split("/")[1])

    def readable(self):
        return True

    def seekable(self):
        return True

    def tell(self):
        return self.at

    def seek(self, to, whence=0):
        self.at = to + (0, self.at, self.size)[whence]
        return self.at

    def readinto(self, buffer):
        if self.at >= self.size:
            return 0
        data, _ = ask(self.url, self.at, min(self.at + len(buffer), self.size) - 1)
        buffer[: len(data)] = data
        self.at += len(data)
        return len(data)


def safe(name):
    """A plain file name: no folders, no odd signs."""
    return re.sub(r"[^A-Za-z0-9._-]", "_", name.replace("\\", "/").split("/")[-1]).lstrip(".") or "file"


def known():
    """The sums that we wrote down the first time: (set, file) -> sum."""
    if not SOURCES.exists():
        return {}
    lines = [line.split("\t") for line in SOURCES.read_text().splitlines()[1:]]
    return {(line[0], line[1]): line[2] for line in lines}


class Store:
    """The raw files of one set."""

    def __init__(self, work, name):
        self.name, self.folder = name, Path(work) / "raw" / name
        self.folder.mkdir(parents=True, exist_ok=True)
        self.sums, self.used, self.credit = known(), {}, {}

    def path(self, name):
        return self.folder / safe(name)

    def keep(self, name, url):
        """Checks a file that is on the disk, and remembers where it came from."""
        sha = hashlib.sha256(self.path(name).read_bytes()).hexdigest()
        want = self.sums.get((self.name, safe(name)))
        if want and want != sha:
            raise SystemExit(f"{name} is not the file that we used: {sha} instead of {want}")
        self.used[safe(name)] = (sha, url)
        return self.path(name)

    def get(self, url, name=None, first=None, last=None):
        name = name or url.split("/")[-1]
        path = self.path(name)
        if not path.exists():
            data, _ = ask(url, first, last)
            self.write(path, data)
        return self.keep(name, url)

    def write(self, path, data):
        half = path.with_name(path.name + ".half")
        half.write_bytes(data)
        half.rename(path)

    def from_zip(self, url, wanted):
        """Takes some files out of an archive on a server. `wanted` is {name in the archive: name on this disk}. Each
        file is one request, and never more than three at once, because public servers ask for that."""
        missing = {inside: name for inside, name in wanted.items() if not self.path(name).exists()}
        if missing:
            with zipfile.ZipFile(io.BufferedReader(Remote(url), 1 << 18)) as archive:
                todo = [(archive.getinfo(inside), name) for inside, name in missing.items()]
            with ThreadPoolExecutor(3) as pool:
                list(pool.map(lambda item: self.write(self.path(item[1]), member(url, item[0])), todo))
        return {inside: self.keep(name, f"{url}#{inside}") for inside, name in wanted.items()}


def member(url, info):
    """One file of an archive on a server."""
    if info.file_size > 200e6:
        raise SystemExit(f"{info.filename} is too big")
    # The short text before the data can be longer than in the list at the end of the archive, so we ask for more.
    last = info.header_offset + 30 + len(info.filename.encode()) + 1000 + info.compress_size
    data, _ = ask(url, info.header_offset, last)
    name, extra = struct.unpack("<HH", data[26:30])
    data = data[30 + name + extra :][: info.compress_size]
    if info.compress_type == zipfile.ZIP_DEFLATED:
        data = zlib.decompressobj(-15).decompress(data, info.file_size + 1)
    if len(data) != info.file_size or zlib.crc32(data) != info.CRC:
        raise SystemExit(f"{info.filename} arrived broken")
    return data
