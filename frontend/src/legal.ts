/** The notes for us in docs/legal (`[LAWYER: …]`, `[BUILD]`, `[DECIDE …]` and the Russian
 * `[ЮРИСТ …]`, `[ПОСТРОИТЬ …]`, `[РЕШИТЬ …]`) are ours only: people never see them. */
const NOTE =
  /[ \t]*`\[(?:LAWYER|BUILD|DECIDE|ЮРИСТ|ПОСТРОИТЬ|РЕШИТЬ)(?=[\]:\s+])[^`]*\]`/gu;

/** Links between the two files lead to the site's own pages. */
const FILE = /\]\((terms|privacy)\.(?:en|ru)\.md\)/g;

export const forPeople = (text: string) =>
  text
    .replace(NOTE, "")
    .replace(FILE, "](#/$1)")
    .split("\n")
    .map((line) => line.replace(/[ \t]+$/, ""))
    .join("\n");
