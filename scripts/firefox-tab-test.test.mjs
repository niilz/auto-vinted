import test from "node:test";
import assert from "node:assert/strict";
import { readFile } from "node:fs/promises";
import { poll } from "../firefox-tab-test/tabs.mjs";

const token = "a".repeat(64);
const ticket = "b".repeat(32);

test("extension has only loopback access and no injected scripts", async () => {
  const manifest = JSON.parse(
    await readFile(
      new URL("../firefox-tab-test/manifest.json", import.meta.url),
    ),
  );
  assert.deepEqual(manifest.permissions, ["http://127.0.0.1/*"]);
  for (const field of [
    "host_permissions",
    "content_scripts",
    "optional_permissions",
  ])
    assert.deepEqual(manifest[field] ?? [], []);
});

test("opens only the fixed new listing URL and never forwards the pairing key", async () => {
  const calls = [];
  const request = async (url, options) => {
    assert.equal(url, "http://127.0.0.1:4720/tabs/next");
    assert.equal(options.headers["X-Vinted-Token"], token);
    assert.equal(options.redirect, "error");
    assert.equal(options.credentials, "omit");
    return Response.json({ ticket, url: "https://example.com/" });
  };
  await poll(token, request, async (options) => calls.push(options));
  assert.deepEqual(calls, [
    {
      url: `https://www.vinted.de/items/new#auto-vinted-${ticket}`,
      active: true,
    },
  ]);
});

test("no tab on idle, bad credentials, untrusted or malformed responses", async () => {
  const never = () => assert.fail("unexpected tab");
  await poll(token, async () => new Response(null, { status: 204 }), never);
  for (const response of [
    new Response(null, { status: 403 }),
    Response.json({ ticket: "https://example.com" }),
    Response.json({ ticket: ticket + "/" }),
  ]) {
    await assert.rejects(poll(token, async () => response, never));
  }
  await assert.rejects(poll("invalid", never, never));
});
