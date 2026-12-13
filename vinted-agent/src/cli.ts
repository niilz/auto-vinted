#!/usr/bin/env node
import path from "node:path";
import readline from "node:readline/promises";
import { fileURLToPath } from "node:url";
import { BACKGROUND_CONTEXT } from "@earendil-works/chord/context";
import {
  AssistantEntry,
  createRegistry,
  Harness,
} from "@earendil-works/pi-durable";
import { NodeExecutionEnv } from "@earendil-works/pi-durable/env/node";
import { createNodePiImages } from "@earendil-works/pi-durable/images/pi-images/node";
import { openNodeSqliteStorage } from "@earendil-works/pi-durable/storage/sqlite/node";
import { createCodingTools } from "@earendil-works/pi-durable/tools";
import { createOAuthModels } from "./auth.js";
import { createVintedExtension } from "./vinted-extension.js";

interface CliOptions {
  dbPath: string;
  provider: string;
  modelId: string;
  photos: string[];
  price?: string;
  prompt?: string;
}

function parseArgs(argv: string[], repoRoot: string): CliOptions {
  const opts: CliOptions = {
    dbPath: path.join(repoRoot, "tmp", "vinted-agent.sqlite"),
    provider: process.env.VINTED_AGENT_PROVIDER ?? "openai",
    modelId: process.env.VINTED_AGENT_MODEL ?? "gpt-5.2",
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
    } else if (arg === "--photo" && argv[i + 1]) {
      opts.photos.push(path.resolve(argv[++i]));
    } else if (arg === "--price" && argv[i + 1]) {
      opts.price = argv[++i];
    } else if (arg === "--prompt" && argv[i + 1]) {
      opts.prompt = argv[++i];
    } else if (arg === "-h" || arg === "--help") {
      console.log(
        `Usage: npm start -- [--photo PFAD ...] [--price EUR] [--db PFAD.sqlite] [--provider openai] [--model gpt-5.2] [--prompt "..."]`,
      );
      process.exit(0);
    }
  }
  return opts;
}

async function main(): Promise<void> {
  const here = path.dirname(fileURLToPath(import.meta.url));
  const repoRoot = path.resolve(here, "..", "..");
  const opts = parseArgs(process.argv.slice(2), repoRoot);
  const context = BACKGROUND_CONTEXT;

  const models = createOAuthModels();
  const images = await createNodePiImages({ worker: false });
  const env = new NodeExecutionEnv({ cwd: repoRoot });
  const vintedExt = createVintedExtension({ repoRoot });

  const codingExt = createCodingTools({ images });
  const registry = createRegistry();
  registry.install(codingExt);
  registry.install(vintedExt);

  const storage = await openNodeSqliteStorage(opts.dbPath);
  const harness = await Harness.open(
    storage,
    { models, registry, env: () => env },
    context,
  );

  const root = await harness.root(context, {
    agent: {
      model: { provider: opts.provider, modelId: opts.modelId },
      extensions: [codingExt, vintedExt],
    },
  });

  const rl = readline.createInterface({
    input: process.stdin,
    output: process.stdout,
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
    console.log(
      `vinted-agent (pi-durable) gestartet · DB: ${opts.dbPath} · Modell: ${opts.provider}/${opts.modelId}`,
    );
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
    rl.close();
    await harness.close(context);
  }
}

main().catch((err) => {
  console.error(err);
  process.exit(1);
});
