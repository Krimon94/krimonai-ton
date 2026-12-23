import { useEffect, useRef, useState } from "react";
import { seconds, useClock, useLeft } from "./balance.tsx";
import type { Asset, Channel } from "./api.ts";
import type { Contract } from "./contract.ts";
import { brief, coins, friendly, rawOf } from "./format.ts";
import {
  complain,
  contracts,
  expect,
  explorer,
  finished,
  forget,
  gasOf,
  leaving,
  payout,
  read,
  step,
  type Known,
  type Step,
} from "./money.ts";
import { go, set, useStore, useT } from "./store.ts";
import { Coin, Icon, Sheet, Spinner, label } from "./ui.tsx";

/** A working service sends the money by itself; after this many seconds we stop waiting for it. */
const ITSELF = 120;

interface Sent {
  /** The state in which the message was sent: we wait until it changes. */
  from: string;
  at: number;
}
interface Wish {
  what: string;
  which: Step;
  on: { id: string; asset: Asset; c: Contract }[];
}
const stateOf = (c: Contract) => c.stage + c.unpaid;

/** S11 and S12: the withdrawal that needs the site, the wallet and the contract only.
 *  It works for guests too: without the service nobody can log in. */
export function Exit() {
  const t = useT();
  useStore((s) => s.account); // the list belongs to the account
  const balance = useStore((s) => s.balance);
  const down = useStore((s) => s.down);
  const [seen, setSeen] = useState<Record<string, Contract>>({});
  const [sent, setSent] = useState<Record<string, Sent>>({});
  const [busy, setBusy] = useState<string | null>(null);
  /** Told in plain words first: the wallet can only show a transfer to a contract. */
  const [wish, setWish] = useState<Wish | null>(null);
  useClock(1_000);
  const known = contracts();
  const [pasted, setPasted] = useState<string | null>(null);
  const [text, setText] = useState("");
  const [wrong, setWrong] = useState(false);
  /** Ended before this visit. What ends now stays where the person is looking. */
  const [past, setPast] = useState(() =>
    known.filter((k) => k.done && k.back !== undefined),
  );
  const list: (Omit<Known, "asset"> & { asset: Asset | null })[] = known.filter(
    (k) => !past.some((p) => p.id === k.id),
  );
  if (pasted && !known.some((k) => k.id === pasted))
    list.unshift({ id: pasted, asset: null });
  const listed = (id: string) =>
    balance && !down
      ? (balance.channels.find((c) => c.id === id) ?? null)
      : undefined;
  const waits = (id: string) => {
    const [c, s] = [seen[id], sent[id]];
    return !!c && !!s && s.from === stateOf(c) && seconds() < s.at + 180;
  };
  const all = list.flatMap(({ id, asset }) => {
    const c = seen[id];
    const coin = c?.asset ?? asset;
    return c && coin && !waits(id) ? [{ id, asset: coin, c }] : [];
  });
  const openOnes = all.filter(({ c }) => c.stage === "open");
  const readyOnes = all.filter(
    ({ id, c }) =>
      c.stage === "closing" && seconds() >= c.ready + (listed(id) ? ITSELF : 0),
  );

  const act = async ({ what, which, on }: Wish) => {
    setWish(null);
    setBusy(what);
    try {
      await step(on, which);
      if (which === "start")
        on.forEach(({ id, asset, c }) => leaving(id, asset, c.rest));
      const at = seconds();
      setSent((old) => ({
        ...old,
        ...Object.fromEntries(
          on.map(({ id, c }) => [id, { from: stateOf(c), at }]),
        ),
      }));
      set({ note: null });
    } catch (e) {
      complain(e);
    }
    setBusy(null);
  };
  const together = (which: Step, name: string, on: typeof all) =>
    on.length > 1 && (
      <button
        className="btn"
        disabled={!!busy}
        onClick={() => setWish({ what: "all", which, on: on.slice(0, 4) })}
      >
        {busy === "all" ? <Spinner /> : name}
      </button>
    );
  return (
    <div className="mid">
      <div className="column page exit">
        <h2>{t("exit")}</h2>
        <p className="sub">{t("exitIntro")}</p>
        {list.map((k) => (
          <Way
            key={k.id}
            id={k.id}
            known={k.asset}
            kept={k.back}
            alone={list.length === 1 || k.id === pasted}
            listed={listed(k.id)}
            seen={seen[k.id] ?? null}
            onSeen={(c) => setSeen((old) => ({ ...old, [k.id]: c }))}
            waiting={waits(k.id)}
            busy={busy}
            act={(which, asset, c) => {
              const one = { what: k.id, which, on: [{ id: k.id, asset, c }] };
              if (which === "start" || which === "finish") setWish(one);
              else act(one);
            }}
          />
        ))}
        {together("start", t("exitStartAll"), openOnes)}
        {together("finish", t("exitGetAll"), readyOnes)}
        <ol className="steps">
          {([1, 2, 3, 4] as const).map((n) => (
            <li key={n} className={n === 4 ? "plain" : ""}>
              <b>{t(`exit${n}`)}</b> {t(`exit${n}Text`)}
            </li>
          ))}
        </ol>
        {balance?.channels.some((c) => c.stage === "open") && (
          <button className="btn gray" onClick={() => go({ name: "balance" })}>
            {t("exitNormal")}
          </button>
        )}
        {past.length > 0 && (
          <details className="past">
            <summary>{t("pastReturns", past.length)}</summary>
            {past.map((k) => (
              <Paid
                key={k.id}
                id={k.id}
                link={k.link}
                text={t("returned", coins(k.back!, k.asset))}
                close={() => {
                  forget(k.id);
                  setPast((old) => old.filter((p) => p.id !== k.id));
                }}
              />
            ))}
          </details>
        )}
        <details>
          <summary>{t("exitWords")}</summary>
          <p className="sub">{t("exitWordsText")}</p>
          <ol className="steps">
            <li>{t("exitWords1", "Return krimonai.ton")}</li>
            <li>{t("exitWords2")}</li>
            <li>{t("exitWords3")}</li>
          </ol>
        </details>
        <details open={!known.length}>
          <summary>{t("exitAddress")}</summary>
          <p className="sub">{t("exitUnknown")}</p>
          <form
            onSubmit={(e) => {
              e.preventDefault();
              const raw = rawOf(text);
              setWrong(!raw);
              if (raw) setPasted(raw);
            }}
          >
            <label className="field">
              <input
                value={text}
                onChange={(e) => setText(e.target.value)}
                placeholder="EQ…"
                aria-label={t("exitAddress")}
                spellCheck={false}
                autoCapitalize="off"
                autoComplete="off"
              />
              <button className="copy">{t("exitShow")}</button>
            </label>
          </form>
          {wrong && <p className="sub bad">{t("exitWrong")}</p>}
        </details>
        <p className="sub">{t("exitReads")}</p>
        {wish && (
          <Sheet title={t("payTitle")} onClose={() => setWish(null)}>
            <ul className="told">
              <li>
                <b>{t("askBack")}</b>{" "}
                {t(
                  "askBackText",
                  wish.on
                    .map(({ id, asset, c }) =>
                      coins(
                        Math.min(c.rest, listed(id)?.available ?? c.rest),
                        asset,
                      ),
                    )
                    .join(" + "),
                )}
              </li>
              <li>
                <b>{coins(gasOf(wish.on, wish.which), "gram")}</b> {t("askGas")}
              </li>
            </ul>
            <p className="sub">{t("askWhy")}</p>
            <button className="btn" onClick={() => act(wish)}>
              {t("openWallet")}
            </button>
          </Sheet>
        )}
      </div>
    </div>
  );
}

