import { test } from "node:test";
import assert from "node:assert/strict";
import { expectedText, validateForm, CorrectionBudget } from "./validation.js";
const target = {
  title: "Cordhose",
  description: "Blau\n\n" + "a".repeat(145),
  price: "18",
};
const fields = [
  { data_testid: "title--input", value: target.title },
  { data_testid: "description--input", value: target.description },
  { data_testid: "price-input--input", value: "18,00 €" },
];
const expected = expectedText(target);
test("a previous acknowledgement cannot hide NaN, truncated paragraphs or a new required field", () => {
  const inspect = { snapshot: { fields, buttons: [] }, open_fields: [] };
  assert.deepEqual(validateForm(inspect, expected, {}), []);
  const [titleField, descField, priceField] = fields;
  assert.ok(titleField && descField && priceField);
  const invalid = {
    snapshot: {
      fields: [
        titleField,
        { ...descField, value: "Blau" },
        { ...priceField, value: "NaN €" },
      ],
      buttons: [],
    },
    open_fields: [
      { target: "fit", label: "Schnitt", required: true },
      { target: "opt", required: false },
    ],
  };
  assert.deepEqual(
    validateForm(invalid, expected, {
      Preis: "verified",
      Material: "needs_review",
    }),
    ["Beschreibung", "Preis", "Schnitt", "Material"],
  );
  assert.deepEqual(
    validateForm(inspect, expected, { Preis: "needs_review" }),
    [],
  );
});
test("only positive live evidence supersedes a stale package status", () => {
  const snapshot = {
    fields,
    buttons: [{ data_testid: "1-package-size--cell", selected: true }],
  };
  assert.deepEqual(
    validateForm({ snapshot, open_fields: [] }, expected, {
      Paketgröße: "needs_review",
      Material: "blocked",
    }),
    ["Material"],
  );
});
test("one bounded follow-up per improvement; no loops or retry on no progress", () => {
  const budget = new CorrectionBudget();
  assert.ok(budget.allow(["Maße", "Zustand"]));
  assert.ok(!budget.allow(["Maße", "Zustand"]));
  assert.ok(budget.allow(["Maße"]));
  assert.ok(!budget.allow([]));
  assert.ok(!budget.allow(["Preis"]));
});
test("unverified package, measurements and unknown fields cannot yield a clean audit", () => {
  const audit = validateForm(
    {
      snapshot: { fields, buttons: [{ data_testid: "1-package-size--cell" }] },
      open_fields: [{ target: "vd-2", label: "Leibhöhe" }],
    },
    expected,
    { Paketgröße: "verified", Maße: "blocked" },
  );
  assert.deepEqual(new Set(audit), new Set(["Leibhöhe", "Maße", "Paketgröße"]));
});
