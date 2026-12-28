// Chats, answers, money. Plain functions over the store.
import {
  Trouble,
  call,
  codeOf,
  stream,
  type Account,
  type Ask,
  type Asset,
  type Balance,
  type Chat,
  type Drawn,
  type Group,
  type Message,
  type Model,
} from "./api.ts";
import { effort, levels } from "./efforts.ts";
import { flow } from "./flow.ts";
import { offered, visible } from "./gptclaude.ts";
import { follow } from "./money.ts";
import { forgetAll, forgetChat, keep, toBlob } from "./pictures.ts";
import { get, go, memory, say, set, t, without, type Live } from "./store.ts";

export const NEW = "new";
/** A new chat set aside by New chat while it waits for its id: "wait-…" (park). */
const WAIT = "wait-";
/** A chat the gateway has not named yet. */
const unnamed = (key: string) => key === NEW || key.startsWith(WAIT);

/** New chat while the new chat still waits: its question and answer move aside, under a key of
 * their own, and go on there; the page opens empty. The chat shows in the list once it has its id. */
export function park() {
  const live = get().live[NEW];
  if (!live) return;
  const key = WAIT + Math.random().toString(36).slice(2);
  set((s) => ({
    live: { ...without(s.live, NEW), [key]: live },
    talks: s.talks[NEW]
      ? { ...without(s.talks, NEW), [key]: s.talks[NEW] }
      : s.talks,
    chosen: s.chosen[NEW] ? { ...s.chosen, [key]: s.chosen[NEW] } : s.chosen,
  }));
}

const pause = (ms: number) => new Promise((r) => setTimeout(r, ms));

/** Runs `f` with the answer only if the same person is still here. */
async function mine<T>(answer: Promise<T>, f: (a: T) => void) {
  const { token } = get();
  const a = await answer;
  if (get().token === token) f(a);
}

// ---- what the pages need

let running: string | null = null;

export async function refresh() {
  const { token, models, chats, chat, talks } = get();
  const job = token + " " + chat;
  if (running === job) return;
  running = job;
  const jobs: Promise<unknown>[] = [];
  if (!models) jobs.push(loadModels());
  if (token) {
    // The page was opened while the service was away.
    if (!get().account)
      jobs.push(
        mine(call<Account>("GET", "/api/me"), (account) =>
          set({ account }),
        ).then(loadBalance),
      );
    else jobs.push(loadBalance());
    if (!get().recent.length) set({ recent: readRecent() });
    if (!chats) jobs.push(loadChats());
    if (chat && !talks[chat]) jobs.push(loadTalk(chat));
  }
  await Promise.allSettled(jobs);
  if (running === job) running = null;
}

/** In the page's language: task names and cards come translated. Aliases are for programs. */
export function loadModels() {
  const { language } = get();
  return call<{ data: Model[]; groups?: Group[] }>(
    "GET",
    "/v1/models?language=" + language,
  ).then(({ data, groups }) => {
    if (get().language === language)
      set({
        models: data.filter((m) => !m.alias_of),
        groups: groups ?? [],
      });
  });
}

export const loadBalance = () =>
  mine(call<Balance>("GET", "/api/balance"), (balance) => {
    set({ balance });
    follow(balance);
  });
export const loadChats = () =>
  mine(call<{ chats: Chat[] }>("GET", "/api/chats"), ({ chats }) =>
    set({ chats }),
  );

type Page = { messages: Message[]; more: boolean };

export async function loadTalk(id: string) {
  try {
    await mine(call<Page>("GET", `/api/chats/${id}/messages`), (talk) =>
      set((s) => ({ talks: { ...s.talks, [id]: talk } })),
    );
  } catch (e) {
    if (codeOf(e) !== "not_found" || get().chat !== id) return;
    if (get().page.name === "chat") go({ name: "chat", id: null }, true);
    else set({ chat: null });
  }
}

export async function loadEarlier(id: string) {
  const first = get().talks[id]?.messages[0];
  if (!first) return;
  await mine(
    call<Page>(
      "GET",
      `/api/chats/${id}/messages?before=${encodeURIComponent(first.id)}`,
    ),
    (old) =>
      set((s) => {
        const talk = s.talks[id];
        if (!talk || talk.messages[0]?.id !== first.id) return {};
        return {
          talks: {
            ...s.talks,
            [id]: {
              messages: [...old.messages, ...talk.messages],
              more: old.more,
            },
          },
        };
      }),
  );
}

// ---- models

function readRecent(): string[] {
  try {
    const list = JSON.parse(memory.get("recent") ?? "[]");
    return Array.isArray(list)
      ? list.filter((m) => typeof m === "string").slice(0, 3)
      : [];
  } catch {
    return [];
  }
}

