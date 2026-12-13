#!/usr/bin/env node
import path from "node:path";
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
import { NodeExecutionEnv } from "@earendil-works/pi-durable/env/node";
import { createNodePiImages } from "@earendil-works/pi-durable/images/pi-images/node";
import { openNodeSqliteStorage } from "@earendil-works/pi-durable/storage/sqlite/node";
import { createCodingTools } from "@earendil-works/pi-durable/tools";
import { createOAuthModels } from "./auth.js";
import { createVintedExtension } from "./vinted-extension.js";

interface CliOptions {
  dbPath?: string;
  provider: string;
  modelId: string;
  thinking: ModelThinkingLevel;
  photos: string[];
  price?: string;
  prompt?: string;
}

function parseArgs(argv: string[]): CliOptions {
  const opts: CliOptions = {
    provider: process.env.VINTED_AGENT_PROVIDER ?? "openai",
    modelId: process.env.VINTED_AGENT_MODEL ?? "gpt-6.2-sol",
    thinking:
      (process.env.VINTED_AGENT_THINKING as ModelThinkingLevel) ?? "medium",
    photos: [],
  };

  for (let i = 0; i < argv.length; i++) {
    const arg = argv[i];
    if (arg === "--db" && argv[i + 1]) {
      opts.dbPath = path.resolve(argv[++i]);
    } else if (arg === "--provider" && argv[i + 1]) {
      opts.provider = argv[++i];
    } else if (arg === "--model" && argv[i + 1]) {
      opts.modelId = argv[++i];
    } else if (arg === "--thinking" && argv[i + 1]) {
      opts.thinking = argv[++i] as ModelThinkingLevel;
    } else if (arg === "--photo" && argv[i + 1]) {
      opts.photos.push(path.resolve(argv[++i]));
    } else if (arg === "--price" && argv[i + 1]) {
      opts.price = argv[++i];
    } else if (arg === "--prompt" && argv[i + 1]) {
      opts.prompt = argv[++i];
    } else if (arg === "-h" || arg === "--help") {
      console.log(
        `Usage: ./scripts/run-agent.sh [--photo PFAD ...] [--price EUR] [--db PFAD.sqlite] [--provider openai] [--model gpt-6.2-sol] [--thinking medium] [--prompt "..."]`,
      );
      process.exit(0);
    }
  }
  return opts;
}

function clock(): string {
  return new Date().toTimeString().slice(0, 8);
}

function logStep(message: string): void {
  console.error(`[${clock()}] ${message}`);
}

