# Eksigo API

The contract between the apps (desktop, iPhone) and the server, at `https://api.eksigo.com`. The design reasons are in [DESIGN.md](DESIGN.md). The v1 API (breakdowns, lessons, practice, App Store purchases) is gone; it lives in the v1 repository.

Status: accounts, dictionaries and cover art are implemented in `backend/` (2026-11-10), sync on 2026-11-13. Eksigo AI (DESIGN.md section 6) is implemented but open only to testers (2026-12-15); its payment endpoints come later.

## Conventions
- HTTPS and JSON. Interactive docs at `/v1/docs`.
- **Signed-in calls** send `Authorization: Bearer <token>`, the token returned by a sign-in.
- **Backward compatible:** old app versions keep running for months, so fields are added, never removed or renamed.
- **Caching:** list responses carry an `ETag`. Send it back in `If-None-Match` and get `304` when nothing changed.

## Errors
Every error has the same shape:
```json
{"error": {"code": "sign_in_required", "message": "Sign in to use this feature"}}
```
| Status | Code | When |
|---|---|---|
| 400 | `bad_request` | The body or query is invalid |
| 401 | `sign_in_required` | No valid session (missing, signed out, expired after 180 idle days, or the account was deleted) |
| 401 | `invalid_token` | An Apple or Google identity token failed its checks |
| 402 | `trial_used_up`, `month_used_up` | Eksigo AI: the free trial, or this month's allowance, is used up |
| 403 | `ai_off` | Eksigo AI isn't available for this account |
| 403 | `billing_off` | This account can't buy Eksigo AI |
| 404 | `no_plan` | There is no plan to manage |
| 409 | `already_subscribed` | This account already has a plan |
| 409 | `payment_pending` | The first payment is still on its way; no second one can be started |
| 404 | `not_found` | Unknown path or item; also Google sign-in when it isn't set up |
| 413 | `sync_full` | The account has reached the sync limit |
| 413 | `too_long` | Eksigo AI: more text than the feature takes |
| 429 | `busy` | Eksigo AI: two requests of this account are already running |
| 500 | `internal` | A bug on our side |
| 502 | `ai_failed` | The AI company couldn't answer; trying again may work |
| 502 | `billing_failed` | Stripe couldn't be reached; trying again may work. Also when deleting an account whose plan couldn't be cancelled: the account stays |
| 503 | `ai_paused` | Eksigo AI is paused (a limit for everyone together was reached) |

## Accounts (DESIGN.md section 8)

