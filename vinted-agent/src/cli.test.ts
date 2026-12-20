import { test } from "node:test";
import assert from "node:assert/strict";
import path from "node:path";
import { parseArgs } from "./cli.js";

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
