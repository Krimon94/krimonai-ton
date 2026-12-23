// Login and leaving. One account is one wallet; the wallet signs `ton_proof`, the gateway gives a token.
import type { ConnectedWallet, TonConnectUI } from "@tonconnect/ui";
import { Trouble, call, codeOf, onEnded, type Account } from "./api.ts";
import { refresh } from "./chat.ts";
import { forgetAll } from "./pictures.ts";
import {
  clearInvitation,
  get,
  go,
  isDark,
  memory,
  nobody,
  onTheme,
  say,
  set,
  t,
  type Page,
  type State,
} from "./store.ts";
import { NAME_DELAYS, keepName } from "./format.ts";
import { cardName, thisDevice } from "./device.ts";
import { TEXTS, type Key, type Language } from "./texts.ts";

/** Wallets read the name and the icon of the site here. It must be on https: MyTonWallet
 *  loads it through its own server, which cannot reach this computer. That server also keeps the
 *  file for hours and does not mind a `?`: whoever changes the file gives it a new name. */
const MANIFEST: string =
  import.meta.env.VITE_MANIFEST ??
  (import.meta.env.MODE === "stand"
    ? location.origin + "/wallet.json"
    : (import.meta.env.VITE_MANIFEST_BASE ?? location.origin + "/wallets") +
        "/" +
        cardName(thisDevice()) +
        ".json");

export const problem = (code: string, model = "") => {
  const key = "e_" + code;
  return t((key in TEXTS.en ? key : "e_unknown") as Key, model);
};

// ---- TON Connect. It is large, so it is loaded when somebody wants to log in.

const look = () => ({
  // It speaks only these two.
  language: (get().language === "ru" ? "ru" : "en") as Language,
  uiPreferences: { theme: (isDark(get().theme) ? "DARK" : "LIGHT") as never },
});

/** TON Connect shows only wallets of its own list. The local stand adds its test wallet;
 *  a build has another mode, so this is cut out of it. */
const stand =
  import.meta.env.MODE === "stand"
    ? {
        walletsListConfiguration: {
          includeWallets: [
            {
              name: "Stand wallet",
              appName: "standwallet",
              jsBridgeKey: "standwallet",
              imageUrl: location.origin + "/icon.svg",
              aboutUrl: location.origin,
              platforms: ["chrome", "safari", "firefox", "ios", "android"],
            },
          ],
        },
      }
    : {};

let loading: Promise<TonConnectUI> | null = null;

export function loadWallets(): Promise<TonConnectUI> {
  loading ??= import("@tonconnect/ui").then(
    ({ TonConnectUI }) => {
      const ui = new TonConnectUI({
        manifestUrl: MANIFEST,
        analytics: { mode: "off" },
        ...look(),
        ...stand,
      } as never);
      onTheme(() => (ui.uiOptions = look() as never));
      ui.onStatusChange(
        (w) => (w ? memory.set("linked", "1") : unlinked()),
        () => {},
      );
      return ui;
    },
    (e) => {
      loading = null;
      throw e;
    },
  );
  return loading;
}

/** Whoever removes the site in the wallet leaves it here too (Denis, 2026-12-20). `linked` stands
 *  while a wallet is connected on this device, so our own disconnecting does not count. */
function unlinked() {
  if (!memory.get("linked")) return;
  memory.set("linked", null);
  if (!get().token) return;
  logOut();
  say(t("walletLeft"));
}

/** Disconnects from our side. When the wallet cannot be told (its bridge is away), the
 *  connection kept in this browser is forgotten anyway: a login always asks anew. */
export async function drop(ui: TonConnectUI) {
  memory.set("linked", null);
  if (!ui.connected) return;
  await ui.disconnect().catch(() => forget());
}

/** TON Connect keeps its connection in this browser under its own names. */
function forget() {
  try {
    for (const key of Object.keys(localStorage))
      if (key.startsWith("ton-connect")) localStorage.removeItem(key);
  } catch {
    // nothing to do
  }
}

const alreadyConnected = (e: unknown) =>
  /AlreadyConnected/.test(String((e as Error)?.name ?? "") + String(e));

/** Opens the list of wallets. A wallet extension in this browser counts for TON Connect as
 *  the browser's own wallet: it is connected at once, with our signature, and the list then
 *  fails with "already connected" (Brave with MyTonWallet, 2026-12-21). That is a login, not
 *  an error: the wallet comes through `onStatusChange`. */
async function open(ui: TonConnectUI) {
  try {
    await ui.openModal();
  } catch (e) {
    if (!alreadyConnected(e)) throw e;
  }
}

