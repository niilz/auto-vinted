import assert from "node:assert/strict";
import fs from "node:fs";
import path from "node:path";
import { test } from "node:test";
import { fileURLToPath } from "node:url";
import { BACKGROUND_CONTEXT } from "@earendil-works/chord/context";
import { createModels } from "@earendil-works/pi-ai/models";
import {
  fauxAssistantMessage,
  fauxProvider,
  fauxText,
  fauxToolCall,
} from "@earendil-works/pi-ai/providers/faux";
import type { VintedCliRunner } from "./vinted-extension.js";
import {
  assertReadyEmptyForm,
  buildInitialPrompt,
  VintedSession,
  withBridgeUrl,
} from "./session.js";

const here = path.dirname(fileURLToPath(import.meta.url));
const candidateRoot = path.resolve(here, "..", "..");
const repoRoot = fs.existsSync(path.join(candidateRoot, "vinted-draft"))
  ? candidateRoot
  : process.cwd();

function makeTestTempDir(prefix: string): string {
  const base = path.join(repoRoot, "tmp");
  fs.mkdirSync(base, { recursive: true, mode: 0o700 });
  return fs.mkdtempSync(path.join(base, prefix));
}

test("withBridgeUrl injects --url only for bridge-exec and create subcommands", async () => {
  const seen: string[][] = [];
  const baseRunner: VintedCliRunner = async (args) => {
    seen.push([...args]);
    return { exitCode: 0, stdout: "{}", stderr: "" };
  };
  const wrapped = withBridgeUrl(baseRunner, "http://127.0.0.1:49123");

  await wrapped(["bridge-exec", "inspect"], repoRoot);
  await wrapped(["create", "--photo", "a.jpg"], repoRoot);
  await wrapped(["preview", "a.jpg"], repoRoot);
  await wrapped(["grid", "a.jpg", "analysis.json", "--out-dir", "m"], repoRoot);
  await wrapped(
    ["measure", "a.jpg", "analysis.json", "--input", "in.json"],
    repoRoot,
  );

  assert.deepEqual(seen, [
    ["bridge-exec", "--url", "http://127.0.0.1:49123", "inspect"],
    ["create", "--url", "http://127.0.0.1:49123", "--photo", "a.jpg"],
    ["preview", "a.jpg"],
    ["grid", "a.jpg", "analysis.json", "--out-dir", "m"],
    ["measure", "a.jpg", "analysis.json", "--input", "in.json"],
  ]);
});

test("buildInitialPrompt formats ordered photo IDs, price, and seller notes", () => {
  const prompt = buildInitialPrompt({
    photoCount: 2,
    price: "19,50",
    notes: "Marke COS, Größe M, kleiner Fadenzieher am linken Ärmel",
  });
  assert.match(prompt, /- photo-1\n- photo-2/);
  assert.match(prompt, /Wunschpreis: 19,50 €/);
  assert.match(
    prompt,
    /Zusatzinformationen:\nMarke COS, Größe M, kleiner Fadenzieher am linken Ärmel/,
  );
});

test("assertReadyEmptyForm rejects wrong URLs, error states, and occupied forms", () => {
  assert.doesNotThrow(() =>
    assertReadyEmptyForm({
      url: "https://www.vinted.de/items/new",
      fields: [{ id: "photos", input_type: "file", value: "0 files" }],
      buttons: [],
      open_options: [],
      overlays: [],
    }),
  );

  assert.throws(
    () =>
      assertReadyEmptyForm({
        url: "https://www.vinted.de/member/123",
        fields: [],
        buttons: [],
      }),
    /Entwurfsformular/,
  );

  assert.throws(
    () =>
      assertReadyEmptyForm({
        url: "https://www.vinted.de/items/new",
        fields: [{ data_testid: "title--input", value: "Schon belegt" }],
        buttons: [],
      }),
    /nicht leer/,
  );
});

