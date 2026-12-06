const vscode = require("vscode");

const CSS = `
*{box-sizing:border-box}
body{margin:0;padding:10px 14px 18px;font-family:var(--vscode-font-family);font-size:var(--vscode-font-size);line-height:1.4;color:var(--vscode-foreground)}
p{margin:0}
.top{display:flex;align-items:center;justify-content:space-between;gap:8px;margin:0 0 8px}
.branch{font-weight:600;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.badge{display:inline-flex;align-items:center;gap:5px;font-size:11px;padding:1px 8px 1px 6px;border-radius:10px;color:var(--vscode-descriptionForeground);border:1px solid var(--vscode-widget-border,rgba(127,127,127,.3))}
.toolbar{display:flex;gap:2px;margin-top:6px}
.tool{width:auto;flex:1;min-height:26px;padding:3px 0;background:transparent;color:var(--vscode-icon-foreground,var(--vscode-foreground));border:1px solid transparent;border-radius:3px}
.tool:hover{background:var(--vscode-toolbar-hoverBackground,rgba(90,93,94,.31))}
.tool svg{width:16px;height:16px}
.status{display:flex;align-items:center;gap:6px;margin:0 0 6px;color:var(--vscode-descriptionForeground);flex-wrap:wrap}
.status b{color:var(--vscode-foreground);font-weight:600}
.dot{width:8px;height:8px;border-radius:50%;flex:none;background:var(--vscode-descriptionForeground)}
.dot.on{background:var(--team,var(--vscode-testing-iconPassed,#3fb950))}
.dot.off{background:var(--offline,var(--vscode-charts-blue,#3794ff))}
textarea{display:block;width:100%;min-height:54px;max-height:200px;resize:vertical;font:inherit;color:var(--vscode-input-foreground);background:var(--vscode-input-background);border:1px solid var(--vscode-input-border,transparent);border-radius:2px;padding:5px 7px}
textarea::placeholder{color:var(--vscode-input-placeholderForeground)}
textarea:focus,button:focus-visible,.item:focus-visible{outline:1px solid var(--vscode-focusBorder);outline-offset:-1px}
button{transition:background-color .12s ease,transform .08s ease,opacity .12s ease;display:flex;align-items:center;justify-content:center;gap:6px;width:100%;min-height:26px;padding:3px 10px;font:inherit;line-height:18px;border:1px solid var(--vscode-button-border,transparent);border-radius:2px;cursor:pointer;color:var(--accent-fg,var(--vscode-button-foreground));background:var(--accent,var(--vscode-button-background));white-space:nowrap;overflow:hidden;text-overflow:ellipsis}
button:hover{background:var(--accent-hover,var(--vscode-button-hoverBackground))}
button:active:not(:disabled){transform:scale(.97)}
@keyframes rise{from{opacity:0;transform:translateY(3px)}to{opacity:1;transform:none}}
@keyframes open{from{opacity:0;max-height:0}to{opacity:1;max-height:600px}}
@keyframes pulse{0%,100%{opacity:1}50%{opacity:.35}}
@keyframes pop{0%{transform:scale(.9);opacity:0}60%{transform:scale(1.04);opacity:1}100%{transform:scale(1)}}
.item{animation:rise .18s ease-out both}
.detail{animation:open .22s ease-out both;overflow:hidden}
.badge.on{border-color:color-mix(in srgb,var(--team,#3fb950) 55%,transparent)}
.badge.off{border-color:color-mix(in srgb,var(--offline,#3794ff) 55%,transparent)}
@keyframes tip{from{opacity:0;transform:translate(-50%,-2px)}to{opacity:1;transform:translate(-50%,0)}}
.tool{position:relative;overflow:visible}
.tool[data-tip]:hover::after,.tool[data-tip]:focus-visible::after{content:attr(data-tip);position:absolute;top:calc(100% + 5px);left:50%;transform:translateX(-50%);white-space:nowrap;font-size:11px;line-height:16px;padding:2px 7px;border-radius:3px;background:var(--vscode-editorHoverWidget-background,#252526);color:var(--vscode-editorHoverWidget-foreground,var(--vscode-foreground));border:1px solid var(--vscode-editorHoverWidget-border,#454545);box-shadow:0 2px 8px var(--vscode-widget-shadow,rgba(0,0,0,.35));z-index:20;pointer-events:none;animation:tip .12s ease-out both}
.tool[data-tip]:first-child:hover::after,.tool[data-tip]:first-child:focus-visible::after{left:0;transform:none;animation-name:tipl}
.tool[data-tip]:last-child:hover::after,.tool[data-tip]:last-child:focus-visible::after{left:auto;right:0;transform:none;animation-name:tipl}
@keyframes tipl{from{opacity:0}to{opacity:1}}
.flash{display:inline-flex;align-items:center;gap:5px;animation:pop .35s ease-out both}
.item .chev{transition:transform .15s ease;display:flex}
.item.open .chev{transform:rotate(90deg)}
@media (prefers-reduced-motion:reduce){*{animation:none!important;transition:none!important}}
button.secondary{color:var(--vscode-button-secondaryForeground);background:var(--vscode-button-secondaryBackground)}
button.secondary:hover{background:var(--vscode-button-secondaryHoverBackground)}
button:disabled{opacity:.5;cursor:default}
button svg{flex:none;width:16px;height:16px}
.primary{margin-top:8px}
.pair{display:grid;grid-template-columns:1fr 1fr;gap:6px;margin-top:6px}
.grid{display:grid;grid-template-columns:repeat(auto-fill,minmax(130px,1fr));gap:6px}
.hint{margin-top:5px;font-size:12px;color:var(--vscode-descriptionForeground)}
.banner{margin:0 0 10px;padding:8px 10px;border-radius:2px;border:1px solid var(--vscode-inputValidation-warningBorder,#b89500);background:var(--vscode-inputValidation-warningBackground,#352a05)}
.banner p{margin-bottom:6px}
h2{display:flex;align-items:center;justify-content:space-between;margin:18px 0 6px;font-size:11px;font-weight:700;letter-spacing:.04em;color:var(--vscode-sideBarSectionHeader-foreground,var(--vscode-foreground));opacity:.9}
h2 .count{font-weight:400;opacity:.8}
.list{margin:0 -6px}
.item{display:flex;align-items:center;gap:6px;padding:2px 6px;min-height:22px;border-radius:2px;cursor:pointer;user-select:none}
.item:hover{background:var(--vscode-list-hoverBackground)}
.item.open{background:var(--vscode-list-inactiveSelectionBackground)}
.item .t{flex:1 1 40%;min-width:48px;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.item .m{flex:none;font-size:12px;color:var(--vscode-descriptionForeground);font-family:var(--vscode-editor-font-family)}
.item svg{flex:none;width:16px;height:16px;opacity:.85}
.k{flex:none;width:14px;text-align:center;font-weight:700;font-size:11px}
.k.added{color:var(--vscode-gitDecoration-addedResourceForeground)}.k.changed{color:var(--vscode-gitDecoration-modifiedResourceForeground)}.k.removed{color:var(--vscode-gitDecoration-deletedResourceForeground)}
.detail{margin:2px 0 8px 22px;padding-left:8px;border-left:1px solid var(--vscode-tree-indentGuidesStroke,#585858)}
.detail .item{padding-left:4px}
.rowlink{flex:none;font-size:12px;color:var(--vscode-textLink-foreground);cursor:pointer;opacity:0;padding-left:6px}
.item:hover .rowlink,.item:focus-within .rowlink{opacity:1}
.rowlink:hover{text-decoration:underline}
.links{display:flex;flex-wrap:wrap;gap:4px 12px;margin:4px 0 2px 4px}
.links a{color:var(--vscode-textLink-foreground);cursor:pointer;text-decoration:none;font-size:12px}
.links a:hover{text-decoration:underline}
.head{color:var(--vscode-gitDecoration-addedResourceForeground)}
.label{flex:0 1 auto;min-width:0;max-width:38%;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;font-size:11px;line-height:16px;padding:0 6px;border-radius:8px;background:var(--vscode-badge-background);color:var(--vscode-badge-foreground)}
.muted{color:var(--vscode-descriptionForeground)}
.more{margin-top:4px}
.welcome p{margin-bottom:10px;color:var(--vscode-descriptionForeground)}
.welcome button{margin-top:6px}
`;

