"""Eksigo AI (DESIGN.md section 6, API.md "Eksigo AI"): the app says which feature it is for and sends the learner's
text; the server writes the instructions, asks the AI company and passes the answer on as it is written.

Nothing of what was asked or answered is stored or logged: only the feature, the amount and the cost. The AI company
gets a random ID for the learner, never a name or an e-mail address.
"""

import asyncio
import json
import logging
import time
from collections.abc import AsyncIterator, Awaitable, Callable
from dataclasses import dataclass
from datetime import UTC, datetime
from pathlib import Path
from typing import Any, Literal, TypeVar

import httpx
from pydantic import BaseModel, Field

from app import ai_usage, auth
from app.ai_usage import Hold, Tokens
from app.billing import Billing
from app.config import Config, Settings
from app.db import connect
from app.errors import APIError
from app.http import USER_AGENT

log = logging.getLogger("api")
T = TypeVar("T")
# It writes every address it calls, and a Discord webhook's address is a secret.
logging.getLogger("httpx").setLevel(logging.WARNING)

# One answer takes at most this long; what it cost until then is counted.
LONGEST_S = 240
# Stopping waits this long for running answers (after the server itself has waited, see the Dockerfile's CMD).
STOP_S = 8
# And this long for counting what the rest cost: the database can keep them waiting for 10 seconds.
COUNT_S = 12
# While the AI is thinking nothing is written: a comment this often keeps the connection open.
KEEP_ALIVE_S = 10
# How often the prepaid credit is looked up.
CREDIT_EVERY_S = 3600
# The credit can be held in yuan. About this many to a dollar: near enough to say it is running low.
YUAN_PER_DOLLAR = 7.2


# ---------------------------------------------------------------- what the AI is told

PROMPTS: dict[str, Any] = json.loads((Path(__file__).parent / "prompts.json").read_text(encoding="utf-8"))
LANGUAGES = {"zh": "Simplified Chinese", "ja": "Japanese", "ko": "Korean", "es": "Spanish", "fr": "French"}


@dataclass(frozen=True)
class Feature:
    most_text: int  # characters, all turns together
    most_output: int  # tokens, thinking included
    conversation: bool = False  # the learner can ask more; the others are one message
    thinks: bool = True  # without thinking an answer costs a quarter and comes sooner, where that is good enough


FEATURES = {
    "explain": Feature(12_000, 3_000, conversation=True),
    "look-up": Feature(12_000, 3_000, conversation=True),
    "sentence": Feature(24_000, 4_000, conversation=True),
    "why": Feature(8_000, 5_000),
    "review": Feature(60_000, 6_000),
    "speak-parts": Feature(200_000, 8_000),
    "speak-expressions": Feature(60_000, 6_000),
    "speak-feedback": Feature(80_000, 12_000),
    "real-talk-lines": Feature(24_000, 8_000, thinks=False),
    "real-talk-summary": Feature(120_000, 6_000),
    # The next two are asked by Eksigo up to 0.3.8.
    "real-talk": Feature(60_000, 12_000),
    "real-talk-merge": Feature(80_000, 12_000),
}
MOST_TURNS = 24


class Turn(BaseModel):
    role: Literal["user", "assistant"]
    text: str = Field(min_length=1, max_length=200_000)


class Ask(BaseModel):
    # The learner's language; one the server doesn't know gets plain English.
    lang: str = Field(default="en", max_length=20)
    turns: list[Turn] = Field(min_length=1, max_length=MOST_TURNS)
    # A long Real Talk conversation is marked in parts.
    part: int | None = Field(default=None, ge=1, le=100)
    parts: int | None = Field(default=None, ge=1, le=100)


def instructions(feature: str, ask: Ask) -> str:
    language = LANGUAGES.get(ask.lang)
    about = PROMPTS["about_english" if feature == "look-up" or feature.startswith("real-talk") else "about_listening"]
    learner = PROMPTS["learner" if language else "learner_english"]
    part = PROMPTS["part"] if ask.part and ask.parts else ""
    text = PROMPTS["features"][feature]
    for name, value in (
        ("learner", learner), ("about", about), ("language", language or "English"),
        ("follow_up", PROMPTS["follow_up"]), ("reasons", PROMPTS["reasons"]),
        ("real_talk_form", PROMPTS["real_talk_form"]),
    ):  # fmt: skip
        text = text.replace(f"<<{name}>>", value)
    # "part" is both the sentence about the part and, inside it, its number.
    text = text.replace("<<part>>", part).replace("<<part>>", str(ask.part)).replace("<<parts>>", str(ask.parts))
    rule = PROMPTS["only_english"]["question" if FEATURES[feature].conversation else "form"]
    return f"{text} {rule}".replace("<<language>>", language or "plain, simple English")


