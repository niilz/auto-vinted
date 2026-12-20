import type { DomSnapshot } from "./snapshot.js";

export function verifiedMaterial(
  before: Pick<DomSnapshot, "fields" | "buttons" | "open_options">,
  after: Pick<DomSnapshot, "fields" | "buttons" | "overlays">,
  target: string,
) {
  const suffix = /^material-(?:suggestion-)?(\d+)$/.exec(target)?.[1];
  if (!suffix) return false;
  const matches = after.fields.filter(
    (f) => f.id === `material-${suffix}` && f.role === "checkbox",
  );
  // A suggestion may close the menu. Only accept an exact new selection,
  // never infer success from the click receipt or a partial string match.
  if (!matches.length && after.overlays?.length === 0) {
    const options = before.open_options?.filter(
      (o) => o.id === target || o.data_testid === target,
    );
    const option = options?.[0]?.text?.trim();
    if (options?.length !== 1 || !option) return false;
    const selected = (buttons: DomSnapshot["buttons"]) => {
      const triggers = buttons.filter(
        (b) => b.data_testid === "category-material-multi-list-input",
      );
      const trigger = triggers[0];
      return (
        triggers.length === 1 &&
        trigger &&
        !trigger.invalid &&
        (trigger.value || trigger.label || "")
          .split(",")
          .some((label) => label.trim() === option)
      );
    };
    return !selected(before.buttons) && !!selected(after.buttons);
  }
  const item = matches[0];
  return (
    matches.length === 1 &&
    !item?.invalid &&
    (item?.checked === true || item?.checked === "true")
  );
}

export function categoryChange(
  before: DomSnapshot,
  after: DomSnapshot,
  target: string,
) {
  if (after.overlays?.length || !/^catalog-(?:suggestion-)?\d+$/.test(target))
    return;
  const current = (dom: DomSnapshot) => {
    const controls = dom.buttons.filter(
      (b) => b.data_testid === "catalog-select-dropdown-input",
    );
    const control = controls[0];
    if (controls.length === 1 && !control?.invalid)
      return (control?.value || control?.label)?.trim();
  };
  const label = current(after);
  if (label && label !== current(before)) return label;
}

// The original photos are input for label recognition only. Rust rejects listing
// fields in this mode and verifies the session and thumbnail witnesses again.
export function recoveryCommand(
  dir: string,
  label: string,
  files: string[],
  args: {
    brand?: string;
    size?: string;
    condition?: string;
    package_size?: string;
  },
) {
  const command = [
    "create",
    "--after-category",
    dir,
    "--selected-category",
    label,
  ];
  for (const photo of files) command.push("--photo", photo);
  for (const key of ["brand", "size", "condition", "package_size"] as const) {
    const value = args[key];
    if (value) command.push("--" + key.replace("_", "-"), value);
  }
  return command;
}
