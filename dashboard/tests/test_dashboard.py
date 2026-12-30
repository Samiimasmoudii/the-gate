"""Runs the real dashboard against a pretend Claude, a pretend local model and a pretend guard."""
import contextlib, datetime as dt, http.server, json, os, pathlib, shutil, sqlite3, subprocess, sys, threading, time, unittest, urllib.error, urllib.request
from zoneinfo import ZoneInfo

sys.dont_write_bytecode = True
KIT = pathlib.Path(__file__).resolve().parent.parent
sys.path[:0] = [str(KIT / "lib"), str(KIT / "tests")]
import push, when
from test_skynet import Base, GITHUB, Guard

TZ = ZoneInfo("UTC")
THU = dt.datetime(2026, 12, 17, 11, 20, tzinfo=TZ)


class Times(unittest.TestCase):
    def check(self, text, expect, title, repeat=None, now=THU):
        got = when.parse(text, now)
        self.assertEqual((got[0] and f"{got[0]:%a %d %H:%M}", got[1], got[2]), (expect, repeat, title), text)

    def test_english(self):
        self.check("remind me to call the bank tomorrow at 9", "Fri 18 09:00", "Call the bank")
        self.check("Remind me in 20 minutes to check the oven", "Thu 17 11:40", "Check the oven")
        self.check("remind me at 6 to go out", "Thu 17 18:00", "Go out")
        self.check("remind me at 9 to read", "Fri 18 09:00", "Read")
        self.check("remind me on monday at 14:30 to send the invoice", "Mon 21 14:30", "Send the invoice")
        self.check("remind me thursday to rest", "Thu 24 09:00", "Rest")
        self.check("remind me tonight to back up", "Thu 17 20:00", "Back up")
        self.check("pay rent at 5pm", "Thu 17 17:00", "Pay rent")
        self.check("every day at 8 take vitamins", "Fri 18 08:00", "Take vitamins", "daily")
        self.check("every friday at 17:00 write a post", "Fri 18 17:00", "Write a post", "weekly")
        self.check("weekdays at 9:15 stand-up", "Fri 18 09:15", "Stand-up", "weekdays")
        self.check("remind me in 2 days to reply", "Sat 19 09:00", "Reply")

    def test_french(self):
        self.check("rappelle-moi de payer le loyer demain à 9h", "Fri 18 09:00", "Payer le loyer")
        self.check("rappelle-moi dans 2 heures d'appeler Sam", "Thu 17 13:20", "Appeler Sam")
        self.check("rappelle-moi lundi à 18h30 de sortir", "Mon 21 18:30", "Sortir")
        self.check("tous les jours à 8h méditer", "Fri 18 08:00", "Méditer", "daily")

    def test_no_time_is_not_invented(self):
        for t in ("add 3 tests to the parser", "fix the 404 page", "what is in version 2.5", "remind me to call mum"):
            self.assertIsNone(when.parse(t, THU)[0], t)
        self.assertIsNone(when.parse("at 25:00 do it", THU)[0])

    def test_weekend_is_skipped(self):
        fri = dt.datetime(2026, 12, 18, 9, 15, tzinfo=TZ)
        self.assertEqual(f"{when.following(fri, 'weekdays'):%a %d %H:%M}", "Mon 21 09:15")


class Push(unittest.TestCase):
    def test_matches_the_published_example(self):   # RFC 8291, appendix A
        from cryptography.hazmat.primitives.asymmetric import ec
        sender = ec.derive_private_key(int.from_bytes(push.unb64("yfWPiYE-n46HLnH0KqZOF1fJJU3MYrct3AELtAQ-oRw"), "big"), ec.SECP256R1())
        out = push.encrypt(b"When I grow up, I want to be a watermelon",
                           "BCVxsr7N_eNgVRqvHtD0zTZsEc6-VV-JvLexhqUzORcxaOzi6-AYWXvTBHm4bjyPjs7Vd8pZGH6SRpkNtoIAiw4",
                           "BTBZMqHH6r4Tts7J_aSIgg", sender, push.unb64("DGv6ra1nlYgDCS1FRnbzlw"))
        self.assertEqual(push.b64(out), "DGv6ra1nlYgDCS1FRnbzlwAAEABBBP4z9KsN6nGRTbVYI_c7VJSPQTBtkgcy27mlmlMoZIIgDll6e3vCYLocInmYWAmS6TlzAC8wEqKK6PBru3jl"
                         "7A_yl95bQpu6cVPTpK4Mqgkf1CXztLVBSt2Ks3oZwbuwXPXLWyouBWLVWGNWQexSgSxsj_Qulcy4a-fN")

    def test_only_real_push_services(self):
        for ok in ("https://fcm.googleapis.com/fcm/send/x", "https://web.push.apple.com/x", "https://updates.push.services.mozilla.com/x"):
            self.assertTrue(push.allowed(ok))
        for bad in ("http://fcm.googleapis.com/x", "https://127.0.0.1/x", "https://fcm.googleapis.com.evil.com/x", "https://evilpush.apple.com/x",
                    "https://fcm.googleapis.com:8080/x", "https://x@127.0.0.1/fcm.googleapis.com"):
            self.assertFalse(push.allowed(bad), bad)


