import { test } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { DraftTrace } from "./performance.js";

test("trace retains pre-binding events and counts observations without recording payloads", async (t) => {
  const dir = fs.mkdtempSync(path.resolve("../tmp/trace-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  let active: string | undefined;
  const trace = new DraftTrace(() => active);
  trace.generation();
  trace.tool("abc", "vinted_create", "running");
  const run = trace.wrap(async () => ({
    exitCode: 0,
    stdout: "sensitive",
    stderr: [
      "workflow: sensitive",
      JSON.stringify({
        event: "jev.request",
        purpose: "category",
        elapsed_ms: 100,
        ok: true,
        output_tokens: 12,
        secret: "sensitive",
      }),
      JSON.stringify({
        event: "bridge.completed",
        op: "click",
        elapsed_ms: 3,
        ok: true,
        field: "sensitive",
      }),
      JSON.stringify({
        event: "category.decision",
        fits: 0.6,
        confidence: 0.45,
        confirmed: false,
      }),
    ].join("\n"),
  }));
  const result = await run(["create", "--title", "sensitive"], "sensitive");
  for (const line of result.stderr.split("\n")) trace.diagnostic(line);
  trace.diagnostic(
    JSON.stringify({ event: "image.process", phase: "crop", elapsed_ms: 45 }),
  );
  trace.diagnostic(
    JSON.stringify({ event: "category.search", reason: "backtrack" }),
  );
  active = dir;
  trace.tool("abc", "vinted_create", "done");
  trace.finish(
    { model: { totalTokens: 1300, cost: { total: 0.11 } } },
    { model: { totalTokens: 1000, cost: { total: 0.1 } } },
  );
  const events = fs.readFileSync(path.join(dir, "events.jsonl"), "utf8");
  assert.ok(!events.includes("sensitive"));
  assert.ok(events.includes("category.decision"));
  const report = JSON.parse(
    fs.readFileSync(path.join(dir, "performance.json"), "utf8"),
  );
  assert.equal(report.generations, 1);
  assert.equal(report.tools.vinted_create, 1);
  assert.equal(report.jev_ms, 100);
  assert.equal(report.bridge_commands, 1);
  assert.equal(report.tokens, 300);
  assert.ok(Math.abs(report.cost_usd - 0.01) < 1e-10);
  assert.equal(report.image_ms, 45);
  assert.ok(events.includes("backtrack"));
  assert.equal(fs.statSync(path.join(dir, "events.jsonl")).mode & 0o777, 0o600);
});
