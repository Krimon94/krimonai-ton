import {
  memo,
  useEffect,
  useLayoutEffect,
  useRef,
  useState,
  type ReactNode,
} from "react";
import Markdown, { type Components } from "react-markdown";
import remarkGfm from "remark-gfm";
import {
  call,
  codeOf,
  type Asset,
  type Model,
  type Estimate,
  type Message,
  type Receipt,
} from "./api.ts";
import {
  NEW,
  park,
  ask,
  draws,
  loadEarlier,
  modelOf,
  nameOf,
  openChannels,
  payWith,
  pictureSize,
  chooseSize,
  chooseEffort,
  effortOf,
  levelsOf,
  ratio,
  retry,
  setDraft,
  shown,
  stop,
  typical,
} from "./chat.ts";
import { mend, pieces } from "./flow.ts";
import { paid, usd } from "./format.ts";
import { CopyButton } from "./models.tsx";
import { copy, fileName, find, safeSrc, save } from "./pictures.ts";
import { explorer } from "./money.ts";
import { problem } from "./session.ts";
import {
  go,
  say,
  set,
  useStore,
  useT,
  without,
  type Failure,
} from "./store.ts";
import type { Key } from "./texts.ts";
import {
  Coin,
  Empty,
  Icon,
  Logo,
  Sheet,
  Spinner,
  label,
  useAway,
} from "./ui.tsx";

const CHIPS: Key[] = ["chip1", "chip2", "chip3", "chip4"];

// ---- one message

const parts: Components = {
  a: ({ href, children }) => (
    <a href={href} target="_blank" rel="noopener noreferrer nofollow">
      {children}
    </a>
  ),
  // A picture from a foreign address would tell its owner who reads this chat.
  img: ({ src, alt }) => (
    <a
      href={typeof src === "string" ? src : undefined}
      target="_blank"
      rel="noopener noreferrer nofollow"
    >
      {alt || String(src)}
    </a>
  ),
  table: ({ children }) => (
    <div className="wide">
      <table>{children}</table>
    </div>
  ),
  pre: ({ children, node }) => {
    const code = node?.children[0];
    const text =
      code?.type === "element" && code.children[0]?.type === "text"
        ? code.children[0].value
        : "";
    return (
      <div className="pre">
        <CopyButton text={text} />
        <pre>{children}</pre>
      </div>
    );
  },
};

const gfm = [remarkGfm];

/** Raw HTML in an answer stays text: react-markdown does not render it. */
const Piece = memo(({ text }: { text: string }) => (
  <Markdown remarkPlugins={gfm} components={parts}>
    {text}
  </Markdown>
));

const Text = memo(({ text }: { text: string }) => (
  <div className="text">
    <Piece text={text} />
  </div>
));

/** An answer that is being written: drawn anew in every frame, so only its last piece. */
const Growing = ({ text }: { text: string }) => {
  const list = pieces(text);
  return (
    <div className="text">
      {list.map((p, n) => (
        <Piece key={n} text={n === list.length - 1 ? mend(p) : p} />
      ))}
    </div>
  );
};

/** The pictures of a line, from this device only. Elsewhere: a sentence where they are. */
function Pictures({ id, prompt }: { id: string; prompt: string }) {
  const t = useT();
  const [shown, setShown] = useState<
    { src: string; mime: string }[] | null | undefined
  >(undefined);
  useEffect(() => {
    let here = true;
    const made: string[] = [];
    find(id).then(
      (blobs) => {
        if (!here) return;
        const list = (blobs ?? []).map((b) => {
          const src = URL.createObjectURL(b);
          made.push(src);
          return { src, mime: b.type };
        });
        setShown(list.length ? list : null);
      },
      () => here && setShown(null),
    );
    return () => {
      here = false;
      made.forEach((src) => URL.revokeObjectURL(src));
    };
  }, [id]);
  if (shown === undefined) return <Spinner />;
  if (shown === null)
    return (
      <div className="msg ai">
        <span className="sub">{t("pictureElsewhere")}</span>
      </div>
    );
  return (
    <>
      {shown
        .filter((p) => safeSrc(p.src))
        .map((p) => (
          <div className="msg ai picture" key={p.src}>
            <img src={p.src} alt={t("pictureAlt", prompt)} />
            <button
              className="copy"
              onClick={async () => {
                const file = fileName(prompt, p.mime);
                if (!(await save(p.src, file)))
                  set({ sheet: { name: "picture", src: p.src, file } });
              }}
            >
              {t("download")}
            </button>
          </div>
        ))}
    </>
  );
}