test("VintedSession drives pi-durable DraftUiDoc, auto-correction, overlay guard, and follow-up turns", async (t) => {
  const sandbox = makeTestTempDir("session-test-");
  const previousHome = process.env.HOME;
  process.env.HOME = sandbox;
  t.after(() => {
    process.env.HOME = previousHome;
    fs.rmSync(sandbox, { recursive: true, force: true });
  });
  const fakeTokenDir = path.join(sandbox, ".local/state/auto-vinted");
  fs.mkdirSync(fakeTokenDir, { recursive: true, mode: 0o700 });
  fs.writeFileSync(path.join(fakeTokenDir, "bridge.token"), "a".repeat(64), {
    mode: 0o600,
  });

  const draftsDir = path.join(sandbox, "drafts");
  fs.mkdirSync(draftsDir, { recursive: true, mode: 0o700 });
  const draftDir = path.join(draftsDir, "draft-test01");
  const photo1 = path.join(sandbox, "overview.jpg");
  fs.writeFileSync(photo1, "fake-jpeg", { mode: 0o600 });
  fs.writeFileSync(path.join(sandbox, "outside-overlay.png"), "evil", {
    mode: 0o600,
  });

  let formState: "empty" | "missing_size" | "complete" = "empty";
  const promptsSeenByModel: string[] = [];

  const runner: VintedCliRunner = async (args) => {
    // Support both raw and `--url`-injected invocations.
    const sub = args[1] === "--url" ? [args[0], ...args.slice(3)] : [...args];

    if (sub[0] === "bridge-exec" && sub[1] === "inspect") {
      if (formState === "empty") {
        return {
          exitCode: 0,
          stderr: "",
          stdout: JSON.stringify({
            detail: "DOM ausgelesen (draft-v2)",
            snapshot: {
              url: "https://www.vinted.de/items/new",
              title: "Neu",
              captured_at: "now",
              fields: [],
              buttons: [],
              open_options: [],
              overlays: [],
            },
            open_fields: [],
          }),
        };
      }
      const openFields =
        formState === "missing_size"
          ? [{ target: "size-input", label: "Größe", required: true }]
          : [];
      return {
        exitCode: 0,
        stderr: "",
        stdout: JSON.stringify({
          detail: "DOM ausgelesen (draft-v2)",
          snapshot: {
            url: "https://www.vinted.de/items/new",
            title: "Neu",
            captured_at: "now",
            fields: [
              { data_testid: "title--input", value: "COS Shirt Blau" },
              { data_testid: "description--input", value: "Schönes Oberteil" },
              { data_testid: "price-input--input", value: "18,00" },
            ],
            buttons: [
              {
                data_testid: "media-select-grid-delete-button-0",
                photo_ref: "ref-1",
              },
              {
                data_testid: "small-package-size--cell",
                checked: true,
              },
            ],
            open_options: [],
            overlays: [],
          },
          open_fields: openFields,
        }),
      };
    }

    if (sub[0] === "create") {
      fs.mkdirSync(path.join(draftDir, "measurement"), {
        recursive: true,
        mode: 0o700,
      });
      fs.writeFileSync(path.join(draftDir, "analysis.json"), "{}", {
        mode: 0o600,
      });
      const gridPath = path.join(draftDir, "measurement", "grid-garment.png");
      fs.writeFileSync(gridPath, "png", { mode: 0o600 });
      const steps = {
        Kategorie: "verified",
        Material: "verified",
        Zustand: "needs_review",
        Maße: "needs_review",
        Paketgröße: "verified",
      };
      fs.writeFileSync(
        path.join(draftDir, "steps.json"),
        JSON.stringify(steps),
        {
          mode: 0o600,
        },
      );
      formState = "missing_size";
      return {
        exitCode: 0,
        stderr:
          "workflow: Kategorie und Basisattribute gesetzt\nworkflow: Kontrollbild gespeichert: " +
          path.join(sandbox, "outside-overlay.png") +
          "\n",
        stdout: JSON.stringify({
          session_dir: draftDir,
          photos_uploaded: 1,
          steps,
          attributes: { colors: ["Blau"] },
          package_size: "Klein",
          pending_measurements: {
            overview_photo: photo1,
            analysis_path: path.join(draftDir, "analysis.json"),
            required_fields: [{ label: "Gesamtlänge" }],
            grid_images: [{ role: "garment", path: gridPath }],
          },
          final_dom: {
            url: "https://www.vinted.de/items/new",
            buttons: [
              {
                data_testid: "media-select-grid-delete-button-0",
                photo_ref: "ref-1",
              },
            ],
            fields: [],
            open_options: [],
          },
        }),
      };
    }

    if (sub[0] === "measure") {
      const overlayIdx = sub.indexOf("--overlay");
      if (overlayIdx >= 0 && sub[overlayIdx + 1]) {
        fs.writeFileSync(sub[overlayIdx + 1]!, "overlay-png-bytes", {
          mode: 0o600,
        });
      }
      return {
        exitCode: 0,
        stderr: "",
        stdout: JSON.stringify({ measurements_cm: { Gesamtlänge: 68 } }),
      };
    }

    if (sub[0] === "bridge-exec" && sub[1] === "auto-measurements") {
      return {
        exitCode: 0,
        stderr: "",
        stdout: JSON.stringify({ filled: ["Gesamtlänge"], missing: [] }),
      };
    }

    if (sub[0] === "bridge-exec" && sub[1] === "auto-attributes") {
      formState = "complete";
      return {
        exitCode: 0,
        stderr: "",
        stdout: JSON.stringify({ size: "M", condition: "Sehr gut" }),
      };
    }

    throw new Error(`Unexpected CLI call in test: ${sub.join(" ")}`);
  };

  const models = createModels();
  const faux = fauxProvider({
    provider: "test-vinted",
    models: [{ id: "m1", input: ["text"] }],
  });
  models.setProvider(faux.provider);

  faux.setResponses([
    // Turn 1: call vinted_create + vinted_measure_and_fill, leaving Größe/Zustand open so auto-correction fires!
    (ctx) => {
      const firstUser = JSON.stringify(ctx.messages);
      promptsSeenByModel.push(firstUser);
      return fauxAssistantMessage(
        [
          fauxToolCall("vinted_create", {
            photos: ["photo-1"],
            title: "COS Shirt Blau",
            description: "Schönes Oberteil",
            price: "18",
            confirmed: ["price"],
          }),
        ],
        { stopReason: "toolUse" },
      );
    },
    fauxAssistantMessage(
      [
        fauxToolCall("vinted_measure_and_fill", {
          ruler_marks: [
            { cm: 0, at: [10, 10] },
            { cm: 20, at: [10, 210] },
          ],
          spans: [{ label: "Gesamtlänge", from: [50, 20], to: [50, 240] }],
        }),
      ],
      { stopReason: "toolUse" },
    ),
    fauxAssistantMessage([fauxText("Erster Entwurf erstellt.")]),
    // Automatic correction round triggered by VintedSession because Größe + Zustand were open:
    fauxAssistantMessage(
      [
        fauxToolCall("vinted_update_attributes", {
          size: "M",
          condition: "Sehr gut",
        }),
      ],
      { stopReason: "toolUse" },
    ),
    fauxAssistantMessage([
      fauxText(
        "Größe M und Zustand Sehr gut (geschätzt – bitte prüfen) ergänzt.",
      ),
    ]),
    // Follow-up user turn:
    fauxAssistantMessage([fauxText("Rückfrage beantwortet!")]),
  ]);

  const terminalLogs: string[] = [];
  const session = await VintedSession.open({
    repoRoot,
    photos: [photo1],
    price: "18",
    notes: "Locker geschnitten, dunkelblau",
    bridgeUrl: "http://127.0.0.1:49999",
    bridgePairing: "paired-test-token",
    draftsDir,
    workDir: draftsDir,
    provider: "test-vinted",
    modelId: "m1",
    models,
    runner,
    onLog: (line) => terminalLogs.push(line),
  });
  t.after(() => session.close());

  const uiUpdates: string[] = [];
  const uiWatch = await session.watchUiState(BACKGROUND_CONTEXT);
  t.after(() => uiWatch.stop());
  uiWatch.start(async (call) => {
    if (call.kind === "value") uiUpdates.push(call.value.status);
  });

  const status = await session.runInitialTurn();
  const ui = await session.snapshotUiState(BACKGROUND_CONTEXT);
  assert.equal(status, "verified", JSON.stringify(ui, null, 2));
  assert.match(promptsSeenByModel[0] ?? "", /Locker geschnitten, dunkelblau/);
  assert.match(promptsSeenByModel[0] ?? "", /Wunschpreis: 18 €/);
  assert.equal(ui.status, "verified");
  assert.equal(ui.draftId, "draft-test01");
  assert.deepEqual(ui.openFields, []);
  assert.equal(ui.hasOverlay, true);
  assert.match(ui.reviewNotice ?? "", /geschätzt – bitte prüfen/);
  assert.equal(ui.sources.Maße, "measured");
  assert.equal(ui.sources.Zustand, "estimated");
  assert.ok(
    terminalLogs.some((l) => l.includes("Agent plant nächsten Schritt")),
    "Expected model planning lines in terminal onLog",
  );
  assert.ok(
    terminalLogs.some((l) => l.includes("Nachprüfung:")),
    "Expected correction notice in terminal onLog",
  );
  assert.ok(
    terminalLogs.some(
      (l) => l.includes("Lauf abgeschlossen") && l.includes("draft-test01"),
    ),
    "Expected completion summary in terminal onLog",
  );
  assert.ok(
    terminalLogs.some((l) => l.includes("[Formularprüfung]")),
    "Expected final verdict in terminal onLog",
  );

  const overlay = session.overlayPath();
  assert.ok(overlay && fs.existsSync(overlay));
  assert.equal(fs.readFileSync(overlay, "utf8"), "overlay-png-bytes");

  // Follow-up submission keeps the verified state intact and appends to the durable conversation.
  const followStatus = await session.submitFollowUp("Passt alles so?");
  assert.equal(followStatus, "verified");
  assert.ok(uiUpdates.includes("running"));
  assert.ok(uiUpdates.includes("correcting"));
  assert.ok(uiUpdates.includes("verified"));

  // Closing releases agent.lock in the draft folder.
  const lockFile = path.join(draftDir, "agent.lock");
  assert.equal(fs.existsSync(lockFile), true);
  await session.close();
  assert.equal(fs.existsSync(lockFile), false);
});

