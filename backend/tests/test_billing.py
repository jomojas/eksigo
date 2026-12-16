"""Paying for Eksigo AI (app/billing.py), with a stand-in for Stripe. Prices and limits here are made up."""

import hashlib
import hmac
import json
import time
from dataclasses import replace
from urllib.parse import parse_qsl

import httpx
import pytest
from fastapi.testclient import TestClient

from app import admin, billing
from app.config import AILimits
from app.db import connect
from app.main import create_app
from tests.conftest import sign_in

LIMITS = AILimits(month=100_000, trial=22_000, trials_month=500_000, trials_day=800_000, day=1_000_000, credit=5_000_000)
DAY = 86400


class Stripe:
    """Stripe as far as Eksigo uses it: payment pages, subscriptions and refunds."""

    def __init__(self):
        self.down = False
        self.pages, self.subs, self.asked, self.told, self.gone_customers = {}, {}, [], [], set()
        self.hooks, self.made = {}, []
        self.lost, self.wrong_account = [], False  # events that never arrived; a key of another Stripe account

    def __call__(self, r: httpx.Request) -> httpx.Response:
        if r.url.host == "discord.test":
            assert "authorization" not in r.headers, "Stripe's key must never go to Discord"
            self.told.append(json.loads(r.content)["content"])
            return httpx.Response(204)
        if self.down:
            raise httpx.ConnectError("down")
        assert r.headers["authorization"].startswith("Bearer sk_")
        path, form = r.url.path.removeprefix("/v1/"), dict(parse_qsl(r.content.decode()))
        self.asked.append((r.method, path, form))
        return self.answer(r.method, path, form, dict(r.url.params.multi_items()))

    def no(self, status, code, param=""):
        return httpx.Response(status, json={"error": {"type": "invalid_request_error", "code": code, "param": param, "message": "private"}})

    def ok(self, body):
        return httpx.Response(200, json=body)

    def answer(self, method, path, form, query):
        kind, _, rest = path.partition("/")
        if self.wrong_account:
            return self.no(404, "resource_missing")
        if path == "events":
            assert query["delivery_success"] == "false" and query["types[0]"] == "checkout.session.completed"
            new = self.lost[::-1]  # newest first, two a page
            at = next((i + 1 for i, e in enumerate(new) if e["id"] == query.get("starting_after")), 0)
            return self.ok({"data": new[at : at + 2], "has_more": len(new) > at + 2})
        if path == "invoice_payments":
            assert query["payment[type]"] == "payment_intent" and query["expand[0]"] == "data.invoice"
            id_ = query["payment[payment_intent]"].removeprefix("pi_")
            return self.ok({"data": [{"invoice": {"id": f"in_{id_}", "parent": {"subscription_details": {"subscription": id_.removesuffix("_old")}}}}]})
        if path == "checkout/sessions":
            if form.get("customer") in self.gone_customers:
                return self.no(400, "resource_missing", "customer")
            id_ = f"cs_test_{len(self.pages):012d}"
            self.pages[id_] = {"id": id_, "status": "open", "subscription": None, "form": form, "url": f"https://checkout.test/{id_}"}
            return self.ok(self.pages[id_])
        if path.startswith("checkout/sessions/"):
            id_, _, what = path.removeprefix("checkout/sessions/").partition("/")
            page = self.pages.get(id_)
            if not page:
                return self.no(404, "resource_missing")
            if what == "expire":
                if page["status"] != "open":
                    return self.no(400, "not_open")
                page["status"] = "expired"
            return self.ok(page)
        if kind == "subscriptions":
            sub = self.subs.get(rest)
            if not sub:
                return self.no(404, "resource_missing")
            if method == "DELETE":
                sub["status"] = "canceled"
            return self.ok(sub)
        if path == "billing_portal/sessions":
            return self.ok({"url": "https://portal.test/x"})
        if kind == "products":
            return self.ok({"id": "eksigo_ai"}) if rest and self.made else (self.no(404, "resource_missing") if rest else self.ok({"id": "eksigo_ai"}))
        if kind == "prices" and rest:
            return self.ok({"id": rest})
        if path == "prices" and method == "GET":
            key = query["lookup_keys[0]"]
            return self.ok({"data": [p for p in self.made if p["lookup_key"] == key][-1:]})
        if path == "prices":
            p = {"id": f"price_{len(self.made)}", "unit_amount": int(form["unit_amount"]), "currency": form["currency"],
                 "tax_behavior": form["tax_behavior"], "lookup_key": form["lookup_key"]}  # fmt: skip
            self.made.append(p)
            return self.ok(p)
        if kind == "billing_portal":
            return self.ok({"id": "bpc_1"})
        if path == "webhook_endpoints" and method == "GET":
            return self.ok({"data": list(self.hooks.values())})
        if path == "webhook_endpoints":
            h = {"id": f"we_{len(self.hooks)}", "url": form["url"]}
            self.hooks[h["id"]] = h
            return self.ok(h | {"secret": "whsec_test"})
        if kind == "webhook_endpoints":
            return self.ok(self.hooks.pop(rest) if method == "DELETE" else self.hooks[rest])
        raise AssertionError(path)

    # what happens at Stripe, by the learner or by time

    def pay(self, page_id=None, interval="month", days=30, **more):
        page = self.pages[page_id or list(self.pages)[-1]]
        id_ = f"sub_{len(self.subs)}"
        now = int(time.time())
        self.subs[id_] = {
            "id": id_, "status": "active", "customer": "cus_1", "metadata": {"user_id": page["form"]["subscription_data[metadata][user_id]"]},
            "billing_cycle_anchor": now, "cancel_at_period_end": False, "cancel_at": None,
            "items": {"data": [{"current_period_end": now + days * DAY, "price": {"recurring": {"interval": interval}}}]},
            "latest_invoice": f"in_{id_}",
        } | more  # fmt: skip
        page.update(status="complete", subscription=id_)
        return id_