const Bubble = memo(
  ({
    message: m,
    prompt = "",
    onRetry,
  }: {
    message: Message;
    /** For a picture: the question it was made from. */
    prompt?: string;
    onRetry?: () => void;
  }) => {
    const t = useT();
    if (m.role === "user") return <div className="msg me">{m.content}</div>;
    const r = m.receipt;
    return (
      <>
        {m.ending === "picture" && <Pictures id={m.id} prompt={prompt} />}
        {m.content && (
          <div className="msg ai">
            <Text text={m.content} />
            <CopyButton
              text={m.content}
              name={t("copyAnswer")}
              className="copy answer-copy"
            />
          </div>
        )}
        {m.ending && m.ending !== "whole" && m.ending !== "picture" && (
          <div className={"fail" + (m.ending === "cut" ? "" : " calm")}>
            <b>
              {t(
                m.ending === "cut"
                  ? "cut"
                  : m.ending === "stopped"
                    ? "stopped"
                    : "limit",
              )}
            </b>{" "}
            {m.ending === "cut" && r && t("cutPaid", usd(r.usd))}
            {onRetry && m.ending !== "limit" && (
              <div>
                <button className="copy" onClick={onRetry}>
                  {t("retry")}
                </button>
              </div>
            )}
          </div>
        )}
        {r && (
          <button
            className="receipt"
            onClick={() => set({ sheet: { name: "receipt", receipt: r } })}
          >
            <Coin asset={r.asset} />
            {r.images
              ? t("receiptPictures", r.images, usd(r.usd))
              : t(
                  "receiptLine",
                  r.input_tokens + r.output_tokens,
                  usd(r.usd),
                )}{" "}
            · <span className="link">{t("receipt")} ›</span>
          </button>
        )}
      </>
    );
  },
);

/** Why a request gave nothing (S3i). */
function Failed({
  failure: f,
  chatKey,
}: {
  failure: Failure;
  chatKey: string;
}) {
  const t = useT();
  const ours = [
    "upstream_unavailable",
    "upstream_error",
    "unreachable",
    "internal_error",
    "unknown",
  ].includes(f.code);
  const free = [
    "service_full",
    "too_many_answers",
    "upstream_unavailable",
    "upstream_error",
    "content_refused",
  ].includes(f.code);
  return (
    <div className="fail" role="alert">
      <button
        className="ic quiet close"
        aria-label={t("close")}
        onClick={() => set((s) => ({ failures: without(s.failures, chatKey) }))}
      >
        <Icon name="x" />
      </button>
      <b>{problem(f.code, nameOf(f.model))}</b> {free && t("nothingCharged")}
      {f.code === "content_refused" && (
        <>
          {" "}
          <a className="link" href="#/terms" target="_blank" rel="noopener">
            {t("terms")}
          </a>
        </>
      )}
      <div>
        {f.code !== "content_refused" && (
          <button className="copy" onClick={() => retry(chatKey)}>
            {t("retry")}
          </button>
        )}
        {(ours ||
          f.code === "context_length_exceeded" ||
          f.code === "model_not_found" ||
          f.code === "model_not_in_your_country") && (
          <button
            className="copy"
            onClick={() => set({ sheet: { name: "picker" } })}
          >
            {t("otherModel")}
          </button>
        )}
      </div>
    </div>
  );
}

// ---- the chat

