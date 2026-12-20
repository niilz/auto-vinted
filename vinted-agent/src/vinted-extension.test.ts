import assert from "node:assert/strict";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { test } from "node:test";
import { BACKGROUND_CONTEXT } from "@earendil-works/chord/context";
import { createModels } from "@earendil-works/pi-ai/models";
import {
  fauxAssistantMessage,
  fauxProvider,
  fauxText,
  fauxToolCall,
} from "@earendil-works/pi-ai/providers/faux";
import {
  AssistantEntry,
  createRegistry,
  Harness,
  MemoryStorage,
} from "@earendil-works/pi-durable";
import { openNodeSqliteStorage } from "@earendil-works/pi-durable/storage/sqlite/node";
import { PiAuthFileCredentialStore } from "./auth.js";
import {
  createVintedExtension,
  type VintedCliRunner,
} from "./vinted-extension.js";

test("agent accepts only registered photo IDs, never paths", () => {
  const photos = new PhotoRegistry(["/input/shirt.jpg"]);
  assert.equal(photos.original("photo-1"), "/input/shirt.jpg");
  for (const id of ["../other", "/input/shirt.jpg", "grid-1", "photo-2"])
    assert.throws(() => photos.original(id));
});

import { PhotoRegistry } from "./photos.js";
import { DraftBinding } from "./resume.js";

test("resumed draft discovers late measurements and persists partial attribute success without another upload", async (t) => {
  const home = fs.mkdtempSync(path.resolve("../tmp/late-grid-"));
  t.after(() => fs.rmSync(home, { recursive: true, force: true }));
  const dir = path.join(home, "draft-jeans");
  fs.mkdirSync(dir);
  const photo = path.join(home, "jeans.jpg");
  fs.writeFileSync(photo, "test");
  fs.writeFileSync(path.join(dir, "analysis.json"), "{}");
  fs.writeFileSync(path.join(dir, "state.json"), '"awaiting_review"');
  const snapshot = {
    url: "https://www.vinted.de/items/new",
    buttons: [
      { data_testid: "media-select-grid-delete-button-0", photo_ref: "a" },
    ],
    fields: [{ data_testid: "measurement-waist--input", label: "Bundweite" }],
  };
  fs.writeFileSync(
    path.join(dir, "steps.json"),
    JSON.stringify({
      Kategorie: "needs_review",
      Attribute: "blocked",
      Maße: "blocked",
      Zustand: "needs_review",
      Paketgröße: "needs_review",
    }),
  );
  const original = new DraftBinding(home);
  original.begin(dir, [photo], snapshot, 1, "paired");
  original.release();
  const binding = DraftBinding.restore(home, "draft-jeans", [photo], "paired");
  t.after(() => binding.release());
  const calls: string[][] = [];
  const runner: VintedCliRunner = async (args) => {
    calls.push([...args]);
    if (args[1] === "inspect" && calls.length === 1)
      return {
        exitCode: 0,
        stderr: "",
        stdout: JSON.stringify({
          snapshot: {
            ...snapshot,
            open_options: [{ id: "catalog-suggestion-77" }],
          },
        }),
      };
    if (args[1] === "click")
      return {
        exitCode: 0,
        stderr: "",
        stdout: JSON.stringify({
          snapshot: {
            ...snapshot,
            buttons: [
              ...snapshot.buttons,
              { data_testid: "catalog-select-dropdown-input", label: "Jeans" },
            ],
          },
        }),
      };
    if (args[1] === "auto-attributes")
      return {
        exitCode: 0,
        stderr: "",
        stdout: JSON.stringify({ size: "S", condition: "Sehr gut" }),
      };
    if (args[1] === "package-size") {
      assert.equal(binding.steps().Zustand, "verified");
      return {
        exitCode: 0,
        stderr: "",
        stdout: JSON.stringify({
          package_size: null,
          package_size_error: "unavailable",
          available_package_sizes: ["Mittel", "Groß"],
        }),
      };
    }
    const response =
      args[0] === "grid"
        ? [
            {
              role: "garment",
              path: path.join(dir, "measurement", "grid-garment.png"),
            },
          ]
        : { snapshot, open_fields: [{ target: "measurement-waist--input" }] };
    return { stdout: JSON.stringify(response), exitCode: 0, stderr: "" };
  };
  const ext = createVintedExtension({
    repoRoot: path.resolve(".."),
    photos: [photo],
    binding,
    runner,
    workDir: home,
  });
  const context = BACKGROUND_CONTEXT;
  const registry = createRegistry();
  registry.install(ext);
  const models = createModels();
  const faux = fauxProvider({
    provider: "resume",
    models: [{ id: "one", input: ["text"] }],
  });
  models.setProvider(faux.provider);
  faux.setResponses([
    fauxAssistantMessage(
      [
        fauxToolCall("vinted_create", {
          photos: ["photo-1"],
          title: "Jeans",
          description: "Blau",
          price: "12",
        }),
      ],
      { stopReason: "toolUse" },
    ),
    fauxAssistantMessage(
      [fauxToolCall("vinted_form_field", { target: "catalog-suggestion-77" })],
      { stopReason: "toolUse" },
    ),
    ...Array.from({ length: 2 }, () =>
      fauxAssistantMessage([fauxToolCall("vinted_inspect", {})], {
        stopReason: "toolUse",
      }),
    ),
    fauxAssistantMessage(
      [
        fauxToolCall("vinted_update_attributes", {
          size: "S",
          condition: "Sehr gut",
          package_size: "Klein",
        }),
      ],
      { stopReason: "toolUse" },
    ),
    fauxAssistantMessage([fauxText("Maße offen")]),
  ]);
  const harness = await Harness.open(
    new MemoryStorage(),
    { models, registry },
    context,
  );
  t.after(() => harness.close(context));
  const root = await harness.root(context, {
    agent: { model: { provider: "resume", modelId: "one" }, extensions: [ext] },
  });
  const sub = await root.submit(
    { type: "input", content: "Fortsetzen" },
    context,
  );
  const settled = await sub.wait(context);
  assert.equal(settled.status, "done");
  assert.equal(settled.type, "input");
  const history = await root.entries({}, 40, undefined, context);
  assert.match(JSON.stringify(history.items), /available_package_sizes/);
  assert.deepEqual(
    calls.map((c) => c[0]),
    [
      "bridge-exec",
      "bridge-exec",
      "bridge-exec",
      "grid",
      "bridge-exec",
      "bridge-exec",
      "bridge-exec",
      "bridge-exec",
      "bridge-exec",
    ],
  );
  assert.deepEqual(binding.steps(), {
    Kategorie: "verified",
    Maße: "blocked",
    Zustand: "verified",
    Größe: "verified",
    Paketgröße: "needs_review",
  });
  const gridCall = calls[3];
  assert.ok(gridCall);
  assert.equal(gridCall[1], photo);
  assert.equal(gridCall.at(-1), path.join(dir, "measurement"));
  assert.equal(
    JSON.parse(fs.readFileSync(path.join(dir, "state.json"), "utf8")),
    "awaiting_measurements",
  );
});