@pytest.fixture
def stripe():
    return Stripe()


@pytest.fixture
def on(settings):
    s = replace(settings, ai_key="sk-ai", ai_limits=LIMITS, stripe_key="sk_test_1", alert_webhook="https://discord.test/hook")
    s.data_dir.mkdir(parents=True, exist_ok=True)
    write_setup(s, live=False)
    return s


def write_setup(s, live):
    prices = {"month": {"id": "price_m", "amount": 400, "currency": "usd"}, "year": {"id": "price_y", "amount": 3000, "currency": "usd"}}
    (s.data_dir / "stripe.json").write_text(json.dumps({"live": live, "prices": prices, "portal": "bpc_1", "webhook": "we_1", "webhook_secret": "whsec_test"}))


@pytest.fixture
def client(on, cfg, stripe):
    with TestClient(create_app(on, cfg, stripe_transport=httpx.MockTransport(stripe))) as c:
        yield c


@pytest.fixture
def learner(client, on):
    headers = sign_in(on)
    assert admin.main(["ai-tester", "1", "on"], on) == 0
    return headers


def buy(client, headers, interval="month"):
    return client.post("/v1/billing/checkout", json={"interval": interval}, headers=headers)


def tell(client, kind, thing, live=False, secret="whsec_test", at=None):
    body = json.dumps({"type": kind, "livemode": live, "data": {"object": thing}})
    t = int(at or time.time())
    mark = hmac.new(secret.encode(), f"{t}.{body}".encode(), hashlib.sha256).hexdigest()
    return client.post("/v1/billing/webhook", content=body, headers={"Stripe-Signature": f"t={t},v1={mark}"})


def ai(client, headers):
    return client.get("/v1/ai", headers=headers).json()


def rows(on, sql):
    c = connect(on.db_path)
    try:
        return [tuple(r) for r in c.execute(sql)]
    finally:
        c.close()