### `POST /v1/auth/apple`
```json
{"identity_token": "<Apple identity token>", "nonce": "<raw nonce>", "name": "Mei Lin", "authorization_code": "<Apple authorization code>"}
```
- **`nonce`:** the raw value whose SHA-256 the app put into Apple's request.
- **`name`:** optional. Apple gives it only on the first sign-in, and the server keeps it.
- **`authorization_code`:** optional (older app versions don't send it). With a Sign in with Apple key, the server trades it at Apple for a refresh token, under the token's audience (the app's bundle ID), and revokes that when the account is deleted. A failed trade doesn't fail the sign-in.

Returns `{"token": "...", "user": User}`.

### `POST /v1/auth/google`
```json
{"id_token": "<Google ID token>"}
```
Returns `{"token": "...", "user": User}`. The e-mail is kept only when Google marks it verified.

### Signing in on the desktop
The browser goes through the server (DESIGN.md section 8):
1. **`GET /v1/auth/desktop/{apple|google}?port=&state=&challenge=`.**
   - `port`: the app's listener on `127.0.0.1`, 1024–65535.
   - `state`: the app's own random value, at least 16 characters.
   - `challenge`: PKCE S256 (base64url of the SHA-256 of the verifier).

   The server redirects to Apple or Google, or answers `404` when that provider isn't set up.
2. **`GET /v1/auth/google/callback` and `POST /v1/auth/apple/callback`** are for Apple and Google. They send the browser to `http://127.0.0.1:{port}/callback?state=…` with either:
   - `code`: one use, valid 5 minutes, or
   - `error`: `cancelled` or `failed`.

   The learner has 15 minutes to finish in the browser.
3. **`POST /v1/auth/desktop/token`** with `{"code": "...", "verifier": "..."}` returns `{"token": "...", "user": User}`. A wrong verifier uses up the code.
4. **`GET /v1/auth/done?ok=1&provider=google`** is the page the app shows the browser at the end.

### `POST /v1/auth/dev`
`{"name": "me"}`. Local development only: answers `404` unless the server runs with `EKSIGO_DEV_LOGIN=1`.

### `POST /v1/auth/sign-out`
Ends this session. Returns `204`.

### `GET /v1/me`
Returns `User`:
```json
{"id": 12, "name": "Mei Lin", "email": "x@privaterelay.appleid.com", "plan": "free", "provider": "apple"}
```
- `plan`: `free`, or `premium` with an Eksigo AI subscription.
- `provider`: `apple`, `google` or `dev`.

### `DELETE /v1/me`
Deletes the account and all its sessions. If it signed in with Apple on the desktop and the server has a Sign in with Apple key, it also revokes the sign-in at Apple. Returns `204`. Account IDs are never reused.

## Sync (DESIGN.md section 7)

### `POST /v1/sync`
Signed in. Sends this device's changes and returns every change made since its last sync by its other devices. One call when the app opens, after a session, and a few seconds after something changes.
```json
{
  "since": 1290,
  "changes": [
    {"kind": "word", "key": "follow through", "changedAt": 1794598222000, "data": {"text": "follow through", "…": "…"}},
    {"kind": "word", "key": "gist", "changedAt": 1794598230000, "deleted": true}
  ]
}
```
Returns:
```json
{"cursor": 1302, "changes": [{"kind": "listen", "key": "https://…/ep12.mp3", "changedAt": 1794590000000, "data": {"…": "…"}}], "more": false}
```
- **Records** are JSON objects keyed by `kind` and `key`; the server stores them as they are. `changedAt` is when the record changed on the device, in unix milliseconds.
- **The latest change wins.** A change older than the one stored is ignored, and the stored one comes back in `changes`, so the device takes it.
- **Deleting** sends `"deleted": true` without `data`. The deletion is kept and reaches the other devices the same way.
- **`since`** is the `cursor` from the last answer (0 the first time). The answer leaves out the device's own changes from this request. With `"more": true` there are more: call again with the new cursor and no changes.
- **`"reset": true`** means the server has less than the device thought (it was restored from a backup). The answer then holds everything from the start; the device should send all its records again.
- **Limits:** at most 500 changes per request, 16 KB per record, 20 MB per account (`413 sync_full`). Deleting the account deletes all of it.

Kinds. Times inside `data` are unix seconds unless the name ends in `Ms`; an episode is identified by its `audioUrl`, with `feedUrl` and `guid` to find it in its feed.

| `kind` | `key` | Made by | `data` |
|---|---|---|---|
| `word` | the text, lowercased | both | `text`, `headword`, `ipa`, `meaning`, `note`, `explanation`, `card` (the FSRS card as a JSON string, or null), `dueAt`, `level` (`new`, `learning`, `familiar`, `known`), `addedAt`, and `contexts`: each sentence it was saved from, `{audioUrl, title, source, idx, sentence, typed, startMs, endMs, sentenceStartMs, sentenceEndMs, addedAt, practisedAt}` |
| `review` | `<word key>\|<at>\|<mode>` | both | `word`, `at`, `mode` (`type`, `recall`, `pick`, `known`), `grade` (1–4), `correct` (bool or null), `typed`, `seconds` |
| `missed` | `<audioUrl>\|<idx>` | desktop | a sentence missed in the latest dictation of a podcast episode, the phone's playlist: `audioUrl`, `feedUrl`, `guid`, `episode`, `show`, `artworkUrl`, `bytes` (the file's size, to check it's the same file), `idx`, `startMs`, `endMs`, `text`, `typed`, `at`, `flagged` |
| `practice` | `<audioUrl>\|<startedAt>` | desktop | one dictation attempt: the episode fields as in `missed`, `startedAt`, `updatedAt`, `finishedAt`, `seconds`, `answered`, `sentences`, `accuracy` (correct words in thousandths) |
| `day` | `<day>\|<kind>\|<device>` | both | time practised on a day by one device, so the devices' days add up: `day` ("2026-11-13"), `kind` (`dictation`, `words`, `listening`), `seconds`, `device` |
| `listen` | `<audioUrl>` | phone | the latest listen to an episode: `audioUrl`, `feedUrl`, `guid`, `episode`, `show`, `artworkUrl`, `durationS`, `positionS`, `finished`, `listenedAt` (unix ms) |

A device keeps records of kinds it doesn't know and doesn't send them back.

## Eksigo AI (DESIGN.md section 6)

### `GET /v1/ai`
What this account can still use:
```json
{"available": true, "source": "plan", "state": "ready", "usedPercent": 37, "resetsAt": "2027-01-15T09:20:00Z",
 "plan": {"interval": "year", "until": "2027-12-15T09:20:00Z", "renews": true, "paid": true},
 "prices": {"currency": "usd", "month": 400, "year": 3000}}
```
- **`available`:** `false`, alone, when Eksigo AI isn't open to this account. The app then doesn't show it.
- **Signed out** (no `Authorization`): `state` is `sign_in` once Eksigo AI is open to everyone, before that `available` is `false`.
- **`source`:** `plan` or `trial`.
- **`state`:** `ready`, `used_up`, `paused`, or `sign_in` when signed out.
- **`usedPercent`:** 100 only when it is used up.
- **`resetsAt`:** when the plan's next month starts; `null` for a trial, which is once per account.
- **`plan`:** what was bought, or `null`. `renews` is `false` once it's cancelled: it ends at `until`. `paid` is `false` when the last payment didn't go through: `source` is then `trial` until it does.
- **`prices`:** in the currency's smallest unit, tax included; `null` when this account can't buy.

### `POST /v1/ai/{feature}`
Signed in. The app sends the learner's text; the server writes the instructions.
```json
{"lang": "zh", "turns": [{"role": "user", "text": "Sentence: I got held up at work.\nSelected: held up"}]}
```
- **`feature`:** `explain`, `look-up`, `sentence`, `why`, `review`, `speak-parts`, `speak-expressions`, `speak-feedback`, `real-talk-lines` or `real-talk-summary`; `real-talk` and `real-talk-merge` are for Eksigo up to 0.3.8.
- **`lang`:** the learner's language: `zh`, `ja`, `ko`, `es`, `fr` or `en`.
- **`turns`:** the learner first and last, the AI in between. Only `explain`, `look-up` and `sentence` are conversations (at most 24 turns); the others take one message.
- **`part`, `parts`:** for `real-talk`, when a long conversation is sent in parts.

An error before the answer starts has the usual shape. Otherwise the answer is a stream of server-sent events:
```
data: {"text": "Held up means "}
data: {"text": "delayed."}
data: {"done": true, "ai": {"available": true, "source": "plan", "state": "ready", "usedPercent": 38, "resetsAt": "…"}}
```
- The last event has `done`, or `error` (`{"code", "message"}`) when the answer broke off: what came before it isn't complete. `ai` is the new `GET /v1/ai`.
- Lines starting with `:` only keep the connection open while the AI thinks.
- When the app goes away, the server still finishes and counts the request.

## Paying (DESIGN.md section 6)

### `POST /v1/billing/checkout`
Signed in: `{"interval": "month"}` or `"year"`. Returns `{"url": "https://checkout.stripe.com/…"}`, the payment page to open in the browser. Only the newest one works; asking again closes the one before. The app then asks `GET /v1/ai` until `plan.paid` is `true`.

### `POST /v1/billing/portal`
Signed in. Returns `{"url": "…"}`, Stripe's page to cancel, change the card, switch between monthly and yearly, and see invoices.

### `GET /v1/billing/done`
Where Stripe's pages send the browser: a page that says to go back to Eksigo.

### `POST /v1/billing/webhook`
For Stripe only; anything without its signature is refused (`400 bad_signature`).

## Free resources (no account needed)

### `GET /v1/dictionaries`
The offline dictionaries the apps download for the learner's language (DESIGN.md section 5):
```json
{"dictionaries": [{"lang": "ja", "version": 1, "bytes": 1534012, "sha256": "…", "source": "EJDict",
                   "url": "https://api.eksigo.com/dictionaries/ja-1.sqlite.deflate"}]}
```

### `GET /dictionaries/{file}`
The file: a SQLite database compressed with raw deflate (zlib without its header). `zh` has Chinese meanings, phrases and English definitions (`words.definition`). A new version gets a new name, so a file never changes (`Cache-Control: immutable`).

### `GET /v1/art?url=<image URL>`
A podcast cover image, fetched once, scaled to at most 600 px wide and cached, because some image hosts can't be reached from mainland China.
- Returns a JPEG.
- Returns `404` when the URL isn't a public `http(s)` image.
