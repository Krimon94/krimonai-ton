import { useEffect, useState } from "react";
import { call, codeOf, type Asset, type Channel, type Receipt } from "./api.ts";
import { loadBalance, nameOf, openChannels, payWith } from "./chat.ts";
import { coins, one, sumText, unitsFor, unitsOf, usd } from "./format.ts";
import { SLOW, complain, explorer, open, topUp, withdraw } from "./money.ts";
import { problem } from "./session.ts";
import { go, say, set, useStore, useT } from "./store.ts";
import {
  Coin,
  Empty,
  Icon,
  Panel,
  Sheet,
  Spinner,
  label,
  useAway,
} from "./ui.tsx";

export const seconds = () => Math.floor(Date.now() / 1000);

/** Draws again every `every` ms, for times that run. */
export function useClock(every = 15_000) {
  const [, tick] = useState(0);
  useEffect(() => {
    const timer = setInterval(() => tick((n) => n + 1), every);
    return () => clearInterval(timer);
  }, [every]);
}

export function useLeft() {
  const t = useT();
  return (ready: number) => {
    const rest = ready - seconds();
    if (rest <= 0) return t("ready");
    if (rest < 3600)
      return t(
        "readyIn",
        `${Math.floor(rest / 60)}:${String(rest % 60).padStart(2, "0")}`,
      );
    const minutes = Math.ceil(rest / 60);
    return t("readyIn", t("hours", Math.floor(minutes / 60), minutes % 60));
  };
}

// ---- S5

export function BalancePanel() {
  const t = useT();
  const balance = useStore((s) => s.balance);
  const pending = useStore((s) => s.pending);
  const returned = useStore((s) => s.returned);
  const down = useStore((s) => s.down);
  useClock();
  // Somebody may pay from another device, or confirm in the wallet after all.
  useEffect(() => {
    const look = () => void loadBalance().catch(() => {});
    look();
    const timer = setInterval(look, 10_000);
    return () => clearInterval(timer);
  }, []);
  if (!balance)
    return (
      <Panel title={t("balance")}>
        {down ? <p className="sub">{t("e_unreachable")}</p> : <Spinner />}
      </Panel>
    );

  const coming = pending.filter((p) => p.step === "opening");
  const rows = openChannels(balance);
  const going = balance.channels.filter((c) => c.stage !== "open");
  const slow = pending.some(
    (p) => p.step === "leaving" && seconds() > p.at + SLOW,
  );
  return (
    <Panel title={t("balance")} back="profile">
      <div className="big">
        {balance.total_usd === null ? "—" : "$" + balance.total_usd}
      </div>
      {slow && (
        <div className="fail">
          <b>{t("slow")}</b> {t("slowText")}
          <div>
            <button className="copy" onClick={() => go({ name: "exit" })}>
              {t("exit")}
            </button>
          </div>
        </div>
      )}
      {returned && (
        <div className="done" role="status">
          <Icon name="check" />
          <span>
            {t("returned", coins(returned.amount, returned.asset))}{" "}
            <a
              className="link"
              href={explorer(returned.id)}
              target="_blank"
              rel="noopener noreferrer"
            >
              {t("seeContract")} ›
            </a>
          </span>
          <button
            className="ic quiet"
            aria-label={t("close")}
            onClick={() => set({ returned: null })}
          >
            <Icon name="x" />
          </button>
        </div>
      )}
      {rows.length + coming.length > 0 && (
        <div className="list rows-of-money">
          {rows.map((c) => (
            <Row key={c.id} channel={c} pays={balance.pays_with === c.asset} />
          ))}
          {coming.map((p) => (
            <div className="li" key={p.id}>
              <Coin asset={p.asset} faded />
              <span className="t">
                {label(p.asset)}
                <small>{t("opening")}</small>
              </span>
              <a
                className="v link"
                href={explorer(p.id)}
                target="_blank"
                rel="noopener noreferrer"
              >
                {coins(p.amount, p.asset)}
              </a>
              <Spinner />
            </div>
          ))}
        </div>
      )}
      {openChannels(balance).length > 1 && (
        <p className="sub">{t("payHint")}</p>
      )}
      {pending.some((p) => p.step === "opening" || p.step === "adding") && (
        <p className="sub">{t("canClose")}</p>
      )}
      {going.length > 0 && (
        <>
          <h3 className="sec">{t("goingBack")}</h3>
          <div className="list rows-of-money">
            {going.map((c) => (
              <Going key={c.id} channel={c} />
            ))}
          </div>
        </>
      )}
      <Add />
      <p className="sub payg">
        <b>{t("paygTitle")}</b> {t("paygText")}
      </p>
      <div className="list">
        <button className="li" onClick={() => go({ name: "history" })}>
          <span className="t">
            {t("history")}
            <small>{t("historySub")}</small>
          </span>
          <span className="chev" />
        </button>
      </div>
    </Panel>
  );
}