# ---------------------------------------------------------------- buying


def test_buying_during_the_free_trial_starts_the_plan(client, learner, stripe):
    before = ai(client, learner)
    assert (before["source"], before["plan"], before["prices"]) == ("trial", None, {"currency": "usd", "month": 400, "year": 3000})
    r = buy(client, learner, "year")
    assert r.json()["url"].startswith("https://checkout.test/")
    form = stripe.pages["cs_test_000000000000"]["form"]
    assert form["line_items[0][price]"] == "price_y" and form["managed_payments[enabled]"] == "true" and form["mode"] == "subscription"
    assert not any("mail" in k or "name" in k for k in form), "nothing personal goes to Stripe from us"
    assert ai(client, learner)["plan"] is None, "opening the page isn't paying"
    sub = stripe.pay(interval="year", days=365)
    assert tell(client, "checkout.session.completed", stripe.pages["cs_test_000000000000"]).status_code == 200
    now = ai(client, learner)
    assert (now["source"], now["state"], now["usedPercent"]) == ("plan", "ready", 0)
    assert (now["plan"]["interval"], now["plan"]["renews"], now["plan"]["paid"]) == ("year", True, True)
    assert client.get("/v1/me", headers=learner).json()["plan"] == "premium" and sub


def test_the_page_after_paying_starts_the_plan_without_a_webhook(client, learner, stripe):
    buy(client, learner)
    done = "/v1/billing/done?session_id=cs_test_000000000000"
    assert "Almost there" in client.get(done).text
    assert ai(client, learner)["source"] == "trial"
    stripe.pay()
    assert "is yours" in client.get(done).text
    assert ai(client, learner)["source"] == "plan"
    for bad in ("cs_../../subscriptions/sub_0", "", "cs_test_999999999999"):
        assert "Almost there" in client.get("/v1/billing/done", params={"session_id": bad}).text


def test_nobody_pays_twice(client, learner, stripe):
    buy(client, learner)
    buy(client, learner, "year")
    first, second = stripe.pages.values()
    assert (first["status"], second["status"]) == ("expired", "open"), "only the newest page can be paid"
    stripe.pay()  # and no webhook yet
    r = buy(client, learner)
    assert (r.status_code, r.json()["error"]["code"]) == (409, "already_subscribed")
    assert ai(client, learner)["source"] == "plan", "found out on the way"
    assert buy(client, learner).status_code == 409 and len(stripe.pages) == 2


def test_a_second_plan_is_cancelled_and_the_owner_told(client, learner, stripe):
    buy(client, learner)
    first, second = stripe.pay(), stripe.pay()
    tell(client, "customer.subscription.created", {"id": first})
    tell(client, "customer.subscription.created", {"id": second})
    assert (stripe.subs[first]["status"], stripe.subs[second]["status"]) == ("active", "canceled")
    assert len(stripe.told) == 1 and second in stripe.told[0]
    tell(client, "customer.subscription.deleted", {"id": second})
    assert ai(client, learner)["source"] == "plan"


def test_a_first_payment_that_isnt_through_changes_nothing(client, on, learner, stripe):
    buy(client, learner)
    sub = stripe.pay(status="incomplete")
    tell(client, "customer.subscription.created", {"id": sub})
    assert ai(client, learner)["plan"] is None
    assert rows(on, "SELECT checkout, subscription FROM subscriptions") == [("cs_test_000000000000", None)], "the page is still open"
    stripe.subs[sub]["status"] = "active"
    tell(client, "customer.subscription.updated", {"id": sub})
    assert ai(client, learner)["source"] == "plan"


