import { Legal, Social } from "./pages.tsx";
import { wantLogin } from "./session.ts";
import { go, languages, set, useStore, useT } from "./store.ts";
import type { Page } from "./store.ts";
import { Api } from "./keys.tsx";
import { Panel } from "./ui.tsx";

/** What a person can look at before a wallet is connected (Denis, 2026-12-25). Nothing here
 *  asks the gateway for anything of theirs; each page has a button that connects, and after
 *  the login the person lands on the same page, now with everything it has. */
const OPEN = ["profile", "balance", "referrals", "api"];
export const guestPanel = (page: Page) => OPEN.includes(page.name);

export function GuestPanel() {
  const page = useStore((s) => s.page);
  switch (page.name) {
    case "balance":
      return <GuestBalance />;
    case "referrals":
      return <GuestReferrals />;
    case "api":
      return <Api />;
    default:
      return <GuestProfile />;
  }
}

function Connect({ to }: { to: Page }) {
  const t = useT();
  return (
    <button className="btn" onClick={() => wantLogin(to)}>
      {t("connectWallet")}
    </button>
  );
}

function GuestProfile() {
  const t = useT();
  const language = useStore((s) => s.language);
  return (
    <Panel title={t("profile")}>
      <p className="sub">{t("guestProfile")}</p>
      <Connect to={{ name: "profile" }} />
      <div className="list">
        <button className="li" onClick={() => go({ name: "balance" })}>
          <span className="t">
            {t("balance")}
            <small>USDT · GRAM</small>
          </span>
          <span className="chev" />
        </button>
        <button className="li" onClick={() => go({ name: "referrals" })}>
          <span className="t">
            {t("referrals")}
            <small>{t("referralsSub")}</small>
          </span>
          <span className="chev" />
        </button>
        <button className="li" onClick={() => go({ name: "api" })}>
          <span className="t">
            API
            <small>{t("apiSub")}</small>
          </span>
          <span className="chev" />
        </button>
      </div>
      <div className="list">
        <button
          className="li"
          onClick={() => set({ sheet: { name: "language" } })}
        >
          <span className="t">{t("language")}</span>
          <span className="v">
            {languages.find(([l]) => l === language)![1]}
          </span>
          <span className="chev" />
        </button>
        <button className="li" onClick={() => go({ name: "models" })}>
          <span className="t">{t("modelsTitle")}</span>
          <span className="chev" />
        </button>
      </div>
      <Social />
      <Legal />
    </Panel>
  );
}

function GuestBalance() {
  const t = useT();
  return (
    <Panel title={t("balance")} back="profile">
      <div className="big">—</div>
      <p className="sub">{t("guestBalance")}</p>
      <Connect to={{ name: "balance" }} />
      <p className="sub payg">
        <b>{t("paygTitle")}</b> {t("paygText")}
      </p>
    </Panel>
  );
}

function GuestReferrals() {
  const t = useT();
  const share = "2%";
  return (
    <Panel title={t("referrals")} back="profile">
      <p className="sub">{t("refText", share)}</p>
      <ol className="steps">
        {([1, 2, 3] as const).map((n) => (
          <li key={n}>
            <b>{t(`ref${n}`, share)}</b> {t(`ref${n}Text`)}
          </li>
        ))}
      </ol>
      <p className="sub">{t("guestRef")}</p>
      <Connect to={{ name: "referrals" }} />
    </Panel>
  );
}
