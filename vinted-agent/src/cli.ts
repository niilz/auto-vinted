#!/usr/bin/env node
import path from "node:path";
import fs from "node:fs";
import readline from "node:readline/promises";
import { fileURLToPath } from "node:url";
import { BACKGROUND_CONTEXT } from "@earendil-works/chord/context";
import type { ModelThinkingLevel } from "@earendil-works/pi-ai";
import {
  AssistantEntry,
  createRegistry,
  Harness,
  MemoryStorage,
} from "@earendil-works/pi-durable";
import { openNodeSqliteStorage } from "@earendil-works/pi-durable/storage/sqlite/node";
import { createOAuthModels } from "./auth.js";
import { Review } from "./review.js";
import { DraftTrace } from "./performance.js";
import { CorrectionBudget, validateForm } from "./validation.js";
import {
  createVintedExtension,
  defaultRunner,
  formatRunOutput,
  type VintedCliRunner,
} from "./vinted-extension.js";
import { DraftBinding, pairing, assertProtocol } from "./resume.js";
import { isEmptyDraftSnapshot, type DomSnapshot } from "./snapshot.js";

interface CliOptions {
  once?: boolean;
  newTab?: boolean;
  dbPath?: string;
  resume?: string;
  provider: string;
  modelId: string;
  thinking: ModelThinkingLevel;
  photos: string[];
  price?: string;
  prompt?: string;
}

export function parseArgs(argv: string[]): CliOptions {
  const opts: CliOptions = {
    provider: process.env.VINTED_AGENT_PROVIDER ?? "openai",
    modelId: process.env.VINTED_AGENT_MODEL ?? "gpt-6.2-sol",
    thinking:
      (process.env.VINTED_AGENT_THINKING as ModelThinkingLevel) ?? "medium",
    photos: [],
  };

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    const nextValue = (
      errorMessage = `Wert fehlt für ${arg}`,
      allowLeadingDash = false,
    ): string => {
      const val = argv[++i];
      if (!val || (!allowLeadingDash && val.startsWith("-"))) {
        throw new Error(errorMessage);
      }
      return val;
    };
    if (arg === "--new-tab") {
      opts.newTab = true;
    } else if (arg === "--once") {
      opts.once = true;
    } else if (arg === "--resume") {
      opts.resume = nextValue("Entwurfskennung fehlt");
    } else if (arg === "--db") {
      opts.dbPath = path.resolve(nextValue());
    } else if (arg === "--provider") {
      opts.provider = nextValue();
    } else if (arg === "--model") {
      opts.modelId = nextValue();
    } else if (arg === "--thinking") {
      opts.thinking = nextValue() as ModelThinkingLevel;
    } else if (arg === "--photo") {
      opts.photos.push(path.resolve(nextValue()));
    } else if (arg === "--price") {
      opts.price = nextValue();
    } else if (arg === "--prompt") {
      opts.prompt = nextValue(`Wert fehlt für ${arg}`, true);
    } else if (arg === "-h" || arg === "--help") {
      console.log(
        `Usage: ./scripts/run-agent.sh [--once [--new-tab]] [--photo PFAD ...] [--price EUR] [--resume draft-ID] [--db PFAD.sqlite] [--provider openai] [--model gpt-6.2-sol] [--thinking medium] [--prompt "..."]`,
      );
      process.exit(0);
    } else {
      throw new Error(`Unbekanntes Argument: ${arg}`);
    }
  }
  if (opts.newTab && !opts.once) throw new Error("--new-tab erfordert --once.");
  if (opts.once && opts.resume)
    throw new Error(
      "--once startet einen neuen Entwurf und ist nicht mit --resume kombinierbar.",
    );
  if (opts.once && !opts.photos.length)
    throw new Error(
      "--once benötigt mindestens ein freigegebenes Foto (--photo).",
    );
  return opts;
}

