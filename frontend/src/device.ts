/** Which wallet card the site gives: a wallet lists each connected device under the name in
 *  its card, so "krimonai.ton · iPhone · Telegram" and "krimonai.ton · Mac · Brave" can be told
 *  apart (Denis, 2026-12-21). Only these words leave the device, nothing else of it. */

import { inTelegram } from "./format.ts";

export const DEVICES = ["iphone", "ipad", "android", "mac", "windows", "linux", "other"] as const;
export const APPS = ["telegram", "mytonwallet", "tonkeeper", "brave", "edge", "firefox", "chrome", "safari", "other"] as const;
export type Device = (typeof DEVICES)[number];
export type App = (typeof APPS)[number];

export const DEVICE_NAMES: Record<Device, string> = {
  iphone: "iPhone",
  ipad: "iPad",
  android: "Android",
  mac: "Mac",
  windows: "Windows",
  linux: "Linux",
  other: "",
};

export const APP_NAMES: Record<App, string> = {
  telegram: "Telegram",
  mytonwallet: "MyTonWallet",
  tonkeeper: "Tonkeeper",
  brave: "Brave",
  edge: "Edge",
  firefox: "Firefox",
  chrome: "Chrome",
  safari: "Safari",
  other: "",
};

/** `brave`: the browser said so (`navigator.brave`); its UA looks like Chrome's.
 *  `telegram`: the page is open inside Telegram. */
export function deviceOf(ua: string, brave = false, telegram = false): { device: Device; app: App } {
  const device: Device = /iPhone|iPod/.test(ua)
    ? "iphone"
    : /iPad/.test(ua)
      ? "ipad"
      : /Android/.test(ua)
        ? "android"
        : /Macintosh|Mac OS X/.test(ua)
          ? "mac"
          : /Windows/.test(ua)
            ? "windows"
            : /Linux|X11/.test(ua)
              ? "linux"
              : "other";
  const app: App =
    telegram || /Telegram/i.test(ua)
      ? "telegram"
      : /MyTonWallet/i.test(ua)
        ? "mytonwallet"
        : /Tonkeeper/i.test(ua)
          ? "tonkeeper"
          : brave
            ? "brave"
            : /Edg\//.test(ua)
              ? "edge"
              : /Firefox|FxiOS/.test(ua)
                ? "firefox"
                : /Chrome|CriOS|Chromium/.test(ua)
                  ? "chrome"
                  : /Safari/.test(ua)
                    ? "safari"
                    : "other";
  return { device, app };
}

/** This device and app. */
export const thisDevice = () =>
  deviceOf(
    navigator.userAgent,
    "brave" in navigator,
    inTelegram(location),
  );

/** `iphone-telegram` back to its words, such as "iPhone · Telegram"; null if it is not ours. */
export function deviceTitle(name: string | null): string | null {
  const [device, app] = (name ?? "").split("-");
  if (!(DEVICES as readonly string[]).includes(device) || !(APPS as readonly string[]).includes(app)) return null;
  return [DEVICE_NAMES[device as Device], APP_NAMES[app as App]].filter(Boolean).join(" · ") || null;
}

/** The card's file name, such as `iphone-telegram`. */
export const cardName = ({ device, app }: { device: Device; app: App }) => device + "-" + app;

/** The name a wallet shows. */
export function cardTitle({ device, app }: { device: Device; app: App }) {
  return ["krimonai.ton", DEVICE_NAMES[device], APP_NAMES[app]].filter(Boolean).join(" · ");
}
