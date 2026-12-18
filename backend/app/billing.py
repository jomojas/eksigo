"""Paying for Eksigo AI with Stripe (DESIGN.md section 6): opening the payment page, managing the plan, and following
what Stripe says about each subscription.

Stripe is the truth. Whatever tells us that something may have changed (a webhook, the page after paying, a paid period
that is over), the subscription is read again from Stripe and stored as it is now, so events may come twice, late or in
the wrong order. With Managed Payments, Stripe (Onelink) is the seller: it handles tax, receipts and disputes.

`python -m app.admin billing-setup` makes the product, the prices, the portal and the webhook at Stripe and keeps their
IDs in <data>/stripe.json.
"""

import asyncio
import hashlib
import hmac
import itertools
import json
import logging
import os
import re
import sqlite3
import threading
import time
from collections.abc import Callable
from datetime import UTC, datetime, timedelta
from typing import Any, Literal
from urllib.parse import urlencode

import httpx

from app import ai_usage, auth
from app.ai_usage import iso, parse
from app.config import Config, Settings
from app.db import connect
from app.errors import APIError

log = logging.getLogger("api")

API = "https://api.stripe.com/v1"
VERSION = "2026-11-18.endive"  # the shape of Stripe's answers and events; the webhook is made with the same one
PRODUCT = "eksigo_ai"
TAX_CODE = "txcd_10105003"  # AI as a service, partly a downloaded app, personal use
EVENTS = ["checkout.session.completed", "customer.subscription.created", "customer.subscription.updated",
          "customer.subscription.deleted", "charge.refunded", "charge.dispute.closed"]  # fmt: skip

PAID = ("active", "trialing")
# Still a subscription, so no second one can be bought. past_due: a renewal wasn't paid; Stripe tries the card again.
RUNNING = (*PAID, "past_due", "unpaid", "paused")
ENDED = ("canceled", "incomplete_expired")

SIGNATURE_AGE_S = 300
LOOK_EVERY_S = 3600

Interval = Literal["month", "year"]


class StripeError(Exception):
    """Stripe said no, or nothing. Its code only: its message can hold what was sent."""

    def __init__(self, status: int, code: str = "", param: str = ""):
        super().__init__(f"{status} {code} {param}".strip())
        self.status, self.code, self.param = status, code, param


def flat(data: dict[str, Any] | list, prefix: str = "") -> list[tuple[str, str]]:
    """Stripe's form fields: {"a": {"b": [1]}} becomes a[b][0]=1."""
    out = []
    for k, v in data.items() if isinstance(data, dict) else enumerate(data):
        name = f"{prefix}[{k}]" if prefix else str(k)
        if isinstance(v, dict | list):
            out += flat(v, name)
        elif v is not None:
            out.append((name, {True: "true", False: "false"}.get(v, str(v)) if isinstance(v, bool) else str(v)))
    return out


class Stripe:
    """The few calls Eksigo needs."""

    def __init__(self, key: str, transport: httpx.BaseTransport | None = None):
        self.live = "_live_" in key
        self.client = httpx.Client(transport=transport, timeout=httpx.Timeout(20, connect=8),
                                   headers={"Authorization": f"Bearer {key}", "Stripe-Version": VERSION})  # fmt: skip

    def call(self, method: str, path: str, data: dict[str, Any] | None = None) -> dict[str, Any]:
        fields = flat(data or {})
        try:
            if method == "POST":
                r = self.client.post(f"{API}/{path}", content=urlencode(fields),
                                     headers={"Content-Type": "application/x-www-form-urlencoded"})  # fmt: skip
            else:
                r = self.client.request(method, f"{API}/{path}", params=fields)
            body = r.json()
        except (httpx.HTTPError, ValueError) as e:
            raise StripeError(0, type(e).__name__) from e
        if r.status_code >= 400:
            error = body.get("error") or {}
            raise StripeError(r.status_code, error.get("code") or error.get("type") or "", error.get("param") or "")
        return body


def signed(payload: bytes, header: str | None, secret: str, at: float) -> bool:
    """Whether Stripe sent this: a signature of the body and its time, not older than five minutes."""
    parts = [p.strip().partition("=")[::2] for p in (header or "").split(",")]
    sent = next((v for k, v in parts if k == "t"), "")
    if not secret or not re.fullmatch(r"[0-9]{1,12}", sent) or abs(at - int(sent)) > SIGNATURE_AGE_S:
        return False
    want = hmac.new(secret.encode(), sent.encode() + b"." + payload, hashlib.sha256).hexdigest()
    return any(hmac.compare_digest(want.encode(), v.encode()) for k, v in parts if k == "v1")


