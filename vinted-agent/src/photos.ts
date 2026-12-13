import fs from "node:fs";
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import path from "node:path";
import { createNodePiImages } from "@earendil-works/pi-durable/images/pi-images/node";
import { DEFAULT_IMAGE_LIMITS } from "@earendil-works/pi-durable/tools";

// Only the trusted CLI and Rust's local grid renderer may grant image access.
export class PhotoRegistry {
  private originals = new Map<string, string>();
  private grids = new Map<string, string>();
  constructor(files: readonly string[]) {
    if (files.length > 20) throw new Error("Maximal 20 Fotos");
    files.forEach((file, i) =>
      this.originals.set(`photo-${i + 1}`, path.resolve(file)),
    );
  }
  original(id: string) {
    const file = this.originals.get(id);
    if (!file) throw new Error("Foto nicht freigegeben");
    return file;
  }
  resetGrids() {
    this.grids.clear();
  }
  grid(file: string) {
    const id = `grid-${this.grids.size + 1}`;
    this.grids.set(id, file);
    return id;
  }
  async read(id: string, binary: string) {
    const grid = this.grids.get(id);
    if (grid) {
      const info = fs.lstatSync(grid);
      if (!info.isFile() || info.size > 64 * 1024 * 1024)
        throw new Error("Ungültiges Gitter");
    }
    // Rust removes metadata before even the first image is sent to the vision model.
    const bytes = grid
      ? fs.readFileSync(grid)
      : (
          await promisify(execFile)(binary, ["preview", this.original(id)], {
            env: {},
            encoding: "buffer",
            timeout: 60000,
            maxBuffer: 9 * 1024 * 1024,
          }).catch(() => {
            throw new Error("Foto ungültig oder zu groß");
          })
        ).stdout;
    const mime = grid ? "image/png" : "image/jpeg";
    const processor = await createNodePiImages({ worker: false });
    const image = await processor.prepare(bytes, mime, DEFAULT_IMAGE_LIMITS);
    if (!image) throw new Error("Bild konnte nicht vorbereitet werden");
    return image;
  }
}
