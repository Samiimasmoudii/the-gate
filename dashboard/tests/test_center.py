"""The plan as a timeline, the issues with their explanations, the project models and the command center behind them."""
import datetime as dt, json, os, sys, time, unittest, urllib.request

sys.path.insert(0, os.path.dirname(__file__))
import test_dashboard as base

CLAUDE = r'''#!/usr/bin/env python3
import sys, os, json
prompt = " ".join(sys.argv[1:]) if "--bg" in sys.argv else sys.stdin.read()
with open(os.environ["FAKE_LOG"], "a") as f:
    f.write(json.dumps({"args": sys.argv[1:], "prompt": prompt, "cwd": os.getcwd()}) + "\n")
if "--bg" in sys.argv:
    print("Started ab12cd34 in the background")
elif "You report to" in prompt:
    print('Here: {"summary": "Half is built.", "percent": 55, "status": "done", "next": "Test it", "needs_you": "", "risk": ""}')
else:
    print("ok")
'''
PLAN = "# Plan, from 1 December 2026 to 28 February 2027\n\n## Weeks 1 to 4, to 31 December: foundations\n- [ ] Ship app to people\n- [x] Old thing\n- [ ] Second thing\nGate: it works\n\n## Later\n- Big idea\n"
MAP = 'about = "A small app"\nlayers = ["Top", "Bottom"]\n[[part]]\nid = "web"\nname = "Web page"\nkind = "screen"\nlayer = "Top"\ndoes = "Shows it"\nfiles = ["README.md"]\ntalks_to = ["data"]\n[[part]]\nid = "data"\nname = "Data"\nkind = "db"\nlayer = "Bottom"\ndoes = "Keeps it"\nfiles = ["tests/**"]\n'


