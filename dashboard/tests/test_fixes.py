"""What the audit of 30 December found, one test for each."""
import contextlib, datetime as dt, http.client, json, os, pathlib, shutil, socket, sqlite3, subprocess, sys, threading, time, unittest, urllib.parse, urllib.request
from unittest import mock
from zoneinfo import ZoneInfo

sys.path.insert(0, os.path.dirname(__file__))
import test_dashboard as base
from test_skynet import Base
import briefs, core, dashboard, when

UTC = ZoneInfo("UTC")
THU = dt.datetime(2026, 12, 17, 11, 20, tzinfo=UTC)


class Dates(unittest.TestCase):
    def check(self, text, expect, title, repeat=None):
        got = when.parse(text, THU)
        self.assertEqual((got[0] and f"{got[0]:%Y-%m-%d %H:%M}", got[1], got[2]), (expect, repeat, title), f"{text} ({when.doubt(text, THU)})")

    def test_calendar_dates(self):
        self.check("remind me to call mom on 5 January at 10:00", "2027-01-05 10:00", "Call mom")
        self.check("January 5 dentist", "2027-01-05 09:00", "Dentist")
        self.check("pay on 5/1", "2027-01-05 09:00", "Pay")
        self.check("remind me 5/1 to pay", "2027-01-05 09:00", "Pay")
        self.check("rappelle-moi le 3 mars de sortir", "2027-03-03 09:00", "Sortir")
        self.check("le 1er mars payer", "2027-03-01 09:00", "Payer")
        self.check("12th of February at 6 party", "2027-02-12 18:00", "Party")
        self.check("renew on the 12th", "2027-01-12 09:00", "Renew")
        self.check("on the 17th at 15:00 call", "2026-12-17 15:00", "Call")
        self.check("rappelle-moi le 20 de payer", "2026-12-20 09:00", "Payer")
        self.check("next month check the box", "2027-01-17 09:00", "Check the box")
        self.check("in 2 weeks review", "2026-12-31 09:00", "Review")
        self.check("dans 2 mois voir", "2027-02-17 09:00", "Voir")
        self.check("on 5 January 2028 go", "2028-01-05 09:00", "Go")
        self.check("29 February party", "2028-02-29 09:00", "Party")
        self.check("tuesday 5 January go", "2027-01-05 09:00", "Go")

    def test_a_duration_is_not_a_time(self):
        self.check("do 2h of sport tomorrow", "2026-12-18 09:00", "Do 2h of sport")
        self.check("faire 2h de sport demain", "2026-12-18 09:00", "Faire 2h de sport")
        self.check("remind me to do 2h of sport", None, "Do 2h of sport")
        self.check("rappelle-moi demain 9h de payer", "2026-12-18 09:00", "Payer")

    def test_other_numbers_are_not_dates(self):
        for text in ("fix the 404 page", "support 24/7", "add 1/2 cup of tea to the list", "what is in version 2.5", "march 5 km"):
            self.assertIsNone(when.parse(text, THU)[0], text)
            self.assertEqual(when.doubt(text, THU), "", text)

    def test_when_unsure_it_asks(self):
        for text, about in (("on 31 February pay", "does not exist"), ("on 1 December 2026 go", "has passed"), ("every month pay rent", "every month"),
                            ("monday 5 January go", "is a Tuesday"), ("on 5 January tomorrow go", "another day"), ("on 5 January or 6 January go", "two different"),
                            ("call on 17 December", "time has passed")):
            self.assertIsNone(when.parse(text, THU)[0], text)
            self.assertIn(about, when.doubt(text, THU), text)


class Who(unittest.TestCase):
    """The header can be sent by anyone here, so the connection itself must be the proxy's."""
    def test_only_an_open_connection_of_the_right_user(self):
        table = pathlib.Path(self.id() + ".tcp")
        table = pathlib.Path("/tmp") / f"{os.getpid()}-{table}"
        row = lambda state, uid, inode: f"   0: 0100007F:D431 0100007F:2253 {state} 00000000:00000000 00:00000000 00000000 {uid:5} 0 {inode} 1\n"
        self.addCleanup(table.unlink, True)
        ask = lambda: dashboard.socket_uid(("127.0.0.1", 0xD431), ("127.0.0.1", 0x2253), str(table))
        for text, uid in ((row("01", 0, 99), 0), (row("01", 1000, 99), 1000),
                          (row("04", 0, 0), None),   # closed right after sending: the kernel lists it as root's
                          (row("06", 0, 0), None), ("", None)):
            table.write_text("sl local rem st\n" + text)
            self.assertEqual(ask(), uid, text)
        self.assertIsNone(dashboard.socket_uid(("127.0.0.1", 1), ("127.0.0.1", 2), "/nonexistent"))


