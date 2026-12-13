import fs from "node:fs";
import path from "node:path";
import { createNodePiImages } from "@earendil-works/pi-durable/images/pi-images/node";
import { DEFAULT_IMAGE_LIMITS } from "@earendil-works/pi-durable/tools";

// Only the trusted CLI and Rust's local grid renderer may grant image access.
export class PhotoRegistry {
  private originals = new Map<string, string>();
  private grids = new Map<string, string>();
  constructor(files: readonly string[]) {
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
  async read(id: string) {
    const file = this.grids.get(id) ?? this.original(id);
    const info = fs.lstatSync(file);
    if (!info.isFile() || info.size > 64 * 1024 * 1024)
      throw new Error("Ungültiges Foto");
    const bytes = fs.readFileSync(file);
    const mime =
      bytes.readUInt16BE() === 0xffd8
        ? "image/jpeg"
        : bytes.readUInt32BE() === 0x89504e47
          ? "image/png"
          : bytes.toString("ascii", 8, 12) === "WEBP"
            ? "image/webp"
            : undefined;
    if (!mime) throw new Error("Unbekanntes Bildformat");
    const processor = await createNodePiImages({ worker: false });
    const image = await processor.prepare(bytes, mime, DEFAULT_IMAGE_LIMITS);
    if (!image) throw new Error("Bild konnte nicht vorbereitet werden");
    return image;
  }
}
