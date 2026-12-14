import { test } from "node:test";
import assert from "node:assert/strict";
import path from "node:path";
import fs from "node:fs";
import { PhotoRegistry } from "./photos.js";

// Exercise the preview path that the fake model tests would otherwise skip.
test("agent can read a Rust preview without granting general filesystem access", async (t) => {
  const root = path.resolve("..");
  const binary = path.join(
    root,
    "vinted-draft",
    "target",
    "debug",
    "vinted-draft",
  );
  const dir = fs.mkdtempSync(path.join(root, "tmp", "preview-"));
  t.after(() => fs.rmSync(dir, { recursive: true, force: true }));
  const source = path.join(dir, "private.ppm");
  fs.writeFileSync(
    source,
    "P3\n# private location\n2 1\n255\n255 0 0 0 255 0\n",
  );
  const photos = new PhotoRegistry([source]);
  await assert.rejects(photos.read(source, binary));
  const preview = await photos.read("photo-1", binary);
  assert.equal(preview.mimeType, "image/jpeg");
  const bytes = Buffer.from(preview.data, "base64");
  assert.equal(bytes.readUInt16BE(), 0xffd8);
  assert.equal(bytes.includes("private location"), false);
  assert.equal(
    fs.readFileSync(source, "utf8").includes("private location"),
    true,
  );
});
