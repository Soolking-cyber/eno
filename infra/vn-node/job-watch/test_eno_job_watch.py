"""Run: python3 -B -m unittest test_eno_job_watch (or this file). No network, no systemd, no docker."""
import contextlib
import importlib.util
import io
import json
import os
import tempfile
import unittest
from unittest import mock

spec = importlib.util.spec_from_file_location("eno_job_watch", os.path.join(os.path.dirname(os.path.abspath(__file__)), "eno-job-watch.py"))
w = importlib.util.module_from_spec(spec)
spec.loader.exec_module(w)

H = 3600
T0 = 1_797_000_000
DAILY, TWICE, HOURLY = 24 * H, 12 * H, H
CRAWL, INDEX, PRUNE = "eno-cron-affiliate-crawl.service", "eno-cron-indexnow.service", "eno-image-cache-prune.service"


class Decide(unittest.TestCase):
    def setUp(self):
        self.state = {}

    def at(self, now, **units):
        """One scan: name=(gap, status, ended)."""
        names = {"crawl": CRAWL, "index": INDEX, "prune": PRUNE}
        due = w.decide(self.state, {names[k]: v for k, v in units.items()}, now)
        for u in due:
            self.state["mailed"][u] = now  # what scan() does once the email is out
        return due

    def test_a_daily_job_is_reported_after_its_first_failure_once_it_has_settled(self):
        failed = (DAILY, "failed", T0)
        self.assertEqual(self.at(T0 + 60, crawl=failed), [])
        self.assertEqual(self.at(T0 + 660, crawl=failed), [])
        self.assertEqual(self.at(T0 + 1260, crawl=failed), [CRAWL])
        self.assertEqual(self.at(T0 + 1860, crawl=failed), [])  # said once
        self.assertEqual(self.at(T0 + 23 * H, crawl=failed), [])  # the same failure is never said twice

    def test_the_next_night_is_reported_again_and_the_nights_are_counted(self):
        for night in range(3):
            end = T0 + night * DAILY
            got = [self.at(end + s, crawl=(DAILY, "failed", end)) for s in (60, 660, 1260)]
            self.assertIn([CRAWL], got)
        self.assertEqual(len(self.state["failing"][CRAWL]["runs"]), 3)

    def test_a_rerun_that_works_within_the_quarter_hour_says_nothing(self):
        self.at(T0 + 60, crawl=(DAILY, "failed", T0))
        self.assertEqual(self.at(T0 + 660, crawl=(DAILY, "ok", T0 + 500)), [])
        self.assertEqual(self.at(T0 + 1260, crawl=(DAILY, "ok", T0 + 500)), [])
        self.assertNotIn(CRAWL, self.state["failing"])

    def test_frequent_jobs_need_failures_in_a_row(self):
        for n in range(2):
            self.assertEqual(self.at(T0 + n * H + 60, prune=(HOURLY, "failed", T0 + n * H)), [])
            self.assertEqual(self.at(T0 + n * H + 1800, prune=(HOURLY, "failed", T0 + n * H)), [])
        self.assertEqual(self.at(T0 + 2 * H + 60, prune=(HOURLY, "failed", T0 + 2 * H)), [PRUNE])
        self.assertEqual(self.at(T0 + 60, index=(TWICE, "failed", T0)), [])
        self.assertEqual(self.at(T0 + 12 * H, index=(TWICE, "failed", T0 + 12 * H - 60)), [INDEX])

    def test_a_daily_job_caught_up_late_is_still_a_daily_job(self):
        self.assertEqual([w.failures_needed(h * H) for h in (24, 15, 12, 5)], [1, 1, 2, 3])

    def test_a_good_run_starts_the_count_again(self):
        for n in range(6):
            self.assertEqual(self.at(T0 + n * H, prune=(HOURLY, "failed" if n % 3 else "ok", T0 + n * H)), [])

    def test_a_job_that_is_running_or_unreadable_keeps_what_is_known(self):
        self.at(T0, crawl=(DAILY, "failed", T0))
        self.at(T0 + 600, crawl=(DAILY, "busy", 0))
        self.at(T0 + 900, crawl=(DAILY, "unknown", 0))
        self.assertEqual(self.at(T0 + 1200, crawl=(DAILY, "failed", T0)), [CRAWL])

    def test_a_job_that_hangs_is_reported_at_once_then_once_a_day(self):
        stuck = (HOURLY, "stuck", T0)
        self.assertEqual(self.at(T0 + 3 * H, prune=stuck), [PRUNE])
        self.assertEqual(self.at(T0 + 22 * H, prune=stuck), [])
        self.assertEqual(self.at(T0 + 24 * H, prune=stuck), [PRUNE])  # still the same run
        self.at(T0 + 25 * H, prune=(HOURLY, "failed", T0 + 25 * H))
        self.assertEqual(len(self.state["failing"][PRUNE]["runs"]), 1)  # hung, then killed: one run

    def test_a_job_whose_timer_is_gone_is_forgotten(self):
        self.at(T0, crawl=(DAILY, "failed", T0))
        self.assertEqual(self.at(T0 + 1200, prune=(HOURLY, "ok", T0)), [])
        self.assertEqual(self.state["failing"], {})


