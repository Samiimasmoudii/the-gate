"""Calendar feeds and editing the plan. Feeds come from a small server on this machine; nothing leaves it."""
import datetime as dt, http.server, json, os, sys, threading, time, unittest, urllib.request
from zoneinfo import ZoneInfo

sys.dont_write_bytecode = True
sys.path.insert(0, os.path.dirname(__file__))
import test_dashboard as base
import feeds, plans

PARIS = ZoneInfo("Europe/Paris")
D = dt.date


def ics(*events):
    return ("BEGIN:VCALENDAR\r\nVERSION:2.0\r\n" + "".join("BEGIN:VEVENT\r\n" + "\r\n".join(e) + "\r\nEND:VEVENT\r\n" for e in events) + "END:VCALENDAR\r\n").encode()


def got(data, first=D(2027, 1, 1), last=D(2027, 3, 31), tz=PARIS):
    return feeds.expand(feeds.parse(data, tz)[0], first, last, tz)


def days(rrule, start="20270104", **window):
    return [e["start"][5:10] for e in got(ics(["UID:a", "SUMMARY:x", f"DTSTART;VALUE=DATE:{start}", "RRULE:" + rrule]), **window)]


class Parsing(unittest.TestCase):
    def test_each_kind_of_repeat(self):
        jan = {"last": D(2027, 1, 31)}
        self.assertEqual(days("FREQ=DAILY;INTERVAL=10", **jan), ["01-04", "01-14", "01-24"])
        self.assertEqual(days("FREQ=DAILY;COUNT=2", **jan), ["01-04", "01-05"])
        self.assertEqual(days("FREQ=DAILY;UNTIL=20270106", **jan), ["01-04", "01-05", "01-06"])
        self.assertEqual(days("FREQ=WEEKLY;BYDAY=MO,TH;COUNT=4", **jan), ["01-04", "01-07", "01-11", "01-14"])
        # WKST decides which weeks an interval of two keeps (the example of RFC 5545).
        aug = {"first": D(1997, 8, 1), "last": D(1997, 9, 30)}
        self.assertEqual(days("FREQ=WEEKLY;INTERVAL=2;COUNT=4;BYDAY=TU,SU;WKST=MO", "19970805", **aug), ["08-05", "08-10", "08-19", "08-24"])
        self.assertEqual(days("FREQ=WEEKLY;INTERVAL=2;COUNT=4;BYDAY=TU,SU;WKST=SU", "19970805", **aug), ["08-05", "08-17", "08-19", "08-31"])
        self.assertEqual(days("FREQ=MONTHLY;BYDAY=2MO;COUNT=3", "20270111"), ["01-11", "02-08", "03-08"])
        self.assertEqual(days("FREQ=MONTHLY;BYDAY=-1FR;COUNT=3", "20270129"), ["01-29", "02-26", "03-26"])
        self.assertEqual(days("FREQ=MONTHLY;BYMONTHDAY=-1;COUNT=3", "20270131"), ["01-31", "02-28", "03-31"])
        self.assertEqual(days("FREQ=MONTHLY;COUNT=3", "20270131", last=D(2027, 6, 1)), ["01-31", "03-31", "05-31"])
        self.assertEqual(days("FREQ=MONTHLY;BYDAY=MO,TU,WE,TH,FR;BYSETPOS=-1;COUNT=3", "20270129"), ["01-29", "02-26", "03-31"])
        self.assertEqual(days("FREQ=YEARLY;BYMONTH=3,1;BYMONTHDAY=5", "20270105"), ["01-05", "03-05"])
        self.assertEqual(days("FREQ=YEARLY;BYDAY=2MO;BYMONTH=3", "20270308"), ["03-08"])
        self.assertEqual(days("FREQ=YEARLY;BYDAY=10MO;COUNT=1", "20270308"), ["03-08"])
        self.assertEqual(days("FREQ=YEARLY", "20200229", first=D(2027, 1, 1), last=D(2028, 12, 31)), ["02-29"])
        # Without a count it jumps straight to the days asked for, however long ago it started.
        self.assertEqual(days("FREQ=WEEKLY", "19700105", last=D(2027, 1, 12)), ["01-04", "01-11"])

    def test_summer_time_keeps_the_hour(self):
        out = got(ics(["UID:a", "SUMMARY:x", "DTSTART;TZID=Europe/Paris:20270322T090000", "DTEND;TZID=Europe/Paris:20270322T100000", "RRULE:FREQ=WEEKLY;COUNT=2"]))
        self.assertEqual([(e["start"], e["end"]) for e in out], [("2027-03-22T09:00:00+01:00", "2027-03-22T10:00:00+01:00"), ("2027-03-29T09:00:00+02:00", "2027-03-29T10:00:00+02:00")])

    def test_zones_dates_and_words(self):
        out = got(ics(["UID:a", "SUMMARY:Lunch\\, then\\; a walk\\n and", "  more", "LOCATION:Caf\\\\e", "URL:https://example.org/m", "DTSTART:20270105T110000Z", "DURATION:PT90M"],
                      ["UID:b", "SUMMARY:No such zone", "DTSTART;TZID=Mars/Base:20270105T080000", "URL:javascript:alert(1)"],
                      ["UID:c", "SUMMARY:Two days", "DTSTART;VALUE=DATE:20270106", "DTEND;VALUE=DATE:20270108", "BEGIN:VALARM", "DTSTART:19000101T000000Z", "END:VALARM"]))
        self.assertEqual(out[0]["title"], "Lunch, then; a walk and more")
        self.assertEqual((out[0]["start"], out[0]["end"], out[0]["url"], out[0]["place"]), ("2027-01-05T12:00:00+01:00", "2027-01-05T13:30:00+01:00", "https://example.org/m", "Caf\\e"))
        self.assertEqual((out[1]["start"], out[1]["url"]), ("2027-01-05T08:00:00+01:00", ""))
        self.assertEqual((out[2]["start"], out[2]["end"], out[2]["all_day"]), ("2027-01-06", "2027-01-07", True))

    def test_changed_left_out_extra_and_cancelled(self):
        base_ = ["UID:s", "SUMMARY:Stand-up", "DTSTART;TZID=Europe/Paris:20270104T090000", "RRULE:FREQ=DAILY;COUNT=5", "EXDATE;TZID=Europe/Paris:20270105T090000", "RDATE;TZID=Europe/Paris:20270120T090000"]
        moved = ["UID:s", "SUMMARY:Later today", "RECURRENCE-ID:20270106T080000Z", "DTSTART;TZID=Europe/Paris:20270106T150000"]
        off = ["UID:s", "RECURRENCE-ID;TZID=Europe/Paris:20270107T090000", "DTSTART;TZID=Europe/Paris:20270107T090000", "STATUS:CANCELLED"]
        out = got(ics(base_, moved, off, ["UID:z", "SUMMARY:Gone", "DTSTART:20270104T090000Z", "RRULE:FREQ=DAILY", "STATUS:CANCELLED"]))
        self.assertEqual(sorted((e["start"][5:16], e["title"]) for e in out), [("01-04T09:00", "Stand-up"), ("01-06T15:00", "Later today"), ("01-08T09:00", "Stand-up"), ("01-20T09:00", "Stand-up")])

    def test_broken_files_and_hostile_ones(self):
        events, skipped = feeds.parse(ics(["UID:1", "SUMMARY:bad", "DTSTART:yesterday"], ["UID:2", "SUMMARY:no start"],
                                          ["UID:3", "DTSTART:20270105T100000Z", "RRULE:FREQ=SECONDLY"], ["UID:4", "DTSTART:20270105T100000Z", "RRULE:FREQ=DAILY;INTERVAL=0"],
                                          ["UID:5", "SUMMARY:fine", "DTSTART:20270105T100000Z"]), PARIS)
        self.assertEqual(([e["title"] for e in events], skipped), (["fine"], 4))
        self.assertEqual(feeds.parse(b"\xff\x00 nonsense", PARIS), ([], 0))
        feeds.parse(b"BEGIN:VEVENT\r\nDTSTART" + b";a=1" * 20000 + b"\r\nEND:VEVENT", PARIS)
        t = time.monotonic()
        never = [["UID:%d" % n, "SUMMARY:never", "DTSTART;VALUE=DATE:00010101", "RRULE:FREQ=DAILY;BYMONTH=2;BYMONTHDAY=30"] for n in range(200)]
        counted = ["UID:c", "SUMMARY:far", "DTSTART;VALUE=DATE:00010101", "RRULE:FREQ=DAILY;COUNT=99999999"]
        self.assertEqual(got(ics(counted, *never)), [])
        self.assertLess(time.monotonic() - t, 10)