test("PiAuthFileCredentialStore reads and aliases openai OAuth from auth.json", async () => {
  const tmpRoot = path.resolve(process.cwd(), "..", "tmp");
  fs.mkdirSync(tmpRoot, { recursive: true });
  const dir = fs.mkdtempSync(path.join(tmpRoot, "pi-auth-test-"));
  try {
    const authFile = path.join(dir, "auth.json");
    fs.writeFileSync(
      authFile,
      JSON.stringify({
        openai: {
          type: "oauth",
          access: "test-access",
          refresh: "test-refresh",
          expires: Date.now() + 60_000,
        },
      }),
    );

    const store = new PiAuthFileCredentialStore(authFile);
    const direct = await store.read("openai");
    assert.equal(direct?.type, "oauth");
    // `openai-codex` seamlessly falls back to `openai` OAuth stored by `pi`.
    const aliased = await store.read("openai-codex");
    assert.equal(aliased?.type, "oauth");
    await assert.rejects(
      store.modify("openai", async () => {
        throw new Error("refresh failed");
      }),
    );
    await store.modify("openai", async (current) => current);
    if (process.platform !== "win32")
      assert.equal(fs.statSync(authFile).mode & 0o777, 0o600);
    await assert.rejects(
      store.modify("openai", async (current) => {
        fs.writeFileSync(authFile, "{}");
        return current;
      }),
      /geändert/,
    );
    assert.deepEqual(JSON.parse(fs.readFileSync(authFile, "utf8")), {});
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("durable harness orchestrates vinted_create and vinted_measure_and_fill with SQLite persistence", async () => {
  const context = BACKGROUND_CONTEXT;
  const tmpRoot = path.resolve(process.cwd(), "..", "tmp");
  fs.mkdirSync(tmpRoot, { recursive: true });
  const dir = fs.mkdtempSync(path.join(tmpRoot, "vinted-agent-test-"));
  const dbPath = path.join(dir, "session.sqlite");
  const sessionDir = fs.mkdtempSync(path.join(dir, "draft-"));
  const invoked: string[][] = [];

  const fakeRunner: VintedCliRunner = async (args) => {
    invoked.push([...args]);
    if (args[0] === "create") {
      return {
        exitCode: 0,
        stdout: JSON.stringify({
          session_dir: sessionDir,
          photos_uploaded: 2,
          text_fields_filled: ["Titel", "Beschreibung", "Preis"],
          pending_measurements: {
            overview_photo: "../tmp/cos.jpg",
            analysis_path: path.join(sessionDir, "analysis.json"),
            required_fields: [
              {
                target_id: "measurement-width--input",
                key: "width",
                display_name: "Schulterweite",
                current_value: null,
              },
            ],
            grid_images: [
              {
                role: "ruler_top",
                path: path.join(
                  sessionDir,
                  "measurement",
                  "grid-ruler-top.png",
                ),
              },
              {
                role: "ruler_bottom",
                path: path.join(
                  sessionDir,
                  "measurement",
                  "grid-ruler-bottom.png",
                ),
              },
              {
                role: "garment",
                path: path.join(sessionDir, "measurement", "grid-garment.png"),
                crop_box: [0, 0, 1000, 800],
                major_step_px: 100,
              },
            ],
          },
          warnings: ["Kein eindeutiges Größen-Etikett auf den Fotos erkannt."],
        }),
        stderr: "",
      };
    }
    if (args[0] === "measure") {
      return {
        exitCode: 0,
        stdout: JSON.stringify({
          px_per_cm: 27.72,
          measurements: [{ label: "Schulterweite", value_cm: 42.2 }],
          warnings: [],
        }),
        stderr: "",
      };
    }
    if (args[0] === "bridge-exec" && args[1] === "auto-measurements") {
      return {
        exitCode: 0,
        stdout: JSON.stringify({
          filled: [
            {
              target_id: "measurement-width--input",
              display_name: "Schulterweite",
              entered_value: "42",
            },
          ],
          missing: [],
          warnings: [],
        }),
        stderr: "",
      };
    }
    return {
      exitCode: 1,
      stdout: "",
      stderr: `unexpected cmd: ${args.join(" ")}`,
    };
  };

  try {
    const models = createModels();
    const faux = fauxProvider({
      provider: "faux-vinted",
      models: [{ id: "faux-vision", input: ["text", "image"] }],
    });
    models.setProvider(faux.provider);
    faux.setResponses([
      fauxAssistantMessage(
        [
          fauxToolCall("vinted_create", {
            photos: ["photo-1", "photo-2"],
            title: "COS Herren Langarmshirt in Dunkelgrün",
            description: "✅ Material: 96 % Baumwolle, 4 % Elasthan",
            price: "18",
          }),
        ],
        { stopReason: "toolUse" },
      ),
      fauxAssistantMessage(
        [
          fauxToolCall("vinted_measure_and_fill", {
            ruler_marks: [
              { cm: 10, at: [1440, 534] },
              { cm: 60, at: [2826, 512] },
            ],
            spans: [
              { label: "Schulterweite", from: [1415, 895], to: [2585, 920] },
            ],
          }),
        ],
        { stopReason: "toolUse" },
      ),
      fauxAssistantMessage([
        fauxText(
          "Entwurf ist fertig (Schulterweite 42 cm eingetragen). Bitte noch Größe und Zustand angeben.",
        ),
      ]),
    ]);

    const ext = createVintedExtension({
      repoRoot: path.resolve(process.cwd(), ".."),
      workDir: dir,
      photos: ["/input/cos.jpg", "/input/label.jpg"],
      runner: fakeRunner,
    });
    const registry = createRegistry();
    registry.install(ext);

    const storage = await openNodeSqliteStorage(dbPath);
    const harness = await Harness.open(storage, { models, registry }, context);
    const root = await harness.root(context, {
      agent: {
        model: { provider: "faux-vinted", modelId: "faux-vision" },
        extensions: [ext],
      },
    });

    const sub = await root.submit(
      { type: "input", content: "Erstelle einen Entwurf für meine Fotos." },
      context,
    );
    const settled = await sub.wait(context);
    assert.equal(settled.status, "done");
    assert.equal(settled.type, "input");

    const answer = await root.commit(
      (tx) => tx.entry(AssistantEntry, settled.answer),
      context,
    );
    const textBlock = (answer?.model ?? [])
      .flatMap((msg) => (msg.role === "assistant" ? msg.content : []))
      .find((b) => b.type === "text");
    assert.ok(textBlock && textBlock.type === "text");
    assert.match(textBlock.text, /Schulterweite 42 cm/);

    // Verify exact Rust CLI invocations (create -> measure -> auto-measurements).
    assert.equal(invoked.length, 3);
    const [createCmd, measureCmd, autoMeasCmd] = invoked;
    assert.ok(createCmd && measureCmd && autoMeasCmd);
    assert.equal(createCmd[0], "create");
    assert.ok(createCmd.includes("--root"));
    assert.ok(createCmd.includes("/input/cos.jpg"));
    assert.equal(measureCmd[1], "/input/cos.jpg");
    assert.ok(!createCmd.includes("--save-draft"));
    assert.equal(measureCmd[0], "measure");
    assert.equal(measureCmd[2], path.join(sessionDir, "analysis.json"));
    assert.ok(measureCmd.at(-1)?.startsWith(sessionDir + path.sep));
    assert.deepEqual(autoMeasCmd.slice(0, 2), [
      "bridge-exec",
      "auto-measurements",
    ]);

    const usage = await harness.usage(context);
    assert.ok(usage.models["faux-vinted/faux-vision"]);
    await harness.close(context);

    // Reopen SQLite storage to verify durable transcript survives restart.
    const storage2 = await openNodeSqliteStorage(dbPath);
    const harness2 = await Harness.open(
      storage2,
      { models, registry },
      context,
    );
    const root2 = await harness2.root(context);
    const restored = await root2.commit(
      (tx) => tx.entry(AssistantEntry, settled.answer),
      context,
    );
    assert.ok(restored, "durable assistant entry must persist across reopen");
    await harness2.close(context);
  } finally {
    fs.rmSync(dir, { recursive: true, force: true });
  }
});

test("vinted_update_attributes never exposes publish button", async () => {
  const context = BACKGROUND_CONTEXT;
  const invoked: string[][] = [];
  const fakeRunner: VintedCliRunner = async (args) => {
    invoked.push([...args]);
    return { exitCode: 0, stdout: '{"ok":true}', stderr: "" };
  };

  const models = createModels();
  const faux = fauxProvider({
    provider: "faux-attr",
    models: [{ id: "faux-1", input: ["text"] }],
  });
  models.setProvider(faux.provider);
  faux.setResponses([
    fauxAssistantMessage(
      [fauxToolCall("vinted_update_attributes", { size: "L" })],
      { stopReason: "toolUse" },
    ),
    fauxAssistantMessage(
      [
        fauxToolCall("vinted_create", {
          photos: ["photo-1"],
          title: "Shirt",
          description: "Blau",
          price: "12",
        }),
      ],
      { stopReason: "toolUse" },
    ),
    fauxAssistantMessage(
      [
        fauxToolCall("vinted_update_attributes", {
          size: "M",
          condition: "Sehr gut",
          package_size: "Mittel",
        }),
      ],
      { stopReason: "toolUse" },
    ),
    fauxAssistantMessage([
      fauxText("Größe M, Zustand Sehr gut und Paketgröße Mittel gesetzt."),
    ]),
  ]);

  const ext = createVintedExtension({
    repoRoot: path.resolve(process.cwd(), ".."),
    price: "18",
    photos: ["/input/shirt.jpg"],
    runner: fakeRunner,
  });
  const registry = createRegistry();
  registry.install(ext);

  const harness = await Harness.open(
    new MemoryStorage(),
    { models, registry },
    context,
  );
  const root = await harness.root(context, {
    agent: {
      model: { provider: "faux-attr", modelId: "faux-1" },
      extensions: [ext],
    },
  });
  const sub = await root.submit(
    { type: "input", content: "Größe M, Zustand Sehr gut, Paket Mittel" },
    context,
  );
  const settled = await sub.wait(context);
  assert.equal(settled.status, "done");
  assert.equal(invoked.length, 3);
  const createCmd = invoked[0];
  assert.ok(createCmd);
  assert.equal(createCmd[0], "create");
  assert.equal(createCmd[createCmd.indexOf("--price") + 1], "18");
  assert.deepEqual(invoked[1], [
    "bridge-exec",
    "auto-attributes",
    "--size",
    "M",
    "--condition",
    "Sehr gut",
  ]);
  assert.deepEqual(invoked[2], ["bridge-exec", "package-size", "Mittel"]);
  await harness.close(context);
});

test("partial failure in vinted_create blocks re-create but unlocks live repair tools", async () => {
  const context = BACKGROUND_CONTEXT;
  const invoked: string[][] = [];
  const fakeRunner: VintedCliRunner = async (args) => {
    invoked.push([...args]);
    if (args[0] === "create") {
      return {
        exitCode: 1,
        stdout: "",
        stderr: "Bridge-Befehl fehlgeschlagen",
      };
    }
    if (args[0] === "bridge-exec" && args[1] === "inspect") {
      return {
        exitCode: 0,
        stdout: JSON.stringify({
          snapshot: {
            url: "https://www.vinted.de/items/new",
            buttons: [
              {
                data_testid: "media-select-grid-delete-button-0",
                photo_ref: "ref-1",
              },
            ],
            fields: [{ data_testid: "title--input", value: "COS Shirt" }],
          },
        }),
        stderr: "",
      };
    }
    if (args[0] === "bridge-exec" && args[1] === "auto-attributes") {
      return {
        exitCode: 0,
        stdout: JSON.stringify({ size: "M", warnings: [] }),
        stderr: "",
      };
    }
    return { exitCode: 1, stdout: "", stderr: "unexpected" };
  };

  const models = createModels();
  const faux = fauxProvider({
    provider: "faux-partial",
    models: [{ id: "faux-1", input: ["text"] }],
  });
  models.setProvider(faux.provider);
  faux.setResponses([
    fauxAssistantMessage(
      [
        fauxToolCall("vinted_create", {
          photos: ["photo-1"],
          title: "COS Shirt",
          description: "Baumwolle",
          price: "18",
        }),
      ],
      { stopReason: "toolUse" },
    ),
    fauxAssistantMessage(
      [
        fauxToolCall("vinted_create", {
          photos: ["photo-1"],
          title: "COS Shirt",
          description: "Baumwolle",
          price: "18",
        }),
      ],
      { stopReason: "toolUse" },
    ),
    fauxAssistantMessage(
      [
        fauxToolCall("vinted_update_attributes", {
          size: "M",
        }),
      ],
      { stopReason: "toolUse" },
    ),
    fauxAssistantMessage([fauxText("Größe M live nachgetragen.")]),
  ]);

  const ext = createVintedExtension({
    repoRoot: path.resolve(process.cwd(), ".."),
    price: "18",
    photos: ["/input/shirt.jpg"],
    runner: fakeRunner,
  });
  const registry = createRegistry();
  registry.install(ext);

  const harness = await Harness.open(
    new MemoryStorage(),
    { models, registry },
    context,
  );
  const root = await harness.root(context, {
    agent: {
      model: { provider: "faux-partial", modelId: "faux-1" },
      extensions: [ext],
    },
  });
  const sub = await root.submit(
    { type: "input", content: "Bitte Entwurf erstellen" },
    context,
  );
  const settled = await sub.wait(context);
  assert.equal(settled.status, "done");
  // First create failed -> inspect ran -> second create was blocked (no second CLI call) -> auto-attributes succeeded.
  assert.equal(
    invoked.filter((cmd) => cmd[0] === "create").length,
    1,
    "vinted_create must not run a second time after partial browser mutation",
  );
  assert.ok(
    invoked.some(
      (cmd) => cmd[0] === "bridge-exec" && cmd[1] === "auto-attributes",
    ),
    "live repair tool must be unlocked in partial state",
  );
  await harness.close(context);
});

test("isEmptyDraftSnapshot treats filled fields or dropdown buttons as occupied and ignores empty file input", async () => {
  const { isEmptyDraftSnapshot } = await import("./snapshot.js");
  // Truly empty form including `<input type="file">` reporting "0 files".
  assert.equal(
    isEmptyDraftSnapshot({
      fields: [
        { input_type: "file", value: "0 files" },
        { data_testid: "title--input", value: "" },
      ],
      buttons: [{ data_testid: "catalog-select-dropdown-input", value: "" }],
    }),
    true,
  );
  // Text field filled without any uploaded photos -> NOT empty.
  assert.equal(
    isEmptyDraftSnapshot({
      fields: [
        { input_type: "file", value: "0 files" },
        { data_testid: "title--input", value: "COS Langarmshirt" },
      ],
      buttons: [],
    }),
    false,
  );
  // Dropdown trigger button populated without any uploaded photos -> NOT empty.
  assert.equal(
    isEmptyDraftSnapshot({
      fields: [],
      buttons: [
        { data_testid: "catalog-select-dropdown-input", value: "T-Shirts" },
      ],
    }),
    false,
  );
});

test("preflight failure on empty form resets to idle and allows retrying vinted_create", async () => {
  const context = BACKGROUND_CONTEXT;
  let createAttempts = 0;
  const fakeRunner: VintedCliRunner = async (args) => {
    if (args[0] === "create") {
      createAttempts++;
      if (createAttempts === 1) {
        return { exitCode: 1, stdout: "", stderr: "Bridge-Schlüssel fehlt" };
      }
      return {
        exitCode: 0,
        stdout: JSON.stringify({ photos_uploaded: 1, warnings: [] }),
        stderr: "",
      };
    }
    if (args[0] === "bridge-exec" && args[1] === "inspect") {
      return {
        exitCode: 0,
        stdout: JSON.stringify({
          snapshot: {
            url: "https://www.vinted.de/items/new",
            buttons: [],
            fields: [{ input_type: "file", value: "0 files" }],
          },
        }),
        stderr: "",
      };
    }
    return { exitCode: 1, stdout: "", stderr: "unexpected" };
  };

  const models = createModels();
  const faux = fauxProvider({
    provider: "faux-retry",
    models: [{ id: "faux-1", input: ["text"] }],
  });
  models.setProvider(faux.provider);
  faux.setResponses([
    fauxAssistantMessage(
      [
        fauxToolCall("vinted_create", {
          photos: ["photo-1"],
          title: "COS Shirt",
          description: "Baumwolle",
          price: "18",
        }),
      ],
      { stopReason: "toolUse" },
    ),
    fauxAssistantMessage(
      [
        fauxToolCall("vinted_create", {
          photos: ["photo-1"],
          title: "COS Shirt",
          description: "Baumwolle",
          price: "18",
        }),
      ],
      { stopReason: "toolUse" },
    ),
    fauxAssistantMessage([fauxText("Zweiter Versuch erfolgreich.")]),
  ]);

  const ext = createVintedExtension({
    repoRoot: path.resolve(process.cwd(), ".."),
    price: "18",
    photos: ["/input/shirt.jpg"],
    runner: fakeRunner,
  });
  const registry = createRegistry();
  registry.install(ext);
  const harness = await Harness.open(
    new MemoryStorage(),
    { models, registry },
    context,
  );
  const root = await harness.root(context, {
    agent: {
      model: { provider: "faux-retry", modelId: "faux-1" },
      extensions: [ext],
    },
  });
  const sub = await root.submit(
    { type: "input", content: "Bitte Entwurf erstellen" },
    context,
  );
  const settled = await sub.wait(context);
  assert.equal(settled.status, "done");
  assert.equal(
    createAttempts,
    2,
    "empty form after preflight error must reset to idle and allow retry",
  );
  await harness.close(context);
});

for (const recover of [false, true])
  test(
    recover
      ? "agent picks a known category once and continues without replaying create"
      : "partial failure after photo upload with new draft dir binds resume metadata",
    async () => {
      const context = BACKGROUND_CONTEXT;
      const workDir = fs.mkdtempSync(
        path.join(path.resolve(process.cwd(), "..", "tmp"), "partial-bind-"),
      );
      const photo = path.join(workDir, "shirt.jpg");
      fs.writeFileSync(photo, "stub-jpeg");
      let begunDir: string | undefined;
      let begunPhotos: number | undefined;
      const bindingState: {
        dir?: string;
        runId: string;
        begin: (
          dir: string,
          files: string[],
          dom: unknown,
          count: number,
        ) => void;
        check: () => void;
        confirm: () => void;
      } = {
        dir: undefined,
        runId: "test-run-1",
        begin(dir, _files, _dom, count) {
          begunDir = dir;
          begunPhotos = count;
          bindingState.dir = dir;
        },
        check() {},
        confirm() {},
      };
      const fakeBinding =
        bindingState as unknown as import("./resume.js").DraftBinding;

      // Ensure token file exists for `pairing()` (or skip if missing).
      const tokenFile = path.join(
        os.homedir(),
        ".local/state/auto-vinted/bridge.token",
      );
      const hadToken = fs.existsSync(tokenFile);
      if (!hadToken) {
        fs.mkdirSync(path.dirname(tokenFile), { recursive: true, mode: 0o700 });
        fs.writeFileSync(tokenFile, "0".repeat(64), { mode: 0o600 });
      }

      try {
        const createdSession = path.join(workDir, "draft-partial-1");
        const calls: string[][] = [];
        const route = [
          { id: "catalog-1", label: "Herren", is_leaf: false },
          { id: "catalog-2", label: "Shirts", is_leaf: true },
        ];
        const fakeRunner: VintedCliRunner = async (args) => {
          if (args[0] === "create") {
            fs.mkdirSync(createdSession, { recursive: true, mode: 0o700 });
            calls.push([...args]);
            if (recover)
              return {
                exitCode: 0,
                stderr: "",
                stdout: JSON.stringify({
                  session_dir: createdSession,
                  photos_uploaded: calls.length === 1 ? 1 : 0,
                  steps: { Kategorie: "needs_review", Material: "blocked" },
                  category_candidates: [route],
                }),
              };
            return {
              exitCode: 1,
              stdout: "",
              stderr: "Bridge-Befehl fehlgeschlagen",
            };
          }
          if (args[0] === "bridge-exec" && args[1] === "inspect") {
            return {
              exitCode: 0,
              stdout: JSON.stringify({
                snapshot: {
                  url: "https://www.vinted.de/items/new",
                  buttons: [
                    {
                      data_testid: "media-select-grid-delete-button-0",
                      photo_ref: "ref-1",
                    },
                  ],
                  fields: [{ data_testid: "title--input", value: "COS Shirt" }],
                },
              }),
              stderr: "",
            };
          }
          return { exitCode: 1, stdout: "", stderr: "unexpected" };
        };

        const models = createModels();
        const faux = fauxProvider({
          provider: "faux-bind",
          models: [{ id: "faux-1", input: ["text"] }],
        });
        models.setProvider(faux.provider);
        faux.setResponses([
          fauxAssistantMessage(
            [
              fauxToolCall("vinted_create", {
                photos: ["photo-1"],
                title: "COS Shirt",
                description: "Baumwolle",
                price: "18",
              }),
            ],
            { stopReason: "toolUse" },
          ),
          ...(recover
            ? [0, 1, 1].map((candidate) =>
                fauxAssistantMessage(
                  [fauxToolCall("vinted_choose_category", { candidate })],
                  { stopReason: "toolUse" },
                ),
              )
            : []),
          fauxAssistantMessage([fauxText("Teilsitzung gebunden.")]),
        ]);

        const ext = createVintedExtension({
          repoRoot: path.resolve(process.cwd(), ".."),
          workDir,
          price: "18",
          photos: [photo],
          binding: fakeBinding,
          runner: fakeRunner,
        });
        const registry = createRegistry();
        registry.install(ext);
        const harness = await Harness.open(
          new MemoryStorage(),
          { models, registry },
          context,
        );
        const root = await harness.root(context, {
          agent: {
            model: { provider: "faux-bind", modelId: "faux-1" },
            extensions: [ext],
          },
        });
        const sub = await root.submit(
          { type: "input", content: "Bitte Entwurf erstellen" },
          context,
        );
        const settled = await sub.wait(context);
        assert.equal(settled.status, "done");
        assert.equal(begunDir, createdSession);
        assert.equal(begunPhotos, 1);
        if (recover) {
          assert.equal(calls.length, 2);
          assert.deepEqual(calls[1], [
            "create",
            "--after-category",
            createdSession,
            "--selected-category",
            "Shirts",
            "--photo",
            photo,
            "--category-route",
            JSON.stringify(route),
          ]);
        }
        await harness.close(context);
      } finally {
        fs.rmSync(workDir, { recursive: true, force: true });
        if (!hadToken) fs.rmSync(tokenFile, { force: true });
      }
    },
  );