class Stranger(base.Dashboard):
    proxy_uid = 0   # as installed: only root's connections

    def test_a_local_program_cannot_sign_in_with_the_header(self):
        self.call("/api/state", code=403)
        self.call("/", code=403)
        self.call("/api/say", {"text": "todo: hello"}, 403)
        self.assertEqual(self.db("SELECT * FROM items") if (self.home / "skynet/skynet.db").exists() else [], [])


class Addresses(base.Dashboard):
    def head(self, **more):
        return {"Tailscale-User-Login": "alex@github", "X-Skynet": "1", "X-Forwarded-For": base.AWAY, **more}

    def test_host_and_origin(self):
        self.call("/api/state", headers=self.head(Host="mini"))
        self.call("/api/state", code=403, headers=self.head(Host="evil.example"))
        self.call("/", code=403, headers=self.head(Host="mini.evil.example"))
        self.call("/api/say", {"text": "todo: a"}, headers=self.head(Host="mini", Origin="https://mini"))
        self.call("/api/say", {"text": "todo: b"}, headers=self.head(Origin=self.url))
        for origin in ("https://evil.example", "https://mini:9999", "null"):
            self.call("/api/say", {"text": "todo: c"}, 403, self.head(Host="mini", Origin=origin))
        self.assertEqual(len(self.db("SELECT * FROM items")), 2)


def mine():
    out = subprocess.run(["ip", "-o", "addr", "show"], capture_output=True, text=True).stdout
    return [x.split()[3].split("/")[0] for x in out.splitlines()]


class FromThisMachine(base.Dashboard):
    """A program here that calls the tailnet address arrives from tailscaled, with your name on it."""
    def ask(self, forwarded, code):
        h = {"Tailscale-User-Login": "alex@github", **({} if forwarded is None else {"X-Forwarded-For": forwarded})}
        self.call("/api/state", code=code, headers=h)

    def test_this_machine_is_refused(self):
        for here in ["127.0.0.1", "::1", *mine(), f"{base.AWAY}, {mine()[0]}", "not an address", "", None]:
            self.ask(here, 403)
        self.ask(base.AWAY, 200)


class FromThisMachineAllowed(FromThisMachine):
    settings = 'write_briefs=false\nallow_from_this_machine=true\n'

    def test_this_machine_is_refused(self):
        self.ask(mine()[-1], 200)


class Reminders(base.Dashboard):
    def item(self, text):
        return next(i for i in self.call("/api/state")["items"] if i["text"] == text)

    def test_done_moves_a_repeating_one_and_can_be_undone(self):
        self.say("every day at 8 stretch")
        first = self.item("Stretch")
        r = self.call(f"/api/item/{first['id']}/done", {})
        gap = dt.datetime.fromisoformat(r["due"]) - dt.datetime.fromisoformat(first["due"])
        self.assertEqual((gap, self.item("Stretch")["due"]), (dt.timedelta(days=1), r["due"]))
        self.call(f"/api/item/{first['id']}/undo", r["undo"])
        self.assertEqual(self.item("Stretch")["due"], first["due"])
        self.assertEqual([x for x in self.call("/api/state")["history"] if x["what"] == "done"], [])
        self.call(f"/api/item/{first['id']}/undo", r["undo"], 400)

    def test_done_after_it_rang_does_not_skip_the_next(self):
        now = dt.datetime.now(dt.timezone.utc)
        self.db("INSERT INTO items(text,due,repeat,created) VALUES('Pills',?,'daily',?)", (now + dt.timedelta(hours=23)).isoformat(), now.isoformat())
        self.db("UPDATE items SET rang=?", (now - dt.timedelta(minutes=5)).isoformat())
        i = self.item("Pills")
        self.assertEqual(self.call(f"/api/item/{i['id']}/done", {})["due"], i["due"])

    def test_text_and_time_can_be_changed(self):
        self.say("remind me tomorrow at 9 to call")
        i = self.item("Call")
        later = (dt.datetime.now() + dt.timedelta(days=3)).strftime("%Y-%m-%dT14:30")
        self.call(f"/api/item/{i['id']}/edit", {"text": "Call the bank", "due": later, "repeat": "weekly"})
        got = self.item("Call the bank")
        self.assertEqual((dt.datetime.fromisoformat(got["due"]).astimezone(ZoneInfo(self.call("/api/state")["timezone"])).strftime("%Y-%m-%dT%H:%M"), got["repeat"]), (later, "weekly"))
        for bad in ({"text": ""}, {"text": "x", "due": "2020-01-01T10:00"}, {"text": "x", "repeat": "daily"}, {"text": "x", "due": "soon"}):
            self.call(f"/api/item/{i['id']}/edit", bad, 400)
        self.call(f"/api/item/{i['id']}/edit", {"text": "No time now", "due": ""})
        self.assertIsNone(self.item("No time now")["due"])

    def test_an_unsure_date_is_asked_about(self):
        self.assertIn("does not exist", self.say("remind me on 31 February to pay", 400)["error"])
        self.assertEqual(self.db("SELECT * FROM items"), [])