class Read(unittest.TestCase):
    def test_timers_only_ours_never_itself(self):
        rows = [
            {"next": (T0 + DAILY) * 10**6, "last": T0 * 10**6, "activates": CRAWL},
            {"next": T0 * 10**6, "last": 0, "activates": "reach-blog-share.service"},
            {"next": 1, "last": 0, "activates": "logrotate.service"},
            {"next": 1, "last": 0, "activates": w.SELF},
        ]
        with mock.patch.object(w, "run", return_value=json.dumps(rows)):
            self.assertEqual(w.timers(), {CRAWL: DAILY, "reach-blog-share.service": DAILY})

    def test_unit_state(self):
        def state(text, now=T0 + 2 * H):
            return w.unit_state(text, now)
        self.assertEqual(state("Result=exit-code\nActiveState=failed\nStateChangeTimestamp=@1797000000\n"), ("failed", T0))
        self.assertEqual(state("Result=success\nActiveState=inactive\nStateChangeTimestamp=@1797000000\n"), ("ok", T0))
        self.assertEqual(state("Result=success\nActiveState=activating\nStateChangeTimestamp=@1797000000\n")[0], "busy")
        self.assertEqual(state("Result=success\nActiveState=activating\nStateChangeTimestamp=@1797000000\n", T0 + 3 * H), ("stuck", T0))
        self.assertEqual(state("Result=success\nActiveState=inactive\nStateChangeTimestamp=\n")[0], "unknown")  # not run since boot

    def test_a_job_with_a_longer_limit_is_not_called_stuck_early(self):
        leads = "reach-facebook-leads.service"
        block = lambda unit: f"Result=success\nId={unit}\nActiveState=activating\nStateChangeTimestamp=@{T0}\n"
        with mock.patch.object(w, "run", return_value=block(CRAWL) + "\n" + block(leads)):
            self.assertEqual(w.unit_states([CRAWL, leads], T0 + 9 * H), {CRAWL: ("stuck", T0), leads: ("busy", 0)})
            self.assertEqual(w.unit_states([CRAWL, leads], T0 + 10 * H)[leads], ("stuck", T0))

    def test_a_job_started_by_another_is_watched_only_while_that_ones_timer_is_on(self):
        row = {"next": (T0 + DAILY) * 10**6, "last": T0 * 10**6, "activates": "reach-facebook-leads.service"}
        with mock.patch.object(w, "run", return_value=json.dumps([row])):
            self.assertEqual(w.timers(), {"reach-facebook-leads.service": DAILY, "reach-facebook-questions.service": DAILY})
        with mock.patch.object(w, "run", return_value=json.dumps([{**row, "activates": CRAWL}])):
            self.assertEqual(w.timers(), {CRAWL: DAILY})

    def test_every_job_is_asked_at_once_and_a_missing_answer_is_an_error(self):
        block = lambda unit, result: f"Result={result}\nId={unit}\nActiveState=inactive\nStateChangeTimestamp=@1797000000\n"
        with mock.patch.object(w, "run", return_value=block(CRAWL, "success") + "\n" + block(PRUNE, "timeout")) as ran:
            self.assertEqual(w.unit_states([CRAWL, PRUNE], T0), {CRAWL: ("ok", T0), PRUNE: ("failed", T0)})
            self.assertEqual(ran.call_count, 1)
            with self.assertRaises(RuntimeError):
                w.unit_states([CRAWL, PRUNE, INDEX], T0)
        with mock.patch.object(w, "run", return_value=""), self.assertRaises(RuntimeError):
            w.unit_states([CRAWL], T0)

    def test_a_letter_cut_in_half_does_not_stop_it(self):
        self.assertEqual(w.run("printf", "b\\303").replace("\ufffd", "?"), "b?")

    def test_last_words_are_this_runs_or_how_it_ended(self):
        def words(journal, show="InvocationID=" + "a" * 32 + "\nResult=timeout\nExecMainStatus=15\n"):
            with mock.patch.object(w, "run", side_effect=lambda *a, **k: show if a[0] == "systemctl" else journal) as ran:
                return w.last_words(CRAWL), [c.args for c in ran.call_args_list if c.args[0] == "journalctl"]
        said, asked = words("one\ntwo\n\n")
        self.assertEqual(said, "two")
        self.assertIn("_SYSTEMD_INVOCATION_ID=" + "a" * 32, asked[0])
        self.assertEqual(words("")[0], "nothing (result: timeout, code 15)")
        self.assertEqual(words("an older run", show=""), ("nothing (result: not known, code ?)", []))

    def test_a_docker_that_does_not_answer_is_asked_once_then_the_env_file(self):
        with tempfile.NamedTemporaryFile("w", suffix=".env") as f, mock.patch.object(w, "ENV_FILE", f.name), \
                mock.patch.object(w, "docker_answers", True), mock.patch.object(w, "run", return_value="") as ran:
            f.write('MAIL_SMTP_HOST="mx.example"\nMAIL_SMTP_USER=u\n')
            f.flush()
            self.assertEqual([w.setting(n) for n in ("MAIL_SMTP_HOST", "MAIL_SMTP_USER", "MAIL_SMTP_PASS")], ["mx.example", "u", ""])
            self.assertEqual(ran.call_count, 2)

    def test_redact(self):
        for secret in ("someone@example.com", "madeupvalue-abcdefghijklmnopqrstuvwxyz", "0901 234 567"):
            self.assertNotIn(secret, w.redact(f"failed for {secret}: gave up"), secret)
        for line in ("password=hunter2 x", 'the "api_key": "hunter2", x', "TOKEN: hunter2", "Authorization: Bearer hunter2"):
            self.assertNotIn("hunter2", w.redact(line), line)
        kept = 'affiliate-crawl -> 502 (curl 0) {"ok":false,"failed":0,"blocked":1'
        self.assertEqual(w.redact(kept), kept)
        self.assertNotIn("s3cret", w.redact("postgres://app:s3cret@db/x"))


