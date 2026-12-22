// ==UserScript==
// @name         Vinted Draft Local Bridge
// @namespace    https://local.auto-vinted
// @version      1.3.0
// @description  Autonomously executes local vinted-draft DOM commands (photos, text, category & dropdown clicks) on /items/new. Never publishes.
// @match        https://www.vinted.de/items/new*
// @grant        GM_xmlhttpRequest
// @grant        GM_registerMenuCommand
// @grant        GM_getValue
// @grant        GM_setValue
// @grant        GM_deleteValue
// @inject-into  content
// @noframes
// @connect      127.0.0.1
// @downloadURL  http://127.0.0.1:4720/vinted-bridge.user.js
// @updateURL    http://127.0.0.1:4720/vinted-bridge.user.js
// ==/UserScript==

(function () {
  "use strict";

  const BRIDGE_VERSION = "1.3.0";
  // Keep the launch witness tied to this document. It is not a credential:
  // the normal Violentmonkey pairing and a fresh random tab ID are still required.
  const launch = globalThis.window?.location?.hash?.match(
    /^#auto-vinted-([a-f0-9]{32})$/,
  )?.[1];
  const DEFAULT_BRIDGE_URL = "http://127.0.0.1:4720";
  // Only Violentmonkey stores this secret. Never put it in page storage or the DOM.
  const TOKEN_KEY = "bridgeToken";
  function validToken(value) {
    return typeof value === "string" && /^[0-9a-f]{64}$/i.test(value);
  }
  let sessionToken = null;
  let tabId;
  /** @type {string | null} */
  let expectedServerVersion = null;
  const PANEL_ID = "vinted-draft-bridge-panel";
  const POLL_ACTIVE_MS = 200;
  const POLL_OFFLINE_MS = 2000;
  // Observe stable state instead of firing another click when React is slow.
  // Poll as well: input.value assignments need not emit a DOM mutation.
  async function waitForState(ready, limit = 24, delay = () => sleep(50)) {
    let stable = 0;
    for (let i = 0; i < limit; i++) {
      await delay();
      if (!onDraftPage()) throw new Error("Falsche Seite");
      stable = ready() ? stable + 1 : 0;
      if (stable >= 3) return true;
    }
    return false;
  }
  async function waitForForm(ready = () => true) {
    let changed = false;
    const observer =
      typeof MutationObserver === "function"
        ? new MutationObserver(() => {
            changed = true;
          })
        : null;
    observer?.observe(document.body, {
      subtree: true,
      childList: true,
      attributes: true,
      attributeFilter: [
        "aria-expanded",
        "aria-checked",
        "aria-busy",
        "disabled",
      ],
    });
    try {
      return await waitForState(() => {
        const quiet = !changed;
        changed = false;
        return (
          quiet &&
          ready() &&
          !document.querySelector?.('form [aria-busy="true"]')
        );
      });
    } finally {
      observer?.disconnect();
    }
  }

  const FORBIDDEN_TESTIDS = new Set([
    "upload-form-save-button",
    "upload-form-save-draft-button",
  ]);
  const FORBIDDEN_LABELS = new Set([
    "hochladen",
    "entwurf speichern",
    "veröffentlichen",
    "veroeffentlichen",
  ]);

  function sleep(ms) {
    return new Promise((resolve) => setTimeout(resolve, ms));
  }

  function bridgeRequest(method, path, bodyObj) {
    const baseUrl = DEFAULT_BRIDGE_URL;
    // A different tab may have revoked or replaced the stored credential.
    if (
      !sessionToken ||
      sessionToken !== GM_getValue(TOKEN_KEY, null) ||
      !onDraftPage()
    )
      return Promise.reject(new Error("Bitte im Violentmonkey-Menü koppeln."));
    return new Promise((resolve, reject) => {
      GM_xmlhttpRequest({
        method,
        url: `${baseUrl}${path}`,
        anonymous: true,
        redirect: "error",
        headers: {
          "X-Vinted-Bridge": "1",
          "X-Vinted-Bridge-Version": BRIDGE_VERSION,
          "X-Vinted-Token": sessionToken,
          "X-Vinted-Tab": (tabId ??= crypto.randomUUID()),
          ...(launch ? { "X-Vinted-Launch": launch } : {}),
          ...(bodyObj ? { "Content-Type": "application/json" } : {}),
        },
        data: bodyObj ? JSON.stringify(bodyObj) : undefined,
        timeout: 10000,
        onload(resp) {
          const verMatch =
            typeof resp.responseHeaders === "string"
              ? resp.responseHeaders.match(
                  /^x-vinted-bridge-version:\s*(\S+)/im,
                )
              : null;
          expectedServerVersion = verMatch ? verMatch[1] : null;
          if (resp.status === 204) {
            resolve(null);
            return;
          }
          if (resp.status >= 200 && resp.status < 300) {
            try {
              resolve(JSON.parse(resp.responseText));
            } catch {
              resolve(resp.responseText);
            }
          } else {
            reject(
              new Error(
                `HTTP ${resp.status}: ${resp.responseText || "Fehler"}`,
              ),
            );
          }
        },
        onerror() {
          reject(new Error(`Bridge offline (${baseUrl})`));
        },
        ontimeout() {
          reject(new Error("Bridge Timeout"));
        },
      });
    });
  }

  function cleanText(text) {
    return (text || "").replace(/\s+/g, " ").trim();
  }

  function isInSiteChrome(el) {
    return Boolean(el.closest(`#${PANEL_ID}, header, nav`));
  }

  function isVisible(el) {
    if (!el || el.closest(`#${PANEL_ID}`)) return false;
    const style = window.getComputedStyle(el);
    if (
      style.display === "none" ||
      style.visibility === "hidden" ||
      style.opacity === "0"
    ) {
      return false;
    }
    const rect = el.getBoundingClientRect();
    return rect.width > 0 && rect.height > 0;
  }

  function isForbiddenPublishElement(el, rawTarget) {
    const targetNorm = cleanText(rawTarget).toLowerCase();
    if (FORBIDDEN_TESTIDS.has(targetNorm) || FORBIDDEN_LABELS.has(targetNorm)) {
      return true;
    }
    if (!el) return false;
    const testId = (el.getAttribute("data-testid") || "").toLowerCase();
    if (
      FORBIDDEN_TESTIDS.has(testId) ||
      el.closest(
        '[data-testid="upload-form-save-button"], [data-testid="upload-form-save-draft-button"], [type="submit"], [formaction]',
      )
    ) {
      return true;
    }
    const label = cleanText(
      el.textContent || el.getAttribute("aria-label"),
    ).toLowerCase();
    return FORBIDDEN_LABELS.has(label);
  }

  function resolveLabel(el) {
    const id = el.getAttribute("id");
    if (id) {
      const linked = document.querySelector(`label[for="${CSS.escape(id)}"]`);
      if (linked && cleanText(linked.textContent))
        return cleanText(linked.textContent);
    }
    const parentLabel = el.closest("label");
    if (parentLabel && cleanText(parentLabel.textContent)) {
      return cleanText(parentLabel.textContent);
    }
    const labelledBy = el.getAttribute("aria-labelledby");
    if (labelledBy) {
      const joined = labelledBy
        .split(/\s+/)
        .map((ref) => cleanText(document.getElementById(ref)?.textContent))
        .filter(Boolean)
        .join(" ");
      if (joined) return joined;
    }
    const aria = cleanText(el.getAttribute("aria-label"));
    if (aria) return aria;
    const container = el.closest(
      "[class*='cell'], [class*='Cell'], [class*='field'], [class*='input'], section",
    );
    if (container) {
      const heading = container.querySelector(
        "label, h2, h3, h4, [class*='title']",
      );
      if (heading && !heading.contains(el) && cleanText(heading.textContent)) {
        return cleanText(heading.textContent);
      }
    }
    return cleanText(el.getAttribute("placeholder") || el.textContent);
  }

  // Anonymous controls get a tab-local handle. A replacement DOM node must not
  // inherit an earlier choice merely because it occupies the same position.
  // A thumbnail node is proof of continuity only, never a click capability.
  const photoRefs = new WeakMap();
  const handles = new WeakMap();
  const visibleControls = new Map();
  let sequence = 0;
  function handleFor(el) {
    if (!handles.has(el)) handles.set(el, `vd-${++sequence}`);
    const id = handles.get(el);
    visibleControls.set(id, el);
    return id;
  }
  function resolveHandle(id) {
    const el = visibleControls.get(id);
    return el?.isConnected ? el : null;
  }
  function selectOption(options, label) {
    const matches = Array.from(options).filter(
      (o) =>
        !o.disabled &&
        !o.hidden &&
        !o.parentElement?.disabled &&
        cleanText(o.textContent) === label,
    );
    if (!label || matches.length !== 1)
      throw new Error("Keine eindeutige aktive Option");
    return matches[0].value;
  }
  /** @param {Element} el */
  function packageSelected(el) {
    // Vinted may render the radio outside the cell, associated via a label.
    const control = /** @type {HTMLInputElement | undefined} */ (
      el.closest?.("label")?.control
    );
    return (
      (el.getAttribute("type") === "radio" &&
        /** @type {HTMLInputElement} */ (el).checked === true) ||
      (control?.type === "radio" && control.checked) ||
      ["aria-checked", "aria-selected", "aria-pressed"].some(
        (attr) => el.getAttribute(attr) === "true",
      ) ||
      el.getAttribute("data-state") === "checked" ||
      !!el.querySelector?.(
        'input[type="radio"]:checked,[aria-checked="true"],[role="radio"][data-state="checked"]',
      )
    );
  }
  const PACKAGE_CELL_SELECTOR = '[data-testid$="-package-size--cell"]';

  /** @param {Element} el @param {string} testId @param {string} part @param {string} exclude */
  function packageText(el, testId, part, exclude) {
    const child = el.querySelector?.(`[data-testid="${testId}--${part}"]`);
    if (!child) return "";
    // Remove recommendation and info widgets on the detached copy, never in the form.
    const copy = /** @type {Element} */ (child.cloneNode(true));
    for (const nested of copy.querySelectorAll(exclude)) nested.remove();
    return cleanText(copy.textContent);
  }
  function snapshotValue(id, raw) {
    // Listing text is compared with the submitted value, not a 120-character preview.
    return id === "description--input" || id === "title--input"
      ? String(raw).slice(0, 16384)
      : cleanText(String(raw)).slice(0, 120);
  }
  function extractDomSnapshot(note) {
    visibleControls.clear();
    const fields = [];
    const seenFields = new Set();
    const controlSelector =
      'input, textarea, select, [role="combobox"], [role="listbox"], [role="checkbox"], [role="radio"]';

    for (const el of document.querySelectorAll(controlSelector)) {
      if (isInSiteChrome(el)) continue;
      const tag = el.tagName.toLowerCase();
      const inputType =
        tag === "input"
          ? (el.getAttribute("type") || "text").toLowerCase()
          : null;
      if (inputType === "hidden" || inputType === "password") continue;
      // Package radios have separate names in Vinted, but form one choice.
      // The visible parent cell records the selection for the whole group.
      if (inputType === "radio" && isVisible(el.closest(PACKAGE_CELL_SELECTOR)))
        continue;
      const visible = isVisible(el);
      if (!visible && inputType !== "file") continue;

      const fieldEl = /** @type {HTMLInputElement} */ (el);
      const rawVal =
        inputType === "file"
          ? fieldEl.files
            ? `${fieldEl.files.length} files`
            : ""
          : fieldEl.value || "";
      const entry = {
        tag,
        handle: handleFor(el),
        input_type: inputType,
        role: el.getAttribute("role"),
        id: el.getAttribute("id"),
        name: el.getAttribute("name"),
        data_testid: el.getAttribute("data-testid"),
        label: resolveLabel(el),
        selected: el
          .getAttribute("data-testid")
          ?.endsWith("-package-size--cell")
          ? packageSelected(el)
          : undefined,
        placeholder: cleanText(el.getAttribute("placeholder")),
        value:
          snapshotValue(el.getAttribute("data-testid") || el.id, rawVal) ||
          undefined,
        required:
          fieldEl.required || el.getAttribute("aria-required") === "true"
            ? true
            : el.getAttribute("aria-required") === "false"
              ? false
              : undefined,
        invalid:
          el.getAttribute("aria-invalid") === "true" ||
          fieldEl.validity?.valid === false ||
          undefined,
        disabled:
          fieldEl.disabled ||
          el.getAttribute("aria-disabled") === "true" ||
          undefined,
        readonly: el.hasAttribute("readonly") || undefined,
        checked:
          inputType === "checkbox" || inputType === "radio"
            ? Boolean(fieldEl.checked)
            : el.getAttribute("aria-checked") || undefined,
      };
      if (tag === "select") {
        entry.options = Array.from(el.querySelectorAll("option"))
          .filter(
            (o) =>
              !o.disabled &&
              !o.hidden &&
              !(
                /** @type {HTMLOptGroupElement | null} */ (o.parentElement)
                  ?.disabled
              ),
          )
          .map((o) => cleanText(o.textContent))
          .filter(Boolean);
      }

      const key = entry.data_testid || entry.id || entry.handle;
      if (!seenFields.has(key)) {
        seenFields.add(key);
        fields.push(entry);
      }
    }

    const openOptions = [];
    const seenOpts = new Set();
    const optionSelector = [
      '[role="option"]',
      '[role="menuitem"]',
      '[role="dialog"] [role="button"]',
      '[role="dialog"] li',
      '[role="listbox"] li',
      '[class*="dropdown"] li',
      '[class*="Dropdown"] li',
      '[class*="dropdown"] [class*="Cell__cell"]',
      '[class*="Dropdown"] [class*="Cell__cell"]',
      '[role="dialog"] [class*="Cell__cell"]',
      '[data-testid*="catalog"] [class*="Cell__cell"]',
      '[data-testid*="select"] [class*="Cell__cell"]',
      '[class*="checkbox"] label',
    ].join(", ");

    // Radix portals are siblings of the form under body, not its descendants.
    // Query semantic controls inside each visible portal independently of CSS classes.
    const portals = Array.from(
      document.querySelectorAll("[data-radix-popper-content-wrapper]"),
    ).filter(isVisible);
    const portalControls =
      'button, [role="button"], [role="option"], [role="menuitem"], [role="menuitemcheckbox"], [role="menuitemradio"], [role="checkbox"], [role="radio"], input[type="checkbox"], input[type="radio"], label, li, [tabindex], [data-testid]';
    const candidates = new Set(document.querySelectorAll(optionSelector));
    for (const portal of portals) {
      for (const el of portal.querySelectorAll(portalControls))
        candidates.add(el);
    }
    for (const el of candidates) {
      if (isInSiteChrome(el) || !isVisible(el)) continue;
      const text = cleanText(el.textContent);
      const testId = el.getAttribute("data-testid");
      const key = `${testId || ""}|${text}`;
      const maxLen =
        el.tagName?.toLowerCase() === "li" && el.closest?.('[role="dialog"]')
          ? 300
          : 140;
      if (!text || text.length > maxLen || seenOpts.has(key)) continue;
      // A category-list wrapper concatenates the labels of its children. It must
      // not become a Choice beside the actual entries. Nested same-label controls
      // are harmless and are still deduplicated below.
      const containsDistinctOption = Array.from(candidates).some((child) => {
        if (child === el || !el.contains(child) || !isVisible(child))
          return false;
        const childText = cleanText(child.textContent);
        return childText && childText.length <= 140 && childText !== text;
      });
      if (containsDistinctOption) continue;
      seenOpts.add(key);
      openOptions.push({
        handle: handleFor(el),
        text,
        role: el.getAttribute("role"),
        id: el.getAttribute("id"),
        data_testid: testId,
      });
    }

    const buttons = [];
    const seenBtns = new Set();
    for (const el of document.querySelectorAll(
      `button, [role="button"], [data-testid$="-input"], [data-testid="measurements-guide"], ${PACKAGE_CELL_SELECTOR}`,
    )) {
      if (isInSiteChrome(el) || !isVisible(el)) continue;
      if (
        el.tagName.toLowerCase() === "input" &&
        el.getAttribute("role") !== "button" &&
        !el.hasAttribute("readonly")
      ) {
        continue;
      }
      const btnEl = /** @type {HTMLInputElement} */ (el);
      const testId = el.getAttribute("data-testid");
      const packageCell = testId?.endsWith("-package-size--cell");
      const packageLabel =
        packageCell && testId
          ? packageText(
              el,
              testId,
              "title",
              '[data-testid^="package-size-suggestion-badge-id-"]',
            )
          : "";
      const label =
        packageLabel ||
        cleanText(
          el.textContent ||
            el.getAttribute("aria-label") ||
            btnEl.value ||
            resolveLabel(el),
        );
      const key = `${testId || ""}|${label}`;
      if (
        (!label && !testId) ||
        (!packageCell && label.length > 120) ||
        seenBtns.has(key)
      )
        continue;
      seenBtns.add(key);
      // Associate Vinted's generic reload prompt with a widget if the DOM exposes one.
      // Only structural test IDs: never log ancestor text, cookies or form contents.
      let contextIds;
      if (label === "Seite neu laden") {
        contextIds = [];
        for (
          let node = el;
          node && contextIds.length < 6;
          node = node.parentElement
        ) {
          const id = node.getAttribute("data-testid");
          if (id && /^[a-zA-Z0-9_-]{1,100}$/.test(id)) contextIds.push(id);
        }
      }
      if (
        /^media-select-grid-delete-button-\d+$/.test(testId) &&
        !photoRefs.has(el)
      )
        photoRefs.set(el, crypto.randomUUID());
      buttons.push({
        photo_ref: photoRefs.get(el),
        label,
        selected: packageCell ? packageSelected(el) : undefined,
        description:
          packageCell && testId
            ? packageText(el, testId, "content", 'button, [role="button"]')
            : undefined,
        context_testids: contextIds,
        id: el.getAttribute("id"),
        data_testid: testId,
        value: btnEl.value ? cleanText(btnEl.value) : undefined,
      });
    }

    const modalImages = [];
    const seenImgs = new Set();
    for (const rawImg of document.querySelectorAll(
      '[role="dialog"] img, [aria-modal="true"] img',
    )) {
      const img = /** @type {HTMLImageElement} */ (rawImg);
      if (isInSiteChrome(img) || !isVisible(img)) continue;
      const src = cleanText(img.getAttribute("src") || img.src || "");
      if (!src || seenImgs.has(src)) continue;
      seenImgs.add(src);
      modalImages.push({
        src,
        alt: cleanText(img.getAttribute("alt") || ""),
      });
    }

    return {
      url: window.location.href,
      title: document.title,
      captured_at: new Date().toISOString(),
      note: cleanText(note),
      fields,
      open_options: openOptions,
      // Diagnostic text only: never treat a whole menu as a selectable option.
      // This also exposes menus whose controls do not yet match our selectors.
      overlays: portals.map((el) => ({
        text: cleanText(el.textContent).slice(0, 8000),
      })),
      buttons,
      modal_images: modalImages,
    };
  }

  function allowedControl(el, target) {
    if (
      isInSiteChrome(el) ||
      isForbiddenPublishElement(el, target) ||
      el.closest("a[href]") ||
      el.closest("button:not([type])")?.form
    )
      return false;
    const id = el.getAttribute("data-testid") || el.getAttribute("id") || "";
    // Category changes reveal new control IDs. Match their live semantics, not a catalog of values.
    if (
      id === "measurements-guide" ||
      /^(?:[\w-]+-dropdown-input|category-[\w-]+-input|\d+-package-size--cell|(?:catalog|brand|condition|material|filter-grid-option|size-group-\d+-grid-option)-\d+)$/.test(
        id,
      )
    )
      return true;
    const normalizedTarget = target.replace(/\.$/, "");
    if (
      [
        "Ratgeber zum Ausmessen",
        "Infos zu Größen und Entschädigungen",
      ].includes(normalizedTarget)
    )
      return (
        cleanText(el.textContent).replace(/\.$/, "") === normalizedTarget &&
        !el.closest("a[href]")
      );
    if (["Fertig", "Schließen", "OK"].includes(target))
      return (
        !!el.closest('[role="dialog"], [aria-modal="true"]') &&
        cleanText(el.textContent) === target
      );
    if (el.closest("a[href]")) return false;
    return (
      el.matches(
        '[role="option"],[role="menuitemradio"],[role="menuitemcheckbox"],[role="checkbox"],[role="radio"],[role="combobox"],input[type="radio"],input[type="checkbox"],select',
      ) ||
      (!!el.closest('[data-radix-popper-content-wrapper],[role="listbox"]') &&
        el.matches('li,label,[role="menuitem"],[data-testid*="option"]'))
    );
  }
  function parseEuroCents(raw) {
    const cleaned = cleanText(raw).replace(/\s*€$/, "");
    const match = /^(\d+)(?:[,.](\d{1,2}))?$/.exec(cleaned);
    if (!match) return null;
    const whole = match[1];
    const fraction = (match[2] ?? "").padEnd(2, "0");
    const cents = Number(whole) * 100 + Number(fraction);
    if (!Number.isSafeInteger(cents) || cents <= 0 || cents > 4294967295) {
      return null;
    }
    return { whole, fraction, cents };
  }
  async function writePrice(
    raw,
    lookup = () => findTextInput("price-input--input"),
    write = setReactInputValue,
    settle = () =>
      waitForForm(() => {
        const el = lookup();
        if (!el) return false;
        try {
          verifyText("price-input--input", raw, el.value);
          return true;
        } catch {
          return false;
        }
      }),
  ) {
    const parsed = parseEuroCents(raw);
    if (!parsed) throw new Error("Ungültiger Preis");
    const { whole, fraction } = parsed;
    // The mask may only parse on blur. Resolve the control again after React renders.
    const formats =
      fraction === "00"
        ? [whole, whole + ".00", whole + ",00"]
        : [whole + "." + fraction, whole + "," + fraction];
    for (const value of formats) {
      const el = lookup();
      if (!el) throw new Error("Preisfeld fehlt");
      write(el, value);
      el.blur();
      await settle();
      const current = lookup();
      if (!current || !onDraftPage()) throw new Error("Preisfeld fehlt");
      try {
        verifyText("price-input--input", raw, current.value);
        return;
      } catch {
        // Never overwrite a different valid price (e.g. a concurrent manual edit).
        if (!/^(?:NaN)?\s*€?$/i.test(current.value.trim())) break;
      }
    }
    throw new Error("Preis nicht bestätigt");
  }
  function verifyText(target, expected, current) {
    if (target === "price-input--input") {
      const exp = parseEuroCents(expected);
      const cur = parseEuroCents(current);
      if (exp && cur && exp.cents === cur.cents) return;
    } else if (cleanText(expected) === cleanText(current)) return;
    throw new Error("Eingabe wurde nicht bestätigt");
  }
  function controlMatches(el, expected) {
    if (!el) return false;
    if (el.tagName === "SELECT")
      return el.value === selectOption(el.options, expected);
    return cleanText(el.value) === cleanText(expected);
  }
  function setReactInputValue(el, value) {
    if (
      !onDraftPage() ||
      !isVisible(el) ||
      isInSiteChrome(el) ||
      !el.matches(
        'select,textarea,input:not([type]),input[type="text"],input[type="number"],input[type="search"],input[type="tel"]',
      ) ||
      el.disabled ||
      el.readOnly ||
      isForbiddenPublishElement(el, "")
    )
      throw new Error("Unzulässiges Textfeld");
    el.scrollIntoView({ block: "center", behavior: "instant" });
    const nativeSelect = el.tagName.toLowerCase() === "select";
    if (nativeSelect) value = selectOption(el.options, value);
    const proto = nativeSelect
      ? window.HTMLSelectElement.prototype
      : el.tagName.toLowerCase() === "textarea"
        ? window.HTMLTextAreaElement.prototype
        : window.HTMLInputElement.prototype;
    const setter = Object.getOwnPropertyDescriptor(proto, "value")?.set;
    el.focus();
    if (setter) {
      setter.call(el, value);
    } else {
      el.value = value;
    }
    el.dispatchEvent(new Event("input", { bubbles: true }));
    el.dispatchEvent(new Event("change", { bubbles: true }));
  }

  function findTextInput(target) {
    if (/^vd-\d+$/.test(target)) return resolveHandle(target);
    const byTestId = document.querySelector(
      `[data-testid="${CSS.escape(target)}"]`,
    );
    if (byTestId && isVisible(byTestId) && !byTestId.hasAttribute("readonly")) {
      return byTestId;
    }
    const byId = document.getElementById(target);
    if (byId && isVisible(byId) && !byId.hasAttribute("readonly")) {
      return byId;
    }
    return null;
  }

  function findClickableTarget(target, exact) {
    if (isForbiddenPublishElement(null, target)) {
      throw new Error("Veröffentlichen ('Hochladen') ist gesperrt.");
    }
    if (/^vd-\d+$/.test(target)) {
      const el = resolveHandle(target);
      return el && isVisible(el) && allowedControl(el, target) ? el : null;
    }
    for (const el of [
      document.querySelector(`[data-testid="${CSS.escape(target)}"]`),
      document.getElementById(target),
    ]) {
      if (el && isVisible(el) && allowedControl(el, target)) return el;
    }

    // Fallback for text-addressed controls (e.g. modal links/buttons without stable IDs).
    const needle = cleanText(target).toLowerCase();
    const selector =
      'button, [role="button"], [role="option"], [role="menuitem"], [role="radio"], [role="checkbox"], label, li';
    const overlaySelector =
      '[role="dialog"], [role="listbox"], [role="menu"], [class*="dropdown"], [class*="Dropdown"]';
    const matches = Array.from(document.querySelectorAll(selector)).filter(
      (el) => {
        if (isInSiteChrome(el) || !isVisible(el) || !allowedControl(el, target))
          return false;
        const text = cleanText(
          el.textContent ||
            el.getAttribute("aria-label") ||
            /** @type {HTMLInputElement} */ (el).value,
        ).toLowerCase();
        return exact
          ? text === needle
          : text === needle || text.includes(needle);
      },
    );
    return (
      matches.find((el) => el.closest(overlaySelector)) ?? matches[0] ?? null
    );
  }

  async function dispatchDomClick(el) {
    if (el.disabled || el.closest('[aria-disabled="true"], [disabled]')) {
      throw new Error("Klick-Ziel ist deaktiviert.");
    }
    el.scrollIntoView({ block: "center", behavior: "instant" });
    const rect = el.getBoundingClientRect();
    const init = {
      bubbles: true,
      cancelable: true,
      composed: true,
      button: 0,
      buttons: 1,
      ctrlKey: false,
      clientX: rect.left + rect.width / 2,
      clientY: rect.top + rect.height / 2,
      pointerId: 1,
      pointerType: "mouse",
      isPrimary: true,
    };
    // Radix triggers can listen to pointerdown, which HTMLElement.click() omits.
    // These are synthetic DOM events, not trusted OS input. Do not retry clicks:
    // a second attempt could toggle an already-open menu closed again.
    const before = el.getAttribute("aria-expanded");
    const trace = { version: BRIDGE_VERSION, before };
    const compatible = el.dispatchEvent(new PointerEvent("pointerdown", init));
    // Give React a turn to commit a pointerdown-driven toggle before sending click.
    await sleep(0);
    trace.after_pointerdown = el.getAttribute("aria-expanded");
    const changed = () =>
      before !== null && el.getAttribute("aria-expanded") !== before;
    const sendMouse = compatible && !changed();
    if (sendMouse && el.dispatchEvent(new MouseEvent("mousedown", init)))
      el.focus?.();
    el.dispatchEvent(new PointerEvent("pointerup", { ...init, buttons: 0 }));
    if (sendMouse)
      el.dispatchEvent(new MouseEvent("mouseup", { ...init, buttons: 0 }));
    await sleep(0);
    trace.after_pointerup = el.getAttribute("aria-expanded");
    trace.click_sent =
      !changed() && (before === null || trace.after_pointerdown === before);
    if (trace.click_sent) el.click();
    await waitForForm(
      () => before === null || changed() || el.isConnected === false,
    );
    trace.after = el.getAttribute("aria-expanded");
    if (
      el.getAttribute("aria-haspopup") === "menu" &&
      before !== null &&
      trace.after === before
    ) {
      throw new Error(`Menü-Zustand unverändert: ${JSON.stringify(trace)}`);
    }
    return trace;
  }

  function decodeBase64Bytes(b64) {
    const bin = atob(b64);
    const out = new Uint8Array(bin.length);
    for (let i = 0; i < bin.length; i += 1) {
      out[i] = bin.charCodeAt(i);
    }
    return out;
  }

  function attachPhotoToInput(filename, jpegBase64) {
    const input = /** @type {HTMLInputElement | null} */ (
      document.querySelector('[data-testid="add-photos-input"]') ||
        document.querySelector('input[type="file"][name="photos"]')
    );
    if (!input) {
      throw new Error("Foto-Datei-Input (add-photos-input) nicht gefunden.");
    }
    const bytes = decodeBase64Bytes(jpegBase64);
    const file = new File([bytes], filename || "photo.jpg", {
      type: "image/jpeg",
    });
    const dt = new DataTransfer();
    if (input.files) {
      for (const existing of Array.from(input.files)) {
        dt.items.add(existing);
      }
    }
    dt.items.add(file);
    input.files = dt.files;
    input.dispatchEvent(new Event("input", { bubbles: true }));
    input.dispatchEvent(new Event("change", { bubbles: true }));
    return `Foto angehängt: ${file.name} (${dt.files.length} gesamt)`;
  }

  async function executeCommand(cmd) {
    if (!onDraftPage()) throw new Error("Falsche Seite");
    switch (cmd.op) {
      case "inspect_dom":
        return {
          detail: "DOM ausgelesen (draft-v2)",
          snapshot: extractDomSnapshot(cmd.note || "inspect"),
        };

      case "set_text": {
        const el = findTextInput(cmd.target);
        if (!el) {
          throw new Error(`Textfeld nicht gefunden: ${cmd.target}`);
        }
        if (cmd.target === "price-input--input") await writePrice(cmd.value);
        else {
          setReactInputValue(el, cmd.value);
          if (["title--input", "description--input"].includes(cmd.target))
            el.blur?.();
          const retained = await waitForForm(() =>
            controlMatches(findTextInput(cmd.target), cmd.value),
          );
          // Vinted normalizes decimal measurements; the Rust adapter compares their numeric value.
          if (!retained && !cmd.target.startsWith("measurement-"))
            throw new Error("Eingabe nicht bestätigt");
        }
        if (["title--input", "description--input"].includes(cmd.target)) {
          const actual = findTextInput(cmd.target);
          if (!actual) throw new Error("Feld nicht mehr vorhanden");
          verifyText(cmd.target, cmd.value, actual.value);
        }
        return {
          detail: `Text gesetzt: ${cmd.target}`,
          snapshot: extractDomSnapshot(`text-${cmd.target}`),
        };
      }

      case "click": {
        const el = findClickableTarget(cmd.target, cmd.exact !== false);
        if (!el) {
          throw new Error(`Klick-Ziel nicht gefunden: ${cmd.target}`);
        }
        if (!allowedControl(el, cmd.target)) {
          throw new Error("Veröffentlichen ('Hochladen') ist gesperrt.");
        }
        const trace = await dispatchDomClick(el);
        return {
          detail: `Klick-Ergebnis: ${cmd.target} ${JSON.stringify(trace)}`,
          snapshot: extractDomSnapshot(`click-${cmd.target}`),
        };
      }

      case "press_key": {
        if (cmd.key !== "Escape") throw new Error("Taste gesperrt");
        const active = document.activeElement || document.body;
        const init = { key: cmd.key, bubbles: true, cancelable: true };
        active.dispatchEvent(new KeyboardEvent("keydown", init));
        active.dispatchEvent(new KeyboardEvent("keyup", init));
        await waitForForm(
          () =>
            !document.querySelector?.("[data-radix-popper-content-wrapper]"),
        );
        return {
          detail: `Taste gesendet: ${cmd.key}`,
          snapshot: extractDomSnapshot(`key-${cmd.key}`),
        };
      }

      case "attach_photo": {
        const thumbnails = () =>
          document.querySelectorAll?.(
            '[data-testid^="media-select-grid-delete-button-"]',
          )?.length ?? 0;
        const before = thumbnails();
        const detail = attachPhotoToInput(cmd.filename, cmd.jpeg_base64);
        // Rust independently checks the exact increment and never retries the upload.
        await waitForState(() => thumbnails() > before, 40);
        return {
          detail,
          snapshot: extractDomSnapshot(`photo-${cmd.filename}`),
        };
      }

      default:
        throw new Error(`Unbekannter Befehl: ${cmd.op}`);
    }
  }

  function startAutonomousLoop(setStatus, setDotColor) {
    let timer = null;
    let connected = false;
    let lastVersionWarning = "";

    async function tick() {
      let nextDelay = POLL_ACTIVE_MS;
      try {
        // A newly opened page may still be hydrating. Only claim the first
        // inspection once the base controls exist, never by retrying an upload.
        if (
          launch &&
          !connected &&
          !["title--input", "description--input", "price-input--input"].every(
            (id) => document.querySelector(`[data-testid="${id}"]`),
          )
        ) {
          timer = window.setTimeout(tick, POLL_ACTIVE_MS);
          return;
        }
        const token = sessionToken;
        const job = await bridgeRequest("GET", "/commands/next");
        if (token !== sessionToken || token !== GM_getValue(TOKEN_KEY, null))
          throw new Error("Kopplung geändert.");
        const outdated =
          expectedServerVersion && expectedServerVersion !== BRIDGE_VERSION
            ? expectedServerVersion
            : "";
        if (outdated) {
          if (!job || !job.id) {
            setStatus(
              `Update verfügbar (v${outdated}) – Menü → Userscript aktualisieren`,
            );
          }
          setDotColor("#f59e0b");
        } else {
          if (!connected || lastVersionWarning) {
            setStatus("Verbunden – warte auf Auftrag.");
          }
          setDotColor("#10b981");
        }
        lastVersionWarning = outdated;
        connected = true;
        if (job && job.id && job.command) {
          setStatus(
            `Führe aus (#${job.id}): ${job.command.op} ${job.command.target || job.command.filename || ""}…`,
          );
          try {
            const res = await executeCommand(job.command);
            await bridgeRequest("POST", "/commands/result", {
              id: job.id,
              ok: true,
              detail: res.detail,
              snapshot: res.snapshot,
            });
            setStatus(`OK (#${job.id}): ${res.detail}`);
          } catch (execErr) {
            await bridgeRequest("POST", "/commands/result", {
              id: job.id,
              ok: false,
              detail: execErr.message || String(execErr),
              snapshot: extractDomSnapshot(`err-${job.id}`),
            });
            setStatus(`Fehler (#${job.id}): ${execErr.message}`);
          }
        }
      } catch (error) {
        if (launch && error.message?.startsWith("HTTP 409:")) {
          setStatus("Testtab inaktiv – zur manuellen Prüfung offen.");
          setDotColor("#64748b");
          return;
        }
        connected = false;
        setStatus(`Verbindung fehlgeschlagen: ${error.message}`);
        setDotColor("#64748b");
        nextDelay = POLL_OFFLINE_MS;
      }
      timer = window.setTimeout(tick, nextDelay);
    }

    tick();
    return () => {
      if (timer) clearTimeout(timer);
    };
  }

  function watchPortals(setStatus) {
    let lastSignature = "";
    let timer;
    const capture = () => {
      const snapshot = extractDomSnapshot("radix-menu-auto");
      if (!snapshot.overlays.length) {
        lastSignature = "";
        return;
      }
      const signature = JSON.stringify([
        snapshot.overlays,
        snapshot.open_options,
      ]);
      if (signature === lastSignature) return;
      lastSignature = signature;
      window.clearTimeout(timer);
      // Capture now, send shortly afterwards: focus loss may remove the portal
      // before the timer runs. Never re-read the DOM inside this timer.
      timer = window.setTimeout(async () => {
        try {
          await bridgeRequest("POST", "/dom", snapshot);
          setStatus(
            `Menü automatisch erfasst: ${snapshot.open_options.length} Optionen`,
          );
        } catch (error) {
          setStatus(`Menü-Snapshot fehlgeschlagen: ${error.message}`);
        }
      }, 150);
    };
    const observer = new MutationObserver(capture);
    observer.observe(document.body, {
      childList: true,
      subtree: true,
      characterData: true,
      attributes: true,
      attributeFilter: [
        "style",
        "class",
        "hidden",
        "data-state",
        "aria-expanded",
        "aria-checked",
      ],
    });
    capture();
  }

  function onDraftPage() {
    return (
      window.location.origin === "https://www.vinted.de" &&
      window.location.pathname === "/items/new"
    );
  }
  const PANEL_CSS = `
    :host { all: initial; position: fixed; right: 16px; bottom: 16px; z-index: 2147483647; }
    .card { width: 260px; padding: 10px 12px; border-radius: 10px; background: #181a1f;
      color: #f1f5f9; font: 12px/1.35 system-ui, -apple-system, sans-serif;
      box-shadow: 0 8px 24px rgba(0, 0, 0, 0.35); border: 1px solid #334155; }
    .head { display: flex; justify-content: space-between; align-items: center;
      font-weight: 600; margin-bottom: 6px; }
    .title { display: flex; align-items: center; gap: 6px; }
    .dot { width: 8px; height: 8px; border-radius: 50%; background: #64748b; }
    .ver { font-size: 10px; color: #94a3b8; }
    .status { font-size: 11px; color: #cbd5e1; word-break: break-word; }
  `;

  function mountPanel() {
    if (!onDraftPage() || document.getElementById(PANEL_ID)) return;
    const stored = GM_getValue(TOKEN_KEY, null);
    if (validToken(stored)) sessionToken = stored;

    const host = document.createElement("div");
    host.id = PANEL_ID;
    const root = host.attachShadow({ mode: "closed" });
    root.innerHTML = `<style>${PANEL_CSS}</style>
      <div class="card">
        <div class="head">
          <span class="title"><span id="vd-dot" class="dot"></span><span>vinted-draft Auto-Bridge</span></span>
          <span class="ver">v${BRIDGE_VERSION} · nur ausfüllen</span>
        </div>
        <div id="vd-status" class="status">Verbinde automatisch mit 127.0.0.1:4720…</div>
      </div>`;

    document.body.appendChild(host);
    const statusEl = /** @type {HTMLElement} */ (
      root.querySelector("#vd-status")
    );
    const dotEl = /** @type {HTMLElement} */ (root.querySelector("#vd-dot"));

    GM_registerMenuCommand("Entwurfs-Bridge koppeln", () => {
      const token = window
        .prompt(
          "Schlüssel aus bridge.token einfügen und in Violentmonkey speichern",
        )
        ?.trim();
      if (token === undefined) return;
      if (!validToken(token)) {
        statusEl.textContent =
          "Ungültiger Schlüssel: 64 Hex-Zeichen erwartet. Kopplung unverändert.";
        return;
      }
      GM_setValue(TOKEN_KEY, token);
      sessionToken = token;
      statusEl.textContent = "Schlüssel gespeichert.";
    });
    GM_registerMenuCommand("Bridge entkoppeln", () => {
      sessionToken = null;
      GM_deleteValue(TOKEN_KEY);
      dotEl.style.background = "#64748b";
      statusEl.textContent = "Bridge entkoppelt.";
    });
    GM_registerMenuCommand("Userscript aktualisieren", () => {
      window.open(
        `${DEFAULT_BRIDGE_URL}/vinted-bridge.user.js`,
        "_blank",
        "noopener,noreferrer",
      );
    });
    watchPortals((msg) => {
      statusEl.textContent = msg;
    });
    startAutonomousLoop(
      (msg) => {
        statusEl.textContent = msg;
      },
      (color) => {
        dotEl.style.background = color;
      },
    );
  }

  if (document.readyState === "loading") {
    document.addEventListener("DOMContentLoaded", mountPanel);
  } else {
    mountPanel();
  }
})();
