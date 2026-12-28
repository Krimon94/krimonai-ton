import { useSyncExternalStore } from "react";
import type {
  Account,
  ApiKey,
  Asset,
  Balance,
  Channel,
  Chat,
  Message,
  Group,
  Model,
  Receipt,
} from "./api.ts";
import type { Pending } from "./money.ts";
import {
  LANGUAGES,
  TEXTS,
  fill,
  isLanguage,
  type Key,
  type Language,
} from "./texts.ts";

export type ThemeWish = "system" | "light" | "dark";

/** Pages live in the address after `#`, so Back works and the site stays a folder of files. */
export type Page =
  | { name: "chat"; id: string | null }
  | { name: (typeof PLAIN)[number] };

export const PANELS = [
  "profile",
  "balance",
  "history",
  "api",
  "referrals",
  "logins",
] as const;
const PLAIN = [
  "chats",
  "models",
  "terms",
  "privacy",
  "exit",
  ...PANELS,
] as const;
/** On a wide screen these stand beside the chat. */
export const isPanel = (page: Page) =>
  (PANELS as readonly string[]).includes(page.name);

/** What lies over the page: one thing at a time. */
export type Sheet =
  | {
      name:
        | "language"
        | "logout"
        | "logoutEverywhere"
        | "deleteAll"
        | "picker"
        | "checking";
    }
  | { name: "rules"; changed: boolean }
  | { name: "other"; address: string; go: () => void; back: () => void }
  | { name: "rename" | "delete"; chat: Chat }
  | { name: "receipt"; receipt: Receipt }
  | { name: "picture"; src: string; file: string }
  | { name: "model"; model: Model; from: "picker" | null }
  | { name: "short"; needed: string }
  | {
      name: "both";
      chat: string;
      text: string;
      needed: string;
      main: Asset;
      other: Asset;
    }
  | { name: "withdraw"; channel: Channel }
  | { name: "ways"; channel: Channel }
  | { name: "newKey"; title: string; secret: string }
  | { name: "renameKey" | "revoke"; key: ApiKey }
  | {
      name: "sure";
      title: string;
      text: string;
      button: string;
      yes: () => Promise<void>;
    };

/** An answer that is being written. `chat` is null until the gateway has made the chat. */
export interface Live {
  chat: string | null;
  question: string | null;
  model: string;
  text: string;
  thinking: boolean;
  stopped: boolean;
  abort: AbortController;
}

/** Why the last request in a chat gave nothing. The question is kept for Retry. */
export interface Failure {
  code: string;
  model: string;
  question: string | null;
}

export interface Talk {
  messages: Message[];
  more: boolean;
}

export interface State {
  language: Language;
  theme: ThemeWish;
  /** The person asked for GPT and Claude (an optional box in the rules, or the profile). */
  gptClaude: boolean;
  page: Page;
  /** The chat that is or was open: on a wide screen it stays beside the profile. */
  chat: string | null;
  sheet: Sheet | null;
  note: string | null;
  online: boolean;
  down: boolean;
  token: string | null;
  account: Account | null;
  /** The wallet whose session ended: the device still knows it. */
  ended: string | null;
  models: Model[] | null;
  /** Tasks for the model picker, in order; the first one's best is the default. */
  groups: Group[];
  balance: Balance | null;
  pending: Pending[];
  /** What came back to the wallet last. */
  returned: { id: string; asset: Asset; amount: number } | null;
  keys: ApiKey[] | null;
  chats: Chat[] | null;
  talks: Record<string, Talk>;
  /** Key: chat id, or 'new'. */
  live: Record<string, Live>;
  failures: Record<string, Failure>;
  drafts: Record<string, string>;
  /** The model chosen in a chat. */
  chosen: Record<string, string>;
  recent: string[];
  /** The size of the next picture, such as `1024x1024`. */
  size: string;
  /** How much each model thinks, by model id; kept on this device. */
  efforts: Record<string, string>;
}

/** Private windows may refuse storage: then settings last until the page closes. */
export const memory = {
  get(key: string): string | null {
    try {
      return localStorage.getItem("kai." + key);
    } catch {
      return null;
    }
  },
  set(key: string, value: string | null) {
    try {
      if (value === null) localStorage.removeItem("kai." + key);
      else localStorage.setItem("kai." + key, value);
    } catch {
      // nothing to do
    }
  },
};

