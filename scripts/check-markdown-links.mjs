#!/usr/bin/env node
// Verifies that relative Markdown links in tracked *.md files point to existing
// files in the repository. Runs offline with zero external dependencies.

import { execFileSync } from "node:child_process";
import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";

const IGNORED_SCHEMES = /^(?:[a-z][a-z0-9+.-]*:|\/\/)/i;

/**
 * Removes fenced code blocks and inline code spans so link-like syntax inside
 * examples is not treated as a real Markdown link.
 */
function stripCode(markdown) {
  return markdown
    .replace(/^(`{3,}|~{3,})[^\n]*\n[\s\S]*?^\1[ \t]*$/gm, "")
    .replace(/`[^`\n]+`/g, "");
}

/**
 * Extracts local link targets from Markdown content, omitting URLs, mailto
 * links, and same-document anchors.
 */
export function extractRelativeLinks(markdown) {
  const cleaned = stripCode(markdown);
  const targets = [];
  const linkPattern = /!?\[[^\]]*\]\(([^)\n]+)\)/g;

  for (const match of cleaned.matchAll(linkPattern)) {
    const raw = match[1].trim();
    if (!raw) continue;

    // Markdown allows `<path with spaces>` or `path "optional title"`.
    const target = raw.startsWith("<")
      ? raw.slice(1, raw.indexOf(">"))
      : raw.split(/\s+/)[0];

    if (!target || target.startsWith("#") || IGNORED_SCHEMES.test(target)) {
      continue;
    }

    const withoutAnchor = target.split("#")[0].split("?")[0];
    if (!withoutAnchor) continue;

    targets.push(decodeURIComponent(withoutAnchor));
  }

  return targets;
}

/**
 * Checks all tracked Markdown files under `repoRoot` and returns broken links.
 */
export function checkMarkdownLinks(repoRoot) {
  const output = execFileSync("git", ["ls-files", "*.md"], {
    cwd: repoRoot,
    encoding: "utf8",
  });
  const files = output
    .split(/\r?\n/)
    .map((line) => line.trim())
    .filter(Boolean);

  const broken = [];

  for (const relFile of files) {
    const absFile = path.join(repoRoot, relFile);
    if (!fs.existsSync(absFile)) continue;

    const content = fs.readFileSync(absFile, "utf8");
    const fileDir = path.dirname(absFile);

    for (const target of extractRelativeLinks(content)) {
      const resolved = target.startsWith("/")
        ? path.join(repoRoot, target.slice(1))
        : path.resolve(fileDir, target);

      if (!fs.existsSync(resolved)) {
        broken.push({ file: relFile, target });
      }
    }
  }

  return broken;
}

if (
  process.argv[1] &&
  import.meta.url === pathToFileURL(path.resolve(process.argv[1])).href
) {
  const repoRoot = path.resolve(
    path.dirname(new URL(import.meta.url).pathname),
    "..",
  );
  const broken = checkMarkdownLinks(repoRoot);

  if (broken.length > 0) {
    console.error("ERROR: broken relative Markdown links:");
    for (const { file, target } of broken) {
      console.error(`  ${file} -> ${target}`);
    }
    process.exit(1);
  }
}