const ICONS = {
  save: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.2"><path d="M3 2.5h8l2.5 2.5v8.5H3z"/><path d="M5.5 2.5v3.5h4.5V2.5M5.5 13.5V9.5h5v4"/></svg>',
  up: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.3"><path d="M8 13V3M4 7l4-4 4 4"/></svg>',
  down: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.3"><path d="M8 3v10M4 9l4 4 4-4"/></svg>',
  commit: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.2"><circle cx="8" cy="8" r="2.5"/><path d="M8 1.5v4M8 10.5v4"/></svg>',
  head: '<svg viewBox="0 0 16 16"><circle cx="8" cy="8" r="4" fill="currentColor"/></svg>',
  merge: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.2"><circle cx="4.5" cy="3.5" r="1.5"/><circle cx="4.5" cy="12.5" r="1.5"/><circle cx="11.5" cy="8" r="1.5"/><path d="M4.5 5v6M4.5 5c0 3 3 3 5.5 3"/></svg>',
  chevron: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.3"><path d="M6 4l4 4-4 4"/></svg>',
  open: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.3"><path d="M4 6l4 4 4-4"/></svg>',
  undo: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.3"><path d="M5 4L2 7l3 3"/><path d="M2.5 7H10a3.5 3.5 0 010 7H7"/></svg>',
  branch: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.2"><circle cx="4.5" cy="3.5" r="1.5"/><circle cx="4.5" cy="12.5" r="1.5"/><circle cx="11.5" cy="5" r="1.5"/><path d="M4.5 5v6M11.5 6.5c0 3-7 2-7 4.5"/></svg>',
  graph: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.2"><circle cx="4" cy="4" r="1.5"/><circle cx="4" cy="12" r="1.5"/><circle cx="12" cy="8" r="1.5"/><path d="M4 5.5v5M5.3 4.8l5.4 2.4M5.3 11.2l5.4-2.4"/></svg>',
  invite: '<svg viewBox="0 0 16 16" fill="none" stroke="currentColor" stroke-width="1.2"><circle cx="6.5" cy="5" r="2.5"/><path d="M1.5 14c.5-3 2.5-4.5 5-4.5s4.5 1.5 5 4.5M13 4v4M11 6h4"/></svg>',
  more: '<svg viewBox="0 0 16 16" fill="currentColor"><circle cx="3.5" cy="8" r="1.2"/><circle cx="8" cy="8" r="1.2"/><circle cx="12.5" cy="8" r="1.2"/></svg>'
};

