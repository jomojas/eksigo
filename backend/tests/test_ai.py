"""Eksigo AI's requests (app/ai.py), with a stand-in for the AI company. All limits here are made up."""

import asyncio
import json
import logging
import time
from dataclasses import replace

import httpx
import pytest
from fastapi.testclient import TestClient

from app import admin, ai, ai_usage
from app.billing import Billing
from app.config import AILimits
from app.db import connect
from app.main import create_app
from tests.conftest import sign_in

LIMITS = AILimits(month=100_000, trial=22_000, trials_month=500_000, trials_day=800_000, day=1_000_000, credit=5_000_000)
SECRET = "my very private question"


def sse(*chunks, usage=None, finish="stop"):
    lines = [{"choices": [{"delta": {"reasoning_content": "hmm"}}], "usage": None}]
    lines += [{"choices": [{"delta": {"content": c}}], "usage": None} for c in chunks]
    if finish:
        lines.append({"choices": [{"delta": {"content": ""}, "finish_reason": finish}], "usage": usage})
    return "".join(f"data: {json.dumps(x)}\n\n" for x in lines) + ("data: [DONE]\n\n" if finish else "")


USAGE = {"prompt_tokens": 1000, "prompt_cache_hit_tokens": 400, "prompt_cache_miss_tokens": 600, "completion_tokens": 500}


class Company:
    """The AI company and Discord: remembers what they were sent."""

    def __init__(self):
        self.asked, self.keys, self.told = [], [], []
        self.answer = lambda: httpx.Response(200, text=sse("It means ", "to finish.", usage=USAGE))
        self.balance, self.currency = "20.00", "USD"

    def __call__(self, request: httpx.Request) -> httpx.Response:
        if request.url.host == "discord.test":
            self.told.append(json.loads(request.content)["content"])
            return httpx.Response(204)
        self.keys.append(request.headers["authorization"])
        if request.url.path == "/user/balance":
            return httpx.Response(200, json={"balance_infos": [{"currency": self.currency, "total_balance": self.balance}]})
        self.asked.append(json.loads(request.content))
        r = self.answer()
        if isinstance(r, Exception):
            raise r
        return r


@pytest.fixture
def company():
    return Company()


@pytest.fixture
def on(settings):
    return replace(settings, ai_key="sk-test", ai_limits=LIMITS, alert_webhook="https://discord.test/hook")


@pytest.fixture
def client(on, cfg, company):
    with TestClient(create_app(on, cfg, httpx.MockTransport(company))) as c:
        yield c


@pytest.fixture
def tester(client, on):
    headers = sign_in(on)
    assert admin.main(["ai-tester", "1", "on"], on) == 0
    return headers


def ask(client, headers, feature="explain", lang="zh", turns=None, **more):
    body = {"lang": lang, "turns": turns or [{"role": "user", "text": f"Sentence: {SECRET}\nSelected: private"}], **more}
    return client.post(f"/v1/ai/{feature}", json=body, headers=headers)


def events(r):
    return [json.loads(line[6:]) for line in r.text.splitlines() if line.startswith("data: ")]


def rows(on, sql="SELECT * FROM ai_requests"):
    c = connect(on.db_path)
    try:
        return [dict(r) for r in c.execute(sql)]
    finally:
        c.close()


def test_an_answer_is_streamed_and_counted(client, on, company, tester):
    assert client.get("/v1/ai", headers=tester).json() == {
        "available": True, "source": "trial", "state": "ready", "usedPercent": 0, "resetsAt": None,
        "prices": None, "plan": None}  # fmt: skip
    r = ask(client, tester)
    assert r.status_code == 200 and r.headers["content-type"].startswith("text/event-stream")
    *text, done = events(r)
    assert "".join(e["text"] for e in text) == "It means to finish."
    assert done["done"] and done["ai"]["usedPercent"] > 0
    (row,) = rows(on)
    assert (row["state"], row["input_tokens"], row["cached_tokens"], row["output_tokens"]) == ("done", 1000, 400, 500)
    assert row["cost"] in (783, 392)  # busy or off-peak, by when the test runs
    assert rows(on, "SELECT cost, requests FROM ai_days") == [{"cost": row["cost"], "requests": 1}]


def test_what_the_ai_company_gets(client, on, company, tester):
    ask(client, tester)
    (sent,) = company.asked
    assert company.keys[0] == "Bearer sk-test"
    assert sent["model"] == "deepseek-flash" and sent["max_tokens"] == 3000 and sent["reasoning_effort"] == "low"
    system, user = sent["messages"]
    assert "Simplified Chinese" in system["content"] and "only help with English" in system["content"]
    assert user == {"role": "user", "content": f"Sentence: {SECRET}\nSelected: private"}
    assert len(sent["user_id"]) == 32 and "tester" not in json.dumps(sent)
    # Only the features that answer in JSON are held to it.
    assert "response_format" not in sent
    ask(client, tester, "why", lang="ko")
    assert company.asked[1]["response_format"] == {"type": "json_object"}
    assert "notes) in Korean" in company.asked[1]["messages"][0]["content"]
    # Marking sentence by sentence is good enough without thinking, at a quarter of the cost.
    ask(client, tester, "real-talk-lines")
    assert company.asked[2]["thinking"] == {"type": "disabled"} and "reasoning_effort" not in company.asked[2]
    assert "thinking" not in company.asked[1]


