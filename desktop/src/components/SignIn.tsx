// Signing in with Apple or Google through the browser: the two buttons, and the wait until it comes back. Used in
// Settings › Account and sync, and where Eksigo AI needs an account.

import { backend, inApp, type Provider } from "../lib/backend";
import { cancelSignIn, providerName } from "../lib/account";
import { t } from "../lib/i18n";
import { Icon } from "./Icon";

export function SignInButtons({ onPick }: { onPick: (p: Provider) => void }) {
  return (
    <>
      <button type="button" className="btn provider provider-apple" onClick={() => onPick("apple")}>
        <AppleLogo />
        {t("Continue with Apple")}
      </button>
      <button type="button" className="btn provider" onClick={() => onPick("google")}>
        <GoogleLogo />
        {t("Continue with Google")}
      </button>
    </>
  );
}

/** The sign-in page is open in the browser. */
export function SignInWait({ provider }: { provider: Provider }) {
  const name = { provider: providerName(provider) };
  return (
    <div className="account-wait" role="status">
      <span className="spin" aria-hidden="true" />
      <div style={{ flexGrow: 1 }}>
        <div className="account-row-t">{t("Finish signing in in your browser")}</div>
        <div className="account-row-h">
          {inApp
            ? t("A {provider} sign-in page opened in your browser. Eksigo carries on here when you're done.", name)
            : t("In the app, a {provider} sign-in page opens in your browser. Here in the preview, you're signed in after two seconds.", name)}
        </div>
        <div style={{ display: "flex", gap: 8, marginTop: 12 }}>
          <button type="button" className="btn btn-sm" onClick={() => backend.openSignInAgain()}>
            <Icon name="upload" size={13} />
            {t("Open the page again")}
          </button>
          <button type="button" className="btn btn-sm btn-ghost" onClick={cancelSignIn}>
            {t("Cancel")}
          </button>
        </div>
      </div>
    </div>
  );
}

function AppleLogo({ size = 16 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" fill="currentColor" aria-hidden="true">
      <path d="M16.4 12.6c0-2.3 1.9-3.4 2-3.5-1.1-1.6-2.8-1.8-3.4-1.8-1.4-.2-2.8.8-3.5.8-.7 0-1.8-.8-3-.8-1.5 0-3 .9-3.8 2.3-1.6 2.8-.4 7 1.2 9.3.8 1.1 1.7 2.4 2.9 2.3 1.2 0 1.6-.7 3-.7s1.8.7 3 .7c1.3 0 2.1-1.1 2.8-2.3.9-1.3 1.3-2.6 1.3-2.6s-2.5-1-2.5-3.7zM14.1 5.8c.6-.8 1.1-1.9 1-3-.9 0-2.1.6-2.7 1.4-.6.7-1.1 1.8-1 2.9 1 .1 2.1-.5 2.7-1.3z" />
    </svg>
  );
}

function GoogleLogo({ size = 16 }: { size?: number }) {
  return (
    <svg width={size} height={size} viewBox="0 0 24 24" aria-hidden="true">
      <path fill="#4285F4" d="M22.5 12.3c0-.8-.1-1.5-.2-2.2H12v4.2h5.9a5 5 0 01-2.2 3.3v2.7h3.5c2.1-1.9 3.3-4.7 3.3-8z" />
      <path fill="#34A853" d="M12 23c3 0 5.5-1 7.3-2.7l-3.5-2.7c-1 .7-2.3 1.1-3.8 1.1-2.9 0-5.4-2-6.3-4.7H2.1v2.8A11 11 0 0012 23z" />
      <path fill="#FBBC05" d="M5.7 14c-.2-.7-.4-1.3-.4-2s.1-1.4.4-2V7.2H2.1a11 11 0 000 9.6z" />
      <path fill="#EA4335" d="M12 5.4c1.6 0 3.1.6 4.2 1.7l3.2-3.2A11 11 0 0012 1 11 11 0 002.1 7.2L5.7 10c.9-2.7 3.4-4.6 6.3-4.6z" />
    </svg>
  );
}
