import type { Asset } from "./api.ts";

/** Money in USD, as people read it: cents for big sums, three useful digits for small ones. */
export function usd(amount: string | number): string {
  const n = Number(amount);
  if (n === 0) return "$0.00";
  if (n < 0.000001) return "<$0.000001";
  if (n >= 0.1) return "$" + n.toFixed(2);
  const digits = Math.min(6, 1 - Math.floor(Math.log10(n)));
  return "$" + n.toFixed(digits).replace(/0+$/, "").replace(/\.$/, "");
}

/** 128000 → 128K, 1000000 → 1M. */
export function short(n: number): string {
  if (n >= 1_000_000) return +(n / 1_000_000).toFixed(1) + "M";
  return n >= 1000 ? Math.round(n / 1000) + "K" : String(n);
}

/** Characters as people see them: an emoji or a Chinese character is one (user-journey 3b). */
const letters = new Intl.Segmenter();
export const count = (text: string) => [...letters.segment(text)].length;
export const cut = (text: string, most: number) =>
  [...letters.segment(text)]
    .slice(0, most)
    .map((s) => s.segment)
    .join("");

/** CRC16-XMODEM, the check at the end of a friendly TON address. */
function crc16(bytes: number[]): number {
  let crc = 0;
  for (const b of bytes) {
    crc ^= b << 8;
    for (let i = 0; i < 8; i++)
      crc = crc & 0x8000 ? ((crc << 1) ^ 0x1021) & 0xffff : (crc << 1) & 0xffff;
  }
  return crc;
}

/** `0:<hex>` → `UQ…`, the form wallets show. `EQ…` asks a contract to send refused money back. */
export function friendly(
  raw: string,
  kind: "plain" | "bounce" = "plain",
): string {
  const [chain, hash] = raw.split(":");
  if (!/^(0|-1)$/.test(chain ?? "") || !/^[0-9a-f]{64}$/i.test(hash ?? ""))
    return raw;
  const bytes = [
    kind === "bounce" ? 0x11 : 0x51,
    Number(chain) & 0xff,
    ...hash!.match(/../g)!.map((h) => parseInt(h, 16)),
  ];
  const crc = crc16(bytes);
  return btoa(String.fromCharCode(...bytes, crc >> 8, crc & 0xff))
    .replaceAll("+", "-")
    .replaceAll("/", "_");
}

/** Either spelling of an address → `0:<hex>`. Null: not an address. */
export function rawOf(text: string): string | null {
  const given = text.trim();
  if (/^(0|-1):[0-9a-f]{64}$/i.test(given)) return given.toLowerCase();
  if (!/^[\w+/-]{48}$/.test(given)) return null;
  const bytes = [...atob(given.replaceAll("-", "+").replaceAll("_", "/"))].map(
    (c) => c.charCodeAt(0),
  );
  if (crc16(bytes.slice(0, 34)) !== bytes[34]! * 256 + bytes[35]!) return null;
  return (
    (bytes[1] === 255 ? -1 : bytes[1]) +
    ":" +
    bytes
      .slice(2, 34)
      .map((b) => b.toString(16).padStart(2, "0"))
      .join("")
  );
}

// ---- amounts in a coin

const DIGITS = { gram: 9, usdt: 6 };
export const one = (asset: Asset) => 10 ** DIGITS[asset];

/** Never more than there is: 4.2099 USDT is `4.20 USDT`. Small sums keep two useful digits. */
export function coins(units: number, asset: Asset): string {
  const n = units / one(asset);
  let text = (Math.floor(n * 100 + 1e-6) / 100).toFixed(2);
  if (n > 0 && n < 0.1) {
    const digits = Math.min(6, 1 - Math.floor(Math.log10(n)));
    const floor = Math.floor(n * 10 ** digits + 1e-6) / 10 ** digits;
    text = floor ? floor.toFixed(digits).replace(/0+$/, "") : "<0.000001";
  }
  return text + " " + asset.toUpperCase();
}

/** What was paid, nearest to the truth: 0.139770601 GRAM is `0.1398 GRAM`. */
export function paid(units: number, asset: Asset): string {
  const n = units / one(asset);
  if (n < 0.01) return coins(units, asset);
  return n.toFixed(4).replace(/0{1,2}$/, "") + " " + asset.toUpperCase();
}

