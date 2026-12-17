// Settings › AI (DESIGN.md section 6, design D16): Eksigo AI and the learner's own ChatGPT plan, and which of them
// is used when both are set up. Accounts Eksigo AI isn't offered to only see ChatGPT.

import { useEffect, useId, useState, type ReactNode } from "react";
import { useSearchParams } from "react-router";
import { backend, inApp, type AiModel, type AiStatus } from "../lib/backend";
import { cancelBuying, cancelConnect, canUpgrade, chooseAi, connectChatGpt, disconnectChatGpt, managePlan, setModel, startEksigo, useAi } from "../lib/ai";
import { useAccount } from "../lib/account";
import { dayMonth, fullDay } from "../lib/format";
import { t } from "../lib/i18n";
import { MEANING_LANGUAGES, useMeaningLanguage } from "../lib/words";
import { Icon } from "../components/Icon";
import { SignInButtons, SignInWait } from "../components/SignIn";
import { Plans } from "./Plans";

type Eksigo = NonNullable<AiStatus["eksigo"]>;
type ChatGpt = NonNullable<AiStatus["chatgpt"]>;

export function AiSection() {
  const { status } = useAi();
  const [params, setParams] = useSearchParams();
  const [lang] = useMeaningLanguage();
  const language = MEANING_LANGUAGES.find(([c]) => c === lang)?.[1] ?? "English";
  if (status === undefined) return null;
  const { eksigo, chatgpt } = status;
  // Once it's paid, the plans give way to the card that says so.
  if (params.has("plans") && eksigo?.prices && canUpgrade(status))
    return (
      <Plans
        eksigo={eksigo}
        prices={eksigo.prices}
        onBack={() => {
          cancelBuying();
          setParams({ s: "ai" }, { replace: true });
        }}
      />
    );
  const onPlans = canUpgrade(status) ? () => setParams({ s: "ai", plans: "1" }, { replace: true }) : undefined;
  const both = !!eksigo?.agreed && !!chatgpt && !chatgpt.reconnect;
  return (
    <section aria-labelledby="ai" style={{ maxWidth: 680, display: "flex", flexDirection: "column" }}>
      <h1 id="ai" className="h1">
        {t("AI")}
      </h1>
      <p className="muted" style={{ fontSize: 14, lineHeight: 1.55, marginTop: 8, maxWidth: 620 }}>
        {both
          ? t("AI explains words in their sentence, answers your questions, reviews each episode you finish, and gives feedback on your speaking. Pick the one to use. Switch whenever you like.")
          : eksigo
            ? t("AI explains words in their sentence, answers your questions, reviews each episode you finish, and gives feedback on your speaking. Everything else in Eksigo works without it.")
            : t("AI explains words in their sentence when you ask, answers your questions about a sentence (like why you missed it), and reviews each episode you finish. It uses your ChatGPT plan. Only the sentence and what you typed are sent, never the audio.")}
      </p>
      <div role={both ? "radiogroup" : undefined} aria-labelledby={both ? "ai" : undefined} style={{ display: "flex", flexDirection: "column", gap: 10, marginTop: 22 }}>
        {eksigo && <EksigoCard eksigo={eksigo} both={both} using={status.using} onPlans={onPlans} />}
        <ChatGptCard chatgpt={chatgpt} both={both} offered={!!eksigo} using={status.using} />
      </div>
      <p className="muted" style={{ fontSize: 12, lineHeight: 1.6, marginTop: 22, paddingTop: 14, borderTop: "1px solid var(--hairline)" }}>
        {t("Explanations are written in {language}, the language of word meanings in Dictionaries.", { language: t(language) })}
        {eksigo && <br />}
        {eksigo &&
          t("Eksigo AI sends the text through our server to DeepSeek, in China, and we don't keep it. ChatGPT gets it straight from your computer. Your recordings are never sent.")}
      </p>
    </section>
  );
}