export function Talk() {
  const t = useT();
  const id = useStore((s) => s.chat);
  const key = id ?? NEW;
  const talk = useStore((s) => s.talks[key]);
  const live = useStore((s) => s.live[key]);
  const failure = useStore((s) => s.failures[key]);
  const balance = useStore((s) => s.balance);
  const typed = useStore((s) => !!s.drafts[key]);
  const mid = useRef<HTMLDivElement>(null);
  /** The reader is at the end, so new words pull the page down. */
  const stick = useRef(true);
  const height = useRef<{ key: string; first?: string; tall: number }>({
    key: "",
    tall: 0,
  });

  const messages = shown(talk?.messages ?? [], live);
  useLayoutEffect(() => {
    const el = mid.current;
    if (!el) return;
    const before = height.current;
    const first = messages[0]?.id;
    if (before.key !== key || live?.question) {
      el.scrollTop = el.scrollHeight;
      stick.current = true;
    } else if (
      before.first !== first &&
      before.first &&
      messages.some((m) => m.id === before.first)
    ) {
      el.scrollTop += el.scrollHeight - before.tall; // earlier messages came in above
    } else if (stick.current) {
      el.scrollTop = el.scrollHeight;
    }
    height.current = { key, first, tall: el.scrollHeight };
  });

  const empty = !messages.length && !live && !failure;
  const noMoney = balance && !openChannels(balance).length;
  return (
    <div className="talk">
      <div
        className="mid"
        ref={mid}
        onScroll={(e) => {
          const el = e.currentTarget;
          stick.current = el.scrollHeight - el.scrollTop - el.clientHeight < 40;
        }}
      >
        {id && !talk && !live ? (
          <Spinner />
        ) : empty && noMoney ? (
          <Empty icon="plus" title={t("addTitle")}>
            <p>{t("addText")}</p>
            <button className="btn" onClick={() => go({ name: "balance" })}>
              {t("topUp")}
            </button>
          </Empty>
        ) : empty ? (
          <div className="hero">
            <div className="orbit">
              <Logo />
            </div>
            <p>{t("askAnything")}</p>
          </div>
        ) : (
          <div className="column messages">
            {talk?.more && (
              <button
                className="link earlier"
                onClick={() =>
                  loadEarlier(key).catch((e) => say(problem(codeOf(e))))
                }
              >
                {t("earlierMessages")}
              </button>
            )}
            {messages.map((m, n) => (
              <Bubble
                key={m.id}
                message={m}
                prompt={
                  messages[n - 1]?.role === "user"
                    ? messages[n - 1]!.content
                    : ""
                }
                onRetry={
                  !live && !failure && n === messages.length - 1
                    ? () => ask(key, null)
                    : undefined
                }
              />
            ))}
            {(live?.question ?? failure?.question) && (
              <div className="msg me">
                {live?.question ?? failure?.question}
              </div>
            )}
            {live && draws(modelOf(key)) && (
              <div className="msg ai" aria-live="polite">
                <span className="sub">{t("drawing")}</span> <Spinner />
              </div>
            )}
            {live && !draws(modelOf(key)) && (
              <div className="msg ai" aria-live="off">
                {live.text ? (
                  <Growing text={live.text} />
                ) : live.thinking ? (
                  <span className="sub">{t("thinking")}</span>
                ) : null}
                {!live.stopped && <i className="caret" />}
                {live.stopped && !live.text && <Spinner />}
              </div>
            )}
            {failure && !live && <Failed failure={failure} chatKey={key} />}
          </div>
        )}
      </div>
      {empty && !noMoney && !typed && (
        <div className="chips">
          {CHIPS.map((c) => (
            <button
              key={c}
              onClick={() => {
                setDraft(key, t(c) + (c === "chip1" ? "" : ": "));
                document.getElementById("write")?.focus();
              }}
            >
              {t(c)}
            </button>
          ))}
        </div>
      )}
      <Write chatKey={key} />
    </div>
  );
}

// ---- the input