class FakeModel(http.server.BaseHTTPRequestHandler):
    answer, asked = {"kind": "build", "project": "app"}, []

    def log_message(self, *a):
        pass

    def do_POST(self):
        body = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        FakeModel.asked.append(body)
        text = json.dumps(self.answer) if "format" in body else "Nothing is due today."
        data = json.dumps({"message": {"content": text}}).encode()
        self.send_response(200)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)


AWAY = "203.0.113.7"   # another device: the address tailscaled would name as the caller
# The real server, told that the proxy it trusts is us: in a test we stand where tailscaled stands.
RUN = "import os, sys; sys.path.insert(0, {lib!r}); import core, dashboard; dashboard.PROXY_UID = {uid}; dashboard.TICK = {tick}; sys.argv = ['skynet', 'dashboard']; core.main()"


@unittest.skipUnless(shutil.which("bwrap"), "bubblewrap is not installed")
class Dashboard(Base):
    extra = ""
    proxy_uid, tick = os.getuid(), 15
    settings = 'write_briefs=false\n'

    def setUp(self):
        super().setUp()
        self.env.pop("SKYNET_NOW")
        (self.home / ".gitconfig").write_text("[user]\nname=S\nemail=s@x\n[init]\ndefaultBranch=main\n")
        self.app = self.project("app", {"README.md": "app", "tests/test_a.py":
            "import unittest\nclass T(unittest.TestCase):\n def test(self):\n  import os\n  self.assertTrue(not os.path.exists('answer.txt') or open('answer.txt').read() == 'right')\n"})
        self.project("notes-site", {"README.md": "n"})
        work = self.project("client", {"README.md": "n"})
        self.git("remote", "add", "origin", "git@github.com:WorkCo/client.git", cwd=work)
        (self.home / "projects/HANDOFF.md").write_text("The printer is upstairs.")
        (self.home / "skynet").mkdir()
        (self.home / "skynet/plan.md").write_text("# Plan\n\n## Stage 1\n- [ ] Ship it\n- [x] Old\nGate: it works\n\n## Later\n- Big idea\n")
        self.start()

    def tearDown(self):
        self.proc.kill()
        self.proc.wait()
        self.proc.stdout.close()
        super().tearDown()

    def start(self):
        self.env["SKYNET_CENTER"] = str(self.home / "center")
        (self.home / ".config/skynet/dashboard.toml").write_text('owner="Alex@github"\nport=0\nnudge_at=""\nguard_url="https://mini:8443"\n' + self.settings + self.extra)
        self.proc = subprocess.Popen([sys.executable, "-B", "-c", RUN.format(lib=str(KIT / "lib"), uid=self.proxy_uid, tick=self.tick)], env=self.env, text=True,
                                     stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
        self.url = "http://" + self.proc.stdout.readline().split(" on ")[1].split()[0]

    def project(self, name, files):
        d = self.home / "projects" / name
        for f, text in files.items():
            (d / f).parent.mkdir(parents=True, exist_ok=True)
            (d / f).write_text(text)
        for a in (["init", "-q"], ["add", "."], ["commit", "-qm", "start"]):
            self.git(*a, cwd=d)
        return d

    def git(self, *a, cwd=None):
        return subprocess.run(["git", *a], cwd=cwd or self.app, env=self.env, text=True, capture_output=True, check=True).stdout.strip()

    def call(self, path, body=None, code=200, headers=None):
        h = {"Tailscale-User-Login": "alex@github", "X-Forwarded-For": AWAY, **({"X-Skynet": "1"} if body is not None else {})} if headers is None else headers
        req = urllib.request.Request(self.url + path, None if body is None else body if isinstance(body, bytes) else json.dumps(body).encode(), h)
        try:
            with urllib.request.urlopen(req, timeout=60) as r:
                got, text = r.status, r.read()
        except urllib.error.HTTPError as e:
            got, text = e.code, e.read()
            e.close()
        self.assertEqual(got, code, text)
        try:
            return json.loads(text)
        except ValueError:
            return text

    def say(self, text, code=200, **kw):
        return self.call("/api/say", {"text": text, **kw}, code)

    def finish(self, job):
        for _ in range(300):
            j = self.call(f"/api/job/{job}")
            if j["status"] not in ("queued", "running"):
                return j
            time.sleep(0.1)
        self.fail("the job never finished")

    def db(self, sql, *a):
        with contextlib.closing(sqlite3.connect(self.home / "skynet/skynet.db")) as c, c:
            return c.execute(sql, a).fetchall()


class Private(Dashboard):
    def test_only_the_owner_gets_in(self):
        for path in ("/", "/app.js", "/api/state", "/api/job/1"):
            self.call(path, code=403, headers={})
            self.call(path, code=403, headers={"Tailscale-User-Login": "friend@github"})
        self.call("/api/say", {"text": "x"}, 403, {"Tailscale-User-Login": "alex@github", "X-Forwarded-For": AWAY})   # another website's form
        self.call("/api/say", {"text": "x"}, 403, {"X-Skynet": "1"})
        self.assertIn(b"composer", self.call("/"))
        self.call("/../core.py", code=404)
        self.call("/api/report/..%2f..%2fskynet.db", code=404)
        self.call("/api/push", {"endpoint": "https://127.0.0.1/x", "keys": {}}, 400)

    def test_work_projects_stay_out(self):
        self.assertEqual({p["name"] for p in self.call("/api/state")["projects"]}, {"app", "notes-site"})
        self.say("what is this?", 400, project="client")

    def test_odd_requests(self):
        self.call("/api/say", b"not json", 400)
        self.call("/api/say", b"[]", 400)
        self.say("", 400)
        self.say("x" * 9000, 400)
        self.say("build", 400, project="../../etc", mode="build")
        self.call("/api/job/99/pr", {}, 400)
        self.assertIn("keyboard", self.call("/api/voice", b"abc", 400)["error"])


class Everyday(Dashboard):
    def test_reminder_is_sent_once(self):
        r = self.say("remind me in 1 minute to stretch")
        self.assertEqual((r["kind"], r["title"]), ("reminder", "Stretch"))
        self.assertIn("Add a time", self.say("remind me to call mum", 400)["error"])
        past = (dt.datetime.now(dt.timezone.utc) - dt.timedelta(minutes=1)).isoformat()
        self.db("UPDATE items SET due=?", past)
        self.db("INSERT INTO items(text,due,repeat,created) VALUES('Vitamins',?,'daily',?)", past, past)
        for _ in range(200):
            if self.db("SELECT notified FROM items WHERE text='Stretch'") == [(1,)] and self.db("SELECT due FROM items WHERE text='Vitamins'") != [(past,)]:
                break
            time.sleep(0.1)
        items = {i["text"]: i for i in self.call("/api/state")["items"]}
        self.assertEqual(items["Stretch"]["notified"], 1)
        self.assertGreater(items["Vitamins"]["due"], dt.datetime.now(dt.timezone.utc).isoformat())
        self.call(f"/api/item/{items['Stretch']['id']}/later", {"minutes": 60})
        self.call(f"/api/item/{items['Vitamins']['id']}/done", {})
        s = self.call("/api/state")
        self.assertEqual({i["text"]: i["notified"] for i in s["items"]}, {"Stretch": 0, "Vitamins": 0})
        self.assertEqual([x["text"] for x in s["history"] if x["what"] == "done"], ["Vitamins"])

    def test_plan_can_be_ticked(self):
        t = self.call("/api/state")["plan"][0]
        self.assertEqual((t["gate"], [x["done"] for x in t["tasks"]]), ("it works", [False, True]))
        self.call("/api/plan", {"line": t["tasks"][0]["line"], "text": "Ship it", "done": True})
        self.assertIn("- [x] Ship it\n", (self.home / "skynet/plan.md").read_text())
        self.assertIn("Reload", self.call("/api/plan", {"line": 0, "text": "Ship it", "done": True}, 400)["error"])
        self.assertIn("Ship it", [x["text"] for x in self.call("/api/state")["history"] if x["what"] == "plan"])

    def test_question_knows_the_background(self):
        j = self.finish(self.say("what is missing in app?")["job"])
        self.assertEqual((j["status"], j["result"], j["project"]), ("done", "CLAUDE SAYS HELLO", "app"))
        c = self.calls()[0]
        for part in ("The printer is upstairs.", "Ship it", "app (missing:"):
            self.assertIn(part, c["prompt"])
        self.assertTrue(c["cwd"].endswith("/projects/app"))
        self.assertEqual(c["args"][c["args"].index("--tools") + 1], "Read,Glob,Grep")
        more = self.finish(self.call(f"/api/job/{j['id']}/reply", {"text": "and then?"})["job"])
        self.assertIn("You: CLAUDE SAYS HELLO", self.calls()[1]["prompt"])
        self.assertEqual([w["id"] for w in self.call("/api/state")["waiting"] if w["kind"] == "job"], [more["id"]])

    def test_claude_is_out(self):
        self.proc.kill(); self.proc.wait(); self.proc.stdout.close()
        self.env["FAKE_FAIL"] = "1"
        self.start()
        j = self.finish(self.say("what is next?")["job"])
        self.assertEqual((j["status"], j["result"]), ("failed", "usage limit reached"))
        self.assertTrue(self.call("/api/state")["waiting"][0]["bad"])

    def test_machine_is_in_the_reports(self):
        (self.app / "new.txt").write_text("x")
        self.assertIn("1 uncommitted file", self.sky("report").stdout)
        self.data.write_text(json.dumps({**GITHUB, "checked_at": dt.datetime.now(dt.timezone.utc).isoformat()}))
        self.sky("sync")
        self.sky("weekly")
        review, linkedin = self.calls()
        self.assertIn("notes-site", review["prompt"])
        self.assertNotIn("notes-site", linkedin["prompt"])


class Box(Dashboard):
    def box(self, root, *commands):
        ask = [{"jsonrpc": "2.0", "id": 0, "method": "initialize", "params": {}}, {"jsonrpc": "2.0", "method": "notifications/initialized"}]
        ask += [{"jsonrpc": "2.0", "id": n, "method": "tools/call", "params": {"name": "run", "arguments": {"command": c}}} for n, c in enumerate(commands, 1)]
        r = subprocess.run([sys.executable, "-B", str(KIT / "lib/box.py"), str(root)], input="\n".join(map(json.dumps, ask)) + "\n",
                           env=self.env, text=True, capture_output=True, timeout=120)
        return [json.loads(x)["result"]["content"][0]["text"] for x in r.stdout.splitlines()[1:]]

    def test_commands_are_locked_in(self):
        (self.home / "diary.txt").write_text("secret")
        port, root = self.srv.server_port, self.app
        ok, *no = self.box(root, "echo hi > made.txt && cat README.md", f"cat {self.home}/diary.txt", f"cat {self.data}/../home/diary.txt", f"ls {self.home}/projects/notes-site/README.md",
                           f"echo > /dev/tcp/127.0.0.1/{port}", "curl -m 3 https://example.com", "echo x > .git/config", "touch /usr/x", "test -S /run/user/1000/bus",
                           'test -n "$TELEGRAM_TOKEN$ANTHROPIC_API_KEY"', "cat /var/lib/skynet-guard-check/github.json")
        self.assertTrue(ok.startswith("exit 0\n") and "app" in ok, ok)
        self.assertEqual((root / "made.txt").read_text(), "hi\n")
        for text in no:
            self.assertTrue(text.startswith("failed"), text)

    def test_links_out_of_the_project_are_removed(self):
        (self.home / "diary.txt").write_text("secret")
        out, _ = self.box(self.app, f"ln -s {self.home}/diary.txt a; ln -s .. up; ln -s README.md fine; ln -s a b; true", "true")
        self.assertIn("Removed (links", out)
        self.assertEqual([n for n in ("a", "b", "up", "fine") if (self.app / n).is_symlink()], ["fine"])


    def test_repositories_inside_the_project_are_removed(self):
        flag = self.tmp / "ran"
        out, _ = self.box(self.app, "mkdir sub && cd sub && git init -q . && git config core.fsmonitor 'touch " + str(flag) + "; false' "
                          "&& git -c user.name=x -c user.email=x@x commit -q --allow-empty -m x && echo 1 > f", "true")
        self.assertIn("sub/.git", out)
        self.git("add", "-A"), self.git("status"), self.git("diff", "--cached", "--stat")
        self.assertFalse(flag.exists())
        self.assertTrue((self.app / "sub/f").exists() and (self.app / ".git/HEAD").exists())


class OnGitHub(Dashboard):
    def test_project_is_put_on_github(self):
        self.git("switch", "-qc", "skynet/extra")
        (self.app / "x.txt").write_text("x")
        self.git("add", "."), self.git("commit", "-qm", "Add x\n\nWith a reason.")
        self.git("switch", "-q", "main")
        (self.app / "README.md").write_text("open work")
        before, main = self.git("log", "--branches", "--format=%an %ai %s%b"), self.git("rev-parse", "main")
        self.db("INSERT INTO jobs(created,finished,mode,project,text,status,branch,base,result) VALUES('2026-12-17T00:00:00+00:00','2026-12-17T00:00:00+00:00','do','app','Add x','done','skynet/extra',?,'ok')", main)

        there = self.tmp / "there"   # what the guard makes: a repository with its own first commit
        there.mkdir()
        self.git("init", "-q", cwd=there), (there / "README.md").write_text("# app\n"), self.git("add", ".", cwd=there), self.git("commit", "-qm", "Initial commit", cwd=there)
        Guard.has = subprocess.run(["git", "bundle", "create", "-q", "-", "refs/heads/main"], cwd=there, env=self.env, capture_output=True, check=True).stdout

        self.assertIn("/r/", self.call("/api/project/app/github", {})["guard"])
        self.call("/api/project/app/github", {})
        self.assertEqual([(r["repo"], r["private"]) for r in Guard.known], [("alex/app", True)], "asked once, and private")
        Guard.known[0]["status"] = "approved"
        for _ in range(250):
            p = next(p for p in self.call("/api/state")["projects"] if p["name"] == "app")
            if p["link"] != "waiting" and p["github"]:
                break
            time.sleep(0.1)
        self.assertEqual((p["link"], p["github"]), ("done", "alex/app"))
        self.assertEqual(self.git("merge-base", "main", "origin/main"), self.git("rev-parse", "main", cwd=there))
        self.assertEqual(self.git("log", "--branches", "--not", "origin/main", "--format=%an %ai %s%b"), before, "messages, names and dates stay")
        self.assertEqual((self.git("status", "--porcelain"), self.git("branch", "--show-current")), ("M README.md", "main"))
        self.assertIn(main, self.git("for-each-ref", "refs/skynet-backup"))
        self.assertIn("+x", self.call("/api/job/1")["diff"], "old reviews still work")
        self.call("/api/job/1/pr", {})
        self.assertEqual(Guard.known[0]["branch"], "skynet/extra")

        self.assertEqual(p["unpushed_commits"], 1)
        self.call("/api/project/app/send", {})
        self.assertTrue(Guard.known[0]["branch"].startswith("skynet/update-"))
        self.call("/api/project/client/send", {}, 400)
        self.call("/api/project/nope/github", {}, 400)


class FromTheGuard(Dashboard):
    def test_requests_from_elsewhere_and_a_silent_guard(self):
        Guard.known.append({"id": "ab" * 8, "repo": "alex/other", "branch": "skynet/x", "title": "From a terminal", "status": "waiting",
                            "created": "2026-12-16T08:50:00+00:00", "url": ""})
        s = self.call("/api/state")
        self.assertEqual([(w["title"], w["project"]) for w in s["waiting"] if w["kind"] == "guard"], [("From a terminal", "other")])
        self.assertTrue(s["guard"])
        self.srv.shutdown(); self.srv.server_close()
        s = self.call("/api/state")
        self.assertFalse(s["guard"])
        self.srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Guard)
        threading.Thread(target=self.srv.serve_forever, daemon=True).start()

    def test_new_data_is_copied_when_asked(self):
        time.sleep(1)   # not by itself: the schedule rests at night
        self.assertIsNone(self.call("/api/state")["last_sync"])
        self.call("/api/refresh", {})
        self.assertEqual(self.call("/api/state")["last_sync"], "2026-12-16T08:40:00+00:00")

    def test_dependency_updates_are_one_row(self):
        for n, title in enumerate(("Bump uvicorn from 0.30.6 to 0.57.0", "build(deps): bump the web group with 3 updates", "Add a page")):
            self.db("INSERT INTO pulls VALUES('alex/lib',?,?,'open','2026-12-11T00:00:00Z',NULL,0)", n, title)
        self.assertEqual([(w["title"], w["url"]) for w in self.call("/api/state")["waiting"] if w["kind"] in ("pr", "updates")],
                         [("Add a page", "https://github.com/alex/lib/pull/2"), ("2 dependency updates", "https://github.com/alex/lib/pulls")])

    def test_old_database_gets_the_new_columns(self):
        self.proc.kill(); self.proc.wait(); self.proc.stdout.close()
        self.db("ALTER TABLE jobs DROP COLUMN guard_id")
        self.db("ALTER TABLE jobs DROP COLUMN guard_status")
        self.start()
        self.call("/api/state")


