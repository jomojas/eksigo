// The way to AI from the pages that need it (Speak, Real Talk): Settings › AI, where there are two to pick from, or
// straight to connecting ChatGPT when that is the only one offered.

import { useNavigate } from "react-router";
import { cancelConnect, connectChatGpt, SETTINGS_AI, useAi } from "../lib/ai";
import { t } from "../lib/i18n";

export function SetUpAi() {
  const { status, waiting, error } = useAi();
  const navigate = useNavigate();
  return (
    <>
      <div style={{ display: "flex", gap: 8, alignItems: "center" }}>
        {waiting ? (
          <>
            <span className="spin spin-sm" aria-hidden="true" />
            <span style={{ fontSize: 13 }}>{t("Finish connecting in your browser…")}</span>
            <button type="button" className="btn btn-sm btn-ghost" onClick={cancelConnect}>
              {t("Cancel")}
            </button>
          </>
        ) : status?.eksigo ? (
          <button type="button" className="btn btn-primary" onClick={() => navigate(SETTINGS_AI)}>
            {t("Set up AI")}
          </button>
        ) : (
          <button type="button" className="btn btn-primary" onClick={connectChatGpt}>
            {t("Connect ChatGPT")}
          </button>
        )}
      </div>
      {error && <p style={{ fontSize: 13, color: "var(--semantic-error)" }}>{t(error)}</p>}
    </>
  );
}
