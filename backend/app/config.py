"""Settings: paths and switches from environment variables, everything else from config.yaml."""

import logging
import os
from dataclasses import dataclass, field, fields
from functools import lru_cache
from pathlib import Path
from typing import Literal

import yaml
from pydantic import BaseModel

log = logging.getLogger("api")

BACKEND_DIR = Path(__file__).resolve().parent.parent


class AuthConfig(BaseModel):
    """Sign in with Apple and Google (DESIGN.md section 8)."""

    # Apple identity tokens' audience: the iPhone app's bundle ID (later also the desktop's Services ID).
    apple_audiences: list[str] = ["com.eksigo.app"]
    # Google ID tokens' audience: the apps' OAuth client IDs (not secret). Empty: Google sign-in is off.
    google_client_ids: list[str] = []
    # A session unused for this long must sign in again.
    session_idle_days: int = 180
    # Signing in on the desktop goes through the browser and this server. Google: a "Web application" OAuth
    # client whose secret is EKSIGO_GOOGLE_CLIENT_SECRET. Apple: a Services ID; with a Sign in with Apple key
    # (team and key ID here, the key itself in EKSIGO_APPLE_PRIVATE_KEY) Apple sign-ins are revoked on deletion.
    # Empty: that provider is off on the desktop.
    google_web_client_id: str = ""
    apple_services_id: str = ""
    apple_team_id: str = ""
    apple_key_id: str = ""


class AIPrice(BaseModel):
    """Dollars per million tokens, at the provider's busy hours."""

    input: float
    cached: float
    output: float


class AIConfig(BaseModel):
    """Eksigo AI (DESIGN.md section 6). It is also off without EKSIGO_AI_KEY and EKSIGO_AI_LIMITS."""

    access: Literal["off", "testers", "everyone"] = "off"
    base_url: str = "https://api.deepseek.com"
    model: str = "deepseek-flash"
    effort: str = "low"
    price: AIPrice = AIPrice(input=0.30, cached=0.006, output=1.20)
    # Outside the busy hours (UTC, Monday to Friday) the price is multiplied by this.
    off_peak: float = 1.0
    peak_hours: list[tuple[int, int]] = []


class Config(BaseModel):
    auth: AuthConfig = AuthConfig()
    ai: AIConfig = AIConfig()


@dataclass(frozen=True)
class AILimits:
    """The most the AI may cost, in millionths of a dollar. Kept in .env, not here: this repository is public."""

    month: int  # one paying learner, per month of their plan
    trial: int  # one account's free trial, once
    trials_month: int  # all trials together, per calendar month
    trials_day: int  # trials stop when everyone together has cost this much today
    day: int  # everyone together, per day
    credit: int  # tell the owner when the prepaid credit is below this

    @classmethod
    def parse(cls, text: str) -> "AILimits | None":
        """`month=1 trial=0.01 …`, in dollars. Empty: no limits set, so no AI. A missing or wrong one is a ValueError."""
        if not text.strip():
            return None
        names = {f.name for f in fields(cls)}
        pairs = dict(p.partition("=")[::2] for p in text.split())
        if set(pairs) != names:
            raise ValueError(f"EKSIGO_AI_LIMITS needs exactly: {', '.join(sorted(names))}")
        values = {k: round(float(v) * 1_000_000) for k, v in pairs.items()}
        if any(v <= 0 for v in values.values()):
            raise ValueError("EKSIGO_AI_LIMITS: every limit must be above 0")
        return cls(**values)


@dataclass(frozen=True)
class Settings:
    data_dir: Path
    config_path: Path
    public_base_url: str
    google_client_secret: str = ""
    # The .p8 file's text. In .env on one line, with its line breaks written as \n.
    apple_private_key: str = ""
    ai_key: str = field(default="", repr=False)
    ai_limits: AILimits | None = None
    # A Discord webhook of a private channel: the owner's messages about AI spending. Numbers only.
    alert_webhook: str = field(default="", repr=False)
    # Stripe's secret key, for selling Eksigo AI. A test key (sk_test_…) takes only pretend money, from testers.
    stripe_key: str = field(default="", repr=False)

    @property
    def ai_ready(self) -> bool:
        return bool(self.ai_key) and self.ai_limits is not None

    @property
    def db_path(self) -> Path:
        return self.data_dir / "app.db"


def _ai_limits() -> AILimits | None:
    try:
        return AILimits.parse(os.environ.get("EKSIGO_AI_LIMITS", ""))
    except ValueError as e:  # a typo turns the AI off, not accounts and sync with it
        log.error("Eksigo AI is off: %s", e)
        return None


def load_settings() -> Settings:
    return Settings(
        data_dir=Path(os.environ.get("EKSIGO_DATA_DIR", BACKEND_DIR / "data")),
        config_path=Path(os.environ.get("EKSIGO_CONFIG", BACKEND_DIR / "config.yaml")),
        public_base_url=os.environ.get("EKSIGO_PUBLIC_BASE_URL", "http://localhost:8000").rstrip("/"),
        google_client_secret=os.environ.get("EKSIGO_GOOGLE_CLIENT_SECRET", ""),
        apple_private_key=os.environ.get("EKSIGO_APPLE_PRIVATE_KEY", "").replace("\\n", "\n").strip(),
        ai_key=os.environ.get("EKSIGO_AI_KEY", "").strip(),
        ai_limits=_ai_limits(),
        alert_webhook=os.environ.get("EKSIGO_ALERT_WEBHOOK", "").strip(),
        stripe_key=os.environ.get("EKSIGO_STRIPE_KEY", "").strip(),
    )


def load_config(path: Path) -> Config:
    return Config.model_validate(yaml.safe_load(path.read_text(encoding="utf-8")) or {})


@lru_cache
def get_settings() -> Settings:
    return load_settings()


@lru_cache
def get_config() -> Config:
    return load_config(get_settings().config_path)