class Previews(Dashboard):
    OLD, NEW = "11111111-1111-4111-8111-111111111111", "22222222-2222-4222-8222-222222222222"

    def chat(self, cid, *lines):
        d = self.home / ".claude/projects/-x"
        d.mkdir(parents=True, exist_ok=True)
        (d / f"{cid}.jsonl").write_text("\n".join(x if isinstance(x, str) else json.dumps(x) for x in lines) + "\n")

    def said(self, who, text, ts="2026-12-16T08:00:00Z", **kw):
        return {"type": who, "timestamp": ts, "cwd": "/home/x/app", "message": {"content": text},
                **({"origin": {"kind": "human"}} if who == "user" else {}), **kw}

    def setUp(self):
        super().setUp()
        self.chat(self.OLD, self.said("user", "fix the menu please"), {"type": "ai-title", "aiTitle": "Menu work"},
                  {"type": "bridge-session", "bridgeSessionId": "cse_01AbC"}, "{broken",
                  self.said("assistant", [{"type": "text", "text": "Done. The key was ghp_" + "a" * 36},
                                          {"type": "tool_use", "input": {"command": "git push origin skynet/menu"}}]),
                  self.said("user", [{"type": "tool_result", "content": "TOOL OUTPUT"}], origin=None),
                  self.said("user", "<system-reminder>HIDDEN NOTE</system-reminder>thanks"))
        self.chat(self.NEW, self.said("user", "what did skynet/menu do?", "2026-12-17T08:00:00Z"))

    def test_chats_are_found_and_safe_to_show(self):
        self.assertEqual([c["title"] for c in self.call("/api/chats")["chats"]], ["what did skynet/menu do?", "Menu work"])
        self.assertEqual([(c["id"], c["hits"]) for c in self.call("/api/chats?q=menu+fix")["chats"]], [(self.OLD, 1)])
        c = self.call("/api/chat/" + self.OLD)
        self.assertEqual(c["url"], "https://claude.ai/code/session_01AbC")
        self.assertIn("claude --resume " + self.OLD, c["resume"])
        self.assertEqual([m["text"] for m in c["messages"]], ["fix the menu please", "Done. The key was [hidden]", "thanks"])
        self.assertEqual(self.call("/api/chats?q=TOOL+OUTPUT")["chats"], [])
        self.call("/api/chat/" + self.OLD[:-1] + "9", code=400)
        self.call("/api/chat/../../x", code=404)
        self.call("/api/chats", code=403, headers={})

    def test_pull_request_leads_to_its_conversation(self):
        url = "https://github.com/alex/app/pull/4"
        self.db("INSERT INTO pulls VALUES('alex/app',4,'A better menu','open','2026-12-16T09:00:00Z',NULL,0)")
        Guard.known.append({"id": "cd" * 8, "repo": "alex/app", "branch": "skynet/menu", "title": "A better menu", "status": "approved", "created": "2026-12-16T08:50:00+00:00", "url": url})
        w = next(w for w in self.call("/api/state")["waiting"] if w["kind"] == "pr")
        a = self.call(f"/api/about?kind=pr&repo={w['repo']}&key={w['key']}")
        self.assertEqual((a["title"], a["state"], a["link"]), ("A better menu", "Open", url))
        self.assertEqual(a["chats"][0]["title"], "Menu work", "the first to mention it comes first")
        self.call("/api/about?kind=pr&repo=alex/app&key=99", code=400)
        self.call("/api/about?kind=pr&repo=alex/app&key=x", code=400)

    def test_updates_and_commits(self):
        for n, t in ((1, "Bump a from 1.0.1 to 1.0.2"), (2, "Bump b from 0.3.0 to 0.4.0")):
            self.db("INSERT INTO pulls VALUES('alex/lib',?,?,'open','2026-12-11T00:00:00Z',NULL,0)", n, t)
        a = self.call("/api/about?kind=updates&repo=alex/lib")
        self.assertEqual({i["title"]: i["big"] for i in a["items"]}, {"a": False, "b": True})
        self.git("remote", "add", "origin", "https://github.com/alex/app.git")
        self.git("commit", "-q", "--allow-empty", "-m", "Menu\n\nWhy it changed.\n\nClaude-" "Session: https://claude.ai/code/session_01AbC")
        sha = self.git("rev-parse", "HEAD")
        self.call("/api/refresh", {})   # look at the projects again
        self.db("INSERT INTO commits VALUES(?,'alex/app','2026-12-16T09:00:00Z','Menu','main')", sha)
        a = self.call(f"/api/about?kind=commit&repo=alex/app&key={sha}")
        self.assertEqual((a["title"], a["note"], a["chats"][0]["id"]), ("Menu", "Why it changed.", self.OLD))