export function readPage(hash: string): Page {
  const path = hash.replace(/^#\/?/, "");
  const plain = PLAIN.find((p) => p === path);
  if (plain) return { name: plain };
  const id = /^c\/([\w-]+)$/.exec(path)?.[1];
  return { name: "chat", id: id ?? null };
}

function firstLanguage(): Language {
  const saved = memory.get("language");
  if (isLanguage(saved)) return saved;
  for (const l of navigator.languages ?? []) {
    const code = l.slice(0, 2).toLowerCase();
    if (isLanguage(code)) return code;
  }
  return "en";
}

function firstTheme(): ThemeWish {
  const saved = memory.get("theme");
  return saved === "light" || saved === "dark" ? saved : "system";
}

/** Everything that belongs to a person and must go when they leave. */
export const nobody = () => ({
  token: null,
  account: null,
  ended: null,
  balance: null,
  pending: [],
  returned: null,
  keys: null,
  chats: null,
  talks: {},
  live: {},
  failures: {},
  drafts: {},
  chosen: {},
  recent: [],
  size: memory.get("size") ?? "1024x1024",
  efforts: readEfforts(),
  sheet: null,
  note: null,
});

/** Somebody's link: `?r=<code>`, or `/<code>` where the server allows it. The first one counts.
 *  A guest keeps it in the address until the login, so an address copied into another
 *  browser still names the inviter. */
function invitation() {
  const code =
    new URLSearchParams(location.search).get("r") ??
    /^\/([\w-]+)$/.exec(location.pathname)?.[1];
  if (!code || !/^[\w-]{6,48}$/.test(code)) return;
  if (!memory.get("came")) memory.set("came", code);
  if (memory.get("token")) return clearInvitation();
  const { pathname, hash } = location;
  history.replaceState(
    null,
    "",
    (pathname === "/" + code ? "/" : pathname) +
      "?r=" +
      (memory.get("came") ?? code) +
      hash,
  );
}

/** After the login the gateway knows the inviter, and the address is plain again. */
export function clearInvitation() {
  const { pathname, hash } = location;
  history.replaceState(
    null,
    "",
    (/^\/[\w-]{6,48}$/.test(pathname) ? "/" : pathname) + hash,
  );
}
invitation();

/** The chat beside an open panel outlives a reload of this tab, not the tab itself. */
const tab = {
  get: () => {
    try {
      return memory.get("token") ? sessionStorage.getItem("kai.chat") : null;
    } catch {
      return null;
    }
  },
  set: (chat: string | null) => {
    try {
      if (chat) sessionStorage.setItem("kai.chat", chat);
      else sessionStorage.removeItem("kai.chat");
    } catch {
      // nothing to do
    }
  },
};

function readEfforts(): Record<string, string> {
  try {
    const kept = JSON.parse(memory.get("efforts") ?? "{}");
    return kept && typeof kept === "object" && !Array.isArray(kept) ? kept : {};
  } catch {
    return {};
  }
}

const first = readPage(location.hash);

let state: State = {
  ...nobody(),
  language: firstLanguage(),
  theme: firstTheme(),
  gptClaude: memory.get("gptClaude") === "1",
  page: first,
  chat: first.name === "chat" ? first.id : tab.get(),
  online: navigator.onLine,
  down: false,
  models: null,
  groups: [],
};
tab.set(state.chat);

const listeners = new Set<() => void>();

export const get = () => state;

export function set(patch: Partial<State> | ((s: State) => Partial<State>)) {
  const old = state;
  state = { ...state, ...(typeof patch === "function" ? patch(state) : patch) };
  if (state.chat !== old.chat || state.token !== old.token)
    tab.set(state.token ? state.chat : null);
  listeners.forEach((l) => l());
}

export function useStore<T>(pick: (s: State) => T): T {
  return useSyncExternalStore(
    (l) => (listeners.add(l), () => listeners.delete(l)),
    () => pick(state),
  );
}

/** A record without one of its keys. */
export function without<T>(
  record: Record<string, T>,
  key: string,
): Record<string, T> {
  const { [key]: _, ...rest } = record;
  return rest;
}

// ---- pages

export function address(page: Page): string {
  if (page.name !== "chat") return "#/" + page.name;
  return page.id ? "#/c/" + page.id : "#/";
}

export function go(page: Page, replace = false) {
  if (address(page) !== address(state.page))
    history[replace ? "replaceState" : "pushState"](null, "", address(page));
  turn(page);
}

const turn = (page: Page) =>
  set((s) => ({
    page,
    chat: page.name === "chat" ? page.id : s.chat,
    sheet: null,
  }));

addEventListener("popstate", () => turn(readPage(location.hash)));
addEventListener("online", () => set({ online: true }));
addEventListener("offline", () => set({ online: false }));

// ---- language

export const t = (key: Key, ...gaps: (string | number)[]) =>
  fill(TEXTS[state.language][key], gaps);

/** For components: they are drawn again when the language changes. */
export function useT() {
  useStore((s) => s.language);
  return t;
}

export function applyLanguage() {
  document.documentElement.lang = state.language;
}

export const languages = Object.entries(LANGUAGES) as [Language, string][];

// ---- theme

const dark = matchMedia("(prefers-color-scheme: dark)");

export const isDark = (wish: ThemeWish) =>
  wish === "system" ? dark.matches : wish === "dark";

export function applyTheme() {
  const name = isDark(state.theme) ? "dark" : "light";
  document.documentElement.dataset.theme = name;
  themeListeners.forEach((l) => l(name));
}

const themeListeners = new Set<(name: "dark" | "light") => void>();
export const onTheme = (l: (name: "dark" | "light") => void) =>
  themeListeners.add(l);

/** Kept on this device only. */
export function setGptClaude(on: boolean) {
  memory.set("gptClaude", on ? "1" : null);
  set({ gptClaude: on });
}

export function setTheme(theme: ThemeWish) {
  memory.set("theme", theme === "system" ? null : theme);
  set({ theme });
  applyTheme();
}

dark.addEventListener("change", () => {
  applyTheme();
  set({});
});

// ---- a short note at the bottom

let timer: ReturnType<typeof setTimeout> | undefined;
export function say(note: string) {
  clearTimeout(timer);
  set({ note });
  timer = setTimeout(() => set({ note: null }), 6000);
}