class Email(unittest.TestCase):
    R = {"unit": CRAWL, "gap": DAILY, "ended": T0, "runs": 10, "good": T0 - 10 * DAILY, "words": "affiliate-crawl -> 502"}

    def test_one_job(self):
        subject, text = w.compose([self.R])
        self.assertEqual(subject, "Server job failed: affiliate-crawl")
        self.assertIn("10 times in a row", text)
        self.assertIn("The server said: affiliate-crawl -> 502", text)
        self.assertIn("The affiliate-crawl job on the eno.vn server failed. Find out why and fix it.", text)

    def test_a_stuck_job(self):
        self.assertIn("Stuck: running since", w.compose([{**self.R, "stuck": True}])[1])

    def test_several_jobs_share_one_email(self):
        subject, text = w.compose([self.R, {**self.R, "unit": "eno-backup.service", "good": None, "words": "", "runs": 1}])
        self.assertEqual(subject, "2 server jobs failed: affiliate-crawl, backup")
        self.assertIn("Last worked: not known", text)

    def test_the_second_way_is_tried_and_no_error_text_is_printed(self):
        sent = []
        def broken(*_):
            raise RuntimeError("password=hunter2")
        out = io.StringIO()
        with contextlib.redirect_stdout(out):
            way = w.send("s", "t", (("mail server", broken), ("Resend", lambda s, t: sent.append(s))))
            self.assertIsNone(w.send("s", "t", (("mail server", broken),)))
        self.assertEqual((way, sent), ("Resend", ["s"]))
        self.assertNotIn("hunter2", out.getvalue())