def _id(v: Any) -> str | None:
    """Stripe gives an object's ID, or the object itself when it was asked to."""
    return v.get("id") if isinstance(v, dict) else v


def _time(unix: int) -> str:
    return iso(datetime.fromtimestamp(unix, UTC))


class Billing:
    def __init__(self, cfg: Config, settings: Settings, transport: httpx.BaseTransport | None = None):
        self.cfg, self.settings, self.transport = cfg, settings, transport
        self.stripe = Stripe(settings.stripe_key, transport) if settings.stripe_key else None
        # One at a time: reading from Stripe and storing it must not be overtaken by a newer reading. This holds inside
        # one process, which is how the server runs (Dockerfile); with more, this must become a lock they share.
        self.lock = threading.RLock()
        self.looking: asyncio.Task | None = None

    # ---- what is set up

    @property
    def file(self):
        return self.settings.data_dir / "stripe.json"

    def setup(self) -> dict[str, Any] | None:
        """What `billing-setup` made, if it was for this key's mode (test or live)."""
        if self.stripe is None:
            return None
        try:
            made = json.loads(self.file.read_text())
            prices = [made["prices"][i] for i in ("month", "year")]
            whole = all(isinstance(p["amount"], int) and isinstance(p["currency"], str) and p["id"] for p in prices)
            whole = whole and isinstance(made["webhook_secret"], str) and made["portal"]
            return made if whole and made["live"] == self.stripe.live else None
        except (OSError, ValueError, KeyError, TypeError):
            return None

    def start(self) -> None:
        if self.stripe is None:
            return
        conn = connect(self.settings.db_path)
        try:
            self._forget_test_mode(conn)
        finally:
            conn.close()
        self.looking = asyncio.create_task(self._look())

    async def stop(self) -> None:
        if self.looking:
            self.looking.cancel()

    def _forget_test_mode(self, conn: sqlite3.Connection) -> None:
        """Once the real key is in place, what was bought with pretend money is worth nothing."""
        if self.stripe.live:
            with conn:
                conn.execute("UPDATE users SET plan = 'free' WHERE id IN (SELECT user_id FROM subscriptions "
                             "WHERE live = 0 AND subscription IS NOT NULL)")  # fmt: skip
                conn.execute("DELETE FROM subscriptions WHERE live = 0")
        elif conn.execute("SELECT 1 FROM subscriptions WHERE live = 1").fetchone():
            log.error("billing is off: real subscriptions, but a test key")
            self.stripe = None

    # ---- for the app

    def may_buy(self, conn: sqlite3.Connection, user_id: int | None) -> bool:
        """With a test key anyone could "pay" with a pretend card, so only testers can."""
        if self.setup() is None or not self.settings.ai_ready or not ai_usage.may_use(conn, self.cfg.ai, user_id):
            return False
        if self.stripe.live:
            return True
        row = conn.execute("SELECT tester FROM ai_accounts WHERE user_id = ?", (user_id,)).fetchone()
        return row is not None and bool(row["tester"])

    def status(self, conn: sqlite3.Connection, user_id: int | None) -> dict[str, Any]:
        """Part of GET /v1/ai: the prices when a plan can be bought, and the plan when there is one."""
        prices = None
        if self.may_buy(conn, user_id):
            p = self.setup()["prices"]
            prices = {"currency": p["month"]["currency"], "month": p["month"]["amount"], "year": p["year"]["amount"]}
        row = self._row(conn, user_id)
        plan = None
        if row and row["status"] in RUNNING and not ai_usage.lapsed(conn, user_id, datetime.now(UTC)):
            plan = {"interval": row["interval"], "until": row["paid_until"], "renews": bool(row["renews"]),
                    "paid": row["status"] in PAID}  # fmt: skip
        return {"prices": prices, "plan": plan}

    def checkout(self, conn: sqlite3.Connection, user: sqlite3.Row, interval: Interval) -> str:
        """The address of a payment page. Only one is open per account, so nobody can pay twice."""
        if not self.may_buy(conn, user["id"]):
            raise APIError(403, "billing_off", "Eksigo AI can't be bought yet")
        with self.lock, self._errors("checkout"):
            if self._close_checkout(conn, user["id"]):
                raise APIError(409, "payment_pending", "The payment is still on its way. Eksigo AI switches on when it arrives")
            row = self._row(conn, user["id"])
            if row and row["status"] in RUNNING:
                self._sync(conn, row["subscription"])
                row = self._row(conn, user["id"])
            plan = conn.execute("SELECT plan FROM users WHERE id = ?", (user["id"],)).fetchone()["plan"]
            if plan == "premium" or (row and row["status"] in RUNNING):
                raise APIError(409, "already_subscribed", "This account already has a plan")
            back = f"{self.settings.public_base_url}/v1/billing/done"
            page = {
                "mode": "subscription",
                "line_items": [{"price": self.setup()["prices"][interval]["id"], "quantity": 1}],
                "managed_payments": {"enabled": True},
                "client_reference_id": str(user["id"]),
                "subscription_data": {"metadata": {"user_id": str(user["id"])}},
                "success_url": back + "?session_id={CHECKOUT_SESSION_ID}",
                "cancel_url": back + "?cancelled=1",
                "customer": row and row["customer"],
            }
            try:
                made = self.stripe.call("POST", "checkout/sessions", page)
            except StripeError as e:
                if e.param != "customer":
                    raise
                made = self.stripe.call("POST", "checkout/sessions", page | {"customer": None})  # they had Stripe delete it
            self._save(conn, user["id"], checkout=made["id"])
            return made["url"]

    def portal(self, conn: sqlite3.Connection, user: sqlite3.Row) -> str:
        """Where the learner cancels, changes the card or switches between monthly and yearly."""
        row, made = self._row(conn, user["id"]), self.setup()
        if made is None or not row or not row["customer"]:
            raise APIError(404, "no_plan", "This account has no plan to manage")
        with self._errors("portal"):
            return self.stripe.call("POST", "billing_portal/sessions", {
                "customer": row["customer"], "configuration": made["portal"],
                "return_url": f"{self.settings.public_base_url}/v1/billing/done?managed=1"})["url"]  # fmt: skip

    def paid(self, conn: sqlite3.Connection, session_id: str) -> bool:
        """The browser came back from the payment page. Stripe is asked, whatever the address says."""
        if self.stripe is None or not re.fullmatch(r"cs_[A-Za-z0-9_]{10,200}", session_id):
            return False
        # Asked before taking the lock: anyone can open this address, and a made-up page mustn't hold up the others.
        with self._errors("done"):
            session = self.stripe.call("GET", f"checkout/sessions/{session_id}")
        if session.get("status") != "complete":
            return False
        with self.lock, self._errors("done"):
            return self._finished(conn, session)

    def delete_account(self, conn: sqlite3.Connection, user_id: int) -> None:
        """Ends the plan and closes an open payment page first: nobody pays for an account that is gone. When Stripe
        can't be reached, the account stays and the learner is told."""
        with self.lock, self._errors("deletion"):
            row = self._row(conn, user_id)
            if self.stripe is None and row and (row["checkout"] or row["status"] in RUNNING):
                raise StripeError(0, "no_key")
            if self.stripe is not None:
                pending = self._close_checkout(conn, user_id)
                if pending:
                    # Told first, as in `_sync`. Money that is on its way can still arrive.
                    self._tell_owner(f"An account was deleted before its first payment arrived. It is being cancelled; check {pending} in Stripe.")
                    self._cancel(pending)
                row = self._row(conn, user_id)
                if row and row["subscription"] and row["status"] not in ENDED:
                    self._cancel(row["subscription"])
            auth.delete_user(conn, user_id)

    # ---- for Stripe

    def webhook(self, conn: sqlite3.Connection, payload: bytes, signature: str | None) -> None:
        made = self.setup()
        if made is None or not signed(payload, signature, made["webhook_secret"], time.time()):
            raise APIError(400, "bad_signature", "Not signed by Stripe")
        event = json.loads(payload)
        # When Stripe can't be read now, the answer is an error, and it sends the event again later.
        with self._errors(event["type"]):
            self._take(conn, event)

    def _take(self, conn: sqlite3.Connection, event: dict[str, Any]) -> None:
        if event.get("livemode") != self.stripe.live:
            return
        kind, thing = event["type"], event["data"]["object"]
        with self.lock:
            if kind == "checkout.session.completed":
                self._finished(conn, thing)
            elif kind.startswith("customer.subscription."):
                self._sync(conn, thing["id"])
            elif kind == "charge.refunded" and thing.get("refunded"):  # all of it, not a part
                self._money_back(conn, thing)
            elif kind == "charge.dispute.closed" and thing.get("status") == "lost":
                self._money_back(conn, self.stripe.call("GET", f"charges/{_id(thing['charge'])}"))

    def _money_back(self, conn: sqlite3.Connection, charge: dict[str, Any]) -> None:
        """The payment for the current period was given back: the plan ends at once. An older payment changes nothing.
        Which plan it paid for is asked at Stripe: this can arrive before we know of the plan."""
        intent = _id(charge.get("payment_intent"))
        if not intent:
            return
        paid = self.stripe.call("GET", "invoice_payments", {
            "payment": {"type": "payment_intent", "payment_intent": intent}, "expand": ["data.invoice"]})["data"]  # fmt: skip
        for invoice in (p["invoice"] for p in paid):
            subscription = _id(((invoice.get("parent") or {}).get("subscription_details") or {}).get("subscription"))
            if not subscription:
                continue
            sub = self.stripe.call("GET", f"subscriptions/{subscription}")
            if (sub.get("metadata") or {}).get("user_id") and _id(sub.get("latest_invoice")) == invoice["id"]:
                if sub["status"] not in ENDED:
                    self._cancel(subscription)
                self._sync(conn, subscription)

    # ---- keeping up with Stripe

    def _finished(self, conn: sqlite3.Connection, session: dict[str, Any]) -> bool:
        """Whether this payment page was paid; then its plan starts. With some ways to pay, the money comes days after the
        page is done: until then the page stays noted, so no second one can be paid."""
        if session.get("status") != "complete" or self._sync(conn, _id(session.get("subscription"))) == "incomplete":
            return False
        with conn:
            conn.execute("UPDATE subscriptions SET checkout = NULL WHERE checkout = ?", (session["id"],))
        return True

    def _sync(self, conn: sqlite3.Connection, subscription: str | None) -> str | None:
        """Reads the subscription as it is now, and gives or takes the plan. Returns its status at Stripe, if it's ours."""
        if not subscription:
            return None
        try:
            sub = self.stripe.call("GET", f"subscriptions/{subscription}")
        except StripeError as e:
            self._is_gone(e)
            sub = None  # Stripe deletes it when the learner asks Onelink to delete their data
        row = conn.execute("SELECT * FROM subscriptions WHERE subscription = ?", (subscription,)).fetchone()
        if sub is None:
            if row:
                self._save(conn, row["user_id"], status="canceled", renews=0, customer=None, plan="free")
            return None
        user = (sub.get("metadata") or {}).get("user_id") or ""
        if not user.isdigit():
            return None  # not one of ours
        if sub["status"] == "incomplete":
            return sub["status"]  # its first payment isn't through yet
        user_id, status = int(user), sub["status"]
        if conn.execute("SELECT 1 FROM users WHERE id = ?", (user_id,)).fetchone() is None:
            if status not in ENDED:
                # Told first: were cancelling to fail halfway, the next try might find nothing left to tell.
                self._tell_owner(f"A plan was bought for a deleted account. It is being cancelled; refund {subscription} in Stripe.")
                self._cancel(subscription)
            return status
        mine = self._row(conn, user_id)
        if mine and mine["subscription"] not in (None, subscription) and (mine["status"] in RUNNING or status in ENDED):
            if status in RUNNING:  # can't happen through the app, which keeps one payment page open
                self._tell_owner(f"An account paid for a second plan. It is being cancelled; refund {subscription} in Stripe.")
                self._cancel(subscription)
            return status
        item = sub["items"]["data"][0]
        self._save(
            conn, user_id, customer=_id(sub["customer"]), subscription=subscription, status=status,
            interval=item["price"]["recurring"]["interval"], paid_until=_time(item["current_period_end"]),
            renews=int(status in PAID and not sub.get("cancel_at_period_end") and not sub.get("cancel_at")),
            plan="premium" if status in PAID else "free", paid_since=_time(sub["billing_cycle_anchor"]),
        )  # fmt: skip
        return status

    def _save(self, conn: sqlite3.Connection, user_id: int, plan: str | None = None, paid_since: str | None = None,
              **values: Any) -> None:  # fmt: skip
        with conn:
            conn.execute("INSERT OR IGNORE INTO subscriptions (user_id, live) VALUES (?, ?)", (user_id, int(self.stripe.live)))
            conn.execute(f"UPDATE subscriptions SET {', '.join(f'{k} = ?' for k in values)} WHERE user_id = ?",
                         (*values.values(), user_id))  # fmt: skip
            if plan:
                ai_usage.account(conn, user_id)
                conn.execute("UPDATE users SET plan = ? WHERE id = ?", (plan, user_id))
                conn.execute("UPDATE ai_accounts SET paid_since = ? WHERE user_id = ?",
                             (paid_since if plan == "premium" else None, user_id))  # fmt: skip

    def _row(self, conn: sqlite3.Connection, user_id: int | None) -> sqlite3.Row | None:
        return conn.execute("SELECT * FROM subscriptions WHERE user_id = ?", (user_id,)).fetchone()

    def _cancel(self, subscription: str) -> None:
        try:
            self.stripe.call("DELETE", f"subscriptions/{subscription}")
        except StripeError as e:
            self._is_gone(e)

    def _is_gone(self, e: StripeError) -> None:
        """Raises unless Stripe no longer has it. With another Stripe account's key everything seems gone, and goes on
        being charged; then our own price can't be found either."""
        made = self.setup()
        if e.status != 404 or made is None:
            raise e
        self.stripe.call("GET", f"prices/{made['prices']['month']['id']}")

    def _close_checkout(self, conn: sqlite3.Connection, user_id: int) -> str | None:
        """The payment page opened last: closed if it's still open; if it was paid, the plan starts. When its money is
        still on the way, the page stays noted and its subscription is returned."""
        row = self._row(conn, user_id)
        if not row or not row["checkout"]:
            return None
        path = f"checkout/sessions/{row['checkout']}"
        session = self.stripe.call("GET", path)
        if session.get("status") == "open":
            try:
                session = self.stripe.call("POST", f"{path}/expire")
            except StripeError as e:
                if e.status == 0:
                    raise
                session = self.stripe.call("GET", path)  # paid a moment ago
        if session.get("status") == "open":
            raise StripeError(409, "still_open")
        if not self._finished(conn, session):
            if session.get("status") == "complete":
                return _id(session["subscription"])
            self._save(conn, user_id, checkout=None)
        return None

    async def _look(self) -> None:
        """Every hour: what a lost webhook would have told us. Once a day every plan is read again."""
        for hour in itertools.count():
            try:
                await asyncio.to_thread(self.catch_up, hour % 24 == 0)
            except Exception as e:  # noqa: BLE001 (tried again in an hour)
                log.warning("billing: catching up: %s", type(e).__name__)
            await asyncio.sleep(LOOK_EVERY_S)

    def catch_up(self, every_plan: bool = False) -> None:
        conn = connect(self.settings.db_path)
        try:
            try:
                for event in self._undelivered():
                    self._try(self._take, conn, event)
            except StripeError as e:
                log.warning("billing: lost events: %s", e)
            late = iso(datetime.now(UTC) - timedelta(minutes=10))
            for row in conn.execute("SELECT user_id FROM subscriptions WHERE checkout IS NOT NULL OR status IN "
                                    "('past_due', 'unpaid', 'paused') OR ((? OR paid_until < ?) AND status IN ('active', 'trialing'))",
                                    (every_plan, late)).fetchall():  # fmt: skip
                self._try(self._look_at, conn, row["user_id"])
        finally:
            conn.close()

    def _try(self, do: Callable[..., None], *args: Any) -> None:
        """One that fails doesn't keep the others waiting."""
        try:
            do(*args)
        except StripeError as e:
            log.warning("billing: catching up: %s", e)

    def _undelivered(self) -> list[dict[str, Any]]:
        """The events that never reached us, oldest first. Stripe keeps them for 30 days. Taking one twice changes nothing."""
        if self.setup() is None:
            return []
        ask = {"delivery_success": False, "types": EVENTS, "limit": 100, "created": {"gte": int(time.time()) - 29 * 86400}}
        out, more = [], True
        while more:
            page = self.stripe.call("GET", "events", ask)
            out += page["data"]
            more = page.get("has_more") and page["data"]
            if more:
                ask["starting_after"] = page["data"][-1]["id"]
        return out[::-1]

    def _look_at(self, conn: sqlite3.Connection, user_id: int) -> None:
        with self.lock:
            row = self._row(conn, user_id)  # read again: a new payment page may have been opened meanwhile
            if row and row["checkout"]:
                if self.stripe.call("GET", f"checkout/sessions/{row['checkout']}").get("status") != "open":
                    self._close_checkout(conn, user_id)
            elif row and row["status"] in RUNNING:
                self._sync(conn, row["subscription"])

    # ---- telling

    def _errors(self, doing: str) -> "_Errors":
        return _Errors(doing)

    def _tell_owner(self, text: str) -> None:
        log.error("billing: %s", text)
        if self.settings.alert_webhook:
            try:
                with httpx.Client(transport=self.transport, timeout=10) as client:
                    client.post(self.settings.alert_webhook, json={"content": text}).raise_for_status()
            except httpx.HTTPError as e:
                log.warning("telling the owner: %s", type(e).__name__)

    # ---- making it at Stripe (python -m app.admin billing-setup)

    def make(self, month: int, year: int, currency: str, say: Callable[[str], None]) -> None:
        """Makes what is missing at Stripe, and changes the prices when they are different. Safe to run again. Who already
        has a plan keeps the price they bought."""
        call, old = self.stripe.call, self.setup() or {}
        site, base = "https://eksigo.com", self.settings.public_base_url
        product = {"name": "Eksigo AI", "tax_code": TAX_CODE,
                   "description": "AI for learning English with Eksigo: explanations, episode reviews, Speak and Real Talk."}  # fmt: skip
        try:
            call("POST", f"products/{PRODUCT}", product)
        except StripeError as e:
            if e.status != 404:
                raise
            call("POST", "products", product | {"id": PRODUCT})
            say("made the product")
        prices = {}
        for interval, amount in (("month", month), ("year", year)):
            key = f"eksigo_ai_{interval}"
            found = call("GET", "prices", {"lookup_keys": [key], "active": True})["data"]
            price = found[0] if found else None
            if not price or (price["unit_amount"], price["currency"], price["tax_behavior"]) != (amount, currency, "inclusive"):
                price = call("POST", "prices", {
                    "product": PRODUCT, "unit_amount": amount, "currency": currency, "tax_behavior": "inclusive",  # the app says so
                    "recurring": {"interval": interval}, "lookup_key": key, "transfer_lookup_key": True})  # fmt: skip
                say(f"made the price: {amount / 100:.2f} {currency} a {interval}")
            prices[interval] = {"id": price["id"], "amount": amount, "currency": currency}
        portal = {
            "business_profile": {"privacy_policy_url": f"{site}/privacy.html", "terms_of_service_url": f"{site}/terms.html"},
            "features": {
                "subscription_cancel": {"enabled": True, "mode": "at_period_end"},
                "payment_method_update": {"enabled": True},
                "invoice_history": {"enabled": True},
                "subscription_update": {
                    "enabled": True, "default_allowed_updates": ["price"], "proration_behavior": "always_invoice",
                    "products": [{"product": PRODUCT, "prices": [prices["month"]["id"], prices["year"]["id"]]}],
                    # From yearly to monthly: when the paid year is over, so nothing has to be paid back.
                    "schedule_at_period_end": {"conditions": [{"type": "shortening_interval"}]},
                },
            },
        }  # fmt: skip
        portal_id = old.get("portal")
        made = call("POST", f"billing_portal/configurations/{portal_id}" if portal_id else "billing_portal/configurations", portal)
        # The secret is given only when the webhook is made, so one we have no secret for is made again.
        url = f"{base}/v1/billing/webhook"
        hook, secret = old.get("webhook"), old.get("webhook_secret")
        there = [h["id"] for h in call("GET", "webhook_endpoints", {"limit": 100})["data"] if h["url"] == url]
        for h in there:
            if h != hook:
                call("DELETE", f"webhook_endpoints/{h}")
        if hook in there:
            call("POST", f"webhook_endpoints/{hook}", {"enabled_events": EVENTS})
        else:
            h = call("POST", "webhook_endpoints", {"url": url, "enabled_events": EVENTS, "api_version": VERSION})
            hook, secret = h["id"], h["secret"]
            say("made the webhook")
        out = {"live": self.stripe.live, "prices": prices, "portal": made["id"], "webhook": hook, "webhook_secret": secret}
        new = self.file.with_suffix(".new")
        with open(os.open(new, os.O_WRONLY | os.O_CREAT | os.O_TRUNC, 0o600), "w") as f:
            json.dump(out, f)
        new.replace(self.file)
        say(f"ready, in {'LIVE mode: real money' if self.stripe.live else 'test mode: pretend money'}")


class _Errors:
    """Stripe's refusals as one error for the app; the reason goes to the log."""

    def __init__(self, doing: str):
        self.doing = doing

    def __enter__(self):
        return self

    def __exit__(self, kind, e, _):
        if isinstance(e, StripeError):
            log.warning("billing %s: Stripe: %s", self.doing, e)
            raise APIError(502, "billing_failed", "The payment service didn't answer. Try again in a moment") from e
        return False