/** The model of a chat: the chosen one, else the one that answered last, else the last used. */
export function modelOf(key: string, s = get()): Model | undefined {
  // Without GPT, Claude and Gemini their models are not offered, so none of them stays chosen:
  // the open kin of the same task takes its place.
  const known = (id?: string) =>
    offered(s.models, s.groups, s.gptClaude, !s.token, id);
  const answered = s.talks[key]?.messages.findLast((m) => m.receipt)?.receipt
    ?.model;
  return (
    known(s.chosen[key]) ??
    known(answered) ??
    s.recent.map(known).find(Boolean) ??
    known(s.groups[0]?.best) ??
    visible(s.models, s.gptClaude, !s.token)?.[0]
  );
}

/** The size of a picture: the one chosen, if this model makes it, else the usual one. */
export function pictureSize(m: Model): string {
  const want = get().size;
  return m.sizes?.includes(want) ? want : (m.sizes?.[0] ?? "1024x1024");
}

/** "1536x1024" as "3:2". */
export function ratio(size: string): string {
  if (!/^\d+x\d+$/.test(size)) return size.toUpperCase(); // "2k" is "2K"
  const [w, h] = size.split("x").map(Number);
  const d = (a: number, b: number): number => (b ? d(b, a % b) : a);
  const g = d(w, h) || 1;
  return `${w / g}:${h / g}`;
}

export const levelsOf = levels;

/** The level of thinking for this model on this device. */
export function effortOf(m: Model | undefined): string | undefined {
  return effort(m, get().efforts);
}

export function chooseEffort(id: string, level: string) {
  const efforts = { ...get().efforts, [id]: level };
  memory.set("efforts", JSON.stringify(efforts));
  set({ efforts });
}

export function chooseSize(size: string) {
  memory.set("size", size);
  set({ size });
}

export function chooseModel(key: string, id: string) {
  const recent = [id, ...get().recent.filter((r) => r !== id)].slice(0, 3);
  memory.set("recent", JSON.stringify(recent));
  // A refusal of the old model is no longer the answer to the question: another model, no notice.
  set((s) => ({
    recent,
    chosen: { ...s.chosen, [key]: id },
    failures:
      s.failures[key] && s.failures[key].model !== id
        ? without(s.failures, key)
        : s.failures,
  }));
}

export const nameOf = (id: string) =>
  get().models?.find((m) => m.id === id)?.name ?? id;

/** A model that makes pictures, not text. */
export const draws = (m: Model | undefined) => m?.kind === "image";

/** An ordinary message: a question of 500 tokens and the model's usual answer.
 * For a picture model: one picture. */
export const typical = (m: Model) =>
  draws(m)
    ? Number(m.pricing.image_by_size?.[pictureSize(m)] ?? m.pricing.image ?? 0)
    : 500 * Number(m.pricing.prompt) +
      m.typical_output_tokens * Number(m.pricing.completion);

// ---- money

/** Not those that the owner has just sent on their way out: the gateway sees it on the chain
 *  a few seconds later, and in between this device must not spend from them. */
export const openChannels = (b: Balance | null) =>
  b?.channels.filter(
    (c) =>
      c.stage === "open" &&
      !get().pending.some((p) => p.id === c.id && p.step === "leaving"),
  ) ?? [];

export async function payWith(asset: Asset) {
  try {
    // No note: the coin, the line under the field and the tag on the balance all change.
    await mine(call("PATCH", "/api/balance", { asset }), () =>
      set((s) => ({
        balance: s.balance && { ...s.balance, pays_with: asset },
      })),
    );
  } catch {
    say(t("e_unknown"));
  }
}

// ---- names and deleting

export async function rename(chat: Chat, title: string) {
  await call("PATCH", `/api/chats/${chat.id}`, { title });
  set((s) => ({
    chats:
      s.chats && s.chats.map((c) => (c.id === chat.id ? { ...c, title } : c)),
    sheet: null,
  }));
}

function forget(id: string) {
  get().live[id]?.abort.abort();
  set((s) => ({
    chats: s.chats && s.chats.filter((c) => c.id !== id),
    talks: without(s.talks, id),
    live: without(s.live, id),
    failures: without(s.failures, id),
    drafts: without(s.drafts, id),
    sheet: null,
  }));
  if (get().chat === id) {
    if (get().page.name === "chat") go({ name: "chat", id: null }, true);
    else set({ chat: null });
  }
}

export async function remove(chat: Chat) {
  await call("DELETE", `/api/chats/${chat.id}`);
  forget(chat.id);
  forgetChat(chat.id);
}