/** Money on its way back: how much and when. Everything else is on the page behind it. */
function Going({ channel: c }: { channel: Channel }) {
  const t = useT();
  const left = useLeft();
  useClock(1_000);
  const reserve = c.stage === "closed";
  const body = (
    <>
      <Coin asset={reserve ? "gram" : c.asset} faded />
      <span className="t">
        {reserve ? "≈ 0.05 GRAM" : coins(c.available, c.asset)}
        {reserve && <small>{t("reserve")}</small>}
      </span>
    </>
  );
  if (c.stage === "forced")
    return (
      <button className="li" onClick={() => go({ name: "exit" })}>
        {body}
        <span className="v">
          {(c.ready_at ?? 0) > seconds()
            ? left(c.ready_at ?? 0)
            : t("anyMinute")}
        </span>
        <span className="chev" />
      </button>
    );
  return (
    <div className="li">
      {body}
      <span className="v">{t("anyMinute")}</span>
    </div>
  );
}

function Row({ channel: c, pays }: { channel: Channel; pays: boolean }) {
  const t = useT();
  const doing = useStore((s) =>
    s.pending.find((p) => p.id === c.id && p.step !== "second"),
  );
  const [menu, setMenu] = useState(false);
  useAway(menu, () => setMenu(false));
  const body = (
    <>
      <Coin asset={c.asset} />
      <span className="t">
        {label(c.asset)} {pays && <span className="tag">{t("paysNow")}</span>}
        <small>{coins(c.available, c.asset)}</small>
        <small>{t("reserveNote")}</small>
        {/* With its own sum, or the balance above reads as the sum on its way (Denis, 2026-12-20). */}
        {doing && (
          <small>
            {doing.step !== "leaving" &&
              `+${coins(doing.amount, doing.asset)} `}
            {t("adding")}
          </small>
        )}
      </span>
      <span className="v">
        {c.available_usd === null ? "—" : "$" + c.available_usd}
      </span>
    </>
  );
  return (
    <div className="li with-menu">
      <button
        className="pick"
        aria-pressed={pays}
        onClick={() => !pays && payWith(c.asset)}
      >
        {body}
      </button>
      {doing && <Spinner />}
      <button
        className="dots"
        aria-label={t("more")}
        aria-expanded={menu}
        onClick={() => setMenu(!menu)}
      >
        <Icon name="more" />
      </button>
      {menu && (
        <div className="menu wide-menu">
          <button
            onClick={() => (
              setMenu(false),
              set({ sheet: { name: "withdraw", channel: c } })
            )}
          >
            {t("withdrawCoin", label(c.asset))}
          </button>
          <div className="pair">
            <button className="small" onClick={() => go({ name: "exit" })}>
              {t("exit")}
            </button>
            <button
              className="what"
              aria-label={t("ways")}
              title={t("ways")}
              onClick={() => (
                setMenu(false),
                set({ sheet: { name: "ways", channel: c } })
              )}
            >
              <Icon name="info" />
            </button>
          </div>
        </div>
      )}
    </div>
  );
}

/** What the two ways differ in, for a person who wonders about the second. */
export function Ways({ channel: c }: { channel: Channel }) {
  const t = useT();
  return (
    <Sheet title={t("ways")}>
      <section className="kind-of-return">
        <h3>{t("withdrawAll")}</h3>
        <p className="sub">{t("waysNormal")}</p>
        <button
          className="btn"
          onClick={() => set({ sheet: { name: "withdraw", channel: c } })}
        >
          {t("withdrawCoin", label(c.asset))}
        </button>
      </section>
      <section className="kind-of-return">
        <h3>{t("exit")}</h3>
        <p className="sub">{t("waysExit")}</p>
        <button
          className="btn gray"
          onClick={() => (set({ sheet: null }), go({ name: "exit" }))}
        >
          {t("exit")}
        </button>
      </section>
    </Sheet>
  );
}

