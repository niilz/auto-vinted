interface Control {
  id?: string;
  handle?: string;
  options?: string[];
  data_testid?: string;
  name?: string;
  role?: string;
  input_type?: string;
  tag?: string;
  disabled?: boolean;
  readonly?: boolean;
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
  const fields = dom.fields.filter(matches);
  const field = fields[0];
  if (
    fields.length > 1 ||
    field?.disabled ||
    [target, field?.data_testid, field?.id].some((key) =>
      key?.startsWith("measurement-"),
    )
  )
    throw new Error(
      "Feld nicht eindeutig, deaktiviert oder nur für Maßberechnung",
    );
  if (value !== undefined) {
    if (field?.readonly) throw new Error("Feld ist schreibgeschützt");
    if (
      field?.tag === "select" &&
      field.options?.filter((option) => option === value).length !== 1
    )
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
