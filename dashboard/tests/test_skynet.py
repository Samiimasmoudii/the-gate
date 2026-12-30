"""Runs the real command against a pretend GitHub and a pretend Claude. No network, no plan usage."""
import base64, contextlib, http.server, json, os, pathlib, shutil, sqlite3, subprocess, sys, tempfile, textwrap, threading, unittest

KIT = pathlib.Path(__file__).resolve().parent.parent
NOW = "2026-12-16T09:00:00+00:00"


def repo(name, owner="alex", **kw):
    return {"name": f"{owner}/{name}", "private": False, "description": "d", "homepage": None, "license": None, "language": "Python",
            "topics": [], "has_readme": True, "stars": 3, "forks": 0, "open_issues": 0, "pushed_at": "2026-12-15T20:00:00Z",
            "default_branch": "main", **kw}


def commit(sha, repo, ts, message, login="alex", name="Alex Doe", bot=False):
    return {"sha": sha, "repo": "alex/" + repo, "ts": ts, "branch": "main", "message": message, "bot": bot, "author_login": login, "author_name": name}


# The same shape as `guard.py check` writes. WorkCo is here on purpose: this side must leave it out by itself too.
GITHUB = {
    "checked_at": "2026-12-16T08:40:00+00:00", "login": "alex",
    "repos": [repo("site"), repo("secret-client", private=True), repo("job", owner="WorkCo"), repo("ignored"), repo("old", pushed_at="2025-01-01T00:00:00Z")],
    "commits": [
        commit("a1", "site", "2026-12-15T23:30:00Z", "feat: new page"), commit("a2", "site", "2026-12-10T10:00:00Z", "fix(ui)!: menu"),
        commit("a3", "site", "2026-12-10T11:00:00Z", "bump", login="dependabot", name="Alex Doe", bot=True),
        commit("a5", "site", "2026-12-08T11:00:00Z", "other", login="x", name="X"),
        commit("b1", "secret-client", "2026-12-14T10:00:00Z", "feat: ACME payroll", login=None, name="Alex Doe"),
        {**commit("w1", "job", "2026-12-14T10:00:00Z", "feat: work"), "repo": "WorkCo/job"}, commit("i1", "ignored", "2026-12-14T10:00:00Z", "feat: ignored")],
    "pulls": [{"repo": "other/lib", "number": 7, "title": "Fix docs", "state": "closed", "created": "2026-12-11T00:00:00Z",
               "merged": "2026-12-12T00:00:00Z", "external": True},
              {"repo": "WorkCo/job", "number": 1, "title": "WORK SECRET", "state": "open", "created": "2026-12-11T00:00:00Z",
               "merged": None, "external": True}],
    "traffic": [{"repo": "alex/site", "kind": "views", "day": "2026-12-12", "total": 40, "uniques": 9},
                {"repo": "WorkCo/job", "kind": "views", "day": "2026-12-12", "total": 1, "uniques": 1}]}


class Guard(http.server.BaseHTTPRequestHandler):
    """A pretend guard: it keeps the branches it is sent, and tests decide what the owner does with them."""
    known, bundles, refuse, has = [], [], "", None   # has: a bundle of what is on GitHub

    def log_message(self, *a):
        pass

    def answer(self, code, data):
        self.send_response(code)
        self.send_header("Content-Length", str(len(data)))
        self.end_headers()
        self.wfile.write(data)

    def do_GET(self):
        self.answer(200, json.dumps(Guard.known).encode())

    def do_POST(self):
        meta, _, bundle = self.rfile.read(int(self.headers["Content-Length"])).partition(b"\n")
        if Guard.refuse:
            return self.answer(403, Guard.refuse.encode())
        if self.path == "/get":
            return self.answer(200, json.dumps({"default": "main", "empty": False, "bundle": base64.b64encode(Guard.has).decode()}).encode()) \
                if Guard.has else self.answer(403, b"cannot find it")
        if self.path == "/create":
            d = json.loads(meta)
            r = {"id": f"{len(Guard.known) + 161:016x}", "repo": "alex/" + d["name"], "branch": "", "title": "Create repository " + d["name"],
                 "private": d["private"], "status": "waiting", "created": "2026-12-16T08:50:00+00:00", "url": ""}
            Guard.known.insert(0, r)
            return self.answer(200, json.dumps(r).encode())
        r = {**json.loads(meta), "id": f"{len(Guard.bundles) + 1:016x}", "status": "waiting", "created": "2026-12-16T08:50:00+00:00", "url": ""}
        Guard.bundles.append(bundle)
        Guard.known.insert(0, r)
        self.answer(200, json.dumps({"id": r["id"], "head": "x"}).encode())


