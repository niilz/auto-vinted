/**
 * Canonical TypeScript shape of the live DOM snapshot emitted by
 * `vinted-bridge/vinted-bridge.user.js` and `vinted-draft/src/bridge.rs`.
 */
export interface DomControl {
  id?: string;
  handle?: string;
  data_testid?: string;
  name?: string;
  label?: string;
  role?: string;
  input_type?: string;
  tag?: string;
  value?: string;
  text?: string;
  options?: string[];
  disabled?: boolean;
  readonly?: boolean;
  invalid?: boolean;
  checked?: boolean | string;
  selected?: boolean;
  photo_ref?: string;
}

export interface DomSnapshot {
  url: string;
  fields: DomControl[];
  buttons: DomControl[];
  open_options?: DomControl[];
  overlays?: unknown[];
}

const DRAFT_CONTROL_IDS = new Set([
  "title--input",
  "description--input",
  "price-input--input",
  "brand-select-dropdown-input",
  "category-size-single-grid-input",
  "catalog-select-dropdown-input",
  "category-condition-single-list-input",
  "color-select-dropdown-input",
  "category-material-multi-list-input",
]);

export function countUploadedPhotos(dom: Pick<DomSnapshot, "buttons">): number {
  return dom.buttons.filter((b) =>
    /^media-select-grid-delete-button-\d+$/.test(b.data_testid ?? ""),
  ).length;
}

/**
 * Mirrors Rust's `check_empty_form` (`workflow/mod.rs`): returns `true` only
 * when no photos are uploaded and no draft field or selection trigger holds a
 * value (ignoring empty `<input type="file">` controls reporting `"0 files"`).
 */
export function isEmptyDraftSnapshot(
  dom: Pick<DomSnapshot, "fields" | "buttons">,
): boolean {
  if (countUploadedPhotos(dom) > 0) return false;
  const hasFilledControl = (controls: DomControl[]) =>
    controls.some((control) => {
      const value = (control.value ?? "").trim();
      if (!value) return false;
      if (control.input_type === "file") return value !== "0 files";
      const id = control.data_testid ?? control.id ?? "";
      return (
        DRAFT_CONTROL_IDS.has(id) || id.startsWith("measurement-") || id === ""
      );
    });
  return !hasFilledControl(dom.fields) && !hasFilledControl(dom.buttons);
}