/** Asks for the price while the person types. */
function useEstimate(
  key: string,
  text: string,
  model: string | undefined,
  ready: boolean,
) {
  const balance = useStore((s) => s.balance);
  const [answer, setAnswer] = useState<{
    for: string;
    estimate: Estimate | null;
    refused: string | null;
  } | null>(null);
  const asked = key + "\n" + model + "\n" + text;
  useEffect(() => {
    if (!text || !model || !ready) return;
    const abort = new AbortController();
    const timer = setTimeout(() => {
      call<Estimate>(
        "POST",
        "/api/estimate",
        { chat: key === NEW ? null : key, model, content: text },
        abort.signal,
      ).then(
        (estimate) =>
          setAnswer({
            for: asked,
            estimate,
            refused: estimate.error?.code ?? null,
          }),
        // Too long for the model, for one. Without a price people must see why.
        (e) =>
          !abort.signal.aborted &&
          codeOf(e) !== "unreachable" &&
          setAnswer({ for: asked, estimate: null, refused: codeOf(e) }),
      );
    }, 350);
    return () => {
      clearTimeout(timer);
      abort.abort();
    };
  }, [asked, ready, balance]);
  // While a new price is on its way the old one for this chat stays, so the line does not blink.
  return text && answer?.for.startsWith(key + "\n" + model + "\n")
    ? { ...answer, fresh: answer.for === asked }
    : null;
}

/** Resolution (1K, 2K, 4K) and shape (1:1, 16:9) of the next picture: each its own button
 * with the choices of this model, and no button where there is nothing to choose. */
/** How much a model that thinks may think; only where it has levels to choose from. */
function EffortMenu({ model }: { model: Model }) {
  const t = useT();
  const [open, setOpen] = useState(false);
  useAway(open, () => setOpen(false));
  useStore((s) => s.efforts);
  const levels = levelsOf(model);
  const now = effortOf(model);
  if (!levels.length || !now) return null;
  const name = (level: string) => t(("level_" + level) as Key);
  return (
    <span className="pickwrap">
      <button
        className="pill"
        aria-expanded={open}
        title={t("thinkingLevel")}
        onClick={() => setOpen(!open)}
      >
        <span className="line">{name(now)}</span>
        <Icon name="down" />
      </button>
      {open && (
        <div className="menu up" role="menu">
          {levels.map((level) => (
            <button
              key={level}
              role="menuitemradio"
              aria-checked={level === now}
              onClick={() => (chooseEffort(model.id, level), setOpen(false))}
            >
              {name(level)}
            </button>
          ))}
        </div>
      )}
    </span>
  );
}

function PictureMenus({ model }: { model: Model }) {
  const t = useT();
  const [open, setOpen] = useState<"resolution" | "shape" | null>(null);
  useAway(open !== null, () => setOpen(null));
  const sizes = model.sizes ?? [];
  const resolutions = sizes.filter((s) => !s.includes("x"));
  const shapes = sizes.filter((s) => s.includes("x"));
  const now = pictureSize(model);
  const group = (kind: "resolution" | "shape", list: string[]) =>
    list.length > 1 && (
      <span className="pickwrap" key={kind}>
        <button
          className="pill"
          aria-expanded={open === kind}
          title={t(
            kind === "resolution" ? "pictureResolution" : "pictureShape",
          )}
          onClick={() => setOpen(open === kind ? null : kind)}
        >
          <span className="line">
            {ratio(list.includes(now) ? now : list[0])}
          </span>
          <Icon name="down" />
        </button>
        {open === kind && (
          <div className="menu up" role="menu">
            {list.map((s) => (
              <button
                key={s}
                role="menuitemradio"
                aria-checked={s === now}
                onClick={() => (chooseSize(s), setOpen(null))}
              >
                {ratio(s)}
              </button>
            ))}
          </div>
        )}
      </span>
    );
  return (
    <>
      {group("resolution", resolutions)}
      {group("shape", shapes)}
    </>
  );
}

