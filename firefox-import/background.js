// The generated config is private to the add-on. Neither the local pairing key
// nor the import target is passed into a content script or website storage.
const sleep = (ms) => new Promise((resolve) => setTimeout(resolve, ms));
async function post(data) {
  const response = await fetch("http://127.0.0.1:4720/import", {
    method: "POST",
    credentials: "omit",
    redirect: "error",
    cache: "no-store",
    headers: { "X-Import-Key": config.key, "Content-Type": "application/json" },
    body: JSON.stringify(data),
    signal: AbortSignal.timeout(8000),
  });
  if (!response.ok) throw new Error("archive-rejected");
  return response.json();
}

async function run() {
  let target = `https://www.vinted.de/member/${config.member}`;
  const { id } = await browser.tabs.create({ url: target, active: true });
  for (;;) {
    let result;
    // Only the tab created here is inspected. A user navigation cancels the import.
    await sleep(2200);
    for (let i = 0; i < 30; i++) {
      const tab = await browser.tabs.get(id);
      if (tab.status === "complete") {
        const url = new URL(tab.url);
        if (
          ![target, target + "/"].includes(url.origin + url.pathname) &&
          !(url.origin + url.pathname).startsWith(target + "-")
        )
          throw new Error("navigation");
        [result] = await browser.tabs.executeScript(id, { file: "read.js" });
        if (result?.stop) throw new Error(result.reason);
        if (result && !result.wait) break;
      }
      await sleep(500);
    }
    if (!result || result.wait) throw new Error("missing-content");
    const { next } = await post(result);
    if (next === null) break;
    if (!/^\d{1,20}$/.test(next)) throw new Error("invalid-target");
    const tab = await browser.tabs.get(id);
    const current = new URL(tab.url);
    if (
      ![target, target + "/"].includes(current.origin + current.pathname) &&
      !(current.origin + current.pathname).startsWith(target + "-")
    )
      throw new Error("navigation");
    target = `https://www.vinted.de/items/${next}`;
    await browser.tabs.update(id, { url: target });
  }
  await browser.browserAction.setBadgeText({ text: "OK" });
}
run().catch(async (error) => {
  await browser.browserAction.setBadgeText({ text: "STOP" });
  const known = [
    "navigation",
    "missing-content",
    "ambiguous-seller",
    "warning",
    "unexpected-page",
    "archive-rejected",
  ];
  await post({
    stop: known.includes(error.message) ? error.message : "browser-error",
  }).catch(() => {});
});