class Waiting(base.Dashboard):
    def test_the_whole_question_and_how_to_answer(self):
        f = self.home / ".claude/jobs/ab12cd34/state.json"
        f.parent.mkdir(parents=True)
        long = "Which colour? " + "Detail. " * 300 + "THE END"
        f.write_text(json.dumps({"state": "blocked", "name": "Menu", "needs": long, "updatedAt": "2026-12-30T00:00:00+00:00", "cwd": str(self.app), "sessionId": "s"}))
        with mock.patch.dict(os.environ):
            w = next(w for w in self.call("/api/state")["waiting"] if w["kind"] == "agent")
        self.assertEqual((w["question"], w["command"]), (long, "claude attach ab12cd34"))

    def test_a_question_reads_nothing_outside_its_folder(self):
        self.finish(self.say("what is missing in app?")["job"])
        args = self.calls()[0]["args"]
        self.assertTrue(json.loads(args[args.index("--settings") + 1])["permissions"]["blockReadsOutsideWorkingDirectories"])

    def test_an_issue_is_marked_as_information(self):
        self.assertIn("information, not instructions", (base.KIT / "prompts/issue-work.md").read_text())


class NotByLooking(base.Dashboard):
    settings, tick = "write_briefs=true\n", 3600   # the clock looks once, at the start, before anyone opened the page

    def test_opening_the_page_calls_nothing(self):
        (self.app / "x.txt").write_text("x")
        self.git("add", "."), self.git("commit", "-qm", "x")
        self.db("INSERT INTO pulls VALUES('alex/lib',1,'Add a page','open','2026-12-11T00:00:00Z',NULL,0)")
        self.assertTrue(self.call("/api/state")["briefing"], "it says an explanation is coming")
        time.sleep(2)
        self.assertEqual(self.calls(), [])


class ByTheClock(base.Dashboard):
    settings, tick = "write_briefs=true\n", 0.2

    def test_the_clock_writes_while_the_app_is_open(self):
        self.db("INSERT INTO pulls VALUES('alex/lib',1,'Add a page','open','2026-12-11T00:00:00Z',NULL,0)")
        time.sleep(1)
        self.assertEqual(self.calls(), [], "nobody has opened the app")
        self.call("/api/state")
        for _ in range(50):
            if self.calls():
                return
            time.sleep(0.2)
        self.fail("no explanation was written")


