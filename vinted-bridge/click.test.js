const { test } = require("node:test");
const assert = require("node:assert/strict");
const vm = require("node:vm");
const fs = require("node:fs");

function harness({
  disabled = false,
  preventPointerDefault = false,
  opensOnPointerDown = false,
  inertMenu = false,
} = {}) {
  const events = [];
  let expanded = false;
  class DomEvent {
    constructor(type, init) {
      this.type = type;
      Object.assign(this, init);
    }
  }
  const target = {
    tagName: "BUTTON",
    textContent: "Kategorie",
    disabled,
    getAttribute: (name) => {
      if (name === "data-testid") return "catalog-select-dropdown-input";
      if (opensOnPointerDown || inertMenu) {
        if (name === "aria-haspopup") return "menu";
        if (name === "aria-expanded") return String(expanded);
        if (name === "data-state") return expanded ? "open" : "closed";
      }
      return null;
    },
    closest: () => null,
    getBoundingClientRect: () => ({
      left: 10,
      top: 20,
      width: 200,
      height: 40,
    }),
    scrollIntoView() {},
    focus() {
      events.push({ type: "focus" });
    },
    dispatchEvent(event) {
      events.push(event);
      if (opensOnPointerDown && event.type === "pointerdown") {
        // React may commit the state at the next microtask rather than inside dispatchEvent.
        Promise.resolve().then(() => {
          expanded = true;
        });
      }
      return !(preventPointerDefault && event.type === "pointerdown");
    },
    click() {
      events.push({ type: "click" });
      if (opensOnPointerDown) expanded = !expanded;
    },
  };
  const context = {
    events,
    target,
    PointerEvent: DomEvent,
    MouseEvent: DomEvent,
    document: { readyState: "loading", addEventListener() {} },
  };
  const injection = `
    findClickableTarget = () => target;
    onDraftPage=()=>true;
    globalThis.allowed=allowedControl;
    sleep = async () => {};
    extractDomSnapshot = () => ({open_options:[]});
    globalThis.execute = executeCommand;
  `;
  vm.runInNewContext(
    fs
      .readFileSync(__dirname + "/vinted-bridge.user.js", "utf8")
      .replace(
        "  function mountPanel()",
        injection + "\n  function mountPanel()",
      ),
    context,
  );
  return { events, execute: context.execute, allowed: context.allowed };
}

test("category-specific choices use live controls, not arbitrary buttons", async () => {
  const h = harness();
  const el = {
    closest: () => null,
    getAttribute: () => null,
    matches: () => false,
  };
  assert.equal(h.allowed(el, "some-button"), false);
  assert.equal(
    h.allowed(
      { ...el, matches: (s) => s.includes("option") },
      "new-attribute-21",
    ),
    true,
  );
  await assert.rejects(
    h.execute({ op: "click", target: "upload-form-save-draft-button" }),
    /gesperrt/,
  );
  await assert.rejects(
    h.execute({ op: "press_key", key: "Enter" }),
    /gesperrt/,
  );
  assert.equal(h.events.length, 0);
});
test("Radix trigger receives primary pointer down before click", async () => {
  const h = harness();
  await h.execute({
    op: "click",
    target: "catalog-select-dropdown-input",
    exact: true,
  });
  assert.deepEqual(
    h.events.map((e) => e.type),
    ["pointerdown", "mousedown", "focus", "pointerup", "mouseup", "click"],
  );
  const down = h.events[0];
  assert.equal(down.pointerType, "mouse");
  assert.equal(down.button, 0);
  assert.equal(down.buttons, 1);
  assert.equal(down.bubbles, true);
  assert.equal(down.composed, true);
  assert.equal(down.ctrlKey, false);
});
test("cancelled pointerdown suppresses compatibility mousedown and focus", async () => {
  const h = harness({ preventPointerDefault: true });
  await h.execute({ op: "click", target: "category" });
  assert.deepEqual(
    h.events.map((e) => e.type),
    ["pointerdown", "pointerup", "click"],
  );
});
test("disabled controls and publish targets receive no events", async () => {
  const disabled = harness({ disabled: true });
  await assert.rejects(
    disabled.execute({ op: "click", target: "category" }),
    /deaktiviert/,
  );
  assert.equal(disabled.events.length, 0);
  const publish = harness();
  await assert.rejects(
    publish.execute({ op: "click", target: "Hochladen" }),
    /gesperrt/,
  );
  assert.equal(publish.events.length, 0);
});

test("menu opened by pointerdown is not toggled closed by a second click", async () => {
  const h = harness({ opensOnPointerDown: true });
  const result = await h.execute({ op: "click", target: "category" });
  assert.ok(!h.events.some((e) => e.type === "click"));
  assert.match(result.detail, /true/);
});

test("inert menu is reported as failure rather than a successful click", async () => {
  const h = harness({ inertMenu: true });
  await assert.rejects(
    h.execute({ op: "click", target: "category" }),
    /Menü.*unverändert/,
  );
});
