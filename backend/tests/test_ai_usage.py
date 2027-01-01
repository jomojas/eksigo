"""Counting what Eksigo AI costs (app/ai_usage.py). All limits here are made up."""

from concurrent.futures import ThreadPoolExecutor
from datetime import UTC, datetime, timedelta

import pytest

from app import ai_usage, auth
from app.ai_usage import Tokens
from app.config import AILimits, load_settings
from app.db import connect
from app.errors import APIError

LIMITS = AILimits(month=1000, trial=100, trials_month=500, trials_day=2000, day=3000, credit=1000)
NOW = datetime(2026, 12, 15, 12, tzinfo=UTC)  # a Tuesday


def user(conn, name="mei", plan="free", since=None):
    id_ = auth.upsert_dev_user(conn, name)
    with conn:
        conn.execute("UPDATE users SET plan = ? WHERE id = ?", (plan, id_))
        ai_usage.account(conn, id_)
        conn.execute("UPDATE ai_accounts SET paid_since = ? WHERE user_id = ?", (since and ai_usage.iso(since), id_))
    return conn.execute("SELECT * FROM users WHERE id = ?", (id_,)).fetchone()


def spend(conn, u, cost, at=NOW, limits=LIMITS):
    h = ai_usage.hold(conn, limits, u, "explain", 10, at)
    ai_usage.settle(conn, h, Tokens(1, 0, 1), cost, True)


def refused(conn, u, at=NOW, limits=LIMITS):
    with pytest.raises(APIError) as e:
        ai_usage.hold(conn, limits, u, "explain", 10, at)
    return e.value.code


def test_cost_by_hour_and_cache(cfg):
    t = Tokens(input=1_000_000, cached=500_000, output=100_000)
    busy = datetime(2026, 12, 15, 2, tzinfo=UTC)
    assert ai_usage.cost(cfg.ai, t, busy) == 150_000 + 3_000 + 120_000
    assert ai_usage.cost(cfg.ai, t, busy.replace(hour=4)) == 136_500  # off-peak is half
    assert ai_usage.cost(cfg.ai, t, busy.replace(day=19)) == 136_500  # a Saturday
    assert ai_usage.cost(cfg.ai, Tokens(output=1), busy) == 2  # rounded up, never free


@pytest.mark.parametrize(("since", "now", "start", "end"), [
    ("2026-01-31", "2026-02-27", "2026-01-31", "2026-02-28"),
    ("2026-01-31", "2026-02-28", "2026-02-28", "2026-03-31"),  # back to the 31st after a short month
    ("2026-12-15", "2026-12-15", "2026-12-15", "2027-01-15"),
    ("2026-12-15", "2027-12-14", "2027-11-15", "2027-12-15"),  # a yearly plan has months too
    ("2028-02-29", "2029-03-01", "2029-02-28", "2029-03-29"),
])  # fmt: skip
def test_the_plans_months(since, now, start, end):
    day = lambda s: datetime.fromisoformat(s).replace(tzinfo=UTC)
    assert ai_usage.month_of(day(since), day(now)) == (day(start), day(end))


def test_a_month_runs_out_and_starts_again(conn):
    since = datetime(2026, 11, 20, 8, tzinfo=UTC)
    u = user(conn, plan="premium", since=since)
    spend(conn, u, 370)
    a = ai_usage.allowance(conn, LIMITS, u, NOW).json()
    assert a == {"available": True, "source": "plan", "state": "ready", "usedPercent": 37, "resetsAt": "2026-12-20T08:00:00Z"}
    spend(conn, u, 629)
    assert ai_usage.allowance(conn, LIMITS, u, NOW).json()["usedPercent"] == 99  # 999 of 1000: not used up yet
    spend(conn, u, 20)  # the last request may go a little over
    assert ai_usage.allowance(conn, LIMITS, u, NOW).json()["usedPercent"] == 100
    assert refused(conn, u, datetime(2026, 12, 20, 7, 59, tzinfo=UTC)) == "month_used_up"
    later = datetime(2026, 12, 20, 8, tzinfo=UTC)
    assert ai_usage.allowance(conn, LIMITS, u, later).used == 0
    spend(conn, u, 1, later)


def test_a_trial_is_once(conn):
    u = user(conn)
    spend(conn, u, 100)
    assert refused(conn, u) == "trial_used_up"
    assert refused(conn, u, NOW + timedelta(days=400)) == "trial_used_up"
    # Its cost doesn't count against a plan bought later.
    u = user(conn, plan="premium", since=NOW)
    assert ai_usage.allowance(conn, LIMITS, u, NOW).used == 0


def test_all_trials_together_are_limited(conn):
    for i in range(5):
        spend(conn, user(conn, f"t{i}"), 100)
    fresh = user(conn, "fresh")
    assert refused(conn, fresh) == "ai_paused"
    paying = user(conn, "paying", "premium", NOW)
    spend(conn, paying, 1)  # paying learners carry on
    # Deleting the accounts doesn't give the money back.
    auth.delete_user(conn, user(conn, "t0")["id"])
    assert conn.execute("SELECT COUNT(*) FROM ai_requests").fetchone()[0] == 5
    assert refused(conn, fresh) == "ai_paused"
    spend(conn, fresh, 1, datetime(2027, 1, 1, tzinfo=UTC))


