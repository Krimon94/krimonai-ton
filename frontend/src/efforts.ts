import type { Model } from "./api.ts";

/** The levels of thinking a model lets the person choose from (at least two), else none. */
export function levels(m: Model | undefined): string[] {
  return m &&
    m.kind !== "image" &&
    m.reasoning_effort &&
    (m.reasoning_efforts?.length ?? 0) > 1
    ? m.reasoning_efforts!
    : [];
}

/** The level for a model: the one chosen, if it takes it, else little (`low`, else the lowest
 * above `none`). Nothing when it has no levels to choose from. */
export function effort(
  m: Model | undefined,
  chosen: Record<string, string>,
): string | undefined {
  const all = levels(m);
  if (!m || !all.length) return undefined;
  const mine = chosen[m.id];
  if (mine && all.includes(mine)) return mine;
  return all.includes("low")
    ? "low"
    : (all.find((l) => l !== "none") ?? all[0]);
}
