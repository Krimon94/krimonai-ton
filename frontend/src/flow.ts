// The words of an answer come in lumps. Here they flow: a little in every frame of the screen.

/** Seconds in which the waiting text would be shown at the speed of now. Longer is smoother, but later. */
const BEHIND = 0.45;
/** Seconds in which the speed follows. Without it every lump would be a jump. */
const EASE = 0.18;
/** Letters a second, so that the last ones do not crawl. */
const LEAST = 25;

/** One step of `dt` seconds: how many letters stand there now, and how fast they come. */
export function step(
  shown: number,
  speed: number,
  all: number,
  dt: number,
  behind = BEHIND,
): { shown: number; speed: number } {
  const wish = (all - shown) / behind;
  const next = speed + (wish - speed) * Math.min(1, dt / EASE);
  return {
    shown: Math.min(all, shown + Math.max(next, LEAST) * dt),
    speed: next,
  };
}

/** The first `n` units of the text, but never half of a sign that takes two. */
export function cut(text: string, n: number): string {
  const end = Math.floor(n);
  const code = text.charCodeAt(end - 1);
  return text.slice(0, code >= 0xd800 && code < 0xdc00 ? end + 1 : end);
}

const still = () =>
  document.hidden || matchMedia("(prefers-reduced-motion: reduce)").matches;

/** Shows a growing text through `draw`. A hidden page and who wants no motion get it at once. */
export function flow(draw: (text: string) => void) {
  let text = "";
  let state = { shown: 0, speed: 0 };
  let last = 0;
  let frame = 0;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let behind = BEHIND;
  let done: (() => void) | undefined;

  const all = () => {
    state = { shown: text.length, speed: 0 };
    halt();
    draw(text);
    done?.();
  };
  const halt = () => {
    cancelAnimationFrame(frame);
    clearTimeout(timer);
    frame = 0;
    timer = undefined;
  };
  const tick = (now: number) => {
    frame = 0;
    // After a long pause of the browser no leap.
    state = step(
      state.shown,
      state.speed,
      text.length,
      Math.min((now - last) / 1000, 0.05),
      behind,
    );
    last = now;
    draw(cut(text, state.shown));
    if (state.shown < text.length) frame = requestAnimationFrame(tick);
    else done?.();
  };
  const run = () => {
    if (still()) timer ??= setTimeout(all, 50);
    else if (!frame) {
      last = performance.now();
      frame = requestAnimationFrame(tick);
    }
  };
  return {
    add(more: string) {
      text += more;
      run();
    },
    get text() {
      return text;
    },
    /** The answer is whole: the rest comes quickly. Never waits longer than a second. */
    async end() {
      if (state.shown >= text.length) return;
      behind = 0.12;
      const late = setTimeout(all, still() ? 0 : 1000);
      await new Promise<void>((r) => {
        done = r;
        run();
      });
      clearTimeout(late);
      halt();
    },
    halt,
  };
}

const FENCE = /^ {0,3}(```|~~~)/;

/**
 * Cuts an unfinished answer into parts that do not change any more and the one that grows, so that a
 * frame draws only the last one. A part begins after an empty line, but not inside code, and not
 * with a line that may belong to a list before it.
 */
export function pieces(text: string): string[] {
  const out: string[] = [];
  let part = "";
  let code = false;
  let empty = false;
  for (const line of text.split(/(?<=\n)/)) {
    if (empty && !code && /^[^\s\-*+\d>|]/.test(line)) {
      out.push(part);
      part = "";
    }
    if (FENCE.test(line)) code = !code;
    part += line;
    empty = !line.trim();
  }
  return part ? [...out, part] : out;
}

/**
 * The growing part as it will look: marks that are open are closed, and a line that can still become
 * something else (a list, a heading, a row of a table) waits. Otherwise the text flickers.
 */
export function mend(part: string): string {
  const lines = part.split("\n");
  if (lines.filter((l) => FENCE.test(l)).length % 2) {
    // Inside code everything is as it stands; only its closing line waits.
    if (/^ {0,3}[`~]{1,2}$/.test(lines.at(-1)!)) lines.pop();
    return lines.join("\n");
  }
  const last = lines.at(-1)!;
  if (
    /^\s*([-=*_+#>`~]+|\d+[.)]?)\s*$/.test(last) ||
    last.trimStart().startsWith("|")
  )
    lines.pop();
  // A table is one only with its second line.
  if (
    lines.at(-1)?.trimStart().startsWith("|") &&
    !lines.at(-2)?.trimStart().startsWith("|")
  )
    lines.pop();
  let text = lines.join("\n");
  const at = text.lastIndexOf("\n") + 1;
  let line = text.slice(at);
  // `[name](addr`: the name is enough until the address is whole.
  line = line.replace(/!?\[([^\]\n]*)(\]\([^)\n]*|\])?$/, "$1");
  const bare = line.replace(/`[^`]*`/g, "");
  if (bare.includes("`")) {
    line = line.endsWith("`") ? line.slice(0, -1) : line + "`";
  } else {
    const bold = bare.split("**").length % 2 === 0;
    // A single star at the end may be the first half of two.
    if (/(^|[^*])\*$/.test(line)) line = line.slice(0, -1);
    if (bold)
      line = line.endsWith("**") ? line.slice(0, -2) : line.trimEnd() + "**";
  }
  return text.slice(0, at) + line;
}
