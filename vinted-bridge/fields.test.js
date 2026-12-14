const { test } = require("node:test");
const assert = require("node:assert/strict");
const vm = require("node:vm");
const fs = require("node:fs");
function context() {
  const api = {
    document: { readyState: "loading", addEventListener() {} },
    window: {
      location: { origin: "https://www.vinted.de", pathname: "/items/new" },
    },
  };
  const script = fs.readFileSync(__dirname + "/vinted-bridge.user.js", "utf8");
  vm.runInNewContext(
    script.replace(
      "  function mountPanel()",
      `Object.assign(globalThis,{executeCommand,handleFor,resolveHandle,selectOption,verifyText});\n  function mountPanel()`,
    ),
    api,
  );
  return api;
}
test("handles refer only to the same connected control, even after re-render", () => {
  const { handleFor, resolveHandle } = context();
  const first = { isConnected: true },
    replacement = { isConnected: true };
  const id = handleFor(first);
  assert.equal(handleFor(first), id);
  assert.notEqual(handleFor(replacement), id);
  assert.equal(resolveHandle(id), first);
  first.isConnected = false;
  assert.equal(resolveHandle(id), null);
});
test("select options must be unique, enabled and exact", () => {
  const { selectOption } = context();
  const items = [
    { textContent: "Rot", value: "r" },
    { textContent: "Blau", value: "b", disabled: true },
  ];
  assert.equal(selectOption(items, "Rot"), "r");
  for (const v of ["Blau", "Ro", ""])
    assert.throws(() => selectOption(items, v));
  assert.throws(() => selectOption([...items, ...items], "Rot"));
});
test("rejects reverted edits and accepts localized prices", () => {
  const { verifyText } = context();
  assert.throws(() => verifyText("title--input", "Neu", "Alt"));
  assert.doesNotThrow(() =>
    verifyText("description--input", "Erste\nZeile", "Erste\r\nZeile"),
  );
  assert.doesNotThrow(() =>
    verifyText("price-input--input", "18,00", "18.00 €"),
  );
  assert.throws(() => verifyText("price-input--input", "18,00", "1800"));
});
test("no browser commands after navigation", async () => {
  const api = context();
  api.window.location.pathname = "/member/42";
  await assert.rejects(
    api.executeCommand({ op: "inspect_dom" }),
    /Falsche Seite/,
  );
});
