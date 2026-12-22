import { spawn, type ChildProcess } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import {
  BACKGROUND_CONTEXT,
  type Context,
} from "@earendil-works/chord/context";
import type { WatchCall, WatchHandle } from "@earendil-works/chord/watch";
import type { ModelThinkingLevel } from "@earendil-works/pi-ai";
import {
  AssistantEntry,
  type ConversationView,
  type ConversationWindow,
  createRegistry,
  defineDoc,
  type DocumentWatch,
  Harness,
  MemoryStorage,
} from "@earendil-works/pi-durable";
import { openNodeSqliteStorage } from "@earendil-works/pi-durable/storage/sqlite/node";
import { createOAuthModels } from "./auth.js";

type ModelsInstance = ReturnType<typeof createOAuthModels>;
import { DraftTrace } from "./performance.js";
import { assertProtocol, DraftBinding, pairing } from "./resume.js";
import { Review } from "./review.js";
import { isEmptyDraftSnapshot, type DomSnapshot } from "./snapshot.js";
import { summarizeUsage } from "./usage.js";
import { CorrectionBudget, validateForm } from "./validation.js";
import {
  childEnvironment,
  createVintedExtension,
  formatRunOutput,
  formatStderrProgress,
  type VintedCliRunner,
} from "./vinted-extension.js";

// ==============================================================================
// Durable UI Document Contract (`pi-durable`)
// ==============================================================================

// All domain state specific to the Vinted listing workflow is stored in a typed
// `pi-durable` session document alongside the conversation transcript. Any
// frontend subscriber (SSE web client, reconnect after F5, or test harness) can
// observe a single consistent state machine via `watchUiState()`.
export type DraftRunStatus =
  "idle" | "running" | "correcting" | "verified" | "review" | "failed";

export type ProgressLine = {
  at: string;
  text: string;
};

export type DraftUiState = {
  status: DraftRunStatus;
  draftId: string | null;
  price: string | null;
  notes: string | null;
  photoCount: number;
  verdict: string | null;
  openFields: string[];
  reviewNotice: string | null;
  sources: Record<string, string>;
  steps: Record<string, string>;
  hasOverlay: boolean;
  activeLabel: string | null;
  lastAnswer: string | null;
  usage: {
    tokens: number;
    costUsd: number;
  };
  error: string | null;
  progressLog: ProgressLine[];
};

const MAX_PROGRESS_LINES = 80;

export const DraftUiDoc = defineDoc<DraftUiState>({
  kind: "vinted.ui",
  version: 1,
  scope: "session",
  initial: () => ({
    status: "idle",
    draftId: null,
    price: null,
    notes: null,
    photoCount: 0,
    verdict: null,
    openFields: [],
    reviewNotice: null,
    sources: {},
    steps: {},
    hasOverlay: false,
    activeLabel: null,
    lastAnswer: null,
    usage: { tokens: 0, costUsd: 0 },
    error: null,
    progressLog: [],
  }),
  checkpointWhen: () => false,
});

// ==============================================================================
// Bridge URL Injection & Form Preflight Helpers
// ==============================================================================

// In Single-Port mode (`:4720`), the Node UI gateway owns port 4720 while the
// supervised Rust bridge listens on an ephemeral internal loopback port. Only
// `bridge-exec` and `create` accept `--url`; offline image subcommands (`grid`,
// `measure`, `preview`, `crop`) do not take connection flags.
export function withBridgeUrl(
  runner: VintedCliRunner,
  bridgeUrl?: string,
): VintedCliRunner {
  if (!bridgeUrl) return runner;
  return (args, cwd) => {
    if (
      (args[0] === "bridge-exec" || args[0] === "create") &&
      !args.includes("--url")
    ) {
      return runner([args[0], "--url", bridgeUrl, ...args.slice(1)], cwd);
    }
    return runner(args, cwd);
  };
}

