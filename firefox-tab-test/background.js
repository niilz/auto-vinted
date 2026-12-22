import { poll } from "./tabs.mjs";

// Keep the limited tabs.token only in the background page's memory.
// A new pairing invalidates any outstanding request from the previous one.
let session;
let state = "Nicht gekoppelt";
async function tick(current) {
  try {
    await poll(current.token, fetch, (options) => {
      if (current === session) return browser.tabs.create(options);
    });
    if (current !== session) return;
    state = "Verbunden – wartet auf Tab-Anforderung";
    current.timer = setTimeout(() => tick(current), 1000);
  } catch {
    if (current !== session) return;
    state = "Verbindung fehlgeschlagen. Bridge und tabs.token prüfen.";
    session = undefined;
  }
}

browser.runtime.onMessage.addListener(async (message, sender) => {
  if (sender.url !== browser.runtime.getURL("popup.html")) return;
  if (message.action === "connect" || message.action === "stop") {
    clearTimeout(session?.timer);
    session = undefined;
    state = "Nicht gekoppelt";
    if (message.action === "connect") {
      session = { token: message.token };
      state = "Verbinde …";
      await tick(session);
    }
  }
  return state;
});