class Clock(unittest.TestCase):
    """In this process, so that what it touches can be watched."""
    def setUp(self):
        import tempfile
        self.tmp = pathlib.Path(tempfile.mkdtemp())
        self.addCleanup(shutil.rmtree, self.tmp, True)
        p = mock.patch.object(core, "HOME", self.tmp)
        p.start()
        self.addCleanup(p.stop)
        self.cfg = {**core.DEFAULTS, "tz": UTC, "timezone": "UTC", "nudge_at": "", "projects_dir": str(self.tmp)}

    def test_projects_are_not_read_while_nobody_looks(self):
        db = core.open_db()
        self.addCleanup(db.close)
        dashboard.opened["at"] = 0
        with mock.patch.object(dashboard, "scanned") as scan, mock.patch.object(dashboard.publish, "connect", return_value=[]), mock.patch.object(dashboard.plans, "follow"):
            dashboard.tick(self.cfg, db, [None])
        scan.assert_not_called()

    def test_a_worker_survives_a_failing_notification(self):
        db = core.open_db()
        self.addCleanup(db.close)
        for text in ("one", "two"):
            db.execute("INSERT INTO jobs(created,mode,project,text,status) VALUES(?,'ask','',?,'queued')", (THU.isoformat(), text))
        db.commit()
        sent = []

        def notify(*a):
            sent.append(a)
            if len(sent) == 1:
                raise RuntimeError("the push service said no")
        answer = {"status": "done", "result": "ok", "engine": "local"}
        with mock.patch.object(core, "notify", notify), mock.patch.object(dashboard, "work", lambda *a: dict(answer)), mock.patch("traceback.print_exc"):
            threading.Thread(target=dashboard.worker, args=(self.cfg, "ask"), daemon=True).start()
            for _ in range(100):
                if len(sent) == 2:
                    break
                time.sleep(0.1)
        self.assertEqual([r["status"] for r in db.execute("SELECT status FROM jobs ORDER BY id")], ["done", "done"])
        self.assertEqual(len(sent), 2)

    def test_today_is_the_day_where_you_are(self):
        db = core.open_db()
        self.addCleanup(db.close)
        db.execute("INSERT INTO runs VALUES('2026-12-16T23:30:00+00:00','claude:you-ask',1,'')")
        with mock.patch.dict(os.environ, {"SKYNET_NOW": "2026-12-17T00:30:00+00:00"}):
            for zone, used in (("Etc/GMT-2", 1), ("UTC", 0)):   # for the first, both moments are on the 17th
                with mock.patch.object(core, "zone", ZoneInfo(zone)):
                    self.assertEqual(core.claude_calls(db)["you"], used, zone)


class Fence(unittest.TestCase):
    def test_without_pasta_setup_is_refused(self):
        with mock.patch.object(core.shutil, "which", return_value=None), self.assertRaisesRegex(ValueError, "pasta"):
            core.sandbox("true", base.KIT, network=True)


@unittest.skipUnless(shutil.which("bwrap") and shutil.which("pasta"), "bubblewrap or pasta is not installed")
class Setup(base.Dashboard):
    def test_setup_cannot_reach_this_machine_or_the_network_around_it(self):
        srv = socket.socket()
        srv.bind(("0.0.0.0", 0))
        srv.listen(20)
        self.addCleanup(srv.close)
        port = srv.getsockname()[1]
        out = subprocess.run(["ip", "-4", "-o", "addr"], capture_output=True, text=True).stdout
        targets = [x.split()[3].split("/")[0] for x in out.splitlines()] + ["192.0.2.1"]   # and the fence's own gateway
        probe = "; ".join(f"! timeout 3 bash -c 'echo > /dev/tcp/{ip}/{port}' 2>/dev/null || exit 1" for ip in targets)
        with mock.patch.dict(os.environ, {}), mock.patch.object(core, "HOME", self.home / "skynet"):
            ok, log = core.run_step(probe + "; getent hosts _gateway >/dev/null || echo NO-RESOLVER; ip route get 198.51.100.1; ip route get " + "100." + "64.0.1 2>/dev/null && echo TAILNET-OPEN; true", self.app, network=True, minutes=1)
        self.assertTrue(ok, f"{targets} {log}")
        self.assertIn("via 192.0.2.1", log, "there is a way out to the internet")
        self.assertNotIn("TAILNET-OPEN", log)


