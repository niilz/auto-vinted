import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import type {
  Credential,
  CredentialInfo,
  CredentialStore,
} from "@earendil-works/pi-ai";
import { createModels, type Models } from "@earendil-works/pi-ai/models";
import { openaiProvider } from "@earendil-works/pi-ai/providers/openai";
import { openaiCodexProvider } from "@earendil-works/pi-ai/providers/openai-codex";

export const DEFAULT_PI_AUTH_FILE = path.join(
  os.homedir(),
  ".pi",
  "agent",
  "auth.json",
);

type AuthFileMap = Record<string, Credential>;

/**
 * File-backed `CredentialStore` reading and refreshing OAuth credentials stored
 * by `pi` in `~/.pi/agent/auth.json` — no separate API keys required.
 */
export class PiAuthFileCredentialStore implements CredentialStore {
  private readonly filePath: string;
  private chain: Promise<void> = Promise.resolve();

  constructor(filePath: string = DEFAULT_PI_AUTH_FILE) {
    this.filePath = filePath;
  }

  private loadMap(): AuthFileMap {
    if (!fs.existsSync(this.filePath)) {
      return {};
    }
    const raw = fs.readFileSync(this.filePath, "utf8");
    const parsed = JSON.parse(raw) as unknown;
    return parsed && typeof parsed === "object" ? (parsed as AuthFileMap) : {};
  }

  private saveMap(map: AuthFileMap): void {
    fs.mkdirSync(path.dirname(this.filePath), { recursive: true });
    fs.writeFileSync(this.filePath, JSON.stringify(map, null, 2), {
      mode: 0o600,
    });
  }

  private resolveKey(map: AuthFileMap, providerId: string): string {
    if (providerId in map) return providerId;
    // `pi` stores ChatGPT subscription OAuth under `openai`, while Codex models
    // query `openai-codex`. Fall back transparently when present.
    if (providerId === "openai-codex" && "openai" in map) return "openai";
    return providerId;
  }

  async read(providerId: string): Promise<Credential | undefined> {
    const map = this.loadMap();
    return map[this.resolveKey(map, providerId)];
  }

  async list(): Promise<readonly CredentialInfo[]> {
    const map = this.loadMap();
    return Object.entries(map).map(([providerId, cred]) => ({
      providerId,
      type: cred.type,
    }));
  }

  async modify(
    providerId: string,
    fn: (current: Credential | undefined) => Promise<Credential | undefined>,
  ): Promise<Credential | undefined> {
    let result: Credential | undefined;
    this.chain = this.chain.then(async () => {
      const map = this.loadMap();
      const key = this.resolveKey(map, providerId);
      const next = await fn(map[key]);
      if (next === undefined) {
        delete map[key];
      } else {
        map[key] = next;
      }
      this.saveMap(map);
      result = next;
    });
    await this.chain;
    return result;
  }

  async delete(providerId: string): Promise<void> {
    await this.modify(providerId, async () => undefined);
  }
}

/**
 * Create a `pi-ai` `Models` registry backed by `~/.pi/agent/auth.json` OAuth
 * credentials so the durable agent reuses the user's existing subscription.
 */
export function createOAuthModels(
  authFile: string = DEFAULT_PI_AUTH_FILE,
): Models {
  const credentials = new PiAuthFileCredentialStore(authFile);
  const models = createModels({ credentials });
  models.setProvider(openaiProvider());
  models.setProvider(openaiCodexProvider());
  return models;
}
