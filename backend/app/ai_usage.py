"""What Eksigo AI costs and who may still use it (DESIGN.md section 6).

Each request first sets aside the most it can cost, in the same transaction that checks the limits, so requests at the
same moment can't slip past the limits for everyone together. Afterwards the real cost replaces it. An account's own
allowance counts only what was really spent: what a running answer may cost at most is far more than it mostly does, and
would say "used up" too soon (Real Talk asks while the learner asks something else). So an account can go over by its
last requests, `AT_ONCE` at most. Amounts are whole millionths of a dollar, which
is also what one token costs at a price of one dollar per million.
"""

import calendar
import math
import secrets
import sqlite3
from dataclasses import dataclass
from datetime import UTC, datetime, timedelta
from typing import Any

from app.config import AIConfig, AILimits
from app.errors import APIError

AT_ONCE = 2  # requests one account can run at the same time
# A request still open after this long was lost (the server stopped): it no longer counts as running, its cost stays.
LOST_AFTER = timedelta(minutes=10)


def iso(t: datetime) -> str:
    return t.astimezone(UTC).strftime("%Y-%m-%dT%H:%M:%SZ")


def parse(text: str) -> datetime:
    return datetime.fromisoformat(text.replace("Z", "+00:00"))


# ---------------------------------------------------------------- money


@dataclass(frozen=True)
class Tokens:
    input: int = 0
    cached: int = 0  # part of input
    output: int = 0


def cost(cfg: AIConfig, tokens: Tokens, at: datetime) -> int:
    at = at.astimezone(UTC)
    busy = at.weekday() < 5 and any(a <= at.hour < b for a, b in cfg.peak_hours)
    p = cfg.price
    full = (tokens.input - tokens.cached) * p.input + tokens.cached * p.cached + tokens.output * p.output
    return math.ceil(full * (1.0 if busy else cfg.off_peak))


def guess_tokens(text: str) -> int:
    """On the high side: English is about 4 bytes a token, Chinese and Japanese about 5."""
    return len(text.encode()) // 3 + 1


# ---------------------------------------------------------------- the paid plan's months


def add_months(start: datetime, months: int) -> datetime:
    """The same day `months` later; the 29th to 31st become the last day of a shorter month."""
    years, month = divmod(start.month - 1 + months, 12)
    year, month = start.year + years, month + 1
    return start.replace(year=year, month=month, day=min(start.day, calendar.monthrange(year, month)[1]))


def month_of(since: datetime, now: datetime) -> tuple[datetime, datetime]:
    """The plan's month `now` is in: its start and the next one's."""
    n = max(0, (now.year - since.year) * 12 + now.month - since.month)
    if n and add_months(since, n) > now:
        n -= 1
    return add_months(since, n), add_months(since, n + 1)


# ---------------------------------------------------------------- one account's allowance


@dataclass(frozen=True)
class Allowance:
    paid_by: str  # plan or trial
    state: str  # ready, used_up or paused
    used: int
    limit: int
    resets_at: datetime | None  # a trial doesn't come back

    def json(self) -> dict[str, Any]:
        # 100 only when it's really used up, and never 0 once something was used.
        percent = 100 if self.used >= self.limit else min(99, math.ceil(100 * self.used / self.limit))
        return {"available": True, "source": self.paid_by, "state": self.state, "usedPercent": percent,
                "resetsAt": iso(self.resets_at) if self.resets_at else None}  # fmt: skip


def account(conn: sqlite3.Connection, user_id: int) -> sqlite3.Row:
    find = "SELECT * FROM ai_accounts WHERE user_id = ?"
    row = conn.execute(find, (user_id,)).fetchone()
    if row is None:
        conn.execute("INSERT OR IGNORE INTO ai_accounts (user_id, ref) VALUES (?, ?)", (user_id, secrets.token_hex(16)))
        row = conn.execute(find, (user_id,)).fetchone()
    return row


def may_use(conn: sqlite3.Connection, cfg: AIConfig, user_id: int) -> bool:
    if cfg.access == "testers":
        row = conn.execute("SELECT tester FROM ai_accounts WHERE user_id = ?", (user_id,)).fetchone()
        return row is not None and bool(row["tester"])
    return cfg.access == "everyone"


def _total(conn: sqlite3.Connection, days: str, paid_by: str = "%") -> int:
    return conn.execute("SELECT COALESCE(SUM(cost), 0) FROM ai_days WHERE day LIKE ? AND paid_by LIKE ?",
                        (days, paid_by)).fetchone()[0]  # fmt: skip


def today(conn: sqlite3.Connection, now: datetime) -> int:
    return _total(conn, f"{now:%Y-%m-%d}")


def trials_paused(conn: sqlite3.Connection, limits: AILimits, now: datetime) -> bool:
    return _total(conn, f"{now:%Y-%m}-%", "trial") >= limits.trials_month or today(conn, now) >= limits.trials_day


RENEWAL_GRACE = timedelta(days=7)  # for hearing from Stripe that a renewal was paid


def lapsed(conn: sqlite3.Connection, user_id: int, now: datetime) -> bool:
    """A bought plan whose paid time is over, though Stripe hasn't said so: it can't be reached."""
    row = conn.execute("SELECT paid_until, renews FROM subscriptions WHERE user_id = ? AND status IN ('active', 'trialing')",
                       (user_id,)).fetchone()  # fmt: skip
    return row is not None and parse(row["paid_until"]) + (RENEWAL_GRACE if row["renews"] else timedelta()) < now