class Scan(unittest.TestCase):
    def test_an_email_that_did_not_go_out_is_tried_again(self):
        with tempfile.TemporaryDirectory() as d, \
                mock.patch.object(w, "STATE", os.path.join(d, "s", "state.json")), \
                mock.patch.object(w, "timers", return_value={CRAWL: DAILY}), mock.patch.object(w, "REQUIRED", ()), \
                mock.patch.object(w, "unit_states", side_effect=lambda units, now: {u: ("failed", T0) for u in units}), \
                mock.patch.object(w, "last_good", return_value=None), mock.patch.object(w, "last_words", return_value=""), \
                contextlib.redirect_stdout(io.StringIO()):
            with mock.patch.object(w, "send", return_value=None) as send:
                self.assertEqual([w.scan(T0 + s) for s in (0, 1200)], [0, 1])
                self.assertEqual(send.call_count, 1)
            with mock.patch.object(w, "send", return_value="mail server") as send:
                self.assertEqual([w.scan(T0 + s) for s in (1800, 2400)], [0, 0])
                self.assertEqual(send.call_count, 1)

    def test_many_jobs_down_on_a_slow_box_still_go_out(self):
        clock = iter(range(0, 10_000, 40))  # every look at the clock finds 40 s gone
        jobs = {f"eno-cron-j{n}.service": DAILY for n in range(30)}
        with tempfile.TemporaryDirectory() as d, \
                mock.patch.object(w, "STATE", os.path.join(d, "state.json")), mock.patch.object(w, "timers", return_value=jobs), mock.patch.object(w, "REQUIRED", ()), \
                mock.patch.object(w, "unit_states", side_effect=lambda units, now: {u: ("stuck", T0) for u in units}), mock.patch.object(w.time, "monotonic", lambda: next(clock)), \
                mock.patch.object(w, "last_good", return_value=T0) as good, mock.patch.object(w, "last_words", return_value="x") as words, \
                mock.patch.object(w, "send", return_value="mail server") as send, contextlib.redirect_stdout(io.StringIO()):
            self.assertEqual(w.scan(T0 + 3 * H), 0)
        self.assertLessEqual(good.call_count + words.call_count, 2)
        self.assertIn("30 server jobs failed", send.call_args.args[0])

    def test_a_required_job_that_is_switched_off_is_reported_once_a_day_until_it_is_back(self):
        gone = "eno-cron-business-verification-retention.service"
        self.assertIn(gone, w.REQUIRED)
        active = {u: DAILY for u in w.REQUIRED if u != gone}
        with tempfile.TemporaryDirectory() as d, \
                mock.patch.object(w, "STATE", os.path.join(d, "state.json")), mock.patch.object(w, "timers", return_value=active), \
                mock.patch.object(w, "unit_states", side_effect=lambda units, now: {u: ("ok", T0) for u in units}), \
                mock.patch.object(w, "last_good", return_value=None), mock.patch.object(w, "last_words", return_value=""), \
                mock.patch.object(w, "send", return_value="mail server") as send, contextlib.redirect_stdout(io.StringIO()):
            for s in (0, 600, 1200, 1800, 21 * H):
                w.scan(T0 + s)
            self.assertEqual(send.call_count, 2)
            self.assertIn("business-verification-retention", send.call_args.args[0])
            self.assertIn("its timer is not active", send.call_args.args[1])
            active[gone] = DAILY
            w.scan(T0 + 48 * H)
            self.assertEqual(send.call_count, 2)

    def test_systemd_giving_no_list_is_a_failure_not_a_quiet_scan(self):
        with mock.patch.object(w, "run", return_value=""), self.assertRaises(RuntimeError):
            w.scan(T0)


if __name__ == "__main__":
    unittest.main()