/** A card's first row. With `pick`, the card is one of two to choose from. */
function Head({ icon, title, badge, bad, text, pick, children }: {
  icon: "eksigo" | "chat";
  title: string;
  badge?: string;
  bad?: boolean;
  text: ReactNode;
  pick?: { on: boolean; disabled: boolean; onPick: () => void };
  children?: ReactNode;
}) {
  const id = useId();
  const words = (
    <div style={{ flexGrow: 1, minWidth: 0 }}>
      <div style={{ display: "flex", alignItems: "center", gap: 8, flexWrap: "wrap" }}>
        <span className="account-row-t" id={id}>
          {title}
        </span>
        {badge && (
          <span className="badge" style={{ height: 20, fontSize: 11 }}>
            <span className={bad ? "dot dot-bad" : "dot dot-ok"} aria-hidden="true" />
            {badge}
          </span>
        )}
      </div>
      <div className="account-row-h" id={`${id}-text`} style={{ marginTop: 3 }}>
        {text}
      </div>
    </div>
  );
  if (pick)
    return (
      <label className="ai-pick">
        <input type="radio" name="ai" className="ai-radio" checked={pick.on} disabled={pick.disabled} onChange={pick.onPick} aria-labelledby={id} aria-describedby={`${id}-text`} />
        {words}
      </label>
    );
  return (
    <div style={{ display: "flex", alignItems: "center", gap: 14 }}>
      <span className="ai-logo" aria-hidden="true">
        <Icon name={icon} size={18} />
      </span>
      {words}
      {children}
    </div>
  );
}

// ---------------------------------------------------------------- Eksigo AI

/** `onPlans`: a plan can be bought, at any time during the trial. */
function EksigoCard({ eksigo, both, using, onPlans }: { eksigo: Eksigo; both: boolean; using: AiStatus["using"]; onPlans?: () => void }) {
  const [opening, setOpening] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const { agreed, source, state, plan } = eksigo;
  const usedUp = state === "used_up";
  const day = eksigo.resetsAt && dayMonth(eksigo.resetsAt);

  // What the learner sees first: what it is, then who gets the text, then it's on.
  const unpaid = !!plan && !plan.paid;
  const text = unpaid
    ? t("Your last payment didn't go through. Update your card to keep using your plan.")
    : usedUp
      ? source === "trial"
        ? t("You've used up the free trial.")
        : using === "chatgpt" && both
          ? t("You've used this month's AI. ChatGPT is used until it starts again.")
          : t("You've used this month's AI.")
      : state === "paused"
        ? t("Paused for now: it's a very busy day. Try again later.")
        : !agreed
          ? t(source === "plan" ? "Your plan works on this computer too." : "Nothing to set up, and no card needed.")
          : source === "trial"
            ? t("You're trying it free. Nothing is charged by itself.")
            : plan
              ? t(plan.interval === "year" ? (plan.renews ? "Yearly plan. Renews on {day}." : "Yearly plan. Ends on {day}.") : plan.renews ? "Monthly plan. Renews on {day}." : "Monthly plan. Ends on {day}.", { day: fullDay(plan.until) })
              : t("It's part of your plan.");
  const badge = unpaid ? t("Paused") : !agreed ? undefined : usedUp ? t("Used up") : state === "paused" ? t("Paused") : both ? (using === "eksigo" ? t("In use") : undefined) : t(source === "trial" ? "Free trial" : "In use");
  const choose = () => {
    setError(null);
    chooseAi("eksigo").catch((e) => setError(String(e)));
  };
  const manage = () => {
    setError(null);
    managePlan().catch((e) => setError(String(e)));
  };
  return (
    <div className="panel ai-card" data-on={(both && using === "eksigo") || undefined}>
      <Head
        icon="eksigo"
        title="Eksigo AI"
        badge={badge}
        bad={unpaid || usedUp || state === "paused"}
        text={text}
        pick={both ? { on: using === "eksigo", disabled: using !== "eksigo" && state !== "ready", onPick: choose } : undefined}
      >
        {!agreed && !opening && !unpaid && (
          <>
            {onPlans && (
              <button type="button" className="btn btn-ghost" style={{ height: 36 }} onClick={onPlans}>
                {t("See plans")}
              </button>
            )}
            {(state === "ready" || state === "sign_in") && (
              <button type="button" className="btn btn-primary" style={{ height: 36, padding: "0 14px" }} onClick={() => setOpening(true)}>
                {t(source === "plan" ? "Use Eksigo AI" : "Try it free")}
              </button>
            )}
          </>
        )}
      </Head>
      {!agreed && opening && !unpaid && <FirstUse signedOut={state === "sign_in"} onCancel={() => setOpening(false)} />}
      {agreed && !unpaid && <Used eksigo={eksigo} day={day} />}
      {(plan || (agreed && onPlans)) && (
        <div className="ai-foot">
          {plan ? (
            <button type="button" className={plan.paid ? "btn btn-sm" : "btn btn-sm btn-primary"} onClick={manage}>
              {t("Manage plan")}
              <Icon name="external" size={12} />
            </button>
          ) : (
            <>
              <span className="account-row-h">{t("Want more? Upgrade any time, for new AI every month.")}</span>
              <button type="button" className="btn btn-sm btn-primary" onClick={onPlans}>
                {t("Upgrade")}
              </button>
            </>
          )}
        </div>
      )}
      {error && (
        <div className="notice notice-error" role="alert" style={{ fontSize: 13 }}>
          {t(error)}
        </div>
      )}
    </div>
  );
}