export async function removeAll() {
  await call("DELETE", "/api/chats");
  forgetAll();
  [
    ...new Set([
      ...(get().chats ?? []).map((c) => c.id),
      ...Object.keys(get().talks),
      ...Object.keys(get().live),
    ]),
  ].forEach(forget);
  set({ chats: [], talks: {}, failures: {}, drafts: {} });
}

// ---- answers

export const setDraft = (key: string, text: string) =>
  set((s) => ({ drafts: { ...s.drafts, [key]: text } }));

/** Messages up to the last question: a retry writes a new answer to it. */
const toQuestion = (list: Message[]) =>
  list.slice(0, list.findLastIndex((m) => m.role === "user") + 1);

/** The messages to show while an answer is written. */
export const shown = (list: Message[], live: Live | undefined) =>
  live && live.question === null ? toQuestion(list) : list;

/** Asks the model. `question` null: answer the last saved question again. */
/** `both`: the person agreed to pay from both channels if the main one is not enough. */
export async function ask(key: string, question: string | null, both = false) {
  const model = modelOf(key);
  if (!model || get().live[key]) return;
  const { token } = get();
  const abort = new AbortController();
  const known = new Set(get().chats?.map((c) => c.id));
  const seen = new Set(get().talks[key]?.messages.map((m) => m.id));
  const live: Live = {
    chat: key === NEW ? null : key,
    question,
    model: model.id,
    text: "",
    thinking: false,
    stopped: false,
    abort,
  };
  chooseModel(key, model.id);
  set((s) => ({
    live: { ...s.live, [key]: live },
    failures: without(s.failures, key),
  }));

  // Where the answer is written: changes when a new chat is set aside (park) and when it gets its id.
  let at = key;
  let code: string | null = null;
  let begun = false;
  let answered = false;
  const here = () => {
    if (get().token !== token) return false;
    if (get().live[at]?.abort === abort) return true;
    const moved = Object.entries(get().live).find(
      ([, l]) => l?.abort === abort,
    );
    if (moved) at = moved[0];
    return !!moved;
  };
  const change = (patch: Partial<Live>) =>
    here() &&
    set((s) => ({ live: { ...s.live, [at]: { ...s.live[at]!, ...patch } } }));

  /** The gateway made the chat: everything kept under `new` moves to its id. */
  const move = (chat: Chat) => {
    const from = at;
    // Set aside, the chat is not the open page any more.
    const wasOpen = from === NEW && get().chat === null;
    set((s) => ({
      chats: [chat, ...(s.chats ?? []).filter((c) => c.id !== chat.id)],
      live: {
        ...without(s.live, from),
        [chat.id]: { ...s.live[from]!, chat: chat.id },
      },
      chosen: { ...without(s.chosen, from), [chat.id]: model.id },
      talks: {
        ...(from === NEW ? s.talks : without(s.talks, from)),
        [chat.id]: s.talks[chat.id] ?? { messages: [], more: false },
      },
    }));
    at = chat.id;
    if (wasOpen) {
      if (get().page.name === "chat") go({ name: "chat", id: chat.id }, true);
      else set({ chat: chat.id });
    }
  };

  if (draws(model)) {
    await draw();
    return;
  }

  const words = flow((text) => change({ text, thinking: false }));

  try {
    const body: Ask = { chat: live.chat, model: model.id };
    const effort = effortOf(model);
    if (effort) body.reasoning_effort = effort;
    if (question !== null) body.content = question;
    if (both) body.both_channels = true;
    for await (const e of await stream("/api/chat", body, abort.signal)) {
      if (!here()) return;
      begun = true;
      if (e.error) {
        code = e.error.code ?? "unknown";
      } else if (e.answer) {
        answered = true;
        const answer: Message = e.answer;
        await words.end();
        if (!here()) return;
        set((s) => {
          const talk = s.talks[at] ?? { messages: [], more: false };
          const old =
            question === null ? toQuestion(talk.messages) : talk.messages;
          return {
            talks: {
              ...s.talks,
              [at]: { ...talk, messages: [...old, answer] },
            },
          };
        });
      } else if ("chat" in e) {
        const now = Math.floor(Date.now() / 1000);
        if (unnamed(at) && e.chat)
          move({
            id: e.chat,
            title: e.title ?? "",
            created_at: now,
            updated_at: now,
          });
        if (e.question) {
          set((s) => {
            const talk = s.talks[at] ?? { messages: [], more: false };
            return {
              talks: {
                ...s.talks,
                [at]: { ...talk, messages: [...talk.messages, e.question] },
              },
            };
          });
        }
        change({ question: null });
        touch(at, now);
      } else {
        const delta = e.choices?.[0]?.delta ?? {};
        if (delta.content) {
          words.add(delta.content);
        } else if (
          delta.reasoning_content &&
          !words.text &&
          !get().live[at]?.thinking
        ) {
          change({ thinking: true });
        }
      }
    }
    if (!answered && !code) code = "unreachable";
  } catch (e) {
    if (!here()) return;
    code = e instanceof Trouble ? e.code : "unreachable";
  } finally {
    words.halt();
  }
  if (!here()) return;

  // We left (Stop, or the line broke), so the end of the answer is only at the gateway.
  if (
    !answered &&
    (abort.signal.aborted || (begun && code === "unreachable"))
  ) {
    change({ text: words.text, stopped: true });
    answered = await settle();
    if (!here()) return;
    code = "unreachable";
  }
  const saved = get().live[at]?.question === null;
  set((s) => ({
    live: without(s.live, at),
    failures: answered
      ? s.failures
      : {
          ...s.failures,
          [at]: {
            code: code ?? "unknown",
            model: model.id,
            question: saved ? null : question,
          },
        },
  }));
  loadBalance().catch(() => {});

  /** A picture: one call, no stream. The picture is kept on this device, the chat keeps a line.
   * Stop only stops waiting here: the gateway still charges a picture that came. */
  async function draw() {
    // Again for the last question: the gateway takes a prompt each time.
    const prompt =
      question ??
      get().talks[key]?.messages.findLast((m) => m.role === "user")?.content ??
      "";
    let failed: string | null = null;
    try {
      const body: Ask = { chat: live.chat, model: model!.id, content: prompt };
      if (both) body.both_channels = true;
      body.size = pictureSize(model!);
      const made = await call<Drawn>("POST", "/api/images", body, abort.signal);
      if (!here()) return;
      const pictures = made.images
        .map((p) => toBlob(p.b64_json, p.mime))
        .filter((b): b is Blob => !!b);
      const now = Math.floor(Date.now() / 1000);
      if (unnamed(at) && made.chat)
        move({
          id: made.chat,
          title: made.title ?? "",
          created_at: now,
          updated_at: now,
        });
      const line = made.answer;
      if (line && pictures.length) await keep(line.id, at, pictures);
      if (!here()) return;
      set((s) => {
        const talk = s.talks[at] ?? { messages: [], more: false };
        const added = [made.question, line].filter((m): m is Message => !!m);
        return {
          talks: {
            ...s.talks,
            [at]: { ...talk, messages: [...talk.messages, ...added] },
          },
        };
      });
      touch(at, now);
    } catch (e) {
      if (!here()) return;
      failed = abort.signal.aborted
        ? "unreachable"
        : e instanceof Trouble
          ? e.code
          : "unreachable";
    }
    if (!here()) return;
    set((s) => ({
      live: without(s.live, at),
      failures:
        failed === null
          ? s.failures
          : {
              ...s.failures,
              [at]: { code: failed, model: model!.id, question: prompt },
            },
    }));
    loadBalance().catch(() => {});
  }

  /** Waits until the gateway has saved the answer that we left. */
  async function settle(): Promise<boolean> {
    for (const ms of [200, 400, 800, 1500, 2500, 4000]) {
      await pause(ms);
      if (!here()) return false;
      try {
        if (unnamed(at)) {
          const { chats } = await call<{ chats: Chat[] }>("GET", "/api/chats");
          const made = chats.find(
            (c) => !known.has(c.id) && !get().talks[c.id],
          );
          if (!here()) return false;
          if (!made) continue;
          move(made);
        }
        const talk = await call<Page>("GET", `/api/chats/${at}/messages`);
        if (!here()) return false;
        const last = talk.messages.at(-1);
        if (last?.role !== "assistant" || seen.has(last.id)) continue;
        set((s) => ({ talks: { ...s.talks, [at]: talk } }));
        return true;
      } catch {
        // The next try may work.
      }
    }
    return false;
  }
}

/** A chat with a new message goes to the top of the list. */
function touch(id: string, at: number) {
  set((s) => {
    const chat = s.chats?.find((c) => c.id === id);
    return chat
      ? {
          chats: [
            { ...chat, updated_at: at },
            ...s.chats!.filter((c) => c.id !== id),
          ],
        }
      : {};
  });
}

export function stop(key: string) {
  const live = get().live[key];
  if (!live || live.stopped) return;
  set((s) => ({ live: { ...s.live, [key]: { ...live, stopped: true } } }));
  live.abort.abort();
}

export function retry(key: string) {
  const failure = get().failures[key];
  return ask(key, failure?.question ?? null);
}
