import { test } from "node:test";
import assert from "node:assert/strict";
import path from "node:path";
import fs from "node:fs";
import {
  assertOneShotForm,
  oneShotResult,
  openOneShotDbPath,
  withNewTab,
  parseArgs,
} from "./cli.js";

test("each one-shot gets an isolated private SQLite path by default", (t) => {
  const tmp = fs.mkdtempSync(path.resolve("../tmp/once-test-"));
  t.after(() => fs.rmSync(tmp, { recursive: true, force: true }));
  const first = openOneShotDbPath(tmp);
  assert.notEqual(first, openOneShotDbPath(tmp));
  assert.equal(path.basename(first), "agent.sqlite");
  assert.equal(fs.statSync(path.dirname(first)).mode & 0o777, 0o700);
});

test("new tab releases its lease on success, failed preflight and agent failure without retrying", async () => {
  for (const failure of ["none", "preflight", "agent"]) {
    const calls: string[] = [];
    const result = withNewTab(
      async (args) => {
        const action = args.at(-1)!;
        calls.push(action);
        return {
          exitCode: action === "open-tab" && failure === "preflight" ? 1 : 0,
          stdout: "{}",
          stderr: "",
        };
      },
      "cwd",
      async () => {
        calls.push("agent");
        if (failure === "agent") throw new Error("failed");
      },
    );
    if (failure === "none") await result;
    else await assert.rejects(result);
    assert.deepEqual(
      calls,
      failure === "preflight"
        ? ["open-tab", "finish-tab"]
        : ["open-tab", "agent", "finish-tab"],
    );
  }
});

test("opening a new tab is explicit and requires one-shot mode", () => {
  assert.throws(
    () => parseArgs(["--new-tab", "--photo", "shirt.jpg"]),
    /--once/,
  );
  assert.equal(
    parseArgs(["--once", "--new-tab", "--photo", "shirt.jpg"]).newTab,
    true,
  );
  assert.ok(!parseArgs(["--once", "--photo", "shirt.jpg"]).newTab);
});

test("one-shot mode requires explicitly granted photos and starts a fresh draft", () => {
  assert.equal(parseArgs(["--once", "--photo", "tmp/shirt.jpg"]).once, true);
  assert.throws(() => parseArgs(["--once"]), /--photo/);
  assert.throws(
    () =>
      parseArgs([
        "--once",
        "--photo",
        "tmp/shirt.jpg",
        "--resume",
        "draft-old",
      ]),
    /--resume/,
  );
});

test("one-shot preflight rejects an occupied or wrong tab without editing it", () => {
  const empty = {
    url: "https://www.vinted.de/items/new",
    fields: [],
    buttons: [],
  };
  assert.doesNotThrow(() => assertOneShotForm(empty));
  assert.throws(
    () =>
      assertOneShotForm({
        ...empty,
        buttons: [{ data_testid: "media-select-grid-delete-button-0" }],
      }),
    /nicht leer/,
  );
  assert.throws(
    () =>
      assertOneShotForm({
        ...empty,
        fields: [{ data_testid: "title--input", value: "Vorhandener Entwurf" }],
      }),
    /nicht leer/,
  );
  assert.throws(
    () => assertOneShotForm({ ...empty, url: "https://www.vinted.de/items/1" }),
    /Entwurfsformular/,
  );
});

test("one-shot result identifies the draft and distinguishes review from success", () => {
  assert.deepEqual(oneShotResult("/work/tmp/drafts/draft-abc", "verified"), {
    exitCode: 0,
    result: {
      status: "verified",
      draft_id: "draft-abc",
      performance_path: "tmp/drafts/draft-abc/performance.json",
    },
  });
  assert.equal(
    oneShotResult("/work/tmp/drafts/draft-abc", "review").exitCode,
    2,
  );
  assert.equal(oneShotResult(undefined, "failed").exitCode, 1);
});

test("parseArgs accepts valid option combinations", () => {
  const opts = parseArgs([
    "--photo",
    "tmp/a.jpg",
    "--photo",
    "tmp/b.jpg",
    "--price",
    "18",
    "--resume",
    "draft-123",
    "--provider",
    "openai",
    "--model",
    "gpt-6.2-sol",
    "--thinking",
    "high",
    "--prompt",
    "- Bitte kurz halten",
  ]);
  assert.deepEqual(opts.photos, [
    path.resolve("tmp/a.jpg"),
    path.resolve("tmp/b.jpg"),
  ]);
  assert.equal(opts.price, "18");
  assert.equal(opts.resume, "draft-123");
  assert.equal(opts.thinking, "high");
  assert.equal(opts.prompt, "- Bitte kurz halten");
});

test("parseArgs rejects unknown flags and typos", () => {
  assert.throws(() => parseArgs(["--prise", "18"]), /Unbekanntes Argument/);
  assert.throws(
    () => parseArgs(["--resum", "draft-123"]),
    /Unbekanntes Argument/,
  );
});

test("parseArgs rejects missing values at end or followed immediately by another flag", () => {
  assert.throws(() => parseArgs(["--price"]), /Wert fehlt für --price/);
  assert.throws(() => parseArgs(["--resume"]), /Entwurfskennung fehlt/);
  assert.throws(
    () => parseArgs(["--price", "--photo", "tmp/a.jpg"]),
    /Wert fehlt für --price/,
  );
  assert.throws(
    () => parseArgs(["--resume", "--price", "18"]),
    /Entwurfskennung fehlt/,
  );
});