/** What a person typed, in units. Null: not an amount with two decimals at most. */
export function unitsOf(text: string, asset: Asset): number | null {
  const typed = text.trim().replace(",", ".");
  if (!/^\d{1,6}(\.\d{0,2})?$/.test(typed)) return null;
  return Math.round(Number(typed) * 100) * (one(asset) / 100);
}

/** What a person may type as a sum: digits and one point (a comma becomes a point), two
 * decimals at most. Anything else is dropped as it is typed. */
export function sumText(text: string): string {
  const [whole, ...rest] = text
    .replace(",", ".")
    .replace(/[^\d.]/g, "")
    .split(".");
  return rest.length
    ? whole.slice(0, 6) + "." + rest.join("").slice(0, 2)
    : whole.slice(0, 6);
}

/** A sum in USD as a round amount of the coin, never less than the sum. */
export const unitsFor = (usd: number, asset: Asset, rate: number) =>
  Math.ceil((usd / rate) * 100 - 1e-9) * (one(asset) / 100);

export const brief = (raw: string) => {
  const a = friendly(raw);
  return a.length > 12 ? a.slice(0, 2) + "…" + a.slice(-6) : a;
};

/** The short form for the profile chip: the first and last four letters, never the whole. */
export const tail = (raw: string) => {
  const a = friendly(raw);
  return a.length > 9 ? a.slice(0, 4) + "…" + a.slice(-4) : a;
};

/** The wallet address next to a name: the first and last five letters. */
export const ends = (raw: string) => {
  const a = friendly(raw);
  return a.length > 14 ? a.slice(0, 5) + "…" + a.slice(-5) : a;
};

/** Telegram's own browser. On iOS and macOS a .ton page is `tonsite://`; on Android it runs under
 *  the host name of Telegram's gateway, which is made from ours. Anything else is not recognised. */
export const inTelegram = ({
  protocol,
  hostname,
}: {
  protocol: string;
  hostname: string;
}) =>
  protocol === "tonsite:" ||
  (protocol === "https:" && hostname.startsWith("krimonai-"));

/** Telegram opens its list of chats for this address. */
export const shareUrl = (link: string, text: string) =>
  `https://t.me/share/url?url=${encodeURIComponent(link)}&text=${encodeURIComponent(text)}`;

/** A table for Excel and the like. A cell that begins like a formula must not become one. */
export const csv = (rows: string[][]) =>
  "\ufeff" +
  rows
    .map((r) =>
      r
        .map(
          (c) =>
            '"' +
            (/^[=+\-@\t\r]/.test(c) ? "'" : "") +
            c.replaceAll('"', '""') +
            '"',
        )
        .join(","),
    )
    .join("\r\n") +
  "\r\n";

/** An address as a TVM slice for TON Center: a one-cell BOC (base64) of `addr_std`, 267 bits.
 * Raw text ("0:abc...") in a slice is refused with a 500. */
export function sliceOf(address: string): string {
  const [wc, hash] = address.toLowerCase().split(":");
  if (!/^-?\d+$/.test(wc ?? "") || !/^[0-9a-f]{64}$/.test(hash ?? ""))
    throw new Error("no wallet");
  let bits =
    "100" +
    (Number(wc) & 0xff).toString(2).padStart(8, "0") +
    BigInt("0x" + hash).toString(2).padStart(256, "0") +
    "1";
  while (bits.length % 8) bits += "0";
  const data = bits.match(/.{8}/g)!.map((b) => parseInt(b, 2));
  const out = [
    0xb5, 0xee, 0x9c, 0x72, 1, 1, 1, 1, 0, 2 + data.length, 0, 0, 0x43,
    ...data,
  ];
  return btoa(String.fromCharCode(...out));
}

/** When the site asks the gateway again for a TON DNS name that has not come yet: after 3, 10,
 *  30 and then 60 seconds, five times at most. */
export const NAME_DELAYS = [3_000, 10_000, 30_000, 60_000, 60_000];

/** A newer answer about the same wallet that has no name does not take the known name away. */
export function keepName<A extends { address: string; dns?: string }>(
  old: A | null,
  next: A,
): A {
  return !next.dns && old?.dns && old.address === next.address
    ? { ...next, dns: old.dns }
    : next;
}
