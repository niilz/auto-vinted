// Only the Rust bridge chooses when to open a tab. Never accept a destination
// from the network and never send a pairing credential to the website.
export async function poll(token, request, create) {
  if (!/^[a-f0-9]{64}$/.test(token))
    throw new Error("Ungültiger Tab-Schlüssel");
  const response = await request("http://127.0.0.1:4720/tabs/next", {
    method: "POST",
    headers: { "X-Vinted-Bridge": "1", "X-Vinted-Token": token },
    credentials: "omit",
    redirect: "error",
    cache: "no-store",
    signal: AbortSignal.timeout(5000),
  });
  if (response.status === 204) return;
  if (response.status !== 200)
    throw new Error(`Bridge HTTP ${response.status}`);
  const { ticket } = await response.json();
  if (typeof ticket !== "string" || !/^[a-f0-9]{32}$/.test(ticket))
    throw new Error("Ungültige Tab-Anforderung");
  await create({
    url: `https://www.vinted.de/items/new#auto-vinted-${ticket}`,
    active: true,
  });
}
