import fs from "node:fs";
import path from "node:path";
import { randomUUID } from "node:crypto";
import type { VintedCliRunner } from "./vinted-extension.js";

type ModelTotals = Record<
  string,
  { totalTokens?: number; cost?: { total?: number } }
>;

const elapsed = (since: number) => Math.round(performance.now() - since);
const code = (name: unknown) =>
  typeof name === "string" && /^[a-z_][a-z_-]{0,48}$/.test(name)
    ? name
    : undefined;

// A fresh invocation (including --resume) appends to the same event log. Never
// serialize an argument list, live document, snapshot, text, photo or raw stderr.
export class DraftTrace {
  private readonly id = randomUUID();
  private readonly start = performance.now();
  private pending: string[] = [];
  private disabled = false;
  private generating?: number;
  private running = new Map<string, number>();
  private stats = {
    generations: 0,
    generation_ms: 0,
    tools: {} as Record<string, number>,
    bridge_commands: 0,
    bridge_ms: 0,
    jev_calls: 0,
    jev_ms: 0,
    image_ms: 0,
    corrections: 0,
  };
  constructor(private directory: () => string | undefined) {}
  private emit(event: string, details: object = {}, summary = false) {
    if (this.disabled) return;
    const row = {
      invocation: this.id,
      at: new Date().toISOString(),
      offset_ms: elapsed(this.start),
      turn: this.stats.generations,
      event,
      ...details,
    };
    this.pending.push(JSON.stringify(row));
    const dir = this.directory();
    if (!dir) {
      if (this.pending.length > 2048) this.pending.shift();
      return;
    }
    try {
      const fd = fs.openSync(
        path.join(dir, "events.jsonl"),
        fs.constants.O_APPEND |
          fs.constants.O_CREAT |
          fs.constants.O_WRONLY |
          fs.constants.O_NOFOLLOW,
        0o600,
      );
      try {
        fs.writeFileSync(fd, this.pending.join("\n") + "\n");
        this.pending = [];
      } finally {
        fs.closeSync(fd);
      }
      if (summary) {
        const temp = path.join(dir, randomUUID());
        fs.writeFileSync(temp, JSON.stringify(row, null, 2), {
          mode: 0o600,
          flag: "wx",
        });
        fs.renameSync(temp, path.join(dir, "performance.json"));
      }
    } catch {
      this.disabled = true;
      console.warn("Performance-Log nicht verfügbar.");
    }
  }
  generation() {
    this.endGeneration();
    this.stats.generations++;
    this.generating = performance.now();
    this.emit("generation.start");
  }
  endGeneration() {
    if (this.generating === undefined) return;
    const ms = elapsed(this.generating);
    this.generating = undefined;
    this.stats.generation_ms += ms;
    this.emit("generation.end", { elapsed_ms: ms });
  }
  tool(id: string, name: string, status: string) {
    if (!/^vinted_[a-z_]+$/.test(name)) return;
    if (status === "running") {
      this.endGeneration();
      this.running.set(id, performance.now());
      this.stats.tools[name] = (this.stats.tools[name] ?? 0) + 1;
      this.emit("tool.start", { name });
    } else {
      const start = this.running.get(id);
      if (start !== undefined) {
        this.running.delete(id);
        this.emit("tool.end", {
          name,
          status: code(status),
          elapsed_ms: elapsed(start),
        });
      }
    }
  }
  correction(count: number) {
    this.stats.corrections++;
    this.emit("validation.correction", { count });
  }
  diagnostic(line: string) {
    if (!line.startsWith("{")) return;
    let data;
    try {
      data = JSON.parse(line);
    } catch {
      return;
    }
    const ms = Number.isSafeInteger(data.elapsed_ms) ? data.elapsed_ms : 0;
    const timing = { elapsed_ms: ms, ok: data.ok === true };
    switch (data.event) {
      case "bridge.completed":
      case "bridge.timeout":
        this.stats.bridge_commands++;
        this.stats.bridge_ms += ms;
        this.emit(data.event, {
          ...timing,
          op: code(data.op),
          field: [
            "title",
            "description",
            "price",
            "material",
            "package",
            "category",
            "measurements",
            "attributes",
          ].includes(data.field)
            ? data.field
            : undefined,
        });
        break;
      case "jev.request":
        this.stats.jev_calls++;
        this.stats.jev_ms += ms;
        this.emit(data.event, {
          ...timing,
          purpose: code(data.purpose),
          input_tokens: Number(data.input_tokens),
          output_tokens: Number(data.output_tokens),
        });
        break;
      case "category.decision":
        this.emit(data.event, {
          fits: Number(data.fits),
          confidence: Number(data.confidence),
          confirmed: data.confirmed === true,
        });
        break;
      case "category.search":
        this.emit(data.event, { reason: code(data.reason) });
        break;
      case "image.process":
        this.stats.image_ms += ms;
        this.emit(data.event, { phase: code(data.phase), elapsed_ms: ms });
        break;
    }
  }
  wrap(run: VintedCliRunner): VintedCliRunner {
    return async (args, cwd) => {
      const start = performance.now();
      let ok = false;
      const action = args.includes("--after-category")
        ? "continue_category"
        : code(args[0]);
      this.emit("cli.start", { action });
      try {
        const result = await run(args, cwd);
        ok = result.exitCode === 0;
        return result;
      } finally {
        this.emit("cli.end", { action, ok, elapsed_ms: elapsed(start) });
      }
    };
  }
  finish(models: ModelTotals, baseline: ModelTotals = {}) {
    this.endGeneration();
    // A reused SQLite store keeps earlier conversations in harness usage.
    const values = Object.entries(models).map(([key, current]) => ({
      tokens: Math.max(
        0,
        (current.totalTokens ?? 0) - (baseline[key]?.totalTokens ?? 0),
      ),
      cost: Math.max(
        0,
        (current.cost?.total ?? 0) - (baseline[key]?.cost?.total ?? 0),
      ),
    }));
    const usage = {
      tokens: values.reduce((n, m) => n + m.tokens, 0),
      cost_usd: values.reduce((n, m) => n + m.cost, 0),
    };
    this.emit(
      "summary",
      { ...this.stats, elapsed_ms: elapsed(this.start), ...usage },
      true,
    );
    return usage;
  }
}
