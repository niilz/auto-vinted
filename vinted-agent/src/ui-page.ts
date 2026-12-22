// ==============================================================================
// Self-Contained Technical Studio Frontend (`AUTO-VINTED // STUDIO`)
// ==============================================================================
//
// Rendered directly by `ui-server.ts` with a per-request CSP script nonce so
// the workspace needs zero frontend bundlers or extra npm dependencies. All
// dynamic model, DOM, and filename strings are escaped or bound via
// `textContent` on the client to prevent XSS from untrusted label/page text.

export interface StudioPageOptions {
  nonce: string;
  modelLabel: string;
}

function escapeAttr(raw: string): string {
  return raw
    .replaceAll("&", "&amp;")
    .replaceAll("<", "&lt;")
    .replaceAll(">", "&gt;")
    .replaceAll('"', "&quot;");
}

export function renderStudioHtml(opts: StudioPageOptions): string {
  const nonce = escapeAttr(opts.nonce);
  const modelLabel = escapeAttr(opts.modelLabel);

  return `<!doctype html>
<html lang="de">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>AUTO-VINTED // STUDIO</title>
  <style nonce="${nonce}">
    :root {
      --bg: #080b0f;
      --panel: #0e131a;
      --panel-2: #131a24;
      --panel-3: #182230;
      --border: #202a38;
      --border-hi: #2f3e53;
      --text: #e6edf5;
      --muted: #8b9bb0;
      --dim: #58687d;
      --cyan: #22d3ee;
      --cyan-bg: rgba(34, 211, 238, 0.11);
      --green: #10b981;
      --green-bg: rgba(16, 185, 129, 0.12);
      --amber: #f59e0b;
      --amber-bg: rgba(245, 158, 11, 0.13);
      --rose: #f43f5e;
      --rose-bg: rgba(244, 63, 94, 0.13);
      --mono: "JetBrains Mono", "SF Mono", "Fira Code", ui-monospace, Menlo, Consolas, monospace;
      --sans: "Inter", -apple-system, BlinkMacSystemFont, "Segoe UI", Roboto, sans-serif;
      --radius: 8px;
    }

    * { box-sizing: border-box; }

    html, body {
      margin: 0;
      padding: 0;
      height: 100%;
      background-color: var(--bg);
      background-image: radial-gradient(rgba(139, 155, 176, 0.08) 1px, transparent 1px);
      background-size: 22px 22px;
      color: var(--text);
      font-family: var(--sans);
      font-size: 14px;
      line-height: 1.5;
      -webkit-font-smoothing: antialiased;
    }

    .app {
      display: flex;
      flex-direction: column;
      min-height: 100vh;
      max-width: 1520px;
      margin: 0 auto;
      padding: 12px 16px 16px;
      gap: 12px;
    }

    /* Top Command Bar */
    .topbar {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      justify-content: space-between;
      gap: 10px;
      padding: 10px 14px;
      background: linear-gradient(180deg, var(--panel-2), var(--panel));
      border: 1px solid var(--border);
      border-radius: var(--radius);
      box-shadow: 0 8px 24px rgba(0, 0, 0, 0.35);
    }

    .brand {
      display: flex;
      align-items: center;
      gap: 10px;
      font-family: var(--mono);
      font-weight: 700;
      font-size: 13px;
      letter-spacing: 0.06em;
    }

    .brand-mark {
      display: inline-flex;
      align-items: center;
      justify-content: center;
      width: 24px;
      height: 24px;
      border-radius: 5px;
      background: var(--cyan-bg);
      border: 1px solid rgba(34, 211, 238, 0.4);
      color: var(--cyan);
      font-size: 12px;
    }

    .brand-slash { color: var(--cyan); }

    .pill {
      display: inline-flex;
      align-items: center;
      gap: 6px;
      padding: 3px 9px;
      border-radius: 999px;
      font-family: var(--mono);
      font-size: 11px;
      font-weight: 500;
      background: var(--panel-3);
      border: 1px solid var(--border);
      color: var(--muted);
      white-space: nowrap;
    }

    .dot {
      width: 7px;
      height: 7px;
      border-radius: 50%;
      background: var(--dim);
    }
    .dot.ok { background: var(--green); box-shadow: 0 0 8px var(--green); }
    .dot.run { background: var(--cyan); box-shadow: 0 0 8px var(--cyan); animation: pulse 1.3s infinite; }
    .dot.warn { background: var(--amber); box-shadow: 0 0 8px var(--amber); }
    .dot.err { background: var(--rose); box-shadow: 0 0 8px var(--rose); }

    @keyframes pulse {
      0%, 100% { opacity: 1; transform: scale(1); }
      50% { opacity: 0.45; transform: scale(0.88); }
    }

    .topbar-status, .topbar-actions {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      gap: 8px;
    }

    button {
      font-family: var(--sans);
      font-size: 12.5px;
      font-weight: 600;
      color: var(--text);
      background: var(--panel-3);
      border: 1px solid var(--border-hi);
      border-radius: 6px;
      padding: 6px 11px;
      cursor: pointer;
      transition: all 0.14s ease;
      display: inline-flex;
      align-items: center;
      gap: 6px;
    }
    button:hover:not(:disabled) {
      background: #1f2c3d;
      border-color: #455a78;
    }
    button:disabled {
      opacity: 0.45;
      cursor: not-allowed;
    }

    .btn-mono {
      font-family: var(--mono);
      font-size: 11px;
      padding: 4px 9px;
    }

    .btn-primary {
      width: 100%;
      justify-content: center;
      padding: 10px 14px;
      font-family: var(--mono);
      font-size: 12.5px;
      letter-spacing: 0.04em;
      background: linear-gradient(180deg, rgba(34, 211, 238, 0.22), rgba(34, 211, 238, 0.11));
      border: 1px solid rgba(34, 211, 238, 0.55);
      color: #cffafe;
      box-shadow: 0 0 18px rgba(34, 211, 238, 0.12);
    }
    .btn-primary:hover:not(:disabled) {
      background: linear-gradient(180deg, rgba(34, 211, 238, 0.32), rgba(34, 211, 238, 0.16));
      border-color: var(--cyan);
    }

    .btn-danger {
      background: var(--rose-bg);
      border-color: rgba(244, 63, 94, 0.45);
      color: #fecdd3;
    }
    .btn-danger:hover:not(:disabled) {
      background: rgba(244, 63, 94, 0.24);
      border-color: var(--rose);
    }

    /* Collapsible Quick Guide */
    details.guide {
      background: var(--panel);
      border: 1px solid var(--border);
      border-radius: var(--radius);
      overflow: hidden;
    }
    details.guide > summary {
      list-style: none;
      cursor: pointer;
      padding: 9px 14px;
      display: flex;
      align-items: center;
      justify-content: space-between;
      font-family: var(--mono);
      font-size: 11.5px;
      color: var(--muted);
      user-select: none;
    }
    details.guide > summary::-webkit-details-marker { display: none; }
    details.guide > summary:hover { color: var(--text); background: rgba(255, 255, 255, 0.02); }
    details.guide[open] > summary {
      border-bottom: 1px solid var(--border);
      color: var(--cyan);
    }
    .guide-chevron { transition: transform 0.15s ease; }
    details.guide[open] .guide-chevron { transform: rotate(90deg); }

    .guide-grid {
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(230px, 1fr));
      gap: 10px;
      padding: 12px 14px;
      background: rgba(14, 19, 26, 0.75);
    }
    .guide-step {
      padding: 10px 12px;
      border-radius: 6px;
      background: var(--panel-2);
      border: 1px solid var(--border);
      font-size: 12.5px;
      color: var(--muted);
    }
    .guide-step-num {
      font-family: var(--mono);
      font-size: 11px;
      font-weight: 700;
      color: var(--cyan);
      margin-bottom: 4px;
      letter-spacing: 0.04em;
    }
    .guide-step strong { color: var(--text); }
    .guide-step code {
      font-family: var(--mono);
      font-size: 11px;
      padding: 1px 5px;
      border-radius: 4px;
      background: var(--panel-3);
      color: #bae6fd;
    }

    /* Main 2-Column Workspace */
    .workspace {
      display: grid;
      grid-template-columns: 360px minmax(0, 1fr);
      gap: 12px;
      flex: 1;
      min-height: 0;
    }
    @media (max-width: 980px) {
      .workspace { grid-template-columns: 1fr; }
    }

    .col-left {
      display: flex;
      flex-direction: column;
      gap: 12px;
    }

    .card {
      background: var(--panel);
      border: 1px solid var(--border);
      border-radius: var(--radius);
      padding: 13px 14px;
      display: flex;
      flex-direction: column;
      gap: 10px;
    }

    .card-header {
      display: flex;
      align-items: center;
      justify-content: space-between;
      font-family: var(--mono);
      font-size: 11px;
      font-weight: 700;
      letter-spacing: 0.06em;
      color: var(--muted);
      text-transform: uppercase;
    }
    .card-header span.accent { color: var(--cyan); }

    /* Dropzone */
    .dropzone {
      border: 1.5px dashed var(--border-hi);
      border-radius: 7px;
      padding: 18px 12px;
      text-align: center;
      background: rgba(19, 26, 36, 0.55);
      cursor: pointer;
      transition: all 0.15s ease;
    }
    .dropzone:hover, .dropzone.dragover {
      border-color: var(--cyan);
      background: var(--cyan-bg);
    }
    .dropzone.disabled {
      opacity: 0.5;
      pointer-events: none;
    }
    .dropzone-title {
      font-weight: 600;
      font-size: 13px;
      color: var(--text);
      margin-bottom: 3px;
    }
    .dropzone-sub {
      font-family: var(--mono);
      font-size: 11px;
      color: var(--muted);
    }

    .photo-grid {
      display: grid;
      grid-template-columns: repeat(2, minmax(0, 1fr));
      gap: 8px;
    }

    .photo-item {
      position: relative;
      border-radius: 6px;
      overflow: hidden;
      background: var(--panel-2);
      border: 1px solid var(--border);
      aspect-ratio: 4 / 3;
      cursor: grab;
      transition: border-color 0.14s ease, transform 0.14s ease;
    }
    .photo-item.primary {
      border-color: var(--cyan);
      box-shadow: 0 0 0 1px rgba(34, 211, 238, 0.35);
    }
    .photo-item.dragging { opacity: 0.4; transform: scale(0.97); }
    .photo-item img {
      width: 100%;
      height: 100%;
      object-fit: cover;
      display: block;
    }
    .photo-badge {
      position: absolute;
      top: 5px;
      left: 5px;
      padding: 2px 6px;
      border-radius: 4px;
      font-family: var(--mono);
      font-size: 10px;
      font-weight: 700;
      background: rgba(8, 11, 15, 0.86);
      border: 1px solid var(--border-hi);
      color: var(--text);
    }
    .photo-item.primary .photo-badge {
      background: rgba(8, 30, 40, 0.92);
      border-color: var(--cyan);
      color: var(--cyan);
    }
    .photo-controls {
      position: absolute;
      top: 5px;
      right: 5px;
      display: flex;
      gap: 4px;
    }
    .photo-btn {
      padding: 2px 6px;
      font-family: var(--mono);
      font-size: 10px;
      border-radius: 4px;
      background: rgba(8, 11, 15, 0.86);
      border: 1px solid var(--border-hi);
      color: var(--text);
    }
    .photo-btn:hover:not(:disabled) {
      border-color: var(--cyan);
      color: var(--cyan);
    }

    /* Inputs */
    .field-group {
      display: flex;
      flex-direction: column;
      gap: 4px;
    }
    .field-label {
      font-family: var(--mono);
      font-size: 11px;
      color: var(--muted);
      display: flex;
      justify-content: space-between;
    }
    input[type="text"], textarea {
      width: 100%;
      background: var(--panel-2);
      border: 1px solid var(--border);
      border-radius: 6px;
      color: var(--text);
      padding: 8px 10px;
      font-family: var(--sans);
      font-size: 13px;
      outline: none;
      transition: border-color 0.14s ease;
    }
    input[type="text"]:focus, textarea:focus {
      border-color: var(--cyan);
    }
    textarea {
      resize: vertical;
      min-height: 70px;
    }

    /* Status Tags & Inline Overlay Card */
    .tag {
      font-family: var(--mono);
      font-size: 10.5px;
      font-weight: 600;
      padding: 2px 7px;
      border-radius: 4px;
      border: 1px solid var(--border);
      background: var(--panel-3);
      color: var(--muted);
    }
    .tag.ok { color: var(--green); border-color: rgba(16, 185, 129, 0.4); background: var(--green-bg); }
    .tag.warn { color: var(--amber); border-color: rgba(245, 158, 11, 0.4); background: var(--amber-bg); }
    .tag.info { color: var(--cyan); border-color: rgba(34, 211, 238, 0.4); background: var(--cyan-bg); }
    .tag.err { color: var(--rose); border-color: rgba(244, 63, 94, 0.4); background: var(--rose-bg); }

    .overlay-strip {
      margin: 10px 14px 0;
      flex-shrink: 0;
    }
    .overlay-box {
      display: flex;
      align-items: center;
      gap: 12px;
      padding: 8px 11px;
      border: 1px solid rgba(34, 211, 238, 0.35);
      border-radius: 6px;
      background: rgba(14, 24, 34, 0.72);
      cursor: zoom-in;
      transition: border-color 0.14s ease;
    }
    .overlay-box:hover { border-color: var(--cyan); }
    .overlay-box img {
      width: 96px;
      height: 64px;
      object-fit: cover;
      border-radius: 4px;
      border: 1px solid var(--border-hi);
      background: #05070a;
      flex-shrink: 0;
    }
    .overlay-meta {
      display: flex;
      flex-direction: column;
      gap: 2px;
      font-size: 12px;
      color: var(--muted);
      flex: 1;
    }
    .overlay-title {
      font-family: var(--mono);
      font-size: 11px;
      font-weight: 700;
      color: var(--cyan);
    }

    /* Right Console */
    .console-card {
      background: var(--panel);
      border: 1px solid var(--border);
      border-radius: var(--radius);
      display: flex;
      flex-direction: column;
      min-height: 580px;
      max-height: calc(100vh - 110px);
      overflow: hidden;
    }

    .console-top {
      padding: 11px 14px;
      border-bottom: 1px solid var(--border);
      background: var(--panel-2);
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
    }

    .row-flex {
      display: flex;
      align-items: center;
      gap: 8px;
      flex-wrap: wrap;
    }

    .banner {
      margin: 10px 14px 0;
      padding: 9px 12px;
      border-radius: 6px;
      font-size: 12.5px;
      border: 1px solid var(--border);
      background: var(--panel-2);
      display: none;
      flex-direction: column;
      gap: 4px;
    }
    .banner.visible { display: flex; }
    .banner.ok { border-color: rgba(16, 185, 129, 0.45); background: var(--green-bg); color: #d1fae5; }
    .banner.warn { border-color: rgba(245, 158, 11, 0.45); background: var(--amber-bg); color: #fef3c7; }
    .banner.run { border-color: rgba(34, 211, 238, 0.45); background: var(--cyan-bg); color: #cffafe; }
    .banner.err { border-color: rgba(244, 63, 94, 0.45); background: var(--rose-bg); color: #ffe4e6; }

    details.telemetry-drawer {
      margin: 10px 14px 0;
      border: 1px solid var(--border);
      border-radius: 6px;
      background: #0a0e13;
      flex-shrink: 0;
    }
    details.telemetry-drawer > summary {
      list-style: none;
      cursor: pointer;
      padding: 6px 10px;
      font-family: var(--mono);
      font-size: 11px;
      color: var(--muted);
      display: flex;
      justify-content: space-between;
      align-items: center;
    }
    details.telemetry-drawer > summary::-webkit-details-marker { display: none; }
    .telemetry-log {
      max-height: 135px;
      overflow-y: auto;
      padding: 6px 10px 8px;
      border-top: 1px solid var(--border);
      font-family: var(--mono);
      font-size: 11px;
      color: #9fb0c7;
      display: flex;
      flex-direction: column;
      gap: 2px;
    }
    .telemetry-row { white-space: pre-wrap; word-break: break-word; }
    .telemetry-time { color: var(--dim); margin-right: 7px; }

    .stream {
      flex: 1;
      overflow-y: auto;
      padding: 14px;
      display: flex;
      flex-direction: column;
      gap: 12px;
    }

    .empty-state {
      margin: auto;
      text-align: center;
      max-width: 410px;
      color: var(--muted);
      padding: 28px 16px;
    }
    .empty-state-code {
      font-family: var(--mono);
      font-size: 11.5px;
      color: var(--cyan);
      margin-bottom: 6px;
    }

    .msg {
      border: 1px solid var(--border);
      border-radius: 7px;
      background: var(--panel-2);
      padding: 10px 13px;
      display: flex;
      flex-direction: column;
      gap: 7px;
    }
    .msg.user {
      background: rgba(34, 211, 238, 0.05);
      border-color: rgba(34, 211, 238, 0.25);
    }
    .msg.live {
      border-color: rgba(34, 211, 238, 0.45);
    }
    .msg-head {
      display: flex;
      align-items: center;
      justify-content: space-between;
      font-family: var(--mono);
      font-size: 10.5px;
      color: var(--muted);
    }
    .msg-role { font-weight: 700; letter-spacing: 0.05em; }
    .msg.user .msg-role { color: var(--cyan); }
    .msg.assistant .msg-role { color: var(--green); }
    .msg.thinking {
      background: rgba(148, 163, 184, 0.05);
      border-style: dashed;
      border-color: var(--border-hi);
      padding: 8px 12px;
    }
    .msg.thinking.live {
      border-color: rgba(34, 211, 238, 0.5);
      background: rgba(34, 211, 238, 0.06);
    }
    .msg.thinking .msg-role { color: var(--muted); }
    .msg.thinking.live .msg-role { color: var(--cyan); }
    .msg.thinking .msg-body {
      font-family: var(--mono);
      font-size: 12px;
      color: var(--muted);
    }
    .msg.error {
      background: var(--rose-bg);
      border-color: rgba(244, 63, 94, 0.5);
    }
    .msg.error .msg-role { color: var(--rose); }
    .msg-body {
      white-space: pre-wrap;
      word-break: break-word;
      font-size: 13.5px;
      line-height: 1.55;
      color: var(--text);
    }

    /* Tool Execution Cards in Main Stream */
    .tool-card {
      border: 1px solid var(--border-hi);
      border-radius: 7px;
      background: #0c1118;
      padding: 9px 12px;
      display: flex;
      flex-direction: column;
      gap: 7px;
    }
    .tool-card.running {
      border-color: rgba(34, 211, 238, 0.55);
      box-shadow: 0 0 16px rgba(34, 211, 238, 0.08);
    }
    .tool-card.error {
      border-color: rgba(244, 63, 94, 0.55);
    }
    .tool-head {
      display: flex;
      flex-wrap: wrap;
      align-items: center;
      justify-content: space-between;
      gap: 8px;
    }
    .tool-title-wrap {
      display: flex;
      align-items: center;
      gap: 8px;
      flex-wrap: wrap;
    }
    .tool-title {
      font-weight: 600;
      font-size: 12.5px;
      color: var(--text);
    }
    .tool-fn {
      font-family: var(--mono);
      font-size: 10.5px;
      color: var(--muted);
      padding: 1px 6px;
      border-radius: 4px;
      background: var(--panel-2);
      border: 1px solid var(--border);
    }
    .tool-summary {
      font-family: var(--mono);
      font-size: 11.5px;
      color: #bae6fd;
    }
    .tool-fields {
      display: grid;
      grid-template-columns: repeat(auto-fit, minmax(170px, 1fr));
      gap: 6px;
    }
    .tool-kv {
      padding: 5px 8px;
      border-radius: 5px;
      background: var(--panel-2);
      border: 1px solid var(--border);
      font-size: 12px;
    }
    .tool-kv-label {
      font-family: var(--mono);
      font-size: 10px;
      color: var(--muted);
      text-transform: uppercase;
    }
    .tool-kv-val {
      color: var(--text);
      font-weight: 500;
      word-break: break-word;
    }
    details.tool-desc {
      border: 1px solid var(--border);
      border-radius: 5px;
      background: var(--panel-2);
    }
    details.tool-desc > summary {
      list-style: none;
      cursor: pointer;
      padding: 6px 9px;
      font-family: var(--mono);
      font-size: 11px;
      color: var(--cyan);
      display: flex;
      justify-content: space-between;
      align-items: center;
    }
    details.tool-desc > summary::-webkit-details-marker { display: none; }
    .tool-desc-body {
      padding: 8px 10px;
      border-top: 1px solid var(--border);
      white-space: pre-wrap;
      word-break: break-word;
      font-size: 12.5px;
      color: var(--text);
    }
    .tool-live-feed {
      padding: 6px 9px;
      border-radius: 5px;
      background: rgba(34, 211, 238, 0.05);
      border: 1px solid rgba(34, 211, 238, 0.22);
      font-family: var(--mono);
      font-size: 11px;
      color: #a5f3fc;
      display: flex;
      flex-direction: column;
      gap: 2px;
      max-height: 120px;
      overflow-y: auto;
    }
    .tool-result {
      font-family: var(--mono);
      font-size: 11px;
      color: var(--green);
      padding-top: 3px;
      border-top: 1px solid var(--border);
    }
    .tool-result.err {
      color: #fda4af;
    }

    .composer {
      padding: 10px 14px;
      border-top: 1px solid var(--border);
      background: var(--panel-2);
      display: flex;
      gap: 8px;
      align-items: center;
    }
    .composer input {
      flex: 1;
    }

    /* Fullscreen Lightbox for overlay.png */
    .lightbox {
      position: fixed;
      inset: 0;
      background: rgba(4, 6, 9, 0.88);
      display: none;
      align-items: center;
      justify-content: center;
      padding: 24px;
      z-index: 50;
      cursor: zoom-out;
    }
    .lightbox.open { display: flex; }
    .lightbox img {
      max-width: 96vw;
      max-height: 92vh;
      border-radius: 8px;
      border: 1px solid var(--border-hi);
      box-shadow: 0 20px 50px rgba(0, 0, 0, 0.7);
    }

    .toast {
      position: fixed;
      bottom: 18px;
      right: 18px;
      padding: 9px 13px;
      border-radius: 6px;
      font-family: var(--mono);
      font-size: 11.5px;
      background: var(--panel-3);
      border: 1px solid var(--border-hi);
      color: var(--text);
      box-shadow: 0 10px 26px rgba(0, 0, 0, 0.45);
      display: none;
      z-index: 60;
    }
    .toast.show { display: block; }
    .toast.err { border-color: var(--rose); color: #fecdd3; }
  </style>
</head>
<body>
  <div class="app">
    <header class="topbar">
      <div class="brand">
        <span class="brand-mark">λ</span>
        <span>AUTO-VINTED <span class="brand-slash">//</span> STUDIO</span>
        <span class="pill" title="Konfiguriertes pi-durable Modell">${modelLabel}</span>
      </div>

      <div class="topbar-status">
        <span class="pill" id="bridgePill">
          <span class="dot" id="bridgeDot"></span>
          <span id="bridgeLabel">BRIDGE: …</span>
        </span>
        <span class="pill" id="tabPill">
          <span class="dot" id="tabDot"></span>
          <span id="tabLabel">VINTED-TAB: UNGEPRÜFT</span>
        </span>
        <button type="button" class="btn-mono" id="openPopupBtn" title="Öffnet https://www.vinted.de/items/new als eigenes sichtbares Popup-Fenster neben Studio (verhindert Firefox-Hintergrunddrosselung)">↗ Vinted-Popup</button>
        <button type="button" class="btn-mono" id="probeBtn" title="Prüft live, ob https://www.vinted.de/items/new gekoppelt und leer ist">↻ Tab prüfen</button>
        <span class="pill" id="draftPill">DRAFT: —</span>
      </div>

      <div class="topbar-actions">
        <button type="button" class="btn-mono" id="resetBtn" title="Aktuelle Sitzung schließen, Foto-Staging leeren und Bridge für den nächsten Vinted-Tab zurücksetzen">⟳ Neuer Artikel</button>
      </div>
    </header>

    <details class="guide" id="quickGuide">
      <summary>
        <span>? KURZANLEITUNG // WORKFLOW IN 4 SCHRITTEN</span>
        <span class="guide-chevron">▶</span>
      </summary>
      <div class="guide-grid">
        <div class="guide-step">
          <div class="guide-step-num">01 // FOTOS DROPPEN</div>
          Ziehe deine Fotos direkt links in die Dropzone (oder <code>Ctrl+V</code>). <strong>Platz 01 muss die Übersicht mit aufgeklapptem Zollstock sein</strong> – Reihenfolge per Drag oder <code>#1</code> ändern.
        </div>
        <div class="guide-step">
          <div class="guide-step-num">02 // PREIS &amp; INFOS</div>
          Optional Wunschpreis und Zusatzinfos (Marke, Mängel, Schnitt) eintragen. Tipp: Studio-Fenster auf die linke Bildschirmhälfte legen, dann siehst du Live-Output &amp; Popup nebeneinander.
        </div>
        <div class="guide-step">
          <div class="guide-step-num">03 // 1-KLICK START</div>
          Klicke <strong>▶ Entwurf starten</strong>: Ist noch kein Vinted-Tab verbunden, öffnet Studio das <strong>Vinted-Popup automatisch im Vordergrund</strong>, wartet auf Violentmonkey und startet von selbst.
        </div>
        <div class="guide-step">
          <div class="guide-step-num">04 // SPEICHERN &amp; NÄCHSTER</div>
          Im Vinted-Popup alle Angaben (besonders <strong>GESCHÄTZT</strong>) prüfen, selbst speichern und Popup schließen. Für den nächsten Artikel oben <strong>⟳ Neuer Artikel</strong> klicken.
        </div>
      </div>
    </details>

    <main class="workspace">
      <section class="col-left">
        <div class="card">
          <div class="card-header">
            <span><span class="accent">01</span> // FOTOS</span>
            <span id="photoCountLabel">0 / 20</span>
          </div>

          <input type="file" id="fileInput" multiple accept="image/jpeg,image/png,image/webp" hidden />
          <div class="dropzone" id="dropzone" tabindex="0" role="button" aria-label="Fotos ablegen oder auswählen">
            <div class="dropzone-title">Fotos hierher ziehen oder klicken</div>
            <div class="dropzone-sub">JPEG · PNG · WebP · Nr. 01 = Übersicht + Zollstock</div>
          </div>

          <div class="photo-grid" id="photoGrid"></div>
        </div>

        <div class="card">
          <div class="card-header">
            <span><span class="accent">02</span> // PARAMETER</span>
            <span>OPTIONAL</span>
          </div>

          <div class="field-group">
            <label class="field-label" for="priceInput">
              <span>WUNSCHPREIS (€)</span>
              <span>leer = Vorschlag</span>
            </label>
            <input type="text" id="priceInput" inputmode="decimal" placeholder="z. B. 18 oder 19,50" />
          </div>

          <div class="field-group">
            <label class="field-label" for="notesInput">
              <span>ZUSATZINFORMATIONEN</span>
              <span>Marke · Mängel · Passform</span>
            </label>
            <textarea id="notesInput" placeholder="z. B. Marke COS, Etikett fehlt, Größe ca. M, kleiner Fadenzieher am Saum…"></textarea>
          </div>

          <button type="button" class="btn-primary" id="startBtn" disabled>
            ▶ ENTWURF STARTEN (⌘↵)
          </button>
        </div>
      </section>

      <section class="console-card">
        <div class="console-top">
          <div class="row-flex">
            <div class="card-header">
              <span><span class="accent">PI-DURABLE</span> // AGENT OUTPUT</span>
            </div>
            <span id="runStatusTag" class="tag">IDLE</span>
          </div>
          <div class="row-flex">
            <span class="pill" id="usagePill" title="Token-Verbrauch &amp; geschätzte Modellkosten dieser Sitzung">0 TOK · $0.0000</span>
            <span class="pill" id="ssePill">
              <span class="dot" id="sseDot"></span>
              <span id="sseLabel">STREAM: VERBINDE…</span>
            </span>
            <button type="button" class="btn-mono btn-danger" id="abortBtn" hidden>■ Stop</button>
          </div>
        </div>

        <div class="banner" id="verdictBanner">
          <strong id="verdictTitle"></strong>
          <span id="verdictNotice"></span>
        </div>

        <div class="overlay-strip" id="overlayContainer" hidden>
          <div class="overlay-box" id="overlayBox" title="Klicken zum Vergrößern">
            <img id="overlayImg" alt="Mess-Kontrollbild" />
            <div class="overlay-meta">
              <span class="overlay-title">MESS-KONTROLLBILD // ZOLLSTOCK &amp; SPANNEN</span>
              <span>Eingezeichnete Messpunkte prüfen · Klicken für Vollansicht</span>
            </div>
            <span class="tag info">⤢ ZOOM</span>
          </div>
        </div>

        <details class="telemetry-drawer" id="telemetryDrawer">
          <summary>
            <span>BRIDGE &amp; WORKFLOW ROH-LOG</span>
            <span id="telemetryActive">Bereit</span>
          </summary>
          <div class="telemetry-log" id="telemetryLog">
            <div class="telemetry-row"><span class="telemetry-time">--:--:--</span>Warte auf Fotos &amp; Start…</div>
          </div>
        </details>

        <div class="stream" id="stream">
          <div class="empty-state" id="emptyState">
            <div class="empty-state-code">[ READY // NO ACTIVE RUN ]</div>
            Lege links deine Artikelfotos ab (Zollstock-Übersicht auf Platz <strong>01</strong>), ergänze bei Bedarf Preis &amp; Hinweise und starte den Lauf.
          </div>
        </div>

        <form class="composer" id="composerForm">
          <input
            type="text"
            id="chatInput"
            placeholder="Rückfrage beantworten oder Korrektur an den Agenten senden…"
            disabled
          />
          <button type="submit" id="sendBtn" disabled>Senden ↵</button>
        </form>
      </section>
    </main>
  </div>

  <div class="lightbox" id="lightbox">
    <img id="lightboxImg" alt="Mess-Kontrollbild Vollansicht" />
  </div>

  <div class="toast" id="toast"></div>

  <script nonce="${nonce}">
    (() => {
      const UI_HEADER = { "X-Vinted-UI": "1" };

      const el = (id) => document.getElementById(id);
      const dropzone = el("dropzone");
      const fileInput = el("fileInput");
      const photoGrid = el("photoGrid");
      const photoCountLabel = el("photoCountLabel");
      const priceInput = el("priceInput");
      const notesInput = el("notesInput");
      const startBtn = el("startBtn");
      const openPopupBtn = el("openPopupBtn");
      const probeBtn = el("probeBtn");
      const resetBtn = el("resetBtn");
      const abortBtn = el("abortBtn");
      const bridgeDot = el("bridgeDot");
      const bridgeLabel = el("bridgeLabel");
      const tabDot = el("tabDot");
      const tabLabel = el("tabLabel");
      const draftPill = el("draftPill");
      const runStatusTag = el("runStatusTag");
      const usagePill = el("usagePill");
      const overlayContainer = el("overlayContainer");
      const overlayBox = el("overlayBox");
      const overlayImg = el("overlayImg");
      const lightbox = el("lightbox");
      const lightboxImg = el("lightboxImg");
      const sseDot = el("sseDot");
      const sseLabel = el("sseLabel");
      const verdictBanner = el("verdictBanner");
      const verdictTitle = el("verdictTitle");
      const verdictNotice = el("verdictNotice");
      const telemetryLog = el("telemetryLog");
      const telemetryActive = el("telemetryActive");
      const stream = el("stream");
      const emptyState = el("emptyState");
      const composerForm = el("composerForm");
      const chatInput = el("chatInput");
      const sendBtn = el("sendBtn");
      const toast = el("toast");

      let photos = [];
      let uploadingCount = 0;
      let hasSession = false;
      let waitingPopupCancel = null;
      let latestTabState = "waiting";
      let uiState = null;
      let conversation = null;
      let overlayRev = 0;
      let dragSourceId = null;
      let toastTimer = null;
      const openDetailKeys = new Set();

      function notify(msg, isErr = false) {
        toast.textContent = msg;
        toast.className = isErr ? "toast show err" : "toast show";
        clearTimeout(toastTimer);
        toastTimer = setTimeout(() => { toast.className = "toast"; }, 3800);
      }

      async function api(url, options = {}) {
        const headers = Object.assign({}, UI_HEADER, options.headers || {});
        const res = await fetch(url, Object.assign({}, options, { headers }));
        const contentType = res.headers.get("content-type") || "";
        const data = contentType.includes("application/json")
          ? await res.json()
          : { error: await res.text() };
        if (!res.ok) {
          throw new Error(data.error || ("HTTP " + res.status));
        }
        return data;
      }

      function isBusy() {
        return (
          uploadingCount > 0 ||
          Boolean(waitingPopupCancel) ||
          (uiState && (uiState.status === "running" || uiState.status === "correcting"))
        );
      }

      function syncControls() {
        const waiting = Boolean(waitingPopupCancel);
        const locked = hasSession || uploadingCount > 0 || waiting;
        dropzone.classList.toggle("disabled", locked);
        priceInput.disabled = hasSession || waiting;
        notesInput.disabled = hasSession || waiting;
        startBtn.disabled = locked || photos.length === 0;
        startBtn.textContent = uploadingCount > 0
          ? "PRÜFE FOTOS (" + uploadingCount + ")…"
          : waiting
            ? "WARTE AUF VINTED-POPUP…"
            : hasSession
              ? "ENTWURF AKTIV"
              : "▶ ENTWURF STARTEN (⌘↵)";

        const running = Boolean(
          waiting ||
          (uiState && (uiState.status === "running" || uiState.status === "correcting")) ||
          (conversation && conversation.live && conversation.live.run)
        );
        abortBtn.hidden = !running;
        chatInput.disabled = !hasSession;
        sendBtn.disabled = !hasSession;
      }

      function renderPhotos() {
        photoCountLabel.textContent = photos.length + " / 20";
        photoGrid.replaceChildren();
        const locked = hasSession || uploadingCount > 0;

        photos.forEach((p, index) => {
          const card = document.createElement("div");
          card.className = index === 0 ? "photo-item primary" : "photo-item";
          card.draggable = !locked;

          const img = document.createElement("img");
          img.src = "/api/photos/" + encodeURIComponent(p.id) + "/preview";
          img.alt = p.name;
          card.appendChild(img);

          const badge = document.createElement("div");
          badge.className = "photo-badge";
          const num = String(index + 1).padStart(2, "0");
          badge.textContent = index === 0 ? num + " · ZOLLSTOCK" : num + " · DETAIL";
          card.appendChild(badge);

          if (!locked) {
            const controls = document.createElement("div");
            controls.className = "photo-controls";
            if (index > 0) {
              const pin = document.createElement("button");
              pin.type = "button";
              pin.className = "photo-btn";
              pin.title = "Als Übersichtsfoto Nr. 01 setzen";
              pin.textContent = "#1";
              pin.addEventListener("click", (ev) => {
                ev.stopPropagation();
                promotePhoto(p.id);
              });
              controls.appendChild(pin);
            }
            const del = document.createElement("button");
            del.type = "button";
            del.className = "photo-btn";
            del.title = "Foto entfernen";
            del.textContent = "×";
            del.addEventListener("click", (ev) => {
              ev.stopPropagation();
              removePhoto(p.id);
            });
            controls.appendChild(del);
            card.appendChild(controls);

            card.addEventListener("dragstart", () => {
              dragSourceId = p.id;
              card.classList.add("dragging");
            });
            card.addEventListener("dragend", () => {
              dragSourceId = null;
              card.classList.remove("dragging");
            });
            card.addEventListener("dragover", (ev) => {
              ev.preventDefault();
            });
            card.addEventListener("drop", (ev) => {
              ev.preventDefault();
              if (!dragSourceId || dragSourceId === p.id) return;
              reorderPhotos(dragSourceId, p.id);
            });
          }

          photoGrid.appendChild(card);
        });
        syncControls();
      }

      async function uploadFiles(fileList) {
        if (hasSession) return;
        const files = Array.from(fileList || []).filter((f) => f.size > 0);
        if (!files.length) return;
        if (photos.length + files.length > 20) {
          notify("Maximal 20 Fotos pro Artikel erlaubt.", true);
          return;
        }
        uploadingCount += files.length;
        syncControls();
        for (const file of files) {
          try {
            const added = await api("/api/photos", {
              method: "POST",
              headers: {
                "Content-Type": file.type || "application/octet-stream",
                "X-Photo-Name": encodeURIComponent(file.name || "photo.jpg"),
              },
              body: file,
            });
            photos = added.photos;
          } catch (err) {
            notify((file.name || "Foto") + ": " + err.message, true);
          } finally {
            uploadingCount = Math.max(0, uploadingCount - 1);
            renderPhotos();
          }
        }
      }

      async function promotePhoto(id) {
        const rest = photos.map((p) => p.id).filter((x) => x !== id);
        try {
          const res = await api("/api/photos/order", {
            method: "PUT",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({ ids: [id, ...rest] }),
          });
          photos = res.photos;
          renderPhotos();
        } catch (err) {
          notify(err.message, true);
        }
      }

      async function reorderPhotos(fromId, toId) {
        const ids = photos.map((p) => p.id);
        const fromIdx = ids.indexOf(fromId);
        const toIdx = ids.indexOf(toId);
        if (fromIdx < 0 || toIdx < 0) return;
        ids.splice(fromIdx, 1);
        ids.splice(toIdx, 0, fromId);
        try {
          const res = await api("/api/photos/order", {
            method: "PUT",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({ ids }),
          });
          photos = res.photos;
          renderPhotos();
        } catch (err) {
          notify(err.message, true);
        }
      }

      async function removePhoto(id) {
        try {
          const res = await api("/api/photos/" + encodeURIComponent(id), {
            method: "DELETE",
          });
          photos = res.photos;
          renderPhotos();
        } catch (err) {
          notify(err.message, true);
        }
      }

      function renderStatusAndTelemetry() {
        const status = (uiState && uiState.status) || "idle";
        runStatusTag.textContent = status.toUpperCase();
        runStatusTag.className =
          status === "verified"
            ? "tag ok"
            : status === "running" || status === "correcting"
              ? "tag info"
              : status === "review"
                ? "tag warn"
                : status === "failed"
                  ? "tag err"
                  : "tag";

        document.title =
          status === "verified"
            ? "✅ FERTIG // AUTO-VINTED"
            : status === "running" || status === "correcting"
              ? "⏳ LÄUFT… // AUTO-VINTED"
              : status === "review"
                ? "⚠️ PRÜFEN // AUTO-VINTED"
                : status === "failed"
                  ? "❌ STOPP // AUTO-VINTED"
                  : "AUTO-VINTED // STUDIO";

        draftPill.textContent = "DRAFT: " + ((uiState && uiState.draftId) || "—");

        const usage = (uiState && uiState.usage) || { tokens: 0, costUsd: 0 };
        usagePill.textContent =
          Number(usage.tokens || 0).toLocaleString("de-DE") +
          " TOK · $" +
          Number(usage.costUsd || 0).toFixed(4);

        if (uiState && uiState.hasOverlay) {
          if (overlayContainer.hidden) {
            overlayRev++;
            const src = "/api/runs/overlay?v=" + overlayRev;
            overlayImg.src = src;
            lightboxImg.src = src;
          }
          overlayContainer.hidden = false;
        } else {
          overlayContainer.hidden = true;
        }

        // Verdict & active status banner
        if (!uiState || uiState.status === "idle") {
          verdictBanner.className = "banner";
        } else if (uiState.status === "running" || uiState.status === "correcting") {
          verdictBanner.className = "banner visible run";
          verdictTitle.textContent = uiState.activeLabel || "Agent arbeitet…";
          verdictNotice.textContent = uiState.status === "correcting"
            ? "Automatische Nachprüfung offener Formularfelder aktiv."
            : "";
        } else if (uiState.error) {
          verdictBanner.className = "banner visible err";
          verdictTitle.textContent = uiState.error;
          verdictNotice.textContent = uiState.verdict || "";
        } else if (uiState.status === "verified") {
          verdictBanner.className = uiState.reviewNotice ? "banner visible warn" : "banner visible ok";
          verdictTitle.textContent = "[Formularprüfung] " + (uiState.verdict || "Bestätigt");
          verdictNotice.textContent = uiState.reviewNotice ? "⚠️ " + uiState.reviewNotice : "";
        } else {
          verdictBanner.className = "banner visible warn";
          verdictTitle.textContent = "[Formularprüfung] " + (uiState.verdict || "Bitte prüfen");
          verdictNotice.textContent = uiState.reviewNotice ? "⚠️ " + uiState.reviewNotice : "";
        }

        // Telemetry log
        const log = (uiState && uiState.progressLog) || [];
        const liveTools = (conversation && conversation.live && conversation.live.tools) || [];
        const activeTools = liveTools.filter((t) => t.status === "running").map((t) => t.name);
        telemetryActive.textContent = activeTools.length
          ? activeTools.join(", ")
          : (uiState && uiState.activeLabel) || (hasSession ? "Bereit für Rückfragen" : "Bereit");

        if (log.length > 0) {
          telemetryLog.replaceChildren();
          for (const item of log) {
            const row = document.createElement("div");
            row.className = "telemetry-row";
            const ts = document.createElement("span");
            ts.className = "telemetry-time";
            ts.textContent = item.at;
            row.appendChild(ts);
            row.appendChild(document.createTextNode(item.text));
            telemetryLog.appendChild(row);
          }
          telemetryLog.scrollTop = telemetryLog.scrollHeight;
        }
      }

      function formatDuration(ms) {
        if (typeof ms !== "number" || !Number.isFinite(ms)) return "";
        return ms >= 1000 ? (ms / 1000).toFixed(1) + "s" : Math.round(ms) + "ms";
      }

      function renderConversation() {
        const timeline =
          (conversation && Array.isArray(conversation.items) && conversation.items) ||
          [];
        const fallbackMsgs = (conversation && conversation.messages) || [];
        const items = timeline.length
          ? timeline
          : fallbackMsgs.map((m) => ({ kind: m.role, id: m.id, text: m.text }));

        if (!items.length) {
          stream.replaceChildren(emptyState);
          emptyState.hidden = false;
          return;
        }
        emptyState.hidden = true;
        const nearBottom = stream.scrollHeight - stream.scrollTop - stream.clientHeight < 110;
        stream.replaceChildren();

        const progressLog = (uiState && uiState.progressLog) || [];

        for (const item of items) {
          if (item.kind === "user" || item.kind === "assistant") {
            const box = document.createElement("article");
            box.className = "msg " + item.kind + (item.live ? " live" : "");
            const head = document.createElement("div");
            head.className = "msg-head";
            const role = document.createElement("span");
            role.className = "msg-role";
            role.textContent =
              item.kind === "user"
                ? "VERKÄUFER // INPUT"
                : item.live
                  ? "VINTED-AGENT // SCHREIBT…"
                  : "VINTED-AGENT // ERGEBNIS";
            head.appendChild(role);

            if (item.kind === "assistant" && item.text && !item.live) {
              const copyBtn = document.createElement("button");
              copyBtn.type = "button";
              copyBtn.className = "btn-mono";
              copyBtn.textContent = "Kopieren";
              copyBtn.addEventListener("click", async () => {
                await navigator.clipboard.writeText(item.text);
                notify("Antwort in die Zwischenablage kopiert.");
              });
              head.appendChild(copyBtn);
            }
            box.appendChild(head);

            const body = document.createElement("div");
            body.className = "msg-body";
            body.textContent = item.text || "";
            box.appendChild(body);
            stream.appendChild(box);
            continue;
          }

          if (item.kind === "thinking") {
            const box = document.createElement("article");
            box.className = "msg thinking" + (item.live ? " live" : "");
            const head = document.createElement("div");
            head.className = "msg-head";
            const role = document.createElement("span");
            role.className = "msg-role";
            role.textContent = item.live
              ? "● AGENT // DENKT NACH…"
              : "AGENT // DENKSCHRITT";
            head.appendChild(role);
            box.appendChild(head);

            const body = document.createElement("div");
            body.className = "msg-body";
            body.textContent = item.text || "";
            box.appendChild(body);
            stream.appendChild(box);
            continue;
          }

          if (item.kind === "error") {
            const box = document.createElement("article");
            box.className = "msg error";
            const head = document.createElement("div");
            head.className = "msg-head";
            const role = document.createElement("span");
            role.className = "msg-role";
            role.textContent = "FEHLER // LAUFZEIT";
            head.appendChild(role);
            box.appendChild(head);

            const body = document.createElement("div");
            body.className = "msg-body";
            body.textContent = item.text || "";
            box.appendChild(body);
            stream.appendChild(box);
            continue;
          }

          if (item.kind === "tool") {
            const card = document.createElement("article");
            card.className =
              "tool-card" +
              (item.status === "running" ? " running" : "") +
              (item.status === "error" ? " error" : "");

            const head = document.createElement("div");
            head.className = "tool-head";

            const titleWrap = document.createElement("div");
            titleWrap.className = "tool-title-wrap";
            const title = document.createElement("span");
            title.className = "tool-title";
            title.textContent = item.label || item.name;
            titleWrap.appendChild(title);

            const fnBadge = document.createElement("span");
            fnBadge.className = "tool-fn";
            fnBadge.textContent = item.name;
            titleWrap.appendChild(fnBadge);
            head.appendChild(titleWrap);

            const statusTag = document.createElement("span");
            const dur = formatDuration(item.durationMs);
            if (item.status === "running") {
              statusTag.className = "tag info";
              statusTag.textContent = "● LÄUFT…";
            } else if (item.status === "error") {
              statusTag.className = "tag err";
              statusTag.textContent = dur ? "FEHLER · " + dur : "FEHLER";
            } else if (item.status === "pending") {
              statusTag.className = "tag";
              statusTag.textContent = "WARTET";
            } else {
              statusTag.className = "tag ok";
              statusTag.textContent = dur ? "OK · " + dur : "OK";
            }
            head.appendChild(statusTag);
            card.appendChild(head);

            if (item.summary && (!item.fields || !item.fields.length)) {
              const sum = document.createElement("div");
              sum.className = "tool-summary";
              sum.textContent = item.summary;
              card.appendChild(sum);
            }

            if (Array.isArray(item.fields) && item.fields.length) {
              const shortFields = item.fields.filter((f) => !f.multiline);
              const longFields = item.fields.filter((f) => f.multiline);

              if (shortFields.length) {
                const grid = document.createElement("div");
                grid.className = "tool-fields";
                for (const f of shortFields) {
                  const kv = document.createElement("div");
                  kv.className = "tool-kv";
                  const lbl = document.createElement("div");
                  lbl.className = "tool-kv-label";
                  lbl.textContent = f.label;
                  const val = document.createElement("div");
                  val.className = "tool-kv-val";
                  val.textContent = f.value;
                  kv.appendChild(lbl);
                  kv.appendChild(val);
                  grid.appendChild(kv);
                }
                card.appendChild(grid);
              }

              for (const f of longFields) {
                const detailKey = item.id + ":" + f.label;
                const det = document.createElement("details");
                det.className = "tool-desc";
                // Auto-open the generated listing description so the seller sees it immediately!
                det.open = openDetailKeys.has(detailKey) || f.label === "Beschreibung";
                det.addEventListener("toggle", () => {
                  if (det.open) openDetailKeys.add(detailKey);
                  else openDetailKeys.delete(detailKey);
                });

                const summaryEl = document.createElement("summary");
                const leftSpan = document.createElement("span");
                leftSpan.textContent = "▾ " + f.label.toUpperCase() + " (" + f.value.length + " Zeichen)";
                summaryEl.appendChild(leftSpan);

                const copyFieldBtn = document.createElement("button");
                copyFieldBtn.type = "button";
                copyFieldBtn.className = "btn-mono";
                copyFieldBtn.textContent = "Kopieren";
                copyFieldBtn.addEventListener("click", async (ev) => {
                  ev.preventDefault();
                  ev.stopPropagation();
                  await navigator.clipboard.writeText(f.value);
                  notify(f.label + " kopiert.");
                });
                summaryEl.appendChild(copyFieldBtn);
                det.appendChild(summaryEl);

                const bodyEl = document.createElement("div");
                bodyEl.className = "tool-desc-body";
                bodyEl.textContent = f.value;
                det.appendChild(bodyEl);
                card.appendChild(det);
              }
            }

            // Stream the latest Rust/Bridge/Jev steps right inside the active running tool card!
            if (item.status === "running" && progressLog.length > 0) {
              const feed = document.createElement("div");
              feed.className = "tool-live-feed";
              const recent = progressLog.slice(-10);
              for (const step of recent) {
                const line = document.createElement("div");
                line.textContent = step.at + "  " + step.text;
                feed.appendChild(line);
              }
              card.appendChild(feed);
              feed.scrollTop = feed.scrollHeight;
            }

            if (item.resultSummary) {
              const resRow = document.createElement("div");
              resRow.className = item.isError ? "tool-result err" : "tool-result";
              resRow.textContent = (item.isError ? "✕ " : "✓ ") + item.resultSummary;
              card.appendChild(resRow);
            }

            stream.appendChild(card);
          }
        }

        if (nearBottom) stream.scrollTop = stream.scrollHeight;
      }

      function applyBridgeStatus(bridge, tabProbe, tabConnection) {
        if (bridge && bridge.online) {
          bridgeDot.className = "dot ok";
          bridgeLabel.textContent = "BRIDGE: ONLINE";
        } else {
          bridgeDot.className = "dot err";
          bridgeLabel.textContent = "BRIDGE: OFFLINE";
        }
        if (tabProbe) {
          if (tabProbe.state === "ready") {
            tabDot.className = "dot ok";
            tabLabel.textContent = "VINTED-TAB: BEREIT";
          } else if (tabProbe.state === "occupied") {
            tabDot.className = "dot warn";
            tabLabel.textContent = "VINTED-TAB: NICHT LEER";
          } else if (tabProbe.state === "active_run") {
            tabDot.className = "dot run";
            tabLabel.textContent = "VINTED-TAB: GEBUNDEN";
          } else {
            tabDot.className = "dot err";
            tabLabel.textContent = "VINTED-TAB: " + (tabProbe.label || "KEIN TAB");
          }
          if (tabProbe.detail) el("tabPill").title = tabProbe.detail;
          return;
        }
        if (tabConnection) {
          latestTabState = tabConnection.state || "waiting";
          el("tabPill").title = tabConnection.detail || "";
          if (tabConnection.state === "connected") {
            tabDot.className = hasSession ? "dot run" : "dot ok";
            tabLabel.textContent = hasSession
              ? "VINTED-TAB: GEBUNDEN"
              : "VINTED-TAB: VERBUNDEN";
          } else if (tabConnection.state === "waiting") {
            tabDot.className = "dot warn";
            tabLabel.textContent = "VINTED-TAB: KEIN TAB OFFEN";
          } else {
            tabDot.className = "dot err";
            tabLabel.textContent = "VINTED-TAB: " + (tabConnection.label || "FEHLER");
          }
        }
      }

      // Dropzone & Paste Events
      dropzone.addEventListener("click", () => { if (!hasSession) fileInput.click(); });
      dropzone.addEventListener("keydown", (ev) => {
        if ((ev.key === "Enter" || ev.key === " ") && !hasSession) {
          ev.preventDefault();
          fileInput.click();
        }
      });
      fileInput.addEventListener("change", () => {
        uploadFiles(fileInput.files);
        fileInput.value = "";
      });
      dropzone.addEventListener("dragover", (ev) => {
        ev.preventDefault();
        if (!hasSession) dropzone.classList.add("dragover");
      });
      dropzone.addEventListener("dragleave", () => dropzone.classList.remove("dragover"));
      dropzone.addEventListener("drop", (ev) => {
        ev.preventDefault();
        dropzone.classList.remove("dragover");
        if (ev.dataTransfer && ev.dataTransfer.files.length) {
          uploadFiles(ev.dataTransfer.files);
        }
      });
      window.addEventListener("paste", (ev) => {
        if (hasSession) return;
        const active = document.activeElement;
        if (active === priceInput || active === notesInput || active === chatInput) {
          if (!ev.clipboardData || !ev.clipboardData.files.length) return;
        }
        if (ev.clipboardData && ev.clipboardData.files.length) {
          uploadFiles(ev.clipboardData.files);
        }
      });

      function openVintedPopupWindow() {
        const availW = window.screen.availWidth || 1440;
        const availH = window.screen.availHeight || 900;
        const availLeft = window.screen.availLeft || 0;
        const availTop = window.screen.availTop || 0;
        const width = Math.max(760, Math.min(1080, Math.floor(availW * 0.54)));
        const height = Math.max(720, availH - 40);
        const left = availLeft + Math.max(0, availW - width - 16);
        const top = availTop + 20;
        const features = [
          "popup=yes",
          "width=" + width,
          "height=" + height,
          "left=" + left,
          "top=" + top,
          "noopener",
          "noreferrer",
        ].join(",");
        window.open("https://www.vinted.de/items/new", "_blank", features);
      }

      function waitForPopupConnection(timeoutMs = 15000) {
        return new Promise((resolve, reject) => {
          const deadline = Date.now() + timeoutMs;
          let timer = null;
          const cleanup = () => {
            if (timer) clearInterval(timer);
            waitingPopupCancel = null;
          };
          waitingPopupCancel = () => {
            cleanup();
            reject(new Error("Start abgebrochen."));
          };
          syncControls();
          timer = setInterval(async () => {
            if (latestTabState === "connected") {
              cleanup();
              resolve();
              return;
            }
            if (latestTabState === "auth_failed") {
              cleanup();
              reject(new Error("Violentmonkey-Schlüssel weicht ab (HTTP 403). Bitte im Vinted-Popup koppeln."));
              return;
            }
            if (Date.now() > deadline) {
              cleanup();
              reject(new Error("Zeitlimit beim Warten auf Vinted-Popup (Userscript aktiv & gekoppelt?)."));
              return;
            }
            try {
              const st = await api("/api/status");
              if (st.tabConnection) {
                applyBridgeStatus(st.bridge, null, st.tabConnection);
                if (st.tabConnection.state === "connected") {
                  cleanup();
                  resolve();
                }
              }
            } catch {
              /* Retry on next tick */
            }
          }, 350);
        });
      }

      async function startRun() {
        if (hasSession || uploadingCount > 0 || waitingPopupCancel || photos.length === 0) return;
        try {
          if (latestTabState !== "connected") {
            // Open the Vinted popup synchronously inside the user's click gesture
            // so it stays in the foreground while Studio waits in the background!
            openVintedPopupWindow();
            notify("Vinted-Popup geöffnet – warte auf Userscript-Verbindung…");
            await waitForPopupConnection();
          }
          startBtn.disabled = true;
          startBtn.textContent = "PRÜFE FORMULAR & STARTE…";
          await api("/api/runs/start", {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({
              price: priceInput.value.trim() || undefined,
              notes: notesInput.value.trim() || undefined,
            }),
          });
          hasSession = true;
          applyBridgeStatus({ online: true }, { state: "active_run" });
          syncControls();
        } catch (err) {
          notify(err.message, true);
          syncControls();
        }
      }

      startBtn.addEventListener("click", startRun);
      window.addEventListener("keydown", (ev) => {
        if ((ev.metaKey || ev.ctrlKey) && ev.key === "Enter" && !hasSession && photos.length > 0) {
          ev.preventDefault();
          startRun();
        }
        if (ev.key === "Escape" && lightbox.classList.contains("open")) {
          lightbox.classList.remove("open");
        }
      });

      openPopupBtn.addEventListener("click", () => {
        openVintedPopupWindow();
        notify("Vinted-Popup geöffnet – bitte neben Studio sichtbar lassen.");
      });

      probeBtn.addEventListener("click", async () => {
        probeBtn.disabled = true;
        tabLabel.textContent = "VINTED-TAB: PRÜFE…";
        try {
          const data = await api("/api/status?probe=1");
          applyBridgeStatus(data.bridge, data.tab);
          if (data.tab && data.tab.detail) notify(data.tab.detail, data.tab.state !== "ready" && data.tab.state !== "active_run");
        } catch (err) {
          notify(err.message, true);
        } finally {
          probeBtn.disabled = false;
        }
      });

      resetBtn.addEventListener("click", async () => {
        if (isBusy() && !window.confirm("Laufenden Agenten wirklich abbrechen und für neuen Artikel zurücksetzen?")) {
          return;
        }
        resetBtn.disabled = true;
        try {
          const res = await api("/api/reset", { method: "POST" });
          photos = res.photos || [];
          hasSession = false;
          uiState = null;
          conversation = null;
          priceInput.value = "";
          notesInput.value = "";
          chatInput.value = "";
          telemetryLog.innerHTML = '<div class="telemetry-row"><span class="telemetry-time">--:--:--</span>Bridge neu gestartet. Bereit für nächsten Vinted-Tab.</div>';
          applyBridgeStatus(res.bridge, { state: "unchecked", label: "NEUER TAB BEREIT?" });
          tabDot.className = "dot";
          tabLabel.textContent = "VINTED-TAB: UNGEPRÜFT";
          renderPhotos();
          renderStatusAndTelemetry();
          renderConversation();
          notify("Zurückgesetzt & Bridge neu gestartet.");
        } catch (err) {
          notify(err.message, true);
        } finally {
          resetBtn.disabled = false;
        }
      });

      abortBtn.addEventListener("click", async () => {
        if (waitingPopupCancel) {
          waitingPopupCancel();
          syncControls();
          return;
        }
        abortBtn.disabled = true;
        try {
          const res = await api("/api/runs/abort", { method: "POST" });
          hasSession = false;
          latestTabState = "waiting";
          if (Array.isArray(res.photos)) photos = res.photos;
          renderPhotos();
          renderStatusAndTelemetry();
          syncControls();
          notify("Lauf gestoppt & Bridge bereinigt. Fotos bleiben für Neustart bereit.");
        } catch (err) {
          notify(err.message, true);
        } finally {
          abortBtn.disabled = false;
        }
      });

      composerForm.addEventListener("submit", async (ev) => {
        ev.preventDefault();
        const text = chatInput.value.trim();
        if (!text || !hasSession) return;
        chatInput.value = "";
        try {
          await api("/api/runs/input", {
            method: "POST",
            headers: { "Content-Type": "application/json" },
            body: JSON.stringify({ text }),
          });
        } catch (err) {
          notify(err.message, true);
          chatInput.value = text;
        }
      });

      overlayBox.addEventListener("click", () => lightbox.classList.add("open"));
      lightbox.addEventListener("click", () => lightbox.classList.remove("open"));

      // Connect SSE stream to pi-durable backend
      function connectStream() {
        const es = new EventSource("/api/runs/events");
        es.onopen = () => {
          sseDot.className = "dot ok";
          sseLabel.textContent = "STREAM: LIVE";
        };
        es.onerror = () => {
          sseDot.className = "dot warn";
          sseLabel.textContent = "STREAM: RECONNECT…";
        };
        es.addEventListener("state", (ev) => {
          try {
            const payload = JSON.parse(ev.data);
            if (Array.isArray(payload.photos)) {
              photos = payload.photos;
            }
            hasSession = Boolean(payload.hasSession);
            if (payload.bridge || payload.tabConnection) {
              applyBridgeStatus(payload.bridge, null, payload.tabConnection);
            }
            if (payload.ui !== undefined) {
              uiState = payload.ui;
              if (uiState && uiState.price && !priceInput.value) priceInput.value = uiState.price;
              if (uiState && uiState.notes && !notesInput.value) notesInput.value = uiState.notes;
            }
            if (payload.conversation !== undefined) {
              conversation = payload.conversation;
            }
            renderPhotos();
            renderStatusAndTelemetry();
            renderConversation();
          } catch (err) {
            console.error("SSE render error:", err);
          }
        });
      }

      renderPhotos();
      renderStatusAndTelemetry();
      connectStream();
    })();
  </script>
</body>
</html>`;
}
