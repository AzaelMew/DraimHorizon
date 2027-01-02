#!/usr/bin/env python3
import argparse
import json
import secrets
import threading
import time
from copy import deepcopy
from datetime import datetime, timedelta, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, unquote, urlsplit

RATES = {"market_coins_per_item": None, "pool_coins": None, "hourly_coins": None, "market_share_bps": None}


def stamp(seconds=0):
    moment = datetime.now(timezone.utc) + timedelta(seconds=seconds)
    return moment.strftime("%Y-%m-%dT%H:%M:%SZ")


class Refused(Exception):
    def __init__(self, status, code, **details):
        super().__init__(code)
        self.status, self.code, self.details = status, code, details


def task(number, en, ru, unit, target, reward, **changes):
    value = {
        "id": str(number), "revision": 1, "title": {"en": en, "ru": ru},
        "description": {"en": f"{en}: mock task, nothing is paid.", "ru": f"{ru}: проверочное задание, без оплаты."},
        "state": "open", "my_state": "available", "can_accept": True, "mandatory": False,
        "mode": "shared", "priority": "medium", "due_at": stamp(2 * 86400),
        "progress": {"unit": unit, "target": target, "approved": 0, "mine": 0, "my_pending": 0,
                     "remaining": target, "pending_total": 0},
        "display": None, "reward": {**RATES, **reward}, "requires_worked_seconds": False,
    }
    value.update(changes)
    return value