class Addresses(unittest.TestCase):
    def test_only_the_open_internet(self):
        for ip in ("127.0.0.1", "10.0.0.5", "172.16.1.1", "192.168.1.1", "169.254.169.254", "100.100.100.100", "0.0.0.0", "224.0.0.1", "::1", "fe80::1", "fd7a:115c:a1e0::1",
                   "::ffff:127.0.0.1", "64:ff9b::7f00:1", "2002:7f00:1::"):
            self.assertFalse(feeds.public(ip), ip)
        for ip in ("1.1.1.1", "2606:4700:4700::1111"):
            self.assertTrue(feeds.public(ip), ip)
        for bad in ("http://example.org/a.ics", "ftp://example.org/a", "file:///etc/passwd", "https://u:p@example.org/a", "nonsense", "https://exa mple.org/", "https://example.org:99999/"):
            with self.assertRaises(feeds.FeedError, msg=bad):
                feeds.fetch(bad)
        for private in ("https://127.0.0.1/secret.ics", "webcal://localhost/secret.ics", "https://[::1]/secret.ics", "https://2130706433/secret.ics"):
            with self.assertRaises(feeds.FeedError) as e:
                feeds.fetch(private)
            self.assertIn("private network", str(e.exception))
            self.assertNotIn("secret", str(e.exception))
        self.assertEqual(feeds.address("webcal://example.org/a.ics")[0], "https://example.org/a.ics")

    def test_redirects_size_and_time(self):
        os.environ["SKYNET_FEEDS_TEST_HOST"] = "127.0.0.1"
        limit, wait = feeds.LIMIT, feeds.TIMEOUT
        with serve() as url:
            try:
                self.assertIn(b"VCALENDAR", feeds.fetch(url + "/hop"))
                for path, word in (("/private", "private network"), ("/loop", "too many"), ("/missing", "404"), ("/page", "whole calendar")):
                    with self.assertRaises(feeds.FeedError) as e:
                        feeds.fetch(url + path)
                    self.assertIn(word, str(e.exception), path)
                feeds.LIMIT = 100
                with self.assertRaisesRegex(feeds.FeedError, "larger"):
                    feeds.fetch(url + "/secret-token.ics")
                feeds.LIMIT, feeds.TIMEOUT = limit, 1
                with self.assertRaisesRegex(feeds.FeedError, "too long"):
                    feeds.fetch(url + "/slow")
            finally:
                feeds.LIMIT, feeds.TIMEOUT = limit, wait
                del os.environ["SKYNET_FEEDS_TEST_HOST"]