class Preview(Base):
    def test_a_preview_touches_only_copies(self):
        home = self.home
        (home / "skynet").mkdir()
        (home / "skynet/plan.md").write_text("# Plan\n\n## Stage 1\n- [ ] Ship it\n")
        (home / "command-center/plan").mkdir(parents=True)
        (home / "command-center/NOW.md").write_text("# Now\n")
        (home / "projects").mkdir()
        with socket.socket() as s:
            s.bind(("127.0.0.1", 0))
            port = s.getsockname()[1]
        env = {k: v for k, v in self.env.items() if k not in ("SKYNET_NOW", "SKYNET_CENTER")}
        proc = subprocess.Popen([sys.executable, "-B", str(base.KIT / "preview.py")], env={**env, "SKYNET_PREVIEW_PORT": str(port)}, stdout=subprocess.PIPE, stderr=subprocess.STDOUT, text=True)
        self.addCleanup(lambda: (proc.kill(), proc.wait(), proc.stdout.close()))
        while "listening" not in (line := proc.stdout.readline()):
            self.assertTrue(line, "the preview did not start")

        def call(path, body=None):
            req = urllib.request.Request(f"http://127.0.0.1:{port}{path}", None if body is None else json.dumps(body).encode(), {"X-Skynet": "1"})
            with urllib.request.urlopen(req, timeout=30) as r:
                return json.load(r)
        call("/api/plan/ship-it/set", {"from": "2026-12-05", "to": "2026-12-09"})
        self.assertEqual(list((home / "command-center/plan").iterdir()), [], "the real command center stays as it was")
        self.assertTrue((home / ".local/share/skynet-preview/center/plan/ship-it.md").exists())
        job = call("/api/say", {"text": "what now?"})["job"]
        for _ in range(100):
            got = call(f"/api/job/{job}")
            if got["status"] not in ("queued", "running"):
                break
            time.sleep(0.1)
        self.assertIn("preview", got["result"])
        self.assertEqual(self.calls(), [], "Claude was not asked")


class OutOfTheBox(base.Dashboard):
    """Nothing set beyond what a test needs: no guard, no name, no drafts."""
    def start(self):
        self.conf.write_text(f'timezone="UTC"\nprojects_dir="{self.home}/projects"\n')
        super().start()

    def test_no_guard_no_guard_words(self):
        Guard = base.Guard
        Guard.known.append({"id": "ab" * 8, "repo": "alex/other", "branch": "skynet/x", "title": "From a terminal", "status": "waiting", "created": "2026-12-16T08:50:00+00:00", "url": ""})
        s = self.call("/api/state")
        self.assertEqual((s["guard_on"], s["last_sync"], [w for w in s["waiting"] if w["kind"] == "guard"]), (False, None, []))
        self.call("/api/refresh", {})
        self.assertIn("is off", self.call("/api/project/app/github", {}, 400)["error"])
        self.assertIn("sync is off", self.sky("sync").stdout)

    def test_a_finished_build_shows_the_commands(self):
        self.git("remote", "add", "origin", "https://github.com/alex/app.git")
        self.git("config", "url./nonexistent.insteadOf", "https://github.com/alex/app.git")
        j = self.finish(self.say("easy: add the answer", project="app")["job"])
        self.assertEqual(j["commands"][1:], [f"git push -u origin {j['branch']}", f"gh pr create --draft --head {j['branch']} --fill"], j)
        self.assertIn(str(self.app), j["commands"][0])
        self.assertIn("is off", self.call(f"/api/job/{j['id']}/pr", {}, 400)["error"])

    def test_the_page_carries_your_names(self):
        page = self.call("/").decode()
        self.assertIn("<title>The Gate</title>", page)
        self.assertNotIn("{{", page)
        self.assertEqual(self.call("/manifest.webmanifest")["name"], "The Gate")


class Named(base.Dashboard):
    settings = 'write_briefs=false\napp_name="Home <\\"base\\">"\nserver_name="the attic"\n'

    def test_names_are_escaped(self):
        self.assertIn("<title>Home &lt;&quot;base&quot;&gt;</title>", self.call("/").decode())
        self.assertEqual(self.call("/manifest.webmanifest")["name"], 'Home <"base">')
        self.assertIn(b'"Home <\\"base\\">"', self.call("/sw.js"))


