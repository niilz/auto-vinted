import assert from "node:assert/strict";
import test from "node:test";
import { extractRelativeLinks } from "./check-markdown-links.mjs";

test("extractRelativeLinks returns relative paths and strips anchors/queries", () => {
  const md = [
    "See [Architektur](vinted-draft/ARCHITEKTUR.md#datenfluss).",
    'Also ![Diagram](docs/diagram.png?raw=1) and [Titled](README.md "home").',
    "And [Spaced](<docs/my file.md>).",
  ].join("\n");

  assert.deepEqual(extractRelativeLinks(md), [
    "vinted-draft/ARCHITEKTUR.md",
    "docs/diagram.png",
    "README.md",
    "docs/my file.md",
  ]);
});

test("extractRelativeLinks ignores URLs, anchors, and code blocks", () => {
  const md = [
    "External [link](https://example.com/a) and [mail](mailto:test@example.com).",
    "Local [anchor](#section) and inline `[ignored](nope.md)`.",
    "```md",
    "[also-ignored](missing.md)",
    "```",
    "[kept](docs/checks.md)",
  ].join("\n");

  assert.deepEqual(extractRelativeLinks(md), ["docs/checks.md"]);
});