FEED = {"text": ics(["UID:a", "SUMMARY:Dentist <b>", "DTSTART:20270105T100000Z", "DTEND:20270105T110000Z"]), "down": False}


class Feed(http.server.BaseHTTPRequestHandler):
    def log_message(self, *a):
        pass

    def do_GET(self):
        hops = {"/hop": "/secret-token.ics", "/private": "https://127.0.0.2/a.ics", "/loop": "/loop"}
        if self.path in hops:
            self.send_response(302)
            self.send_header("Location", hops[self.path])
            return self.end_headers()
        if self.path == "/slow":
            self.send_response(200)
            self.end_headers()
            try:
                for _ in range(30):
                    self.wfile.write(b"x")
                    time.sleep(.2)
            except OSError:
                pass
            return
        if FEED["down"] or self.path.startswith("/missing"):
            return self.send_error(404)
        body = b"<html>sign in</html>" if self.path == "/page" else FEED["text"]
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)


class serve:
    def __enter__(self):
        self.server = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Feed)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        return f"http://127.0.0.1:{self.server.server_port}"

    def __exit__(self, *a):
        self.server.shutdown()
        self.server.server_close()


PLAN = ("# Plan, from 1 December 2026 to 28 February 2027\n\n## Weeks 1 to 4, to 31 December: foundations\n- [ ] Ship app\n  keep this line with it\n- [ ] Second thing\nGate: it works\n\n"
        "## Built outside the plan\n- [x] Old thing\n\n## Ideas, not promised\n- [ ] Trigger runner\n\n## Later\n- Big idea\n")