/** Before anything is sent: who gets the text, and where. Going on is also signing in, when nobody is. */
function FirstUse({ signedOut, onCancel }: { signedOut: boolean; onCancel: () => void }) {
  const { waiting, error: signInError } = useAccount();
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState<string | null>(null);
  const go = async (provider?: "apple" | "google") => {
    setBusy(true);
    setError(null);
    await startEksigo(provider).catch((e) => setError(String(e)));
    setBusy(false);
  };
  const problem = error ?? signInError;
  return (
    <div style={{ display: "flex", flexDirection: "column", gap: 14, borderTop: "1px solid var(--hairline)", paddingTop: 14 }}>
      <p style={{ fontSize: 13, lineHeight: 1.6, color: "var(--ink-muted)" }}>
        {t("The text the AI works on (sentences from your episodes, what you type, and what you say once it's written down) goes through our server to DeepSeek, an AI company in China. We don't keep it. Your recordings are never sent.")}
      </p>
      {waiting ? (
        <SignInWait provider={waiting} />
      ) : signedOut ? (
        <>
          <p className="account-row-h">{t("It needs a free Eksigo account, to count what you use.")}</p>
          <div style={{ display: "flex", gap: 8, flexWrap: "wrap" }}>
            <SignInButtons onPick={go} />
            <button type="button" className="btn btn-ghost" style={{ height: 40 }} onClick={onCancel}>
              {t("Cancel")}
            </button>
          </div>
        </>
      ) : (
        <div style={{ display: "flex", gap: 8 }}>
          <button type="button" className="btn btn-primary" disabled={busy} onClick={() => go()}>
            {t("Continue")}
          </button>
          <button type="button" className="btn btn-ghost" onClick={onCancel}>
            {t("Cancel")}
          </button>
        </div>
      )}
      {problem && (
        <div className="notice notice-error" role="alert" style={{ fontSize: 13 }}>
          {problem}
        </div>
      )}
    </div>
  );
}