/** S5c. */
export function Withdraw({ channel: c }: { channel: Channel }) {
  const t = useT();
  const [busy, setBusy] = useState(false);
  // Requests may have been paid since the menu was opened.
  const now =
    useStore((s) => s.balance?.channels.find((n) => n.id === c.id)) ?? c;
  return (
    <Sheet title={t("withdrawTitle", label(c.asset))}>
      <div className="big">{coins(now.available, c.asset)}</div>
      <p className="sub">{t("withdrawText")}</p>
      <button
        className="btn"
        disabled={busy}
        onClick={() => {
          setBusy(true);
          withdraw(now).catch((e) => {
            say(problem(codeOf(e)));
            setBusy(false);
          });
        }}
      >
        {t("withdrawAll")}
      </button>
      <button className="btn gray" onClick={() => set({ sheet: null })}>
        {t("cancel")}
      </button>
    </Sheet>
  );
}

// ---- adding money

const SUMS = [1, 5, 10, 20, 50];
/** GRAM that must be in the wallet for a moment, with a little to spare. */
const gas = (asset: Asset, has: boolean, empty: boolean) =>
  (asset === "gram" ? (has ? 0.01 : 0.07) : has || empty ? 0.22 : 0.3) * 1e9;

function Add() {
  const t = useT();
  const balance = useStore((s) => s.balance)!;
  const pending = useStore((s) => s.pending);
  const second = pending.find((p) => p.step === "second");
  const blocked = useStore((s) => s.account?.blocked ?? null);
  const reachable = useStore((s) => s.online && !s.down);
  const [chosen, setAsset] = useState<Asset | null>(null);
  const [sum, setSum] = useState<number | null | undefined>();
  const [typed, setTyped] = useState("");
  const [busy, setBusy] = useState(false);
  /** The card that tells what the wallet will show. */
  const [told, setTold] = useState(false);
  const purse = usePurse(pending.length + (busy ? 1 : 0));

  const asset = chosen ?? second?.asset ?? balance.pays_with ?? "usdt";
  const channel = balance.channels.find(
    (c) =>
      c.asset === asset && (c.stage === "open" || c.stage === "withdrawing"),
  );
  const doing = pending.find((p) => p.asset === asset && p.step !== "second");
  const rate = asset === "usdt" ? 1 : balance.gram_rate;
  const empty =
    channel?.stage === "open" &&
    asset === "usdt" &&
    channel.deposited === 0 &&
    !doing;
  // Until a sum is chosen: the one that the open balance waits for, else $10.
  const waits = sum === undefined && empty ? second?.amount : undefined;
  // What this balance can still take (the limit is for one balance, in all its top-ups).
  const roomLeft =
    channel && channel.stage === "open"
      ? channel.room
      : Number.POSITIVE_INFINITY;
  const over = (n: number) => !!rate && unitsFor(n, asset, rate) > roomLeft;
  const roomUsd =
    Number.isFinite(roomLeft) && rate ? (roomLeft / one(asset)) * rate : null;
  const usdSum = sum ?? [10, 5, 1].find((n) => !over(n)) ?? 10;
  const own = sum === null || !!waits;
  const units =
    sum === null
      ? unitsOf(typed, asset)
      : rate && unitsFor(usdSum, asset, rate);
  const amount = waits ?? units;
  const worth = amount && rate ? (amount / one(asset)) * rate : 0;
  const inRange = worth >= 0.99 && worth <= 100;
  const need = gas(asset, !!channel, empty);

  const lack =
    !purse || purse.gram === null
      ? null
      : purse.gram < need + (asset === "gram" ? amount || 0 : 0)
        ? asset === "gram"
          ? t("noCoins", coins(purse.gram, "gram"))
          : "gas"
        : asset === "usdt" && purse.usdt !== null && purse.usdt < (amount || 0)
          ? t("noCoins", coins(purse.usdt, "usdt"))
          : null;

  const closed = channel && channel.stage !== "open";
  const full = !!channel && !closed && !!amount && amount > channel.room;
  const hard = blocked !== null && blocked !== "terms_required";
  const can =
    !busy &&
    !doing &&
    !closed &&
    !hard &&
    reachable &&
    !!rate &&
    !!amount &&
    inRange &&
    !full &&
    !lack;

  const start = () => {
    if (!can) return;
    if (blocked) return set({ sheet: { name: "rules", changed: true } });
    setTold(true);
  };

  const send = async () => {
    setTold(false);
    if (!can || !amount) return;
    setBusy(true);
    say(t("confirmIn"));
    try {
      await (channel ? topUp(channel, amount) : open(asset, amount));
      set({ note: null });
    } catch (e) {
      complain(e);
    }
    setBusy(false);
  };

  const note = t(
    asset === "gram"
      ? channel
        ? "topGram"
        : "openGram"
      : channel
        ? "topUsdt"
        : "openUsdt",
  );
  return (
    <section className="add">
      {empty ? (
        <div className="done">
          <Icon name="info" />
          <span>
            <b>{t("step2", amount ? coins(amount, "usdt") : "USDT")}</b>
            <br />
            {t("step2Text")}
          </span>
        </div>
      ) : (
        <h3 className="sec">{t("addMoney")}</h3>
      )}
      <div className="seg two" role="group">
        {(["usdt", "gram"] as const).map((a) => (
          <button
            key={a}
            aria-pressed={a === asset}
            onClick={() => setAsset(a)}
          >
            <Coin asset={a} /> {label(a)}
          </button>
        ))}
      </div>
      <dl className="held">
        <div>
          <dt>{t("inWallet")}</dt>
          <dd>
            {purse === undefined
              ? "…"
              : purse === null || purse[asset] === null
                ? "—"
                : coins(purse[asset], asset)}
          </dd>
        </div>
        {channel && (
          <div>
            <dt>{t("inBalance", label(asset))}</dt>
            <dd>{coins(channel.available, asset)}</dd>
          </div>
        )}
      </dl>
      <div className="sums" role="group" aria-label={t("addMoney")}>
        {SUMS.map((n) => (
          <button
            key={n}
            aria-pressed={!own && n === usdSum}
            disabled={over(n)}
            onClick={() => setSum(n)}
          >
            ${n}
          </button>
        ))}
        <button
          aria-pressed={own}
          disabled={roomUsd !== null && roomUsd < 1}
          onClick={() => setSum(null)}
        >
          {t("custom")}
        </button>
      </div>
      {own && (
        <label className="field">
          <input
            autoFocus
            inputMode="decimal"
            value={waits ? String(waits / one(asset)) : typed}
            placeholder="12.50"
            onChange={(e) => (setSum(null), setTyped(sumText(e.target.value)))}
            aria-label={t("amountIn", label(asset))}
          />
          <small>{label(asset)}</small>
        </label>
      )}
      <p
        className={
          "sub" + (sum === null && typed && (!inRange || full) ? " bad" : "")
        }
      >
        {rate ? t("range", usd(worth)) : t("e_gram_rate_unavailable")}
      </p>
      {roomUsd !== null && rate && (
        <p className="sub">
          {t("roomLeft", usd(Math.max(0, Math.floor(roomUsd * 100) / 100)))}
        </p>
      )}
      {hard && <div className="fail">{problem(blocked)}</div>}
      {closed && <p className="sub">{t("e_withdrawing")}</p>}
      {full && <div className="fail">{t("e_deposit_cap")}</div>}
      {lack && !closed && (
        <div className="fail">
          {lack === "gas" ? (
            <>
              <b>{t("noGram")}</b> {t("noGramText", coins(need, "gram"))}
            </>
          ) : (
            <b>{lack}</b>
          )}
        </div>
      )}
      <button className="btn" disabled={!can} onClick={start}>
        {busy ? (
          <Spinner />
        ) : (
          t("add", amount ? coins(amount, asset) : label(asset))
        )}
      </button>
      <p className="sub">{note}</p>
      {told && !!amount && (
        <Sheet title={t("payTitle")} onClose={() => setTold(false)}>
          <ul className="told">
            <li>
              {asset === "gram" && !channel ? (
                <>
                  <b>{coins(amount + 50_000_000, asset)}</b>{" "}
                  {t("payGram", coins(amount, asset))}
                </>
              ) : (
                <>
                  <b>{coins(amount, asset)}</b> {t("payMoney")}
                </>
              )}
            </li>
            {!channel && (
              <li>
                <b>{t("payContract")}</b> {t("payContractText")}
              </li>
            )}
            {asset === "usdt" && (
              <li>
                <b>≈ {channel ? "0.20" : "0.26"} GRAM</b> {t("payGas")}
              </li>
            )}
          </ul>
          {asset === "usdt" && <p className="sub">{t("payComment")}</p>}
          <button className="btn" onClick={send}>
            {t("openWallet")}
          </button>
        </Sheet>
      )}
    </section>
  );
}

