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
      `Object.assign(globalThis,{executeCommand,handleFor,resolveHandle,selectOption,verifyText,writePrice,snapshotValue,packageSelected,waitForState,controlMatches});\n  function mountPanel()`,
    ),
    api,
  );
  return api;
}
test("package cells use associated radio evidence, not unrelated checked controls", () => {
  const { packageSelected } = context();
  const cell = {
    getAttribute: () => null,
    closest: () => ({ control: { type: "radio", checked: true } }),
  };
  assert.equal(packageSelected(cell), true);
  assert.equal(packageSelected({ ...cell, closest: () => null }), false);
  assert.equal(
    packageSelected({
      ...cell,
      closest: () => ({ control: { type: "checkbox", checked: true } }),
    }),
    false,
  );
});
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
test("price uses machine input, blurs before verifying and retries only a rejected format", async () => {
  const { writePrice } = context();
  const attempts = [];
  const field = {
    value: "",
    blur() {
      this.value = this.value === "18,50" ? "18,50 €" : "NaN €";
    },
  };
  const write = (el, value) => {
    attempts.push(value);
    el.value = value;
  };
  await writePrice(
    "18,50",
    () => field,
    write,
    async () => {},
  );
  assert.deepEqual(attempts, ["18.50", "18,50"]);
  field.blur = () => {};
  await writePrice(
    "18,00",
    () => field,
    write,
    async () => {},
  );
  assert.equal(field.value, "18");
  await assert.rejects(
    writePrice(
      "NaN",
      () => field,
      write,
      async () => {},
    ),
  );
  assert.equal(attempts.length, 3);
});
test("long multi-paragraph description survives inspection", () => {
  const { snapshotValue, verifyText } = context();
  const text = "B".repeat(165) + "\n\nDetails";
  assert.equal(snapshotValue("description--input", text), text);
  assert.throws(() =>
    verifyText("description--input", text, text.slice(0, 120)),
  );
});
test("bounded state wait tolerates transient values and never repeats a write", async () => {
  const { waitForState } = context();
  let reads = 0;
  const sequence = ["old", "new", "old", "new", "new", "new"];
  assert.ok(
    await waitForState(
      () => sequence[reads++] === "new",
      8,
      async () => {},
    ),
  );
  assert.equal(reads, 6);
  reads = 0;
  assert.equal(
    await waitForState(
      () => {
        reads++;
        return false;
      },
      4,
      async () => {},
    ),
    false,
  );
  assert.equal(reads, 4);
});
test("native selects must retain the chosen value after React rerenders", () => {
  const { controlMatches } = context();
  const select = {
    tagName: "SELECT",
    options: [{ textContent: "Weit", value: "wide" }],
    value: "",
  };
  assert.equal(controlMatches(select, "Weit"), false);
  select.value = "wide";
  assert.equal(controlMatches(select, "Weit"), true);
  assert.equal(controlMatches(null, "Weit"), false);
});
test("no browser commands after navigation", async () => {
  const api = context();
  api.window.location.pathname = "/member/42";
  await assert.rejects(
    api.executeCommand({ op: "inspect_dom" }),
    /Falsche Seite/,
  );
});
