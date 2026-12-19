import { test } from "node:test";
import assert from "node:assert/strict";
import { formCommand } from "./form.js";
test("native selects require exact visible options, including anonymous controls", () => {
  const dom = {
    fields: [{ handle: "vd-1", tag: "select", options: ["Kurz", "Lang"] }],
    buttons: [],
    open_options: [],
  };
  assert.deepEqual(formCommand(dom, "vd-1", "Lang"), [
    "bridge-exec",
    "text",
    "vd-1",
    "Lang",
  ]);
  assert.throws(() => formCommand(dom, "vd-1", "Lan"));
});
const snapshot = {
  fields: [{ data_testid: "measurement-waist--input" }],
  open_options: [{ id: "cut-23", role: "radio" }],
  buttons: [
    { data_testid: "category-cut-single-list-input" },
    { data_testid: "upload-form-save-draft-button" },
  ],
};
test("new category fields and current options can be addressed, but stale or unrelated actions cannot", () => {
  assert.deepEqual(formCommand(snapshot, "category-cut-single-list-input"), [
    "bridge-exec",
    "click",
    "category-cut-single-list-input",
    "--exact",
  ]);
  assert.deepEqual(formCommand(snapshot, "cut-23"), [
    "bridge-exec",
    "click",
    "cut-23",
    "--exact",
  ]);
  // Only the deterministic measurement path may write centimetres.
  assert.throws(() => formCommand(snapshot, "measurement-waist--input", "82"));
  for (const field of [
    { id: "fit", disabled: true },
    { id: "fit", readonly: true },
    { id: "measurement-waist--input", handle: "fit" },
  ])
    assert.throws(() =>
      formCommand({ ...snapshot, fields: [field] }, "fit", "82"),
    );
  assert.throws(() =>
    formCommand(
      { ...snapshot, fields: [{ id: "fit" }, { id: "fit" }] },
      "fit",
      "A",
    ),
  );
  assert.deepEqual(
    formCommand(
      {
        ...snapshot,
        fields: [{ id: "fit", tag: "select", options: ["Eng", "Weit"] }],
      },
      "fit",
      "Weit",
    ),
    ["bridge-exec", "text", "fit", "Weit"],
  );
  for (const target of [
    "cut-24",
    "upload-form-save-draft-button",
    "upload-form-save-button",
  ])
    assert.throws(() => formCommand(snapshot, target));
  assert.throws(() => formCommand({ ...snapshot, open_options: [] }, "cut-23"));
});