/** The wallet may have removed us while the page was closed. A wallet on a phone leaves its word at
 *  the bridge for 5 minutes only: later nothing tells us, and the session goes on. */
async function stillLinked() {
  const ui = await loadWallets();
  await ui.connectionRestored;
  if (!ui.connected) unlinked();
}

/** Opens the list of wallets. Null: the person closed it. */
async function choose(ui: TonConnectUI): Promise<ConnectedWallet | null> {
  ui.uiOptions = look() as never;
  await ui.connectionRestored;
  // An old connection has no fresh signature.
  await drop(ui);
  ui.setConnectRequestParameters({ state: "loading" });
  const challenge = call<{ payload: string }>("POST", "/api/auth/challenge");
  let stop: (() => void)[] = [];
  try {
    const wallet = new Promise<ConnectedWallet | null>((done, fail) => {
      stop.push(
        ui.onStatusChange(
          (w) => w && done(w),
          // The wallet said no, or could not read our page's card: tell it, do not hang.
          (e) => {
            const name = String((e as Error)?.name ?? "") + String(e);
            if (/reject|cancel/i.test(name)) return done(null);
            // A wallet already connected here (see `open`): take it if it signed for us.
            if (alreadyConnected(e)) {
              if (ui.wallet) return done(ui.wallet as ConnectedWallet);
              ui.disconnect().catch(() => forget());
              return fail(new Trouble("wallet_reset"));
            }
            fail(e);
          },
        ),
      );
      stop.push(
        ui.onModalStateChange(
          (m) =>
            m.status === "closed" &&
            m.closeReason === "action-cancelled" &&
            done(null),
        ),
      );
      challenge.catch(fail);
    });
    await open(ui);
    challenge.then(
      ({ payload }) =>
        quietly(() =>
          ui.setConnectRequestParameters({
            state: "ready",
            value: { tonProof: payload },
          }),
        ),
      () => ui.closeModal(),
    );
    return await wallet;
  } finally {
    stop.forEach((s) => s());
    // On a computer the QR code redraws when the parameters change and asks the wallet
    // again; after a login that is "already connected" and would undo it (Brave,
    // 2026-12-21). So the window closes first, and a word from it here is not an error.
    ui.closeModal();
    quietly(() => ui.setConnectRequestParameters(null));
  }
}

/** TON Connect may answer a change of its parameters with "already connected". */
function quietly(f: () => void) {
  try {
    f();
  } catch (e) {
    if (!alreadyConnected(e)) throw e;
  }
}

// ---- login

/** Where to go after the login. */
let wish: Page | null = null;

/** For everything that a guest may not do. */
export function wantLogin(page: Page | null = null) {
  wish = page;
  set({ sheet: { name: "rules", changed: false } });
  loadWallets().catch(() => {});
}

/** Both boxes are ticked. `version` is what the person has read. */
export async function rulesAccepted(changed: boolean) {
  try {
    const { version } = await call<{ version: string }>("GET", "/api/terms");
    if (changed) {
      const account = await call<Account>("POST", "/api/terms", { version });
      setAccount(account, { sheet: null });
    } else {
      await connect(version);
    }
  } catch (e) {
    set({ sheet: null });
    say(withDetail(e));
  }
}

/** An error that is not ours (the wallet, TON Connect) keeps its short name, so that a person
 *  can send it to us; ours have their own words. */
export function withDetail(e: unknown) {
  const code = codeOf(e);
  if (code !== "unknown") return problem(code);
  console.error(e);
  const detail = String((e as Error)?.message || (e as Error)?.name || e).slice(
    0,
    120,
  );
  return problem(code) + (detail ? " (" + detail + ")" : "");
}

async function connect(version: string): Promise<void> {
  const ui = await loadWallets();
  set({ sheet: null });
  const wallet = await choose(ui);
  if (!wallet) return;
  const proof = wallet.connectItems?.tonProof;
  if (!proof || !("proof" in proof)) {
    await drop(ui);
    return say(problem("no_proof"));
  }
  const { address, chain, walletStateInit } = wallet.account;
  const finish = async () => {
    set({ sheet: { name: "checking" } });
    try {
      const body = {
        terms: version,
        address,
        network: chain,
        walletStateInit,
        proof: proof.proof,
        device: cardName(thisDevice()),
      };
      enter(
        await call<{ token: string; account: Account }>(
          "POST",
          "/api/auth/login",
          body,
        ),
      );
    } catch (e) {
      drop(ui);
      set({ sheet: null });
      say(problem(codeOf(e)));
    }
  };
  const { ended } = get();
  if (!ended || ended === address) return finish();
  set({
    sheet: {
      name: "other",
      address,
      go: finish,
      back: () => connect(version).catch((e) => say(withDetail(e))),
    },
  });
}

