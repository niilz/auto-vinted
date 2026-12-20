// Executed in the isolated Firefox extension context, never in the page itself.
(() => {
  const origin = "https://www.vinted.de";
  const memberPattern = /^\/member\/(\d{1,20})(?:-[^/]*)?\/?$/;
  const itemPattern = /^\/items\/(\d{1,20})(?:-[^/]*)?\/?$/;
  const profile = location.pathname.match(memberPattern)?.[1];
  const item = location.pathname.match(itemPattern)?.[1];
  if (location.origin !== origin || (!profile && !item))
    return { stop: true, reason: "unexpected-page" };
  if (document.readyState !== "complete") return { wait: true };
  if (
    document.querySelector(
      'iframe[src*="captcha" i],iframe[src*="challenge" i],input[type=password]',
    ) ||
    /captcha|ungewöhnliche aktivität|sicherheitsüberprüfung|verify you are human|access denied|etwas ist schiefgelaufen/i.test(
      document.body.innerText,
    )
  )
    return { stop: true, reason: "warning" };
  const main =
    document.querySelector("main") ||
    document.querySelector("[role=main],#main-content");
  if (!main) return { wait: true };
  const ids = new Set();
  for (const a of main.querySelectorAll("a[href]")) {
    const url = new URL(a.href, origin);
    if (url.origin !== origin) continue;
    const id = url.pathname.match(profile ? itemPattern : memberPattern)?.[1];
    if (id) ids.add(id);
  }
  if (!ids.size) return { wait: true };
  if (profile) return { member: profile, items: [...ids] };
  if (ids.size !== 1) return { stop: true, reason: "ambiguous-seller" };

  // Keep the rendered article, not the application state, messaging forms,
  // event handlers, tracking parameters or embedded scripts. Never mutate the live page.
  const copy = main.cloneNode(true);
  for (const node of copy.querySelectorAll(
    "script,style,noscript,template,form,input,textarea,select,iframe,object,embed,svg,link,meta,nav,header,footer,[role=dialog]",
  ))
    node.remove();
  for (const node of [copy, ...copy.querySelectorAll("*")]) {
    for (const name of node.getAttributeNames?.() ?? []) {
      if (
        [
          "data-testid",
          "alt",
          "title",
          "aria-label",
          "role",
          "itemprop",
        ].includes(name)
      )
        continue;
      if (name === "src" && node.tagName === "IMG") {
        try {
          const image = new URL(node.getAttribute(name), origin);
          if (
            image.protocol === "https:" &&
            /(?:^|\.)vinted\.(?:net|de|com)$/.test(image.hostname) &&
            !image.username &&
            !image.password
          ) {
            node.setAttribute(name, image.origin + image.pathname);
            continue;
          }
        } catch {
          /* Ignore invalid image references. */
        }
      }
      node.removeAttribute(name);
    }
  }
  return { member: [...ids][0], item, html: copy.outerHTML };
})();