def test_money_still_on_its_way_isnt_asked_for_twice(client, on, cfg, learner, stripe):
    buy(client, learner)
    sub = stripe.pay(status="incomplete")
    page = list(stripe.pages.values())[0]
    tell(client, "checkout.session.completed", page)
    assert "Almost there" in client.get("/v1/billing/done", params={"session_id": page["id"]}).text
    again = buy(client, learner)
    assert (again.status_code, again.json()["error"]["code"], len(stripe.pages)) == (409, "payment_pending", 1)
    b = billing.Billing(cfg, on, httpx.MockTransport(stripe))
    b.catch_up()
    assert rows(on, "SELECT checkout, subscription FROM subscriptions") == [(page["id"], None)]
    stripe.subs[sub]["status"] = "active"
    b.catch_up()
    assert ai(client, learner)["source"] == "plan"
    assert rows(on, "SELECT checkout, subscription FROM subscriptions") == [(None, sub)]


def test_a_first_payment_that_never_comes_can_be_tried_again(client, learner, stripe):
    buy(client, learner)
    sub = stripe.pay(status="incomplete")
    stripe.subs[sub]["status"] = "incomplete_expired"
    assert buy(client, learner).status_code == 200


def test_deleting_the_account_while_the_money_is_on_its_way(client, learner, stripe):
    buy(client, learner)
    sub = stripe.pay(status="incomplete")
    assert client.delete("/v1/me", headers=learner).status_code == 204
    assert stripe.subs[sub]["status"] == "canceled" and len(stripe.told) == 1


# ---------------------------------------------------------------- the plan's life


def paying(client, learner, stripe, **more):
    buy(client, learner)
    sub = stripe.pay(**more)
    tell(client, "customer.subscription.created", {"id": sub})
    assert ai(client, learner)["source"] == "plan"
    return sub


def test_cancelling_keeps_the_ai_until_the_paid_time_ends(client, learner, stripe):
    sub = paying(client, learner, stripe)
    stripe.subs[sub]["cancel_at"] = int(time.time()) + 30 * DAY
    tell(client, "customer.subscription.updated", {"id": sub})
    now = ai(client, learner)
    assert (now["source"], now["plan"]["renews"]) == ("plan", False)
    stripe.subs[sub]["status"] = "canceled"
    tell(client, "customer.subscription.deleted", {"id": sub})
    now = ai(client, learner)
    assert (now["source"], now["plan"]) == ("trial", None)
    assert buy(client, learner).status_code == 200, "and they can come back"
    assert list(stripe.pages.values())[-1]["form"]["customer"] == "cus_1"


def test_a_renewal_that_isnt_paid_stops_the_ai_until_it_is(client, learner, stripe):
    sub = paying(client, learner, stripe)
    stripe.subs[sub]["status"] = "past_due"
    tell(client, "customer.subscription.updated", {"id": sub})
    now = ai(client, learner)
    assert (now["source"], now["plan"]["paid"], now["plan"]["renews"]) == ("trial", False, False)
    assert buy(client, learner).status_code == 409, "the card is changed in the portal, not paid a second time"
    assert client.post("/v1/billing/portal", headers=learner).json() == {"url": "https://portal.test/x"}
    stripe.subs[sub]["status"] = "active"
    tell(client, "customer.subscription.updated", {"id": sub})
    assert ai(client, learner)["source"] == "plan"


def test_events_in_the_wrong_order_end_with_the_truth(client, learner, stripe):
    sub = paying(client, learner, stripe)
    stripe.subs[sub]["status"] = "canceled"
    tell(client, "customer.subscription.deleted", {"id": sub})
    tell(client, "customer.subscription.updated", {"id": sub, "status": "active"})  # old, arrives last
    assert ai(client, learner)["source"] == "trial"


def test_an_old_plans_events_dont_touch_the_new_one(client, learner, stripe):
    old = paying(client, learner, stripe)
    stripe.subs[old]["status"] = "canceled"
    tell(client, "customer.subscription.deleted", {"id": old})
    new = paying(client, learner, stripe)
    tell(client, "customer.subscription.deleted", {"id": old})
    assert ai(client, learner)["source"] == "plan" and stripe.subs[new]["status"] == "active"