async function main(): Promise<void> {
  const here = path.dirname(fileURLToPath(import.meta.url));
  const repoRoot = path.resolve(here, "..", "..");
  const opts = parseArgs(process.argv.slice(2));
  const context = BACKGROUND_CONTEXT;

  const models = createOAuthModels();
  const images = await createNodePiImages({ worker: false });
  const env = new NodeExecutionEnv({ cwd: repoRoot });
  const vintedExt = createVintedExtension({
    repoRoot,
    onProgress: (msg) => logStep(`  ${msg}`),
  });

  const codingExt = createCodingTools({ images });
  const registry = createRegistry();
  registry.install(codingExt);
  registry.install(vintedExt);

  const storage = opts.dbPath
    ? await openNodeSqliteStorage(opts.dbPath)
    : new MemoryStorage();
  const harness = await Harness.open(
    storage,
    { models, registry, env: () => env },
    context,
  );

  const root = await harness.root(context, {
    agent: {
      model: { provider: opts.provider, modelId: opts.modelId },
      thinkingLevel: opts.thinking,
      extensions: [codingExt, vintedExt],
    },
  });

  const rl = readline.createInterface({
    input: process.stdin,
    output: process.stdout,
  });

  // Human-readable workflow progress wired to pi-durable's `pi.live` document.
  const toolLabels: Record<string, string> = {
    read: "👀 Agent schaut Fotos / Koordinatengitter an...",
    vinted_inspect: "🔍 Prüfe Vinted-Formular...",
    vinted_create:
      "⚙️ Starte Vinted-Workflow (Zollstock-Crop, Upload, Kategorie, Materialien, Farben, Paketgröße)...",
    vinted_measure_and_fill: "📏 Berechne & trage Maße deterministisch ein...",
    vinted_update_attributes: "✏️ Ergänze offene Pflichtfelder im Formular...",
  };
  const summarizeBash = (cmd: string): string => {
    const clean = cmd.replace(/\s+/g, " ").trim();
    if (clean.includes("auto-materials"))
      return "💻 Shell: Materialien per Bridge setzen...";
    if (clean.includes("auto-category"))
      return "💻 Shell: Kategorie per Bridge wählen...";
    if (clean.includes("auto-attributes"))
      return "💻 Shell: Attribute (Marke/Größe/Zustand/Farbe) setzen...";
    if (clean.includes("auto-measurements"))
      return "💻 Shell: Maße ins Formular eintragen...";
    if (clean.includes("bridge-exec inspect"))
      return "💻 Shell: Aktuellen Formularstand auslesen...";
    if (clean.includes("bridge-exec text"))
      return "💻 Shell: Textfeld im Formular nachbessern...";
    if (clean.includes("bridge-exec click"))
      return "💻 Shell: Element im Formular anklicken...";
    if (clean.includes("vinted-draft grid"))
      return "💻 Shell: Koordinatengitter neu erzeugen...";
    const short = clean.length > 72 ? `${clean.slice(0, 69)}...` : clean;
    return `💻 Shell: ${short}`;
  };
  const findToolArgs = (
    entries: unknown[],
    callId: string,
  ): Record<string, unknown> | undefined => {
    for (let i = entries.length - 1; i >= 0; i--) {
      const entry = entries[i] as {
        model?: Array<{
          role?: string;
          content?: Array<{
            type?: string;
            id?: string;
            arguments?: Record<string, unknown>;
          }>;
        }>;
      };
      for (const msg of entry?.model ?? []) {
        if (msg.role !== "assistant") continue;
        for (const block of msg.content ?? []) {
          if (block.type === "toolCall" && block.id === callId) {
            return block.arguments;
          }
        }
      }
    }
    return undefined;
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
        logStep(`🤖 Agent plant nächsten Schritt (${opts.modelId})...`);
      }
    }
    for (const tool of live.tools ?? []) {
      const prev = seenToolStates.get(tool.callId);
      if (prev === tool.status) continue;
      seenToolStates.set(tool.callId, tool.status);
      if (tool.status === "running") {
        if (tool.name === "bash") {
          const args = findToolArgs(
            (call.value.entries as unknown[]) ?? [],
            tool.callId,
          );
          const cmd = typeof args?.command === "string" ? args.command : "";
          logStep(cmd ? summarizeBash(cmd) : "💻 Shell-Schritt läuft...");
        } else {
          logStep(toolLabels[tool.name] ?? `⚙️ Schritt: ${tool.name}...`);
        }
      }
    }
  });

  const runTurn = async (userText: string) => {
    const sub = await root.submit(
      { type: "input", content: userText },
      context,
    );
    const settled = await sub.wait(context);
    if (settled.status === "done" && settled.type === "input") {
      const answer = await root.commit(
        (tx) => tx.entry(AssistantEntry, settled.answer),
        context,
      );
      const texts = (answer?.model ?? [])
        .flatMap((msg) => (msg.role === "assistant" ? msg.content : []))
        .filter((b) => b.type === "text")
        .map((b) => b.text)
        .join("\n");
      console.log(`\n${texts}\n`);
    } else {
      console.error(`\n[Agent-Status] ${JSON.stringify(settled)}\n`);
    }
    const usage = await harness.usage(context);
    console.log(`[Usage] ${JSON.stringify(usage.models)}`);
  };

  try {
    const storageLabel = opts.dbPath
      ? `SQLite (${opts.dbPath})`
      : "RAM (ephemeral)";
    console.log(
      `vinted-agent (pi-durable) gestartet · Storage: ${storageLabel} · Modell: ${opts.provider}/${opts.modelId} (thinking=${opts.thinking})`,
    );
    console.log("Beenden jederzeit mit 'exit' oder 'quit' am Prompt.");
    if (opts.photos.length > 0 || opts.prompt) {
      const initial =
        opts.prompt ??
        [
          "Bitte erstelle einen Vinted-Entwurf für diese Fotos (lies sie zuerst mit `read` ein):",
          ...opts.photos.map((p) => `- ${p}`),
          opts.price ? `Wunschpreis: ${opts.price} €` : "",
        ]
          .filter(Boolean)
          .join("\n");
      await runTurn(initial);
    }

    while (true) {
      const line = (await rl.question("du> ")).trim();
      if (!line || line === "exit" || line === "quit") break;
      await runTurn(line);
    }
  } finally {
    await watch.stop();
    rl.close();
    await harness.close(context);
  }
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