class Board:
    def __init__(self, code):
        self.lock = threading.RLock()
        self.code, self.token = code, None
        self.events, self.claims, self.replies = [], {}, {}
        self.next_task = 100
        shulker = {"unit": "shulker", "items_per_unit": 1728}
        self.tasks = {t["id"]: t for t in [
            task(42, "Gather sand", "Добыть песок", "item", 5184,
                 {"kind": "market_half", "market_share_bps": 5000}, display=shulker, priority="high"),
            task(43, "Patrol the border", "Патруль границы", "second", 7200,
                 {"kind": "hourly", "hourly_coins": 50}, mode="per_person"),
            task(44, "Build the bridge", "Построить мост", "unit", 1, {"kind": "fixed_pool", "pool_coins": 100},
                 mode="individual", mandatory=True, my_state="accepted", can_accept=False, state="active"),
            task(45, "Harvest wheat", "Собрать пшеницу", "item", 640, {"kind": "unpaid"},
                 requires_worked_seconds=True, due_at=None, priority="low"),
        ]}
        week = {"base_coins": 500, "approved_bonus_coins": 0, "total_coins": 500, "unpriced_claims": 0,
                "payout": "accruing", "due_coins": 0, "paid_coins": 0}
        self.salary = {**week, "week_ends_at": stamp(3 * 86400), "previous_week": {
            **week, "week_ends_at": stamp(-4 * 86400), "payout": "due", "due_coins": 500}}

    def emit(self, kind, **content):
        self.events.append({"id": f"e{len(self.events) + 1}", "type": kind, **deepcopy(content)})

    def cursor(self):
        return f"c{len(self.events)}"

    def touch(self, item):
        progress = item["progress"]
        progress["remaining"] = progress["target"] - progress["approved"]
        item["revision"] += 1
        self.emit("task.updated", task=item)

    def find(self, number):
        if number not in self.tasks:
            raise Refused(404, "task_not_found")
        return self.tasks[number]

    def create(self):
        with self.lock:
            number, self.next_task = self.next_task, self.next_task + 1
            item = task(number, f"New task {number}", f"Новое задание {number}", "unit", 10,
                        {"kind": "fixed_pool", "pool_coins": 100})
            self.tasks[item["id"]] = item
            self.emit("task.created", task=item)

    def review(self):
        with self.lock:
            for claim in self.claims.values():
                if claim["state"] != "pending":
                    continue
                item = self.tasks[claim["task_id"]]
                progress = item["progress"]
                claim.update(state="approved", approved_amount=claim["amount"],
                             approved_worked_seconds=claim["worked_seconds"], reviewed_at=stamp())
                for key in ("approved", "mine"):
                    progress[key] += claim["amount"]
                for key in ("my_pending", "pending_total"):
                    progress[key] -= claim["amount"]
                if progress["approved"] >= progress["target"]:
                    item.update(state="completed", my_state="done", can_accept=False)
                self.touch(item)
                self.emit("claim.updated", claim=claim)
                self.salary["approved_bonus_coins"] += 10
                self.salary["total_coins"] += 10
                self.emit("salary.updated", salary=self.salary)

    def write(self, number, action, body):
        fields = {"request_id"} | ({"amount", "note", "worked_seconds"} if action == "submit" else set())
        if set(body) - fields:
            raise Refused(400, "unexpected_field")
        request = body.get("request_id")
        if not isinstance(request, str) or len(request) != 36:
            raise Refused(400, "invalid_request_id")
        key = (number, action, json.dumps(body, sort_keys=True))
        if request in self.replies:
            known, reply = self.replies[request]
            if known != key:
                raise Refused(409, "request_id_reused")
            return reply
        reply = deepcopy(getattr(self, action)(self.find(number), body))
        self.replies[request] = (key, reply)
        return reply

    def accept(self, item, _body):
        if item["my_state"] == "accepted":
            raise Refused(409, "already_accepted")
        if not item["can_accept"]:
            raise Refused(409, "task_closed")
        item.update(my_state="accepted", can_accept=False, state="active")
        self.touch(item)
        return 200, {"task": item}

    def release(self, item, _body):
        progress = item["progress"]
        if item["my_state"] != "accepted":
            raise Refused(409, "not_accepted")
        if item["mandatory"] or progress["mine"] or progress["my_pending"]:
            raise Refused(409, "release_blocked")
        item.update(my_state="available", can_accept=True)
        self.touch(item)
        return 200, {"task": item}

    def submit(self, item, body):
        progress, amount, worked = item["progress"], body.get("amount"), body.get("worked_seconds")
        if item["my_state"] != "accepted":
            raise Refused(409, "not_accepted")
        if type(amount) is not int or amount < 1:
            raise Refused(422, "invalid_amount")
        if item["requires_worked_seconds"] and (type(worked) is not int or not 1 <= worked <= 86400):
            raise Refused(422, "invalid_duration")
        if not item["requires_worked_seconds"] and worked is not None:
            raise Refused(422, "unexpected_duration")
        if len(body.get("note") or "") > 500:
            raise Refused(422, "note_too_long")
        if amount > progress["remaining"]:
            raise Refused(409, "amount_exceeds_remaining", remaining=progress["remaining"])
        claim = {"id": f"cl{len(self.claims) + 1}", "task_id": item["id"], "state": "pending", "amount": amount,
                 "worked_seconds": worked, "approved_amount": None, "approved_worked_seconds": None,
                 "note": body.get("note"), "reason": None, "created_at": stamp(), "reviewed_at": None}
        self.claims[claim["id"]] = claim
        progress["my_pending"] += amount
        progress["pending_total"] += amount
        self.touch(item)
        self.emit("claim.updated", claim=claim)
        return 202, {"task": item, "claim": claim}


