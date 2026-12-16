# Server

FastAPI and SQLite: optional accounts (Sign in with Apple or Google), sync, Eksigo AI (open only to testers), offline dictionaries and cover art. The API is described in [docs/API.md](../docs/API.md).

## Run it locally

```bash
cd backend
uv sync
EKSIGO_DEV_LOGIN=1 uv run uvicorn app.main:create_app --factory --reload
```

- **API docs:** http://localhost:8000/v1/docs
- **Data:** `backend/data/app.db`
- **Signing in without Apple or Google:** `POST /v1/auth/dev` works because of `EKSIGO_DEV_LOGIN=1`. Never set it on the VPS.
- **Tests:** `uv run pytest -q`

## Desktop sign-in (once)

The desktop signs in through the browser and this server (DESIGN.md section 8). Each provider is off until it is set up.

**Google**
1. Google Cloud console, the project of the iPhone's client: *APIs & Services → Credentials → Create credentials → OAuth client ID → Web application*.
2. Authorized redirect URI: `https://api.eksigo.com/v1/auth/google/callback`.
3. Put the client ID in `config.yaml` under `google_web_client_id`.
4. Put the secret in `/opt/eab/.env` as `EKSIGO_GOOGLE_CLIENT_SECRET=…`.

**Apple**
1. Apple developer account, *Identifiers → Services IDs → +*: for example `com.eksigo.desktop.signin`. Turn on *Sign in with Apple* and configure it:
   - primary App ID: `com.eksigo.app`
   - domain: `api.eksigo.com`
   - return URL: `https://api.eksigo.com/v1/auth/apple/callback`
2. Put the Services ID in `config.yaml` under `apple_services_id`.
3. For revoking on deletion: *Keys → +* with *Sign in with Apple*. Download the `.p8` file.
   - Put the team ID and key ID in `config.yaml` (`apple_team_id`, `apple_key_id`).
   - Put the key in `/opt/eab/.env` as `EKSIGO_APPLE_PRIVATE_KEY=` on one line, its line breaks written as `\n`.

Then restart: `docker compose up -d`.

**Trying it locally:** run the server with `EKSIGO_PUBLIC_BASE_URL=http://localhost:8000` and add `http://localhost:8000/v1/auth/google/callback` to the Google client. Start the app with `EKSIGO_API=http://localhost:8000 npm run tauri dev`. Apple accepts only https return URLs, so Apple is tried on the real server.

## Eksigo AI (once)

Off until both lines are in `/opt/eab/.env` (DESIGN.md section 6). Then `docker compose up -d`.
- `EKSIGO_AI_KEY`: the AI company's key, made for this server only. Keep its credit prepaid, without automatic top-up.
- `EKSIGO_AI_LIMITS`: the most it may cost, in dollars, on one line. `.env.example` explains each limit. The real numbers aren't in this repository. A mistake in the line turns the AI off and is written in the log.

Optional: `EKSIGO_ALERT_WEBHOOK`, a webhook of a private Discord channel for messages about spending.

Who can use it is `access` in `config.yaml`; with `testers`, an account is switched on with `ai-tester` below. The instructions to the AI are in `app/prompts.json`.

## Selling Eksigo AI (once for test mode, once for real)

1. **Owner:** turn on Managed Payments in Stripe (*Settings → Managed Payments*).
2. **Owner:** put Stripe's secret key in `/opt/eab/.env` as `EKSIGO_STRIPE_KEY=`, then `docker compose up -d`. A test key (`sk_test_…`) takes only pretend money, and only from testers. For the real one, a restricted key is enough: write for Checkout Sessions, Customer portal, Products, Prices, Subscriptions and Webhook Endpoints; read for Charges, Customers, Events, Invoices and Payment Intents.
3. `docker compose exec api python -m app.admin billing-setup --month 4 --year 30`
   - It makes the product, the prices, the portal and the webhook at Stripe, and keeps their IDs in `/data/stripe.json`. Safe to run again.
   - To change a price, run it with the new one. Who already has a plan keeps the old price.
   - Tax is part of these prices: everyone pays the same, and Stripe takes the tax of the buyer's country out of it.

A refund in full, in Stripe's dashboard, also ends the plan.

## Operator commands (on the VPS, in `/opt/eab`)

```bash
docker compose exec api python -m app.admin users
docker compose exec api python -m app.admin plan <user_id> premium
docker compose exec api python -m app.admin ai-tester <user_id> on
docker compose exec api python -m app.admin ai
docker compose exec api python -m app.admin billing-setup --month 4 --year 30
docker compose exec api python -m app.admin backup
```

## Deploying

Merging into `main` builds the image `ghcr.io/jomojas/eksigo-backend` and deploys it to the VPS (`.github/workflows/backend.yml`). The deploy step only runs when the repository variable `DEPLOY_ENABLED` is `true`.

## Switching the VPS from v1 to v2 (once)

1. **Back up v1:** `docker compose exec api python -m pipeline backup`, then copy the file off the VPS.
2. **Owner, in `/opt/eab/.env`:** remove `EAB_IMAGE` and add `EKSIGO_IMAGE=ghcr.io/jomojas/eksigo-backend:latest`. The other lines can stay.
3. **Owner, in this repository's settings:**
   - add the secrets `VPS_HOST`, `VPS_USER` and `VPS_SSH_KEY`, using a new deploy key
   - set the variable `DEPLOY_ENABLED=true`
4. **Deploy:** re-run the latest `backend` workflow on `main`.
   - The new compose file replaces v1's. v1's `pipeline` container is removed.
   - The API starts on a new, empty volume (`eab_eksigo`). Everyone signs in again.
   - v1's database stays in `eab_data` until it is deleted.
5. **Nightly backup:** change the crontab line to `docker compose exec -T api python -m app.admin backup`.
6. **v1 repository:** turn off its workflows and delete its VPS secrets, so it can't deploy v1 again.
7. **Later:** delete `eab_data` and v1's images.