interface WayProps {
  id: string;
  known: Asset | null;
  /** What came back, when this device saw the return begin. */
  kept?: number;
  alone: boolean;
  /** What the service says about it; null when it does not know it any more, undefined when
   *  the service is silent. */
  listed?: Channel | null;
  seen: Contract | null;
  onSeen: (c: Contract) => void;
  waiting: boolean;
  busy: string | null;
  act: (which: Step, asset: Asset, c: Contract) => void;
}

/** One contract and its next step. */
function Way({
  id,
  known,
  kept,
  alone,
  listed,
  seen,
  onSeen,
  waiting,
  busy,
  act,
}: WayProps) {
  const t = useT();
  const left = useLeft();
  const [failed, setFailed] = useState(false);
  const [back, setBack] = useState(kept);
  /** It was empty before this visit: not worth showing beside others. */
  const first = useRef<string | null>(null);
  const [over, setOver] = useState(false);
  const late = seen?.stage === "closing" && seen.ready <= seconds();
  useEffect(() => {
    if (over) return;
    let here = true;
    const look = () =>
      read(id).then(
        (c) => {
          if (!here) return;
          first.current ??= c.stage;
          if (
            first.current === "gone" &&
            !alone &&
            !listed &&
            kept === undefined
          ) {
            forget(id);
            setOver(true);
          }
          onSeen(c);
          if (c.stage === "gone") finished(id);
          setFailed(false);
        },
        () => here && setFailed(true),
      );
    look();
    const timer = setInterval(look, waiting || failed || late ? 6_000 : 30_000);
    return () => {
      here = false;
      clearInterval(timer);
    };
  }, [id, waiting, failed, over, late]);

  const asset = seen?.asset ?? known;
  // Both sums are cut to two digits first, so what the person reads adds up.
  const cut = (units: number) =>
    units - (units % (asset === "usdt" ? 10_000 : 10_000_000));
  // Paid answers that the service has not taken yet: the contract cannot know of them.
  const owed =
    seen && listed && (seen.stage === "open" || seen.stage === "closing")
      ? Math.max(0, cut(seen.rest) - cut(listed.available))
      : 0;
  const coming = seen?.stage === "closing" ? seen.rest - owed : null;
  useEffect(() => {
    if (coming === null || !asset) return;
    expect(id, asset, coming);
    setBack(coming);
  }, [id, asset, coming]);

  const button = (which: Step, name: string, off = false) => (
    <button
      className="btn"
      disabled={off || !!busy || waiting}
      onClick={() => asset && seen && act(which, asset, seen)}
    >
      {busy === id ? <Spinner /> : name}
    </button>
  );
  const paid =
    back !== undefined &&
    !!asset &&
    !!seen &&
    (seen.stage === "gone" || (seen.stage === "closed" && !seen.unpaid));
  if (over || (first.current === "gone" && !alone && !paid)) return null;
  // The service knows that this one is finished: no need to show how we make sure.
  if (listed === null && !alone && !seen && back === undefined) return null;
  return (
    <section className="way">
      <div className="li">
        {asset ? <Coin asset={asset} /> : <Spinner />}
        <span className="t">
          {asset && label(asset)}
          <small>
            <a
              className="link"
              href={explorer(friendly(id, "bounce"))}
              target="_blank"
              rel="noopener noreferrer"
            >
              {brief(id)} ›
            </a>
          </small>
        </span>
        <span className="v">
          {seen &&
            seen.stage !== "gone" &&
            seen.stage !== "closed" &&
            asset &&
            coins(seen.rest - owed, asset)}
        </span>
      </div>
      {seen && owed > 0 && asset && (
        <p className="sub">
          {t("exitOwed", coins(seen.rest, asset), coins(owed, asset))}
        </p>
      )}
      {!seen && !failed && <Spinner />}
      {failed && <p className="sub bad">{t("exitUnread")}</p>}
      {paid && (
        <Paid
          id={id}
          text={t("returned", coins(back, asset))}
          close={
            seen.stage === "gone"
              ? () => {
                  forget(id);
                  setOver(true);
                }
              : undefined
          }
        />
      )}
      {seen?.stage === "open" && button("start", t("exitStart"))}
      {seen?.stage === "closing" && (
        <>
          <p className="sub">
            <b>{t("withdrawingSelf")}</b> · {left(seen.ready)}
          </p>
          {listed && seconds() < seen.ready + ITSELF ? (
            <p className="sub" role="status">
              {t(late ? "exitItself" : "exitAuto")}
            </p>
          ) : (
            <>
              {button("finish", t("exitGet"), !late)}
              {asset === "usdt" && <p className="sub">{t("exitGetUsdt")}</p>}
            </>
          )}
        </>
      )}
      {seen?.stage === "closed" && seen.unpaid && (
        <>
          <p className="sub">{t("exitAgainText")}</p>
          {button("again", t("exitAgain"))}
        </>
      )}
      {seen?.stage === "closed" && !seen.unpaid && (
        <>
          <p className="sub">
            {t(listed ? "exitReserveAuto" : "exitReserveText")}{" "}
            {!listed && <b>{left(seen.ready)}</b>}
          </p>
          {!listed &&
            button("reserve", t("exitReserve"), seen.ready > seconds())}
        </>
      )}
      {seen?.stage === "gone" && !paid && (
        <p className="sub">{t("exitGone")}</p>
      )}
      {waiting && (
        <p className="sub" role="status">
          {t("exitSent")}
        </p>
      )}
    </section>
  );
}

/** The money is in the wallet, and here is the transaction. */
function Paid({
  id,
  text,
  link: kept,
  close,
}: {
  id: string;
  text: string;
  link?: string;
  close?: () => void;
}) {
  const t = useT();
  const [link, setLink] = useState<string | null>(kept ?? null);
  useEffect(() => {
    if (link) return;
    let [here, tries] = [true, 0];
    const look = () =>
      payout(id).then(
        (l) => {
          if (!here || !l) return;
          setLink(l);
          finished(id, l);
        },
        () => {},
      );
    look();
    const timer = setInterval(
      () => (++tries > 10 ? clearInterval(timer) : look()),
      5_000,
    );
    return () => {
      here = false;
      clearInterval(timer);
    };
  }, [id, link]);
  return (
    <div className="done" role="status">
      <Icon name="check" />
      <span>
        {text}{" "}
        <a
          className="link"
          href={link ?? explorer(friendly(id, "bounce"))}
          target="_blank"
          rel="noopener noreferrer"
        >
          {t(link ? "seePayout" : "seeContract")} ›
        </a>
      </span>
      {close && (
        <button className="ic quiet" aria-label={t("close")} onClick={close}>
          <Icon name="x" />
        </button>
      )}
    </div>
  );
}
