type Source = "provided" | "reported" | "label" | "estimated" | "measured";
interface Inputs {
  price?: string;
  brand?: string;
  size?: string;
  condition?: string;
  package_size?: string;
  confirmed?: readonly string[];
}
interface Results {
  attributes?: {
    brand?: string;
    size?: string;
    condition?: string;
    colors?: string[];
    skipped?: string[];
  };
  package_size?: unknown;
}

/** Only record applied fields. The model's attribution is not proof of user consent. */
export class Review {
  readonly sources = new Map<string, Source>();
  constructor(private readonly price?: string) {}
  record(args: Inputs, report: Results) {
    const source = (key: string): Source =>
      args.confirmed?.includes(key) ? "reported" : "estimated";
    const attrs = report.attributes;
    if (args.price)
      this.sources.set(
        "Preis",
        args.price === this.price ? "provided" : source("price"),
      );
    if (attrs?.brand)
      this.sources.set("Marke", args.brand ? source("brand") : "label");
    if (attrs?.size)
      this.sources.set("Größe", args.size ? source("size") : "label");
    if (attrs?.condition) this.sources.set("Zustand", source("condition"));
    if (attrs?.colors?.length) this.sources.set("Farbe", "estimated");
    if (report.package_size)
      this.sources.set("Paketgröße", source("package_size"));
  }
  notice() {
    const estimated = [...this.sources]
      .filter(([, source]) => source === "estimated")
      .map(([label]) => label);
    return estimated.length
      ? `${estimated.join(", ")} (geschätzt – bitte prüfen)`
      : "";
  }
}
