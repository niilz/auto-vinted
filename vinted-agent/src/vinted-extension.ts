import { spawn } from "node:child_process";
import { randomUUID } from "node:crypto";
import { DraftBinding, pairing } from "./resume.js";
import fs from "node:fs";
import path from "node:path";
import {
  defineExtension,
  defineTool,
  section,
  type Extension,
} from "@earendil-works/pi-durable";
import { PhotoRegistry } from "./photos.js";
import { Review } from "./review.js";
import { summarizeUsage } from "./usage.js";
import { formCommand } from "./form.js";
import {
  categoryChange,
  recoveryCommand,
  verifiedMaterial,
} from "./recovery.js";
import { expectedText } from "./validation.js";
import {
  countUploadedPhotos,
  isEmptyDraftSnapshot,
  type DomSnapshot,
} from "./snapshot.js";
import { arr, num, obj, opt, str } from "@earendil-works/pi-schema";

export interface CliRunResult {
  exitCode: number;
  stdout: string;
  stderr: string;
}

export type VintedCliRunner = (
  args: readonly string[],
  cwd: string,
) => Promise<CliRunResult>;

export interface VintedExtensionOptions {
  /** Repository root containing `vinted-draft/` and `.agents/skills/`. */
  repoRoot: string;
  photos?: readonly string[];
  price?: string;
  binding?: DraftBinding;
  review?: Review;
  /** Trusted parent of Rust-created draft directories (defaults to `<repoRoot>/tmp/drafts`). */
  workDir?: string;
  /** Path to compiled `vinted-draft` binary (defaults to `<repoRoot>/vinted-draft/target/debug/vinted-draft`). */
  binaryPath?: string;
  /** Optional custom CLI runner for deterministic offline tests. */
  runner?: VintedCliRunner;
  /** Optional live progress callback for compact `vinted-draft` bridge/Jev events. */
  onProgress?: (message: string) => void;
}

export function formatStderrProgress(line: string): string | undefined {
  const trimmed = line.trim();
  if (!trimmed) return undefined;
  if (trimmed.startsWith("workflow:")) {
    return trimmed.slice("workflow:".length).trim();
  }
  if (!trimmed.startsWith("{")) return;
  try {
    const event = JSON.parse(trimmed);
    if (!Number.isSafeInteger(event.command_id)) return;
    if (event.event === "bridge.timeout")
      return `⚠️ #${event.command_id} Firefox: Zeitlimit überschritten`;
    if (event.event !== "bridge.completed") return;
    const label = new Map([
      ["price", "Preis"],
      ["description", "Beschreibung"],
      ["title", "Titel"],
    ]).get(event.field);
    if (event.ok === false)
      return `⚠️ #${event.command_id} ${label ?? "Formularaktion"}: nicht bestätigt`;
    if (label && event.ok === true)
      return `✅ #${event.command_id} ${label}: bestätigt`;
  } catch {
    /* Unstructured process output is not suitable for the user interface. */
  }
  return undefined;
}

export function childEnvironment(
  parent: NodeJS.ProcessEnv,
  provider: boolean,
): NodeJS.ProcessEnv {
  const keys = ["HOME", "LANG", "SSL_CERT_FILE", "SSL_CERT_DIR"];
  if (provider) keys.push("TYPESAFE_API_KEY", "JEV_API_KEY");
  return Object.fromEntries(
    keys.filter((k) => parent[k] !== undefined).map((k) => [k, parent[k]]),
  );
}