@pytest.mark.parametrize("kind", ["charge.refunded", "charge.dispute.closed"])
def test_money_given_back_ends_the_plan_at_once(client, learner, stripe, kind):
    sub = paying(client, learner, stripe)
    charge = {"id": "ch_1", "customer": "cus_1", "refunded": True, "payment_intent": f"pi_{sub}"}
    real = stripe.answer
    stripe.answer = lambda m, p, f, q: stripe.ok(charge) if p == "charges/ch_1" else real(m, p, f, q)
    if kind == "charge.refunded":
        tell(client, kind, charge | {"refunded": False})
        assert ai(client, learner)["source"] == "plan", "a part of it"
        tell(client, kind, charge | {"payment_intent": f"pi_{sub}_old"})
        assert ai(client, learner)["source"] == "plan", "an older payment"
        tell(client, kind, charge)
    else:
        tell(client, kind, {"charge": "ch_1", "status": "won"})
        assert ai(client, learner)["source"] == "plan"
        tell(client, kind, {"charge": "ch_1", "status": "lost"})
    assert stripe.subs[sub]["status"] == "canceled" and ai(client, learner)["source"] == "trial"


def test_money_given_back_before_we_know_of_the_plan(client, learner, stripe):
    buy(client, learner)
    sub = stripe.pay()
    tell(client, "charge.refunded", {"id": "ch_1", "customer": "cus_1", "refunded": True, "payment_intent": f"pi_{sub}"})
    tell(client, "customer.subscription.created", {"id": sub})
    assert stripe.subs[sub]["status"] == "canceled" and ai(client, learner)["source"] == "trial"


def test_the_ai_ends_with_the_paid_time_even_when_stripe_is_silent(client, on, learner, stripe):
    sub = paying(client, learner, stripe)
    stripe.subs[sub]["cancel_at_period_end"] = True
    tell(client, "customer.subscription.updated", {"id": sub})
    stripe.down = True

    def ended(days):
        c = connect(on.db_path)
        with c:
            c.execute("UPDATE subscriptions SET paid_until = ?", (billing.iso(billing.datetime.now(billing.UTC) - billing.timedelta(days=days)),))
        c.close()
        return ai(client, learner)["source"]

    assert ended(0.01) == "trial"
    stripe.down = False
    stripe.subs[sub]["cancel_at_period_end"] = False
    tell(client, "customer.subscription.updated", {"id": sub})
    assert (ended(1), ended(8)) == ("plan", "trial"), "who pays again has a week for it to be heard"


def test_events_that_never_arrived_are_read_later(client, on, cfg, learner, stripe):
    b = billing.Billing(cfg, on, httpx.MockTransport(stripe))
    sub = paying(client, learner, stripe, interval="year", days=365)
    lost = lambda kind, thing: {"id": f"evt_{len(stripe.lost)}", "type": kind, "livemode": False, "data": {"object": thing}}
    stripe.lost = [{"id": f"evt_x{i}", "type": "customer.subscription.updated", "livemode": False, "data": {"object": {"id": "sub_x"}}} for i in range(4)]
    stripe.lost.append(lost("charge.refunded", {"refunded": True, "payment_intent": f"pi_{sub}"}))
    b.catch_up()
    assert stripe.subs[sub]["status"] == "canceled" and ai(client, learner)["source"] == "trial"


def test_a_payment_that_went_through_after_all_is_noticed(client, on, cfg, learner, stripe):
    sub = paying(client, learner, stripe, interval="year", days=365)
    stripe.subs[sub]["status"] = "past_due"
    tell(client, "customer.subscription.updated", {"id": sub})
    stripe.subs[sub]["status"] = "active"
    billing.Billing(cfg, on, httpx.MockTransport(stripe)).catch_up()
    assert ai(client, learner)["source"] == "plan"


