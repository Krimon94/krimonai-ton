import { useEffect } from "react";
import { call } from "./api.ts";
import { BalancePanel, History, Ways, Withdraw } from "./balance.tsx";
import { loadBalance, loadModels, refresh } from "./chat.ts";
import { Chats, Delete, DeleteAll, Rename, Sure } from "./chats.tsx";
import { Exit } from "./exit.tsx";
import { GuestPanel, guestPanel } from "./guest.tsx";
import { tail } from "./format.ts";
import { Api, NewKey, RenameKey, Revoke } from "./keys.tsx";
import { Checking, Ended, LogOut, Other, Rules, home } from "./login.tsx";
import { Card, Models, Picker } from "./models.tsx";
import { Document, Profile } from "./pages.tsx";
import { Logins } from "./logins.tsx";
import { Referrals } from "./referrals.tsx";
import { logOutEverywhere, start, tellLanguage, wantLogin } from "./session.ts";
import {
  applyLanguage,
  get,
  go,
  isDark,
  isPanel,
  languages,
  memory,
  set,
  setTheme,
  useStore,
  useT,
} from "./store.ts";
import {
  Both,
  PictureSheet,
  ReceiptSheet,
  Short,
  Talk,
  newChat,
} from "./talk.tsx";
import type { Language } from "./texts.ts";
import { Icon, Logo, Note, Sheet } from "./ui.tsx";

function setLanguage(language: Language) {
  memory.set("language", language);
  set({ language, sheet: null });
  applyLanguage();
  tellLanguage();
  loadModels().catch(() => {});
}

// A guest goes to the start; the wallet is asked for there, when they want to write.
const openNew = () =>
  get().token ? newChat() : go({ name: "chat", id: null });
const openChats = () =>
  get().token ? go({ name: "chats" }) : wantLogin({ name: "chats" });

function Top() {
  const t = useT();
  const language = useStore((s) => s.language);
  const dark = useStore((s) => isDark(s.theme));
  const token = useStore((s) => s.token);
  const account = useStore((s) => s.account);
  const balance = useStore((s) => s.balance);
  // The name linked to the wallet replaces the address on the button and in the profile.
  const dns = account?.dns;
  const title = useStore((s) =>
    s.page.name === "chat" || isPanel(s.page)
      ? s.chats?.find((c) => c.id === s.chat)?.title
      : undefined,
  );
  const inProfile = useStore((s) => s.page.name === "profile");
  return (
    <header className="top">
      <button className="home" onClick={home} aria-label="krimonai.ton">
        <Logo />
      </button>
      <h1 className="title line">{title}</h1>
      {!token && (
        <button
          className="ic"
          onClick={() => setTheme(dark ? "light" : "dark")}
          aria-label={t(dark ? "toLight" : "toDark")}
        >
          <Icon name={dark ? "sun" : "moon"} />
        </button>
      )}
      <button
        className="ic code"
        onClick={() => set({ sheet: { name: "language" } })}
        aria-label={t("language")}
      >
        {language.toUpperCase()}
      </button>
      {balance?.total_usd && (
        <button
          className="pill money"
          aria-label={t("balance") + " $" + balance.total_usd}
          onClick={() => go({ name: "balance" })}
        >
          ${balance.total_usd}
        </button>
      )}
      {account ? (
        <button
          className={dns ? "pill named" : "pill"}
          aria-label={t("profile")}
          aria-expanded={inProfile}
          onClick={() =>
            inProfile
              ? go({ name: "chat", id: get().chat })
              : go({ name: "profile" })
          }
        >
          {dns ?? tail(account.address)}
        </button>
      ) : (
        // A guest sees the profile pages too; the wallet is asked for on them (Denis, 2026-12-25).
        !token && (
          <button
            className="pill accent"
            aria-label={t("profile")}
            aria-expanded={inProfile}
            onClick={() =>
              inProfile
                ? go({ name: "chat", id: get().chat })
                : go({ name: "profile" })
            }
          >
            {t("profile")}
          </button>
        )
      )}
    </header>
  );
}

function Guest() {
  const t = useT();
  return (
    <>
      <div className="mid">
        <div className="hero">
          <div className="orbit">
            <Logo />
          </div>
          <p>
            {t("hero1")}
            <br />
            {t("hero2")}
            <br />
            {t("hero3")}
          </p>
          <button className="link" onClick={() => go({ name: "models" })}>
            {t("seeModels")} ›
          </button>
        </div>
      </div>
      <div className="write locked">
        <div className="input" aria-hidden="true">
          <div className="ph">{t("type")}</div>
          <div className="bar">
            <span className="tap">
              <Icon name="clip" />
            </span>
            <span className="pill">{t("model")}</span>
            <span className="grow" />
            <span className="sendb off">
              <Icon name="arrow" />
            </span>
          </div>
        </div>
        <button className="lockbadge" onClick={() => wantLogin()}>
          {t("connectToStart")}
        </button>
        <p className="foot">{t("mistakes")}</p>
      </div>
    </>
  );
}

function LanguageSheet() {
  const t = useT();
  const language = useStore((s) => s.language);
  return (
    <Sheet title={t("language")}>
      <div className="list">
        {languages.map(([code, name]) => (
          <button
            className="li"
            key={code}
            lang={code}
            onClick={() => setLanguage(code)}
          >
            <span className="t">{name}</span>
            {code === language && <Icon name="check" />}
          </button>
        ))}
      </div>
    </Sheet>
  );
}