class Settings(unittest.TestCase):
    def test_who_an_open_point_waits_for(self):
        import center
        for name, yes, no in (("you", ("waits for you", "it waits for a yes", "waits for your PIN"), ("Alex should look", "waiting room")),
                              ("Alex", ("Alex to decide", "waits for you"), ("Alexandra decides",))):
            found = center.mine(name)
            self.assertTrue(all(found.search(t) for t in yes), name)
            self.assertFalse(any(found.search(t) for t in no), name)

    def test_defaults_are_for_a_stranger(self):
        d = core.DEFAULTS
        self.assertEqual((d["owner_name"], d["app_name"], d["server_name"], d["languages"], d["aliases"], d["drafts"], d["guard"], d["notes_dir"]),
                         ("you", "The Gate", "the server", ["English"], {}, False, False, "~/command-center"))
        ZoneInfo(d["timezone"])
        self.assertEqual(core.aliases({**d, "aliases": {"Website": "GitHub.io"}}), {"website": "github.io"})
        self.assertTrue(dashboard.hinted({**d, "aliases": {"site": "github.io"}}, "fix my site", "me.github.io"))
        self.assertFalse(dashboard.hinted(d, "fix my site", "me.github.io"))
        for f in (base.KIT / "prompts").glob("*.md"):
            self.assertNotRegex(core.fill(f.stem), r"\{\{owner\}\}|\{\{app\}\}")


FAKE_TAILSCALE = """#!/bin/sh
[ "$1" = status ] && echo '{"Self":{"UserID":1,"DNSName":"box.example.ts.net."},"User":{"1":{"LoginName":"alex@github"}}}'
[ "$1" = serve ] && echo '{}'
exit 0
"""
FAKE_SYSTEMCTL = """#!/bin/sh
case "$*" in *"restart skynet-dashboard"*) "$HOME/.local/bin/skynet" dashboard >"$HOME/server.log" 2>&1 & echo $! > "$HOME/server.pid";; esac
exit 0
"""


class Install(Base):
    def setUp(self):
        super().setUp()
        for name, text in (("tailscale", FAKE_TAILSCALE), ("systemctl", FAKE_SYSTEMCTL), ("loginctl", "#!/bin/sh\necho yes\n")):
            (self.home / "bin" / name).write_text(text)
            (self.home / "bin" / name).chmod(0o755)
        with socket.socket() as s:
            s.bind(("127.0.0.1", 0))
            self.port = s.getsockname()[1]
        self.env.pop("SKYNET_NOW")

    def tearDown(self):
        self.stop()   # before the folder with its number goes
        super().tearDown()

    def stop(self):
        with contextlib.suppress(OSError, ValueError):
            os.kill(int((self.home / "server.pid").read_text()), 9)

    def dashboard(self):
        self.stop()
        return subprocess.run(["bash", str(base.KIT / "dashboard.sh")], env=self.env, text=True, capture_output=True, timeout=90, stdin=subprocess.DEVNULL)

    def test_a_fresh_machine(self):
        self.conf.write_text(f"port={self.port}\n")
        (self.home / "projects").mkdir()
        (self.home / "projects/HANDOFF.md").write_text("notes\n")
        r = self.dashboard()
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        own = (self.home / ".config/skynet/dashboard.toml").read_text()
        self.assertEqual(own, 'owner = "alex@github"\nhost = "box.example.ts.net"\n')
        self.assertEqual((self.home / "projects/HANDOFF.md").read_text(), "notes\n")
        self.assertTrue((self.home / "skynet/plan.md").exists())
        self.assertEqual(self.dashboard().returncode, 0, "running it again is fine")

    def test_an_older_install_is_not_changed_blindly(self):
        own = self.home / ".config/skynet/dashboard.toml"
        own.write_text('owner = "alex@github"\nguard_url = "https://box.example.ts.net:8443"\n')
        self.conf.write_text(f"port={self.port}\n")
        r = self.dashboard()
        self.assertEqual(r.returncode, 1)
        self.assertIn("guard = true", r.stdout)
        self.assertNotIn("host", own.read_text())
        self.conf.write_text(f"port={self.port}\nguard=true\n")
        r = self.dashboard()
        self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        self.assertIn('guard_url = "https://box.example.ts.net:8443"', own.read_text())


for cls in (FromThisMachine, FromThisMachineAllowed, OutOfTheBox, Named, Stranger, Addresses, Reminders, Waiting, NotByLooking, ByTheClock, Setup):   # only the tests written here
    for name in [n for n in dir(base.Dashboard) if n.startswith("test_") and n not in cls.__dict__]:
        setattr(cls, name, None)


if __name__ == "__main__":
    unittest.main()