class Building(Dashboard):
    def test_build_review_and_pull_request(self):
        self.assertEqual(self.say("add a dark mode")["kind"], "choose")
        self.git("remote", "add", "origin", "https://github.com/alex/app.git")
        bare = self.tmp / "bare.git"
        self.git("init", "-q", "--bare", str(bare))
        self.git("config", f"url.{bare}.insteadOf", "https://github.com/alex/app.git")
        self.git("push", "-qu", "origin", "main")
        j = self.finish(self.say("add the answer, the hard way", project="app")["job"])
        self.assertEqual((j["status"], j["check_ok"]), ("done", 1), j)
        self.assertEqual(len(self.calls()), 2, "the first try fails the tests, the second passes")
        self.assertIn("+right", j["diff"])
        self.assertNotIn("pycache", j["diff"], "leftovers of the tests are not saved")
        self.assertEqual((self.git("status", "--porcelain"), self.git("branch", "--show-current")), ("", "main"))
        self.assertEqual(self.call("/api/state")["waiting"][0]["what"], "Changes to review")

        more = self.finish(self.call(f"/api/job/{j['id']}/reply", {"text": "easy: one more thing DO-NOTHING"})["job"])
        self.assertIn("made no changes", more["result"])
        self.assertEqual(self.git("branch", "--list", "skynet/*", "--format=%(refname:short)"), j["branch"], "a failed follow-up keeps the branch")

        Guard.refuse = "alex/app is not on the guard's list"
        self.assertIn("not on the guard's list", self.call(f"/api/job/{j['id']}/pr", {}, 400)["error"])
        Guard.refuse = ""
        send = lambda: self.call(f"/api/job/{j['id']}/pr", {})["guard"]
        self.assertEqual(send(), "https://mini:8443/r/0000000000000001")
        self.assertEqual(send(), "https://mini:8443/r/0000000000000001", "a double tap sends nothing new")
        r = Guard.known[0]
        self.assertEqual((len(Guard.known), r["repo"], r["branch"], r["title"]), (1, "alex/app", j["branch"], "add the answer, the hard way"))
        (self.tmp / "got.bundle").write_bytes(Guard.bundles[0])
        self.assertIn(j["branch"], self.git("bundle", "list-heads", str(self.tmp / "got.bundle")))
        self.assertTrue(Guard.bundles[0].startswith(b"# v2 git bundle\n"))
        self.assertEqual(self.git("ls-remote", "--heads", "origin").count("\n"), 0, "this side pushes nothing")
        waits = [w for w in self.call("/api/state")["waiting"] if w["kind"] != "loose"]
        self.assertIn(("guard", "https://mini:8443/r/0000000000000001", "app"), [(w["kind"], w.get("url"), w["project"]) for w in waits])
        self.assertIn("Reject it", self.call(f"/api/job/{j['id']}/discard", {}, 400)["error"])

        r["status"] = "rejected"
        self.assertEqual(self.call(f"/api/job/{j['id']}")["guard_status"], "rejected")
        self.assertEqual(send(), "https://mini:8443/r/0000000000000002", "it can be sent again")
        Guard.known[0].update(status="approved", url="https://github.com/alex/app/pull/12")
        prs = [w for w in self.call("/api/state")["waiting"] if w["kind"] == "pr"]
        self.assertEqual([(p["url"], p["project"]) for p in prs], [("https://github.com/alex/app/pull/12", "app")])
        self.assertEqual(self.call(f"/api/job/{j['id']}/pr", {})["url"], "https://github.com/alex/app/pull/12")
        self.assertIn("Close it on GitHub", self.call(f"/api/job/{j['id']}/discard", {}, 400)["error"])

    def test_new_project_is_planned_first(self):
        r = self.say("easy start", project="new:Drift Checker!", mode="build")
        self.assertEqual((r["kind"], r["project"]), ("plan", "drift-checker"))
        p = self.finish(r["job"])
        folder = self.home / "projects/drift-checker"
        self.assertEqual((p["status"], folder.exists()), ("done", False), p)
        self.assertEqual(self.calls()[0]["args"][self.calls()[0]["args"].index("--tools") + 1], "")
        self.assertEqual(self.call("/api/state")["waiting"][0]["what"], "Plan")
        p = self.finish(self.call(f"/api/job/{p['id']}/reply", {"text": "Use CSV only"})["job"])
        j = self.finish(self.call(f"/api/job/{p['id']}/start", {})["job"])
        self.assertEqual((j["status"], j["text"], j["check_ok"]), ("done", "easy start", None), j)
        self.assertIn("Use CSV only", self.calls()[-1]["prompt"])
        self.call(f"/api/job/{p['id']}/start", {}, 400)   # a second tap
        self.assertIn("not on GitHub yet", self.call(f"/api/job/{j['id']}/pr", {}, 400)["error"])
        self.call(f"/api/job/{j['id']}/start", {}, 400)
        self.call(f"/api/job/{j['id']}/discard", {})
        self.assertEqual(self.git("branch", "--list", "skynet/*", cwd=folder), "")
        self.say("again", 400, project="new:drift checker", mode="build")

    def test_restart_is_reported(self):
        self.db("INSERT INTO jobs(created,mode,project,text,status) VALUES('2026-12-17T00:00:00+00:00','do','app','x','running')")
        self.proc.kill(); self.proc.wait(); self.proc.stdout.close()
        self.start()
        self.assertIn("restart stopped", self.call("/api/state")["waiting"][0] and self.call("/api/job/1")["result"])


