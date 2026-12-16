"""Operator commands, run on the VPS from /opt/eab:

    docker compose exec api python -m app.admin users
    docker compose exec api python -m app.admin plan <user_id> free|premium
    docker compose exec api python -m app.admin ai
    docker compose exec api python -m app.admin ai-tester <user_id> on|off
    docker compose exec api python -m app.admin billing-setup --month 4 --year 30 [--currency usd] [--tax exclusive|inclusive]
    docker compose exec api python -m app.admin backup [--keep 14]
"""

import argparse
import sqlite3
import sys
from datetime import UTC, datetime

from app import ai_usage, billing
from app.config import Settings, get_config, get_settings
from app.db import now_iso, open_db


def cmd_users(args, conn: sqlite3.Connection, settings: Settings) -> int:
    for r in conn.execute("SELECT u.*, (SELECT COUNT(*) FROM sessions s WHERE s.user_id = u.id) AS sessions "
                          "FROM users u ORDER BY u.id"):  # fmt: skip
        via = "apple" if r["apple_sub"] else "google" if r["google_sub"] else "dev"
        print(f"#{r['id']}  {r['plan']:<7}  {via:<6}  {r['name'] or '-'}  {r['email'] or '-'}  "
              f"since {r['created_at'][:10]}  {r['sessions']} session(s)")  # fmt: skip
    return 0


def cmd_plan(args, conn: sqlite3.Connection, settings: Settings) -> int:
    """Give an account the plan by hand, without paying. Its months count from the day it's turned on. Not for an account
    that pays: its plan follows Stripe."""
    if conn.execute("SELECT 1 FROM subscriptions WHERE user_id = ? AND status NOT IN ('canceled', 'incomplete_expired')",
                    (args.user_id,)).fetchone():  # fmt: skip
        print(f"#{args.user_id} pays through Stripe: change the plan there", file=sys.stderr)
        return 1
    with conn:
        changed = conn.execute("UPDATE users SET plan = ? WHERE id = ?", (args.plan, args.user_id)).rowcount
        if changed:
            ai_usage.account(conn, args.user_id)
            if args.plan == "premium":
                conn.execute("UPDATE ai_accounts SET paid_since = COALESCE(paid_since, ?) WHERE user_id = ?",
                             (now_iso(), args.user_id))  # fmt: skip
            else:
                conn.execute("UPDATE ai_accounts SET paid_since = NULL WHERE user_id = ?", (args.user_id,))
    if not changed:
        print(f"no user #{args.user_id}", file=sys.stderr)
        return 1
    print(f"#{args.user_id} is now {args.plan}")
    return 0


def cmd_ai_tester(args, conn: sqlite3.Connection, settings: Settings) -> int:
    """Let an account use Eksigo AI while config.yaml says `access: testers`."""
    if conn.execute("SELECT 1 FROM users WHERE id = ?", (args.user_id,)).fetchone() is None:
        print(f"no user #{args.user_id}", file=sys.stderr)
        return 1
    with conn:
        ai_usage.account(conn, args.user_id)
        conn.execute("UPDATE ai_accounts SET tester = ? WHERE user_id = ?", (int(args.on == "on"), args.user_id))
    print(f"#{args.user_id}: Eksigo AI tester {args.on}")
    return 0


def cmd_ai(args, conn: sqlite3.Connection, settings: Settings) -> int:
    """What Eksigo AI cost: the last days for everyone, and this month by feature."""
    money = lambda micros: f"${micros / 1_000_000:.4f}"
    for r in conn.execute("SELECT * FROM ai_days ORDER BY day DESC, paid_by LIMIT 28"):
        print(f"{r['day']}  {r['paid_by']:<5}  {r['requests']:>5} requests  {money(r['cost'])}")
    for r in conn.execute("SELECT feature, COUNT(*) AS n, SUM(cost) AS cost, MAX(cost) AS most, SUM(state = 'failed') AS failed "
                          "FROM ai_requests WHERE at >= ? GROUP BY feature ORDER BY cost DESC",
                          (f"{datetime.now(UTC):%Y-%m}-01",)):  # fmt: skip
        print(f"{r['feature']:<18}  {r['n']:>5} requests, {r['failed']} failed  {money(r['cost'])}, at most {money(r['most'])}")
    return 0


def cmd_billing_setup(args, conn: sqlite3.Connection, settings: Settings) -> int:
    """Make the product, the prices, the portal and the webhook at Stripe, for the key in EKSIGO_STRIPE_KEY. Run it again
    after changing the key (test to live) or the prices."""
    if not settings.stripe_key:
        print("EKSIGO_STRIPE_KEY isn't set", file=sys.stderr)
        return 1
    try:
        billing.Billing(get_config(), settings).make(round(args.month * 100), round(args.year * 100), args.currency, args.tax, print)
    except billing.StripeError as e:
        print(f"Stripe refused: {e}", file=sys.stderr)
        return 1
    return 0


def cmd_backup(args, conn: sqlite3.Connection, settings: Settings) -> int:
    """Consistent copy of the database (safe while the API is running). Run nightly from cron on the VPS."""
    backups = settings.data_dir / "backups"
    backups.mkdir(parents=True, exist_ok=True)
    dest = backups / f"app-{datetime.now(UTC):%Y%m%d-%H%M%S}.db"
    with sqlite3.connect(dest) as out:
        conn.backup(out)
    for old in sorted(backups.glob("app-*.db"))[: -args.keep]:
        old.unlink()
    print(dest)
    return 0


def main(argv: list[str] | None = None, settings: Settings | None = None) -> int:
    parser = argparse.ArgumentParser(prog="python -m app.admin")
    sub = parser.add_subparsers(required=True)
    sub.add_parser("users", help="list accounts").set_defaults(func=cmd_users)
    p = sub.add_parser("plan", help="set an account's plan")
    p.add_argument("user_id", type=int)
    p.add_argument("plan", choices=["free", "premium"])
    p.set_defaults(func=cmd_plan)
    sub.add_parser("ai", help="what Eksigo AI cost").set_defaults(func=cmd_ai)
    p = sub.add_parser("ai-tester", help="let an account try Eksigo AI")
    p.add_argument("user_id", type=int)
    p.add_argument("on", choices=["on", "off"])
    p.set_defaults(func=cmd_ai_tester)
    p = sub.add_parser("billing-setup", help="make the prices, the portal and the webhook at Stripe")
    p.add_argument("--month", type=float, required=True, help="the monthly price, such as 4")
    p.add_argument("--year", type=float, required=True)
    p.add_argument("--currency", choices=["usd", "eur", "gbp"], default="usd")
    p.add_argument("--tax", choices=["exclusive", "inclusive"], default="exclusive", help="is tax added to the price, or part of it")
    p.set_defaults(func=cmd_billing_setup)
    p = sub.add_parser("backup", help="back up the database to <data>/backups")
    p.add_argument("--keep", type=int, default=14)
    p.set_defaults(func=cmd_backup)
    args = parser.parse_args(argv)

    settings = settings or get_settings()
    conn = open_db(settings.db_path)
    try:
        return args.func(args, conn, settings)
    finally:
        conn.close()


if __name__ == "__main__":
    sys.exit(main())
