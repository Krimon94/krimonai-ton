import { useState } from "react";
import { brief } from "./format.ts";
import { logOut, rulesAccepted, wantLogin } from "./session.ts";
import {
  go,
  set,
  setGptClaude,
  useStore,
  useT,
  type Sheet as Sheets,
} from "./store.ts";
import { TEXTS } from "./texts.ts";
import { Empty, Icon, Sheet, Spinner } from "./ui.tsx";

/** S1a, before every login. All boxes start empty; the third (GPT and Claude) is optional. */
export function Rules({ changed }: { changed: boolean }) {
  const t = useT();
  const language = useStore((s) => s.language);
  const [may, setMay] = useState(false);
  const [accepted, setAccepted] = useState(false);
  // Every login asks again, like the other boxes; the profile can change it later.
  const [gptClaude, setWant] = useState(false);
  const [why, setWhy] = useState(false);
  const [busy, setBusy] = useState(false);
  // The sentence has two links in it.
  const parts = TEXTS[language].accept.split(/(\{\d\})/);
  const page = (name: "terms" | "privacy") => (
    <a
      className="link"
      key={name}
      href={"#/" + name}
      target="_blank"
      rel="noopener"
    >
      {t(name)}
    </a>
  );
  return (
    <Sheet title={t("rulesTitle")}>
      <p className="sub">{t(changed ? "rulesNew" : "rulesSub")}</p>
      <label className="agree">
        <input
          type="checkbox"
          checked={may}
          onChange={(e) => setMay(e.target.checked)}
        />
        <span>
          <b>{t("may")}</b>
          <ul>
            <li>{t("may1")}</li>
            <li>{t("may2")}</li>
            <li>{t("may3")}</li>
            <li>{t("may4")}</li>
          </ul>
        </span>
      </label>
      <label className="agree">
        <input
          type="checkbox"
          checked={accepted}
          onChange={(e) => setAccepted(e.target.checked)}
        />
        <span>
          {parts.map((p) =>
            p === "{0}" ? page("terms") : p === "{1}" ? page("privacy") : p,
          )}
        </span>
      </label>
      <label className="agree">
        <input
          type="checkbox"
          checked={gptClaude}
          onChange={(e) => setWant(e.target.checked)}
        />
        <span>
          <b>{t("gptClaudeWant")}</b>{" "}
          <span className="nowrap">
            <small>({t("optional")})</small>
            <GptClaudeWhy open={why} toggle={() => setWhy(!why)} />
          </span>
          {why && <GptClaudeReasons />}
        </span>
      </label>
      <p className="sub">{t("rulesEnd")}</p>
      <button
        className="btn"
        disabled={!may || !accepted || busy}
        onClick={() => {
          setBusy(true);
          setGptClaude(gptClaude);
          rulesAccepted(changed);
        }}
      >
        {t("continue")}
      </button>
      {!changed && <p className="sub center">{t("signSub")}</p>}
    </Sheet>
  );
}

/** Why GPT and Claude ask for the country, behind an (i). */
export function GptClaudeWhy({
  open,
  toggle,
}: {
  open: boolean;
  toggle: () => void;
}) {
  const t = useT();
  return (
    <button
      type="button"
      className="why"
      aria-expanded={open}
      aria-label={t("gptClaudeWhyTitle")}
      onClick={(e) => {
        e.preventDefault();
        toggle();
      }}
    >
      <Icon name="info" />
    </button>
  );
}

export function GptClaudeReasons() {
  const t = useT();
  return (
    <ul className="reasons">
      <li>{t("gptClaudeWhy1")}</li>
      <li>{t("gptClaudeWhy2")}</li>
      <li>{t("gptClaudeWhy3")}</li>
      <li>{t("gptClaudeWhy4")}</li>
    </ul>
  );
}

export function Checking() {
  const t = useT();
  return (
    <Sheet onClose={() => {}}>
      <div className="wait">
        <Spinner />
        <h2>{t("checking")}</h2>
      </div>
    </Sheet>
  );
}

/** S1d. Nothing goes to the gateway until the person chooses. */
export function Other({
  address,
  go: use,
  back,
}: Extract<Sheets, { name: "other" }>) {
  const t = useT();
  const ended = useStore((s) => s.ended) ?? "";
  return (
    <Sheet title={t("otherTitle")}>
      <p className="sub">{t("otherSub")}</p>
      <div className="list">
        <div className="li">
          <span className="t">{brief(ended)}</span>
          <span className="tag">{t("thisAccount")}</span>
        </div>
        <div className="li">
          <span className="t">
            {brief(address)}
            <small>{t("nowConnected")}</small>
          </span>
        </div>
      </div>
      <button className="btn" onClick={back}>
        {t("connectIt", brief(ended))}
      </button>
      <button className="btn gray" onClick={use}>
        {t("useInstead", brief(address))}
      </button>
    </Sheet>
  );
}

/** S1e. */
export function Ended({ address }: { address: string }) {
  const t = useT();
  return (
    <div className="mid">
      <Empty icon="lock" title={t("endedTitle")}>
        <p>{t("endedText", brief(address))}</p>
        <button className="btn" onClick={() => wantLogin()}>
          {t("connectIt", brief(address))}
        </button>
        <button
          className="link"
          onClick={() => {
            logOut();
            wantLogin();
          }}
        >
          {t("useOther")}
        </button>
      </Empty>
    </div>
  );
}

export function LogOut() {
  const t = useT();
  return (
    <Sheet title={t("logOutTitle")}>
      <p className="sub">{t("logOutText")}</p>
      <button className="btn red" onClick={logOut}>
        {t("logOut")}
      </button>
      <button
        className="btn gray"
        onClick={() => set({ sheet: { name: "logoutEverywhere" } })}
      >
        {t("everywhere")}
      </button>
      <button className="btn gray" onClick={() => set({ sheet: null })}>
        {t("cancel")}
      </button>
    </Sheet>
  );
}

export const home = () => go({ name: "chat", id: null });
