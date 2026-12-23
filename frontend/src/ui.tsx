import { useEffect, useLayoutEffect, useRef, type ReactNode } from "react";
import type { Asset } from "./api.ts";
import gram from "./gram.svg";
import { get, go, set, useStore, useT, type Page } from "./store.ts";
import usdt from "./usdt.svg";

const line = {
  fill: "none",
  stroke: "currentColor",
  strokeLinecap: "round",
  strokeLinejoin: "round",
} as const;

const ICONS = {
  clip: (
    <path
      {...line}
      strokeWidth="1.7"
      d="M21 11.5 12.6 19.9a5.5 5.5 0 0 1-7.8-7.8l8.5-8.5a3.7 3.7 0 0 1 5.2 5.2l-8.5 8.5a1.8 1.8 0 0 1-2.6-2.6L15.2 7"
    />
  ),
  arrow: (
    <path {...line} strokeWidth="2.4" d="M12 19V5M5.5 11.5 12 5l6.5 6.5" />
  ),
  sun: (
    <g {...line} strokeWidth="1.8">
      <circle cx="12" cy="12" r="4.2" />
      <path d="M12 2.5v2.2M12 19.3v2.2M2.5 12h2.2M19.3 12h2.2M5.3 5.3l1.6 1.6M17.1 17.1l1.6 1.6M5.3 18.7l1.6-1.6M17.1 6.9l1.6-1.6" />
    </g>
  ),
  moon: (
    <path
      {...line}
      strokeWidth="1.8"
      d="M20 14.5A8 8 0 1 1 9.5 4a6.5 6.5 0 0 0 10.5 10.5z"
    />
  ),
  bubble: (
    <g {...line} strokeWidth="1.7">
      <path d="M4 5.5A2.5 2.5 0 0 1 6.5 3h11A2.5 2.5 0 0 1 20 5.5v8a2.5 2.5 0 0 1-2.5 2.5H10l-4.2 3.6c-.5.4-1.3.1-1.3-.6V16A2.5 2.5 0 0 1 4 13.5z" />
      <path d="M8.5 8.5h7M8.5 11.5h4.5" />
    </g>
  ),
  search: (
    <g {...line} strokeWidth="1.8">
      <circle cx="10.5" cy="10.5" r="6" />
      <path d="m15 15 5 5" />
    </g>
  ),
  plus: <path {...line} strokeWidth="2" d="M12 5v14M5 12h14" />,
  x: <path {...line} strokeWidth="1.8" d="m6.5 6.5 11 11M17.5 6.5l-11 11" />,
  stop: (
    <rect x="6" y="6" width="12" height="12" rx="2.5" fill="currentColor" />
  ),
  check: <path {...line} strokeWidth="2.4" d="m5 12.5 4.5 4.5L19 7.5" />,
  lock: (
    <g {...line} strokeWidth="1.8">
      <rect x="5.5" y="10.5" width="13" height="9" rx="2.5" />
      <path d="M8.5 10.5V8a3.5 3.5 0 0 1 7 0v2.5" />
    </g>
  ),
  info: (
    <g {...line} strokeWidth="1.8">
      <circle cx="12" cy="12" r="8.5" />
      <path d="M12 11v5M12 8v.1" />
    </g>
  ),
  more: <path {...line} strokeWidth="2.6" d="M6 12h.01M12 12h.01M18 12h.01" />,
  back: <path {...line} strokeWidth="1.8" d="m14.5 6-6 6 6 6" />,
  down: <path {...line} strokeWidth="1.8" d="m7 10 5 5 5-5" />,
};

export const Icon = ({ name }: { name: keyof typeof ICONS }) => (
  <svg className="icon" viewBox="0 0 24 24" aria-hidden="true">
    {ICONS[name]}
  </svg>
);

export const label = (a: Asset) => a.toUpperCase();

export const Coin = ({ asset, faded }: { asset: Asset; faded?: boolean }) => (
  <img
    className={"coin" + (faded ? " faded" : "")}
    src={asset === "gram" ? gram : usdt}
    alt={label(asset)}
    draggable={false}
  />
);

export const Logo = () => (
  <span className="logo">
    krimonai<span>.ton</span>
  </span>
);