def check(feature: str, ask: Ask) -> Feature:
    f = FEATURES.get(feature)
    if f is None:
        raise APIError(404, "not_found", "No such AI feature")
    roles = [t.role for t in ask.turns]
    if roles != [("user", "assistant")[i % 2] for i in range(len(roles))] or roles[-1] != "user":
        raise APIError(400, "bad_request", "turns: the learner starts, takes turns with the AI, and is last")
    if not f.conversation and len(roles) > 1:
        raise APIError(400, "bad_request", "turns: this feature takes one message")
    if sum(len(t.text) for t in ask.turns) > f.most_text:
        raise APIError(413, "too_long", "That's too much text for one request")
    return f


# ---------------------------------------------------------------- asking


def now() -> datetime:
    return datetime.now(UTC)


def _tokens(usage: dict[str, Any]) -> Tokens:
    total = int(usage.get("prompt_tokens") or 0)
    cached = usage.get("prompt_cache_hit_tokens")
    if cached is None:  # other companies running the model report it the way OpenAI does
        cached = (usage.get("prompt_tokens_details") or {}).get("cached_tokens")
    return Tokens(total, min(total, int(cached or 0)), int(usage.get("completion_tokens") or 0))


class Failed(Exception):
    """The AI gave no usable answer. `code` is for the app, the reason only for the log."""

    def __init__(self, reason: str, code: str = "ai_failed"):
        super().__init__(reason)
        self.code = code


MESSAGES = {"ai_failed": "The AI couldn't answer. Try again in a moment", "ai_paused": "Eksigo AI is paused. Try again later"}

# ("refused", exception), ("open", None), ("text", str), ("done", status JSON) or ("error", (code, status JSON))
Event = tuple[str, Any]


async def surely(work: Awaitable[T]) -> T:
    """Awaits it to its end even when this task is cancelled meanwhile: what a request costs is counted whatever
    happens. The caller sees the cancelling in `asyncio.current_task().cancelling()`."""
    running = asyncio.ensure_future(work)
    while True:
        try:
            return await asyncio.shield(running)
        except asyncio.CancelledError:
            if running.cancelled():
                raise


