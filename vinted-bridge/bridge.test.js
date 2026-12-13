const { test } = require("node:test");
const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");

// Exercise the real dispatcher without mounting UI or contacting Vinted.
function harness(actions, missing = false) {
  const writes = [];
  const source = fs.readFileSync(__dirname + "/vinted-bridge.user.js", "utf8");
  const injection = `
    onDraftPage=()=>true;
    bridgeRequest = async () => ({actions: fixture});
    findTextInput = target => missing ? null : ({target});
    setReactInputValue = (el, value) => writes.push([el.target, value]);
    extractDomSnapshot = note => ({note});
    sleep = async () => {};
    globalThis.execute = executeCommand;
  `;
  const context = {
    fixture: actions,
    missing,
    writes,
    document: { readyState: "loading", addEventListener() {} },
  };
  vm.runInNewContext(
    source.replace(
      "  function mountPanel()",
      injection + "\n  function mountPanel()",
    ),
    context,
  );
  return { writes, execute: context.execute };
}

test("fill executes text plan without clicking panel or locating-only actions", async () => {
  const h = harness([
    { kind: "text", label: "Titel", value: "COS Oberteil" },
    { kind: "locate_only", label: "Kategorie" },
    { kind: "text", label: "Preis", value: "25" },
  ]);
  const result = await h.execute({ op: "fill_plan" });
  assert.deepEqual(JSON.parse(JSON.stringify(h.writes)), [
    ["Titel", "COS Oberteil"],
    ["Preis", "25"],
  ]);
  assert.match(result.detail, /2/);
});
test("missing text field fails visibly rather than claiming success", async () => {
  const h = harness([{ kind: "text", label: "Titel", value: "Test" }], true);
  await assert.rejects(h.execute({ op: "fill_plan" }), /nicht gefunden/);
});
test("unsupported plan action is not executed", async () => {
  const h = harness([{ kind: "click", label: "Hochladen" }]);
  await assert.rejects(h.execute({ op: "fill_plan" }), /Plan/);
  assert.equal(h.writes.length, 0);
});