function enter({ token, account }: { token: string; account: Account }) {
  const drafts = get().ended === account.address ? get().drafts : {};
  memory.set("token", token);
  memory.set("address", account.address);
  set({ ...nobody(), drafts, token });
  setAccount(account);
  if (wish) go(wish, true);
  wish = null;
  clearInvitation();
  tellInviter();
  tellLanguage();
  refresh();
}

/** Tells the gateway whose link brought this person. It decides whether that counts. */
function tellInviter() {
  const code = memory.get("came");
  if (code)
    call("POST", "/api/referrals", { code }).then(
      () => memory.set("came", null),
      () => {},
    );
}

/** The account from the gateway. The name from TON DNS is never lost to an answer without it;
 *  while there is none, the site asks again soon (see `NAME_DELAYS`). */
let nameTry = 0;
let nameTimer: ReturnType<typeof setTimeout> | undefined;
function setAccount(account: Account, more: Partial<State> = {}) {
  const old = get().account;
  if (old?.address !== account.address) nameTry = 0;
  set({ ...more, account: keepName(old, account) });
  clearTimeout(nameTimer);
  if (account.dns || !get().token || nameTry >= NAME_DELAYS.length) return;
  nameTimer = setTimeout(askName, NAME_DELAYS[nameTry++]);
}
function askName() {
  if (!get().token || get().account?.dns) return;
  call<Account>("GET", "/api/me").then(
    (a) => get().account?.address === a.address && setAccount(a),
    () => {
      const now = get().account;
      if (now) setAccount(now); // Unreachable: the next try.
    },
  );
}

/** The gateway speaks to programs in the language chosen here. */
export function tellLanguage() {
  const { account, language } = get();
  if (account && account.language !== language)
    call<Account>("PATCH", "/api/me", { language }).then(
      (a) => get().account?.address === a.address && setAccount(a),
      () => {},
    );
}

// ---- coming back and leaving

export async function start() {
  const token = memory.get("token");
  if (token) set({ token });
  else set({ ended: memory.get("address") });
  if (!token) return refresh();
  try {
    const account = await call<Account>("GET", "/api/me");
    setAccount(account);
    // New Terms or Privacy since the last visit: the sheet opens at once, not at the first
    // payment.
    if (account.blocked === "terms_required")
      set({ sheet: { name: "rules", changed: true } });
    tellInviter();
    tellLanguage();
  } catch {
    // Ended: `forget` has done its work. Unreachable: the page tries again by itself.
  }
  // Last, because TON Connect is large.
  refresh().finally(() => get().token && stillLinked().catch(() => {}));
}

onEnded(() => {
  const address = get().account?.address ?? memory.get("address");
  const { drafts, live } = get();
  Object.values(live).forEach((l) => l.abort.abort());
  memory.set("token", null);
  // Pictures stay on this device only while somebody is logged in here.
  forgetAll();
  set({ ...nobody(), drafts, ended: address });
});

export function logOut() {
  const { live } = get();
  Object.values(live).forEach((l) => l.abort.abort());
  // The call reads the token before it is gone.
  call("POST", "/api/auth/logout").catch(() => {});
  loadWallets()
    .then(drop)
    .catch(() => {});
  for (const key of ["token", "address", "recent", "pending", "contracts"])
    memory.set(key, null);
  forgetAll();
  set(nobody());
  go({ name: "chat", id: null }, true);
}

/** Also on lost and foreign devices. Only if the gateway has really done it. */
export async function logOutEverywhere() {
  await call("POST", "/api/auth/logout-everywhere");
  logOut();
  say(t("everywhereDone"));
}

/** Another tab logged in or out: this one must not show the old person. */
addEventListener("storage", (e) => {
  if (e.key === "kai.token") location.reload();
});

/** A login ended on another device ("Your logins") shows here soon: the page asks once a
 *  minute while it is in front, and at once when it comes back (2026-12-21). */
const STILL_IN = 60_000;
let asked = 0;
function stillIn() {
  if (document.hidden || !get().token || Date.now() - asked < STILL_IN / 2)
    return;
  asked = Date.now();
  call<Account>("GET", "/api/me").then(
    (account) => setAccount(account),
    () => {}, // Ended: `ended` has done its work; unreachable: the next try.
  );
}
document.addEventListener("visibilitychange", stillIn);
addEventListener("focus", stillIn);
setInterval(stillIn, STILL_IN);
