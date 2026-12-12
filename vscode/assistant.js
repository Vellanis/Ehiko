const vscode = require("vscode");
const fs = require("fs");
const path = require("path");
const { CSS: BASE_CSS } = require("./work")._test;

const CSS = BASE_CSS + `
.lead{display:flex;align-items:center;gap:6px;margin:0 0 4px;flex-wrap:wrap}
.lead .muted{font-size:12px}
select{font:inherit;color:var(--vscode-dropdown-foreground);background:var(--vscode-dropdown-background);border:1px solid var(--vscode-dropdown-border,transparent);border-radius:2px;padding:2px 4px;max-width:100%}
input[type=text]{width:100%;font:inherit;color:var(--vscode-input-foreground);background:var(--vscode-input-background);border:1px solid var(--vscode-input-border,transparent);border-radius:2px;padding:4px 7px}
input[type=text]:focus,select:focus{outline:1px solid var(--vscode-focusBorder);outline-offset:-1px}
.stack{display:grid;gap:6px}
.chips{display:flex;flex-wrap:wrap;gap:6px}
.chip{display:inline-flex;align-items:center;gap:5px;font-size:12px;padding:2px 9px 2px 6px;border-radius:11px;border:1px solid var(--vscode-input-border,rgba(127,127,127,.35));cursor:pointer;user-select:none;transition:background-color .12s ease,border-color .12s ease}
.chip input{margin:0;accent-color:var(--vscode-button-background)}
.chip.on{background:var(--vscode-button-secondaryBackground);border-color:var(--vscode-focusBorder)}
.chip.off{opacity:.5;cursor:default}
.card{animation:rise .2s ease-out both;margin-top:10px;padding:8px 10px;border-radius:2px;background:var(--vscode-textBlockQuote-background,rgba(127,127,127,.1));border-left:2px solid var(--vscode-textLink-foreground)}
.card.err{border-left-color:var(--vscode-errorForeground)}
.card h3{margin:0 0 4px;font-size:12px;font-weight:600}
.card pre{margin:0;white-space:pre-wrap;word-break:break-word;font-family:var(--vscode-font-family);font-size:var(--vscode-font-size)}
.card .links{margin:6px 0 0}
.think{display:flex;align-items:center;gap:8px;margin-top:10px;color:var(--vscode-descriptionForeground)}
.spin{width:12px;height:12px;border:2px solid var(--vscode-descriptionForeground);border-top-color:transparent;border-radius:50%;animation:s 1s linear infinite}
@keyframes s{to{transform:rotate(360deg)}}
@media (prefers-reduced-motion:reduce){.spin{animation:none}}
.sub{font-size:12px;color:var(--vscode-descriptionForeground);margin:2px 0 6px}
code{font-family:var(--vscode-editor-font-family);font-size:12px;padding:0 3px;border-radius:2px;background:var(--vscode-textCodeBlock-background,rgba(127,127,127,.15))}
`;