const JS = `
const vscode = acquireVsCodeApi();
const ICONS = ${JSON.stringify(ICONS)};
const ui = vscode.getState() || { open: null, changesOpen: false, shown: 25 };
const files = {};
let data = null, flash = null;
function keep() { vscode.setState(ui); }
function el(t, a, ...k) { const e = document.createElement(t); for (const [x, y] of Object.entries(a || {})) { if (y === undefined || y === null || y === false) continue; if (x === "on") for (const [ev, f] of Object.entries(y)) e.addEventListener(ev, f); else if (x === "text") e.textContent = y; else if (x === "html") e.innerHTML = y; else e.setAttribute(x, y === true ? "" : y); } for (const c of k.flat()) if (c != null && c !== false) e.append(c); return e; }
function send(m) { vscode.postMessage(m); }
function icon(n) { return el("span", { html: ICONS[n], "aria-hidden": "true", style: "display:flex" }); }
function btn(label, opts) { return el("button", { class: opts.cls || "", title: opts.title, disabled: opts.disabled, on: { click: opts.click } }, opts.icon ? icon(opts.icon) : null, el("span", { text: label })); }
function plural(n, w) { return n + " " + w + (n === 1 ? "" : "s"); }
function shortLabels(labels) { const out = []; for (const l of labels || []) { const x = l === "server/main" ? "team" : l.startsWith("proposed") ? "proposed" : l.startsWith("server/") ? null : l; if (x && !out.includes(x)) out.push(x); } return out.slice(0, 1); }
function kindLetter(k) { return { added: "A", changed: "M", removed: "D" }[k] || "?"; }
function row(content, opts) { return el("div", { class: "item" + (opts.open ? " open" : ""), tabindex: "0", role: "button", title: opts.title, "aria-expanded": opts.expanded, on: { click: opts.click, keydown: e => { if (e.key === "Enter" || e.key === " ") { e.preventDefault(); opts.click(); } } } }, ...content); }
let pressed = false, waiting = false;
document.addEventListener("pointerdown", () => { pressed = true; });
document.addEventListener("pointerup", () => { pressed = false; if (waiting) { waiting = false; setTimeout(render, 0); } });
function later() { if (pressed) waiting = true; else render(); }
window.addEventListener("message", ev => {
  const m = ev.data;
  if (m.type === "palette") { paint(m.palette); return; }
  if (m.type === "data") paint(m.palette);
  if (m.type === "data") { const same = data && JSON.stringify(data) === JSON.stringify(m); data = m; if (!same) later(); }
  if (m.type === "files") { files[m.id] = m.files; render(); }
  if (m.type === "flash") { flash = m.text; render(); setTimeout(() => { flash = null; render(); }, 1600); }
});
function paint(pal) {
  const r = document.documentElement.style;
  for (const k of ["accent", "accent-fg", "accent-hover", "team", "offline"]) {
    if (pal && pal[k]) r.setProperty("--" + k, pal[k]); else r.removeProperty("--" + k);
  }
}
function welcome(d) {
  const app = document.getElementById("app");
  if (d.missing) return app.replaceChildren(el("div", { class: "welcome" }, el("p", { text: "ehiko isn't installed yet." }), btn("Download ehiko", { click: () => send({ type: "run", command: "ehiko.download" }) }), btn("I already have it", { cls: "secondary", click: () => send({ type: "run", command: "ehiko.setPath" }) })));
  if (!d.folders) return app.replaceChildren(el("div", { class: "welcome" }, el("p", { text: "Open a folder to start or join an ehiko project." }), btn("Open folder", { click: () => send({ type: "run", command: "vscode.openFolder" }) }), btn("Join a team", { cls: "secondary", click: () => send({ type: "run", command: "ehiko.joinTeam" }) })));
  app.replaceChildren(el("div", { class: "welcome" },
    el("p", { text: "Not an ehiko project yet." }),
    btn("Start a project here", { click: () => send({ type: "run", command: "ehiko.startHere" }) }),
    btn("Join a team", { cls: "secondary", click: () => send({ type: "run", command: "ehiko.joinTeam" }) }),
    btn("Try a practice project", { cls: "secondary", click: () => send({ type: "run", command: "ehiko.practice" }) }),
    btn("Take the tour", { cls: "secondary", click: () => send({ type: "run", command: "ehiko.tour" }) })));
}
function tool(name, label, command) {
  return el("button", { class: "tool", "data-tip": label, "aria-label": label, disabled: !!flash, on: { click: () => send({ type: "run", command }) } }, icon(name));
}
function render() {
  const d = data;
  if (!d) return;
  if (!d.state) return welcome(d);
  const s = d.state, t = s.team;
  const unsaved = (d.unsaved || []).filter(u => !s.changes.some(c => c.path === u));
  const n = s.changes.length + unsaved.length;
  const app = document.getElementById("app");
  const kids = [];
  kids.push(el("div", { class: "top" }, el("b", { class: "branch", text: s.branch }), el("span", { class: "badge" + (t ? (t.online ? " on" : " off") : ""), title: t ? (t.online ? "Team · host online" : "Team · host offline") : "Only on this computer" }, el("span", { class: "dot " + (t ? (t.online ? "on" : "off") : "") }), el("span", { text: t ? "team" : "local" }))));
  if (s.conflicts.length) kids.push(el("div", { class: "banner" }, btn("Resolve " + plural(s.conflicts.length, "overlapping file"), { click: () => send({ type: "run", command: "workbench.view.scm" }) })));
  const box = el("textarea", { id: "msg", placeholder: "What did you change?", "aria-label": "What did you change" });
  box.value = d.msg || "";
  box.addEventListener("input", () => send({ type: "msg", text: box.value }));
  box.addEventListener("keydown", e => { if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) { e.preventDefault(); send({ type: "save", text: box.value }); } });
  kids.push(box);
  kids.push(el("div", { class: "primary" }, flash ? el("button", { disabled: true, style: "opacity:1" }, el("span", { class: "flash", text: "✓ " + flash })) : btn(t ? "Save and share" : "Save", { icon: "save", disabled: !n && !s.merging, title: "Ctrl+Enter", click: () => send({ type: "save", text: box.value }) })));
  const bar = el("div", { class: "toolbar", role: "toolbar" });
  if (t) {
    bar.append(tool("up", t.shared ? "Share · nothing new to share" : "Share for review", "ehiko.share"));
    bar.append(tool("down", "Get the team's latest", "ehiko.sync"));
  }
  bar.append(tool("undo", "Undo", "ehiko.undo"), tool("branch", "Switch or start an idea", "ehiko.idea"), tool("graph", "History graph", "ehiko.graph"));
  if (!t) bar.append(tool("invite", "Invite teammates", "ehiko.invite"));
  bar.append(tool("more", "More", "ehiko.moreActions"));
  kids.push(bar);
  if (n) {
    kids.push(el("h2", {}, el("span", { text: "Changes" }), el("span", { class: "count", text: String(n) })));
    const list = el("div", { class: "list" });
    for (const u of unsaved) list.append(row([el("span", { class: "k changed", text: "●" }), el("span", { class: "t", text: u })], { title: u + " · unsaved tab", click: () => send({ type: "change", change: { path: u, kind: "changed" } }) }));
    for (const c of s.changes.slice(0, ui.changesOpen ? 500 : 8)) list.append(row([el("span", { class: "k " + c.kind, text: kindLetter(c.kind) }), el("span", { class: "t", text: c.path })], { title: c.path, click: () => send({ type: "change", change: c }) }));
    kids.push(list);
    if (s.changes.length > 8) kids.push(el("div", { class: "links" }, el("a", { text: ui.changesOpen ? "Fewer" : "All " + s.changes.length, on: { click: () => { ui.changesOpen = !ui.changesOpen; keep(); render(); } } })));
  }
  const h = d.history || [];
  kids.push(el("h2", {}, el("span", { text: "History" })));
  if (!h.length) kids.push(el("p", { class: "muted", text: "No saves yet" }));
  const list = el("div", { class: "list" });
  for (const v of h.slice(0, ui.shown)) {
    const isOpen = ui.open === v.id;
    list.append(row([el("span", { class: "chev", html: ICONS.chevron, "aria-hidden": "true" }), el("span", { class: "t", text: v.title || "(no title)" }), v.head ? el("span", { class: "label", text: "now" }) : null, el("span", { class: "m", text: v.short.slice(0, 7) })], {
      open: isOpen, expanded: String(isOpen), title: (v.title || "") + (v.description ? "\\n\\n" + v.description : ""),
      click: () => { ui.open = isOpen ? null : v.id; keep(); if (!isOpen && !files[v.id]) send({ type: "files", id: v.id, parent: v.parents[0] || null }); render(); }
    }));
    if (isOpen) {
      const det = el("div", { class: "detail" });
      const fs = files[v.id];
      if (!fs) det.append(el("p", { class: "muted", text: "…" }));
      else for (const f of fs) det.append(row([el("span", { class: "k " + f.kind, text: kindLetter(f.kind) }), el("span", { class: "t", text: f.path }), el("a", { class: "rowlink", title: "Restore " + f.path, text: "Restore", on: { click: e => { e.stopPropagation(); send({ type: "version", action: "ehiko.restoreVersion", v, paths: [f.path] }); } } })], { title: f.path, click: () => send({ type: "diff", from: v.parents[0] || null, to: v.id, path: f.path, kind: f.kind }) }));
      det.append(el("div", { class: "links" },
        v.head ? null : el("a", { text: "Go back to this", on: { click: () => send({ type: "version", action: "ehiko.restoreVersion", v }) } }),
        el("a", { text: "Compare", on: { click: () => send({ type: "version", action: "ehiko.compareVersion", v }) } }),
        el("a", { text: "Take back", on: { click: () => send({ type: "version", action: "ehiko.reverseVersion", v }) } })));
      list.append(det);
    }
  }
  kids.push(list);
  if (h.length > ui.shown) kids.push(el("div", { class: "links" }, el("a", { text: "More", on: { click: () => { ui.shown += 25; keep(); render(); } } })));
  const focused = document.activeElement && document.activeElement.id === "msg";
  const caret = focused ? [document.activeElement.selectionStart, document.activeElement.selectionEnd] : null;
  app.replaceChildren(...kids);
  if (focused) { const b = document.getElementById("msg"); b.focus(); b.setSelectionRange(caret[0], caret[1]); }
}
send({ type: "ready" });
`;

