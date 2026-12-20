import { createHash } from "node:crypto";
import type { DomControl } from "./snapshot.js";

// Keep comparison evidence in the checkpoint, not a second copy of the listing text.
export function digest(text: string) {
  return createHash("sha256")
    .update(text.replace(/\r\n?/g, "\n").trim())
    .digest("hex");
}
function cents(value: string) {
  const match = /^(\d+)(?:[,.](\d{1,2}))?\s*€?$/.exec(value.trim());
  if (!match) return NaN;
  const n = Number(match[1]) * 100 + Number((match[2] ?? "").padEnd(2, "0"));
  return n > 0 && n <= 4294967295 ? n : NaN;
}
export function expectedText(listing: {
  title: string;
  description: string;
  price: string;
}) {
  return {
    title: digest(listing.title),
    description: digest(listing.description),
    price: cents(listing.price),
  };
}
export type Expected = ReturnType<typeof expectedText>;
interface Observation {
  snapshot: { fields: DomControl[]; buttons: DomControl[] };
  open_fields: {
    label?: string;
    target: string;
    required?: boolean;
    invalid?: boolean;
  }[];
}
export function validateForm(
  observation: Observation,
  expected: Expected,
  steps: Record<string, string>,
) {
  const { fields, buttons } = observation.snapshot;
  const problems = new Set<string>();
  const base = new Map([
    ["title--input", "Titel"],
    ["description--input", "Beschreibung"],
    ["price-input--input", "Preis"],
  ]);
  for (const [id, label] of base) {
    const matches = fields.filter((c) => (c.data_testid || c.id) === id);
    const field = matches[0];
    const value = field?.value ?? "";
    const same =
      id === "price-input--input"
        ? cents(value) === expected.price
        : digest(value) ===
          (id === "title--input" ? expected.title : expected.description);
    if (matches.length !== 1 || field?.invalid || !value || !same)
      problems.add(label);
  }
  for (const field of observation.open_fields) {
    if (base.has(field.target) || (!field.invalid && field.required === false))
      continue;
    const label = (field.label || field.target)
      .replace(/[\p{Cc}\p{Cf}]/gu, " ")
      .slice(0, 100);
    problems.add(label);
  }
  const baseLabels = new Set(base.values());
  const packages = [...buttons, ...fields].filter((f) =>
    f.data_testid?.endsWith("-package-size--cell"),
  );
  const selected = new Set(
    packages
      .filter(
        (p) =>
          !p.invalid &&
          (p.checked === true || p.checked === "true" || p.selected === true),
      )
      .map((p) => p.data_testid),
  );
  for (const [name, state] of Object.entries(steps)) {
    if (name === "Paketgröße" && selected.size === 1) continue;
    if (!baseLabels.has(name) && !["verified", "skipped"].includes(state))
      problems.add(name);
  }
  if (packages.length && selected.size !== 1) problems.add("Paketgröße");
  return [...problems];
}

// Additional turns are for new decisions, not transport retries. No progress
// terminates the loop even when field IDs change on every render.
export class CorrectionBudget {
  private previous = Infinity;
  private remaining = 2;
  allow(open: string[]) {
    if (!open.length || open.length >= this.previous || !this.remaining)
      return false;
    this.previous = open.length;
    this.remaining--;
    return true;
  }
}
