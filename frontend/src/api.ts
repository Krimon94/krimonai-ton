import { events } from "./events.ts";
import { get, set } from "./store.ts";

/** In development Vite passes the calls on to the local gateway. */
const BASE: string =
  import.meta.env.VITE_API ||
  (import.meta.env.DEV ? "" : location.origin);

/** For programs. */
export const API_URL = (BASE || location.origin) + "/v1";

export type Asset = "gram" | "usdt";

export interface Account {
  address: string;
  language: string;
  blocked: string | null;
  /** The TON DNS name linked to the wallet last, from the gateway. */
  dns?: string;
}

export interface Chat {
  id: string;
  title: string;
  created_at: number;
  updated_at: number;
}

export interface Receipt {
  id: string;
  at: number;
  model: string;
  input_tokens: number;
  output_tokens: number;
  /** Pictures that came, for a picture model; then the tokens are 0. */
  images?: number | null;
  usd: string;
  input_usd: string;
  output_usd: string;
  asset: Asset;
  units: number;
  /** USD for one coin. */
  rate: number;
  /** The contract that paid. */
  channel: string | null;
  /** The second channel, when the first was not enough alone. */
  also: {
    asset: Asset;
    units: number;
    usd: string;
    rate: number;
    channel: string | null;
  } | null;
  settled: boolean;
  from: "site" | "api";
  /** Name of the API key; null after it was revoked. */
  key: string | null;
}

export interface Message {
  id: string;
  role: "user" | "assistant";
  content: string;
  created_at: number;
  /** `picture`: the line of a picture. The picture itself is on the device that made it. */
  ending: "whole" | "limit" | "cut" | "stopped" | "picture" | null;
  receipt: Receipt | null;
}

export interface Model {
  id: string;
  name: string;
  /** `image`: makes pictures from a text, priced per picture; it has no token fields. */
  kind?: "text" | "image";
  context_length: number;
  typical_output_tokens: number;
  pricing: {
    prompt: string;
    completion: string;
    image?: string | null;
    image_by_size?: Record<string, string>;
  };
  /** A picture model: the sizes it makes, such as `1536x1024`. */
  sizes?: string[];
  reasoning_effort: boolean;
  /** The levels of thinking it takes, as the maker names them; none listed: any usual one. */
  reasoning_efforts?: string[];
  /** The first task the model stands in, and its name in the page's language. */
  task?: string | null;
  title?: string | null;
  /** The card's plain words. */
  description?: string | null;
  /** Set on aliases such as `kai-code`: the site leaves them out. */
  alias_of?: string;
  /** A closed model: on this site only, where its maker allows it. */
  site_only?: boolean;
  /** For GPT and Claude: who made it, and whether the maker allows it where the visitor is now. */
  maker?: string;
  here?: boolean;
}

/** A task such as "Code": its best choice, maybe a cheaper one and a closed one. */
export interface Group {
  task: string;
  icon: string;
  title: string;
  alias: string;
  best: string;
  cheaper: string | null;
  closed?: string | null;
}

export interface Channel {
  id: string;
  asset: Asset;
  stage: "open" | "withdrawing" | "forced" | "closed";
  /** Everything ever put in. */
  deposited: number;
  available: number;
  available_usd: string | null;
  /** How much may still be added. */
  room: number;
  /** The contract as people write it. */
  address: string;
  /** When the owner may take the next step without us. */
  ready_at: number | null;
}

export interface Balance {
  channels: Channel[];
  pays_with: Asset | null;
  total_usd: string | null;
  gram_rate: number | null;
}

export interface ApiKey {
  id: string;
  name: string;
  /** The last four characters. */
  ending: string;
  last_used_at: number | null;
}

export interface Estimate {
  estimate_usd: string;
  /** The most this balance can pay for it. */
  max_usd: string;
  /** The most the model can take. Above `max_usd` a long answer would be cut. */
  full_usd: string;
  asset: Asset | null;
  /** Only both channels together are enough: this one pays the rest, after `asset` is empty. */
  also: Asset | null;
  error: { code: string } | null;
}

/** What `/api/images` gives: the chat, the saved question, the line and the pictures. */
export interface Drawn {
  chat: string;
  title?: string | null;
  question?: Message | null;
  answer: Message | null;
  receipt: Receipt;
  images: { b64_json: string; mime: string }[];
}

export interface Ask {
  chat: string | null;
  model: string;
  content?: string;
  /** For a picture: its size such as `1536x1024`. */
  size?: string;
  /** How much a model that thinks may think. */
  reasoning_effort?: string;
  /** The person agreed to pay from both channels. */
  both_channels?: boolean;
}

/** A refusal with the gateway's code, or `unreachable`. */
export class Trouble extends Error {
  code: string;
  constructor(code: string) {
    super(code);
    this.code = code;
  }
}

export const codeOf = (e: unknown) =>
  e instanceof Trouble ? e.code : "unknown";

async function send(
  method: string,
  path: string,
  body?: unknown,
  signal?: AbortSignal,
): Promise<Response> {
  const token = get().token;
  const headers: Record<string, string> = {};
  if (body !== undefined) headers["content-type"] = "application/json";
  if (token && path.startsWith("/api/"))
    headers.authorization = "Bearer " + token;
  let answer: Response;
  try {
    answer = await fetch(BASE + path, {
      method,
      headers,
      body: body === undefined ? undefined : JSON.stringify(body),
      signal,
      credentials: "omit",
      cache: "no-store",
    });
  } catch (e) {
    if (signal?.aborted) throw e;
    set({ down: true });
    throw new Trouble("unreachable");
  }
  if (answer.ok) {
    if (get().down) set({ down: false });
    return answer;
  }
  // Only the gateway answers with a code. Anything else comes from a proxy before it.
  const code: unknown = await answer.json().then(
    (b) => b?.error?.code,
    () => null,
  );
  if (typeof code !== "string") {
    set({ down: true });
    throw new Trouble("unreachable");
  }
  if (get().down) set({ down: false });
  if (code === "session_ended" && token && get().token === token) ended();
  throw new Trouble(code);
}

let ended = () => {};
export const onEnded = (f: () => void) => (ended = f);

export async function call<T>(
  method: string,
  path: string,
  body?: unknown,
  signal?: AbortSignal,
): Promise<T> {
  const answer = await send(method, path, body, signal);
  return answer.json().catch(() => {
    throw new Trouble("unreachable");
  });
}

export async function stream(path: string, body: unknown, signal: AbortSignal) {
  const answer = await send("POST", path, body, signal);
  if (!answer.body) throw new Trouble("unreachable");
  return events(answer.body);
}