class LocalModel(Dashboard):
    def setUp(self):
        self.model = http.server.ThreadingHTTPServer(("127.0.0.1", 0), FakeModel)
        threading.Thread(target=self.model.serve_forever, daemon=True).start()
        self.extra = f'local_model="tiny"\nlocal_url="http://127.0.0.1:{self.model.server_port}"\n'
        FakeModel.asked.clear()
        super().setUp()

    def tearDown(self):
        super().tearDown()
        self.model.shutdown()
        self.model.server_close()

    def test_small_things_cost_nothing(self):
        FakeModel.answer = {"kind": "question", "project": ""}
        j = self.finish(self.say("quoi de neuf aujourd'hui")["job"])
        self.assertEqual((j["engine"], j["result"], self.calls()), ("local", "Nothing is due today.", []))
        self.assertIn("Ship it", FakeModel.asked[-1]["messages"][0]["content"])
        again = self.finish(self.call(f"/api/job/{j['id']}/claude", {})["job"])
        self.assertEqual((again["engine"], again["result"]), ("claude", "CLAUDE SAYS HELLO"))

    def test_it_sorts_but_cannot_invent_a_project(self):
        FakeModel.answer = {"kind": "build", "project": "app"}
        self.assertEqual(self.say("easy dark theme please")["kind"], "choose", "nothing in the sentence points to that project")
        FakeModel.answer = {"kind": "build", "project": "notes-site"}
        self.assertEqual(self.say("easy dark theme for my notes")["project"], "notes-site")
        FakeModel.answer = {"kind": "build", "project": "../../etc"}
        self.assertEqual(self.say("dark theme please")["kind"], "choose")
        FakeModel.answer = {"kind": "reminder", "project": ""}
        self.assertEqual(self.say("call the landlord")["kind"], "task", "no time, so it cannot ring")
        FakeModel.answer = {"kind": "rm -rf", "project": ""}
        self.assertEqual(self.say("what now?")["kind"], "question")


del Base
if __name__ == "__main__":
    unittest.main()