const JS = `
const vscode = acquireVsCodeApi();
let checking = false, d = null, busy = null, result = null, draft = vscode.getState() || { comment: "", n: null, q: "" };
function keep() { vscode.setState(draft); }
function el(t, a, ...k) { const e = document.createElement(t); for (const [x, y] of Object.entries(a || {})) { if (y === undefined || y === null || y === false) continue; if (x === "on") for (const [ev, f] of Object.entries(y)) e.addEventListener(ev, f); else if (x === "text") e.textContent = y; else if (x === "value") e.value = y; else e.setAttribute(x, y === true ? "" : y); } for (const c of k.flat()) if (c != null && c !== false) e.append(c); return e; }
function send(m) { vscode.postMessage(m); }
function btn(label, opts) { return el("button", { class: opts.cls || "", title: opts.title, disabled: opts.disabled || !!busy, on: { click: opts.click } }, el("span", { text: label })); }
const AREA = { prompt: "ask", file: "file", title: "changes", explain: "changes", check: "changes", resolve: "conflicts", summarize: "reviews", paraphrase: "reviews", review: "reviews", catchup: "catchup", ask: "ask", do: "agent", swarm: "agent" };
let where = null;
function task(kind, extra, label) { busy = label; where = AREA[kind]; result = null; render(); send({ type: "task", kind, ...(extra || {}) }); }
function slot(area) { return where === area ? card() : null; }
let pressed = false, waiting = false;
document.addEventListener("pointerdown", () => { pressed = true; });
document.addEventListener("pointerup", () => { pressed = false; if (waiting) { waiting = false; setTimeout(render, 0); } });
function later() { if (pressed) waiting = true; else render(); }
function paint(pal) {
  const r = document.documentElement.style;
  for (const k of ["accent", "accent-fg", "accent-hover", "team", "offline"]) {
    if (pal && pal[k]) r.setProperty("--" + k, pal[k]); else r.removeProperty("--" + k);
  }
}
window.addEventListener("message", ev => {
  const m = ev.data;
  if (m.type === "palette") { paint(m.palette); return; }
  if (m.type === "data") paint(m.palette);
  if (m.type === "data") { const was = checking; checking = false; const same = d && JSON.stringify(d) === JSON.stringify(m); d = m; if (!same || was) later(); }
  if (m.type === "result") { busy = null; result = m; where = AREA[m.kind] || where; if (m.kind === "paraphrase" && !m.error) { draft.comment = m.text; keep(); } render(); }
});
function card() {
  if (busy) return el("div", { class: "think", "aria-live": "polite" }, el("span", { class: "spin", "aria-hidden": "true" }), el("span", { text: busy + "…" }));
  if (!result) return null;
  if (result.error) return el("div", { class: "card err", role: "status" }, el("h3", { text: result.title || "That didn't work" }), el("pre", { text: result.error }));
  if (result.kind === "paraphrase") return el("div", { class: "card", role: "status" }, el("h3", { text: "Rewritten · edit it above, then post" }));
  const idea = result.idea;
  return el("div", { class: "card", role: "status" }, el("h3", { text: result.title }), el("pre", { text: result.text }),
    el("div", { class: "links" }, el("a", { text: "Copy", on: { click: () => send({ type: "copy", text: result.text }) } }), result.kind === "title" ? el("a", { text: "Go to Your work", on: { click: () => send({ type: "run", command: "ehiko.work.focus" }) } }) : null,
      idea ? el("a", { text: "See the change", on: { click: () => send({ type: "idea", how: "compare", name: idea }) } }) : null,
      idea ? el("a", { text: "Switch to it", on: { click: () => send({ type: "idea", how: "switch", name: idea }) } }) : null,
      idea ? el("a", { text: "Take it", on: { click: () => send({ type: "idea", how: "combine", name: idea }) } }) : null));
}
function render() {
  const app = document.getElementById("app");
  if (!d) { app.replaceChildren(el("div", { class: "think" }, el("span", { class: "spin", "aria-hidden": "true" }), el("span", { text: "Loading…" }))); return; }
  const st = d.status || {};
  const kids = [];
  if (!d.state) { app.replaceChildren(el("p", { class: "muted", text: "Open an ehiko project first." })); return; }
  if (!st.running) {
    const old = !!st.old;
    app.replaceChildren(el("div", { class: "welcome" },
      checking ? el("div", { class: "think" }, el("span", { class: "spin", "aria-hidden": "true" }), el("span", { text: "Checking…" })) : null,
      st.error && !checking ? el("div", { class: "card err", role: "status" }, el("h3", { text: old ? "Update ehiko" : "Couldn't reach your model" }), el("pre", { text: old ? st.error : st.error + "\\n\\nIf Ollama is installed, start it (open the Ollama app, or run  ollama serve) and check again. LM Studio, llama.cpp and vLLM work too: add them below." })) : null,
      old ? null : el("p", { text: "Local AI on your own computer. Your code stays with you." }),
      old ? null : el("p", {}, "Get Ollama at ollama.com, then run ", el("code", { text: "ollama pull " + (st.model || "llama3.2") })),
      old ? null : btn("Add a model server…", { cls: "secondary", title: "LM Studio, llama.cpp, vLLM, another Ollama, or a teammate's shared model", click: () => send({ type: "addServer" }) }),
      old ? btn("Download the latest ehiko", { click: () => send({ type: "run", command: "ehiko.download" }) }) : null,
      old ? btn("Build it from source", { cls: "secondary", click: () => send({ type: "run", command: "ehiko.installFromSource" }) }) : null,
      old ? btn("Choose which ehiko to use…", { cls: "secondary", click: () => send({ type: "run", command: "ehiko.setPath" }) }) : null,
      btn("Check again", { cls: old ? "secondary" : "", disabled: checking, click: () => { checking = true; render(); send({ type: "status" }); } }),
      btn("Copy the command", { cls: "secondary", click: () => send({ type: "copy", text: "ollama pull " + (st.model || "llama3.2") }) })));
    return;
  }
  const ai = d.ai || {};
  const pick = el("select", { "aria-label": "Model", on: { change: e => send({ type: "model", name: e.target.value }) } });
  const named = (ai.models || []);
  const names = st.models.length ? st.models : [st.model];
  const usingNamed = named.some(m => m.name === ai.current);
  for (const m of names) pick.append(el("option", { value: m, text: m, selected: !usingNamed && (m === st.model || m.split(":")[0] === st.model) }));
  for (const m of named) pick.append(el("option", { value: m.name, text: m.label, selected: m.name === ai.current }));
  pick.append(el("option", { value: "__add", text: "Add a model server…" }));
  pick.append(el("option", { value: "__pull", text: "Download another…" }));
  pick.addEventListener("change", e => { const v = e.target.value; if (v === "__pull" || v === "__add") { e.stopImmediatePropagation(); send({ type: v === "__pull" ? "pull" : "addServer" }); render(); } }, true);
  kids.push(el("div", { class: "lead" }, el("span", { class: "dot on" }), el("span", { class: "muted", text: "Model" }), pick));
  if (ai.team_model) kids.push(el("p", { class: "sub", text: "Your team agreed on " + ai.team_model + (ai.current_model === ai.team_model ? " (in use)" : "") }));
  if (!st.installed) kids.push(el("div", { class: "banner" }, el("p", {}, el("code", { text: st.model }), " isn't downloaded yet"), btn("Download " + st.model, { click: () => send({ type: "pull", name: st.model }) })));
  const s = d.state, t = s.team, n = s.changes.length + (d.unsaved || 0);
  if (d.file) {
    kids.push(el("h2", {}, el("span", { text: "Open file" })));
    kids.push(el("p", { class: "sub", text: d.file }));
    kids.push(btn("Explain this file", { cls: "secondary", title: "What " + d.file + " is for and its main parts", click: () => task("file", { file: d.file }, "Reading " + d.file.split("/").pop()) }));
    kids.push(slot("file"));
  }
  kids.push(el("h2", {}, el("span", { text: "Your changes" }), el("span", { class: "count", text: n ? String(n) : "" })));
  if (!n) kids.push(el("p", { class: "sub", text: "No changes yet" }));
  kids.push(el("div", { class: "stack" },
    btn("Write my save message", { disabled: !n, title: "Reads your changes and fills in the box in Your work", click: () => task("title", null, "Writing a save message") }),
    el("div", { class: "pair", style: "margin-top:0" },
      btn("Explain them", { cls: "secondary", disabled: !n, title: "What you changed, in plain words", click: () => task("explain", null, "Reading your changes") }),
      btn("Check for mistakes", { cls: "secondary", disabled: !n, title: "Likely bugs, typos, leftover debugging, passwords or keys", click: () => task("check", null, "Checking your changes") }))));
  kids.push(slot("changes"));
  if (s.conflicts.length) {
    kids.push(el("h2", {}, el("span", { text: "Overlapping changes" }), el("span", { class: "count", text: String(s.conflicts.length) })));
    const box = el("div", { class: "stack" });
    for (const f of s.conflicts.slice(0, 6)) box.append(btn("Suggest a fix for " + f.split("/").pop(), { cls: "secondary", title: f, click: () => task("resolve", { file: f }, "Working out how to combine " + f.split("/").pop()) }));
    kids.push(box);
    kids.push(slot("conflicts"));
  }
  if (t) {
    const props = t.proposals || [];
    kids.push(el("h2", {}, el("span", { text: "Reviews" }), el("span", { class: "count", text: props.length ? String(props.length) : "" })));
    if (props.length) {
      if (draft.n === null || !props.some(p => p.n === draft.n)) draft.n = props[0].n;
      const sel = el("select", { "aria-label": "Proposal", style: "width:100%", on: { change: e => { draft.n = Number(e.target.value); keep(); } } });
      for (const p of props) sel.append(el("option", { value: String(p.n), text: "#" + p.n + " " + p.title, selected: p.n === draft.n }));
      const area = el("textarea", { placeholder: "Write a comment…", "aria-label": "Comment", value: draft.comment, on: { input: e => { draft.comment = e.target.value; keep(); } } });
      kids.push(el("div", { class: "stack" }, sel,
        el("div", { class: "pair", style: "margin-top:0" },
          btn("Summarize it for me", { cls: "secondary", title: "What the proposal does and what's worth checking", click: () => task("summarize", { n: draft.n }, "Reading the proposal") }),
          btn("Review with several models", { cls: "secondary", title: "Each of your models reviews it and says whether it would approve", click: () => task("review", { n: draft.n }, "Models are reviewing") })),
        area,
        el("div", { class: "pair", style: "margin-top:0" },
          btn("Rewrite", { cls: "secondary", title: "Rewrite it in a neutral style so your writing doesn't give you away", disabled: !draft.comment.trim(), click: () => task("paraphrase", { text: draft.comment }, "Rewriting your comment") }),
          btn("Post", { disabled: !draft.comment.trim(), title: "Posted without your name", click: () => { send({ type: "comment", n: draft.n, text: draft.comment }); draft.comment = ""; keep(); render(); } }))));
      kids.push(slot("reviews"));
    } else kids.push(el("p", { class: "sub", text: "Nothing to review" }));
  }
  kids.push(el("h2", {}, el("span", { text: "Catch up" })));
  kids.push(btn("What changed lately?", { cls: "secondary", title: "A short summary of the latest saved versions", click: () => task("catchup", null, "Reading the history") }));
  kids.push(slot("catchup"));
  const perm = ai.permissions || { read: false, edit: false, propose: false, run: [] };
  kids.push(el("h2", {}, el("span", { text: "Let it work" })));
  kids.push(el("p", { class: "sub", text: "What the assistant may do in this project" }));
  const pchip = (label, key, title) => el("label", { class: "chip" + (perm[key] ? " on" : ""), title }, el("input", { type: "checkbox", checked: !!perm[key], disabled: !!busy, on: { change: e => send({ type: "perm", what: key, on: e.target.checked }) } }), el("span", { text: label }));
  const runs = perm.run || [];
  kids.push(el("div", { class: "chips" },
    pchip("Read files", "read", "It picks the files it needs by itself"),
    pchip("Edit in a new idea", "edit", "Changes land in a separate idea you can look at, switch to or take"),
    pchip("Propose to the team", "propose", "It sends its idea for review, anonymously"),
    ...runs.map(c => el("label", { class: "chip on", title: "Click to take back" }, el("input", { type: "checkbox", checked: true, disabled: !!busy, on: { change: () => send({ type: "perm", what: "run", cmd: c, on: false }) } }), el("span", { text: "Run: " + c }))),
    el("a", { text: "Allow a command…", on: { click: () => send({ type: "allowRun" }) } })));
  const goTask = kind => { if (draft.t && draft.t.trim()) task(kind, { q: draft.t }, kind === "swarm" ? "A swarm is working" : "Working on it"); };
  const tq = el("textarea", { placeholder: perm.edit ? "Give it a task, like: add a test for the login form" : "Allow it to edit first, then give it a task", "aria-label": "Task", value: draft.t || "", on: { input: e => { draft.t = e.target.value; keep(); }, keydown: e => { if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) { e.preventDefault(); goTask("do"); } } } });
  kids.push(el("div", { class: "stack" }, tq,
    el("div", { class: "pair", style: "margin-top:0" },
      btn("Do it", { disabled: !(draft.t || "").trim() || !perm.read, title: "Ctrl+Enter", click: () => goTask("do") }),
      btn("Use a swarm", { cls: "secondary", disabled: !(draft.t || "").trim() || !perm.edit, title: "Several helpers split the task, work at once, and a checker combines their work", click: () => goTask("swarm") }))));
  kids.push(slot("agent"));
  kids.push(el("h2", {}, el("span", { text: "Ask the model" })));
  const run = () => { if (draft.q.trim()) task("prompt", { q: draft.q, withFile: !!(draft.withFile && d.file), file: d.file, withChanges: !!(draft.withChanges && n) }, "Thinking"); };
  const q = el("textarea", { placeholder: "Ask anything, like: write tests for this", "aria-label": "Prompt", value: draft.q, on: { input: e => { draft.q = e.target.value; keep(); }, keydown: e => { if (e.key === "Enter" && (e.ctrlKey || e.metaKey)) { e.preventDefault(); run(); } } } });
  const chip = (label, key, on, enabled) => el("label", { class: "chip" + (on ? " on" : "") + (enabled ? "" : " off") }, el("input", { type: "checkbox", checked: on && enabled, disabled: !enabled, on: { change: e => { draft[key] = e.target.checked; keep(); render(); } } }), el("span", { text: label }));
  kids.push(el("div", { class: "stack" }, q,
    el("div", { class: "chips" }, chip(d.file ? "Include " + d.file.split("/").pop() : "Include open file", "withFile", !!draft.withFile, !!d.file), chip("Include my changes", "withChanges", !!draft.withChanges, n > 0)),
    btn("Run", { disabled: !draft.q.trim(), title: "Ctrl+Enter", click: run })));
  kids.push(slot("ask"));
  const f = document.activeElement, id = f && f.getAttribute("aria-label"), pos = f && "selectionStart" in f ? [f.selectionStart, f.selectionEnd] : null;
  app.replaceChildren(...kids.filter(Boolean));
  const shown = app.querySelector(".card,.think");
  if (shown && (busy || result)) shown.scrollIntoView({ block: "nearest", behavior: "smooth" });
  if (id) { const again = app.querySelector('[aria-label="' + id + '"]'); if (again) { again.focus(); if (pos && again.setSelectionRange) again.setSelectionRange(pos[0], pos[1]); } }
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

const TITLES = { prompt: "Answer", file: "About this file", explain: "Your changes, explained", check: "Before you save", summarize: "Proposal summary", catchup: "Lately", ask: "Answer", title: "Save message filled in" };

class AssistView {
  constructor(deps) {
    this.deps = deps;
    this.view = null;
    this.status = null;
    this.checked = 0;
  }

  resolveWebviewView(view) {
    this.view = view;
    view.webview.options = { enableScripts: true };
    view.webview.html = html();
    view.webview.onDidReceiveMessage(m => this.onMessage(m).catch(e => this.post({ type: "result", kind: m.kind, error: String(e && e.message ? e.message : e) })));
    view.onDidChangeVisibility(() => { if (view.visible) this.refresh(); });
  }

  post(m) {
    if (this.view) this.view.webview.postMessage(m);
  }

  async loadStatus(force) {
    if (!force && this.status && Date.now() - this.checked < 30000) return this.status;
    const p = this.deps.pick();
    const [r, a] = await Promise.all([this.deps.run(p ? p.root : process.cwd(), ["assist", "status"]), this.deps.run(p ? p.root : process.cwd(), ["ai", "--json"])]);
    try { this.ai = JSON.parse((a.stdout || "").trim()); } catch (e) { this.ai = null; }
    let st = null;
    try { st = JSON.parse((r.stdout || "").trim()); } catch (e) { st = null; }
    if (!st) {
      const out = (r.out || "").trim();
      const old = /unknown assist subcommand|isn't an ehiko command|unknown command/i.test(out);
      let error = out.replace(/^ehiko:\s*/, "").split("\n")[0] || "ehiko didn't answer";
      if (old) {
        const found = await this.deps.whichEhiko();
        error = `VS Code is using an older ehiko:\n${found[0] || "(not found on PATH)"}` + (found.length > 1 ? `\n\nOther copies on this computer:\n${found.slice(1).join("\n")}` : "") + "\n\nDownload the latest below, or build it from source.";
      }
      st = { running: false, model: "llama3.2", models: [], error, old };
    }
    this.status = st;
    this.checked = Date.now();
    return this.status;
  }

  async refresh(force) {
    if (!this.view || !this.view.visible) return;
    const d = this.deps;
    const p = d.pick();
    const status = (await this.loadStatus(force)) || { running: false, model: "llama3.2", models: [] };
    const ed = vscode.window.activeTextEditor;
    let file = null;
    if (p && ed && ed.document.uri.scheme === "file") {
      const r = path.relative(p.root, ed.document.uri.fsPath);
      if (r && !r.startsWith("..") && !path.isAbsolute(r) && !r.split(path.sep).includes(".ehiko")) file = r.split(path.sep).join("/");
    }
    this.post({ type: "data", palette: d.palette ? d.palette() : null, status, ai: this.ai || null, state: p && p.state ? p.state : null, unsaved: p && d.unsaved ? d.unsaved(p) : 0, file });
  }

  async onMessage(m) {
    const d = this.deps;
    const p = d.pick();
    if (m.type === "ready") return this.refresh();
    if (m.type === "status") return this.refresh(true);
    if (m.type === "copy") {
      await vscode.env.clipboard.writeText(m.text || "");
      return vscode.window.setStatusBarMessage("$(check) ehiko: copied", 3000);
    }
    if (m.type === "run") return vscode.commands.executeCommand(m.command);
    if (!p) return;
    if (m.type === "pull") {
      let name = m.name;
      if (!name) {
        const pickd = await vscode.window.showQuickPick([
          { label: "llama3.2", description: "3B · fast, good all-round" },
          { label: "qwen2.5-coder:7b", description: "7B · strong with code" },
          { label: "gemma2:2b", description: "2B · smallest, quick" },
          { label: "mistral", description: "7B · good writer" },
          { label: "$(edit) Another model…", other: true }
        ], { placeHolder: "Download which model? (from ollama.com/library)" });
        if (!pickd) return this.refresh(true);
        name = pickd.other ? await vscode.window.showInputBox({ prompt: "Model name from ollama.com/library", placeHolder: "phi3:mini" }) : pickd.label;
        if (!name) return this.refresh(true);
      }
      const r = await vscode.window.withProgress({ location: vscode.ProgressLocation.Notification, title: `Downloading ${name}… (this can take a few minutes)` }, () => d.run(p.root, ["assist", "pull", name], d.ollamaEnv()));
      if (!r.ok) vscode.window.showErrorMessage((r.out || "").replace(/^ehiko:\s*/, "").split("\n")[0]);
      else vscode.window.setStatusBarMessage(`$(check) ehiko: ${name} is ready`, 5000);
      return this.refresh(true);
    }
    if (m.type === "model") {
      await d.run(p.root, ["ai", "use", m.name]);
      return this.refresh(true);
    }
    if (m.type === "addServer") {
      const url = await vscode.window.showInputBox({ prompt: "Where the model server runs, or a teammate's share code", placeHolder: "http://127.0.0.1:1234  (LM Studio)   ·   http://127.0.0.1:8080  (llama.cpp)   ·   192.168.1.20:7290/KEY" });
      if (!url) return this.refresh(true);
      const name = await vscode.window.showInputBox({ prompt: "A short name for it", value: /\/[0-9a-f]{64}$/i.test(url.trim()) ? "team" : /:1234/.test(url) ? "lmstudio" : /:8080/.test(url) ? "llamacpp" : "server" });
      if (!name) return this.refresh(true);
      let r = await d.run(p.root, ["ai", "add", name.trim().replace(/\s+/g, "-"), url.trim()]);
      if (!r.ok && /another computer/.test(r.out || "")) {
        const go = await vscode.window.showWarningMessage("That model runs on another computer, which would receive your code unencrypted. Use it anyway?", { modal: true }, "Use it");
        if (go) r = await d.run(p.root, ["ai", "add", name.trim().replace(/\s+/g, "-"), url.trim(), "--remote"]);
      }
      if (!r.ok) vscode.window.showErrorMessage((r.out || "").replace(/^ehiko:\s*/, "").split("\n")[0]);
      else {
        await d.run(p.root, ["ai", "use", name.trim().replace(/\s+/g, "-")]);
        vscode.window.setStatusBarMessage(`$(check) ehiko: added ${name}`, 4000);
      }
      return this.refresh(true);
    }
    if (m.type === "perm") {
      const r = await d.run(p.root, ["ai", m.on ? "allow" : "deny", m.what, ...(m.cmd ? [m.cmd] : [])]);
      if (!r.ok) vscode.window.showErrorMessage((r.out || "").replace(/^ehiko:\s*/, "").split("\n")[0]);
      return this.refresh(true);
    }
    if (m.type === "allowRun") {
      const cmd = await vscode.window.showInputBox({ prompt: "A command the assistant may run to check its work. It runs on a copy of your files.", placeHolder: "cargo test   ·   npm test   ·   pytest" });
      if (!cmd) return;
      const r = await d.run(p.root, ["ai", "allow", "run", cmd.trim()]);
      if (!r.ok) vscode.window.showErrorMessage((r.out || "").replace(/^ehiko:\s*/, "").split("\n")[0]);
      return this.refresh(true);
    }
    if (m.type === "idea") {
      if (m.how === "compare") {
        const r = await d.run(p.root, ["compare", "@", m.name]);
        const doc = await vscode.workspace.openTextDocument({ content: r.stdout || r.out || "", language: "diff" });
        return vscode.window.showTextDocument(doc, { preview: true });
      }
      await d.act(p, [m.how, m.name], m.how === "switch" ? "Switching" : "Combining");
      return this.refresh(true);
    }
    if (m.type === "comment") {
      await d.act(p, ["comment", String(m.n), m.text], "Commenting");
      return;
    }
    if (m.type !== "task") return;
    if (["title", "explain", "check"].includes(m.kind) && d.saveEditors) {
      await d.saveEditors(p);
      await p.refresh();
    }
    const fail = r => this.post({ type: "result", kind: m.kind, error: (r.out || "").replace(/^ehiko:\s*/, "").trim().split("\n")[0] || "the assistant didn't answer" });
    if (m.kind === "title") {
      const r = await d.run(p.root, ["assist", "title", "--json"]);
      if (!r.ok) return fail(r);
      let j = null;
      try { j = JSON.parse(r.stdout); } catch (e) { return fail({ out: "the model's answer couldn't be read" }); }
      p.scm.inputBox.value = j.title;
      if (d.workView) d.workView.refresh();
      return this.post({ type: "result", kind: "title", title: TITLES.title, text: j.title + (j.description ? "\n\n" + j.description : "") });
    }
    if (m.kind === "summarize") {
      const t = p.state && p.state.team;
      const x = t && t.proposals.find(q => q.n === m.n);
      if (!x) return fail({ out: "that proposal isn't open any more" });
      const r = await d.run(p.root, ["assist", "summarize", x.full, t.main_full || "-"]);
      return r.ok ? this.post({ type: "result", kind: m.kind, title: `#${x.n} ${x.title}`, text: r.stdout.trim() }) : fail(r);
    }
    if (m.kind === "do" || m.kind === "swarm") {
      if (d.saveEditors) await d.saveEditors(p);
      const r = await d.run(p.root, ["ai", m.kind, m.q || ""]);
      const text = (r.stdout || r.out || "").trim();
      if (!r.ok) return fail(r);
      const idea = (text.match(/in a new idea: (\S+)/) || [])[1] || null;
      if (idea) await d.refreshAll();
      return this.post({ type: "result", kind: m.kind, title: idea ? "Done · the change is in " + idea : "Done", text, idea });
    }
    if (m.kind === "review") {
      const r = await d.run(p.root, ["ai", "review", String(m.n)]);
      return r.ok ? this.post({ type: "result", kind: m.kind, title: "Model reviews", text: r.stdout.trim() }) : fail(r);
    }
    if (m.kind === "resolve") {
      const r = await d.run(p.root, ["assist", "resolve", m.file]);
      if (!r.ok) return fail(r);
      const file = path.join(p.root, m.file);
      const doc = await vscode.workspace.openTextDocument({ content: r.stdout, language: (await vscode.workspace.openTextDocument(file)).languageId });
      await vscode.commands.executeCommand("vscode.diff", vscode.Uri.file(file), doc.uri, `${path.basename(m.file)}: now ↔ suggested fix`);
      this.post({ type: "result", kind: m.kind, title: "Suggestion opened side by side", text: "Compare it with the file. Nothing changes until you choose “Use it”." });
      const ok = await vscode.window.showInformationMessage(`Use the suggested fix for ${path.basename(m.file)}? You can still undo it before saving.`, "Use it", "Not now");
      if (ok === "Use it") {
        fs.writeFileSync(file, doc.getText());
        await d.refreshAll();
        vscode.window.setStatusBarMessage(`$(check) ehiko: used the suggested fix for ${path.basename(m.file)} — save when you're happy`, 6000);
      }
      return;
    }
    const args = { prompt: ["ai", "ask", m.q || "", ...(m.withFile && m.file ? ["--file", m.file] : []), ...(m.withChanges ? ["--changes"] : [])], file: ["assist", "file", m.file || ""], explain: ["assist", "explain"], check: ["assist", "check"], catchup: ["assist", "catchup", "15"], paraphrase: ["assist", "paraphrase", m.text || ""], ask: ["ask", m.q || ""] }[m.kind];
    if (!args) return;
    const r = await d.run(p.root, args);
    if (!r.ok) return fail(r);
    this.post({ type: "result", kind: m.kind, title: TITLES[m.kind] || "", text: r.stdout.trim() });
  }
}

module.exports = { AssistView, _test: { html, CSS, JS } };
