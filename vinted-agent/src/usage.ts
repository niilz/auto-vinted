// A model price is deployment-dependent. Do not equate missing usage with zero cost.
export function summarizeUsage(
  log: string,
  env: NodeJS.ProcessEnv,
): string | undefined {
  let count = 0,
    input = 0,
    output = 0,
    ms = 0,
    complete = true;
  for (const line of log.split("\n")) {
    if (!line.startsWith("{")) continue;
    try {
      const event = JSON.parse(line);
      if (event.event !== "jev.request") continue;
      count++;
      if (Number.isSafeInteger(event.elapsed_ms)) ms += event.elapsed_ms;
      if (
        !Number.isSafeInteger(event.input_tokens) ||
        !Number.isSafeInteger(event.output_tokens)
      ) {
        complete = false;
        continue;
      }
      input += event.input_tokens;
      output += event.output_tokens;
    } catch {
      continue;
    }
  }
  if (!count) return;
  const summary = `Jev: ${count} Aufrufe · ${ms} ms`;
  if (!complete) return `${summary} · Tokenangaben unvollständig`;
  const inputRate = env.JEV_INPUT_EUR_PER_MILLION?.trim()
    ? Number(env.JEV_INPUT_EUR_PER_MILLION)
    : NaN;
  const outputRate = env.JEV_OUTPUT_EUR_PER_MILLION?.trim()
    ? Number(env.JEV_OUTPUT_EUR_PER_MILLION)
    : NaN;
  const cost =
    Number.isFinite(inputRate) &&
    inputRate >= 0 &&
    Number.isFinite(outputRate) &&
    outputRate >= 0
      ? ` · ca. ${((input * inputRate + output * outputRate) / 1_000_000).toFixed(6)} €`
      : "";
  return `${summary} · ${input}/${output} Tokens${cost}`;
}
