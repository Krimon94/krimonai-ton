import telegram from "./telegram.svg";
import { useEffect, useState } from "react";
import Markdown from "react-markdown";
import remarkGfm from "remark-gfm";
import { ends, friendly } from "./format.ts";
import { forPeople } from "./legal.ts";
import {
  go,
  languages,
  set,
  setGptClaude,
  setTheme,
  useStore,
  useT,
  type ThemeWish,
} from "./store.ts";
import { GptClaudeReasons, GptClaudeWhy } from "./login.tsx";
import { Panel, Spinner } from "./ui.tsx";

// Tables, such as the one in Privacy 2.1.
const gfm = [remarkGfm];

/** S6. */
/** The project's repository (private for now: it opens only for those who may see it). */
const GITHUB = "https://github.com/Krimon94/krimonai-ton";

/** The English channel. Inside Telegram's own browser `tg://` opens the channel in the app;
 * everywhere else the ordinary link. */
function telegramLink() {
  return /Telegram/i.test(navigator.userAgent)
    ? "tg://resolve?domain=krimonai"
    : "https://t.me/krimonai";
}

/** GitHub and Telegram: shown to everybody, also before a wallet is connected. */
export function Social() {
  return (
    <div className="social">
      <a
        href={GITHUB}
        target="_blank"
        rel="noopener noreferrer"
        aria-label="GitHub"
        title="GitHub"
      >
        <span className="github" aria-hidden="true" />
      </a>
      <a
        href={telegramLink()}
        target="_blank"
        rel="noopener noreferrer"
        aria-label="Telegram: @krimonai"
        title="@krimonai"
      >
        <img src={telegram} alt="" width="28" height="28" />
      </a>
    </div>
  );
}

export function Legal() {
  const t = useT();
  return (
    <p className="sub center docs">
      <a className="link" href="#/terms">
        {t("terms")}
      </a>{" "}
      ·{" "}
      <a className="link" href="#/privacy">
        {t("privacy")}
      </a>
    </p>
  );
}

export function Profile() {
  const t = useT();
  const account = useStore((s) => s.account);
  const balance = useStore((s) => s.balance);
  const theme = useStore((s) => s.theme);
  const gptClaude = useStore((s) => s.gptClaude);
  const [why, setWhy] = useState(false);
  const language = useStore((s) => s.language);
  const themes: [ThemeWish, string][] = [
    ["system", t("themeSystem")],
    ["light", t("themeLight")],
    ["dark", t("themeDark")],
  ];
  if (!account)
    return (
      <Panel title={t("profile")}>
        <Spinner />
      </Panel>
    );
  const address = friendly(account.address);
  const name = account.dns;
  return (
    <Panel title={t("profile")}>
      <div className="address">
        {name ? (
          <span className="mono" title={address}>
            {name} ({ends(account.address)})
          </span>
        ) : (
          <span className="mono" title={address}>
            {ends(account.address)}
          </span>
        )}
      </div>
      <div className="list">
        <button className="li" onClick={() => go({ name: "balance" })}>
          <span className="t">
            {t("balance")}
            <small>USDT · GRAM</small>
          </span>
          <span className="v">
            {balance?.total_usd && "$" + balance.total_usd}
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
        <div className="li">
          <span className="t">
            {t("gptClaudeTitle")}
            <small>{t("gptClaudeSub")}</small>
          </span>
          <GptClaudeWhy open={why} toggle={() => setWhy(!why)} />
          <button
            className="toggle"
            role="switch"
            aria-checked={gptClaude}
            aria-label={t("gptClaudeTitle")}
            onClick={() => setGptClaude(!gptClaude)}
          />
        </div>
        {why && (
          <div className="li">
            <GptClaudeReasons />
          </div>
        )}
      </div>
      <p className="sub">{t("theme")}</p>
      <div className="seg" role="group" aria-label={t("theme")}>
        {themes.map(([wish, name]) => (
          <button
            key={wish}
            aria-pressed={wish === theme}
            onClick={() => setTheme(wish)}
          >
            {name}
          </button>
        ))}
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
        <button className="li" onClick={() => go({ name: "logins" })}>
          <span className="t">
            {t("logins")}
            <small>{t("loginsSub")}</small>
          </span>
          <span className="chev" />
        </button>
        <button
          className="li"
          onClick={() => set({ sheet: { name: "deleteAll" } })}
        >
          <span className="t">{t("deleteAll")}</span>
          <span className="chev" />
        </button>
      </div>
      <button
        className="btn red"
        onClick={() => set({ sheet: { name: "logout" } })}
      >
        {t("logOut")}
      </button>
      <Social />
      <Legal />
    </Panel>
  );
}

const DOCS = {
  terms: {
    en: () => import("../../docs/legal/terms.en.md?raw"),
    ru: () => import("../../docs/legal/terms.ru.md?raw"),
  },
  privacy: {
    en: () => import("../../docs/legal/privacy.en.md?raw"),
    ru: () => import("../../docs/legal/privacy.ru.md?raw"),
  },
};

/** S13 and S14: the drafts as they are in docs/legal. There is no Chinese text yet. */
export function Document({ name }: { name: "terms" | "privacy" }) {
  const t = useT();
  const language = useStore((s) => (s.language === "ru" ? "ru" : "en"));
  const [text, setText] = useState<string | null>(null);
  useEffect(() => {
    let here = true;
    setText(null);
    DOCS[name][language]().then(
      (m) => here && setText(forPeople(m.default)),
      () => here && setText(t("e_unreachable")),
    );
    return () => void (here = false);
  }, [name, language]);
  return (
    <div className="mid">
      <div className="column page text doc" lang={language}>
        {text === null ? (
          <Spinner />
        ) : (
          <Markdown remarkPlugins={gfm}>{text}</Markdown>
        )}
      </div>
    </div>
  );
}
