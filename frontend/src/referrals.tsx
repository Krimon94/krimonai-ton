import { useEffect, useState } from "react";
import { call, codeOf } from "./api.ts";
import { coins, inTelegram, shareUrl } from "./format.ts";
import { CopyButton } from "./models.tsx";
import { problem } from "./session.ts";
import { say, useT } from "./store.ts";
import { Panel, Spinner } from "./ui.tsx";

interface Answer {
  code: string;
  share_bps: number;
  invited: number;
  active: number;
  paid: { gram: number; usdt: number };
}

/** A folder of files answers only for the files it has, so the code is not a path. */
export const linkOf = (code: string) => "krimonai.ton/?r=" + code;
/** What leaves the page has `http://`: many programs do not open a bare .ton name. A .ton site has no https. */
export const fullLinkOf = (code: string) => "http://" + linkOf(code);

/** S7, and S7b while nobody has come. */
export function Referrals() {
  const t = useT();
  const [got, setGot] = useState<Answer | null>(null);
  const [failed, setFailed] = useState(false);
  const load = () => {
    setFailed(false);
    call<Answer>("GET", "/api/referrals").then(setGot, (e) => {
      setFailed(true);
      say(problem(codeOf(e)));
    });
  };
  useEffect(load, []);
  if (!got)
    return (
      <Panel title={t("referrals")} back="profile">
        {failed ? (
          <button className="btn gray" onClick={load}>
            {t("retry")}
          </button>
        ) : (
          <Spinner />
        )}
      </Panel>
    );
  const share = got.share_bps / 100 + "%";
  const tiles: [string, string][] = [
    [t("invited"), String(got.invited)],
    [t("active30"), String(got.active)],
    [t("paidYou", "USDT"), coins(got.paid.usdt, "usdt").replace(" USDT", "")],
    [t("paidYou", "GRAM"), coins(got.paid.gram, "gram").replace(" GRAM", "")],
  ];
  return (
    <Panel title={t("referrals")} back="profile">
      <p className="sub">{t("refText", share)}</p>
      <div className="list">
        <div className="li">
          <span className="t mono">{linkOf(got.code)}</span>
          {inTelegram(location) ? (
            <a
              className="copy"
              href={shareUrl(fullLinkOf(got.code), t("refInvite"))}
              target="_blank"
              rel="noopener noreferrer"
            >
              {t("share")}
            </a>
          ) : (
            <CopyButton text={fullLinkOf(got.code)} />
          )}
        </div>
      </div>
      {got.invited > 0 ? (
        <>
          <div className="kv">
            {tiles.map(([name, value]) => (
              <div key={name}>
                <b>{value}</b>
                {name}
              </div>
            ))}
          </div>
          <p className="sub">{t("refNote")}</p>
        </>
      ) : (
        <ol className="steps">
          {([1, 2, 3] as const).map((n) => (
            <li key={n}>
              <b>{t(`ref${n}`, share)}</b> {t(`ref${n}Text`)}
            </li>
          ))}
        </ol>
      )}
      {got.share_bps < 400 && (
        <p className="sub payg">
          <b>{t("refLarge")}</b> {t("refLargeText")}{" "}
          <a
            className="link"
            href="https://t.me/krimon"
            target="_blank"
            rel="noopener noreferrer"
          >
            @krimon
          </a>
        </p>
      )}
    </Panel>
  );
}