export function defaultRunner(
  binaryPath: string,
  onProgress?: (message: string) => void,
  limits = { timeout: 300_000, maxBytes: 8 * 1024 * 1024 },
  runId: string = randomUUID(),
  expectedPairing?: string,
  diagnostic?: (line: string) => void,
): VintedCliRunner {
  let pairedFile = expectedPairing;
  return (args, cwd) =>
    new Promise((resolve, reject) => {
      // A restarted bridge represents a different tab, even if its port is unchanged.
      if (args[0] === "create" || args[0] === "bridge-exec") {
        const current = pairing();
        pairedFile ??= current;
        if (pairedFile !== current)
          throw new Error("Bridge gewechselt. Agent neu starten.");
      }
      const child = spawn(binaryPath, [...args], {
        cwd,
        env: {
          ...childEnvironment(process.env, args[0] === "create"),
          VINTED_RUN_ID: runId,
        },
        stdio: ["ignore", "pipe", "pipe"],
      });
      const stop = (reason: string) => {
        child.kill("SIGKILL");
        reject(new Error(reason));
      };
      const timer = setTimeout(
        () => stop("Zeitlimit überschritten. Formular bitte manuell prüfen."),
        limits.timeout,
      );
      let remaining = limits.maxBytes;
      function accept(chunk: string) {
        remaining -= Buffer.byteLength(chunk);
        if (remaining < 0) {
          stop("Ausgabe zu groß");
          return false;
        }
        return true;
      }
      let stdout = "";
      let stderr = "";
      let stderrBuf = "";
      child.stdout.setEncoding("utf8").on("data", (chunk: string) => {
        if (accept(chunk)) stdout += chunk;
      });
      child.stderr.setEncoding("utf8").on("data", (text: string) => {
        if (!accept(text)) return;
        stderr += text;
        if (onProgress || diagnostic) {
          stderrBuf += text;
          const lines = stderrBuf.split("\n");
          stderrBuf = lines.pop() ?? "";
          for (const line of lines) {
            diagnostic?.(line);
            const msg = formatStderrProgress(line);
            if (msg) onProgress?.(msg);
          }
        }
      });
      child.on("error", () => {
        clearTimeout(timer);
        reject(new Error("Rust-CLI konnte nicht gestartet werden"));
      });
      child.on("close", (code) => {
        clearTimeout(timer);
        if (stderrBuf) {
          diagnostic?.(stderrBuf);
          const msg = formatStderrProgress(stderrBuf);
          if (msg) onProgress?.(msg);
        }
        const summary = summarizeUsage(stderr, process.env);
        if (summary) onProgress?.(summary);
        resolve({ exitCode: code ?? 1, stdout, stderr });
      });
    });
}

function readSkillIfPresent(repoRoot: string, relPath: string): string {
  const full = path.join(repoRoot, relPath);
  if (!fs.existsSync(full)) return "";
  return fs.readFileSync(full, "utf8").trim();
}

export function formatRunOutput(res: CliRunResult): string {
  if (res.exitCode !== 0) {
    // Do not feed arbitrary provider responses, paths or browser output to the model.
    const reason = res.stderr.includes("nicht leer")
      ? "Formular nicht leer"
      : res.stderr.includes("Bridge-Schlüssel")
        ? "Bitte Bridge starten und koppeln"
        : res.stderr.includes("API_KEY fehlt")
          ? "Jev-Zugang fehlt"
          : "Formular und Verbindung prüfen";
    throw new Error(
      `vinted-draft (Exit ${res.exitCode}): ${reason}. Nicht automatisch wiederholen.`,
    );
  }
  return res.stdout.trim() || '{"ok":true}';
}

type PendingMeasurement = { overview: string; analysis: string; dir: string };

type DraftState =
  | { kind: "idle" }
  | { kind: "creating" }
  | { kind: "partial" }
  | { kind: "editable" }
  | { kind: "awaiting_measurements"; measurement: PendingMeasurement };

function isEditableState(state: DraftState): boolean {
  return (
    state.kind === "partial" ||
    state.kind === "editable" ||
    state.kind === "awaiting_measurements"
  );
}

function listDraftDirs(root: string): Set<string> {
  if (!fs.existsSync(root)) return new Set();
  return new Set(
    fs.readdirSync(root).filter((name) => name.startsWith("draft-")),
  );
}

/**
 * Durable `pi-durable` extension exposing typed tools around the pure-Rust
 * `vinted-draft` CLI and loading the repository's Vinted skills into the
 * agent's system prompt. Publishing (`Hochladen`) is never exposed.
 */
