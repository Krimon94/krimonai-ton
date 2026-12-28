import assert from "node:assert/strict";
import { test } from "node:test";
import { effort, levels } from "../src/efforts.ts";
import type { Model } from "../src/api.ts";

const model = (efforts?: string[], reasoning = true): Model =>
  ({
    id: "kai-x",
    kind: "text",
    reasoning_effort: reasoning,
    reasoning_efforts: efforts,
  }) as unknown as Model;

test("levels are offered only when a model that thinks has at least two", () => {
  assert.deepEqual(levels(model(["low", "high"])), ["low", "high"]);
  assert.deepEqual(levels(model(["high"])), []);
  assert.deepEqual(levels(model(undefined)), []);
  assert.deepEqual(levels(model(["low", "high"], false)), []);
  assert.deepEqual(levels(undefined), []);
});

test("little thinking is the default, a chosen level is kept only if the model takes it", () => {
  assert.equal(effort(model(["none", "low", "high"]), {}), "low");
  assert.equal(effort(model(["none", "high"]), {}), "high");
  assert.equal(effort(model(undefined), {}), undefined);
  assert.equal(
    effort(model(["none", "low", "high"]), { "kai-x": "none" }),
    "none",
  );
  assert.equal(
    effort(model(["none", "low", "high"]), { "kai-x": "max" }),
    "low",
  );
});