def test_once_a_day_every_plan_is_read_again(client, on, cfg, learner, stripe):
    b = billing.Billing(cfg, on, httpx.MockTransport(stripe))
    sub = paying(client, learner, stripe, interval="year", days=365)
    b.catch_up()  # the paid page is done with
    stripe.subs[sub]["status"] = "canceled"
    b.catch_up()
    assert ai(client, learner)["source"] == "plan"
    b.catch_up(every_plan=True)
    assert ai(client, learner)["source"] == "trial"


def test_an_open_page_keeps_the_account_while_billing_is_off(client, on, cfg, learner, stripe):
    buy(client, learner)
    with TestClient(create_app(replace(on, stripe_key=""), cfg, stripe_transport=httpx.MockTransport(stripe))) as c:
        assert c.delete("/v1/me", headers=learner).status_code == 502
    assert client.delete("/v1/me", headers=learner).status_code == 204


def test_catching_up_leaves_an_open_page_alone(client, on, cfg, learner, stripe):
    b = billing.Billing(cfg, on, httpx.MockTransport(stripe))
    buy(client, learner)
    list(stripe.pages.values())[0]["status"] = "expired"
    real, once = stripe.answer, []

    def meanwhile(m, p, f, q):
        if p == "events" and not once:  # the learner opens a new page while it's running
            once.append(buy(client, learner))
        return real(m, p, f, q)

    stripe.answer = meanwhile
    b.catch_up()
    assert [p["status"] for p in stripe.pages.values()] == ["expired", "open"]


def test_another_stripe_accounts_key_ends_nothing(client, learner, stripe):
    sub = paying(client, learner, stripe)
    stripe.wrong_account = True
    assert tell(client, "customer.subscription.updated", {"id": sub}).status_code == 502
    assert client.delete("/v1/me", headers=learner).status_code == 502
    assert ai(client, learner)["source"] == "plan"


def test_the_owner_is_told_even_when_cancelling_fails_halfway(client, learner, stripe):
    buy(client, learner)
    first, second = stripe.pay(), stripe.pay()
    tell(client, "customer.subscription.created", {"id": first})
    real = stripe.answer

    def halfway(m, p, f, q):
        r = real(m, p, f, q)
        if m == "DELETE":
            raise httpx.ReadTimeout("no answer")
        return r

    stripe.answer = halfway
    assert tell(client, "customer.subscription.created", {"id": second}).status_code == 502
    stripe.answer = real
    assert tell(client, "customer.subscription.created", {"id": second}).status_code == 200
    assert stripe.subs[second]["status"] == "canceled" and len(stripe.told) == 1


@pytest.mark.parametrize("text", ["[]", "{}", "no", '{"live": false, "prices": {}}', '{"live": false, "portal": "b", "webhook_secret": "w", "prices": null}',
    '{"live": false, "portal": "b", "webhook_secret": "w", "prices": {"month": {"id": "m"}, "year": {"id": "y"}}}'])
def test_a_broken_setup_only_stops_selling(client, on, learner, text):
    (on.data_dir / "stripe.json").write_text(text)
    assert ai(client, learner)["prices"] is None
    assert buy(client, learner).status_code == 403 and tell(client, "x", {}).status_code == 400


def test_lost_webhooks_are_made_up_for(client, on, cfg, learner, stripe):
    b = billing.Billing(cfg, on, httpx.MockTransport(stripe))
    buy(client, learner)
    b.catch_up()
    assert ai(client, learner)["source"] == "trial"
    sub = stripe.pay(days=-1)
    b.catch_up()
    assert ai(client, learner)["source"] == "plan"
    stripe.subs[sub]["status"] = "canceled"
    b.catch_up()
    assert ai(client, learner)["source"] == "trial"
    stripe.asked.clear()
    b.catch_up()
    assert [a[1] for a in stripe.asked] == ["events"], "nothing else left to ask"


# ---------------------------------------------------------------- deleting the account


