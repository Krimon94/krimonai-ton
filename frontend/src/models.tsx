import { useState } from "react";
import type { Group, Model } from "./api.ts";
import { NEW, chooseModel, draws, modelOf, typical } from "./chat.ts";
import { short, usd } from "./format.ts";
import { wantLogin } from "./session.ts";
import { away, makerName, visible } from "./gptclaude.ts";
import { get, go, say, set, useStore, useT } from "./store.ts";
import { Icon, Sheet, Spinner } from "./ui.tsx";

const million = (price: string) => usd(Number(price) * 1e6);

/** Under a model's name: its task, then how much it reads and whether it thinks. A picture
 * model has neither. */
function facts(m: Model, t: ReturnType<typeof useT>) {
  if (draws(m)) return m.title ?? t("picturesTitle");
  return (
    (m.title ?? "") +
    (m.title && m.reasoning_effort ? " · " : "") +
    (m.reasoning_effort ? t("thinks") : "")
  );
}

function useModels() {
  const t = useT();
  const all = useStore((s) => s.models);
  const gptClaude = useStore((s) => s.gptClaude);
  // GPT and Claude only for those who asked for them.
  const guest = useStore((s) => !s.token);
  const models = visible(all, gptClaude, guest);
  const down = useStore((s) => s.down);
  const [query, setQuery] = useState("");
  const wanted = query.trim().toLowerCase();
  const found =
    models?.filter((m) =>
      [m.name, m.id, m.title, m.description]
        .join(" ")
        .toLowerCase()
        .includes(wanted),
    ) ?? [];
  const search = (
    <label className="search">
      <Icon name="search" />
      <input
        type="search"
        value={query}
        onChange={(e) => setQuery(e.target.value)}
        placeholder={t("searchModels")}
        aria-label={t("searchModels")}
      />
    </label>
  );
  const none =
    models || down ? (
      !found.length && (
        <p className="sub center">
          {t(models?.length ? "nothing" : "noModels")}
        </p>
      )
    ) : (
      <Spinner />
    );
  return { found, search, none, searching: !!wanted };
}

/** S2, open to guests. */
export function Models() {
  const t = useT();
  const { found, search, none } = useModels();
  return (
    <div className="mid">
      <div className="column page">
        <header className="pagehead">
          <h2>{t("modelsTitle")}</h2>
          {/* Back to the chat that was open, or to the start (a guest has no other way). */}
          <button
            className="ic quiet"
            aria-label={t("close")}
            onClick={() => go({ name: "chat", id: get().chat })}
          >
            <Icon name="x" />
          </button>
        </header>
        {search}
        {none}
        {found.length > 0 && (
          <div className="list">
            {found.map((m) => (
              <button
                className="li"
                key={m.id}
                onClick={() =>
                  set({ sheet: { name: "model", model: m, from: null } })
                }
              >
                <span className="t">
                  <b>{m.name}</b>
                  <small>{away(m) ? t("notHere") : facts(m, t)}</small>
                </span>
                <span className="v">
                  ≈ {usd(typical(m))}
                  <br />
                  {t(draws(m) ? "perPicture" : "per500")}
                </span>
              </button>
            ))}
          </div>
        )}
        <p className="sub">{t("modelsNote")}</p>
      </div>
    </div>
  );
}

/** S3c, for the chat that is open. Tasks first: the best choice and a cheaper one for each;
 * every model under "All models". Searching gives one plain list. */