function Write({ chatKey: key }: { chatKey: string }) {
  const t = useT();
  const draft = useStore((s) => s.drafts[key]) ?? "";
  const live = useStore((s) => s.live[key]);
  const model = useStore((s) => modelOf(key, s));
  const balance = useStore((s) => s.balance);
  const blocked = useStore((s) => s.account?.blocked ?? null);
  const reachable = useStore((s) => s.online && !s.down);
  const area = useRef<HTMLTextAreaElement>(null);
  const channels = openChannels(balance);
  const hard = blocked !== null && blocked !== "terms_required";
  const text = draft.trim();
  const pictures = draws(model);
  const price = useEstimate(
    key,
    text,
    model?.id,
    reachable && channels.length > 0 && !live,
  );

  useLayoutEffect(() => {
    const el = area.current!;
    el.style.height = "auto";
    // Behind a panel on a phone it has no height yet.
    if (el.scrollHeight)
      el.style.height = Math.min(el.scrollHeight, 200) + "px";
  }, [draft, key]);

  const wish: Asset | null = balance?.pays_with ?? null;
  const pays = (price?.fresh && price.estimate?.asset) || wish;
  const holds = channels.find((c) => c.asset === pays)?.available_usd ?? null;
  const refused = price?.fresh ? price.refused : null;
  const cost = price?.estimate;
  const other = channels.find((c) => c.asset !== wish)?.asset;
  const limited =
    !live && !!cost && !refused && Number(cost.full_usd) > Number(cost.max_usd);
  const can =
    !!text &&
    !!model &&
    !live &&
    !hard &&
    reachable &&
    channels.length > 0 &&
    refused !== "context_length_exceeded";

  const send = () => {
    if (!can) return;
    if (blocked === "terms_required")
      return set({ sheet: { name: "rules", changed: true } });
    if (cost && refused === "insufficient_balance")
      return set({ sheet: { name: "short", needed: cost.estimate_usd } });
    // The main channel is not enough alone: the person decides first (Denis, 2026-12-21).
    if (cost && price?.fresh && !refused && cost.asset && cost.also)
      return set({
        sheet: {
          name: "both",
          chat: key,
          text,
          needed: cost.estimate_usd,
          main: cost.asset,
          other: cost.also,
        },
      });
    setDraft(key, "");
    ask(key, text);
  };

  return (
    <div className="write">
      {hard && <div className="fail">{problem(blocked)}</div>}
      {pays && wish && pays !== wish && (
        <div className="switched" role="status">
          <Coin asset={pays} />
          {t("switchedLow", label(pays), label(wish))}
        </div>
      )}
      <div className="input">
        <textarea
          id="write"
          ref={area}
          rows={1}
          value={draft}
          placeholder={t(pictures ? "describePicture" : "type")}
          aria-label={t(pictures ? "describePicture" : "type")}
          onChange={(e) => setDraft(key, e.target.value)}
          onKeyDown={(e) => {
            // On a touch screen Enter makes a new line: there is a button to send.
            if (
              e.key !== "Enter" ||
              e.shiftKey ||
              e.nativeEvent.isComposing ||
              matchMedia("(pointer: coarse)").matches
            )
              return;
            e.preventDefault();
            send();
          }}
        />
        <div className="bar">
          <button
            className="tap"
            aria-label={t("attachSoon")}
            title={t("attachSoon")}
            onClick={() => say(t("attachSoon"))}
          >
            <Icon name="clip" />
          </button>
          <button
            className="tap"
            disabled={!other}
            aria-label={
              pays ? t("paysWith", label(pays)) : t("e_channel_required")
            }
            title={pays ? t("paysWith", label(pays)) : t("e_channel_required")}
            onClick={() => other && payWith(other)}
          >
            <Coin asset={pays ?? "usdt"} faded={!pays} />
          </button>
          <button
            className="pill"
            onClick={() => set({ sheet: { name: "picker" } })}
            title={t("chooseModel")}
          >
            <span className="line">{model?.name ?? t("model")}</span>
            <Icon name="down" />
          </button>
          {pictures && model && <PictureMenus model={model} />}
          {!pictures && model && <EffortMenu model={model} />}
          <span className="grow" />
          {live ? (
            // A picture cannot be stopped at the source: no Stop that would not stop the charge.
            <button
              className="sendb"
              aria-label={t(pictures ? "drawing" : "stop")}
              disabled={live.stopped || pictures}
              onClick={() => stop(key)}
            >
              <Icon name="stop" />
            </button>
          ) : (
            <button
              className="sendb"
              aria-label={t("send")}
              disabled={!can}
              onClick={send}
            >
              <Icon name="arrow" />
            </button>
          )}
        </div>
      </div>
      <div className="foot">
        <p>
          {live
            ? pictures
              ? t("drawing")
              : t("stopNote")
            : refused &&
                !["insufficient_balance", "terms_required"].includes(refused)
              ? problem(refused, model?.name)
              : cost && refused === "insufficient_balance" && holds !== null
                ? t("tooLow", usd(cost.estimate_usd), "$" + holds)
                : [
                    pictures && model
                      ? "≈ " +
                        usd(cost ? cost.estimate_usd : typical(model)) +
                        " " +
                        t("perPicture")
                      : cost
                        ? t("about", usd(cost.estimate_usd), usd(cost.full_usd))
                        : model &&
                          "≈ " + usd(typical(model)) + " " + t("perMessage"),
                    balance && !channels.length
                      ? t("nothingYet")
                      : holds !== null &&
                        pays &&
                        t("onBalance", "$" + holds, label(pays)),
                  ]
                    .filter(Boolean)
                    .join(" · ")}
          {(refused === "insufficient_balance" || limited) && (
            <>
              {limited && (
                <>
                  <br />
                  {t("mayCut")}
                </>
              )}{" "}
              <button className="link" onClick={() => go({ name: "balance" })}>
                {t("topUp")}
              </button>
            </>
          )}
        </p>
        <p>{t("mistakes")}</p>
      </div>
    </div>
  );
}

