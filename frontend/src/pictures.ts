// Pictures made in a chat. The gateway keeps no picture: it comes once in the answer and stays
// here, on this device (IndexedDB), under the id of its line in the chat. On another device the
// chat shows the prompt and the receipt, and says where the picture is.

/** Only pictures of these types are shown or kept. */
const TYPES = ["image/png", "image/jpeg", "image/webp"];

/** A picture as the gateway sends it, made into a file. Anything else is no picture. */
export function toBlob(b64: string, mime: string): Blob | null {
  if (!TYPES.includes(mime)) return null;
  try {
    const raw = atob(b64);
    const bytes = new Uint8Array(raw.length);
    for (let i = 0; i < raw.length; i++) bytes[i] = raw.charCodeAt(i);
    return bytes.length ? new Blob([bytes], { type: mime }) : null;
  } catch {
    return null;
  }
}

/** A picture is drawn only from this device's memory, never from an address elsewhere: that
 * would tell its owner who reads the chat. */
export const safeSrc = (src: string) =>
  /^blob:/.test(src) || /^data:image\/(png|jpeg|webp);base64,/.test(src);

/** A name for Download, such as `krimonai-a-red-cat.png`. */
export function fileName(prompt: string, mime: string): string {
  const words = prompt
    .toLowerCase()
    .normalize("NFC")
    .replace(/[^\p{L}\p{N}]+/gu, "-")
    .replace(/^-+|-+$/g, "")
    .slice(0, 40)
    .replace(/-+$/, "");
  const ending = mime === "image/jpeg" ? "jpg" : mime.split("/")[1] || "png";
  return `krimonai-${words || "picture"}.${ending}`;
}

/** Saves a picture to the device. A plain download link does nothing in some in-app browsers
 * (Telegram on Android, iOS): there the share sheet offers "Save image"; the last resort is the
 * picture on its own page, where a long press saves it. */
export async function save(src: string, name: string): Promise<boolean> {
  try {
    const blob = await (await fetch(src)).blob();
    const file = new File([blob], name, { type: blob.type });
    if (navigator.canShare?.({ files: [file] })) {
      await navigator.share({ files: [file] });
      return true;
    }
  } catch (e) {
    if (e instanceof DOMException && e.name === "AbortError") return true; // closed by the person
  }
  // In-app browsers (Telegram) drop a download link silently: say so, and show the picture
  // for a long press, which every browser can save.
  return false;
}

// ---- on this device

interface Kept {
  /** The id of the picture's line in the chat. */
  id: string;
  chat: string;
  pictures: Blob[];
  at: number;
}

const DB = "kai-pictures";
const STORE = "pictures";

let opened: Promise<IDBDatabase> | null = null;

function db(): Promise<IDBDatabase> {
  opened ??= new Promise((done, fail) => {
    // Private windows and old browsers may have none.
    if (typeof indexedDB === "undefined") return fail(new Error("no storage"));
    const r = indexedDB.open(DB, 1);
    r.onupgradeneeded = () => {
      const store = r.result.createObjectStore(STORE, { keyPath: "id" });
      store.createIndex("chat", "chat");
    };
    r.onsuccess = () => done(r.result);
    r.onerror = () => fail(r.error);
  });
  opened.catch(() => (opened = null));
  return opened;
}

async function act<T>(
  mode: IDBTransactionMode,
  f: (store: IDBObjectStore) => IDBRequest<T> | void,
): Promise<T | undefined> {
  const tx = (await db()).transaction(STORE, mode);
  const r = f(tx.objectStore(STORE));
  return new Promise((done, fail) => {
    tx.oncomplete = () => done(r ? r.result : undefined);
    tx.onerror = () => fail(tx.error);
    tx.onabort = () => fail(tx.error);
  });
}

/** Pictures of this session, so the chat does not wait for storage. */
const here = new Map<string, Blob[]>();

/** Keeps the pictures of one line. Without storage they last until the page closes. */
export async function keep(id: string, chat: string, pictures: Blob[]) {
  here.set(id, pictures);
  const kept: Kept = { id, chat, pictures, at: Date.now() };
  await act("readwrite", (s) => s.put(kept)).catch(() => {});
}

/** The pictures of a line, or null when this device has none. */
export async function find(id: string): Promise<Blob[] | null> {
  const known = here.get(id);
  if (known) return known;
  const kept = await act<Kept | undefined>("readonly", (s) => s.get(id)).catch(
    () => undefined,
  );
  if (!kept?.pictures?.length) return null;
  here.set(id, kept.pictures);
  return kept.pictures;
}

/** A deleted chat takes its pictures along. */
export async function forgetChat(chat: string) {
  // Only a quick copy: what is still kept comes back from storage.
  here.clear();
  await act("readwrite", (s) => {
    const r = s.index("chat").openKeyCursor(IDBKeyRange.only(chat));
    r.onsuccess = () => {
      const c = r.result;
      if (!c) return;
      s.delete(c.primaryKey);
      c.continue();
    };
  }).catch(() => {});
}

export async function forgetAll() {
  here.clear();
  await act("readwrite", (s) => s.clear()).catch(() => {});
}
