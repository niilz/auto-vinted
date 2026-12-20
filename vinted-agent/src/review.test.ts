import { test } from "node:test";
import assert from "node:assert/strict";
import { Review } from "./review.js";
test("estimates are highlighted even when the assistant omits them", () => {
  const review = new Review("18");
  review.record(
    { price: "18", size: "M" },
    {
      attributes: {
        size: "M",
        brand: "COS",
        condition: "Gut",
        colors: ["Grün"],
      },
      package_size: "Klein",
    },
  );
  assert.equal(review.sources.get("Marke"), "label");
  assert.equal(review.sources.get("Preis"), "provided");
  assert.equal(review.sources.get("Größe"), "estimated");
  assert.match(review.notice(), /Größe.*geschätzt/);
  assert.doesNotMatch(review.notice(), /Marke|Preis/);
  review.record(
    { size: "L", confirmed: ["size"] },
    { attributes: { size: "L" } },
  );
  assert.doesNotMatch(review.notice(), /Größe/);
  assert.match(review.notice(), /Zustand/);
});
test("unapplied changes are not reported as facts", () => {
  const review = new Review();
  review.record(
    { size: "XL", price: "12" },
    { attributes: { skipped: ["size"] } },
  );
  assert.equal(review.sources.has("Größe"), false);
  assert.equal(review.sources.get("Preis"), "estimated");
});
test("unconfirmed model-supplied brand is marked as estimated", () => {
  const review = new Review();
  review.record({ brand: "COS" }, { attributes: { brand: "COS" } });
  assert.equal(review.sources.get("Marke"), "estimated");
  assert.match(review.notice(), /Marke.*geschätzt/);

  review.record(
    { brand: "COS", confirmed: ["brand"] },
    { attributes: { brand: "COS" } },
  );
  assert.equal(review.sources.get("Marke"), "reported");
  assert.doesNotMatch(review.notice(), /Marke/);
});
