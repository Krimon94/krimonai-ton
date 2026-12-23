import { useEffect, useRef, useState } from "react";
import { codeOf, type Chat } from "./api.ts";
import { remove, removeAll, rename } from "./chat.ts";
import { count, cut } from "./format.ts";
import { problem } from "./session.ts";
import { get, go, say, set, useStore, useT } from "./store.ts";
import { Empty, Icon, Sheet, Spinner, useAway } from "./ui.tsx";

const LONGEST = 60;

function when(seconds: number, language: string): string {
  const day = new Date(seconds * 1000);
  const thisYear = day.getFullYear() === new Date().getFullYear();
  return day.toLocaleDateString(language, {
    month: "short",
    day: "numeric",
    year: thisYear ? undefined : "numeric",
  });
}

const isToday = (seconds: number) =>
  new Date(seconds * 1000).toDateString() === new Date().toDateString();

/** The list of chats: the page S4 on a phone, the left column on a wide screen. */
export function Chats({ side }: { side?: boolean }) {
  const t = useT();
  const chats = useStore((s) => s.chats);
  const language = useStore((s) => s.language);
  const open = useStore((s) => s.chat);
  const live = useStore((s) => s.live);
  const [query, setQuery] = useState("");
  const [menu, setMenu] = useState<string | null>(null);
  useAway(!!menu, () => setMenu(null));

  if (!chats) return <div className="mid">{!side && <Spinner />}</div>;
  if (!chats.length)
    return side ? (
      <p className="sub side-none">{t("noChats")}</p>
    ) : (
      <div className="mid">
        <Empty icon="bubble" title={t("noChats")}>
          <p>{t("noChatsText")}</p>
          <button
            className="btn"
            onClick={() => go({ name: "chat", id: null })}
          >
            {t("startChat")}
          </button>
        </Empty>
      </div>
    );

  const wanted = query.trim().toLowerCase();
  const found = chats.filter((c) => c.title.toLowerCase().includes(wanted));
  const groups = [
    { name: t("today"), list: found.filter((c) => isToday(c.updated_at)) },
    { name: t("earlier"), list: found.filter((c) => !isToday(c.updated_at)) },
  ].filter((g) => g.list.length);

  const row = (c: Chat) => (
    <div
      className={"chat-row" + (side && c.id === open ? " on" : "")}
      key={c.id}
    >
      <button
        className="chat-name"
        onClick={() => go({ name: "chat", id: c.id })}
        title={c.title}
      >
        <span className="line">{c.title}</span>
        {!side && !isToday(c.updated_at) && (
          <small>{when(c.updated_at, language)}</small>
        )}
      </button>
      {live[c.id] && <Spinner />}
      <button
        className="dots"
        aria-label={t("more")}
        aria-expanded={menu === c.id}
        onClick={() => setMenu(menu === c.id ? null : c.id)}
      >
        <Icon name="more" />
      </button>
      {menu === c.id && (
        <div className="menu">
          <button
            onClick={() => (
              setMenu(null),
              set({ sheet: { name: "rename", chat: c } })
            )}
          >
            {t("rename")}
          </button>
          <button
            className="danger"
            onClick={() => (
              setMenu(null),
              set({ sheet: { name: "delete", chat: c } })
            )}
          >
            {t("delete")}
          </button>
        </div>
      )}
    </div>
  );

  return (
    <div className={side ? "side-chats" : "mid"}>
      {(side || chats.length > 5) && (
        <label className="search">
          <Icon name="search" />
          <input
            type="search"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
            placeholder={t("searchChats")}
            aria-label={t("searchChats")}
          />
        </label>
      )}
      {groups.map((g) => (
        <section key={g.name}>
          <h3 className="sec">{g.name}</h3>
          <div className="rows">{g.list.map(row)}</div>
        </section>
      ))}
      {!found.length &&
        (side ? (
          <p className="sub side-none">{t("nothing")}</p>
        ) : (
          <Empty icon="search" title={t("nothing")}>
            <p>{t("noMatch", query.trim())}</p>
          </Empty>
        ))}
    </div>
  );
}

/** Runs a change and shows why it failed, if it did. */
export function useWork() {
  const [busy, setBusy] = useState(false);
  return [
    busy,
    /** `stays`: the page with the button is still there afterwards. */
    async (f: () => Promise<void>, stays = false) => {
      setBusy(true);
      try {
        await f();
        if (stays) setBusy(false);
      } catch (e) {
        say(problem(codeOf(e)));
        setBusy(false);
      }
    },
  ] as const;
}

export function Rename({ chat }: { chat: Chat }) {
  const t = useT();
  return (
    <NameSheet
      title={t("renameTitle")}
      value={chat.title}
      longest={LONGEST}
      save={(title) => rename(chat, title)}
    />
  );
}

export function NameSheet({
  title: head,
  value,
  longest,
  save,
}: {
  title: string;
  value: string;
  longest: number;
  save: (name: string) => Promise<void>;
}) {
  const t = useT();
  const [title, setTitle] = useState(value);
  const [busy, work] = useWork();
  const input = useRef<HTMLInputElement>(null);
  useEffect(() => input.current?.select(), []);
  const clean = title.trim().replace(/\s+/g, " ");
  return (
    <Sheet title={head}>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          if (clean && !busy) work(() => save(clean));
        }}
      >
        <label className="field">
          <input
            ref={input}
            autoFocus
            value={title}
            onChange={(e) => setTitle(cut(e.target.value, longest))}
            aria-label={head}
          />
          <small>
            {count(title)} / {longest}
          </small>
        </label>
        <button className="btn" disabled={!clean || busy}>
          {t("save")}
        </button>
        <button
          type="button"
          className="btn gray"
          onClick={() => set({ sheet: null })}
        >
          {t("cancel")}
        </button>
      </form>
    </Sheet>
  );
}

export function Sure({
  title,
  text,
  name,
  yes,
}: {
  title: string;
  text: string;
  name?: string;
  yes: () => Promise<void>;
}) {
  const t = useT();
  const [busy, work] = useWork();
  return (
    <Sheet title={title}>
      <p className="sub wrap">{text}</p>
      <button className="btn red" disabled={busy} onClick={() => work(yes)}>
        {name ?? t("delete")}
      </button>
      <button className="btn gray" onClick={() => set({ sheet: null })}>
        {t("cancel")}
      </button>
    </Sheet>
  );
}

export function Delete({ chat }: { chat: Chat }) {
  const t = useT();
  return (
    <Sure
      title={t("deleteTitle")}
      text={t("deleteText", chat.title)}
      yes={() => remove(chat)}
    />
  );
}

export function DeleteAll() {
  const t = useT();
  const yes = async () => {
    await removeAll();
    set({ sheet: null });
    if (get().page.name === "chat") go({ name: "chat", id: null }, true);
  };
  return (
    <Sure title={t("deleteAllTitle")} text={t("deleteAllText")} yes={yes} />
  );
}
