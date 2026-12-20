import fs from "node:fs";
import type { DomSnapshot } from "./snapshot.js";
import { digest, type Expected } from "./validation.js";
import path from "node:path";
import os from "node:os";
import { randomUUID } from "node:crypto";

// Persist neither the token nor original paths. A restarted bridge changes the
// token file's identity even when the configured secret remains unchanged.
function identity(file: string) {
  const info = fs.lstatSync(file, { bigint: true });
  if (!info.isFile()) throw new Error("Keine reguläre Datei");
  return `${info.dev}:${info.ino}:${info.ctimeNs}`;
}
export function pairing() {
  return identity(
    path.join(os.homedir(), ".local/state/auto-vinted/bridge.token"),
  );
}
// Older scripts do not provide full descriptions or thumbnail witnesses.
export function assertProtocol(reply: { detail?: string }) {
  if (reply.detail !== "DOM ausgelesen (draft-v2)")
    throw new Error(
      "Userscript ab Version 1.2.0 erforderlich. Kein Upload gestartet.",
    );
}
type Snapshot = Pick<DomSnapshot, "url" | "buttons" | "open_options">;
export function photoRefs(dom: Snapshot) {
  if (
    dom.url.split(/[?#]/)[0] !== "https://www.vinted.de/items/new" ||
    dom.buttons.some((b) => b.label === "Seite neu laden") ||
    dom.open_options?.some((o) =>
      o.text?.includes("Sorry, etwas ist schiefgelaufen"),
    )
  )
    throw new Error("Formular nicht verfügbar");
  const refs = dom.buttons
    .filter((b) =>
      /^media-select-grid-delete-button-\d+$/.test(b.data_testid ?? ""),
    )
    .map((b) => b.photo_ref);
  if (
    !refs.length ||
    refs.some((ref) => !ref) ||
    new Set(refs).size !== refs.length
  )
    throw new Error("Fotobeleg fehlt. Aktuelles Userscript erforderlich.");
  return refs.join(":");
}
interface RecordData {
  runId: string;
  pairing: string;
  photos: string[];
  refs: string;
  price?: string;
  expected?: Expected;
}
export class DraftBinding {
  private data?: RecordData;
  private lock?: string;
  dir?: string;
  runId: string = randomUUID();
  get price() {
    return this.data?.price;
  }
  get expected() {
    return this.data?.expected;
  }
  steps(): Record<string, string> {
    if (!this.dir) throw new Error("Keine aktive Sitzung");
    return JSON.parse(
      fs.readFileSync(path.join(this.dir, "steps.json"), "utf8"),
    );
  }
  acceptDescription(dom: DomSnapshot, value: string) {
    this.check(dom);
    if (!this.dir || !this.data?.expected || !value.trim()) return;
    const fields = dom.fields.filter(
      (f) => (f.data_testid || f.id) === "description--input",
    );
    if (
      fields.length !== 1 ||
      fields[0]?.invalid ||
      digest(fields[0]?.value ?? "") !== digest(value)
    )
      return;
    const next = {
      ...this.data,
      expected: { ...this.data.expected, description: digest(value) },
    };
    const temp = path.join(this.dir, randomUUID());
    fs.writeFileSync(temp, JSON.stringify(next), { mode: 0o600, flag: "wx" });
    fs.renameSync(temp, path.join(this.dir, "resume.json"));
    this.data = next;
  }
  confirm(labels: string[]) {
    if (!this.dir || !this.lock || !labels.length) return;
    const steps = this.steps();
    // A verified category or applied attribute disproves the dependency block.
    // Never mark the entire group verified or discard individual field warnings.
    if (
      steps.Attribute === "blocked" &&
      labels.some((label) =>
        ["Kategorie", "Marke", "Größe", "Zustand", "Farbe"].includes(label),
      )
    )
      delete steps.Attribute;
    for (const name of labels) steps[name] = "verified";
    const temp = path.join(this.dir, randomUUID());
    fs.writeFileSync(temp, JSON.stringify(steps), { mode: 0o600, flag: "wx" });
    fs.renameSync(temp, path.join(this.dir, "steps.json"));
  }
  constructor(private readonly root: string) {}
  private directory(name: string) {
    if (!/^draft-[a-zA-Z0-9_-]+$/.test(name))
      throw new Error("Ungültige Entwurfskennung");
    const dir = path.join(fs.realpathSync(this.root), name);
    if (fs.realpathSync(dir) !== dir) throw new Error("Fremdes Verzeichnis");
    return dir;
  }
  private acquire(dir: string) {
    const lock = path.join(dir, "agent.lock");
    // A stale lock after a crash requires human review, never a PID-based takeover.
    try {
      fs.writeFileSync(lock, String(process.pid), { mode: 0o600, flag: "wx" });
    } catch {
      throw new Error("Entwurf bereits aktiv oder gesperrt");
    }
    this.dir = dir;
    this.lock = lock;
  }
  release() {
    if (this.lock) {
      fs.rmSync(this.lock, { force: true });
      this.lock = undefined;
    }
  }
  begin(
    dir: string,
    files: string[],
    dom: Snapshot,
    count: number,
    bridge: string,
    price?: string,
    expected?: Expected,
  ) {
    if (
      this.data ||
      this.directory(path.basename(dir)) !== dir ||
      files.length !== count
    )
      throw new Error("Unerwarteter Entwurf");
    const refs = photoRefs(dom);
    if (refs.split(":").length !== count)
      throw new Error("Fotoanzahl weicht ab");
    const data = {
      runId: this.runId,
      pairing: bridge,
      photos: files.map(identity),
      refs,
      price,
      expected,
    };
    this.acquire(dir);
    fs.writeFileSync(path.join(dir, "resume.json"), JSON.stringify(data), {
      mode: 0o600,
      flag: "wx",
    });
    this.data = data;
  }
  static restore(root: string, name: string, files: string[], bridge: string) {
    const binding = new DraftBinding(root);
    const dir = binding.directory(name);
    const data: RecordData = JSON.parse(
      fs.readFileSync(path.join(dir, "resume.json"), "utf8"),
    );
    if (
      !/^[a-f0-9-]{36}$/.test(data.runId) ||
      data.pairing !== bridge ||
      !files.length ||
      JSON.stringify(files.map(identity)) !== JSON.stringify(data.photos)
    )
      throw new Error("Andere Bridge oder abweichende Fotofreigabe");
    binding.acquire(dir);
    binding.data = data;
    binding.runId = data.runId;
    return binding;
  }
  check(dom: Snapshot) {
    if (!this.lock || photoRefs(dom) !== this.data?.refs)
      throw new Error(
        "Entwurf oder Fotos haben sich geändert. Keine Bearbeitung.",
      );
  }
}