FAKE_CLAUDE = r'''#!/usr/bin/env python3
import os, sys, pathlib, json
prompt = sys.stdin.read()
log = pathlib.Path(os.environ["FAKE_LOG"])
with log.open("a") as f:
    f.write(json.dumps({"args": sys.argv[1:], "prompt": prompt, "cwd": os.getcwd(),
        "leaks": [k for k in ("ANTHROPIC_API_KEY", "GITHUB_TOKEN", "TELEGRAM_TOKEN") if k in os.environ]}) + "\n")
if os.environ.get("FAKE_FAIL"):
    sys.exit("usage limit reached")
if "working alone at night" in prompt:
    good = "check failed" in prompt or "easy" in prompt
    if "DO-NOTHING" not in prompt:
        pathlib.Path("answer.txt").write_text("right" if good else "wrong")
print("CLAUDE SAYS HELLO")
'''


class Base(unittest.TestCase):
    def setUp(self):
        self.tmp = pathlib.Path(tempfile.mkdtemp())
        self.home = self.tmp / "home"
        (self.home / ".config/skynet").mkdir(parents=True)
        (self.home / "bin").mkdir()
        claude = self.home / "bin/claude"
        claude.write_text(FAKE_CLAUDE)
        claude.chmod(0o755)
        self.srv = http.server.ThreadingHTTPServer(("127.0.0.1", 0), Guard)
        threading.Thread(target=self.srv.serve_forever, daemon=True).start()
        Guard.known, Guard.bundles, Guard.refuse, Guard.has = [], [], "", None
        self.data = self.tmp / "github.json"
        self.data.write_text(json.dumps(GITHUB))
        self.conf = self.home / ".config/skynet/config.toml"
        self.conf.write_text('timezone="UTC"\nguard=true\ndrafts=true\nowner_name="Alex"\nexclude_owners=["workco"]\nexclude_repos=["ignored"]\nmy_names=["Alex Doe"]\nmax_claude_calls_per_day=4\n'
                             f'projects_dir="{self.home}/projects"\n')
        envf = self.home / ".config/skynet/env"
        envf.write_text("TELEGRAM_TOKEN=t0ken\n")
        envf.chmod(0o600)
        self.env = {"PATH": f"{self.home}/bin:{os.environ['PATH']}", "HOME": str(self.home), "SKYNET_NOW": NOW, "LANG": "C.UTF-8",
                    "SKYNET_GUARD_URL": f"http://127.0.0.1:{self.srv.server_port}", "SKYNET_GITHUB_DATA": str(self.data), "FAKE_LOG": str(self.tmp / "log"),
                    "ANTHROPIC_API_KEY": "must-not-be-used"}

    def tearDown(self):
        self.srv.shutdown()
        self.srv.server_close()
        shutil.rmtree(self.tmp, ignore_errors=True)

    def sky(self, *args, ok=True, **env):
        r = subprocess.run([sys.executable, str(KIT / "bin/skynet"), *args], env={**self.env, **env}, text=True, capture_output=True)
        if ok:
            self.assertEqual(r.returncode, 0, r.stdout + r.stderr)
        return r

    def calls(self):
        f = self.tmp / "log"
        return [json.loads(x) for x in f.read_text().splitlines()] if f.exists() else []

    def out(self, kind):
        return next((self.home / "skynet/out").glob(f"*-{kind}.md")).read_text()