export const Spinner = () => <span className="spin" role="status" />;

export const Empty = ({
  icon,
  title,
  children,
}: {
  icon: keyof typeof ICONS;
  title: string;
  children: ReactNode;
}) => (
  <div className="empty">
    <div className="eic">
      <Icon name={icon} />
    </div>
    <h3>{title}</h3>
    {children}
  </div>
);

/** What `say` tells. An open card covers the whole page, so then the note is drawn in it. */
export function Note() {
  const note = useStore((s) => s.note);
  return note ? (
    <div className="note" role="status">
      {note}
    </div>
  ) : null;
}

/** As long as `down` in style.css. */
const LEAVING = 180;

/** A closed card is gone at once, so nothing can be pressed twice or wait for it.
 *  What is seen going away is a lifeless copy. */
function fade(dialog: HTMLDialogElement) {
  const copy = dialog.cloneNode(true) as HTMLElement;
  copy.querySelector(".note")?.remove();
  const shade = document.createElement("div");
  shade.className = "leaving";
  shade.inert = true;
  shade.append(copy);
  const { scrollTop } = dialog;
  queueMicrotask(() => {
    // In development React runs every effect twice: then the card is still here.
    if (dialog.isConnected) return;
    document.body.append(shade);
    copy.scrollTop = scrollTop;
    setTimeout(() => shade.remove(), LEAVING);
  });
}

/** A card over the page: from below on a phone, in the middle on a wide screen.
 *  `firm`: a tap beside it does not close it.
 *  The browser's own dialog keeps the focus inside and closes on Esc. */
export function Sheet({
  title,
  kind = "",
  firm,
  onClose,
  children,
}: {
  title?: string;
  kind?: string;
  firm?: boolean;
  onClose?: () => void;
  children: ReactNode;
}) {
  const t = useT();
  const ref = useRef<HTMLDialogElement>(null);
  const close = onClose ?? (() => set({ sheet: null }));
  // Before the next picture, or the card would be missing in one between itself and its copy.
  useLayoutEffect(() => {
    const dialog = ref.current!;
    dialog.showModal();
    return () => {
      fade(dialog);
      dialog.close();
    };
  }, []);
  return (
    <dialog
      ref={ref}
      className={"sheet " + kind}
      aria-label={title}
      onCancel={(e) => {
        e.preventDefault();
        close();
      }}
      onMouseDown={(e) => !firm && e.target === ref.current && close()}
    >
      <div className="sheet-in">
        <div className="grab" />
        {title && (
          <header>
            <h2>{title}</h2>
            <button
              className="ic quiet"
              onClick={close}
              aria-label={t("close")}
            >
              <Icon name="x" />
            </button>
          </header>
        )}
        {children}
      </div>
      <Note />
    </dialog>
  );
}

export type Back = "profile" | "balance";

/** A page beside the chat on a wide screen, the whole page on a phone. */
export function Panel({
  title,
  back,
  children,
}: {
  title: string;
  back?: Back;
  children: ReactNode;
}) {
  const t = useT();
  const chat: Page = { name: "chat", id: get().chat };
  return (
    <aside className="panel" aria-label={title}>
      <header>
        {back && (
          <button
            className="ic quiet back"
            aria-label={t("back")}
            onClick={() => go({ name: back })}
          >
            <Icon name="back" />
          </button>
        )}
        <h2>{title}</h2>
        <button
          className="ic quiet"
          aria-label={t("close")}
          onClick={() => go(chat)}
        >
          <Icon name="x" />
        </button>
      </header>
      {children}
    </aside>
  );
}

/** An open menu closes on a press outside it, on another row's dots, or on Escape. */
export function useAway(open: boolean, close: () => void) {
  const last = useRef(close);
  last.current = close;
  useEffect(() => {
    if (!open) return;
    const away = (e: Event) => {
      const at = e.target as Element;
      if (
        e instanceof KeyboardEvent
          ? e.key === "Escape"
          : !at.closest?.(".menu, .dots[aria-expanded=true]")
      )
        last.current();
    };
    addEventListener("pointerdown", away);
    addEventListener("keydown", away);
    return () => {
      removeEventListener("pointerdown", away);
      removeEventListener("keydown", away);
    };
  }, [open]);
}