def test_a_day_is_limited_trials_first(conn):
    payers = [user(conn, f"p{i}", "premium", NOW) for i in range(4)]
    spend(conn, payers[0], 900)
    spend(conn, payers[1], 900)
    trial = user(conn, "trial")
    spend(conn, trial, 1)
    spend(conn, payers[2], 900)
    assert refused(conn, trial) == "ai_paused"
    spend(conn, payers[3], 900)
    assert refused(conn, payers[0]) == "ai_paused"
    tomorrow = NOW + timedelta(days=1)
    spend(conn, payers[0], 1, tomorrow)
    spend(conn, trial, 1, tomorrow)


def test_two_at_once_and_lost_ones(conn):
    u = user(conn, plan="premium", since=NOW)
    for _ in range(2):
        ai_usage.hold(conn, LIMITS, u, "why", 10, NOW)
    assert refused(conn, u) == "busy"
    ai_usage.hold(conn, LIMITS, u, "why", 10, NOW + timedelta(minutes=11))  # the first two were lost
    ai_usage.close_lost(conn)
    assert [tuple(r) for r in conn.execute("SELECT state, cost FROM ai_requests")] == [("failed", 10)] * 3


def test_a_running_answer_doesnt_use_up_the_allowance(conn):
    """Only 60 of the trial's 100 are spent: what a running answer may cost at most doesn't say "used up"."""
    u = user(conn)
    spend(conn, u, 60)
    first = ai_usage.hold(conn, LIMITS, u, "real-talk-lines", 50, NOW)
    a = ai_usage.allowance(conn, LIMITS, u, NOW)
    assert (a.state, a.used) == ("ready", 60)
    second = ai_usage.hold(conn, LIMITS, u, "explain", 50, NOW)
    assert ai_usage.today(conn, NOW) == 160  # the limits for everyone together do count it
    assert refused(conn, u) == "busy"
    ai_usage.settle(conn, first, Tokens(1, 0, 1), 20, True)
    ai_usage.settle(conn, second, Tokens(1, 0, 1), 20, True)
    assert refused(conn, u) == "trial_used_up"
    # One that was lost counts with all that was set aside.
    lost = user(conn, "lost")
    ai_usage.hold(conn, LIMITS, lost, "explain", 100, NOW)
    assert refused(conn, lost, NOW + timedelta(minutes=11)) == "trial_used_up"


def test_requests_at_the_same_moment_cannot_pass_the_limit(settings, conn):
    """Twenty accounts' requests at once, each setting aside a fifth of the day's limit: five get in."""
    limits = AILimits(month=1000, trial=1000, trials_month=9000, trials_day=1000, day=1000, credit=1)
    users = [user(conn, f"u{i}") for i in range(20)]

    def go(u):
        c = connect(settings.db_path)
        try:
            ai_usage.hold(c, limits, u, "why", 200, NOW)
            return "in"
        except APIError as e:
            return e.code
        finally:
            c.close()

    with ThreadPoolExecutor(20) as pool:
        got = list(pool.map(go, users))
    assert got.count("in") == 5 and got.count("ai_paused") == 15


def test_a_deleted_accounts_request_still_counts(conn):
    u = user(conn)
    h = ai_usage.hold(conn, LIMITS, u, "why", 50, NOW)
    auth.delete_user(conn, u["id"])
    ai_usage.settle(conn, h, Tokens(1, 0, 1), 30, True)
    assert ai_usage.today(conn, NOW) == 30


def test_the_owner_is_told_once(conn):
    u = user(conn, plan="premium", since=NOW)
    assert ai_usage.notices(conn, LIMITS, NOW) == []
    spend(conn, u, 1500)
    ((key, text),) = ai_usage.notices(conn, LIMITS, NOW)
    assert key == "half:2026-12-15" and "half" in text
    assert ai_usage.first_time(conn, key, NOW) and not ai_usage.first_time(conn, key, NOW)


def test_limits_come_from_the_environment(monkeypatch):
    monkeypatch.setenv("EKSIGO_AI_LIMITS", "month=1 trial=0.01 trials_month=5 trials_day=2 day=3 credit=4")
    assert load_settings().ai_limits == AILimits(1_000_000, 10_000, 5_000_000, 2_000_000, 3_000_000, 4_000_000)
    for wrong in ("month=1", "month=x trial=1 trials_month=1 trials_day=1 day=1 credit=1",
                  "month=0 trial=1 trials_month=1 trials_day=1 day=1 credit=1"):  # fmt: skip
        monkeypatch.setenv("EKSIGO_AI_LIMITS", wrong)
        assert load_settings().ai_limits is None  # off, and the rest of the server runs