class Watcher(Base):
    def test_numbers(self):
        self.sky("sync")
        self.sky("sync")   # a second run must not double anything
        f = json.loads(self.sky("report", "--json").stdout)
        self.assertEqual(f["commits"], 3)            # no bot, merge or other people
        self.assertEqual(f["active_days"], 3)        
        self.assertEqual(f["longest_gap_days"], 3)
        self.assertEqual(f["days_since_last_commit"], 1)
        self.assertEqual(f["commit_types"], {"feat": 2, "fix": 1})
        site = next(p for p in f["projects"] if p["repo"] == "alex/site")
        self.assertEqual((site["views"], site["new_stars"]), (40, 0))
        self.assertEqual(f["untouched_projects"], ["alex/old"])
        self.assertEqual(f["pull_requests"], [{"repo": "other/lib", "title": "Fix docs", "merged": True, "someone_elses_project": True}])
        for table, col in (("repos", "name"), ("commits", "repo"), ("pulls", "repo"), ("traffic", "repo")):
            found = {r[0] for r in self.rows(f"SELECT {col} FROM {table}")}
            self.assertFalse(found & {"WorkCo/job", "alex/ignored"}, f"work and ignored projects stay out of {table}")

    def rows(self, sql):
        with contextlib.closing(sqlite3.connect(self.home / "skynet/skynet.db")) as c:
            return c.execute(sql).fetchall()

    def test_broken_data_changes_nothing(self):
        self.sky("sync")
        for text in ("{", "[]", json.dumps({**GITHUB, "repos": []}), json.dumps({**GITHUB, "commits": [{}]})):
            self.data.write_text(text)
            r = self.sky("sync", ok=False)
            self.assertEqual(r.returncode, 1, text)
            self.assertNotIn("Traceback", r.stderr)
        self.assertEqual((len(self.rows("SELECT * FROM repos")), len(self.rows("SELECT * FROM commits"))), (3, 3), "what was there stays")

    def test_old_data_is_reported(self):
        r = self.sky("sync", ok=False, SKYNET_NOW="2026-12-18T09:00:00+00:00")
        self.assertEqual(r.returncode, 1)
        self.assertIn("data is old", r.stderr)

    def test_old_and_deleted_things_go(self):
        self.sky("sync")
        self.data.write_text(json.dumps({**GITHUB, "repos": [repo("site")], "commits": []}))
        self.sky("sync")
        f = json.loads(self.sky("report", "--json").stdout)
        self.assertEqual({p["repo"] for p in f["projects"]}, {"alex/site"})

    def test_doctor(self):
        self.sky("sync")
        out = self.sky("doctor", ok=False).stdout
        for good in ("guard answers", "guard's GitHub data is readable", "no GitHub token here", "synced in the last day"):
            self.assertIn("ok    " + good, out)
        self.assertIn("FIX   no GitHub token", self.sky("doctor", ok=False, GITHUB_TOKEN="x").stdout)

    def test_empty_month(self):
        self.sky("sync")
        r = self.sky("report", SKYNET_NOW="2027-06-01T09:00:00+00:00")
        self.assertIn("0 commits on 0 of 30 days", r.stdout)

    def test_no_data_from_the_guard(self):
        self.data.unlink()
        r = self.sky("sync", ok=False)
        self.assertIn("no GitHub data from the guard", r.stderr)


class Writer(Base):
    def test_linkedin_never_sees_private_work(self):
        (self.home / "skynet").mkdir()
        (self.home / "skynet/plan.md").write_text("PRIVATE PLAN")
        self.sky("sync")
        self.sky("weekly")
        review, linkedin = self.calls()
        self.assertIn("ACME payroll", review["prompt"])
        for word in ("ACME", "secret-client", "PRIVATE PLAN"):
            self.assertNotIn(word, linkedin["prompt"])
        self.assertIn('"private_commits_not_shown": 1', linkedin["prompt"])
        for c in (review, linkedin):
            self.assertEqual(c["leaks"], [])
            self.assertEqual(c["args"][c["args"].index("--tools") + 1], "")
            self.assertNotIn("{{", c["prompt"])
        self.assertIn("CLAUDE SAYS HELLO", self.out("weekly"))

    def test_numbers_still_arrive_when_claude_is_out(self):
        self.sky("sync")
        self.sky("brief", FAKE_FAIL="1")
        text = self.out("brief")
        self.assertIn("usage limit reached", text)
        self.assertIn("3 commits on 3 of 7 days", text)

    def test_daily_cap(self):
        self.sky("sync")
        for _ in range(6):
            self.sky("brief")
        self.assertEqual(len(self.calls()), 4)
        self.assertIn("daily cap", self.out("brief"))