function nonce() {
  return [...Array(32)].map(() => Math.random().toString(36)[2]).join("");
}

function html() {
  const n = nonce();
  return `<!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'nonce-${n}'; script-src 'nonce-${n}';"><meta name="viewport" content="width=device-width,initial-scale=1"><style nonce="${n}">${CSS}</style></head><body><main id="app" aria-live="polite"></main><script nonce="${n}">${JS}</script></body></html>`;
}

class WorkView {
  constructor(deps) {
    this.deps = deps;
    this.view = null;
  }

  resolveWebviewView(view) {
    this.view = view;
    view.webview.options = { enableScripts: true };
    view.webview.html = html();
    view.webview.onDidReceiveMessage(m => this.onMessage(m));
    view.onDidChangeVisibility(() => { if (view.visible) this.refresh(); });
  }

  async refresh() {
    if (!this.view) return;
    const d = this.deps;
    const p = d.pick();
    const base = { type: "data", missing: d.missing(), folders: (vscode.workspace.workspaceFolders || []).length, palette: d.palette ? d.palette() : null };
    if (!p || !p.state) {
      this.view.webview.postMessage(base);
      return;
    }
    const history = (await d.json(p.root, ["api", "history", "60"])) || [];
    this.view.webview.postMessage({ ...base, state: p.state, history, msg: p.scm.inputBox.value, unsaved: d.unsaved ? d.unsaved(p) : [] });
  }

