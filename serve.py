"""serve.py PORT: serve catalog/ on 127.0.0.1, for Tailscale to forward /launcher there.

To play a slow server, put KB a second and seconds before each answer into the file `slow` here:
echo 200 1 > slow. It works at once, till the file is removed.
"""
import functools, http.server, os, re, sys, threading, time
from pathlib import Path

CATALOG = Path(__file__).resolve().parent / "catalog"
SLOW = Path(__file__).resolve().parent / "slow"
# All downloads share the speed, as they do a real line.
line = threading.Lock()


def slowness():
    """KB a second, 0 for any, and seconds to wait."""
    try:
        speed, wait, *_ = [*map(float, SLOW.read_text().split()), 0, 0]
    except (OSError, ValueError):
        return 0, 0
    return speed, wait


class Handler(http.server.SimpleHTTPRequestHandler):
    """Tells unchanged files by ETag, as real servers do, and not only by date."""
    def tag(self):
        try:
            s = os.stat(self.translate_path(self.path))
        except OSError:
            return None
        return f'"{s.st_mtime_ns:x}-{s.st_size:x}"'

    def do_GET(self):
        time.sleep(slowness()[1])
        if (tag := self.tag()) and self.headers["If-None-Match"] == tag:
            self.send_response(304)
            self.end_headers()
        elif (at := re.fullmatch(r"bytes=(\d+)-", self.headers["Range"] or "")) and tag:
            self.send_rest(int(at[1]))
        else:
            super().do_GET()

    def send_rest(self, at):
        """A file from that byte on, for a download that was cut short."""
        path = self.translate_path(self.path)
        if not os.path.isfile(path):
            return self.send_error(404)
        with open(path, "rb") as f:
            size = os.fstat(f.fileno()).st_size
            if at >= size:
                return self.send_error(416)
            f.seek(at)
            self.send_response(206)
            self.send_header("Content-Type", self.guess_type(path))
            self.send_header("Content-Length", str(size - at))
            self.send_header("Content-Range", f"bytes {at}-{size - 1}/{size}")
            self.end_headers()
            self.copyfile(f, self.wfile)

    def copyfile(self, source, outputfile):
        while piece := source.read(16 << 10):
            if speed := slowness()[0]:
                with line:
                    time.sleep(len(piece) / speed / 1000)
            outputfile.write(piece)

    def end_headers(self):
        if tag := self.tag():
            self.send_header("ETag", tag)
        super().end_headers()

    def list_directory(self, path):
        self.send_error(404)

    def log_message(self, format, *args):
        if "/images/" not in self.path:
            super().log_message(format, *args)


if __name__ == "__main__":
    handler = functools.partial(Handler, directory=CATALOG)
    http.server.ThreadingHTTPServer(("127.0.0.1", int(sys.argv[1])), handler).serve_forever()