function Used({ eksigo, day }: { eksigo: Eksigo; day: string | null }) {
  const id = useId();
  const trial = eksigo.source === "trial";
  return (
    <div>
      <div style={{ display: "flex", gap: 12, fontSize: 13, marginBottom: 8 }}>
        <label htmlFor={id} style={{ color: "var(--ink)" }}>
          {t(trial ? "Free trial used: {n}%" : "AI used this month: {n}%", { n: eksigo.usedPercent })}
        </label>
        <span style={{ marginLeft: "auto", color: "var(--ink-subtle)" }}>{trial ? t("No time limit") : day ? t("Starts again on {day}", { day }) : ""}</span>
      </div>
      <progress id={id} className="ai-used" max={100} value={eksigo.usedPercent} />
    </div>
  );
}

// ---------------------------------------------------------------- ChatGPT

/** `offered`: Eksigo AI is shown too, so the card says whom ChatGPT is for. */
function ChatGptCard({ chatgpt, both, offered, using }: { chatgpt: ChatGpt | null; both: boolean; offered: boolean; using: AiStatus["using"] }) {
  const { waiting, error } = useAi();
  const [busy, setBusy] = useState(false);
  const [problem, setProblem] = useState<string | null>(null);
  const connected = !!chatgpt && !chatgpt.reconnect;
  const who = chatgpt && [chatgpt.email, chatgpt.plan && chatgpt.plan[0].toUpperCase() + chatgpt.plan.slice(1)].filter(Boolean).join(" · ");
  const shown = problem ?? error;
  return (
    <div className="panel ai-card" data-on={(both && using === "chatgpt") || undefined}>
      <Head
        icon="chat"
        title={t("ChatGPT")}
        badge={!connected ? undefined : chatgpt.limited ? t("Limit reached") : t(both && using === "chatgpt" ? "In use" : "Connected")}
        bad={chatgpt?.limited}
        text={
          chatgpt?.reconnect
            ? t("The connection to ChatGPT ended. Connect again to keep using your plan.")
            : both || (offered && connected)
              ? t("Uses your own plan, up to the weekly limit you set in ChatGPT.")
              : offered
                ? t("Already pay for ChatGPT Plus or Pro? Use your plan, with nothing extra to pay. Free accounts don't work.")
                : t("For ChatGPT Plus and Pro; free accounts don't work. Eksigo uses your plan, so there's nothing extra to pay.")
        }
        pick={
          both
            ? {
                on: using === "chatgpt",
                disabled: false,
                onPick: () => {
                  setProblem(null);
                  chooseAi("chatgpt").catch((e) => setProblem(String(e)));
                },
              }
            : undefined
        }
      >
        {!connected && !waiting && (
          <button type="button" className={offered ? "btn" : "btn btn-primary"} style={{ height: 36, padding: "0 14px" }} onClick={connectChatGpt}>
            {t(chatgpt?.reconnect ? "Connect again" : offered ? "Connect ChatGPT" : "Continue with ChatGPT")}
          </button>
        )}
      </Head>

      {waiting && (
        <div role="status" style={{ display: "flex", gap: 14, alignItems: "flex-start", borderTop: "1px solid var(--hairline)", paddingTop: 14 }}>
          <span className="spin" aria-hidden="true" />
          <div style={{ flexGrow: 1 }}>
            <div className="account-row-t">{t("Finish connecting in your browser")}</div>
            <div className="account-row-h">
              {inApp
                ? t("OpenAI's page opened in your browser. Sign in, then allow Eksigo to use your ChatGPT plan. Eksigo carries on here when you're done.")
                : t("In the app, OpenAI's page opens in your browser. Here in the preview, ChatGPT connects after two seconds.")}
            </div>
            <div style={{ display: "flex", gap: 8, marginTop: 12 }}>
              <button type="button" className="btn btn-sm" onClick={() => backend.aiOpenAgain()}>
                <Icon name="external" size={13} />
                {t("Open the page again")}
              </button>
              <button type="button" className="btn btn-sm btn-ghost" onClick={cancelConnect}>
                {t("Cancel")}
              </button>
            </div>
          </div>
        </div>
      )}

      {connected && (
        <div style={{ display: "flex", flexDirection: "column" }}>
          {chatgpt.limited && (
            <div className="ai-warn" role="alert" style={{ marginBottom: 12 }}>
              <Icon name="alert" size={16} />
              <div style={{ flexGrow: 1 }}>
                <div className="account-row-t">{t("ChatGPT's limit is used up for now")}</div>
                <div className="account-row-h" style={{ color: "var(--ink-muted)" }}>
                  {t("It's your plan's limit, or the one you set for Eksigo in ChatGPT. Eksigo checks now and then, and AI comes back by itself. Dictation, looking words up and practice work as usual.")}
                </div>
              </div>
              <button type="button" className="btn btn-sm btn-primary" style={{ flexShrink: 0 }} onClick={() => backend.manageUsage()}>
                {t("Manage usage")}
                <Icon name="external" size={12} />
              </button>
            </div>
          )}
          <div className="ai-kv">
            <span>{t("Account")}</span>
            <b>{who || t("Connected")}</b>
          </div>
          <ModelRow chatgpt={chatgpt} />
          {!offered && (
            <div className="ai-kv">
              <span>{t("Using ChatGPT plan")}</span>
              <b style={{ fontWeight: 400, color: "var(--ink-subtle)" }}>{t("for explanations and reviews, up to the weekly limit you set in ChatGPT")}</b>
            </div>
          )}
          <div style={{ display: "flex", gap: 8, paddingTop: 12, borderTop: "1px solid var(--hairline)" }}>
            {!chatgpt.limited && (
              <button type="button" className="btn btn-sm" onClick={() => backend.manageUsage()}>
                {t("Manage usage")}
                <Icon name="external" size={12} />
              </button>
            )}
            <button
              type="button"
              className="btn btn-sm btn-ghost"
              disabled={busy}
              onClick={async () => {
                setBusy(true);
                await disconnectChatGpt().catch(() => {});
                setBusy(false);
              }}
            >
              {t("Disconnect")}
            </button>
          </div>
        </div>
      )}
      {shown && (
        <div className="notice notice-error" role="alert" style={{ fontSize: 13 }}>
          {shown}
        </div>
      )}
    </div>
  );
}