/** What the wallet holds. Asked when the balance is opened, when the person comes back to the
 *  page, and after every payment in or out. Undefined: not known yet; null: no answer. */
function usePurse(turn: number) {
  const [purse, setPurse] = useState<
    { gram: number | null; usdt: number | null } | null | undefined
  >();
  useEffect(() => {
    let here = true;
    const ask = () => {
      if (document.visibilityState === "visible")
        call<{ gram: number | null; usdt: number | null }>(
          "GET",
          "/api/balance/wallet",
        ).then(
          (p) => here && setPurse(p),
          () => here && setPurse(null),
        );
    };
    ask();
    document.addEventListener("visibilitychange", ask);
    return () => {
      here = false;
      document.removeEventListener("visibilitychange", ask);
    };
  }, [turn]);
  return purse;
}

// ---- every receipt

type List = { receipts: Receipt[]; more: boolean };

export function History() {
  const t = useT();
  const language = useStore((s) => s.language);
  useStore((s) => s.models); // names of the models
  const [list, setList] = useState<List | null>(null);
  const [busy, setBusy] = useState(false);
  const load = async (before?: string) => {
    setBusy(true);
    try {
      const next = await call<List>(
        "GET",
        "/api/receipts" +
          (before ? "?before=" + encodeURIComponent(before) : ""),
      );
      setList((old) => ({
        receipts: [...(before ? (old?.receipts ?? []) : []), ...next.receipts],
        more: next.more,
      }));
    } catch (e) {
      say(problem(codeOf(e)));
    }
    setBusy(false);
  };
  useEffect(() => void load(), []);
  const days: [string, Receipt[]][] = [];
  for (const r of list?.receipts ?? []) {
    const day = new Date(r.at * 1000).toLocaleDateString(language, {
      day: "numeric",
      month: "long",
      year: "numeric",
    });
    if (days.at(-1)?.[0] !== day) days.push([day, []]);
    days.at(-1)![1].push(r);
  }
  return (
    <Panel title={t("history")} back="balance">
      {!list && busy && <Spinner />}
      {!list && !busy && (
        <button className="btn gray" onClick={() => load()}>
          {t("retry")}
        </button>
      )}
      {list && !days.length && (
        <Empty icon="bubble" title={t("historyNone")}>
          <p>{t("historyNoneText")}</p>
        </Empty>
      )}
      {days.map(([day, receipts]) => (
        <section key={day}>
          <h3 className="sec">{day}</h3>
          <div className="list">
            {receipts.map((r) => (
              <button
                className="li"
                key={r.id}
                onClick={() => set({ sheet: { name: "receipt", receipt: r } })}
              >
                <Coin asset={r.asset} />
                <span className="t">
                  {nameOf(r.model)}
                  <small>
                    {new Date(r.at * 1000).toLocaleTimeString(language, {
                      hour: "2-digit",
                      minute: "2-digit",
                    })}
                    {r.from === "api" &&
                      " · API · " + (r.key ?? t("revokedKey"))}
                  </small>
                </span>
                <span className="v">{usd(r.usd)}</span>
              </button>
            ))}
          </div>
        </section>
      ))}
      {list?.more && (
        <button
          className="btn gray"
          disabled={busy}
          onClick={() => load(list.receipts.at(-1)!.id)}
        >
          {t("older")}
        </button>
      )}
    </Panel>
  );
}