// Fail fast before spending model tokens if Firefox is not on an empty, paired
// Vinted draft form. Rust repeats this check at the actual write boundary.
export function assertReadyEmptyForm(snapshot: DomSnapshot): void {
  if (snapshot?.url?.split(/[?#]/)[0] !== "https://www.vinted.de/items/new") {
    throw new Error("Kein gekoppeltes Vinted-Entwurfsformular geöffnet.");
  }
  if (
    snapshot.overlays?.length ||
    snapshot.buttons.some((b) => b.label === "Seite neu laden") ||
    snapshot.open_options?.some((o) =>
      o.text?.includes("Sorry, etwas ist schiefgelaufen"),
    )
  ) {
    throw new Error("Entwurfsformular nicht bereit. Bitte Firefox prüfen.");
  }
  if (!isEmptyDraftSnapshot(snapshot)) {
    throw new Error(
      "Entwurfsformular nicht leer. Vorhandener Entwurf wurde nicht verändert.",
    );
  }
}

export function buildInitialPrompt(opts: {
  photoCount: number;
  price?: string;
  notes?: string;
  resume?: boolean;
}): string {
  const header = opts.resume
    ? "Setze das bestätigte Formular fort. Zuerst inspizieren, nur offene Felder bearbeiten. Kein create oder Foto-Upload."
    : "Bitte erstelle einen Vinted-Entwurf für diese Fotos:";
  const trimmedPrice = opts.price?.trim();
  const trimmedNotes = opts.notes?.trim();
  return [
    header,
    ...Array.from({ length: opts.photoCount }, (_, i) => `- photo-${i + 1}`),
    trimmedPrice ? `Wunschpreis: ${trimmedPrice} €` : "",
    trimmedNotes ? `Zusatzinformationen:\n${trimmedNotes}` : "",
  ]
    .filter(Boolean)
    .join("\n");
}

function clock(): string {
  return new Date().toTimeString().slice(0, 8);
}

const TOOL_LABELS: Record<string, string> = {
  vinted_read_photo: "Fotos & Koordinatengitter analysieren…",
  vinted_choose_category: "Kategoriepfad prüfen und Jev fortsetzen…",
  vinted_form_field: "Kategorieabhängiges Formularfeld setzen…",
  vinted_inspect: "Vinted-Formularzustand auslesen…",
  vinted_create:
    "Rust-Workflow (Zollstock-Crop, Upload, Kategorie, Material, Attribute)…",
  vinted_measure_and_fill: "Maße deterministisch berechnen & eintragen…",
  vinted_update_attributes: "Offene Pflichtfelder ergänzen…",
};

// Spawns `vinted-draft` subprocesses with identical security/output bounds as
// `defaultRunner`, while tracking active child handles so `abort()` and `close()`
// terminate any long-running `create` or `bridge-exec` process immediately.
function createManagedRunner(opts: {
  binaryPath: string;
  onProgress?: (message: string) => void;
  diagnostic?: (line: string) => void;
  runId: string;
  expectedPairing?: string;
  limits?: { timeout: number; maxBytes: number };
}): { runner: VintedCliRunner; killActiveChildren: () => void } {
  const limits = opts.limits ?? { timeout: 300_000, maxBytes: 8 * 1024 * 1024 };
  let pairedFile = opts.expectedPairing;
  const activeChildren = new Set<ChildProcess>();

  const killActiveChildren = () => {
    for (const proc of activeChildren) {
      if (proc.exitCode === null) {
        try {
          proc.kill("SIGKILL");
        } catch {
          /* Process already exited */
        }
      }
    }
    activeChildren.clear();
  };

  const runner: VintedCliRunner = (args, cwd) =>
    new Promise((resolve, reject) => {
      if (args[0] === "create" || args[0] === "bridge-exec") {
        const current = pairing();
        pairedFile ??= current;
        if (pairedFile !== current) {
          reject(new Error("Bridge gewechselt. Agent neu starten."));
          return;
        }
      }
      const child = spawn(opts.binaryPath, [...args], {
        cwd,
        env: {
          ...childEnvironment(process.env, args[0] === "create"),
          VINTED_RUN_ID: opts.runId,
        },
        stdio: ["ignore", "pipe", "pipe"],
      });
      activeChildren.add(child);

      let stoppedReason: string | undefined;
      const stop = (reason: string) => {
        stoppedReason = reason;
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
        if (opts.onProgress || opts.diagnostic) {
          stderrBuf += text;
          const lines = stderrBuf.split("\n");
          stderrBuf = lines.pop() ?? "";
          for (const line of lines) {
            opts.diagnostic?.(line);
            const msg = formatStderrProgress(line);
            if (msg) opts.onProgress?.(msg);
          }
        }
      });
      child.on("error", () => {
        clearTimeout(timer);
        activeChildren.delete(child);
        if (!stoppedReason) {
          reject(new Error("Rust-CLI konnte nicht gestartet werden"));
        }
      });
      child.on("close", (code, signal) => {
        clearTimeout(timer);
        activeChildren.delete(child);
        if (stoppedReason) return;
        if (stderrBuf) {
          opts.diagnostic?.(stderrBuf);
          const msg = formatStderrProgress(stderrBuf);
          if (msg) opts.onProgress?.(msg);
        }
        const summary = summarizeUsage(stderr, process.env);
        if (summary) opts.onProgress?.(summary);
        resolve({
          exitCode: code ?? (signal ? 137 : 1),
          stdout,
          stderr,
        });
      });
    });

  return { runner, killActiveChildren };
}

// ==============================================================================
// Reusable `pi-durable` Vinted Session
// ==============================================================================

export interface VintedSessionOptions {
  repoRoot: string;
  photos: readonly string[];
  price?: string;
  notes?: string;
  resume?: string;
  requireEmptyForm?: boolean;
  bridgeUrl?: string;
  bridgePairing?: string;
  draftsDir?: string;
  workDir?: string;
  binaryPath?: string;
  dbPath?: string;
  provider?: string;
  modelId?: string;
  thinking?: ModelThinkingLevel;
  models?: ModelsInstance;
  runner?: VintedCliRunner;
  onLog?: (line: string) => void;
}

export class VintedSession {
  private verifiedOverlay?: string;
  private closed = false;
  private turnChain: Promise<unknown> = Promise.resolve();

  private constructor(
    private readonly harness: Harness,
    private readonly root: Awaited<ReturnType<Harness["root"]>>,
    private readonly liveWatch: WatchHandle<ConversationView>,
    private readonly binding: DraftBinding,
    private readonly review: Review,
    private readonly trace: DraftTrace,
    private readonly runCli: VintedCliRunner,
    private readonly vintedDraftDir: string,
    private readonly usageBaseline: Record<
      string,
      { totalTokens?: number; cost?: { total?: number } }
    >,
    private readonly initialPrompt: string,
    private readonly killChildren: () => void,
    private readonly exitHook: () => void,
    private readonly onLog?: (line: string) => void,
  ) {}

  static async open(options: VintedSessionOptions): Promise<VintedSession> {
    if (process.platform !== "win32") process.umask(0o077);
    const context = BACKGROUND_CONTEXT;
    const provider =
      options.provider ?? process.env.VINTED_AGENT_PROVIDER ?? "openai";
    const modelId =
      options.modelId ?? process.env.VINTED_AGENT_MODEL ?? "gpt-6.2-sol";
    const thinking =
      options.thinking ??
      (process.env.VINTED_AGENT_THINKING as ModelThinkingLevel) ??
      "medium";

    const draftsDir =
      options.draftsDir ?? path.join(options.repoRoot, "tmp/drafts");
    fs.mkdirSync(draftsDir, { recursive: true, mode: 0o700 });
    const vintedDraftDir = path.join(options.repoRoot, "vinted-draft");
    const binaryPath =
      options.binaryPath ??
      path.join(vintedDraftDir, "target/debug/vinted-draft");

    const bridgePairing = options.bridgePairing ?? pairing();
    const binding = options.resume
      ? DraftBinding.restore(
          draftsDir,
          options.resume,
          [...options.photos],
          bridgePairing,
        )
      : new DraftBinding(draftsDir);

    let killChildren = () => {};
    const exitHook = () => killChildren();
    process.on("exit", exitHook);

    try {
      const trace = new DraftTrace(() => binding.dir);
      let progressSink: ((line: string) => void) | undefined;
      const emitProgress = (line: string) => {
        options.onLog?.(`[${clock()}] ${line}`);
        progressSink?.(line);
      };

      let baseRunner: VintedCliRunner;
      if (options.runner) {
        baseRunner = options.runner;
      } else {
        const managed = createManagedRunner({
          binaryPath,
          onProgress: emitProgress,
          runId: binding.runId,
          expectedPairing: bridgePairing,
          diagnostic: (line) => trace.diagnostic(line),
        });
        baseRunner = managed.runner;
        killChildren = managed.killActiveChildren;
      }
      const runCli = trace.wrap(withBridgeUrl(baseRunner, options.bridgeUrl));

      // Verify browser protocol and form readiness before creating the model session.
      const before = JSON.parse(
        formatRunOutput(
          await runCli(["bridge-exec", "inspect"], vintedDraftDir),
        ),
      );
      assertProtocol(before);
      if (options.resume) {
        binding.check(before.snapshot);
      } else if (options.requireEmptyForm !== false) {
        assertReadyEmptyForm(before.snapshot);
      }

      const effectivePrice = options.price?.trim() || binding.price;
      const review = new Review(effectivePrice);

      let captureOverlay: ((message: string) => void) | undefined;
      const vintedExt = createVintedExtension({
        repoRoot: options.repoRoot,
        workDir: options.workDir ?? draftsDir,
        binaryPath,
        review,
        binding,
        runner: runCli,
        price: effectivePrice,
        photos: options.photos,
        onProgress: (msg) => {
          const clean = msg.trim();
          captureOverlay?.(clean);
          emitProgress(clean);
        },
      });

      const registry = createRegistry();
      registry.install(vintedExt);
      const models = options.models ?? createOAuthModels();
      const storage = options.dbPath
        ? await openNodeSqliteStorage(options.dbPath)
        : new MemoryStorage();

      const harness = await Harness.open(
        storage,
        { models, registry },
        context,
      );
      const usageBaseline = (await harness.usage(context)).models;

      // Seed DraftUiDoc immediately so `watchUiState` and `snapshotUiState`
      // always observe an existing document from the very first subscription.
      await harness.commit(async (tx) => {
        const doc = await tx.doc(DraftUiDoc);
        doc.photoCount = options.photos.length;
        doc.price = effectivePrice ?? null;
        doc.notes = options.notes?.trim() || null;
        doc.draftId = binding.dir ? path.basename(binding.dir) : null;
      }, context);

      const root = await harness.root(context, {
        agent: {
          model: { provider, modelId },
          thinkingLevel: thinking,
          extensions: [vintedExt],
        },
      });

      const liveWatch = await root.watch(context);
      const session = new VintedSession(
        harness,
        root,
        liveWatch,
        binding,
        review,
        trace,
        runCli,
        vintedDraftDir,
        usageBaseline,
        buildInitialPrompt({
          photoCount: options.photos.length,
          price: effectivePrice,
          notes: options.notes,
          resume: Boolean(options.resume),
        }),
        killChildren,
        exitHook,
        options.onLog,
      );

      // Wire progress and overlay verification into `DraftUiDoc` once the
      // session instance exists.
      progressSink = (text: string) => {
        session.recordProgress(text);
      };
      captureOverlay = (message: string) => {
        const prefix = "Kontrollbild gespeichert:";
        if (!message.startsWith(prefix)) return;
        const candidate = message.slice(prefix.length).trim();
        session.tryAcceptOverlay(candidate);
      };

      session.startLiveObserver(modelId);
      return session;
    } catch (err) {
      process.off("exit", exitHook);
      killChildren();
      binding.release();
      throw err;
    }
  }

  // Only accept an overlay PNG that physically resides inside a `reading-*`
  // folder of the bound draft directory, preventing symlink/path disclosure.
  private tryAcceptOverlay(candidatePath: string): void {
    if (!this.binding.dir) return;
    try {
      const draftReal = fs.realpathSync(this.binding.dir);
      const overlayReal = fs.realpathSync(candidatePath);
      const readingDir = path.dirname(overlayReal);
      if (
        path.dirname(readingDir) === draftReal &&
        /^reading-[A-Za-z0-9_-]+$/.test(path.basename(readingDir)) &&
        path.basename(overlayReal) === "overlay.png" &&
        fs.lstatSync(overlayReal).isFile()
      ) {
        this.verifiedOverlay = overlayReal;
        void this.updateUiDoc((doc) => {
          doc.hasOverlay = true;
        }, true);
      }
    } catch {
      /* Ignore unreadable or foreign overlay paths. */
    }
  }

  private recordProgress(
    text: string,
    activeLabel?: string,
    alsoTerminal = false,
  ): void {
    if (this.closed) return;
    const at = clock();
    if (alsoTerminal) {
      this.onLog?.(`[${at}] ${text}`);
    }
    void this.updateUiDoc((doc) => {
      if (activeLabel !== undefined) doc.activeLabel = activeLabel;
      if (this.binding.dir) doc.draftId = path.basename(this.binding.dir);
      doc.progressLog.push({ at, text });
      if (doc.progressLog.length > MAX_PROGRESS_LINES) {
        doc.progressLog.splice(0, doc.progressLog.length - MAX_PROGRESS_LINES);
      }
    }, true);
  }

  private async updateUiDoc(
    mutate: (doc: DraftUiState) => void,
    deferred = false,
  ): Promise<void> {
    if (this.closed) return;
    try {
      await this.harness.commit(
        async (tx) => {
          const doc = await tx.doc(DraftUiDoc);
          mutate(doc);
        },
        BACKGROUND_CONTEXT,
        deferred
          ? { persistence: { kind: "deferred", withinMs: 500 } }
          : undefined,
      );
    } catch {
      /* Session may have closed concurrently while deferred telemetry flushed. */
    }
  }

  private startLiveObserver(modelId: string): void {
    const seenToolStates = new Map<string, string>();
    let lastGenKey = "";
    this.liveWatch.start(async (call: WatchCall<ConversationView>) => {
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
          this.trace.generation();
          const label = `🤖 Agent plant nächsten Schritt (${modelId})…`;
          this.recordProgress(label, label, true);
        }
      }
      for (const tool of live.tools ?? []) {
        const prev = seenToolStates.get(tool.callId);
        if (prev === tool.status) continue;
        seenToolStates.set(tool.callId, tool.status);
        this.trace.tool(tool.callId, tool.name, tool.status);
        if (tool.status === "running") {
          const label = TOOL_LABELS[tool.name] ?? "Formular prüfen…";
          this.recordProgress(label, label, true);
        }
      }
    });
  }

  runInitialTurn(): Promise<"verified" | "review" | "failed"> {
    return this.enqueueTurn(() =>
      this.executeTurn(this.initialPrompt, new CorrectionBudget(), "running"),
    );
  }

  submitFollowUp(text: string): Promise<"verified" | "review" | "failed"> {
    const trimmed = text.trim();
    if (!trimmed) throw new Error("Nachricht darf nicht leer sein.");
    return this.enqueueTurn(() =>
      this.executeTurn(trimmed, undefined, "running"),
    );
  }

  private enqueueTurn<T>(fn: () => Promise<T>): Promise<T> {
    const next = this.turnChain.then(fn, fn);
    this.turnChain = next.then(
      () => undefined,
      () => undefined,
    );
    return next;
  }

  private async executeTurn(
    userText: string,
    budget: CorrectionBudget | undefined,
    phase: "running" | "correcting",
  ): Promise<"verified" | "review" | "failed"> {
    const context = BACKGROUND_CONTEXT;
    await this.updateUiDoc((doc) => {
      doc.status = phase;
      doc.error = null;
      doc.activeLabel =
        phase === "correcting"
          ? "Automatische Nachprüfung offener Felder…"
          : "Agent arbeitet…";
    });

    let status: "verified" | "review" | "failed" = "failed";
    let verdict =
      "Kein verifizierter Abschluss. Bitte Formular in Firefox prüfen.";
    let openFields: string[] = [];
    let lastAnswer: string | null = null;
    let errorMsg: string | null = null;

    try {
      const sub = await this.root.submit(
        { type: "input", content: userText },
        context,
      );
      const settled = await sub.wait(context);
      this.trace.endGeneration();

      if (settled.status === "done" && settled.type === "input") {
        status = "review";
        const answer = await this.root.commit(
          (tx) => tx.entry(AssistantEntry, settled.answer),
          context,
        );
        lastAnswer =
          (answer?.model ?? [])
            .flatMap((msg) => (msg.role === "assistant" ? msg.content : []))
            .filter((b) => b.type === "text")
            .map((b) => b.text)
            .join("\n") || null;

        if (this.binding.expected) {
          try {
            const observed = JSON.parse(
              formatRunOutput(
                await this.runCli(
                  ["bridge-exec", "inspect"],
                  this.vintedDraftDir,
                ),
              ),
            );
            this.binding.check(observed.snapshot);
            openFields = validateForm(
              observed,
              this.binding.expected,
              this.binding.steps(),
            );
            if (openFields.length === 0) {
              status = "verified";
              verdict =
                "Alle geprüften Felder bestätigt. Bitte in Firefox selbst prüfen und ggf. speichern.";
            } else {
              verdict = `Offen oder nicht bestätigt: ${openFields.join(", ")}`;
            }
          } catch {
            verdict =
              "Abschlussprüfung nicht möglich. Sitzung und Formular manuell prüfen.";
          }

          if (openFields.length > 0 && budget?.allow(openFields)) {
            this.trace.correction(openFields.length);
            this.recordProgress(`🔄 Nachprüfung: ${verdict}`, undefined, true);
            return this.executeTurn(
              "Prüfe mit vinted_inspect erneut die aktuellen offenen Felder. Bearbeite nur noch lösbare Lücken. Keine bereits bestätigten Felder überschreiben, keine Uploads wiederholen, fehlende Nachweise nicht erfinden. Wenn keine sichere Änderung möglich ist, nenne die fehlenden Angaben.",
              budget,
              "correcting",
            );
          }
        }
      } else {
        errorMsg = `Agent-Status: ${settled.status} – Formular bitte manuell prüfen.`;
      }
    } catch (err) {
      errorMsg = err instanceof Error ? err.message : String(err);
    }

    const usage = await this.harness.usage(context);
    this.trace.finish(usage.models);
    const usageDeltas = Object.entries(usage.models).map(([key, current]) => ({
      tokens: Math.max(
        0,
        (current.totalTokens ?? 0) -
          (this.usageBaseline[key]?.totalTokens ?? 0),
      ),
      cost: Math.max(
        0,
        (current.cost?.total ?? 0) -
          (this.usageBaseline[key]?.cost?.total ?? 0),
      ),
    }));
    const invocationUsage = {
      tokens: usageDeltas.reduce((n, m) => n + m.tokens, 0),
      cost_usd: usageDeltas.reduce((n, m) => n + m.cost, 0),
    };
    const steps = this.readStepsSafely();
    const sources = Object.fromEntries(this.review.sources);
    const reviewNotice = this.review.notice() || null;

    await this.updateUiDoc((doc) => {
      doc.status = status;
      doc.draftId = this.binding.dir ? path.basename(this.binding.dir) : null;
      doc.verdict = verdict;
      doc.openFields = openFields;
      doc.reviewNotice = reviewNotice;
      doc.sources = sources;
      doc.steps = steps;
      doc.activeLabel = null;
      if (lastAnswer !== null) doc.lastAnswer = lastAnswer;
      doc.usage = {
        tokens: invocationUsage.tokens,
        costUsd: invocationUsage.cost_usd,
      };
      doc.error = errorMsg;
    });

    const draftLabel = this.binding.dir
      ? path.basename(this.binding.dir)
      : "kein-draft";
    const icon =
      status === "verified" ? "✅" : status === "review" ? "⚠️" : "❌";
    const doneAt = clock();
    this.onLog?.(
      `[${doneAt}] ${icon} Lauf abgeschlossen (${status.toUpperCase()}) · ${draftLabel} · ${invocationUsage.tokens} Tokens ($${invocationUsage.cost_usd.toFixed(4)})`,
    );
    this.onLog?.(
      `[${doneAt}] [Formularprüfung] ${errorMsg ? `${errorMsg} (${verdict})` : verdict}`,
    );
    if (reviewNotice) {
      this.onLog?.(`[${doneAt}] ⚠️ ${reviewNotice}`);
    }

    return status;
  }

  private readStepsSafely(): Record<string, string> {
    if (!this.binding.dir) return {};
    try {
      return this.binding.steps();
    } catch {
      return {};
    }
  }

  async abort(context: Context = BACKGROUND_CONTEXT): Promise<void> {
    if (this.closed) return;
    // Kill any in-flight `vinted-draft` CLI child first so `pi-durable`'s tool
    // task settles immediately instead of waiting for the 5-minute CLI timeout.
    this.killChildren();
    await this.root.abort(context);
  }

  watchConversation(
    context: Context = BACKGROUND_CONTEXT,
    window?: ConversationWindow,
  ): Promise<WatchHandle<ConversationView>> {
    return this.root.watch(context, window);
  }

  async watchUiState(
    context: Context = BACKGROUND_CONTEXT,
  ): Promise<DocumentWatch<Readonly<DraftUiState>>> {
    const watch = await this.harness.watchDoc(DraftUiDoc, context);
    if (!watch) throw new Error("DraftUiDoc wurde nicht initialisiert.");
    return watch;
  }

  async snapshotUiState(
    context: Context = BACKGROUND_CONTEXT,
  ): Promise<Readonly<DraftUiState>> {
    const snap = await this.harness.snapshot(DraftUiDoc, context);
    if (!snap) throw new Error("DraftUiDoc fehlt.");
    return snap;
  }

  overlayPath(): string | undefined {
    return this.verifiedOverlay;
  }

  async close(context: Context = BACKGROUND_CONTEXT): Promise<void> {
    if (this.closed) return;
    this.closed = true;
    process.off("exit", this.exitHook);
    this.killChildren();
    try {
      await this.liveWatch.stop();
      await this.harness.close(context);
    } finally {
      this.binding.release();
    }
  }
}
