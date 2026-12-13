import { test } from "node:test";
import assert from "node:assert/strict";
import {
  childEnvironment,
  defaultRunner,
  formatRunOutput,
} from "./vinted-extension.js";

test("only the configured provider child receives the Jev credential", () => {
  const env = {
    HOME: "/home/example",
    OPENAI_API_KEY: "other",
    JEV_API_KEY: "jev",
    NODE_OPTIONS: "options",
  };
  assert.deepEqual(childEnvironment(env, true), {
    HOME: env.HOME,
    JEV_API_KEY: "jev",
  });
  assert.deepEqual(childEnvironment(env, false), { HOME: env.HOME });
});
test("errors do not forward process output into model context", () => {
  assert.throws(
    () =>
      formatRunOutput({ exitCode: 1, stdout: "sensitive", stderr: "private" }),
    (e) => e instanceof Error && !/private|sensitive/.test(e.message),
  );
});
test("runner caps output and terminates stalled children", async () => {
  const bounded = defaultRunner(process.execPath, undefined, {
    timeout: 5000,
    maxBytes: 128,
  });
  await assert.rejects(
    bounded(["-e", 'process.stdout.write("x".repeat(1024))'], process.cwd()),
    /Ausgabe/,
  );
  const timed = defaultRunner(process.execPath, undefined, {
    timeout: 50,
    maxBytes: 128,
  });
  await assert.rejects(
    timed(["-e", "setTimeout(()=>{},5000)"], process.cwd()),
    /Zeitlimit/,
  );
});