// ---- over the chat

/** S3g. */
export function Short({ needed }: { needed: string }) {
  const t = useT();
  const balance = useStore((s) => s.balance);
  return (
    <Sheet title={t("shortTitle")}>
      <p className="sub">{t("shortText", usd(needed))}</p>
      <div className="list">
        {openChannels(balance).map((c) => (
          <div className="li" key={c.id}>
            <Coin asset={c.asset} />
            <span className="t">{label(c.asset)}</span>
            <span className="v">
              {c.available_usd === null ? "—" : "$" + c.available_usd}
            </span>
          </div>
        ))}
      </div>
      <button
        className="btn"
        onClick={() => set({ sheet: { name: "picker" } })}
      >
        {t("cheaper")}
      </button>
      <button className="btn gray" onClick={() => go({ name: "balance" })}>
        {t("topUp")}
      </button>
    </Sheet>
  );
}

/** Before a request that only both channels together can pay. */
export function Both({
  chat,
  text,
  needed,
  main,
  other,
}: {
  chat: string;
  text: string;
  needed: string;
  main: Asset;
  other: Asset;
}) {
  const t = useT();
  const balance = useStore((s) => s.balance);
  const has = (asset: Asset) =>
    openChannels(balance).find((c) => c.asset === asset)?.available_usd ?? null;
  const money = (asset: Asset) =>
    has(asset) === null ? label(asset) : label(asset) + " $" + has(asset);
  const yes = () => {
    set({ sheet: null });
    setDraft(chat, "");
    ask(chat, text, true);
  };
  return (
    <Sheet title={t("bothTitle")}>
      <p className="sub wrap">
        {t("bothText", label(main), usd(needed), label(other))}
      </p>
      <div className="list">
        {[main, other].map((asset, n) => (
          <div className="li" key={asset}>
            <Coin asset={asset} />
            <span className="t">
              {n === 0 ? t("bothFirst") : t("bothThen")}
            </span>
            <span className="v">{money(asset)}</span>
          </div>
        ))}
      </div>
      <button className="btn" onClick={yes}>
        {t("bothYes")}
      </button>
      <button className="btn gray" onClick={() => set({ sheet: null })}>
        {t("bothNo")}
      </button>
      <button className="link center" onClick={() => go({ name: "balance" })}>
        {t("topUp")}
      </button>
    </Sheet>
  );
}