  async onMessage(m) {
    const d = this.deps;
    const p = d.pick();
    if (m.type === "ready") return this.refresh();
    if (m.type === "run") return vscode.commands.executeCommand(m.command, p || undefined);
    if (!p) return;
    if (m.type === "msg") p.scm.inputBox.value = m.text;
    if (m.type === "save") {
      p.scm.inputBox.value = m.text || "";
      const before = p.state && p.state.head;
      await vscode.commands.executeCommand("ehiko.save", p);
      if (p.state && p.state.head && p.state.head !== before) this.view.webview.postMessage({ type: "flash", text: p.state.team ? "Saved and shared" : "Saved" });
      return;
    }
    if (m.type === "change") return vscode.commands.executeCommand("ehiko.openChange", { project: p, change: m.change });
    if (m.type === "diff") return d.openVersionDiff(p, m.from, m.to, m.path, m.kind);
    if (m.type === "version") return vscode.commands.executeCommand(m.action, { project: p, version: m.v, paths: m.paths });
    if (m.type === "files") {
      const files = (await d.json(p.root, ["api", "changes", m.parent || "-", m.id])) || [];
      this.view.webview.postMessage({ type: "files", id: m.id, files });
    }
  }
}

module.exports = { WorkView, _test: { html, CSS, JS, ICONS } };