export function createVintedExtension(
  options: VintedExtensionOptions,
): Extension {
  const repoRoot = path.resolve(options.repoRoot);
  const vintedDraftDir = path.join(repoRoot, "vinted-draft");
  const drafts = path.resolve(
    options.workDir ?? path.join(repoRoot, "tmp", "drafts"),
  );
  const binaryPath =
    options.binaryPath ??
    path.join(vintedDraftDir, "target", "debug", "vinted-draft");
  const { binding } = options;
  const runner =
    options.runner ??
    defaultRunner(binaryPath, options.onProgress, undefined, binding?.runId);
  const inspect = async (): Promise<DomSnapshot> =>
    JSON.parse(
      formatRunOutput(await runner(["bridge-exec", "inspect"], vintedDraftDir)),
    ).snapshot;
  const run: VintedCliRunner = async (args, cwd) => {
    if (binding?.dir && args[0] === "bridge-exec" && args[1] !== "inspect")
      binding.check(await inspect());
    return runner(args, cwd);
  };

  const skillDraft = readSkillIfPresent(
    repoRoot,
    ".agents/skills/vinted-draft/SKILL.md",
  );
  const skillDesc = readSkillIfPresent(
    repoRoot,
    ".agents/skills/vinted-beschreibungen/SKILL.md",
  );

  const photos = new PhotoRegistry(options.photos ?? []);
  const review = options.review ?? new Review();
  const confirmed = opt(
    arr(str(), {
      description:
        "Only list keys explicitly supplied by the user or clearly legible on a label, never guesses.",
    }),
  );
  let state: DraftState = binding?.dir
    ? { kind: "editable" }
    : { kind: "idle" };
  const restoredGrids: string[] = [];
  if (
    binding?.dir &&
    JSON.parse(
      fs.readFileSync(path.join(binding.dir, "state.json"), "utf8"),
    ) === "awaiting_measurements"
  ) {
    const dir = binding.dir;
    const folder = path.join(dir, "measurement");
    if (fs.realpathSync(folder) !== folder)
      throw new Error("Fremdes Messverzeichnis");
    for (const name of fs.readdirSync(folder).sort()) {
      if (/^grid-(garment|ruler-(left|right|top|bottom))\.png$/.test(name))
        restoredGrids.push(`${photos.grid(path.join(folder, name))}: ${name}`);
    }
    state = {
      kind: "awaiting_measurements",
      measurement: {
        overview: photos.original("photo-1"),
        analysis: path.join(dir, "analysis.json"),
        dir,
      },
    };
  }
  // Later choices can reveal measurements after the initial Rust workflow.
  // Reuse the original analysis. Neither an inspection nor a resume uploads a photo.
  let rendering: Promise<void> | undefined;
  async function prepareLateGrids(dir: string) {
    const folder = path.join(dir, "measurement");
    if (!fs.existsSync(folder)) fs.mkdirSync(folder, { mode: 0o700 });
    if (fs.realpathSync(folder) !== folder)
      throw new Error("Fremdes Messverzeichnis");
    const analysis = path.join(dir, "analysis.json");
    const overview = photos.original("photo-1");
    if (!fs.lstatSync(analysis).isFile()) throw new Error("Fremde Analyse");
    const result = await run(
      ["grid", overview, analysis, "--out-dir", folder],
      vintedDraftDir,
    );
    const grids: { path: string }[] = JSON.parse(formatRunOutput(result));
    const names = grids.map((grid) => {
      const file = path.resolve(vintedDraftDir, grid.path);
      const name = path.basename(file);
      if (
        path.dirname(file) !== folder ||
        !/^grid-(garment|ruler-(left|right|top|bottom))\.png$/.test(name)
      )
        throw new Error("Fremdes Messgitter");
      return name;
    });
    if (!names.includes("grid-garment.png"))
      throw new Error("Messgitter fehlt");
    photos.resetGrids();
    restoredGrids.length = 0;
    for (const name of names)
      restoredGrids.push(`${photos.grid(path.join(folder, name))}: ${name}`);
    const checkpoint = path.join(dir, randomUUID());
    fs.writeFileSync(checkpoint, JSON.stringify("awaiting_measurements"), {
      mode: 0o600,
      flag: "wx",
    });
    fs.renameSync(checkpoint, path.join(dir, "state.json"));
    state = {
      kind: "awaiting_measurements",
      measurement: { dir, analysis, overview },
    };
  }
  function requireCurrentDraft() {
    if (!isEditableState(state))
      throw new Error("Kein von diesem Agenten vorbereitetes Formular");
  }
  const readPhoto = defineTool({
    name: "vinted_read_photo",
    description: "View a granted photo or grid by ID (photo-1, grid-1, ...).",
    parameters: obj({ id: str() }),
    replay: "safe",
    execute: async ({ id }) => {
      options.onProgress?.(`  Bild/Gitter gelesen: ${id}`);
      const image = await photos.read(id, binaryPath);
      return {
        output: [
          {
            type: "image" as const,
            data: image.data,
            mimeType: image.mimeType,
          },
          {
            type: "text" as const,
            text: JSON.stringify({ id, resized: image.resized }),
          },
        ],
      };
    },
  });
  const vintedInspect = defineTool({
    name: "vinted_inspect",
    description:
      "Inspect the live Vinted /items/new DOM via the local Firefox bridge (read-only).",
    parameters: obj({
      note: opt(
        str({ description: "Short diagnostic note for the snapshot." }),
      ),
    }),
    replay: "safe",
    execute: async (args, api) => {
      const cliArgs = ["bridge-exec", "inspect"];
      if (args.note) cliArgs.push(args.note);
      const res = await run(cliArgs, vintedDraftDir);
      const observation = JSON.parse(formatRunOutput(res));
      if (binding?.dir && isEditableState(state)) {
        binding.check(observation.snapshot);
        if (
          state.kind !== "awaiting_measurements" &&
          observation.open_fields?.some((field: { target: string }) =>
            /^measurement-.+--input$/.test(field.target),
          )
        ) {
          rendering ??= prepareLateGrids(binding.dir).finally(() => {
            rendering = undefined;
          });
          await rendering;
        }
        if (state.kind === "awaiting_measurements" && restoredGrids.length)
          observation.pending_grids = restoredGrids;
      }
      api.output(JSON.stringify(observation));
      return {};
    },
  });

  type Route = { id: string; label: string; is_leaf: boolean }[];
  let candidates: Route[] = [];
  let continueCategory:
    | ((label: string, route?: Route) => Promise<Record<string, any>>)
    | undefined;
  const chooseCategory = defineTool({
    name: "vinted_choose_category",
    description:
      "Select one unambiguous numbered category_candidates path from vinted_create. Verifies the live path and resumes Jev materials, attributes and measurement grids without another upload.",
    parameters: obj({
      candidate: num({
        description: "1-based candidate number from category_candidates",
      }),
    }),
    execute: async ({ candidate }, api) => {
      requireCurrentDraft();
      const route = candidates[candidate - 1];
      const leaf = route?.at(-1);
      if (
        !Number.isInteger(candidate) ||
        !route ||
        !leaf?.is_leaf ||
        !continueCategory ||
        !binding?.dir
      )
        throw new Error("Kein offener Kategoriepfad");
      const resume = continueCategory;
      continueCategory = undefined;
      // Rust checks the run and thumbnail witnesses immediately before navigating.
      // Restore the choice only when no leaf click could have been attempted.
      const result = await resume(leaf.label, route).catch((error) => {
        if (
          binding.dir &&
          !fs.existsSync(path.join(binding.dir, "category.claim"))
        )
          continueCategory = resume;
        throw error;
      });
      api.output(
        JSON.stringify({
          ...result,
          field_sources: Object.fromEntries(review.sources),
        }),
      );
      return {};
    },
  });
  const vintedField = defineTool({
    name: "vinted_form_field",
    description:
      "Fill a live category-specific field by exact data_testid, id or handle and value. For a native select, use the exact option label as value. Omit value to open a dropdown or choose a visible option by ID or handle. Inspect the returned snapshot for new options.",
    parameters: obj({ target: str(), value: opt(str()) }),
    execute: async ({ target, value }, api) => {
      requireCurrentDraft();
      options.onProgress?.(
        `  Feld: ${target} (${value !== undefined ? "Wert setzen" : "öffnen/auswählen"})`,
      );
      const { snapshot } = JSON.parse(
        formatRunOutput(await run(["bridge-exec", "inspect"], vintedDraftDir)),
      );
      const field = snapshot.fields.find(
        (f: { handle?: string; id?: string; data_testid?: string }) =>
          [f.id, f.data_testid, f.handle].includes(target),
      );
      const fixed =
        options.price &&
        [target, field?.data_testid, field?.id].includes("price-input--input");
      if (binding?.dir) binding.check(snapshot);
      const command = formCommand(
        snapshot,
        fixed ? "price-input--input" : target,
        fixed ? options.price : value,
      );
      // The snapshot used to resolve the target also proves binding immediately before the action.
      const output = formatRunOutput(await runner(command, vintedDraftDir));
      if (binding?.dir) {
        const after: DomSnapshot | undefined = JSON.parse(output).snapshot;
        if (after) {
          binding.check(after);
          if (
            value !== undefined &&
            [target, field?.data_testid, field?.id].includes(
              "description--input",
            )
          )
            binding.acceptDescription(after, value);
          if (verifiedMaterial(snapshot, after, target))
            binding.confirm(["Material"]);
          const label = categoryChange(snapshot, after, target);
          if (label && continueCategory) {
            const resume = continueCategory;
            continueCategory = undefined;
            options.onProgress?.(
              "Kategorie gewählt – Jev setzt den Workflow fort",
            );
            const report = await resume(label).catch(async (error) => {
              // Unlike a candidate selection, this click was already observed. The
              // downstream workflow may fail before persisting its category step.
              const current = await inspect();
              binding.check(current);
              if (categoryChange(snapshot, current, target) === label)
                binding.confirm(["Kategorie"]);
              throw error;
            });
            api.output(
              JSON.stringify({
                ...report,
                field_sources: Object.fromEntries(review.sources),
              }),
            );
            return {};
          }
          if (label) binding.confirm(["Kategorie"]);
        }
      }
      api.output(output);
      return {};
    },
  });
  const vintedCreate = defineTool({
    name: "vinted_create",
    description:
      "Run the pure-Rust `vinted-draft create` workflow (auto-crop ruler, upload photos, fill title/description/price, Jev category/materials/labels/condition/colors, and export pure-Rust coordinate-grid PNGs in `pending_measurements`). Never publishes.",
    parameters: obj({
      photos: arr(str(), {
        description:
          "Ordered list of granted photo IDs (overview photo with folding ruler first, followed by label photos).",
      }),
      title: str({ description: "German Vinted listing title." }),
      description: str({
        description:
          "German Vinted listing description following vinted-beschreibungen SKILL.md.",
      }),
      price: str({ description: "Listing price in EUR (e.g. '18')." }),
      root_category: opt(
        str({ description: "Fixed level-0 category (defaults to 'Herren')." }),
      ),
      brand: opt(str()),
      size: opt(str()),
      condition: opt(str()),
      package_size: opt(str()),
      confirmed,
    }),
    execute: async (args, api) => {
      const cliArgs = ["create"];
      if (
        !args.photos.length ||
        new Set(args.photos).size !== args.photos.length
      )
        throw new Error("Eindeutige Foto-IDs erforderlich");
      const files = args.photos.map((id) => photos.original(id));
      if (binding && args.photos[0] !== "photo-1")
        throw new Error("Übersicht photo-1 muss zuerst kommen.");
      for (const photo of files) cliArgs.push("--photo", photo);
      // A child may fail after partially mutating the page. Never retry create automatically.
      if (state.kind !== "idle")
        throw new Error("Entwurf bereits gestartet. Bitte in Firefox prüfen.");
      const draftsBefore = listDraftDirs(drafts);
      state = { kind: "creating" };
      photos.resetGrids();
      cliArgs.push("--root", args.root_category ?? "Herren");
      cliArgs.push("--title", args.title);
      cliArgs.push("--description", args.description);
      const price = options.price ?? args.price;
      cliArgs.push("--price", price);
      if (args.brand) cliArgs.push("--brand", args.brand);
      if (args.size) cliArgs.push("--size", args.size);
      if (args.condition) cliArgs.push("--condition", args.condition);
      if (args.package_size) cliArgs.push("--package-size", args.package_size);
      let report: Record<string, any>;
      try {
        report = JSON.parse(
          formatRunOutput(await run(cliArgs, vintedDraftDir)),
        );
      } catch (err) {
        // Distinguish preflight failures (form untouched -> retryable) from
        // partial mutations (unlock live repair tools without allowing re-upload).
        try {
          const dom = await inspect();
          if (isEmptyDraftSnapshot(dom)) {
            state = { kind: "idle" };
          } else {
            state = { kind: "partial" };
            if (binding && !binding.dir) {
              const created = [...listDraftDirs(drafts)].filter(
                (name) => !draftsBefore.has(name),
              );
              const photoCount = countUploadedPhotos(dom);
              const createdDir = created[0];
              if (created.length === 1 && createdDir && photoCount > 0) {
                try {
                  binding.begin(
                    path.join(drafts, createdDir),
                    files,
                    dom,
                    photoCount,
                    pairing(),
                    options.price,
                    expectedText({ ...args, price }),
                  );
                  options.onProgress?.(
                    `Teilsitzung: ${createdDir} – live reparierbar oder mit --resume fortsetzbar`,
                  );
                } catch {
                  // Do not mask the original create error if resume metadata is incomplete.
                }
              }
            }
          }
        } catch {
          state = { kind: "partial" };
        }
        throw err;
      }
      if (binding) {
        binding.begin(
          report.session_dir,
          files,
          await inspect(),
          report.photos_uploaded,
          pairing(),
          options.price,
          expectedText({ ...args, price }),
        );
        options.onProgress?.(
          `Sitzung: ${path.basename(report.session_dir)} – mit --resume und denselben Fotos fortsetzbar`,
        );
      }
      if (
        binding?.dir &&
        report.steps?.Kategorie === "needs_review" &&
        report.steps?.Material === "blocked"
      ) {
        const dir = binding.dir;
        candidates = report.category_candidates ?? [];
        report.category_candidates = candidates.map((route, i) => ({
          candidate: i + 1,
          path: route.map((o) => o.label),
        }));
        continueCategory = async (label, route) => {
          const command = recoveryCommand(dir, label, files, args);
          if (route) command.push("--category-route", JSON.stringify(route));
          const result = JSON.parse(
            formatRunOutput(await run(command, vintedDraftDir)),
          );
          if (result.session_dir !== dir || result.photos_uploaded !== 0)
            throw new Error("Unerwartete Fortsetzung");
          binding.check(await inspect());
          registerMeasurement(result, files);
          review.record(args, result);
          return result;
        };
      }
      registerMeasurement(report, files);
      review.record({ ...args, price }, report);
      api.output(
        JSON.stringify({
          ...report,
          field_sources: Object.fromEntries(review.sources),
        }),
      );
      return {};
    },
  });

  function registerMeasurement(report: Record<string, any>, files: string[]) {
    const measurement = report.pending_measurements;
    if (measurement) {
      const dir = fs.realpathSync(report.session_dir);
      if (
        path.dirname(dir) !== fs.realpathSync(drafts) ||
        !path.basename(dir).startsWith("draft-")
      )
        throw new Error("Unbekannte Sitzung");
      const analysis = path.resolve(vintedDraftDir, measurement.analysis_path);
      if (analysis !== path.join(dir, "analysis.json"))
        throw new Error("Fremde Analyse");
      delete measurement.overview_photo;
      delete measurement.analysis_path;
      for (const grid of measurement.grid_images) {
        const file = path.resolve(vintedDraftDir, grid.path);
        if (
          path.dirname(file) !== path.join(dir, "measurement") ||
          !/^grid-(garment|ruler-(left|right|top|bottom))\.png$/.test(
            path.basename(file),
          )
        )
          throw new Error("Fremdes Messgitter");
        grid.id = photos.grid(file);
        delete grid.path;
      }
      const overview = files[0];
      if (!overview) throw new Error("Übersichtsfoto fehlt");
      state = {
        kind: "awaiting_measurements",
        measurement: { overview, analysis, dir },
      };
    } else {
      state = { kind: "editable" };
    }
  }

  const vintedMeasureAndFill = defineTool({
    name: "vinted_measure_and_fill",
    description:
      "Convert original-photo pixel coordinates read from the Rust coordinate-grid PNGs (`ruler_marks` + `spans`) deterministically into cm via `vinted-draft measure`, render a verification overlay PNG, and enter all verified measurements into Vinted.",
    parameters: obj({
      ruler_marks: arr(
        obj({
          cm: num(),
          at: arr(num()),
        }),
        {
          description:
            "Exactly two labeled ruler ticks `[x, y]` in original pixels.",
        },
      ),
      spans: arr(
        obj({
          label: str(),
          from: arr(num()),
          to: arr(num()),
        }),
        {
          description:
            "Named start/end pixel pairs matching `required_fields`.",
        },
      ),
    }),
    execute: async (args, api) => {
      if (state.kind !== "awaiting_measurements")
        throw new Error("Keine offene Messung");
      const { measurement } = state;
      const workDir = fs.mkdtempSync(path.join(measurement.dir, "reading-"));
      fs.chmodSync(workDir, 0o700);
      const inputPath = path.join(workDir, "input.json");
      const reportPath = path.join(workDir, "report.json");
      const overlayPath = path.join(workDir, "overlay.png");

      const payload = {
        ruler_marks: args.ruler_marks.map((m) => ({
          cm: m.cm,
          at: m.at,
          space: "pixels",
        })),
        spans: args.spans.map((s) => ({
          label: s.label,
          from: s.from,
          to: s.to,
          space: "pixels",
        })),
      };
      fs.writeFileSync(inputPath, JSON.stringify(payload, null, 2), {
        encoding: "utf8",
        mode: 0o600,
      });

      const measRes = await run(
        [
          "measure",
          measurement.overview,
          measurement.analysis,
          "--input",
          inputPath,
          "--overlay",
          overlayPath,
        ],
        vintedDraftDir,
      );
      const measStdout = formatRunOutput(measRes);
      fs.writeFileSync(reportPath, measStdout, {
        encoding: "utf8",
        mode: 0o600,
      });

      const fillRes = await run(
        ["bridge-exec", "auto-measurements", "--report", reportPath],
        vintedDraftDir,
      );
      const applied = JSON.parse(formatRunOutput(fillRes));
      if (applied.missing?.length === 0 && applied.filled?.length) {
        const checkpoint = path.join(workDir, "state.json");
        fs.writeFileSync(checkpoint, JSON.stringify("awaiting_review"), {
          mode: 0o600,
          flag: "wx",
        });
        fs.renameSync(checkpoint, path.join(measurement.dir, "state.json"));
        binding?.confirm(["Maße"]);
        review.sources.set("Maße", "measured");
        state = { kind: "editable" };
      }

      options.onProgress?.(`Kontrollbild gespeichert: ${overlayPath}`);
      api.output(
        JSON.stringify(
          {
            overlay_saved: true,
            measure_report: JSON.parse(measStdout),
            applied,
          },
          null,
          2,
        ),
      );
      return {};
    },
  });

  const vintedUpdateAttributes = defineTool({
    name: "vinted_update_attributes",
    description:
      "Apply follow-up attribute values provided by the user (brand, size, condition or package size) without restarting the workflow. Never publishes.",
    parameters: obj({
      brand: opt(str()),
      size: opt(str()),
      condition: opt(str()),
      package_size: opt(str()),
      confirmed,
    }),
    execute: async (args, api) => {
      requireCurrentDraft();
      const requested = [
        args.brand && "Marke",
        args.size && "Größe",
        args.condition && "Zustand",
        args.package_size && "Paketgröße",
      ].filter(Boolean);
      if (requested.length)
        options.onProgress?.(`  Attribute: ${requested.join(", ")}`);
      const results: Record<string, unknown> = {};
      if (args.brand || args.size || args.condition) {
        const cliArgs = ["bridge-exec", "auto-attributes"];
        if (args.brand) cliArgs.push("--brand", args.brand);
        if (args.size) cliArgs.push("--size", args.size);
        if (args.condition) cliArgs.push("--condition", args.condition);
        results.attributes = JSON.parse(
          formatRunOutput(await run(cliArgs, vintedDraftDir)),
        );
      }
      // Confirm applied fields before a separate package command can fail.
      const applied = results.attributes as
        { brand?: string; size?: string; condition?: string } | undefined;
      binding?.confirm([
        ...(applied?.brand ? ["Marke"] : []),
        ...(applied?.size ? ["Größe"] : []),
        ...(applied?.condition ? ["Zustand"] : []),
      ]);
      review.record(args, results);
      if (args.package_size) {
        const report = JSON.parse(
          formatRunOutput(
            await run(
              ["bridge-exec", "package-size", args.package_size],
              vintedDraftDir,
            ),
          ),
        );
        results.package_size = report.package_size;
        if (report.package_size_error === "unavailable") {
          results.package_size_error =
            "Diese Paketgröße ist im aktuellen Formular nicht verfügbar.";
          results.available_package_sizes = report.available_package_sizes;
        } else if (
          typeof report.package_size === "string" &&
          report.package_size
        ) {
          binding?.confirm(["Paketgröße"]);
          review.record(args, { package_size: report.package_size });
        }
      }
      api.output(
        JSON.stringify(
          { ...results, field_sources: Object.fromEntries(review.sources) },
          null,
          2,
        ),
      );
      return {};
    },
  });

  const systemParts = [
    "Du bist der Vinted-Entwurf-Agent auf Basis von `vinted-draft` (Rust) und `pi-durable`. Antworte knapp und klar auf Deutsch. Veröffentliche niemals automatisch; nur der Mensch speichert.",
    "Vorrangregel: Für Workflow, erlaubte Schätzungen (Größe/Zustand/Farbe/Paketgröße mit `(geschätzt – bitte prüfen)`; Marke und Material nie erfinden; `confirmed` nur bei Nutzerangaben oder lesbaren Etiketten) und knappen Abschlussbericht gelten die Regeln aus `vinted-draft`. Der Skill `vinted-beschreibungen` dient ausschließlich als Stil- und Strukturleitfaden für Titel und Beschreibung (ohne getrennte Kopierausgabe im Abschlussbericht).",
    "Die abschließende Formularprüfung übernimmt der Host – behaupte keine Vollständigkeit und gib keine Dateipfade an.",
    skillDraft,
    skillDesc,
    binding?.dir
      ? "Fortsetzung ohne create. Aktuelle Gitter: " + restoredGrids.join(", ")
      : "",
  ].filter(Boolean);

  return defineExtension({
    name: "vinted-draft",
    sections: [
      section("vinted-workflow", () => systemParts.join("\n\n---\n\n")),
    ],
    tools: [
      readPhoto,
      vintedInspect,
      vintedField,
      chooseCategory,
      vintedCreate,
      vintedMeasureAndFill,
      vintedUpdateAttributes,
    ],
  });
}