/** A picture to save by a long press, where the browser has no download of its own. */
export function PictureSheet({ src, file }: { src: string; file: string }) {
  const t = useT();
  const [copied, setCopied] = useState(false);
  return (
    <Sheet title={t("download")}>
      <p className="sub">{t("saveByPress")}</p>
      <img className="savepic" src={src} alt={file} />
      <a className="btn" href={src} download={file}>
        {t("download")}
      </a>
      <button
        className="btn gray"
        onClick={async () => setCopied(await copy(src))}
      >
        {copied ? t("pictureCopied") : t("copyPicture")}
      </button>
    </Sheet>
  );
}

/** S3h. */
export function ReceiptSheet({ receipt }: { receipt: Receipt }) {
  const [r, setR] = useState(receipt);
  // The one we were given is as old as the page; the settlement comes later.
  useEffect(() => {
    if (r.settled) return;
    let here = true;
    const look = () =>
      call<Receipt>("GET", "/api/receipts/" + receipt.id).then(
        (now) => here && setR(now),
        () => {},
      );
    look();
    const timer = setInterval(look, 5000);
    return () => {
      here = false;
      clearInterval(timer);
    };
  }, [receipt.id, r.settled]);
  const t = useT();
  const language = useStore((s) => s.language);
  const time = new Date(r.at * 1000).toLocaleString(language, {
    month: "short",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
  const row = (
    name: string,
    value: string,
    small?: string,
    link?: ReactNode,
  ) => (
    <div className="li">
      <span className="t">
        {name}
        {small && <small>{small}</small>}
        {link && <small>{link}</small>}
      </span>
      <span className="v">{value}</span>
    </div>
  );
  return (
    <Sheet title={t("receiptTitle")}>
      <div className="big">{usd(r.usd)}</div>
      <div className="list">
        {row(t("model"), nameOf(r.model))}
        {r.images ? (
          row(t("picturesRow"), usd(r.usd), String(r.images))
        ) : (
          <>
            {row(
              t("yourMessage"),
              usd(r.input_usd),
              t("tokens", r.input_tokens) +
                (r.from === "site" ? " · " + t("withOurs") : ""),
            )}
            {row(t("answer"), usd(r.output_usd), t("tokens", r.output_tokens))}
          </>
        )}
        {row(
          t("paidFrom"),
          paid(r.units, r.asset),
          r.asset === "gram" ? t("atRate", r.rate.toFixed(3)) : undefined,
        )}
        {r.also &&
          row(
            t("paidFrom"),
            paid(r.also.units, r.also.asset),
            r.also.asset === "gram"
              ? t("atRate", r.also.rate.toFixed(3))
              : undefined,
          )}
        {row(
          t("from"),
          r.from === "site"
            ? t("fromSite")
            : "API · " + (r.key ?? t("revokedKey")),
        )}
        {row(t("time"), time)}
        {row(
          t("onChain"),
          t(r.settled ? "settledYes" : "settledNo"),
          t(r.settled ? "onChainSub" : "onChainLater"),
          r.settled && r.channel && (
            <a
              className="link"
              href={explorer(r.channel)}
              target="_blank"
              rel="noreferrer"
            >
              {t("checkChain")} ›
            </a>
          ),
        )}
      </div>
      <p className="sub">{t("receiptNote")}</p>
    </Sheet>
  );
}

export const newChat = () => {
  park();
  set((s) => ({ failures: without(s.failures, NEW) }));
  go({ name: "chat", id: null });
  if (!matchMedia("(pointer: coarse)").matches)
    setTimeout(() => document.getElementById("write")?.focus());
};