class EksigoAI:
    def __init__(self, cfg: Config, settings: Settings, billing: Billing, transport: httpx.AsyncBaseTransport | None = None):
        self.cfg, self.ai, self.settings = cfg, cfg.ai, settings
        self.transport, self.billing = transport, billing
        self.client: httpx.AsyncClient | None = None
        self.running: set[asyncio.Task] = set()
        self.credit_at = 0.0

    @property
    def on(self) -> bool:
        return self.ai.access != "off" and self.settings.ai_ready

    async def start(self) -> None:
        # The answer itself has LONGEST_S; `read` is the longest silence.
        self.client = httpx.AsyncClient(transport=self.transport, headers={"User-Agent": USER_AGENT},
                                        timeout=httpx.Timeout(90, connect=10))  # fmt: skip

    async def stop(self) -> None:
        """Lets running answers finish for a moment, so their real cost is counted."""
        if self.running:
            await asyncio.wait(self.running, timeout=STOP_S)
        rest = list(self.running)
        for task in rest:
            task.cancel()
        if rest:
            await asyncio.wait(rest, timeout=COUNT_S)
        await self.client.aclose()

    def _db(self, work: Callable, *args):
        conn = connect(self.settings.db_path)
        try:
            return work(conn, *args)
        finally:
            conn.close()

    # ---- the account

    def status(self, conn, user) -> dict[str, Any]:
        """`user` None: signed out. Then it can only be offered, to everyone or not at all."""
        if user is None:
            if not self.on or self.ai.access != "everyone":
                return {"available": False}
            signed_out = {"available": True, "source": "trial", "state": "sign_in", "usedPercent": 0, "resetsAt": None}
            return signed_out | self.billing.status(conn, None)
        if not self.on or not ai_usage.may_use(conn, self.ai, user["id"]):
            return {"available": False}
        return ai_usage.allowance(conn, self.settings.ai_limits, user, now()).json() | self.billing.status(conn, user["id"])

    def _status_of(self, conn, user_id: int) -> dict[str, Any]:
        user = conn.execute("SELECT * FROM users WHERE id = ?", (user_id,)).fetchone()
        return self.status(conn, user) if user else {"available": False}

    def _begin(self, conn, authorization: str | None, feature: str, ask: Ask) -> tuple[Hold, str, int]:
        user = auth.require_user(conn, self.cfg, authorization)
        if not self.on or not ai_usage.may_use(conn, self.ai, user["id"]):
            raise APIError(403, "ai_off", "Eksigo AI isn't available for this account")
        f = check(feature, ask)
        system = instructions(feature, ask)
        sent = ai_usage.guess_tokens(system) + sum(ai_usage.guess_tokens(t.text) for t in ask.turns)
        at = now()
        most = ai_usage.cost(self.ai, Tokens(input=sent, output=f.most_output), at)
        return ai_usage.hold(conn, self.settings.ai_limits, user, feature, most, at), system, sent

    # ---- one request

    async def ask(self, authorization: str | None, feature: str, ask: Ask) -> AsyncIterator[str]:
        """Starts the request and waits until the AI accepts it; then the answer as server-sent events."""
        events: asyncio.Queue[Event] = asyncio.Queue()
        # Its own task, from setting the cost aside to counting it: when the app goes away, the answer is still read to
        # its end, where the cost is reported.
        task = asyncio.create_task(self._run(authorization, feature, ask, events))
        self.running.add(task)
        task.add_done_callback(self.running.discard)
        # Read only when the task ended without saying so (a full disk, the server stopping): the app isn't left waiting.
        task.add_done_callback(lambda _: events.put_nowait(("error", ("ai_failed", None))))
        kind, value = await events.get()
        if kind == "refused":
            raise value
        if kind == "error":
            code, _ = value
            raise APIError(503 if code == "ai_paused" else 502, code, MESSAGES[code])
        return self._stream(events)

    async def _stream(self, events: "asyncio.Queue[Event]") -> AsyncIterator[str]:
        while True:
            try:
                kind, value = await asyncio.wait_for(events.get(), KEEP_ALIVE_S)
            except TimeoutError:
                yield ": thinking\n\n"
                continue
            if kind == "text":
                data = {"text": value}
            elif kind == "done":
                data = {"done": True, "ai": value}
            else:
                code, status = value
                data = {"error": {"code": code, "message": MESSAGES[code]}} | ({"ai": status} if status else {})
            yield f"data: {json.dumps(data, ensure_ascii=False)}\n\n"
            if kind != "text":
                return

    async def _run(self, authorization: str | None, name: str, ask: Ask, events: "asyncio.Queue[Event]") -> None:
        try:
            held, system, sent = await surely(asyncio.to_thread(self._db, self._begin, authorization, name, ask))
        except Exception as e:  # noqa: BLE001 (`ask` raises it)
            events.put_nowait(("refused", e))
            return
        if asyncio.current_task().cancelling():  # the server is stopping: the AI is never asked
            await surely(asyncio.to_thread(self._db, self._finish, held, Tokens(), False))
            return
        feature = FEATURES[name]
        tokens: Tokens | None = None
        got = 0  # bytes of the answer and the thinking, to estimate from when the cost isn't reported
        accepted = reached = False
        failed: str | None = None
        body = {
            "model": self.ai.model,
            "messages": [{"role": "system", "content": system}] + [{"role": t.role, "content": t.text} for t in ask.turns],
            "max_tokens": feature.most_output,
            "stream": True,
            "stream_options": {"include_usage": True},
            "user_id": held.ref,
        }
        body |= {"reasoning_effort": self.ai.effort} if feature.thinks else {"thinking": {"type": "disabled"}}
        if not feature.conversation:  # these answer in JSON; without this, a quote inside a text can break it
            body["response_format"] = {"type": "json_object"}
        try:
            async with (
                asyncio.timeout(LONGEST_S),
                self.client.stream("POST", f"{self.ai.base_url}/chat/completions", json=body,
                                   headers={"Authorization": f"Bearer {self.settings.ai_key}"}) as r,
            ):  # fmt: skip
                if r.status_code != 200:
                    # Not its message: that can repeat what was sent. 402: the prepaid credit is gone.
                    raise Failed(f"answered {r.status_code}", "ai_paused" if r.status_code == 402 else "ai_failed")
                accepted = True
                events.put_nowait(("open", None))
                finish, written = None, False
                async for line in r.aiter_lines():
                    if not line.startswith("data:") or line[5:].strip() == "[DONE]":
                        continue
                    chunk = json.loads(line[5:])
                    if chunk.get("usage"):
                        tokens = _tokens(chunk["usage"])
                    for choice in (chunk.get("choices") or [])[:1]:
                        finish = choice.get("finish_reason") or finish
                        delta = choice.get("delta") or {}
                        text = delta.get("content") or ""
                        got += len(text.encode()) + len((delta.get("reasoning_content") or "").encode())
                        if text:
                            written = written or bool(text.strip())
                            events.put_nowait(("text", text))
                if finish != "stop" or not written:
                    raise Failed(f"ended with {finish}, {'some' if written else 'no'} text")
        except (httpx.ConnectError, httpx.ConnectTimeout, httpx.PoolTimeout) as e:
            failed, reached = "ai_failed", False
            log.warning("ai %s: %s", held.id, type(e).__name__)
        except Failed as e:
            failed, reached = e.code, accepted
            log.warning("ai %s: %s", held.id, e)
        except Exception as e:  # noqa: BLE001 (whatever happened, the cost must be counted); no message: it could hold text
            failed, reached = "ai_failed", True
            log.warning("ai %s: %s", held.id, type(e).__name__)
        except asyncio.CancelledError:  # the server is stopping (`stop` waits for what follows)
            failed, reached = "ai_failed", True
            log.warning("ai %s: the server stopped", held.id)
        # Refused or never reached: nothing was used. Broken off: estimated from what came.
        if tokens is None:
            tokens = Tokens(input=sent, output=got // 3) if reached or accepted else Tokens()
        status = await surely(asyncio.to_thread(self._db, self._finish, held, tokens, failed is None))
        events.put_nowait(("done", status) if failed is None else ("error", (failed, status)))
        await self._tell_owner(credit_gone=failed == "ai_paused")

    def _finish(self, conn, held: Hold, tokens: Tokens, ok: bool) -> dict[str, Any]:
        ai_usage.settle(conn, held, tokens, ai_usage.cost(self.ai, tokens, held.at), ok)
        return self._status_of(conn, held.user_id)

    # ---- the owner's messages

    async def _credit(self) -> float | None:
        """The prepaid credit left, in dollars, looked up once an hour. Only DeepSeek has this address."""
        if time.monotonic() - self.credit_at < CREDIT_EVERY_S and self.credit_at:
            return None
        self.credit_at = time.monotonic()
        r = await self.client.get(f"{self.ai.base_url}/user/balance", headers={"Authorization": f"Bearer {self.settings.ai_key}"})
        if r.status_code != 200:
            return None
        left = {b.get("currency"): float(b["total_balance"]) for b in r.json().get("balance_infos", [])}
        if "USD" not in left and "CNY" not in left:
            return None
        return left.get("USD", 0.0) + left.get("CNY", 0.0) / YUAN_PER_DOLLAR

    async def _tell_owner(self, credit_gone: bool) -> None:
        if not self.settings.alert_webhook:
            return
        try:
            at = now()
            messages = await asyncio.to_thread(self._db, ai_usage.notices, self.settings.ai_limits, at)
            credit = await self._credit()
            if credit_gone:
                messages.append((f"empty:{at:%Y-%m-%d}", "The AI company refuses requests: the prepaid credit is used up. Add credit."))
            elif credit is not None and credit * 1_000_000 < self.settings.ai_limits.credit:
                messages.append((f"credit:{at:%Y-%m-%d}", f"The AI credit is low: ${credit:.2f} left."))
            for key, text in messages:
                if not await asyncio.to_thread(self._db, ai_usage.first_time, key, at):
                    continue
                r = await self.client.post(self.settings.alert_webhook, json={"content": text})
                if r.status_code >= 300:
                    await asyncio.to_thread(self._db, ai_usage.forget_notice, key)  # said again after the next request
                    log.warning("the owner's message wasn't taken: %s", r.status_code)
        except Exception as e:  # noqa: BLE001 (a message that fails must not break anything)
            log.warning("telling the owner: %s", type(e).__name__)
