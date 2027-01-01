# Runs in Artex's Linux. It looks to Artex like a model's API, and hands each question to Luma through its output.
# Only Artex knows the word. Arguments: the address, the port. The word comes in as the first line.
import hmac, itertools, json, queue, sys, threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

MOST = 40_000_000
lock, count, going = threading.Lock(), itertools.count(1), {}


def say(line):
    with lock:
        sys.stdout.write(json.dumps(line) + "\n")
        sys.stdout.flush()


class Door(BaseHTTPRequestHandler):
    def log_message(self, *_):
        pass

    def no(self, status, text):
        data = json.dumps({"error": {"message": text, "type": "invalid_request_error"}}).encode()
        self.send_response(status)
        self.send_header("Content-Type", "application/json")
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_POST(self):
        size = self.headers.get("Content-Length", "")
        if not hmac.compare_digest(self.headers.get("Authorization", "").encode(), b"Bearer " + word):
            return self.no(401, "This is not for you.")
        if self.path != "/v1/chat/completions" or not size.isdigit() or int(size) > MOST:
            return self.no(404, "There is nothing here.")
        try:
            body = json.loads(self.rfile.read(int(size)))
        except ValueError:
            return self.no(400, "This is not JSON.")
        name, parts = next(count), queue.Queue()
        going[name] = parts
        ended = False
        try:
            say({"id": name, "body": body})
            while not ended:
                part = parts.get()
                if "status" in part:
                    self.send_response(part["status"])
                    self.send_header("Content-Type", part["type"])
                    if part.get("wait"):
                        self.send_header("Retry-After", part["wait"])
                    self.end_headers()
                self.wfile.write(part.get("part", "").encode())
                self.wfile.flush()
                ended = part.get("end", False)
        except OSError:
            pass
        finally:
            del going[name]
            if not ended:
                say({"id": name, "stop": True})


word = sys.stdin.readline().strip().encode()
server = ThreadingHTTPServer((sys.argv[1], int(sys.argv[2])), Door)
server.daemon_threads = True
threading.Thread(target=server.serve_forever, daemon=True).start()
say({"ready": True})
for line in sys.stdin:
    answer = json.loads(line)
    to = going.get(answer.get("id"))
    if to:
        to.put(answer)