def allowance(conn: sqlite3.Connection, limits: AILimits, user: sqlite3.Row, now: datetime) -> Allowance:
    spent = ("SELECT COALESCE(SUM(cost), 0) FROM ai_requests WHERE user_id = ? AND paid_by = ? AND at >= ? "
             "AND (state != 'open' OR at <= ?)")  # fmt: skip
    lost = iso(now - LOST_AFTER)
    if user["plan"] == "premium" and not lapsed(conn, user["id"], now):
        row = conn.execute("SELECT paid_since FROM ai_accounts WHERE user_id = ?", (user["id"],)).fetchone()
        start, end = month_of(parse((row and row["paid_since"]) or user["created_at"]), now)
        used = conn.execute(spent, (user["id"], "plan", iso(start), lost)).fetchone()[0]
        paid_by, limit, paused = "plan", limits.month, False
    else:
        used, end = conn.execute(spent, (user["id"], "trial", "", lost)).fetchone()[0], None
        paid_by, limit, paused = "trial", limits.trial, trials_paused(conn, limits, now)
    paused = paused or today(conn, now) >= limits.day
    return Allowance(paid_by, "used_up" if used >= limit else "paused" if paused else "ready", used, limit, end)


# ---------------------------------------------------------------- one request


@dataclass(frozen=True)
class Hold:
    """What was set aside for a request that is running."""

    id: int
    user_id: int
    ref: str
    paid_by: str
    cost: int
    at: datetime


def hold(conn: sqlite3.Connection, limits: AILimits, user: sqlite3.Row, feature: str, most: int, now: datetime) -> Hold:
    """Checks every limit and sets `most` aside, or raises what the learner should be told."""
    with conn:
        conn.execute("BEGIN IMMEDIATE")  # one at a time: no other request can read the totals in between
        ref = account(conn, user["id"])["ref"]
        a = allowance(conn, limits, user, now)
        if a.state == "used_up":
            if a.paid_by == "trial":
                raise APIError(402, "trial_used_up", "The free AI trial is used up")
            raise APIError(402, "month_used_up", f"This month's AI is used up until {iso(a.resets_at)}")
        if a.state == "paused":
            raise APIError(503, "ai_paused", "Eksigo AI is paused. Try again later")
        running = conn.execute("SELECT COUNT(*) FROM ai_requests WHERE user_id = ? AND state = 'open' AND at > ?",
                               (user["id"], iso(now - LOST_AFTER))).fetchone()[0]  # fmt: skip
        if running >= AT_ONCE:
            raise APIError(429, "busy", "Wait for the last answers to finish")
        id_ = conn.execute("INSERT INTO ai_requests (user_id, at, feature, paid_by, state, cost) "
                           "VALUES (?, ?, ?, ?, 'open', ?)", (user["id"], iso(now), feature, a.paid_by, most)).lastrowid  # fmt: skip
        conn.execute("INSERT INTO ai_days (day, paid_by, cost, requests) VALUES (?, ?, ?, 1) ON CONFLICT (day, paid_by) "
                     "DO UPDATE SET cost = cost + excluded.cost, requests = requests + 1",
                     (f"{now:%Y-%m-%d}", a.paid_by, most))  # fmt: skip
    return Hold(id_, user["id"], ref, a.paid_by, most, now)


def settle(conn: sqlite3.Connection, h: Hold, tokens: Tokens, real: int, ok: bool) -> None:
    """Replaces what was set aside with what the request really cost."""
    with conn:
        # No row when the account was deleted meanwhile; the day's total is corrected all the same.
        conn.execute("UPDATE ai_requests SET state = ?, input_tokens = ?, cached_tokens = ?, output_tokens = ?, cost = ? "
                     "WHERE id = ?", ("done" if ok else "failed", tokens.input, tokens.cached, tokens.output, real, h.id))  # fmt: skip
        conn.execute("UPDATE ai_days SET cost = cost + ? WHERE day = ? AND paid_by = ?",
                     (real - h.cost, f"{h.at:%Y-%m-%d}", h.paid_by))  # fmt: skip


def close_lost(conn: sqlite3.Connection) -> None:
    """When the server starts, nothing is running: requests it was stopped in keep the cost set aside for them."""
    with conn:
        conn.execute("UPDATE ai_requests SET state = 'failed' WHERE state = 'open'")


# ---------------------------------------------------------------- telling the owner


def dollars(micros: int) -> str:
    return f"${micros / 1_000_000:.2f}"


def notices(conn: sqlite3.Connection, limits: AILimits, now: datetime) -> list[tuple[str, str]]:
    """What the owner should know now: a key, so each is said once, and the message. Numbers only."""
    out = []
    day, month = f"{now:%Y-%m-%d}", f"{now:%Y-%m}"
    spent, trials = today(conn, now), _total(conn, f"{month}-%", "trial")
    if trials >= limits.trials_month:
        out.append((f"trials:{month}", f"Free trials are paused until next month: they cost {dollars(trials)} in {month}."))
    if spent >= limits.day:
        out.append((f"day:{day}", f"Eksigo AI is paused for everyone until tomorrow (UTC): {dollars(spent)} today."))
    elif spent >= limits.trials_day:
        out.append((f"trials:{day}", f"Free trials are paused until tomorrow (UTC): {dollars(spent)} today."))
    elif spent * 2 >= limits.day:
        out.append((f"half:{day}", f"Eksigo AI has used half of today's limit: {dollars(spent)} of {dollars(limits.day)}."))
    return out


def first_time(conn: sqlite3.Connection, key: str, now: datetime) -> bool:
    with conn:
        return conn.execute("INSERT OR IGNORE INTO ai_notices (key, at) VALUES (?, ?)", (key, iso(now))).rowcount == 1


def forget_notice(conn: sqlite3.Connection, key: str) -> None:
    with conn:
        conn.execute("DELETE FROM ai_notices WHERE key = ?", (key,))