export function assertOneShotForm(snapshot: DomSnapshot) {
  if (snapshot?.url?.split(/[?#]/)[0] !== "https://www.vinted.de/items/new")
    throw new Error("Kein gekoppeltes Vinted-Entwurfsformular.");
  if (
    snapshot.overlays?.length ||
    snapshot.buttons.some((b) => b.label === "Seite neu laden") ||
    snapshot.open_options?.some((o) =>
      o.text?.includes("Sorry, etwas ist schiefgelaufen"),
    )
  )
    throw new Error("Entwurfsformular nicht bereit. Bitte Firefox prüfen.");
  // Fail before invoking a model. Rust checks the form again at the actual write boundary.
  if (!isEmptyDraftSnapshot(snapshot))
    throw new Error(
      "Entwurfsformular nicht leer. Der vorhandene Entwurf wurde nicht verändert.",
    );
}

export function openOneShotDbPath(tmp: string) {
  // Avoid inheriting the SQLite conversation (and its images) from a previous fixture.
  const root = path.join(tmp, "draft-test-runs");
  fs.mkdirSync(root, { recursive: true, mode: 0o700 });
  const dir = fs.mkdtempSync(path.join(root, "run-"));
  return path.join(dir, "agent.sqlite");
}

type RunStatus = "verified" | "review" | "failed";
export function oneShotResult(dir: string | undefined, status: RunStatus) {
  const draft_id = dir ? path.basename(dir) : null;
  return {
    exitCode: status === "verified" ? 0 : status === "review" ? 2 : 1,
    result: {
      status,
      draft_id,
      performance_path: draft_id
        ? `tmp/drafts/${draft_id}/performance.json`
        : null,
    },
  };
}

function clock(): string {
  return new Date().toTimeString().slice(0, 8);
}

function logStep(message: string): void {
  console.error(`[${clock()}] ${message}`);
}

export async function withNewTab(
  run: VintedCliRunner,
  cwd: string,
  execute: (initial: string) => Promise<void>,
): Promise<void> {
  // Use the same run ID for the entire lease. Even a failed inspection may
  // have reserved a tab. Never fall back to inspecting an arbitrary open tab.
  let completed = false;
  try {
    const initial = formatRunOutput(
      await run(["bridge-exec", "--timeout-secs", "45", "open-tab"], cwd),
    );
    await execute(initial);
    completed = true;
  } finally {
    try {
      formatRunOutput(await run(["bridge-exec", "finish-tab"], cwd));
    } catch (error) {
      logStep(
        "Tab-Freigabe nicht bestätigt. Bridge vor dem nächsten Lauf prüfen.",
      );
      if (completed) throw error;
    }
  }
}

async function main(): Promise<void> {
  // New SQLite transcripts and their sidecars may include private photographs.
  if (process.platform !== "win32") process.umask(0o077);
  const here = path.dirname(fileURLToPath(import.meta.url));
  const repoRoot = path.resolve(here, "..", "..");
  const opts = parseArgs(process.argv.slice(2));
  const models = createOAuthModels();
  const drafts = path.join(repoRoot, "tmp/drafts");
  const bridge = pairing();
  const binding = opts.resume
    ? DraftBinding.restore(drafts, opts.resume, opts.photos, bridge)
    : new DraftBinding(drafts);
  process.once("exit", () => binding.release());
  const trace = new DraftTrace(() => binding.dir);
  const run = trace.wrap(
    defaultRunner(
      path.join(repoRoot, "vinted-draft/target/debug/vinted-draft"),
      logStep,
      undefined,
      binding.runId,
      bridge,
      (line) => trace.diagnostic(line),
    ),
  );
  const cwd = path.join(repoRoot, "vinted-draft");
  const execute = (initial: string) =>
    runAgent(initial, opts, repoRoot, binding, trace, run, models);
  if (opts.newTab) return withNewTab(run, cwd, execute);
  return execute(formatRunOutput(await run(["bridge-exec", "inspect"], cwd)));
}

async function runAgent(
  initialSnapshot: string,
  opts: CliOptions,
  repoRoot: string,
  binding: DraftBinding,
  trace: DraftTrace,
  run: VintedCliRunner,
  models: ReturnType<typeof createOAuthModels>,
): Promise<void> {
  const context = BACKGROUND_CONTEXT;
  const before = JSON.parse(initialSnapshot);
  assertProtocol(before);
  if (opts.once) assertOneShotForm(before.snapshot);
  if (opts.resume) {
    binding.check(before.snapshot);
    opts.price ??= binding.price;
  }
  const review = new Review(opts.price);
  const vintedExt = createVintedExtension({
    review,
    binding,
    runner: run,
    price: opts.price,
    photos: opts.photos,
    repoRoot,
    onProgress: (msg) => logStep(`  ${msg}`),
  });

  const registry = createRegistry();
  registry.install(vintedExt);

  const dbPath =
    opts.dbPath ??
    (opts.once ? openOneShotDbPath(path.join(repoRoot, "tmp")) : undefined);
  const storage = dbPath
    ? await openNodeSqliteStorage(dbPath)
    : new MemoryStorage();
  const harness = await Harness.open(storage, { models, registry }, context);
  const usageBaseline = (await harness.usage(context)).models;

  const root = await harness.root(context, {
    agent: {
      model: { provider: opts.provider, modelId: opts.modelId },
      thinkingLevel: opts.thinking,
      extensions: [vintedExt],
    },
  });

  const rl = opts.once
    ? undefined
    : readline.createInterface({
        input: process.stdin,
        output: process.stdout,
      });

  // Human-readable workflow progress wired to pi-durable's `pi.live` document.
  const toolLabels: Record<string, string> = {
    vinted_read_photo: "👀 Agent schaut Fotos / Koordinatengitter an...",
    vinted_choose_category: "Kategoriepfad prüfen und Jev fortsetzen…",
    vinted_form_field: "Kategorieabhängiges Feld prüfen…",
    vinted_inspect: "🔍 Prüfe Vinted-Formular...",
    vinted_create:
      "⚙️ Starte Vinted-Workflow (Zollstock-Crop, Upload, Kategorie, Materialien, Farben, Paketgröße)...",
    vinted_measure_and_fill: "📏 Berechne & trage Maße deterministisch ein...",
    vinted_update_attributes: "✏️ Ergänze offene Pflichtfelder im Formular...",
  };
  const seenToolStates = new Map<string, string>();
  let lastGenKey = "";
  const watch = await root.watch(context);
  watch.start(async (call) => {
    if (call.kind !== "value") return;
    const live = call.value.docs["pi.live"] as
      | {
          run?: { turns?: number };
          generation?: { attempt?: number };
          tools?: Array<{ callId: string; name: string; status: string }>;
        }
      | undefined;
    if (!live) return;

    if (live.generation) {
      const genKey = `${live.run?.turns ?? 0}:${live.generation.attempt ?? 0}`;
      if (genKey !== lastGenKey) {
        lastGenKey = genKey;
        trace.generation();
        logStep(`🤖 Agent plant nächsten Schritt (${opts.modelId})...`);
      }
    }
    for (const tool of live.tools ?? []) {
      const prev = seenToolStates.get(tool.callId);
      if (prev === tool.status) continue;
      seenToolStates.set(tool.callId, tool.status);
      trace.tool(tool.callId, tool.name, tool.status);
      if (tool.status === "running") {
        logStep(toolLabels[tool.name] ?? "Formular prüfen…");
      }
    }
  });

  const runTurn = async (
    userText: string,
    budget?: CorrectionBudget,
  ): Promise<RunStatus> => {
    let status: RunStatus = "failed";
    lastGenKey = "";
    const sub = await root.submit(
      { type: "input", content: userText },
      context,
    );
    const settled = await sub.wait(context);
    trace.endGeneration();
    if (settled.status === "done" && settled.type === "input") {
      status = "review";
      const answer = await root.commit(
        (tx) => tx.entry(AssistantEntry, settled.answer),
        context,
      );
      const texts = (answer?.model ?? [])
        .flatMap((msg) => (msg.role === "assistant" ? msg.content : []))
        .filter((b) => b.type === "text")
        .map((b) => b.text)
        .join("\n");
      let verdict =
        "⚠️ Kein verifizierter Abschluss. Bitte Formular in Firefox prüfen.";
      if (binding.expected) {
        let open: string[] | undefined;
        try {
          const observed = JSON.parse(
            formatRunOutput(
              await run(
                ["bridge-exec", "inspect"],
                path.join(repoRoot, "vinted-draft"),
              ),
            ),
          );
          binding.check(observed.snapshot);
          open = validateForm(observed, binding.expected, binding.steps());
          if (open.length === 0) status = "verified";
          verdict = open.length
            ? `⚠️ Offen oder nicht bestätigt: ${open.join(", ")}`
            : "Alle geprüften Felder bestätigt. Bitte in Firefox selbst prüfen und ggf. speichern.";
        } catch {
          verdict =
            "⚠️ Abschlussprüfung nicht möglich. Sitzung und Formular manuell prüfen.";
        }
        if (open && budget?.allow(open)) {
          trace.correction(open.length);
          logStep(verdict);
          return runTurn(
            "Prüfe mit vinted_inspect erneut die aktuellen offenen Felder. Bearbeite nur noch lösbare Lücken. Keine bereits bestätigten Felder überschreiben, keine Uploads wiederholen, fehlende Nachweise nicht erfinden. Wenn keine sichere Änderung möglich ist, nenne die fehlenden Angaben.",
            budget,
          );
        }
      }
      console.log(`\n${texts}\n\n[Formularprüfung] ${verdict}`);
      if (review.notice()) console.log(review.notice());
    } else {
      console.error(
        `\n[Agent-Status] ${settled.status} – Formular manuell prüfen.\n`,
      );
    }
    const usage = await harness.usage(context);
    const invocationUsage = trace.finish(usage.models, usageBaseline);
    if (binding.dir)
      logStep("Laufzeiten: events.jsonl und performance.json im Draft-Ordner");
    console.log(`[Usage] ${JSON.stringify(invocationUsage)}`);
    return status;
  };

  try {
    const storageLabel = dbPath ? `SQLite (${dbPath})` : "RAM (ephemeral)";
    console.log(
      `vinted-agent (pi-durable) gestartet · Storage: ${storageLabel} · Modell: ${opts.provider}/${opts.modelId} (thinking=${opts.thinking})`,
    );
    if (rl) console.log("Beenden jederzeit mit 'exit' oder 'quit' am Prompt.");
    if (opts.photos.length > 0 || opts.prompt) {
      const initial = [
        opts.prompt ??
          (opts.resume
            ? "Setze das bestätigte Formular fort. Zuerst inspizieren, nur offene Felder bearbeiten. Kein create oder Foto-Upload."
            : "Bitte erstelle einen Vinted-Entwurf für diese Fotos:"),
        ...opts.photos.map((_, i) => `- photo-${i + 1}`),
        opts.price ? `Wunschpreis: ${opts.price} €` : "",
      ]
        .filter(Boolean)
        .join("\n");
      if (opts.once) {
        let status: RunStatus = "failed";
        try {
          status = await runTurn(initial, new CorrectionBudget());
        } finally {
          const { exitCode, result } = oneShotResult(binding.dir, status);
          process.exitCode = exitCode;
          console.log(
            `[Run] ${JSON.stringify({ ...result, db_path: dbPath })}`,
          );
        }
        return;
      }
      await runTurn(initial, new CorrectionBudget());
    }

    while (rl) {
      const line = (await rl.question("du> ")).trim();
      if (!line || line === "exit" || line === "quit") break;
      await runTurn(line);
    }
  } finally {
    try {
      await watch.stop();
      rl?.close();
      await harness.close(context);
    } finally {
      binding.release();
    }
  }
}

if (
  process.argv[1] &&
  path.resolve(process.argv[1]) === fileURLToPath(import.meta.url)
) {
  main().catch((err) => {
    console.error(err);
    process.exit(1);
  });
}
