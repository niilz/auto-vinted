interface Control {
  id?: string;
  handle?: string;
  options?: string[];
  data_testid?: string;
  name?: string;
  role?: string;
  input_type?: string;
  tag?: string;
}
interface Snapshot {
  fields: Control[];
  open_options: Control[];
  buttons: Control[];
}

// The IDs are not fixed when a category changes. Never translate model-supplied
// text into a fuzzy page-wide click. Firefox independently validates the element.
export function formCommand(
  dom: Snapshot,
  target: string,
  value?: string,
): string[] {
  const matches = (el: Control) =>
    el.data_testid === target || el.id === target || el.handle === target;
  if (
    !/^[a-zA-Z0-9_:-]{1,160}$/.test(target) ||
    target.startsWith("upload-form-")
  )
    throw new Error("Unzulässiges Feld");
  const field = dom.fields.find(matches);
  if (value !== undefined) {
    if (field?.tag === "select" && !field.options?.includes(value))
      throw new Error("Unbekannte Auswahl");
    if (
      field &&
      !["password", "hidden", "submit", "button", "file"].includes(
        field.input_type ?? "",
      )
    )
      return ["bridge-exec", "text", target, value];
  } else if (
    dom.open_options.some(matches) ||
    (field &&
      ["checkbox", "radio", "combobox"].includes(
        field.role ?? field.input_type ?? "",
      )) ||
    ((field || dom.buttons.some(matches)) &&
      /(-input|-package-size--cell)$/.test(target))
  )
    return ["bridge-exec", "click", target, "--exact"];
  throw new Error("Feld oder Option nicht mehr sichtbar");
}