def test_deleting_the_account_cancels_first(client, on, learner, stripe):
    sub = paying(client, learner, stripe)
    stripe.down = True
    assert client.delete("/v1/me", headers=learner).status_code == 502
    assert client.get("/v1/me", headers=learner).status_code == 200, "not deleted while it would still be charged"
    stripe.down = False
    assert client.delete("/v1/me", headers=learner).status_code == 204
    assert stripe.subs[sub]["status"] == "canceled" and rows(on, "SELECT * FROM subscriptions") == []


def test_deleting_the_account_closes_an_open_payment_page(client, learner, stripe):
    buy(client, learner)
    assert client.delete("/v1/me", headers=learner).status_code == 204
    assert list(stripe.pages.values())[0]["status"] == "expired"


def test_deleting_right_after_paying_cancels_too(client, learner, stripe):
    buy(client, learner)
    sub = stripe.pay()
    assert client.delete("/v1/me", headers=learner).status_code == 204
    assert stripe.subs[sub]["status"] == "canceled"


def test_a_plan_for_a_deleted_account_is_cancelled(client, learner, stripe):
    buy(client, learner)
    page = list(stripe.pages)[0]
    client.delete("/v1/me", headers=learner)
    sub = stripe.pay(page)
    assert tell(client, "customer.subscription.created", {"id": sub}).status_code == 200
    assert stripe.subs[sub]["status"] == "canceled" and len(stripe.told) == 1


def test_deleting_without_billing_needs_no_stripe(client, learner, stripe):
    stripe.down = True
    assert client.delete("/v1/me", headers=learner).status_code == 204


# ---------------------------------------------------------------- who may


def test_only_stripe_is_believed(client, on, learner, stripe):
    buy(client, learner)
    sub = stripe.pay()
    thing = {"id": sub}
    assert tell(client, "customer.subscription.created", thing, secret="whsec_other").status_code == 400
    assert tell(client, "customer.subscription.created", thing, at=time.time() - 600).status_code == 400
    assert client.post("/v1/billing/webhook", content="{}").status_code == 400
    assert tell(client, "customer.subscription.created", thing, live=True).status_code == 200  # of the other mode: ignored
    assert ai(client, learner)["source"] == "trial"
    stripe.down = True
    assert tell(client, "customer.subscription.created", thing).status_code == 502, "so that Stripe sends it again"


def test_someone_elses_subscription_is_ignored(client, on, learner, stripe):
    buy(client, learner)
    sub = stripe.pay(metadata={})
    assert tell(client, "customer.subscription.created", {"id": sub}).status_code == 200
    assert ai(client, learner)["source"] == "trial" and stripe.subs[sub]["status"] == "active"


def test_who_can_buy(client, on, cfg, stripe, learner):
    other = sign_in(on, "other")
    assert buy(client, other).status_code == 403
    assert buy(client, {}).status_code == 401
    assert client.post("/v1/billing/checkout", json={"interval": "week"}, headers=learner).status_code == 400
    assert client.post("/v1/billing/portal", headers=learner).status_code == 404
    # Open to everyone, but with a test key: a pretend card must not buy a real plan.
    everyone = cfg.model_copy(update={"ai": cfg.ai.model_copy(update={"access": "everyone"})})
    with TestClient(create_app(on, everyone, stripe_transport=httpx.MockTransport(stripe))) as c:
        assert ai(c, other)["prices"] is None and buy(c, other).status_code == 403
        assert ai(c, learner)["prices"]
    live = replace(on, stripe_key="sk_live_1")
    write_setup(live, live=True)
    with TestClient(create_app(live, everyone, stripe_transport=httpx.MockTransport(stripe))) as c:
        assert buy(c, other).status_code == 200
        assert c.get("/v1/ai").json()["prices"]["month"] == 400
    with TestClient(create_app(replace(live, stripe_key=""), everyone, stripe_transport=httpx.MockTransport(stripe))) as c:
        assert ai(c, other)["prices"] is None and buy(c, other).status_code == 403