class Calendar(base.Dashboard):
    def start(self):
        self.env["SKYNET_FEEDS_TEST_HOST"] = "127.0.0.1"
        (self.home / "skynet/plan.md").write_bytes(PLAN.encode())
        (self.home / "center").mkdir(exist_ok=True)
        super().start()

    def stages(self):
        return self.call("/api/state")["timeline"]["stages"]

    def goal(self, title):
        return next((t for s in self.stages() for t in s["tasks"] if t["title"] == title), None)

    def plan(self):
        return (self.home / "skynet/plan.md").read_bytes().decode()

    def act(self, title, action, body=None, code=200):
        g = self.goal(title)
        if action in ("move", "remove"):
            body = {"line": g["line"], "text": g["text"], **(body or {})}
        return self.call(f"/api/plan/{g['slug']}/{action}", body or {}, code)

    def add(self, text, code=200, **kw):
        return self.call("/api/plan/new", {"text": text, "stage": "Later", **kw}, code)

    def test_add_checks_the_words(self):
        for bad in ("", "  ", "two\nlines", "- a list", "## heading", "[x] box", "gate: none", "x" * 201, "...", "Ship app", "ship, APP!"):
            self.assertIn("error", self.add(bad, 400), bad)
        self.add("x", 400, stage="No such stage")
        self.add("x", 400, **{"from": "2027-02-02", "to": "2027-01-01"})
        self.assertIn("not a date", self.add("x", 400, **{"from": "soon"})["error"])
        self.add("x", 400, status="Great")
        self.assertEqual(self.plan(), PLAN)

    def test_add_rename_move_remove_and_bring_back(self):
        self.add("Learn Rust", **{"from": "2027-01-05", "to": "2027-01-09"})
        self.assertEqual(self.plan(), PLAN.replace("- Big idea\n", "- Big idea\n- [ ] Learn Rust\n"))
        self.assertEqual((self.home / "skynet/plan.md.before").read_bytes().decode(), PLAN)
        key = self.goal("Learn Rust")["slug"]
        self.act("Learn Rust", "rename", {"title": "Learn Zig", "was": "Learn Rust"})
        g = self.goal("Learn Zig")
        self.assertEqual((g["slug"], g["from"], g["text"]), (key, "2027-01-05", "Learn Rust"))
        self.assertIn("Renamed", g["log"][0]["text"])
        self.act("Learn Zig", "rename", {"title": "Other", "was": "Learn Rust"}, 400)
        self.act("Learn Zig", "rename", {"title": "Ship app", "was": "Learn Zig"}, 400)
        self.add("Learn Zig", 400)
        self.act("Learn Zig", "move", {"stage": self.stages()[0]["key"]})
        self.assertIn("- [ ] Second thing\n- [ ] Learn Rust\nGate", self.plan())
        before = self.plan()
        self.act("Learn Zig", "move", {"stage": "Later", "text": "Something else"}, 400)
        self.act("Learn Zig", "remove", {"line": 3}, 400)
        self.assertEqual(self.plan(), before)
        undo = self.act("Learn Zig", "remove")["undo"]
        self.assertNotIn("Learn Rust", self.plan())
        self.call("/api/plan/undo", {"id": undo})
        self.assertEqual(self.plan(), before)
        self.assertEqual(self.goal("Learn Zig")["from"], "2027-01-05")
        self.call("/api/plan/undo", {"id": undo}, 400)

    def test_windows_line_ends_and_what_is_under_a_goal_stay(self):
        (self.home / "skynet/plan.md").write_bytes(PLAN.replace("\n", "\r\n").encode())
        self.add("New one", stage=self.stages()[0]["key"])
        self.act("Second thing", "set", {"status": "Done"})
        self.assertEqual(self.plan(), PLAN.replace("- [ ] Second thing\n", "- [x] Second thing\n- [ ] New one\n").replace("\n", "\r\n"))

    def test_ideas(self):
        self.assertEqual(self.goal("Trigger runner")["status"], "Idea")
        self.add("Big one", stage="Ideas, not promised")
        self.assertEqual(self.goal("Big one")["status"], "Idea")
        self.act("Trigger runner", "set", {"status": "Planned"})
        self.assertEqual(self.goal("Trigger runner")["status"], "Planned")
        self.act("Ship app", "set", {"status": "Idea"})
        self.act("Ship app", "set", {"from": "2026-12-01", "to": "2026-12-02"})
        self.assertEqual((self.goal("Ship app")["status"], self.goal("Ship app")["late"]), ("Idea", False))

    def test_dates_can_go_back_to_automatic(self):
        self.act("Ship app", "set", {"from": "2026-12-05", "to": "2026-12-09"})
        self.assertFalse(self.goal("Ship app")["guess"])
        self.assertIn("both", self.act("Ship app", "set", {"from": "", "to": "2026-12-09"}, 400)["error"])
        self.act("Ship app", "set", {"from": "", "to": ""})
        self.assertTrue(self.goal("Ship app")["guess"])

    def test_finished_day_and_an_agent_cannot_finish(self):
        f = self.home / "center/plan/ship-app.md"
        f.parent.mkdir(parents=True, exist_ok=True)
        f.write_text("# Ship app\n\nStatus: Working\nOwner note: ask first\n\n- 2026-12-01 10:00 Started\n  second line\nA free note.\nStatus: Done\n")
        g = self.goal("Ship app")
        self.assertEqual((g["done"], g["says_done"], g["status"], g["finished"]), (False, True, "Waiting", ""))
        self.assertIn("- [ ] Ship app", self.plan())
        self.act("Ship app", "set", {"status": "Done"})
        g = self.goal("Ship app")
        today = self.call("/api/state")["timeline"]["today"]
        self.assertEqual((g["done"], g["says_done"], g["finished"], g["from"], g["guess"]), (True, False, today, today, False))
        for kept in ("Owner note: ask first\n", "  second line\n", "A free note.\n", "- 2026-12-01 10:00 Started\n"):
            self.assertIn(kept, f.read_text())
        self.act("Ship app", "set", {"status": "Working"})
        self.assertEqual(self.goal("Ship app")["finished"], "")
        self.call("/api/plan", {"line": self.goal("Ship app")["line"], "text": "Ship app", "done": True})
        self.assertEqual(self.goal("Ship app")["finished"], today)
        self.add("Old work", status="Done", **{"from": "2025-03-01", "to": "2025-03-05"})
        self.assertEqual((self.goal("Old work")["finished"], self.goal("Old work")["from"]), ("2025-03-05", "2025-03-01"))
        self.assertNotIn("Old work", [h["text"] for h in self.call("/api/state")["history"]])

    def test_no_two_goals_share_a_file_in_any_script(self):
        (self.home / "skynet/plan.md").write_text("## Now\n- [ ] تعلم اللغة\n- [ ] تعلم السباحة\n- [ ] Same\n- [ ] Same\n- [ ] C++\n- [ ] C\n")
        all_ = self.stages()[0]["tasks"]
        self.assertEqual(len({t["slug"] for t in all_}), 6)
        self.assertTrue(all(plans.re.fullmatch(r"[a-z0-9-]+", t["slug"]) for t in all_))
        for t, day in zip(all_, range(1, 7)):
            self.call(f"/api/plan/{t['slug']}/set", {"from": f"2027-01-0{day}", "to": f"2027-01-0{day}"})
        self.assertEqual([t["from"][-1] for t in self.stages()[0]["tasks"]], list("123456"))
        self.add("تعلم الطبخ", stage="Now")
        self.assertEqual(len({t["slug"] for t in self.stages()[0]["tasks"]}), 7)

    def test_feeds_and_the_address_stays_secret(self):
        with serve() as url:
            secret = url + "/secret-token.ics"
            answers = [self.call("/api/calendars", {"name": "Work", "url": url + "/missing?k=secret-token"}, 400),
                       self.call("/api/calendars", {"name": "Work", "url": "https://10.0.0.1/secret-token"}, 400),
                       self.call("/api/calendars", {"name": "", "url": secret}, 400)]
            c = self.call("/api/calendars", {"name": "Work", "url": secret})
            answers.append(self.call("/api/calendars", {"name": "Twice", "url": secret}, 400))
            self.assertEqual((c["name"], c["host"], c["error"]), ("Work", "127.0.0.1", ""))
            stored = self.home / ".config/skynet/calendars.json"
            self.assertEqual(stored.stat().st_mode & 0o777, 0o600)
            self.assertEqual({f.stat().st_mode & 0o777 for f in (self.home / ".config/skynet/calendar-cache").iterdir()}, {0o600})
            out = self.call("/api/calendar?from=2027-01-01&to=2027-01-31")
            self.assertEqual([(e["title"], e["name"], e["start"]) for e in out["events"]], [("Dentist <b>", "Work", "2027-01-05T10:00:00+00:00")])
            FEED["down"] = True
            try:
                bad = self.call(f"/api/calendars/{c['id']}/refresh", {})
            finally:
                FEED["down"] = False
            self.assertIn("404", bad["error"])
            self.assertTrue(bad["read_at"])
            after = self.call("/api/calendar?from=2027-01-01&to=2027-01-31")
            self.assertEqual(len(after["events"]), 1)   # the old copy stays
            answers += [c, out, bad, after, self.call("/api/state")]
            self.assertNotIn("secret-token", json.dumps(answers))
            self.call(f"/api/calendars/{c['id']}/remove", {})
            self.assertEqual(self.call("/api/calendar?from=2027-01-01&to=2027-01-31")["events"], [])
            self.assertEqual(list((self.home / ".config/skynet/calendar-cache").iterdir()), [])
        for q in ("", "from=2027-01-01", "from=2027-01-01&to=2028-06-01", "from=2027-02-01&to=2027-01-01", "from=x&to=y"):
            self.call("/api/calendar?" + q, code=400)

    def test_reminders_by_day_and_the_plan_as_a_file(self):
        self.call("/api/remind", {"text": "Pay; rent, now " + "é" * 90, "date": "2030-01-05", "time": "08:30"})
        for bad in ({"text": "", "date": "2030-01-05"}, {"text": "x", "date": "no"}, {"text": "x", "date": "2020-01-01"}):
            self.call("/api/remind", bad, 400)
        self.db("INSERT INTO items(text,due,repeat,created) VALUES('Vitamins','2030-01-01T07:00:00+00:00','daily','x')")
        r = self.call("/api/calendar?from=2030-01-04&to=2030-01-06")["reminders"]
        self.assertEqual([(x["text"][:8], x["at"][:16]) for x in r], [("Vitamins", "2030-01-04T07:00"), ("Vitamins", "2030-01-05T07:00"), ("Pay; ren", "2030-01-05T08:30"), ("Vitamins", "2030-01-06T07:00")])
        self.act("Ship app", "set", {"from": "2027-01-05", "to": "2027-01-06"})
        raw = self.call("/plan.ics")
        self.assertTrue(raw.startswith(b"BEGIN:VCALENDAR\r\n") and raw.endswith(b"END:VCALENDAR\r\n"))
        self.assertTrue(all(len(x) <= 75 for x in raw.split(b"\r\n")))
        self.assertEqual(raw.count(b"\n"), raw.count(b"\r\n"))
        for word in (b"DTSTAMP:", b"UID:goal-ship-app@skynet", b"RRULE:FREQ=DAILY", b"BEGIN:VTIMEZONE"):
            self.assertIn(word, raw)
        self.assertNotIn(b"Second thing", raw)   # no dates of its own
        events, skipped = feeds.parse(raw, ZoneInfo("UTC"))
        self.assertEqual((skipped, sorted(e["title"][:8] for e in events)), (0, ["Pay; ren", "Ship app", "Vitamins"]))
        shown = feeds.expand(events, D(2027, 1, 1), D(2027, 1, 31), ZoneInfo("Europe/Paris"))
        self.assertEqual([(e["start"], e["end"]) for e in shown], [("2027-01-05", "2027-01-06")])

    def test_only_the_owner_and_only_the_page(self):
        friend = {"Tailscale-User-Login": "friend@github", "X-Skynet": "1"}
        for path in ("/plan.ics", "/calendar.js", "/api/calendar?from=2027-01-01&to=2027-01-02"):
            self.call(path, code=403, headers={})
            self.call(path, code=403, headers=friend)
        for path in ("/api/plan/new", "/api/plan/undo", "/api/plan/ship-app/rename", "/api/plan/ship-app/move", "/api/plan/ship-app/remove",
                     "/api/calendars", "/api/calendars/0123456789ab/remove", "/api/calendars/0123456789ab/refresh", "/api/remind"):
            self.call(path, {}, 403, friend)
            self.call(path, {}, 403, {"Tailscale-User-Login": "alex@github", "X-Forwarded-For": base.AWAY})
        self.assertEqual(self.plan(), PLAN)


    def test_today_on_the_first_page(self):
        """The main goal and today's events. A calendar file that cannot be read must not take the page down."""
        s = self.call("/api/state")
        self.assertIsNone(s["focus"])        # no goal has a next step yet
        self.assertEqual(s["today_events"], [])
        day = s["timeline"]["today"].replace("-", "")
        FEED["text"] = ics(["UID:a", "SUMMARY:Dentist", "DTSTART;VALUE=DATE:" + day], ["UID:b", "SUMMARY:Long ago", "DTSTART;VALUE=DATE:20200101"])
        with serve() as url:
            self.call("/api/calendars", {"name": "Mine", "url": url + "/a.ics"})
        self.assertEqual([e["title"] for e in self.call("/api/state")["today_events"]], ["Dentist"])
        broken = next(self.home.rglob("calendars.json"))
        broken.write_text("not json")
        self.assertEqual(self.call("/api/state")["today_events"], [])