/** S10 and S10b. While the service is away, the page asks for it every 5 seconds. */
function Trouble() {
  const t = useT();
  const online = useStore((s) => s.online);
  const down = useStore((s) => s.down);
  const ready = online && !down;
  const leaving = useStore((s) => s.page.name === "exit");
  useEffect(() => {
    if (ready) return;
    const timer = setInterval(
      () => call("GET", "/api/terms").catch(() => {}),
      5000,
    );
    return () => clearInterval(timer);
  }, [ready]);
  if (ready) return null;
  return (
    <div className={"banner" + (online ? "" : " calm")} role="status">
      <b>{t(online ? "down" : "offline")}</b>{" "}
      {t(online ? "downText" : "offlineText")}
      {online && !leaving && (
        <div>
          <button className="copy" onClick={() => go({ name: "exit" })}>
            {t("exit")}
          </button>
        </div>
      )}
    </div>
  );
}

function Content() {
  const page = useStore((s) => s.page);
  const token = useStore((s) => s.token);
  const ended = useStore((s) => s.ended);
  if (page.name === "models") return <Models />;
  if (page.name === "exit") return <Exit />;
  if (page.name === "terms" || page.name === "privacy")
    return <Document name={page.name} />;
  if (!token) {
    if (ended) return <Ended address={ended} />;
    if (guestPanel(page))
      return (
        <div className="body">
          <div className="talk">
            <Guest />
          </div>
          <GuestPanel />
        </div>
      );
    return <Guest />;
  }
  if (page.name === "chats") return <Chats />;
  return (
    <div className="body">
      <Talk />
      {page.name === "profile" && <Profile />}
      {page.name === "balance" && <BalancePanel />}
      {page.name === "history" && <History />}
      {page.name === "api" && <Api />}
      {page.name === "referrals" && <Referrals />}
      {page.name === "logins" && <Logins />}
    </div>
  );
}

function Over() {
  const t = useT();
  const sheet = useStore((s) => s.sheet);
  switch (sheet?.name) {
    case undefined:
      return null;
    case "language":
      return <LanguageSheet />;
    case "rules":
      return <Rules changed={sheet.changed} />;
    case "checking":
      return <Checking />;
    case "other":
      return <Other {...sheet} />;
    case "logout":
      return <LogOut />;
    case "logoutEverywhere":
      return (
        <Sure
          title={t("everywhereTitle")}
          text={t("everywhereText")}
          name={t("everywhere")}
          yes={logOutEverywhere}
        />
      );
    case "rename":
      return <Rename chat={sheet.chat} />;
    case "delete":
      return <Delete chat={sheet.chat} />;
    case "deleteAll":
      return <DeleteAll />;
    case "picker":
      return <Picker />;
    case "model":
      return <Card model={sheet.model} from={sheet.from} />;
    case "short":
      return <Short needed={sheet.needed} />;
    case "both":
      return <Both {...sheet} />;
    case "receipt":
      return <ReceiptSheet receipt={sheet.receipt} />;
    case "picture":
      return <PictureSheet src={sheet.src} file={sheet.file} />;
    case "withdraw":
      return <Withdraw channel={sheet.channel} />;
    case "ways":
      return <Ways channel={sheet.channel} />;
    case "newKey":
      return <NewKey title={sheet.title} secret={sheet.secret} />;
    case "renameKey":
      return <RenameKey k={sheet.key} />;
    case "sure":
      return <Sure {...sheet} name={sheet.button} />;
    case "revoke":
      return <Revoke k={sheet.key} />;
  }
}

export function App() {
  const t = useT();
  const token = useStore((s) => s.token);
  const page = useStore((s) => s.page);
  const chat = useStore((s) => s.chat);
  const covered = useStore((s) => !!s.sheet);
  const ended = useStore((s) => s.ended);
  const down = useStore((s) => s.down);
  useEffect(() => void start(), []);
  // A chat was opened, or the service came back: load what is missing.
  useEffect(() => void refresh(), [chat, down]);
  // Money on its way: look often until it arrives.
  const coming = useStore((s) => s.pending.some((p) => p.step !== "second"));
  useEffect(() => {
    if (!coming || down) return;
    const timer = setInterval(() => loadBalance().catch(() => {}), 4000);
    return () => clearInterval(timer);
  }, [coming, down]);
  return (
    <div
      className={
        "app" +
        (isPanel(page) && (token || (!ended && guestPanel(page)))
          ? " with-panel"
          : "")
      }
    >
      <aside className="side">
        <button className="home" onClick={home} aria-label="krimonai.ton">
          <Logo />
        </button>
        <button className="side-new" onClick={openNew}>
          <Icon name="plus" />
          {t("newChat")}
        </button>
        {token && <Chats side />}
        <button
          className="side-models link"
          onClick={() => go({ name: "models" })}
        >
          {t("modelsTitle")}
        </button>
      </aside>
      <main>
        <Top />
        <nav className="tabs">
          <button onClick={openNew}>{t("newChat")}</button>
          <button
            className={page.name === "chats" && token ? "on" : ""}
            onClick={openChats}
          >
            {t("chats")}
          </button>
        </nav>
        <Trouble />
        <Content />
      </main>
      <Over />
      {!covered && <Note />}
    </div>
  );
}