class Center(base.Dashboard):
    def start(self):
        (self.home / "bin/claude").write_text(CLAUDE)
        (self.home / "skynet/plan.md").write_text(PLAN)
        c = self.center = self.home / "center"
        for d in ("projects", "maps"):
            (c / d).mkdir(parents=True, exist_ok=True)
        (c / "projects/app.log.md").write_text("# app\nWhat: an app | State: early\n\nR | 2026-12-10 | new | build the app\nG1 | gap | pick a colour; waits for you.\nG2 | gap | an inner detail\nD1 | decision | use Python\n")
        (c / "maps/app.toml").write_text(MAP)
        for a in (["init", "-q"], ["add", "."], ["commit", "-qm", "start"]):
            self.git(*a, cwd=c)
        super().start()

    def goal(self, text="Ship app to people"):
        return next(t for s in self.call("/api/state")["timeline"]["stages"] for t in s["tasks"] if t["text"] == text)

    def gap(self):
        return next(w for w in self.call("/api/state")["waiting"] if w["kind"] == "gap")

    def last(self):
        return self.git("log", "-1", "--format=%s", cwd=self.center), self.git("show", "--format=", "--name-only", "HEAD", cwd=self.center)

    def test_dates(self):
        t = self.call("/api/state")["timeline"]
        g, old = self.goal(), self.goal("Old thing")
        self.assertTrue(g["guess"] and old["guess"])
        self.assertLessEqual(old["to"], max(t["today"], "2026-12-31"))
        self.assertEqual(t["stages"][0]["to"], "2026-12-31")
        self.assertEqual((g["project"], g["title"]), ("app", g["text"]))
        self.call(f"/api/plan/{g['slug']}/set", {"from": "2026-12-05", "to": "2026-12-09"})
        g = self.goal()
        self.assertEqual((g["from"], g["to"], g["guess"], g["late"]), ("2026-12-05", "2026-12-09", False, True))
        self.assertEqual(self.last(), ("Plan: Moved to 5 Dec to 9 Dec.", "plan/ship-app-to-people.md"))
        for bad in ({"from": "2026-12-09", "to": "2026-12-05"}, {"from": "x", "to": "y"}, {"project": "nope"}, {"status": "Great"}, {}):
            self.call(f"/api/plan/{g['slug']}/set", bad, 400)
        self.call("/api/plan/not-a-goal/set", {"status": "Done"}, 400)

    def test_done_ticks_the_plan(self):
        g = self.goal()
        self.call(f"/api/plan/{g['slug']}/set", {"status": "Done"})
        self.assertTrue(self.goal()["done"])
        self.assertIn("- [x] Ship app to people", (self.home / "skynet/plan.md").read_text())
        self.call(f"/api/plan/{g['slug']}/set", {"status": "Working"})
        self.assertFalse(self.goal()["done"])

    def test_report_is_read_only_and_never_finishes_a_goal(self):
        g = self.goal()
        j = self.call(f"/api/plan/{g['slug']}/report", {})
        self.finish(j["job"] if "job" in j else j["id"])
        g = self.goal()
        self.assertEqual((g["progress"], g["status"], g["done"], g["next"]), (55, "Working", False, "Test it"))
        self.assertIn("Half is built", g["log"][0]["text"])
        args = next(c for c in self.calls() if "You report" in c["prompt"])["args"]
        self.assertEqual(args[args.index("--tools") + 1], "Read,Glob,Grep")
        self.assertNotIn("report", [w.get("mode") for w in self.call("/api/state")["waiting"]])

    def test_an_agent_on_a_goal(self):
        g = self.goal()
        self.call(f"/api/plan/{g['slug']}/work", {"task": "  "}, 400)
        self.assertEqual(self.calls(), [])
        self.assertEqual(self.call(f"/api/plan/{g['slug']}/work", {"task": "Do the first step"})["run"], "ab12cd34")
        c = self.calls()[-1]
        self.assertEqual(c["cwd"], str(self.center))
        self.assertIn("Do the first step", c["prompt"])
        self.assertNotIn("bypassPermissions", c["args"])
        self.assertEqual((self.goal()["status"], self.goal()["run"]), ("Working", "ab12cd34"))
        f = self.home / ".claude/jobs/ab12cd34/state.json"
        f.parent.mkdir(parents=True)
        now = dt.datetime.now(dt.timezone.utc).isoformat()
        f.write_text(json.dumps({"state": "blocked", "name": "Plan: x", "needs": "Which colour?", "updatedAt": now, "cwd": str(self.center), "sessionId": "s"}))
        for _ in range(80):   # the server's own clock does it
            if self.goal()["status"] == "Waiting":
                break
            time.sleep(.25)
        self.assertEqual((self.goal()["status"], self.goal()["needs"]), ("Waiting", "Which colour?"))
        self.assertIn("Agent needs you: Which colour?", self.goal()["log"][0]["text"])

    def test_issue_from_the_log(self):
        w = self.gap()
        self.assertEqual((w["project"], w["verb"], w["brief"]["ready"], w["brief"]["settled"]), ("app", "Decide", False, False))
        self.assertNotIn("inner detail", json.dumps([x["title"] for x in self.call("/api/state")["waiting"]]))   # not waiting for the owner
        self.call("/api/issue/snooze", {"uid": w["uid"], "hours": 24})
        self.assertTrue(self.gap()["until"])
        self.call("/api/issue/snooze", {"uid": w["uid"], "hours": 0})
        self.assertFalse(self.gap().get("until"))
        self.call("/api/issue/agent", {"uid": w["uid"], "task": "Make it green"})
        self.assertIn("Make it green", self.calls()[-1]["prompt"])
        self.call("/api/issue/settle", {"uid": w["uid"]})
        self.assertEqual([x for x in self.call("/api/state")["waiting"] if x["kind"] == "gap"], [])
        self.assertTrue((self.center / "projects/app.log.md").read_text().endswith("G1 | closed\n"))
        self.assertEqual(self.last()[1], "projects/app.log.md")
        self.call("/api/issue/settle", {"uid": w["uid"]}, 400)

    def test_models(self):
        m = self.call("/api/model/app")
        self.assertEqual([(p["id"], p["layer"], p["to"]) for p in m["parts"]], [("web", 0, ["data"]), ("data", 1, [])])
        self.assertTrue(m["parts"][0]["changed"] and not m["guessed"])
        self.assertTrue(self.call("/api/model/notes-site")["guessed"])
        self.assertTrue(self.call("/api/model/notes-site")["parts"])
        p = self.call("/api/project/app")
        self.assertEqual({x["kind"] for x in p["log"]}, {"new", "gap", "decision"})
        for bad in ("nope", "client", ".."):
            with self.assertRaises(AssertionError):
                self.call("/api/model/" + bad)

    def test_page_files(self):
        for f in ("/", "/app.js", "/plan.js", "/model.js", "/three.js", "/geist.woff2", "/style.css"):
            with urllib.request.urlopen(urllib.request.Request(self.url + f, headers={"Tailscale-User-Login": "alex@github", "X-Forwarded-For": base.AWAY})) as r:
                self.assertEqual(r.status, 200)
                self.assertNotIn("unsafe", r.headers.get("Content-Security-Policy", ""))

    def test_only_from_the_page(self):
        g = self.goal()
        self.call(f"/api/plan/{g['slug']}/work", {"task": "x"}, 403, headers={"Tailscale-User-Login": "alex@github", "X-Forwarded-For": base.AWAY})
        self.assertEqual(self.calls(), [])


# Only the tests written here: the ones of the parent class run in their own file.
for name in [n for n in dir(base.Dashboard) if n.startswith("test_") and n not in Center.__dict__]:
    setattr(Center, name, None)


if __name__ == "__main__":
    unittest.main()