class Focus(unittest.TestCase):
    def pick(self, *goals, today="2027-01-10"):
        base_ = {"done": False, "next": "Do it", "status": "Working", "progress": 0, "project": "", "guess": False, "late": False, "to": "2027-01-17"}
        stage = {"from": "2027-01-01", "to": "2027-01-31", "tasks": [{**base_, "slug": g["title"], **g} for g in goals]}
        later = {"from": "2027-02-01", "to": "2027-02-28", "tasks": [{**base_, "slug": "x", "title": "Next stage", "to": "2027-01-01"}]}
        got = plans.focus({"today": today, "stages": [stage, later, {"from": None, "to": None, "tasks": []}]})
        return got and got["title"]

    def test_which_goal_comes_first(self):
        near, far = {"title": "Near", "to": "2027-01-12"}, {"title": "Far", "to": "2027-01-30"}
        self.assertEqual(self.pick(far, near), "Near")
        self.assertEqual(self.pick(far, {**near, "status": "Planned"}), "Far")
        self.assertEqual(self.pick(far, {**near, "status": "Waiting"}, {**near, "done": True}, {**near, "status": "Idea"}, {**near, "next": ""}), "Far")
        self.assertIsNone(self.pick({**near, "next": ""}))
        self.assertIsNone(self.pick(near, today="2027-03-10"))

# Only the tests written here: the ones of the parent class run in their own file.
for name in [n for n in dir(base.Dashboard) if n.startswith("test_") and n not in Calendar.__dict__]:
    setattr(Calendar, name, None)


if __name__ == "__main__":
    unittest.main()