def test_a_plan_given_by_hand_isnt_sold_again(client, on, learner):
    assert admin.main(["plan", "1", "premium"], on) == 0
    assert ai(client, learner)["plan"] is None
    assert buy(client, learner).status_code == 409


def test_an_account_that_pays_isnt_changed_by_hand(client, on, learner, stripe):
    paying(client, learner, stripe)
    assert admin.main(["plan", "1", "free"], on) == 1
    assert ai(client, learner)["source"] == "plan"


def test_going_live_forgets_the_pretend_plans(client, on, cfg, learner, stripe):
    paying(client, learner, stripe)
    live = replace(on, stripe_key="sk_live_1")
    write_setup(live, live=True)
    with TestClient(create_app(live, cfg, stripe_transport=httpx.MockTransport(stripe))) as c:
        assert (ai(c, learner)["source"], ai(c, learner)["plan"]) == ("trial", None)
        buy(c, learner)
        sub = stripe.pay()
        tell(c, "customer.subscription.created", {"id": sub}, live=True)
        assert ai(c, learner)["source"] == "plan"
    # A test key by mistake must not throw real plans away.
    with TestClient(create_app(on, cfg, stripe_transport=httpx.MockTransport(stripe))) as c:
        assert ai(c, learner)["source"] == "plan" and ai(c, learner)["prices"] is None
        assert c.delete("/v1/me", headers=learner).status_code == 502


def test_a_customer_deleted_at_stripe_can_buy_again(client, learner, stripe):
    sub = paying(client, learner, stripe)
    del stripe.subs[sub]
    tell(client, "customer.subscription.deleted", {"id": sub})
    assert ai(client, learner)["source"] == "trial"
    paying(client, learner, stripe)
    stripe.subs[list(stripe.subs)[-1]]["status"] = "canceled"
    tell(client, "customer.subscription.deleted", {"id": list(stripe.subs)[-1]})
    stripe.gone_customers.add("cus_1")
    assert buy(client, learner).status_code == 200


def test_nothing_private_in_the_log(client, learner, stripe, caplog):
    stripe.answer = lambda *_: stripe.no(400, "odd")
    assert buy(client, learner).status_code == 502
    assert "odd" in caplog.text and "private" not in caplog.text and "sk_test" not in caplog.text


# ---------------------------------------------------------------- setting it up


def test_setup_makes_what_is_missing_once(on, cfg, stripe):
    (on.data_dir / "stripe.json").unlink()
    b, said = billing.Billing(cfg, on, httpx.MockTransport(stripe)), []
    b.make(400, 3000, "usd", said.append)
    first = b.setup()
    assert first["prices"]["year"] == {"id": "price_1", "amount": 3000, "currency": "usd"} and first["webhook_secret"] == "whsec_test"
    assert {p["tax_behavior"] for p in stripe.made} == {"inclusive"}, "the app says that tax is included"
    assert (on.data_dir / "stripe.json").stat().st_mode & 0o777 == 0o600
    assert not any("whsec" in s for s in said) and "test mode" in said[-1]
    b.make(400, 3000, "usd", said.append)
    assert b.setup() == first and len(stripe.made) == 2 and len(stripe.hooks) == 1
    b.make(500, 3000, "usd", said.append)
    assert b.setup()["prices"]["month"]["amount"] == 500 and len(stripe.made) == 3
    # The file was lost: the webhook is made again, because its secret is given only once.
    (on.data_dir / "stripe.json").unlink()
    b.make(500, 3000, "usd", said.append)
    assert len(stripe.hooks) == 1 and len(stripe.made) == 3


def test_form_fields():
    assert billing.flat({"a": {"b": [{"c": True}]}, "n": None, "i": 3}) == [("a[b][0][c]", "true"), ("i", "3")]