def test_the_text_is_never_stored_or_logged(client, on, company, tester, caplog):
    caplog.set_level(logging.DEBUG)
    ask(client, tester)
    company.answer = lambda: httpx.Response(400, json={"error": {"message": f"bad: {SECRET}"}})
    ask(client, tester)
    company.answer = lambda: httpx.Response(200, text=f"data: {{broken {SECRET}")
    ask(client, tester)
    c = connect(on.db_path)
    stored = "\n".join(c.iterdump())
    c.close()
    assert "ai_requests" in stored
    for text in (caplog.text, stored):
        assert SECRET not in text and "to finish" not in text


def test_only_testers_until_it_opens(client, on, cfg, company, tester):
    cfg.ai.access = "testers"
    other = sign_in(on, "someone else")
    assert client.get("/v1/ai", headers=other).json() == {"available": False}
    r = ask(client, other)
    assert r.status_code == 403 and r.json()["error"]["code"] == "ai_off"
    assert client.get("/v1/ai").json() == {"available": False} and ask(client, {}).status_code == 401
    assert client.get("/v1/ai", headers={"Authorization": "Bearer ended"}).status_code == 401
    assert admin.main(["ai-tester", "1", "off"], on) == 0
    assert ask(client, tester).status_code == 403
    assert company.asked == []
    cfg.ai.access = "everyone"
    assert client.get("/v1/ai").json()["state"] == "sign_in"
    assert ask(client, other).status_code == 200
    cfg.ai.access = "off"
    assert ask(client, other).status_code == 403


@pytest.mark.parametrize("missing", [{"ai_key": ""}, {"ai_limits": None}])
def test_off_without_a_key_or_limits(on, cfg, company, missing):
    half = replace(on, **missing)
    with TestClient(create_app(half, cfg, httpx.MockTransport(company))) as c:
        headers = sign_in(half)
        admin.main(["ai-tester", "1", "on"], half)
        assert c.get("/v1/ai", headers=headers).json() == {"available": False}
        assert ask(c, headers).status_code == 403


def test_bad_requests_cost_nothing(client, on, company, tester):
    u, a = {"role": "user", "text": "x"}, {"role": "assistant", "text": "y"}
    for feature, turns, status in (("nothing", [u], 404), ("why", [u, a, u], 400), ("explain", [u, a], 400), ("explain", [a], 400),
                                   ("explain", [u, u], 400), ("explain", [], 200), ("why", [{"role": "user", "text": "x" * 8001}], 413),
                                   ("explain", [{"role": "system", "text": "x"}], 400)):  # fmt: skip
        assert ask(client, tester, feature, turns=turns).status_code == status, (feature, turns)
    assert len(rows(on)) == 1  # the one that was fine (no turns given: the helper's own)


def test_refusals_cost_nothing_and_breaks_are_estimated(client, on, company, tester):
    company.answer = lambda: httpx.Response(503, text="busy")
    r = ask(client, tester)
    assert r.status_code == 502 and r.json()["error"]["code"] == "ai_failed"
    company.answer = lambda: httpx.ConnectError("no network")
    assert ask(client, tester).status_code == 502
    assert [r["cost"] for r in rows(on)] == [0, 0]
    # Cut off without a report of the cost.
    company.answer = lambda: httpx.Response(200, text=sse("It means", finish=None))
    last = events(ask(client, tester))[-1]
    assert last["error"]["code"] == "ai_failed" and last["ai"]["available"]
    assert rows(on)[-1]["state"] == "failed" and 0 < rows(on)[-1]["cost"] < 1000
    # Cut off by the length limit: what it cost was reported.
    company.answer = lambda: httpx.Response(200, text=sse("It means", usage=USAGE, finish="length"))
    assert "error" in events(ask(client, tester))[-1]
    assert rows(on)[-1]["output_tokens"] == 500


def test_used_up(client, on, company, tester):
    company.answer = lambda: httpx.Response(200, text=sse("ok", usage={"prompt_tokens": 0, "completion_tokens": 40_000}))
    assert events(ask(client, tester))[-1]["ai"]["state"] == "used_up"
    r = ask(client, tester)
    assert r.status_code == 402 and r.json()["error"]["code"] == "trial_used_up"
    assert admin.main(["plan", "1", "premium"], on) == 0
    ai_now = client.get("/v1/ai", headers=tester).json()
    assert (ai_now["source"], ai_now["state"], ai_now["usedPercent"]) == ("plan", "ready", 0) and ai_now["resetsAt"]
    assert ask(client, tester).status_code == 200


def told(company):
    """The owner is told after the learner has the answer: wait for it, and for a second message that shouldn't come."""
    until = time.monotonic() + 5
    while not company.told and time.monotonic() < until:
        time.sleep(0.01)
    time.sleep(0.1)
    return company.told