test("VintedSession.abort terminates active vinted-draft child processes immediately", async (t) => {
  const sandbox = makeTestTempDir("session-abort-");
  const previousHome = process.env.HOME;
  process.env.HOME = sandbox;
  t.after(() => {
    process.env.HOME = previousHome;
    fs.rmSync(sandbox, { recursive: true, force: true });
  });

  const fakeTokenDir = path.join(sandbox, ".local/state/auto-vinted");
  fs.mkdirSync(fakeTokenDir, { recursive: true, mode: 0o700 });
  fs.writeFileSync(path.join(fakeTokenDir, "bridge.token"), "d".repeat(64), {
    mode: 0o600,
  });

  const draftsDir = path.join(sandbox, "drafts");
  fs.mkdirSync(draftsDir, { recursive: true, mode: 0o700 });
  const photo1 = path.join(sandbox, "shirt.jpg");
  fs.writeFileSync(photo1, "jpeg", { mode: 0o600 });

  const pidFile = path.join(sandbox, "create-child.pid");
  const fakeBinary = path.join(sandbox, "fake-vinted-draft.mjs");
  fs.writeFileSync(
    fakeBinary,
    `#!${process.execPath}
import fs from "node:fs";
const args = process.argv.slice(2);
if (args[0] === "bridge-exec") {
  process.stdout.write(JSON.stringify({
    detail: "DOM ausgelesen (draft-v2)",
    snapshot: { url: "https://www.vinted.de/items/new", fields: [], buttons: [], open_options: [], overlays: [] },
    open_fields: []
  }));
  process.exit(0);
}
if (args[0] === "create") {
  fs.writeFileSync(${JSON.stringify(pidFile)}, String(process.pid));
  setInterval(() => {}, 1000);
}
`,
    { mode: 0o700 },
  );

  const models = createModels();
  const faux = fauxProvider({
    provider: "abort-test",
    models: [{ id: "m1", input: ["text"] }],
  });
  models.setProvider(faux.provider);
  faux.setResponses([
    fauxAssistantMessage(
      [
        fauxToolCall("vinted_create", {
          photos: ["photo-1"],
          title: "Shirt",
          description: "Test",
          price: "10",
        }),
      ],
      { stopReason: "toolUse" },
    ),
    fauxAssistantMessage([fauxText("Abgebrochen")]),
  ]);

  const session = await VintedSession.open({
    repoRoot,
    photos: [photo1],
    price: "10",
    binaryPath: fakeBinary,
    draftsDir,
    workDir: draftsDir,
    provider: "abort-test",
    modelId: "m1",
    models,
  });
  t.after(() => session.close());

  const turnPromise = session.runInitialTurn();

  // Wait for the child `create` process to start and record its PID.
  const deadline = Date.now() + 5_000;
  while (!fs.existsSync(pidFile)) {
    if (Date.now() > deadline) throw new Error("Child process did not start");
    await new Promise((r) => setTimeout(r, 25));
  }
  const childPid = Number(fs.readFileSync(pidFile, "utf8").trim());
  assert.ok(Number.isInteger(childPid) && childPid > 0);

  const startedAbort = Date.now();
  await session.abort();
  await turnPromise;
  assert.ok(
    Date.now() - startedAbort < 2_500,
    "abort() should kill child quickly",
  );

  // Verify the child process is completely gone (`ESRCH`).
  let alive = true;
  try {
    process.kill(childPid, 0);
  } catch {
    alive = false;
  }
  assert.equal(alive, false, "Spawned vinted-draft child must be terminated");
});
