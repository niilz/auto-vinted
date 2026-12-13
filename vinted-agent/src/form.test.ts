import { test } from "node:test";
import assert from "node:assert/strict";
import { formCommand } from "./form.js";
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
  assert.deepEqual(formCommand(snapshot, "measurement-waist--input", "82"), [
    "bridge-exec",
    "text",
    "measurement-waist--input",
    "82",
  ]);
  for (const target of [
    "cut-24",
    "upload-form-save-draft-button",
    "upload-form-save-button",
  ])
    assert.throws(() => formCommand(snapshot, target));
  assert.throws(() => formCommand({ ...snapshot, open_options: [] }, "cut-23"));
});