class Handler(BaseHTTPRequestHandler):
    server: "Server"

    def answer(self, status, value=None, headers=()):
        body = b"" if value is None else json.dumps(value, ensure_ascii=False).encode()
        self.send_response(status)
        for name, text in (("Content-Type", "application/json"), ("Cache-Control", "no-store"),
                           ("Content-Length", str(len(body))), *headers):
            self.send_header(name, text)
        self.end_headers()
        self.wfile.write(body)

    def route(self, method):
        board = self.server.board
        url = urlsplit(self.path)
        parts = [unquote(part) for part in url.path.strip("/").split("/")]
        length = min(int(self.headers.get("Content-Length") or 0), 8192)
        raw = self.rfile.read(length)
        try:
            body = json.loads(raw) if raw else {}
        except ValueError:
            raise Refused(400, "invalid_json") from None
        if (method, parts) == ("POST", ["v1", "link"]):
            if set(body) != {"code"}:
                raise Refused(400, "unexpected_field")
            if board.code is None or body["code"] != board.code:
                raise Refused(401, "invalid_code")
            board.code, board.token = None, secrets.token_urlsafe(32)
            return 200, {"token": board.token, "expires_at": stamp(30 * 86400), "player": "MockWorker"}
        if board.token is None or self.headers.get("Authorization") != f"Bearer {board.token}":
            raise Refused(401, "invalid_token")
        if (method, parts) == ("DELETE", ["v1", "session"]):
            board.token, board.code = None, self.server.pairing
            return 204, None
        if method == "GET" and parts == ["v1", "tasks"]:
            return 200, {"cursor": board.cursor(), "tasks": list(board.tasks.values()),
                         "claims": list(board.claims.values()), "salary": board.salary}
        if method == "GET" and parts == ["v1", "salary"]:
            return 200, board.salary
        if method == "GET" and parts == ["v1", "changes"]:
            since = parse_qs(url.query).get("since", [""])[0]
            if not since[1:].isdigit() or int(since[1:]) > len(board.events):
                raise Refused(410, "cursor_expired")
            start = int(since[1:])
            events = board.events[start:start + 100]
            end = start + len(events)
            return 200, {"cursor": f"c{end}", "has_more": end < len(board.events), "events": events}
        if method == "GET" and len(parts) == 3 and parts[:2] == ["v1", "tasks"]:
            return 200, board.find(parts[2])
        if method == "POST" and len(parts) == 4 and parts[:2] == ["v1", "tasks"] \
                and parts[3] in ("accept", "release", "submit"):
            return board.write(parts[2], parts[3], body)
        raise Refused(404, "task_not_found")

    def handle_method(self, method):
        with self.server.board.lock:
            try:
                status, value = self.route(method)
                self.answer(status, value, [("X-Session-Expires-At", stamp(30 * 86400))])
            except Refused as error:
                self.answer(error.status, {"error": {"code": error.code, "message": error.code,
                                                     "details": error.details}})

    def do_GET(self):
        self.handle_method("GET")

    def do_POST(self):
        self.handle_method("POST")

    def do_DELETE(self):
        self.handle_method("DELETE")

    def log_message(self, format, *args):
        if not self.server.quiet:
            super().log_message(format, *args)


class Server(ThreadingHTTPServer):
    def __init__(self, port=0, code="MOCK-1234", quiet=False):
        super().__init__(("127.0.0.1", port), Handler)
        self.board, self.pairing, self.quiet = Board(code), code, quiet


def every(seconds, action):
    def loop():
        while True:
            time.sleep(seconds)
            action()
    if seconds > 0:
        threading.Thread(target=loop, daemon=True).start()


def main():
    parser = argparse.ArgumentParser(description="Local mock of the meower task API, revision 2.")
    parser.add_argument("--port", type=int, default=8787)
    parser.add_argument("--code", default="MOCK-1234", help="pairing code, valid again after an unlink")
    parser.add_argument("--review", type=float, default=60, help="approve pending claims every N seconds, 0 never")
    parser.add_argument("--create", type=float, default=120, help="add a task every N seconds, 0 never")
    args = parser.parse_args()
    server = Server(args.port, args.code)
    every(args.review, server.board.review)
    every(args.create, server.board.create)
    print(f"http://127.0.0.1:{server.server_address[1]}  pairing code: {args.code}", flush=True)
    try:
        server.serve_forever()
    except KeyboardInterrupt:
        pass


if __name__ == "__main__":
    main()
