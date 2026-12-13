import { test } from "node:test";
import assert from "node:assert/strict";
import { summarizeUsage } from "./usage.js";
test("only aggregate Jev metrics with a complete configured tariff", () => {
  const log =
    "workflow: private\n" +
    JSON.stringify({
      event: "jev.request",
      elapsed_ms: 34,
      input_tokens: 1000,
      output_tokens: 500,
      photo: "private",
    });
  assert.equal(
    summarizeUsage(log, {}),
    "Jev: 1 Aufrufe · 34 ms · 1000/500 Tokens",
  );
  assert.match(
    summarizeUsage(log, {
      JEV_INPUT_EUR_PER_MILLION: "2",
      JEV_OUTPUT_EUR_PER_MILLION: "4",
    }) ?? "",
    /0\.004000 €/,
  );
  assert.doesNotMatch(
    summarizeUsage(log + '\n{"event":"jev.request","elapsed_ms":5}', {}) ?? "",
    /private|€/,
  );
  assert.equal(summarizeUsage("no metrics", {}), undefined);
});
