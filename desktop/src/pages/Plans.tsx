// Settings › AI › the plans: what Eksigo AI costs, then Stripe's page in the browser (DESIGN.md section 6). It can be
// bought at any time, also in the middle of the free trial.

import { useState } from "react";
import type { AiStatus } from "../lib/backend";
import { buyPlan, cancelBuying, useAi } from "../lib/ai";
import { money } from "../lib/format";
import { t } from "../lib/i18n";
import { Icon } from "../components/Icon";

type Eksigo = NonNullable<AiStatus["eksigo"]>;

export function Plans({ eksigo, prices, onBack }: { eksigo: Eksigo; prices: NonNullable<Eksigo["prices"]>; onBack: () => void }) {
  const { buying, buyError } = useAi();
  const [interval, setInterval] = useState<"year" | "month">("year");
  const price = (amount: number) => money(amount, prices.currency);
  const saved = prices.month * 12 - prices.year;
  const plans = [
    {
      id: "year" as const,
      title: t("{price} a year", { price: price(prices.year) }),
      badge: saved > 0 ? t("Save {amount}", { amount: price(saved) }) : null,
      text: t("{price} a month, paid once a year", { price: price(prices.year / 12) }),
    },
    { id: "month" as const, title: t("{price} a month", { price: price(prices.month) }), badge: null, text: t("Paid every month") },
  ];
  return (
    <section aria-labelledby="plans" style={{ maxWidth: 680, display: "flex", flexDirection: "column" }}>
      <h1 id="plans" className="h1">
        Eksigo AI
      </h1>
      <p className="muted" style={{ fontSize: 14, lineHeight: 1.55, marginTop: 8, maxWidth: 620 }}>
        {t("Explanations, episode reviews, Speak and Real Talk. Dictation, listening, looking words up and word practice stay free.")}
      </p>
      <div role="radiogroup" aria-labelledby="plans" style={{ display: "flex", flexDirection: "column", gap: 10, marginTop: 22 }}>
        {plans.map((p) => (
          <label key={p.id} className="panel ai-card ai-plan" data-on={interval === p.id || undefined}>
            <span className="ai-pick">
              <input
                type="radio"
                name="plan"
                className="ai-radio"
                checked={interval === p.id}
                disabled={!!buying}
                onChange={() => setInterval(p.id)}
                aria-labelledby={`plan-${p.id}`}
                aria-describedby={`plan-${p.id}-text`}
              />
              <span style={{ flexGrow: 1, minWidth: 0 }}>
                <span style={{ display: "flex", alignItems: "center", gap: 10, flexWrap: "wrap" }}>
                  <span className="ai-price" id={`plan-${p.id}`}>
                    {p.title}
                  </span>
                  {p.badge && (
                    <span className="badge" style={{ height: 20, fontSize: 11 }}>
                      {p.badge}
                    </span>
                  )}
                </span>
                <span className="account-row-h" id={`plan-${p.id}-text`} style={{ display: "block", marginTop: 3 }}>
                  {p.text}
                </span>
              </span>
            </span>
          </label>
        ))}
      </div>
      <p style={{ fontSize: 13, lineHeight: 1.6, color: "var(--ink-muted)", marginTop: 18 }}>
        {t("Use it on anything you like: every feature counts by what it really costs, so short talks use very little. If you use up a month's AI, it starts again the next month. You're never charged extra.")}
      </p>
      {buying ? (
        <div className="panel" role="status" style={{ display: "flex", gap: 14, alignItems: "flex-start", padding: "16px 20px", marginTop: 18 }}>
          <span className="spin" aria-hidden="true" />
          <div style={{ flexGrow: 1 }}>
            <div className="account-row-t">{t("Finish paying in your browser")}</div>
            <div className="account-row-h">{t("Stripe's payment page opened in your browser. Eksigo AI switches on here by itself once you've paid.")}</div>
            <div style={{ display: "flex", gap: 8, marginTop: 12 }}>
              <button type="button" className="btn btn-sm" onClick={() => buyPlan(buying)}>
                <Icon name="external" size={13} />
                {t("Open the page again")}
              </button>
              <button type="button" className="btn btn-sm btn-ghost" onClick={cancelBuying}>
                {t("Cancel")}
              </button>
            </div>
          </div>
        </div>
      ) : (
        <div style={{ display: "flex", gap: 8, marginTop: 18 }}>
          <button type="button" className="btn btn-primary" style={{ height: 36, padding: "0 14px" }} onClick={() => buyPlan(interval)}>
            {t("Continue to payment")}
            <Icon name="external" size={13} />
          </button>
          <button type="button" className="btn btn-ghost" style={{ height: 36 }} onClick={onBack}>
            {t("Back")}
          </button>
        </div>
      )}
      {buyError && (
        <div className="notice notice-error" role="alert" style={{ fontSize: 13, marginTop: 14 }}>
          {t(buyError)}
        </div>
      )}
      <p className="muted" style={{ fontSize: 12, lineHeight: 1.6, marginTop: 22, paddingTop: 14, borderTop: "1px solid var(--hairline)" }}>
        {t("Payment opens in your browser and is handled by Stripe. Tax may be added. Cancel any time: the AI works until the end of what you paid for.")}
        {!eksigo.agreed && (
          <>
            <br />
            {t("The text the AI works on (sentences from your episodes, what you type, and what you say once it's written down) goes through our server to DeepSeek, an AI company in China. We don't keep it. Your recordings are never sent.")}
          </>
        )}
      </p>
    </section>
  );
}
