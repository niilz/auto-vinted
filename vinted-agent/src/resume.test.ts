import { test } from "node:test";
import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { expectedText } from "./validation.js";
import { DraftBinding, photoRefs, assertProtocol } from "./resume.js";
test("refuse legacy script before any uploads", () => {
  assert.throws(
    () => assertProtocol({ detail: "DOM ausgelesen" }),
    /Userscript/,
  );
  assert.doesNotThrow(() =>
    assertProtocol({ detail: "DOM ausgelesen (draft-v2)" }),
  );
});
const dom = {
  url: "https://www.vinted.de/items/new",
  buttons: [
    { data_testid: "media-select-grid-delete-button-0", photo_ref: "first" },
  ],
};
test("resume binds to the same bridge, caller-granted overview and live thumbnails", (t) => {
  const root = fs.mkdtempSync(path.resolve("../tmp/restore-"));
  t.after(() => fs.rmSync(root, { recursive: true, force: true }));
  const dir = path.join(root, "draft-test");
  fs.mkdirSync(dir);
  const photo = path.join(root, "overview");
  fs.writeFileSync(photo, "test");
  const binding = new DraftBinding(root);
  const listing = { title: "Hose", price: "18", description: "Blau" };
  binding.begin(dir, [photo], dom, 1, "paired", "18", expectedText(listing));
  const changed = { ...listing, description: "Blau, Länge 90 cm" };
  const after = {
    ...dom,
    fields: [{ data_testid: "description--input", value: changed.description }],
  };
  binding.acceptDescription(after, "wrong");
  assert.deepEqual(binding.expected, expectedText(listing));
  binding.acceptDescription(after, changed.description);
  assert.throws(() => binding.check({ ...dom, buttons: [] }));
  assert.throws(() =>
    binding.check({ ...dom, url: "https://www.vinted.de/items/1" }),
  );
  assert.throws(() =>
    binding.check({
      ...dom,
      buttons: [{ ...dom.buttons[0], photo_ref: "other" }],
    }),
  );
  assert.throws(() =>
    binding.check({
      ...dom,
      buttons: [...dom.buttons, { label: "Seite neu laden" }],
    }),
  );
  assert.throws(() =>
    DraftBinding.restore(root, "../draft-test", [photo], "paired"),
  );
  assert.throws(() =>
    DraftBinding.restore(root, "draft-test", [photo], "restarted"),
  );
  assert.throws(() => DraftBinding.restore(root, "draft-test", [], "paired"));
  assert.throws(
    () => DraftBinding.restore(root, "draft-test", [photo], "paired"),
    /aktiv/,
  );
  binding.release();
  const restored = DraftBinding.restore(root, "draft-test", [photo], "paired");
  assert.equal(restored.runId, binding.runId);
  assert.equal(restored.price, "18");
  assert.deepEqual(restored.expected, expectedText(changed));
  restored.check(dom);
  const blocked = {
    Kategorie: "needs_review",
    Attribute: "blocked",
    Material: "blocked",
    Farbe: "needs_review",
  };
  const steps = path.join(dir, "steps.json");
  fs.writeFileSync(steps, JSON.stringify(blocked));
  restored.confirm(["Kategorie"]);
  assert.deepEqual(restored.steps(), {
    Kategorie: "verified",
    Material: "blocked",
    Farbe: "needs_review",
  });
  fs.writeFileSync(steps, JSON.stringify(blocked));
  restored.confirm(["Größe"]);
  assert.deepEqual(restored.steps(), {
    Kategorie: "needs_review",
    Größe: "verified",
    Material: "blocked",
    Farbe: "needs_review",
  });
  restored.release();
  fs.appendFileSync(photo, "edit");
  assert.throws(() =>
    DraftBinding.restore(root, "draft-test", [photo], "paired"),
  );
});
test("reject missing thumbnail proof, even with a matching photo count", () => {
  assert.throws(() =>
    photoRefs({
      ...dom,
      buttons: [{ data_testid: "media-select-grid-delete-button-0" }],
    }),
  );
});