@unittest.skipUnless(shutil.which("bwrap"), "bubblewrap is not installed")
class Builder(Base):
    def setUp(self):
        super().setUp()
        self.repo = self.home / "projects/app"
        self.repo.mkdir(parents=True)
        (self.repo / "README.md").write_text("app")
        (self.home / ".gitconfig").write_text("[user]\nname=S\nemail=s@x\n[init]\ndefaultBranch=main\n")
        for a in (["init", "-q"], ["add", "."], ["commit", "-qm", "start"]):
            subprocess.run(["git", *a], cwd=self.repo, env=self.env, check=True)

    def queue(self, text, name="10-task"):
        q = self.home / "skynet/queue"
        q.mkdir(parents=True, exist_ok=True)
        (q / f"{name}.md").write_text(textwrap.dedent(text))
        (q / "_example.md").write_text("ignored")

    def git(self, *a):
        return subprocess.run(["git", *a], cwd=self.repo, env=self.env, text=True, capture_output=True).stdout

    def test_fixes_itself_then_commits_on_a_branch(self):
        self.queue("repo: app\nsetup: echo ready > setup.txt\ncheck: grep -q right answer.txt\n---\nhard one\n")
        self.sky("build")
        self.assertEqual(len(self.calls()), 2)
        self.assertIn("--restricted", self.calls()[0]["args"])
        branch = self.git("branch", "--format=%(refname:short)").split()
        self.assertEqual(len(branch), 2)
        new = next(b for b in branch if b.startswith("skynet/"))
        self.assertEqual(self.git("show", f"{new}:answer.txt"), "right")
        self.assertEqual(self.git("status", "--porcelain"), "", "your own copy is untouched")
        self.assertIn("Check: passed", self.out("build-10-task"))
        self.assertEqual(list((self.home / "skynet/worktrees").iterdir()), [])
        self.assertTrue(list((self.home / "skynet/queue/done").glob("*10-task.md")))

    def test_check_cannot_see_home_or_network(self):
        (self.home / "diary.txt").write_text("secret")
        port = self.srv.server_port
        self.queue(f"""\
            repo: app
            check: test ! -e {self.home}/diary.txt && test ! -e {self.home}/.config && test -z "$TELEGRAM_TOKEN" && ! (echo > /dev/tcp/127.0.0.1/{port}) && ! touch /etc/x
            ---
            easy
            """)
        self.sky("build")
        self.assertIn("Check: passed", self.out("build-10-task"))

    def test_check_cannot_plant_git_hooks(self):
        self.queue("repo: app\ncheck: echo x > .git; rm -f .git; mkdir -p .git/hooks; true\n---\neasy\n")
        self.sky("build")
        self.assertIn("Built", self.out("build-10-task"))

    def test_blocked_sandbox_uses_up_nothing(self):
        broken = self.home / "bin/bwrap"
        broken.write_text("#!/bin/sh\necho 'bwrap: setting up uid map: Permission denied' >&2\nexit 1\n")
        broken.chmod(0o755)
        self.queue("repo: app\n---\neasy\n")
        r = self.sky("build", ok=False)
        self.assertIn("sandbox does not start", r.stderr)
        self.assertEqual(self.calls(), [])
        self.assertTrue((self.home / "skynet/queue/10-task.md").exists())

    def test_failures_are_reported(self):
        cases = {"../../etc": "not a git repository inside", "missing": "not a git repository inside"}
        for i, (r, why) in enumerate(cases.items()):
            self.queue(f"repo: {r}\n---\neasy\n", f"t{i}")
            self.sky("build")
            self.assertIn(why, self.out(f"build-t{i}"))
        self.queue("just text", "t8")
        self.sky("build")
        self.assertIn("needs a 'repo:' line", self.out("build-t8"))
        self.queue("repo: app\n---\nDO-NOTHING\n", "t9")
        self.sky("build")
        self.assertIn("made no changes", self.out("build-t9"))
        self.assertEqual(self.git("branch", "--format=%(refname:short)").split(), ["main"], "no leftover branches")
        self.assertIn("Queue is empty", self.sky("build").stdout)


if __name__ == "__main__":
    unittest.main()