@pytest.mark.parametrize(("balance", "currency"), [("4.20", "USD"), ("30.24", "CNY")])
def test_the_owner_hears_about_low_credit_once(client, on, company, tester, caplog, balance, currency):
    caplog.set_level(logging.INFO)
    company.balance, company.currency = balance, currency
    ask(client, tester)
    ask(client, tester)
    assert told(company) == ["The AI credit is low: $4.20 left."]
    assert "discord.test" not in caplog.text


def test_no_credit_pauses_the_ai(client, on, company, tester):
    company.answer = lambda: httpx.Response(402, json={"error": {"message": "Insufficient Balance"}})
    for _ in range(2):
        r = ask(client, tester)
        assert r.status_code == 503 and r.json()["error"]["code"] == "ai_paused"
    assert len(told(company)) == 1 and "used up" in company.told[0]
    assert rows(on)[0]["cost"] == 0


def test_the_cost_is_counted_when_the_app_goes_away(on, cfg):
    """The app closes after the first words; the answer is still read to its end."""

    class Slow(httpx.AsyncByteStream):
        async def __aiter__(self):
            for part in sse("It ", "means", usage=USAGE).splitlines(keepends=True):
                await asyncio.sleep(0.005)
                yield part.encode()

    async def go():
        headers = sign_in(on)
        admin.main(["ai-tester", "1", "on"], on)
        service = ai.EksigoAI(cfg, replace(on, alert_webhook=""), Billing(cfg, on), httpx.MockTransport(lambda _: httpx.Response(200, stream=Slow())))
        await service.start()
        body = ai.Ask(lang="en", turns=[ai.Turn(role="user", text="x")])
        answer = await service.ask(headers["Authorization"], "explain", body)
        assert "It " in await anext(answer)
        await answer.aclose()
        assert rows(on)[0]["state"] == "open"
        await service.stop()

    asyncio.run(go())
    assert rows(on)[0]["state"] == "done" and rows(on)[0]["output_tokens"] == 500


def test_stopping_the_server_counts_only_what_came(on, cfg, monkeypatch):
    """A deploy during an answer that takes too long: the learner doesn't lose all that was set aside for it."""
    monkeypatch.setattr(ai, "STOP_S", 0.01)

    class Endless(httpx.AsyncByteStream):
        async def __aiter__(self):
            yield sse("It ", finish=None).encode()
            await asyncio.sleep(60)

    async def go():
        headers = sign_in(on)
        admin.main(["ai-tester", "1", "on"], on)
        service = ai.EksigoAI(cfg, replace(on, alert_webhook=""), Billing(cfg, on), httpx.MockTransport(lambda _: httpx.Response(200, stream=Endless())))
        await service.start()
        answer = await service.ask(headers["Authorization"], "explain", ai.Ask(lang="en", turns=[ai.Turn(role="user", text="x")]))
        assert "It " in await anext(answer)
        before = rows(on)[0]["cost"]
        await service.stop()
        return before

    before = asyncio.run(go())
    row = rows(on)[0]
    assert row["state"] == "failed" and 0 < row["cost"] < before


@pytest.mark.parametrize("slow", ["hold", "settle"])
def test_stopping_the_server_while_the_cost_is_written_still_counts_it(on, cfg, monkeypatch, slow):
    """A deploy at the moment the cost is set aside or counted: what was set aside isn't left standing."""
    monkeypatch.setattr(ai, "STOP_S", 0.01)
    real = getattr(ai_usage, slow)

    def slowly(*args):
        result = real(*args)
        time.sleep(0.3)
        return result

    monkeypatch.setattr(ai_usage, slow, slowly)
    company = Company()

    async def go():
        headers = sign_in(on)
        admin.main(["ai-tester", "1", "on"], on)
        service = ai.EksigoAI(cfg, replace(on, alert_webhook=""), Billing(cfg, on), httpx.MockTransport(company))
        await service.start()
        request = asyncio.create_task(
            service.ask(headers["Authorization"], "explain", ai.Ask(lang="en", turns=[ai.Turn(role="user", text="x")]))
        )
        await asyncio.sleep(0.15)
        await service.stop()
        request.cancel()
        await asyncio.wait([request])

    asyncio.run(go())
    row = rows(on)[0]
    if slow == "hold":
        assert (row["state"], row["cost"], company.asked) == ("failed", 0, [])
    else:
        assert (row["state"], row["output_tokens"], len(company.asked)) == ("done", 500, 1)


def test_every_feature_has_complete_instructions():
    assert set(ai.PROMPTS["features"]) == set(ai.FEATURES)
    for feature in ai.FEATURES:
        for lang in ("zh", "ja", "ko", "es", "fr", "en", "xx"):
            text = ai.instructions(feature, ai.Ask(lang=lang, turns=[{"role": "user", "text": "x"}]))
            assert "<<" not in text and ">>" not in text
            if feature != "speak-parts":
                assert ("plain, simple English" if lang in ("en", "xx") else ai.LANGUAGES[lang]) in text
    text = ai.instructions("real-talk", ai.Ask(lang="en", part=2, parts=3, turns=[{"role": "user", "text": "x"}]))
    assert "This is part 2 of 3 of one long session" in text and "<<" not in text
