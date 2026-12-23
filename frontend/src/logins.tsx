import { useEffect, useState } from "react";
import { call, codeOf } from "./api.ts";
import { deviceTitle } from "./device.ts";
import { problem } from "./session.ts";
import { say, useStore, useT } from "./store.ts";
import { Panel, Spinner } from "./ui.tsx";

interface Login {
  id: number;
  device: string | null;
  created_at: number;
  current: boolean;
}

/** The person's logins, one per device and app, and a way out of each (2026-12-21). */
export function Logins() {
  const t = useT();
  const language = useStore((s) => s.language);
  const [list, setList] = useState<Login[] | null>(null);
  const [failed, setFailed] = useState(false);
  const [busy, setBusy] = useState<number | null>(null);
  const load = () => {
    setFailed(false);
    call<{ data: Login[] }>("GET", "/api/auth/logins").then(
      (a) => setList(a.data),
      (e) => {
        setFailed(true);
        say(problem(codeOf(e)));
      },
    );
  };
  useEffect(load, []);
  const end = (l: Login) => {
    setBusy(l.id);
    call("DELETE", "/api/auth/logins/" + l.id).then(
      () => {
        setList((all) => all && all.filter((x) => x.id !== l.id));
        say(t("loggedOutThere", deviceTitle(l.device) ?? t("someDevice")));
        setBusy(null);
      },
      (e) => {
        // Ended already: it is gone anyway.
        if (codeOf(e) === "not_found") setList((all) => all && all.filter((x) => x.id !== l.id));
        else say(problem(codeOf(e)));
        setBusy(null);
      },
    );
  };
  const day = (s: number) =>
    new Date(s * 1000).toLocaleDateString(language, { day: "numeric", month: "long", year: "numeric" });
  return (
    <Panel title={t("logins")} back="profile">
      <p className="sub">{t("loginsText")}</p>
      {!list ? (
        failed ? (
          <button className="btn gray" onClick={load}>
            {t("retry")}
          </button>
        ) : (
          <Spinner />
        )
      ) : (
        <div className="list">
          {list.map((l) => (
            <div className="li" key={l.id}>
              <span className="t">
                {deviceTitle(l.device) ?? t("someDevice")}
                <small>
                  {l.current ? t("thisDevice") + " · " : ""}
                  {t("loggedInOn", day(l.created_at))}
                </small>
              </span>
              {!l.current && (
                <button className="copy out" disabled={busy === l.id} onClick={() => end(l)}>
                  {t("logOutThere")}
                </button>
              )}
            </div>
          ))}
        </div>
      )}
    </Panel>
  );
}