export function Picker() {
  const t = useT();
  const { found, search, none, searching } = useModels();
  const key = useStore((s) => s.chat) ?? NEW;
  const current = useStore((s) => modelOf(key, s))?.id;
  const recent = useStore((s) => s.recent);
  const groups = useStore((s) => s.groups);
  const byId = (id: string | null) => found.find((m) => m.id === id);
  const tasks = searching ? [] : groups;
  // Without tasks (a plain list on the server), the last used ones come first, as before.
  const last =
    searching || tasks.length
      ? []
      : recent.flatMap((id) => found.filter((m) => m.id === id));
  const rest = found.filter((m) => !last.includes(m));
  // A model may stand in several tasks: only its first row carries the tick.
  let ticked = false;
  const row = (m: Model, top?: { group: Group; label: string }) => {
    const tick = m.id === current && !ticked;
    if (tick) ticked = true;
    return (
      <div className="li" key={top ? top.group.task + top.label : m.id}>
        <button
          className={away(m) ? "pick away" : "pick"}
          aria-current={tick}
          disabled={away(m)}
          onClick={() => {
            chooseModel(key, m.id);
            set({ sheet: null });
          }}
        >
          <span className="check">{tick && <Icon name="check" />}</span>
          <span className="t">
            <b>{m.name}</b>
            <small>
              {away(m) ? t("notHere") : top ? top.label : facts(m, t)}
            </small>
          </span>
          <span className="v">
            ≈ {usd(typical(m))}
            <br />
            {t(draws(m) ? "perPicture" : "perMessage")}
          </span>
        </button>
        <button
          className="dots"
          aria-label={t("details") + ": " + m.name}
          onClick={() =>
            set({ sheet: { name: "model", model: m, from: "picker" } })
          }
        >
          <Icon name="info" />
        </button>
      </div>
    );
  };
  // Pictures come second, right after the quick answers (Denis, 2026-12-22).
  const ordered = [...tasks];
  const at = ordered.findIndex((g) => g.task === "image");
  if (at > 1) ordered.splice(1, 0, ...ordered.splice(at, 1));
  const pairs = ordered
    .map((group) => {
      const best = byId(group.best);
      const cheaper = byId(group.cheaper);
      const closed = byId(group.closed ?? null);
      return (
        (best || cheaper || closed) && (
          <div key={group.task}>
            <h3 className="sec">
              {group.icon && <span aria-hidden="true">{group.icon} </span>}
              {group.title}
            </h3>
            <div className="list">
              {best && row(best, { group, label: t("bestChoice") })}
              {cheaper && row(cheaper, { group, label: t("cheaperChoice") })}
              {closed && row(closed, { group, label: makerName(closed) })}
            </div>
          </div>
        )
      );
    })
    .filter(Boolean);
  return (
    <Sheet title={t("chooseModel")} kind="picker">
      {search}
      {none}
      {pairs}
      {last.length > 0 && (
        <>
          <h3 className="sec">{t("recent")}</h3>
          <div className="list">{last.map((m) => row(m))}</div>
        </>
      )}
      {rest.length > 0 && (
        <>
          {(last.length > 0 || pairs.length > 0) && (
            <h3 className="sec">{t("allModels")}</h3>
          )}
          <div className="list">{rest.map((m) => row(m))}</div>
        </>
      )}
    </Sheet>
  );
}

/** S3d. */
export function Card({
  model: m,
  from,
}: {
  model: Model;
  from: "picker" | null;
}) {
  const t = useT();
  const guest = useStore((s) => !s.token);
  return (
    <Sheet
      title={m.name}
      onClose={() => set({ sheet: from && { name: from } })}
    >
      {m.description && <p className="about">{m.description}</p>}
      {away(m) && <p className="sub">{t("e_model_not_in_your_country")}</p>}
      <p className="sub">
        {m.title && m.title + " · "}
        {t(m.maker ? "gptClaudeModel" : "openModel")}
        {m.reasoning_effort && " · " + t("thinks")}
      </p>
      {draws(m) ? (
        <>
          <p className="sub">{t("pictureCard")}</p>
          <div className="kv">
            <div>
              {t("picturesRow")}
              <b>≈ {usd(typical(m))}</b>
              {t("perPicture")}
            </div>
          </div>
        </>
      ) : (
        <div className="kv">
          <div>
            {t("typical")}
            <b>≈ {usd(typical(m))}</b>
            {t("typicalSub", m.typical_output_tokens)}
          </div>
          <div>
            {t("input")}
            <b>{million(m.pricing.prompt)}</b>
            {t("per1m")}
          </div>
          <div>
            {t("output")}
            <b>{million(m.pricing.completion)}</b>
            {t("per1m")}
          </div>
          <div>
            {t("contextTitle")}
            <b>{short(m.context_length)}</b>
            {t("pages", Math.max(1, Math.round(m.context_length / 430)))}
          </div>
        </div>
      )}
      <div className="list">
        <div className="li">
          <span className="t">
            {t("modelId")}
            <small className="mono">{m.id}</small>
          </span>
          <CopyButton text={m.id} />
        </div>
      </div>
      <button
        className="btn"
        onClick={() => {
          chooseModel(NEW, m.id);
          if (guest) wantLogin({ name: "chat", id: null });
          else go({ name: "chat", id: null });
        }}
      >
        {t(guest ? "connectToStart" : "startWith")}
      </button>
    </Sheet>
  );
}

export function CopyButton({
  text,
  name,
  className = "copy",
}: {
  text: string;
  name?: string;
  className?: string;
}) {
  const t = useT();
  const [done, setDone] = useState(false);
  return (
    <button
      className={className}
      onClick={() =>
        copy(text).then(
          () => {
            setDone(true);
            setTimeout(() => setDone(false), 1500);
          },
          () => say(t("e_unknown")),
        )
      }
    >
      {done ? t("copied") : (name ?? t("copy"))}
    </button>
  );
}

/** Pages on `.ton` have no https, and browsers give them no clipboard: then the old way. */
async function copy(text: string) {
  if (navigator.clipboard) return navigator.clipboard.writeText(text);
  const area = document.createElement("textarea");
  area.value = text;
  area.style.position = "fixed";
  // Outside an open dialog nothing can be selected.
  const place = document.querySelector("dialog[open]") ?? document.body;
  place.append(area);
  area.select();
  const ok = document.execCommand("copy");
  area.remove();
  if (!ok) throw new Error("no copy");
}