/** Which of the plan's models answers: Eksigo picks a small one unless the learner picks another. */
function ModelRow({ chatgpt }: { chatgpt: ChatGpt }) {
  const [models, setModels] = useState<AiModel[] | null>(null);
  const [error, setError] = useState<string | null>(null);
  useEffect(() => {
    let live = true;
    backend.aiModels().then(
      (m) => live && setModels(m),
      () => live && setModels([]),
    );
    return () => {
      live = false;
    };
  }, []);
  const current = chatgpt.model;
  const name = (slug: string | null) => models?.find((m) => m.slug === slug)?.name ?? slug;
  const value = chatgpt.chosen && current ? current : "";
  // The one in use stays listed even when the list couldn't be read.
  const listed = models && current && chatgpt.chosen && !models.some((m) => m.slug === current) ? [...models, { slug: current, name: current, small: false }] : (models ?? []);
  return (
    <div className="ai-kv">
      <span>{t("Model")}</span>
      <span style={{ marginLeft: "auto", fontSize: 12 }}>{error ?? t("Small ones are faster and use less of your limit")}</span>
      <select
        className="select"
        style={{ margin: "4px 0", maxWidth: 240 }}
        value={value}
        disabled={models === null}
        onChange={(e) => {
          setError(null);
          setModel(e.target.value || null).catch((err) => setError(String(err)));
        }}
        aria-label={t("Model")}
      >
        <option value="">{t("Automatic")}{!chatgpt.chosen && current ? ` · ${name(current)}` : " " + t("(recommended)")}</option>
        {listed.map((m) => (
          <option key={m.slug} value={m.slug}>
            {m.name}
            {m.small ? " · " + t("faster, uses less") : ""}
          </option>
        ))}
      </select>
    </div>
  );
}
