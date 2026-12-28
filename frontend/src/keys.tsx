import { useEffect, useState } from "react";
import { API_URL, call, codeOf, type ApiKey } from "./api.ts";
import { NameSheet, Sure, useWork } from "./chats.tsx";
import { cut } from "./format.ts";
import { CopyButton } from "./models.tsx";
import { problem, wantLogin } from "./session.ts";
import { get, say, set, useStore, useT } from "./store.ts";
import { Icon, Panel, Sheet, Spinner, useAway } from "./ui.tsx";

/** user-journey 3b */
const LONGEST = 32;
const TYPE = "Chat Completions";

const change = (f: (keys: ApiKey[]) => ApiKey[]) =>
  set((s) => ({ keys: s.keys && f(s.keys) }));

/** S8. Keys spend from the same money as the site. */
export function Api() {
  const t = useT();
  const keys = useStore((s) => s.keys);
  // Without a wallet the page shows what the API is; keys come after the login.
  const guest = useStore((s) => !s.token);
  const [failed, setFailed] = useState(false);
  const [name, setName] = useState("");
  const [busy, work] = useWork();
  const load = () => {
    setFailed(false);
    const { token } = get();
    call<{ keys: ApiKey[] }>("GET", "/api/keys").then(
      ({ keys }) => get().token === token && set({ keys }),
      (e) => {
        setFailed(true);
        say(problem(codeOf(e)));
      },
    );
  };
  useEffect(() => {
    if (!guest) load();
  }, [guest]);
  const clean = name.trim().replace(/\s+/g, " ");
  const card: [string, string][] = [
    [t("baseUrl"), API_URL],
    [t("apiType"), TYPE],
  ];
  return (
    <Panel title="API" back="profile">
      <p className="sub">{t("apiText")}</p>
      <h3 className="sec">{t("keys")}</h3>
      {guest ? (
        <>
          <p className="sub">{t("guestKeys")}</p>
          <button
            className="btn"
            onClick={() => wantLogin({ name: "api" })}
          >
            {t("connectWallet")}
          </button>
        </>
      ) : (
        <>
          <form
            className="newkey"
            onSubmit={(e) => {
              e.preventDefault();
              if (!clean || busy) return;
              work(async () => {
                const { key, ...made } = await call<ApiKey & { key: string }>(
                  "POST",
                  "/api/keys",
                  { name: clean },
                );
                change((keys) => [made, ...keys]);
                set({ sheet: { name: "newKey", title: made.name, secret: key } });
                setName("");
              }, true);
            }}
          >
            <label className="field">
              <input
                value={name}
                onChange={(e) => setName(cut(e.target.value, LONGEST))}
                placeholder={t("keyName")}
                aria-label={t("keyName")}
                autoComplete="off"
              />
            </label>
            <button className="btn" disabled={!clean || busy}>
              {t("create")}
            </button>
          </form>
          {!keys && !failed && <Spinner />}
          {!keys && failed && (
            <button className="btn gray" onClick={load}>
              {t("retry")}
            </button>
          )}
          {keys && !keys.length && <p className="sub">{t("noKeys")}</p>}
          {!!keys?.length && (
            <div className="list">
              {keys.map((k) => (
                <Row key={k.id} k={k} />
              ))}
            </div>
          )}
        </>
      )}
      <h3 className="sec">{t("connection")}</h3>
      <div className="list">
        {card.map(([name, value]) => (
          <div className="li" key={name}>
            <span className="t">
              {name}
              <small className="mono">{value}</small>
            </span>
            <CopyButton text={value} />
          </div>
        ))}
      </div>
      {!guest && <p className="sub">{t("keyOnce")}</p>}
      <p className="sub payg">
        <b>krimonai.ton × Dictator × Telegram.</b> {t("dictator")}
      </p>
    </Panel>
  );
}

function Row({ k }: { k: ApiKey }) {
  const t = useT();
  const language = useStore((s) => s.language);
  const [menu, setMenu] = useState(false);
  useAway(menu, () => setMenu(false));
  const used = k.last_used_at && new Date(k.last_used_at * 1000);
  const when = !used
    ? t("neverUsed")
    : used.toDateString() === new Date().toDateString()
      ? t("usedToday")
      : t(
          "usedOn",
          used.toLocaleDateString(language, {
            day: "numeric",
            month: "short",
            year: "numeric",
          }),
        );
  return (
    <div className="li with-menu">
      <span className="t keyrow">
        {k.name}
        <small>
          <span className="mono">sk-kai-…{k.ending}</span> · {when}
        </small>
      </span>
      <button
        className="dots"
        aria-label={t("more")}
        aria-expanded={menu}
        onClick={() => setMenu(!menu)}
      >
        <Icon name="more" />
      </button>
      {menu && (
        <div className="menu">
          <button
            onClick={() => (
              setMenu(false),
              set({ sheet: { name: "renameKey", key: k } })
            )}
          >
            {t("rename")}
          </button>
          <button
            className="danger"
            onClick={() => (
              setMenu(false),
              set({ sheet: { name: "revoke", key: k } })
            )}
          >
            {t("revoke")}
          </button>
        </div>
      )}
    </div>
  );
}

/** S8b: the only time the key is on a screen. It is nowhere else on the device. */
export function NewKey({ title, secret }: { title: string; secret: string }) {
  const t = useT();
  const all = `${t("baseUrl")}: ${API_URL}\n${t("apiType")}: ${TYPE}\n${t("apiKey")}: ${secret}`;
  return (
    <Sheet title={t("newKey", title)} firm>
      <div className="list">
        <div className="li">
          <span className="t mono">{secret}</span>
          <CopyButton text={secret} />
        </div>
      </div>
      <p className="sub">
        <b>{t("copyNow")}</b> {t("copyNowText")}
      </p>
      <CopyButton text={all} name={t("copyAll")} className="btn" />
      <button className="btn gray" onClick={() => set({ sheet: null })}>
        {t("done")}
      </button>
    </Sheet>
  );
}

export function RenameKey({ k }: { k: ApiKey }) {
  const t = useT();
  const save = async (name: string) => {
    await call("PATCH", `/api/keys/${k.id}`, { name });
    change((keys) => keys.map((o) => (o.id === k.id ? { ...o, name } : o)));
    set({ sheet: null });
  };
  return (
    <NameSheet
      title={t("renameKey")}
      value={k.name}
      longest={LONGEST}
      save={save}
    />
  );
}

export function Revoke({ k }: { k: ApiKey }) {
  const t = useT();
  const yes = async () => {
    await call("DELETE", `/api/keys/${k.id}`);
    change((keys) => keys.filter((o) => o.id !== k.id));
    set({ sheet: null });
  };
  return (
    <Sure
      title={t("revokeTitle", k.name)}
      text={t("revokeText")}
      name={t("revoke")}
      yes={yes}
    />
  );
}
