import { test } from "node:test";
import assert from "node:assert/strict";
import { photoRequest, prediction } from "./benchmark-sol.js";

test("Sol benchmark creates a clean, photo-only context per case", () => {
  const first = photoRequest(["jpegOne", "jpegTwo"]);
  const second = photoRequest(["jpegThree"]);
  assert.equal(first.messages.length, 1);
  assert.equal(second.messages.length, 1);
  assert.equal(first.tools?.length, 1);
  assert.equal(first.tools?.[0]?.name, "record_listing");
  assert.deepEqual(first.messages[0]?.content, [
    { type: "image", mimeType: "image/jpeg", data: "jpegOne" },
    { type: "image", mimeType: "image/jpeg", data: "jpegTwo" },
  ]);
  assert.ok(!JSON.stringify(second).includes("jpegOne"));
  assert.equal(first.systemPrompt, second.systemPrompt);
  assert.throws(() => photoRequest([]));
  assert.throws(() => photoRequest({ references: "wrong" }));
});

test("menu comparison exposes only the three shared option lists and validates picks", () => {
  const menus = {
    Farbe: ["Blau", "Grün"],
    Material: ["Wolle"],
    Zustand: ["Gut"],
  };
  const request = photoRequest(["jpegOne"], menus);
  assert.match(JSON.stringify(request), /Wolle/);
  assert.doesNotMatch(JSON.stringify(request), /Kategorie|Marke|Größe/);
  const call = {
    type: "toolCall" as const,
    id: "1",
    name: "record_listing",
    arguments: { Farbe: ["Blau"], Material: [], Zustand: "" },
  };
  assert.deepEqual(prediction([call], menus), call.arguments);
  const invalid: Record<string, string | string[]>[] = [
    { Farbe: ["Rot"] },
    { Material: ["Wolle", "Wolle"] },
    { Zustand: "Neu" },
    { Marke: "x" },
  ];
  for (const bad of invalid)
    assert.throws(() =>
      prediction(
        [{ ...call, arguments: { ...call.arguments, ...bad } }],
        menus,
      ),
    );
});

test("accept a single structured answer, never arbitrary tool calls or extra fields", () => {
  const fields = {
    Kategorie: ["Damen", "Schuhe"],
    Marke: "",
    Größe: "39",
    Zustand: "Gut",
    Material: [],
    Farbe: ["Blau"],
  };
  const call = {
    type: "toolCall" as const,
    id: "1",
    name: "record_listing",
    arguments: fields,
  };
  assert.deepEqual(prediction([call]), fields);
  for (const invalid of [
    [],
    [call, call],
    [{ ...call, name: "other" }],
    [{ ...call, arguments: { ...fields, Größe: 39 } }],
    [{ ...call, arguments: { ...fields, Kommentar: "extra" } }],
  ])
    assert.throws(() => prediction(invalid));
});
