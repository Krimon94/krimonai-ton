import type { Group, Model } from "./api.ts";

/** A guest sees every model, GPT and Claude too, so that they know what is here; after the
 * login only those who asked for them (the optional box, or the profile). */
export const visible = (
  models: Model[] | null,
  gptClaude: boolean,
  guest = false,
) => (gptClaude || guest ? models : (models?.filter((m) => !m.maker) ?? null));

/** GPT or Claude, by who made the model. */
export const makerName = (m: Model) =>
  m.maker === "openai"
    ? "GPT"
    : m.maker === "anthropic"
      ? "Claude"
      : m.maker === "google"
        ? "Gemini"
        : m.name;

/** A GPT or Claude model whose maker does not allow it where the person is now. */
export const away = (m: Model) => m.maker !== undefined && m.here === false;

/** The model with this id, if it is offered; a closed one that is not offered (the switch is
 * off) gives its open kin of the same task; else nothing. */
export function offered(
  models: Model[] | null,
  groups: Group[],
  gptClaude: boolean,
  guest: boolean,
  id?: string,
): Model | undefined {
  const shown = visible(models, gptClaude, guest);
  const known = (i?: string) => shown?.find((m) => m.id === i);
  const g = groups.find((g) => g.closed && g.closed === id);
  return known(id) ?? (g && (known(g.best) ?? known(g.cheaper ?? undefined)));
}
