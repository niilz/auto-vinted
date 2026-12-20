import { test } from "node:test";
import assert from "node:assert/strict";
import {
  categoryChange,
  recoveryCommand,
  verifiedMaterial,
} from "./recovery.js";

test("manual material confirmation requires a matching checked live checkbox", () => {
  const cotton = { id: "material-44", role: "checkbox", checked: true };
  const before = { fields: [], buttons: [] };
  const after = { ...before, fields: [cotton] };
  assert.ok(verifiedMaterial(before, after, "material-suggestion-44"));
  assert.ok(!verifiedMaterial(before, after, "material-53"));
  assert.ok(
    !verifiedMaterial(
      before,
      { ...after, fields: [{ ...cotton, checked: false }] },
      "material-44",
    ),
  );
});
test("closed material menu requires the newly selected exact option in the trigger", () => {
  const target = "material-suggestion-44";
  const dom = (label: string) => ({
    fields: [],
    buttons: [{ data_testid: "category-material-multi-list-input", label }],
    overlays: [],
  });
  const before = {
    ...dom("Elasthan"),
    open_options: [{ id: target, text: "Baumwolle" }],
  };
  assert.ok(verifiedMaterial(before, dom("Elasthan, Baumwolle"), target));
  assert.ok(!verifiedMaterial(before, dom("Elasthan, Bio-Baumwolle"), target));
  assert.ok(!verifiedMaterial(before, dom("Elasthan"), target));
  assert.ok(
    !verifiedMaterial(
      before,
      {
        ...dom("Baumwolle"),
        fields: [{ role: "checkbox", id: "material-44", checked: false }],
      },
      target,
    ),
  );
});
test("only a new live category selection resumes the blocked workflow, without listing text", () => {
  const dom = (label: string) => ({
    url: "https://www.vinted.de/items/new",
    fields: [],
    buttons: [{ data_testid: "catalog-select-dropdown-input", label }],
  });
  const before = dom("Wähle eine Kategorie"),
    after = dom("Langarmshirts");
  assert.equal(
    categoryChange(before, after, "catalog-suggestion-77"),
    "Langarmshirts",
  );
  assert.equal(categoryChange(after, after, "catalog-77"), undefined);
  assert.equal(
    categoryChange(before, { ...after, overlays: [{}] }, "catalog-77"),
    undefined,
  );
  assert.equal(
    categoryChange(before, after, "catalog-search-input"),
    undefined,
  );
  assert.equal(categoryChange(before, after, "material-1"), undefined);
  assert.deepEqual(
    recoveryCommand("draft-test", "Langarmshirts", ["a", "b"], { size: "M" }),
    [
      "create",
      "--after-category",
      "draft-test",
      "--selected-category",
      "Langarmshirts",
      "--photo",
      "a",
      "--photo",
      "b",
      "--size",
      "M",
    ],
  );
});
