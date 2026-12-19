const vscode = require("vscode");
const cp = require("child_process");
const path = require("path");
const fs = require("fs");
const panels = require("./panels");
const dl = require("./download");
let storageDir = null;
const { WorkView } = require("./work");
const { AssistView } = require("./assistant");
const lock = require("./lock");
const review = require("./review");
let assistView = null;
let workView = null;
let missingFlag = false;

let output;
let extContext;
const projects = [];
const statusItems = {};

function cfg(key) {
  return vscode.workspace.getConfiguration("ehiko").get(key);
}

let pathVersion = null;

function versionOf(text) {
  const m = /(\d+)\.(\d+)\.(\d+)/.exec(text || "");
  return m ? m.slice(1).map(Number) : null;
}

function older(a, b) {
  if (!a) return !!b;
  if (!b) return false;
  for (let i = 0; i < 3; i++) if (a[i] !== b[i]) return a[i] < b[i];
  return false;
}

function exe() {
  const set = cfg("path");
  if (set && /[\\/]/.test(set)) return set;
  if (storageDir) {
    const own = dl.storedPath(storageDir);
    if (fs.existsSync(own)) {
      let ownVersion = null;
      try { ownVersion = versionOf(fs.readFileSync(path.join(path.dirname(own), "version"), "utf8")); } catch (e) {}
      if (!older(ownVersion, pathVersion)) return own;
    }
  }
  return set || "ehiko";
}

function learnPathVersion() {
  return new Promise(resolve => {
    const set = cfg("path");
    const name = set && !/[\\/]/.test(set) ? set : "ehiko";
    try {
      cp.execFile(name, ["version"], { windowsHide: true, timeout: 10000 }, (err, stdout) => {
        pathVersion = err ? null : versionOf(stdout);
        resolve();
      });
    } catch (e) {
      resolve();
    }
  });
}

const PALETTES = {
  theme: { label: "Match my theme", accent: null, team: null, offline: null },
  ocean: { label: "Ocean", accent: "#0e7490", team: "#22d3ee", offline: "#60a5fa" },
  forest: { label: "Forest", accent: "#15803d", team: "#4ade80", offline: "#38bdf8" },
  violet: { label: "Violet", accent: "#6d28d9", team: "#a78bfa", offline: "#60a5fa" },
  sunset: { label: "Sunset", accent: "#c2410c", team: "#fb923c", offline: "#60a5fa" },
  graphite: { label: "Graphite", accent: "#3f4652", team: "#9ca3af", offline: "#93c5fd" }
};

function hexOk(h) {
  return typeof h === "string" && /^#[0-9a-fA-F]{6}$/.test(h.trim());
}

function shade(hex, amt) {
  const n = parseInt(hex.slice(1), 16);
  const ch = s => Math.max(0, Math.min(255, Math.round(s + (amt > 0 ? (255 - s) * amt : s * amt))));
  return "#" + [n >> 16, (n >> 8) & 255, n & 255].map(ch).map(v => v.toString(16).padStart(2, "0")).join("");
}

function textOn(hex) {
  const n = parseInt(hex.slice(1), 16);
  const [r, g, b] = [n >> 16, (n >> 8) & 255, n & 255].map(v => { v /= 255; return v <= 0.03928 ? v / 12.92 : Math.pow((v + 0.055) / 1.055, 2.4); });
  return 0.2126 * r + 0.7152 * g + 0.0722 * b > 0.4 ? "#1b1b1b" : "#ffffff";
}

let previewPalette = null;

function palette() {
  const base = PALETTES[previewPalette || cfg("palette") || "theme"] || PALETTES.theme;
  const accent = !previewPalette && hexOk(cfg("accentColor")) ? cfg("accentColor").trim() : base.accent;
  const team = !previewPalette && hexOk(cfg("teamColor")) ? cfg("teamColor").trim() : base.team;
  const out = {};
  if (accent) Object.assign(out, { accent, "accent-hover": shade(accent, 0.12), "accent-fg": textOn(accent) });
  if (team) out.team = team;
  if (base.offline) out.offline = base.offline;
  return out;
}

function pushPalette() {
  for (const v of [workView, assistView]) if (v && v.view) v.view.webview.postMessage({ type: "palette", palette: palette() });
}

function ollamaEnv() {
  const addr = (cfg("ollamaAddress") || "").trim();
  if (!addr) return {};
  const local = /^(127\.0\.0\.1|localhost|\[::1\])(:\d+)?$/.test(addr);
  return local ? { EHIKO_OLLAMA: addr } : { EHIKO_OLLAMA: addr, EHIKO_OLLAMA_ALLOW_REMOTE: "1" };
}

function whichEhiko() {
  return new Promise(resolve => {
    const set = cfg("path");
    if (set && /[\\/]/.test(set)) return resolve([set]);
    const name = set || "ehiko";
    const tool = process.platform === "win32" ? "where" : "which";
    cp.execFile(tool, process.platform === "win32" ? [name] : ["-a", name], { windowsHide: true }, (err, stdout) => {
      resolve(err ? [] : stdout.split(/\r?\n/).map(x => x.trim()).filter(Boolean));
    });
  });
}

const locking = lock.create({
  runRaw,
  home: () => require("os").homedir(),
  ask: prompt => vscode.window.showInputBox({ prompt, password: true, ignoreFocusOut: true }),
  notify: (what, out) => {
    if (!statusItems.lock) return;
    if (what === "unlocked") {
      statusItems.lock.hide();
      vscode.window.setStatusBarMessage(`$(unlock) ${firstLine(out, "Ehiko is unlocked")}`, 6000);
      refreshAll(true);
    } else if (what === "dismissed") {
      statusItems.lock.show();
    } else {
      vscode.window.showErrorMessage(firstLine(out.replace(/^ehiko:\s*/, ""), "Couldn't unlock Ehiko."));
    }
  }
});

function run(cwd, args, env) {
  return locking.run(cwd, args, env);
}

function runRaw(cwd, args, env) {
  return new Promise(resolve => {
    let child;
    try {
      child = cp.execFile(exe(), args, { cwd, maxBuffer: 64 * 1024 * 1024, env: { ...process.env, EHIKO_INTERACTIVE: "0", ...(env || {}) }, windowsHide: true }, (err, stdout, stderr) => {
        resolve({ ok: !err, out: (stdout || "") + (stderr || ""), stdout: stdout || "", missing: !!(err && err.code === "ENOENT") });
      });
    } catch (e) {
      resolve({ ok: false, out: String(e), stdout: "", missing: true });
      return;
    }
    if (child && child.stdin) child.stdin.end();
  });
}

async function json(cwd, args) {
  const r = await run(cwd, args);
  if (!r.ok) return null;
  try { return JSON.parse(r.stdout); } catch (e) { return null; }
}

function rel(root, file) {
  return path.relative(root, file).split(path.sep).join("/");
}

function ehikoUri(root, ref, relPath) {
  return vscode.Uri.from({ scheme: "ehiko", path: "/" + relPath, query: JSON.stringify({ root, ref }) });
}

function needsConvert(out) {
  return /0\.14 or older/.test(out || "") && /ehiko convert/.test(out || "");
}

async function offerConvert(p) {
  const a = await vscode.window.showWarningMessage(`The project in ${p.name()} was made by Ehiko 0.14 or older. Convert it to the new format to keep its history? The new format doesn't encrypt files.`, "Convert", "Not now");
  if (a !== "Convert") return;
  const r = await run(p.root, ["convert"]);
  if (!r.ok) {
    vscode.window.showErrorMessage(firstLine(r.out.replace(/^ehiko:\s*/, ""), "Ehiko couldn't convert the project."));
    return;
  }
  vscode.window.showInformationMessage(firstLine(r.out, "Converted the project."));
  p.warned = null;
  await p.refresh(true);
  p.refresh();
}

function firstLine(text, fallback) {
  return (text || "").trim().split("\n").map(l => l.trim()).filter(Boolean)[0] || fallback;
}

function lastLines(text, n) {
  return (text || "").trim().split("\n").map(l => l.trim()).filter(Boolean).slice(-n).join(" ");
}

function setContext(key, value) {
  return vscode.commands.executeCommand("setContext", key, value);
}

class Project {
  constructor(root) {
    this.root = root;
    this.state = null;
    this.prev = null;
    this.scm = vscode.scm.createSourceControl("ehiko", "ehiko", vscode.Uri.file(root));
    this.scm.inputBox.placeholder = "What did you change? (Ctrl+Enter saves and shares)";
    this.scm.acceptInputCommand = { command: "ehiko.save", title: "Save", arguments: [this] };
    this.conflicts = this.scm.createResourceGroup("conflicts", "Overlapping changes");
    this.conflicts.hideWhenEmpty = true;
    this.changes = this.scm.createResourceGroup("changes", "Changes");
    this.scm.quickDiffProvider = { provideOriginalResource: uri => (uri.scheme === "file" && uri.fsPath.startsWith(this.root) && this.state && this.state.head ? ehikoUri(this.root, "@", rel(this.root, uri.fsPath)) : undefined) };
    extContext.subscriptions.push(this.scm);
  }

  name() {
    return path.basename(this.root);
  }

  async refresh(offline) {
    let s = await json(this.root, offline ? ["api", "state", "--offline"] : ["api", "state"]);
    if (!s && !offline) s = await json(this.root, ["api", "state", "--offline"]);
    if (!s) {
      const r = await run(this.root, ["api", "state", "--offline"]);
      if (!r.missing && needsConvert(r.out)) {
        if (this.warned !== "convert") {
          this.warned = "convert";
          offerConvert(this);
        }
        return;
      }
      const why = r.missing ? "the ehiko program wasn't found" : firstLine(r.out.replace(/^ehiko:\s*/, ""), "it gave an answer the extension can't read");
      if (this.warned !== why) {
        this.warned = why;
        vscode.window.showWarningMessage(`Ehiko couldn't read the project in ${this.name()}: ${why}. The extension runs ${exe()}.`, "Show details").then(x => x && output.show());
      }
      return;
    }
    this.warned = null;
    if (offline && s.team && this.state && this.state.team) s.team.online = this.state.team.online;
    this.prev = this.state;
    this.state = s;
    const conflicted = new Set(s.conflicts);
    const toRes = c => {
      const uri = vscode.Uri.file(path.join(this.root, c.path));
      const letter = { added: "A", changed: "M", removed: "D" }[c.kind];
      return {
        resourceUri: uri,
        change: c,
        project: this,
        decorations: {
          strikeThrough: c.kind === "removed",
          faded: c.kind === "removed",
          tooltip: conflicted.has(c.path) ? "overlapping changes — pick which to keep" : c.kind,
          iconPath: new vscode.ThemeIcon(conflicted.has(c.path) ? "warning" : c.kind === "added" ? "diff-added" : c.kind === "removed" ? "diff-removed" : "diff-modified", new vscode.ThemeColor(c.kind === "added" ? "gitDecoration.addedResourceForeground" : c.kind === "removed" ? "gitDecoration.deletedResourceForeground" : "gitDecoration.modifiedResourceForeground"))
        },
        contextValue: letter,
        command: { command: "ehiko.openChange", title: "Open changes", arguments: [{ project: this, change: c }] }
      };
    };
    this.conflicts.resourceStates = s.changes.filter(c => conflicted.has(c.path)).map(toRes);
    this.changes.resourceStates = s.changes.filter(c => !conflicted.has(c.path)).map(toRes);
    this.scm.count = s.changes.length;
    this.scm.statusBarCommands = [{ command: "ehiko.idea", title: "$(git-branch) " + s.branch, tooltip: "Switch idea" }];
    this.notify();
  }

  notify() {
    if (!this.prev || !cfg("notifications")) return;
    const s = this.state, p = this.prev;
    if (s.team && p.team) {
      const before = new Set(p.team.proposals.map(x => x.full));
      for (const x of s.team.proposals.filter(x => !before.has(x.full))) {
        vscode.window.showInformationMessage(`New for review in ${this.name()}: #${x.n} ${x.title}`, "Review", "Approve").then(a => {
          if (a === "Review") vscode.commands.executeCommand("ehiko.reviews.focus");
          if (a === "Approve") act(this, ["approve", String(x.n)], "Approving");
        });
      }
      const waitedBefore = new Set(p.team.waiting);
      for (const n of s.team.waiting.filter(n => !waitedBefore.has(n))) {
        const buttons = s.team.decider ? [`Let ${n} in`] : [];
        vscode.window.showInformationMessage(`${n} asked to join ${this.name()}.`, ...buttons).then(a => {
          if (a) act(this, ["admit", n], `Letting ${n} in`);
        });
      }
    }
    if (s.conflicts.length && !p.conflicts.length) {
      vscode.window.showWarningMessage(`Some changes overlap in ${s.conflicts.length} file${s.conflicts.length === 1 ? "" : "s"}. Pick which to keep.`, "Keep mine", "Keep theirs", "Keep both", "Show").then(a => {
        if (a === "Show") openChange({ project: this, change: { path: s.conflicts[0], kind: "changed" } });
        else if (a) act(this, ["keep", a.split(" ")[1]], "Resolving");
      });
    }
  }
}

function pick(arg) {
  if (arg instanceof Project) return arg;
  if (arg && arg.project instanceof Project) return arg.project;
  if (arg && arg.rootUri) return projects.find(p => p.root === arg.rootUri.fsPath) || projects[0];
  if (arg && arg.resourceUri) return projectFor(arg.resourceUri.fsPath);
  if (arg && arg.fsPath) return projectFor(arg.fsPath);
  const ed = vscode.window.activeTextEditor;
  if (ed && ed.document.uri.scheme === "file") {
    const hit = projectFor(ed.document.uri.fsPath);
    if (hit) return hit;
  }
  return projects[0];
}

function projectFor(file) {
  return projects.filter(p => file === p.root || file.startsWith(p.root + path.sep)).sort((a, b) => b.root.length - a.root.length)[0];
}

function dirtyIn(project) {
  if (!project) return [];
  const root = project.root.endsWith(path.sep) ? project.root : project.root + path.sep;
  return vscode.workspace.textDocuments.filter(d => d.isDirty && d.uri.scheme === "file" && d.uri.fsPath.startsWith(root));
}

async function saveEditors(project) {
  const docs = dirtyIn(project);
  if (!docs.length || cfg("saveEditorsFirst") === false) return 0;
  await Promise.all(docs.map(d => d.save()));
  return docs.length;
}

const TOUCHES_FILES = new Set(["restore", "copy-change", "save", "record", "commit", "amend", "share", "reverse", "copy", "switch", "new", "idea", "combine", "merge", "move", "discard", "undo", "keep", "sync", "conflicts"]);

async function syncOpenEditors(project) {
  if (!project) return;
  const root = project.root + path.sep;
  for (const doc of vscode.workspace.textDocuments) {
    if (doc.uri.scheme !== "file" || doc.isDirty || !doc.uri.fsPath.startsWith(root)) continue;
    let disk;
    try { disk = fs.readFileSync(doc.uri.fsPath, "utf8"); } catch (e) { continue; }
    if (disk === doc.getText()) continue;
    const edit = new vscode.WorkspaceEdit();
    edit.replace(doc.uri, new vscode.Range(doc.positionAt(0), doc.positionAt(doc.getText().length)), disk);
    if (await vscode.workspace.applyEdit(edit)) await doc.save();
  }
}

async function act(project, args, title, opts = {}) {
  if (project && TOUCHES_FILES.has(args[0])) {
    const n = await saveEditors(project);
    if (n) output.appendLine(`(saved ${n} open file${n === 1 ? "" : "s"} first, so ehiko sees your latest edits)`);
  }
  if (!project) {
    vscode.window.showWarningMessage("Open an ehiko project first.", "Start one here", "Join a team").then(a => {
      if (a === "Start one here") vscode.commands.executeCommand("ehiko.startHere");
      if (a === "Join a team") vscode.commands.executeCommand("ehiko.joinTeam");
    });
    return { ok: false, out: "" };
  }
  const r = await vscode.window.withProgress({ location: opts.location || vscode.ProgressLocation.SourceControl, title }, () => run(project.root, args, opts.env));
  output.appendLine(`$ ehiko ${args.map(a => (/\s/.test(a) ? JSON.stringify(a) : a)).join(" ")}`);
  output.appendLine(r.out.trimEnd());
  if (r.ok) {
    if (!opts.quiet) vscode.window.setStatusBarMessage(`$(check) ehiko: ${firstLine(r.out, "done")}`, 6000);
  } else if (!opts.quietError) {
    const msg = r.out.replace(/^ehiko:\s*/, "").trim();
    const fix = msg.split("\n").find(l => l.trim().startsWith("→"));
    vscode.window.showErrorMessage(firstLine(msg, "ehiko failed") + (fix ? " " + fix.trim() : ""), "Show details").then(x => x && output.show());
  }
  if (r.ok && TOUCHES_FILES.has(args[0])) await syncOpenEditors(project);
  await refreshAll(true);
  return r;
}

const trees = {};

async function refreshAll(offline) {
  await Promise.all(projects.map(p => p.refresh(offline)));
  const p = pick();
  await setContext("ehiko.hasProject", projects.length > 0);
  await setContext("ehiko.hasTeam", !!(p && p.state && p.state.team));
  updateStatus();
  for (const t of Object.values(trees)) t.fire();
  panels.refreshOpen();
  if (workView) workView.refresh();
  if (assistView) assistView.refresh();
}

function updateStatus() {
  const p = pick();
  const s = p && p.state;
  if (!s) {
    for (const i of Object.values(statusItems)) i.hide();
    return;
  }
  const t = s.team;
  statusItems.sync.text = t ? (t.online ? "$(sync)" : "$(debug-disconnect)") : "$(lock)";
  statusItems.sync.tooltip = t ? (t.online ? `Team host ${t.host} — click to sync` : "Team host is offline. Your work stays on this computer.") : "Only on this computer. Click to invite teammates.";
  statusItems.sync.command = t ? "ehiko.sync" : "ehiko.invite";
  statusItems.sync.show();
  const reviews = t ? t.proposals.length : 0;
  statusItems.reviews.text = `$(git-pull-request) ${reviews}`;
  statusItems.reviews.tooltip = `${reviews} waiting for review`;
  if (t && reviews) statusItems.reviews.show(); else statusItems.reviews.hide();
  const waiting = t && t.decider ? t.waiting.length : 0;
  statusItems.team.text = `$(person-add) ${waiting}`;
  statusItems.team.tooltip = `${waiting} waiting to join`;
  if (waiting) statusItems.team.show(); else statusItems.team.hide();
  const n = s.changes.length;
  statusItems.flow.text = `$(git-branch) ${s.branch}${n ? `  $(circle-filled) ${n}` : ""}`;
  statusItems.flow.tooltip = `${p.name()} — on ${s.branch}${n ? `, ${n} unsaved change${n === 1 ? "" : "s"}` : ", everything saved"}. Click to open Your work.`;
  statusItems.flow.show();
}

async function discover() {
  const folders = vscode.workspace.workspaceFolders || [];
  for (const f of folders) {
    let dir = f.uri.fsPath;
    for (let i = 0; i < 6; i++) {
      if (hasProject(dir)) {
        if (!projects.some(p => p.root === dir)) projects.push(new Project(dir));
        break;
      }
      const up = path.dirname(dir);
      if (up === dir) break;
      dir = up;
    }
    try {
      for (const e of fs.readdirSync(f.uri.fsPath, { withFileTypes: true })) {
        if (!e.isDirectory() || e.name.startsWith(".")) continue;
        const d = path.join(f.uri.fsPath, e.name);
        if (hasProject(d) && !projects.some(p => p.root === d)) projects.push(new Project(d));
      }
    } catch (e) {}
  }
  await setContext("ehiko.hasProject", projects.length > 0);
  await refreshAll(true);
  refreshAll();
}

async function openChange(arg) {
  const project = arg.project || pick(arg);
  const c = arg.change || (arg.resourceUri && { path: rel(project.root, arg.resourceUri.fsPath), kind: "changed" });
  if (!project || !c) return;
  const file = vscode.Uri.file(path.join(project.root, c.path));
  if (!project.state || !project.state.head) return vscode.commands.executeCommand("vscode.open", file);
  const left = c.kind === "added" ? ehikoUri(project.root, "-", c.path) : ehikoUri(project.root, "@", c.path);
  const right = c.kind === "removed" ? ehikoUri(project.root, "-", c.path) : file;
  const label = c.kind === "added" ? "new file" : c.kind === "removed" ? "removed" : "last save ↔ yours";
  return vscode.commands.executeCommand("vscode.diff", left, right, `${path.basename(c.path)} (${label})`);
}

function openVersionDiff(project, from, to, filePath, kind) {
  const left = kind === "added" || !from ? ehikoUri(project.root, "-", filePath) : ehikoUri(project.root, from, filePath);
  const right = kind === "removed" ? ehikoUri(project.root, "-", filePath) : to === "working" ? vscode.Uri.file(path.join(project.root, filePath)) : ehikoUri(project.root, to, filePath);
  const short = s => (s && s !== "working" ? s.slice(0, 8) : s === "working" ? "your files" : "nothing");
  return vscode.commands.executeCommand("vscode.diff", left, right, `${path.basename(filePath)} (${short(from)} ↔ ${short(to)})`);
}

async function openManyDiffs(project, from, to, files, title) {
  if (!files.length) {
    vscode.window.showInformationMessage("No file changes.");
    return;
  }
  const entries = files.map(f => {
    const res = vscode.Uri.file(path.join(project.root, f.path));
    const left = f.kind === "added" || !from ? ehikoUri(project.root, "-", f.path) : ehikoUri(project.root, from, f.path);
    const right = f.kind === "removed" ? ehikoUri(project.root, "-", f.path) : to === "working" ? res : ehikoUri(project.root, to, f.path);
    return [res, left, right];
  });
  try {
    await vscode.commands.executeCommand("vscode.changes", title, entries);
  } catch (e) {
    const p = await vscode.window.showQuickPick(files.map(f => ({ label: f.path, description: f.kind, f })), { placeHolder: title });
    if (p) openVersionDiff(project, from, to, p.f.path, p.f.kind);
  }
}

class Item extends vscode.TreeItem {
  constructor(label, opts = {}) {
    super(label, opts.collapsible || vscode.TreeItemCollapsibleState.None);
    Object.assign(this, opts.props || {});
    if (opts.description !== undefined) this.description = opts.description;
    if (opts.tooltip) this.tooltip = opts.tooltip;
    if (opts.icon) this.iconPath = opts.icon instanceof vscode.ThemeIcon ? opts.icon : new vscode.ThemeIcon(opts.icon);
    if (opts.contextValue) this.contextValue = opts.contextValue;
    if (opts.command) this.command = opts.command;
  }
}

class Tree {
  constructor(id, children) {
    this.emitter = new vscode.EventEmitter();
    this.onDidChangeTreeData = this.emitter.event;
    this.children = children;
    this.view = vscode.window.createTreeView(id, { treeDataProvider: this, showCollapseAll: true });
    extContext.subscriptions.push(this.view);
  }
  fire() { this.emitter.fire(); }
  getTreeItem(e) { return e; }
  getChildren(e) { return this.children(e); }
}

function fileItems(project, from, to, files) {
  return files.map(f => new Item(path.basename(f.path), {
    description: path.dirname(f.path) === "." ? f.kind : `${path.dirname(f.path)} · ${f.kind}`,
    icon: new vscode.ThemeIcon(f.kind === "added" ? "diff-added" : f.kind === "removed" ? "diff-removed" : "diff-modified"),
    props: { resourceUri: vscode.Uri.file(path.join(project.root, f.path)) },
    command: { command: "ehiko.diffBetween", title: "Open changes", arguments: [project, from, to, f.path, f.kind] }
  }));
}

function proposalStatus(x) {
  const have = x.needs.reduce((a, n) => a + Math.min(n.has, n.need), 0);
  const need = x.needs.reduce((a, n) => a + n.need, 0);
  if (x.blocked) return { text: "the sender can't change these files", icon: new vscode.ThemeIcon("error", new vscode.ThemeColor("problemsErrorIcon.foreground")) };
  if (x.stale) return { text: "out of date", icon: new vscode.ThemeIcon("warning", new vscode.ThemeColor("problemsWarningIcon.foreground")) };
  if (have >= need) return { text: "ready for main", icon: new vscode.ThemeIcon("pass-filled", new vscode.ThemeColor("testing.iconPassed")) };
  const left = need - have;
  return { text: `${left} more approval${left === 1 ? "" : "s"}`, icon: new vscode.ThemeIcon("git-pull-request", new vscode.ThemeColor("charts.blue")) };
}

async function reviewsChildren(e) {
  const p = pick();
  if (!p || !p.state || !p.state.team) return [];
  const t = p.state.team;
  if (!e) {
    return t.proposals.map(x => {
      const st = proposalStatus(x);
      const talk = t.comments.filter(c => c.thread === x.change).length;
      const checks = (x.checks || []).map(c => c.failed ? `✗ ${c.name}` : `✓ ${c.name}`).join(" ");
      const extra = [checks, talk ? `${talk} comment${talk === 1 ? "" : "s"}` : "", x.likes ? `${x.likes} like${x.likes === 1 ? "" : "s"}` : ""].filter(Boolean).join(" · ");
      return new Item(`#${x.n} ${x.title}`, {
        collapsible: vscode.TreeItemCollapsibleState.Collapsed,
        description: st.text + (extra ? ` · ${extra}` : ""),
        tooltip: new vscode.MarkdownString(`**#${x.n} ${x.title}**\n\n${st.text}\n\nversion \`${x.version}\` · change \`${x.change}\`\n\n_Approvals, likes and comments are anonymous._`),
        icon: st.icon,
        contextValue: "proposal",
        props: { project: p, proposal: x }
      });
    });
  }
  if (e.proposal) {
    const x = e.proposal;
    const kids = [];
    const st = proposalStatus(x);
    if (x.stale) kids.push(new Item("Main moved on — the author brings it in and saves again", { icon: st.icon }));
    if (x.blocked) kids.push(new Item("The author isn't allowed to change these files", { icon: st.icon }));
    if (!x.needs.length) kids.push(new Item("No approvals needed", { icon: new vscode.ThemeIcon("pass", new vscode.ThemeColor("testing.iconPassed")) }));
    for (const n of x.needs) {
      const done = n.has >= n.need;
      kids.push(new Item(`${n.group}`, {
        description: `${n.has} of ${n.need} approval${n.need === 1 ? "" : "s"}${done ? " ✓" : ""}`,
        icon: new vscode.ThemeIcon(done ? "pass-filled" : "circle-large-outline", done ? new vscode.ThemeColor("testing.iconPassed") : undefined),
        tooltip: `Needs ${n.need} approval${n.need === 1 ? "" : "s"} from ${n.group}. Approvals are anonymous.`
      }));
    }
    const files = (await json(p.root, ["api", "changes", t.main_full || "-", x.full])) || [];
    kids.push(...fileItems(p, t.main_full, x.full, files));
    for (const c of t.comments.filter(c => c.thread === x.change)) {
      kids.push(new Item(c.text, { description: c.who, icon: "comment-discussion", tooltip: new vscode.MarkdownString(`**${c.who}** (anonymous)\n\n${c.text}`) }));
    }
    return kids;
  }
  return [];
}

async function ideasChildren(e) {
  const p = pick();
  if (e || !p || !p.state) return [];
  const names = p.state.ideas.length ? p.state.ideas : [{ name: p.state.branch, current: true }];
  return names.map(i => new Item(i.name, {
    description: i.current ? "you're here" : "",
    icon: i.current ? "check" : i.name === "main" ? "home" : "git-branch",
    contextValue: i.current ? "ideaCurrent" : "idea",
    props: { project: p, idea: i.name },
    command: i.current ? undefined : { command: "ehiko.switchTo", title: "Switch", arguments: [{ project: p, idea: i.name }] }
  }));
}

function issueIcon(x) {
  return x.open ? new vscode.ThemeIcon("issues", new vscode.ThemeColor("charts.green")) : new vscode.ThemeIcon("issue-closed", new vscode.ThemeColor("charts.purple"));
}

function issueItem(x) {
  const bits = [x.labels.join(", "), x.assignees.length ? `→ ${x.assignees.join(", ")}` : "", x.comments.length ? `${x.comments.length} comment${x.comments.length === 1 ? "" : "s"}` : ""].filter(Boolean);
  return new Item(`#${x.n} ${x.title}`, {
    collapsible: vscode.TreeItemCollapsibleState.Collapsed,
    description: bits.join(" · "),
    tooltip: new vscode.MarkdownString(`**#${x.n} ${x.title}**\n\n${x.open ? "open" : "closed"} · opened by ${x.author || "anonymous"}\n\n${x.body || ""}`),
    icon: issueIcon(x),
    contextValue: x.open ? "issueOpen" : "issueClosed",
    props: { issue: x }
  });
}

async function issuesChildren(e) {
  const p = pick();
  if (!p || !p.state || !p.state.team) return [];
  const list = p.state.team.issues || [];
  if (!e) {
    const open = list.filter(x => x.open).map(issueItem);
    const closed = list.filter(x => !x.open);
    if (closed.length) open.push(new Item(`Closed (${closed.length})`, { collapsible: vscode.TreeItemCollapsibleState.Collapsed, icon: "archive", props: { closedGroup: closed } }));
    return open;
  }
  if (e.closedGroup) return e.closedGroup.map(issueItem);
  if (e.issue) {
    const x = e.issue;
    const rows = [];
    if (x.body && x.body.trim()) rows.push(new Item(x.body.trim().split("\n")[0], { icon: "note", tooltip: x.body }));
    for (const c of x.comments) rows.push(new Item(c.text, { description: c.author || "anonymous", icon: "comment", tooltip: `${c.author || "anonymous"}: ${c.text}` }));
    if (!rows.length) rows.push(new Item("No comments yet", { icon: "info" }));
    return rows;
  }
  return [];
}

async function issueArgs(arg) {
  const p = pick(arg);
  if (arg && arg.issue) return { p, n: arg.issue.n, title: arg.issue.title };
  const list = (p && p.state && p.state.team && p.state.team.issues) || [];
  const pickd = await vscode.window.showQuickPick(list.filter(x => x.open).map(x => ({ label: `#${x.n} ${x.title}`, n: x.n, title: x.title })), { placeHolder: "Which issue?" });
  return pickd ? { p, n: pickd.n, title: pickd.title } : null;
}

async function teamChildren(e) {
  const p = pick();
  if (!p || !p.state) return [];
  const t = p.state.team;
  if (!e) {
    if (!t) return [new Item("Only on this computer", { icon: "lock", description: "invite teammates to work together" }), new Item("Invite a teammate…", { icon: "person-add", command: { command: "ehiko.invite", title: "Invite" } })];
    const out = [new Item(t.online ? "Team host online" : "Team host offline", { icon: new vscode.ThemeIcon(t.online ? "pass-filled" : "error", new vscode.ThemeColor(t.online ? "testing.iconPassed" : "testing.iconFailed")), description: t.host, tooltip: t.online ? "Click to sync now" : "Your work stays on this computer. Sync again when the host is back.", command: { command: "ehiko.sync", title: "Sync" } })];
    if (t.waiting.length) out.push(new Item("Waiting to join", { collapsible: vscode.TreeItemCollapsibleState.Expanded, icon: "person-add", description: String(t.waiting.length), props: { group: "waiting" } }));
    if (t.votes.length) out.push(new Item("Team changes waiting for votes", { collapsible: vscode.TreeItemCollapsibleState.Expanded, icon: "law", description: String(t.votes.length), props: { group: "votes" } }));
    out.push(new Item("Org chart, rules and roles", { icon: "type-hierarchy", description: `decided by ${t.members.length > 1 ? "votes" : "you"}`, command: { command: "ehiko.teamChart", title: "Org chart" } }));
    out.push(new Item("Members", { collapsible: vscode.TreeItemCollapsibleState.Expanded, icon: "organization", description: String(t.members.length), props: { group: "members" } }));
    out.push(new Item("Invite a teammate…", { icon: "add", command: { command: "ehiko.invite", title: "Invite" } }));
    return out;
  }
  if (e.group === "waiting") return t.waiting.map(n => new Item(n, { icon: "account", description: t.decider ? "" : "someone who decides team changes can let them in", contextValue: t.decider ? "waiting" : "waitingView", props: { project: p, who: n } }));
  if (e.group === "votes") return t.votes.map(v => new Item(v.what, { icon: "circle-large-outline", description: `${v.have}/${v.need}`, contextValue: t.decider ? "vote" : "voteView", props: { project: p, voteN: v.n } }));
  if (e.group === "members") return t.members.map(m => new Item(m.name + (m.name === t.me ? " (you)" : ""), { icon: m.name === t.me ? "account" : "person", description: (Array.isArray(m.groups) ? m.groups : String(m.groups || "").split(/,\s*/)).filter(g => g && g !== "everyone").join(", ") }));
  return [];
}

async function askName(prompt) {
  return vscode.window.showInputBox({ prompt, placeHolder: "letters, digits, - _ .", ignoreFocusOut: true, validateInput: v => (/^[A-Za-z0-9._-]{1,32}$/.test(v) ? null : "Use letters, digits, dots, dashes or underscores") });
}

async function askPassword(prompt) {
  const pw = await vscode.window.showInputBox({ prompt, password: true, ignoreFocusOut: true, validateInput: v => (v.length >= 8 ? null : "At least 8 characters") });
  if (!pw) return null;
  const again = await vscode.window.showInputBox({ prompt: "Type it again", password: true, ignoreFocusOut: true });
  if (again !== pw) {
    vscode.window.showErrorMessage("The passwords didn't match.");
    return null;
  }
  return pw;
}

function identityHome() {
  return process.env.EHIKO_HOME || path.join(require("os").homedir(), ".ehiko");
}

function sameDir(a, b) {
  const norm = d => { try { d = fs.realpathSync(d); } catch (e) {} d = path.resolve(d); return process.platform === "win32" ? d.toLowerCase() : d; };
  return norm(a) === norm(b);
}

function backupFolder() {
  try {
    const line = fs.readFileSync(path.join(identityHome(), "config"), "utf8").split(/\r?\n/).find(l => l.startsWith("backup-folder="));
    const v = line ? line.slice("backup-folder=".length).trim() : "";
    return v && v !== "off" ? v : null;
  } catch (e) {
    return null;
  }
}

function backups() {
  const places = [{ dir: path.join(identityHome(), "backups"), from: null }];
  const folder = backupFolder();
  if (folder) places.push({ dir: path.join(folder, "ehiko-backups"), from: folder });
  const out = [];
  for (const place of places) {
    let names = [];
    try { names = fs.readdirSync(place.dir); } catch (e) { continue; }
    for (const key of names) {
      let text;
      try { text = fs.readFileSync(path.join(place.dir, key, "info"), "utf8"); } catch (e) { continue; }
      const get = k => { const m = text.split(/\r?\n/).find(l => l.startsWith(k + "=")); return m ? m.slice(k.length + 1) : ""; };
      if (!get("origin")) continue;
      const b = { key, origin: get("origin"), name: get("name") || key, time: Number(get("time")) || 0, from: place.from };
      const same = out.findIndex(x => x.key === key);
      if (same < 0) out.push(b);
      else if (out[same].time < b.time) out[same] = b;
    }
  }
  return out.sort((a, b) => b.time - a.time);
}

function ago(t) {
  const s = Math.max(0, Date.now() / 1000 - t);
  if (s < 90) return "just now";
  if (s < 5400) return `${Math.round(s / 60)} minutes ago`;
  if (s < 129600) return `${Math.round(s / 3600)} hours ago`;
  return `${Math.round(s / 86400)} days ago`;
}

function hasProject(dir) {
  return fs.existsSync(path.join(dir, ".ehiko", "format")) || fs.existsSync(path.join(dir, ".ehiko", "keyring"));
}

async function bringBack(b, into) {
  const r = await run(require("os").homedir(), ["bring-back", b.key, "--into", into, ...(b.from ? ["--from", b.from] : [])]);
  output.appendLine(r.out.trimEnd());
  if (!r.ok) {
    vscode.window.showErrorMessage(firstLine(r.out.replace(/^ehiko:\s*/, ""), "Couldn't bring the project back."));
    return false;
  }
  const inside = (vscode.workspace.workspaceFolders || []).some(f => sameDir(f.uri.fsPath, into) || path.resolve(into).toLowerCase().startsWith(path.resolve(f.uri.fsPath).toLowerCase() + path.sep));
  if (inside) {
    await discover();
    vscode.window.showInformationMessage(`Brought back ${b.name} with its history up to your last save.`, "Open Source Control").then(a => { if (a) vscode.commands.executeCommand("workbench.view.scm"); });
  } else {
    const a = await vscode.window.showInformationMessage(`Brought back ${b.name} into ${into}.`, "Open Folder");
    if (a) vscode.commands.executeCommand("vscode.openFolder", vscode.Uri.file(into));
  }
  return true;
}

async function offerSetup(context) {
  if (context.globalState.get("ehiko.setupOffered")) return;
  const r = await runRaw(require("os").homedir(), ["setup", "--status"]);
  if (!r.ok || r.stdout.trim() !== "not done") return;
  const a = await vscode.window.showInformationMessage("Set up Ehiko: choose a recovery password and a password, and pick where backups go.", "Set up", "Later", "Don't ask again");
  if (a === "Set up") vscode.commands.executeCommand("ehiko.setup");
  if (a === "Set up" || a === "Don't ask again") context.globalState.update("ehiko.setupOffered", true);
}

async function bringBackFlow() {
  const all = backups();
  if (!all.length) return vscode.window.showInformationMessage("There are no backups yet. ehiko keeps one for each project on this computer after you save.");
  const c = await vscode.window.showQuickPick(all.map(b => ({ label: b.name, description: `saved ${ago(b.time)}`, detail: b.origin + (hasProject(b.origin) ? "" : "  (the folder is gone)"), b })), { placeHolder: "Which project do you want to bring back?" });
  if (!c) return;
  let into = c.b.origin;
  if (hasProject(into)) {
    const u = await vscode.window.showOpenDialog({ canSelectFolders: true, canSelectFiles: false, openLabel: "Bring it back here", title: "The project is still in its folder. Choose an empty folder for a second copy." });
    if (!u || !u.length) return;
    into = u[0].fsPath;
  }
  return bringBack(c.b, into);
}

function folderForNew() {
  const f = vscode.workspace.workspaceFolders;
  if (!f || !f.length) {
    vscode.window.showInformationMessage("Open a folder first.", "Open Folder").then(a => a && vscode.commands.executeCommand("vscode.openFolder"));
    return null;
  }
  return f[0].uri.fsPath;
}

async function showCode(out) {
  const m = out.match(/ehiko join ([a-z]+-[a-z]+-[a-z]+-\d{4})/);
  if (!m) {
    const line = out.match(/ehiko join (\S+)/);
    if (line) {
      const a = await vscode.window.showInformationMessage(`Send your teammate this line: ehiko join ${line[1]}`, "Copy");
      if (a) vscode.env.clipboard.writeText(`ehiko join ${line[1]}`);
    }
    return;
  }
  const code = m[1];
  const hinted = (out.match(/ehiko:\/\/join\/(\S+@\S+)/) || [])[1];
  const link = `ehiko://join/${hinted || code}`;
  const a = await vscode.window.showInformationMessage(`Invite ready: ${code}${hinted ? " — the link also works from other networks" : ""}. Your teammate picks “ehiko: Join a team with a code” and pastes it.`, "Copy link", "Copy code");
  if (a === "Copy code") vscode.env.clipboard.writeText(hinted || code);
  if (a === "Copy link") vscode.env.clipboard.writeText(link);
  if (a) vscode.window.setStatusBarMessage("$(check) ehiko: copied", 3000);
}

const GRAPH_COLORS = ["#4b9fe1", "#e1784b", "#3bb273", "#c86bd8", "#e1c14b", "#e15b6b", "#4bd1c4", "#9a8cf0"];

function graphHtml(webview, nonce) {
  return `<!DOCTYPE html><html><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'nonce-${nonce}'; script-src 'nonce-${nonce}';">
<style nonce="${nonce}">
body{margin:0;font:13px var(--vscode-font-family);color:var(--vscode-foreground);background:var(--vscode-editor-background);display:grid;grid-template-columns:minmax(0,1.4fr) minmax(280px,1fr);height:100vh}
#list{overflow:auto;border-right:1px solid var(--vscode-panel-border)}
.row{display:flex;align-items:center;height:28px;cursor:pointer;padding-right:10px;white-space:nowrap}
.row:hover{background:var(--vscode-list-hoverBackground)}
.row.sel{background:var(--vscode-list-activeSelectionBackground);color:var(--vscode-list-activeSelectionForeground)}
.row svg{flex:none}
.title{overflow:hidden;text-overflow:ellipsis;flex:1}
.lab{font-size:11px;padding:1px 6px;margin-left:6px;border-radius:8px;background:var(--vscode-badge-background);color:var(--vscode-badge-foreground)}
.lab.srv{background:transparent;border:1px solid var(--vscode-badge-background);color:inherit}
.id{font-family:var(--vscode-editor-font-family);opacity:.7;margin-left:10px;font-size:12px}
#side{overflow:auto;padding:14px 16px}
#side h2{font-size:15px;margin:0 0 6px}
#side .meta{opacity:.75;font-family:var(--vscode-editor-font-family);font-size:12px;margin-bottom:10px;word-break:break-all}
#side button{font:inherit;color:var(--vscode-button-foreground);background:var(--vscode-button-background);border:0;padding:5px 10px;margin:0 6px 6px 0;cursor:pointer;border-radius:2px}
#side button.sec{background:var(--vscode-button-secondaryBackground);color:var(--vscode-button-secondaryForeground)}
#side button:hover{filter:brightness(1.1)}
.file{display:flex;gap:8px;padding:3px 0;cursor:pointer}
.file:hover{text-decoration:underline}
.k{font-size:11px;width:16px;text-align:center;font-weight:700}
.k.added{color:var(--vscode-gitDecoration-addedResourceForeground)}.k.changed{color:var(--vscode-gitDecoration-modifiedResourceForeground)}.k.removed{color:var(--vscode-gitDecoration-deletedResourceForeground)}
.empty{opacity:.7;padding:16px}
:focus-visible{outline:1px solid var(--vscode-focusBorder)}
</style></head><body>
<div id="list" role="listbox" aria-label="History" tabindex="0"></div>
<div id="side" aria-live="polite"><p class="empty">Pick a version to see what it changed.</p></div>
<script nonce="${nonce}">
const vscode = acquireVsCodeApi();
const COLORS = ${JSON.stringify(GRAPH_COLORS)};
const W = 16, H = 28, R = 4;
let data = [], selected = -1;
function el(t, a, ...k) { const e = document.createElement(t); for (const [x, y] of Object.entries(a || {})) { if (x === "on") for (const [ev, f] of Object.entries(y)) e.addEventListener(ev, f); else if (x === "text") e.textContent = y; else e.setAttribute(x, y); } for (const c of k) if (c != null) e.append(c); return e; }
function svgEl(t, a) { const e = document.createElementNS("http://www.w3.org/2000/svg", t); for (const [x, y] of Object.entries(a)) e.setAttribute(x, y); return e; }
function layout(commits) {
  const lanes = [], rows = [];
  for (const c of commits) {
    let lane = lanes.indexOf(c.id);
    if (lane < 0) { lane = lanes.indexOf(null); if (lane < 0) { lane = lanes.length; lanes.push(null); } }
    const before = lanes.slice();
    const merging = [];
    for (let i = 0; i < lanes.length; i++) if (i !== lane && lanes[i] === c.id) { merging.push(i); lanes[i] = null; }
    lanes[lane] = c.parents[0] || null;
    const forks = [];
    for (const p of c.parents.slice(1)) {
      let j = lanes.indexOf(p);
      if (j < 0) { j = lanes.indexOf(null); if (j < 0 || j === lane) { j = lanes.length; lanes.push(null); } lanes[j] = p; }
      forks.push(j);
    }
    while (lanes.length && lanes[lanes.length - 1] === null) lanes.pop();
    rows.push({ lane, before, after: lanes.slice(), merging, forks });
  }
  return rows;
}
function draw(row, width) {
  const s = svgEl("svg", { width, height: H, "aria-hidden": "true" });
  const x = i => i * W + W / 2, mid = H / 2;
  row.before.forEach((id, i) => { if (id !== null && i !== row.lane && !row.merging.includes(i)) s.append(svgEl("line", { x1: x(i), y1: 0, x2: x(i), y2: mid, stroke: COLORS[i % COLORS.length], "stroke-width": 2 })); });
  if (row.before[row.lane] !== undefined && row.before[row.lane] !== null) s.append(svgEl("line", { x1: x(row.lane), y1: 0, x2: x(row.lane), y2: mid, stroke: COLORS[row.lane % COLORS.length], "stroke-width": 2 }));
  row.merging.forEach(i => s.append(svgEl("path", { d: \`M\${x(i)} 0 C \${x(i)} \${mid * .6}, \${x(row.lane)} \${mid * .4}, \${x(row.lane)} \${mid}\`, stroke: COLORS[i % COLORS.length], "stroke-width": 2, fill: "none" })));
  row.after.forEach((id, i) => { if (id === null) return; const fromNode = i === row.lane || row.forks.includes(i); const sx = fromNode ? x(row.lane) : x(i); if (fromNode && i !== row.lane) s.append(svgEl("path", { d: \`M\${x(row.lane)} \${mid} C \${x(row.lane)} \${mid + 8}, \${x(i)} \${mid + 4}, \${x(i)} \${H}\`, stroke: COLORS[i % COLORS.length], "stroke-width": 2, fill: "none" })); else s.append(svgEl("line", { x1: sx, y1: mid, x2: x(i), y2: H, stroke: COLORS[i % COLORS.length], "stroke-width": 2 })); });
  s.append(svgEl("circle", { cx: x(row.lane), cy: mid, r: row.head ? R + 1.5 : R, fill: row.head ? "var(--vscode-editor-background)" : COLORS[row.lane % COLORS.length], stroke: COLORS[row.lane % COLORS.length], "stroke-width": row.head ? 3 : 1.5 }));
  return s;
}
function render() {
  const list = document.getElementById("list");
  list.replaceChildren();
  if (!data.length) { list.append(el("p", { class: "empty", text: "Nothing saved yet." })); return; }
  const rows = layout(data);
  const maxLanes = Math.max(1, ...rows.map(r => Math.max(r.before.length, r.after.length, r.lane + 1)));
  const width = Math.min(maxLanes, 12) * W + 6;
  data.forEach((c, i) => {
    rows[i].head = c.head;
    const r = el("div", { class: "row" + (i === selected ? " sel" : ""), role: "option", "aria-selected": String(i === selected), on: { click: () => select(i) } }, draw(rows[i], width), el("span", { class: "title", text: c.title || "(no title)" }));
    for (const l of c.labels) r.append(el("span", { class: "lab" + (l.startsWith("server/") || l.startsWith("proposed") ? " srv" : ""), text: l }));
    r.append(el("span", { class: "id", text: c.short }));
    list.append(r);
  });
}
function select(i) { selected = i; render(); vscode.postMessage({ type: "select", id: data[i].id, parent: data[i].parents[0] || null }); }
document.getElementById("list").addEventListener("keydown", e => {
  if (e.key === "ArrowDown" && selected < data.length - 1) { select(selected + 1); e.preventDefault(); }
  if (e.key === "ArrowUp" && selected > 0) { select(selected - 1); e.preventDefault(); }
});
window.addEventListener("message", ev => {
  const m = ev.data;
  if (m.type === "data") { data = m.history; selected = Math.min(selected, data.length - 1); render(); }
  if (m.type === "files") {
    const c = data.find(x => x.id === m.id); if (!c) return;
    const side = document.getElementById("side");
    side.replaceChildren(el("h2", { text: c.title || "(no title)" }), el("div", { class: "meta", text: "version " + c.short + " · change " + c.change + (c.parents.length > 1 ? " · combines two lines of work" : "") }));
    if (c.description) side.append(el("p", { text: c.description }));
    side.append(el("div", {},
      el("button", { text: "Compare with my files", on: { click: () => vscode.postMessage({ type: "action", action: "compare", id: c.id }) } }),
      el("button", { class: "sec", text: "Open all changes", on: { click: () => vscode.postMessage({ type: "action", action: "all", id: c.id, parent: c.parents[0] || null }) } }),
      el("button", { class: "sec", text: "Take this change back", on: { click: () => vscode.postMessage({ type: "action", action: "reverse", id: c.id }) } }),
      el("button", { class: "sec", text: "Copy into current", on: { click: () => vscode.postMessage({ type: "action", action: "copy", id: c.id }) } })));
    side.append(el("h2", { text: m.files.length + " file" + (m.files.length === 1 ? "" : "s") + " changed" }));
    for (const f of m.files) side.append(el("div", { class: "file", tabindex: "0", role: "button", on: { click: () => vscode.postMessage({ type: "diff", from: c.parents[0] || null, to: c.id, path: f.path, kind: f.kind }), keydown: e => { if (e.key === "Enter") e.target.click(); } } }, el("span", { class: "k " + f.kind, text: { added: "A", changed: "M", removed: "D" }[f.kind] }), el("span", { text: f.path })));
  }
});
vscode.postMessage({ type: "ready" });
</script></body></html>`;
}

let graphPanel = null;

async function openGraph(arg) {
  const p = pick(arg);
  if (!p) return act(null);
  if (graphPanel) {
    graphPanel.reveal();
  } else {
    graphPanel = vscode.window.createWebviewPanel("ehikoGraph", `History — ${p.name()}`, vscode.ViewColumn.Active, { enableScripts: true, retainContextWhenHidden: true });
    graphPanel.project = p;
    const nonce = [...Array(24)].map(() => Math.random().toString(36)[2]).join("");
    graphPanel.webview.html = graphHtml(graphPanel.webview, nonce);
    graphPanel.onDidDispose(() => { graphPanel = null; });
    graphPanel.webview.onDidReceiveMessage(async m => {
      const proj = graphPanel.project;
      if (m.type === "ready") return sendGraph();
      if (m.type === "select") {
        const files = (await json(proj.root, ["api", "changes", m.parent || "-", m.id])) || [];
        graphPanel.webview.postMessage({ type: "files", id: m.id, files });
      }
      if (m.type === "diff") openVersionDiff(proj, m.from, m.to, m.path, m.kind);
      if (m.type === "action") {
        if (m.action === "compare") {
          const files = (await json(proj.root, ["api", "changes", m.id, "working"])) || [];
          openManyDiffs(proj, m.id, "working", files, `${m.id.slice(0, 8)} ↔ your files`);
        }
        if (m.action === "all") {
          const files = (await json(proj.root, ["api", "changes", m.parent || "-", m.id])) || [];
          openManyDiffs(proj, m.parent, m.id, files, `Changes in ${m.id.slice(0, 8)}`);
        }
        if (m.action === "reverse") reverseVersion({ project: proj, version: { id: m.id } });
        if (m.action === "copy") act(proj, ["copy-change", m.id], "Copying change");
      }
    });
  }
  graphPanel.project = p;
  graphPanel.title = `History — ${p.name()}`;
  sendGraph();
}

async function sendGraph() {
  if (!graphPanel) return;
  const h = (await json(graphPanel.project.root, ["api", "history", "400"])) || [];
  graphPanel.webview.postMessage({ type: "data", history: h });
}

async function needsClean(p, what) {
  await saveEditors(p);
  await p.refresh(true);
  const n = p.state ? p.state.changes.length : 0;
  if (!n) return true;
  const a = await vscode.window.showWarningMessage(`You have ${n} unsaved change${n === 1 ? "" : "s"}. To ${what}, ehiko first keeps them as a version on this computer, so nothing is lost.`, { modal: true }, "Keep them, then continue");
  if (a !== "Keep them, then continue") return false;
  const r = await act(p, ["record", `work in progress before I ${what}`], "Keeping your changes");
  return r.ok;
}

async function reverseVersion(arg) {
  const p = pick(arg);
  const v = arg.version;
  const ok = await vscode.window.showWarningMessage(`Take back the change in ${v.id.slice(0, 8)}${v.title ? ` (“${v.title}”)` : ""}? This makes a new version that undoes it — the original stays in the history.`, { modal: true }, "Take it back");
  if (!ok || !(await needsClean(p, "take a change back"))) return;
  const r = await act(p, ["reverse", v.id], "Taking the change back");
  if (r.ok) vscode.window.showInformationMessage(`Took back “${v.title || v.id.slice(0, 8)}”. Your files are updated; Undo brings it back.`);
}

async function joinFlow(prefilled) {
  const where = folderForNew();
  if (!where) return;
  let code = typeof prefilled === "string" ? prefilled : await vscode.window.showInputBox({ prompt: "The invite code or link you were sent", placeHolder: "tiger-maple-river-4821  or  ehiko://join/…", ignoreFocusOut: true });
  if (!code) return;
  const args = ["join", code.trim()];
  const name = await askName("Your name on the team");
  if (!name) return;
  const pw = await askPassword("Choose a password (at least 8 characters) — you'll use it to log in on other computers");
  if (!pw) return;
  const env = { EHIKO_ACCOUNT: name, EHIKO_PASSWORD: pw };
  const attempt = () => vscode.window.withProgress({ location: vscode.ProgressLocation.Notification, title: "Looking for the team…" }, () => run(where, [...args, "--no-wait"], env));
  let r = await attempt();
  if (!r.ok && /couldn't find the team/.test(r.out)) {
    const relay = await vscode.window.showInputBox({ prompt: "Couldn't find the team. Ask for the full invite link (it has an @ in it) — or, if the team uses a relay, enter its address.", placeHolder: "relay.example.com:7071", ignoreFocusOut: true });
    if (!relay) return vscode.window.showErrorMessage(firstLine(r.out.replace(/^ehiko:\s*/, ""), "Couldn't find the team."));
    args.push("--relay", relay.trim());
    r = await attempt();
  }
  output.appendLine(`$ ehiko join [code] --no-wait\n${r.out.trimEnd()}`);
  if (!r.ok) return vscode.window.showErrorMessage(firstLine(r.out.replace(/^ehiko:\s*/, ""), "Couldn't join."), "Show details").then(x => x && output.show());
  if (!/you're in/.test(r.out)) {
    r = await vscode.window.withProgress({ location: vscode.ProgressLocation.Notification, title: `Asked to join. Waiting for the team to let you in — they'll see a “Let ${name} in” button (or run: ehiko admit ${name})`, cancellable: true }, async (_, token) => {
      while (!token.isCancellationRequested) {
        await new Promise(res => setTimeout(res, 4000));
        if (token.isCancellationRequested) break;
        const x = await run(where, [...args, "--no-wait"], env);
        if (/you're in/.test(x.out) || !x.ok) return x;
      }
      return null;
    });
    if (!r) return vscode.window.showInformationMessage("Stopped waiting. Run “ehiko: Join a team with a code” again later with the same code — it picks up where you left off.");
    output.appendLine(r.out.trimEnd());
    if (!r.ok) return vscode.window.showErrorMessage(firstLine(r.out.replace(/^ehiko:\s*/, ""), "Couldn't join."));
  }
  const m = r.out.match(/the project is in (.+)/);
  const dir = m ? m[1].trim() : null;
  const msg = dir ? `You're in! The project is in ${dir}. Keep your recovery password or recovery words somewhere safe.` : lastLines(r.out, 2);
  const a = await vscode.window.showInformationMessage(msg, ...(dir ? ["Open it", "Add to workspace"] : []));
  if (dir && a === "Open it") vscode.commands.executeCommand("vscode.openFolder", vscode.Uri.file(dir));
  if (dir && a === "Add to workspace") vscode.workspace.updateWorkspaceFolders((vscode.workspace.workspaceFolders || []).length, 0, { uri: vscode.Uri.file(dir) });
  await discover();
}

function installCommand() {
  const base = cfg("downloadBase");
  return process.platform === "win32" ? `powershell -NoProfile -ExecutionPolicy Bypass -Command "irm ${base}/install.ps1 | iex"` : `curl -fsSL ${base}/install.sh | sh`;
}

let askedDownload = false;

async function checkInstalled() {
  const r = await run(process.cwd(), ["version"]);
  missingFlag = !r.ok;
  await setContext("ehiko.missing", !r.ok);
  await setContext("ehiko.ready", r.ok);
  const folder = (vscode.workspace.workspaceFolders || [])[0];
  if (!r.ok && !askedDownload) {
    askedDownload = true;
    vscode.window.showInformationMessage("ehiko needs its program to work. Download it now?", "Download ehiko", "I already have it").then(a => {
      if (a === "Download ehiko") vscode.commands.executeCommand("ehiko.download");
      if (a === "I already have it") vscode.commands.executeCommand("ehiko.setPath");
    });
  }
  return r.ok;
}

function activate(context) {
  extContext = context;
  storageDir = context.globalStorageUri ? context.globalStorageUri.fsPath : null;
  output = vscode.window.createOutputChannel("ehiko");
  context.subscriptions.push(output);
  statusItems.sync = vscode.window.createStatusBarItem("ehiko.sync", vscode.StatusBarAlignment.Left, 49);
  statusItems.sync.name = "ehiko sync";
  statusItems.reviews = vscode.window.createStatusBarItem("ehiko.reviews", vscode.StatusBarAlignment.Left, 48);
  statusItems.reviews.name = "ehiko reviews";
  statusItems.reviews.command = "ehiko.reviews.focus";
  statusItems.team = vscode.window.createStatusBarItem("ehiko.team", vscode.StatusBarAlignment.Left, 47);
  statusItems.team.name = "ehiko waiting to join";
  statusItems.team.command = "ehiko.team.focus";
  statusItems.flow = vscode.window.createStatusBarItem("ehiko.flow", vscode.StatusBarAlignment.Left, 50);
  statusItems.flow.name = "ehiko workflow";
  statusItems.flow.command = "ehiko.dashboard";
  statusItems.lock = vscode.window.createStatusBarItem("ehiko.lock", vscode.StatusBarAlignment.Left, 51);
  statusItems.lock.name = "ehiko locked";
  statusItems.lock.text = "$(lock) ehiko locked";
  statusItems.lock.tooltip = "Click to type your password and unlock Ehiko";
  statusItems.lock.command = "ehiko.unlock";
  context.subscriptions.push(statusItems.sync, statusItems.reviews, statusItems.team, statusItems.flow, statusItems.lock);
  panels.init({ act, json, run, openVersionDiff, openManyDiffs });
  review.init(context, { act, json, projects: () => projects });

  context.subscriptions.push(vscode.workspace.registerTextDocumentContentProvider("ehiko", {
    async provideTextDocumentContent(uri) {
      let q;
      try { q = JSON.parse(uri.query); } catch (e) { return ""; }
      if (q.ref === "-") return "";
      const r = await run(q.root, ["show", q.ref, uri.path.replace(/^\//, "")]);
      return r.ok ? r.stdout : "";
    }
  }));

  workView = new WorkView({ pick, json, openVersionDiff, palette, missing: () => missingFlag, unsaved: p => dirtyIn(p).map(d => rel(p.root, d.uri.fsPath)) });
  context.subscriptions.push(vscode.window.registerWebviewViewProvider("ehiko.work", workView, { webviewOptions: { retainContextWhenHidden: true } }));
  assistView = new AssistView({ pick, json, palette, run: (cwd, args, env) => run(cwd, args, { ...ollamaEnv(), ...(env || {}) }), ollamaEnv, act, refreshAll, whichEhiko, saveEditors, unsaved: p => dirtyIn(p).length, get workView() { return workView; } });
  context.subscriptions.push(vscode.window.registerWebviewViewProvider("ehiko.assistant", assistView, { webviewOptions: { retainContextWhenHidden: true } }));
  trees.reviews = new Tree("ehiko.reviews", reviewsChildren);
  trees.ideas = new Tree("ehiko.ideas", ideasChildren);
  trees.team = new Tree("ehiko.team", teamChildren);
  trees.issues = new Tree("ehiko.issues", issuesChildren);

  const cmd = (id, fn) => context.subscriptions.push(vscode.commands.registerCommand(id, fn));
  cmd("ehiko.refresh", async () => { await discover(); sendGraph(); });
  cmd("ehiko.save", async arg => {
    const p = pick(arg);
    if (!p) return act(null);
    let msg = p.scm.inputBox.value.trim();
    if (!msg && p.state && (p.state.changes.length || p.state.merging)) {
      msg = ((await vscode.window.showInputBox({ prompt: "What did you change?", ignoreFocusOut: true })) || "").trim();
      if (!msg) return;
    }
    const r = await act(p, msg ? ["save", msg] : ["save"], "Saving");
    if (r.ok) { p.scm.inputBox.value = ""; sendGraph(); }
  });
  cmd("ehiko.saveLocal", async arg => {
    const p = pick(arg);
    if (!p) return act(null);
    const msg = p.scm.inputBox.value.trim() || ((await vscode.window.showInputBox({ prompt: "What did you change? (saved on this computer only)" })) || "").trim();
    if (!msg) return;
    const r = await act(p, ["record", msg], "Saving");
    if (r.ok) p.scm.inputBox.value = "";
  });
  cmd("ehiko.amend", async arg => {
    const p = pick(arg);
    if (!p) return act(null);
    const last = p.state && p.state.history[0];
    const msg = ((await vscode.window.showInputBox({ prompt: "Change the last save — new description", value: p.scm.inputBox.value.trim() || (last ? last.title : "") })) || "").trim();
    if (!msg) return;
    const r = await act(p, ["record", msg, "--amend"], "Updating the last save");
    if (r.ok) p.scm.inputBox.value = "";
  });
  cmd("ehiko.sync", arg => act(pick(arg), ["sync"], "Syncing"));
  cmd("ehiko.share", arg => act(pick(arg), ["share"], "Sharing"));
  cmd("ehiko.undo", async arg => {
    const p = pick(arg);
    const ok = await vscode.window.showWarningMessage("Undo your last ehiko action?", { modal: true, detail: "Undoing a save takes the version away but keeps your edits in the files — you'll be asked if you want those gone too." }, "Undo");
    if (!ok) return;
    let r = await act(p, ["undo"], "Undoing", { quietError: true });
    if (!r.ok && /--force/.test(r.out)) {
      const name = (r.out.match(/since `([^`]+)`/) || [])[1] || "that action";
      const go = await vscode.window.showWarningMessage(`Your files changed after “${name}”. Undo it anyway?`, { modal: true, detail: "The files it touched go back to how they were before it, replacing the edits you made since. Save your edits first if you want to keep them." }, "Undo anyway");
      if (go !== "Undo anyway") return;
      r = await act(p, ["undo", "--force"], "Undoing");
    } else if (!r.ok) {
      vscode.window.showErrorMessage(firstLine(r.out.replace(/^ehiko:\s*/, ""), "Couldn't undo"));
    }
    if (!r.ok) return;
    const what = (r.out.match(/undid:\s*(.+)/) || [])[1] || "your last action";
    const saved = /^(record|save|amend|commit)/.test(what);
    if (saved && p.state && p.state.changes.length) await act(p, ["discard"], "Putting your files back", { quiet: true });
    await syncOpenEditors(p);
    vscode.window.setStatusBarMessage(`$(check) ehiko: undid ${what.replace(/^\w+:\s*/, "")}${saved ? " · Undo again to get the edits back" : ""}`, 8000);
  });
  cmd("ehiko.chooseColors", async () => {
    const items = Object.entries(PALETTES).map(([id, v]) => ({ label: v.label, description: v.accent ? v.accent : "uses your VS Code colors", id }));
    items.push({ label: "$(symbol-color) Custom colors…", description: "pick your own in Settings", id: "custom" });
    const qp = vscode.window.createQuickPick();
    qp.items = items;
    qp.placeholder = "ehiko colors — move through the list to preview";
    const cur = cfg("palette") || "theme";
    qp.activeItems = items.filter(i => i.id === cur);
    qp.onDidChangeActive(a => { if (a[0] && a[0].id !== "custom") { previewPalette = a[0].id; pushPalette(); } });
    qp.onDidAccept(async () => {
      const c = qp.selectedItems[0] || qp.activeItems[0];
      previewPalette = null;
      qp.hide();
      if (!c) return pushPalette();
      if (c.id === "custom") {
        pushPalette();
        return vscode.commands.executeCommand("workbench.action.openSettings", "ehiko.accentColor ehiko.teamColor");
      }
      await vscode.workspace.getConfiguration("ehiko").update("palette", c.id, vscode.ConfigurationTarget.Global);
      pushPalette();
    });
    qp.onDidHide(() => { if (previewPalette) { previewPalette = null; pushPalette(); } qp.dispose(); });
    qp.show();
  });
  context.subscriptions.push(vscode.workspace.onDidChangeConfiguration(e => {
    if (e.affectsConfiguration("ehiko.palette") || e.affectsConfiguration("ehiko.accentColor") || e.affectsConfiguration("ehiko.teamColor")) pushPalette();
  }));
  cmd("ehiko.moreActions", async () => {
    const p = pick();
    if (!p || !p.state) return act(null);
    const t = p.state.team;
    const items = [
      t && { label: "$(save-as) Save, don't share", command: "ehiko.saveLocal" },
      { label: "$(edit) Change the last save", command: "ehiko.amend" },
      p.state.ideas.some(i => !i.current) && { label: "$(git-merge) Bring an idea in", command: "ehiko.combineIdea" },
      t && { label: "$(person-add) Invite someone", command: "ehiko.invite" },
      t && { label: "$(type-hierarchy) Team org chart", command: "ehiko.teamChart" },
      { label: "$(eye-closed) Ignored files", command: "ehiko.editIgnore" },
      { label: "$(symbol-color) Colors", command: "ehiko.chooseColors" },
      { label: "$(question) Take the tour", command: "ehiko.tour" }
    ].filter(Boolean);
    const c = await vscode.window.showQuickPick(items, { placeHolder: "ehiko" });
    if (c) vscode.commands.executeCommand(c.command, p);
  });
  cmd("ehiko.installFromSource", async () => {
    let dir = null;
    for (const f of vscode.workspace.workspaceFolders || []) {
      for (const d of [f.uri.fsPath, path.dirname(f.uri.fsPath)]) {
        try {
          if (/^\s*name\s*=\s*"ehiko"/m.test(fs.readFileSync(path.join(d, "Cargo.toml"), "utf8"))) { dir = d; break; }
        } catch (e) {}
      }
      if (dir) break;
    }
    if (!dir) {
      const pickd = await vscode.window.showOpenDialog({ canSelectFiles: false, canSelectFolders: true, title: "Choose the ehiko source folder (the one with Cargo.toml)" });
      if (!pickd || !pickd[0]) return;
      dir = pickd[0].fsPath;
      if (!fs.existsSync(path.join(dir, "Cargo.toml"))) return vscode.window.showErrorMessage("That folder has no Cargo.toml — choose the folder you unzipped ehiko into.");
    }
    const term = vscode.window.createTerminal({ name: "ehiko install", cwd: dir });
    term.show();
    term.sendText("cargo install --path .");
    const a = await vscode.window.showInformationMessage("Building and installing ehiko in the terminal below. When it says “Installed”, reload VS Code so it picks up the new version.", "Reload now");
    if (a === "Reload now") vscode.commands.executeCommand("workbench.action.reloadWindow");
  });
  cmd("ehiko.restoreVersion", async arg => {
    const p = pick(arg);
    const v = arg.version;
    const files = arg.paths || [];
    const label = v.title ? `“${v.title}”` : v.id.slice(0, 8);
    const ok = await vscode.window.showWarningMessage(files.length ? `Put ${files.length === 1 ? files[0] : files.length + " files"} back to how ${files.length === 1 ? "it was" : "they were"} in ${label}?` : `Put all your files back to how they were in ${label}?`, { modal: true, detail: "This shows up as changes — save to keep them. Undo brings your current files back." }, files.length ? "Restore" : "Go back");
    if (!ok) return;
    await saveEditors(p);
    act(p, ["restore", v.id, ...files], "Restoring");
  });
  cmd("ehiko.ignore", async (arg, many) => {
    const uris = (Array.isArray(many) && many.length ? many : [arg]).map(x => (x && x.resourceUri) || x).filter(x => x && x.fsPath);
    if (!uris.length) return;
    const p = projectFor(uris[0].fsPath);
    if (!p) return vscode.window.showWarningMessage("That isn't inside an ehiko project.");
    const pats = uris.map(u => {
      const r = rel(p.root, u.fsPath);
      let dir = false;
      try { dir = fs.statSync(u.fsPath).isDirectory(); } catch (e) {}
      return dir ? r.replace(/\/?$/, "/") : r;
    }).filter(r => r && !r.startsWith(".."));
    if (!pats.length) return;
    act(p, ["ignore", ...pats], "Updating ignored files");
  });
  cmd("ehiko.editIgnore", async arg => {
    const p = pick(arg);
    if (!p) return act(null);
    const file = path.join(p.root, ".ehikoignore");
    if (!fs.existsSync(file)) fs.writeFileSync(file, "");
    const doc = await vscode.workspace.openTextDocument(file);
    await vscode.window.showTextDocument(doc);
    vscode.window.setStatusBarMessage("ehiko: one pattern per line, like node_modules/ or *.log — the same rules as .gitignore", 8000);
  });
  cmd("ehiko.idea", async arg => {
    const p = pick(arg);
    if (!p || !p.state) return act(null);
    const items = p.state.ideas.map(i => ({ label: (i.current ? "$(check) " : "$(git-branch) ") + i.name, description: i.current ? "you're here" : "", name: i.name, current: i.current }));
    items.unshift({ label: "$(add) Start a new idea…", value: "new" });
    const c = await vscode.window.showQuickPick(items, { placeHolder: "Switch to an idea, or start a new one" });
    if (!c || c.current) return;
    if (c.value === "new") {
      const n = await vscode.window.showInputBox({ prompt: "Name for the idea", placeHolder: "new-menu", validateInput: v => (/^[A-Za-z0-9._-]+$/.test(v) ? null : "Letters, digits, dots, dashes or underscores") });
      if (n) await act(p, ["idea", n], "Starting idea");
    } else await act(p, ["switch", c.name], "Switching");
    sendGraph();
  });
  cmd("ehiko.switchTo", async arg => { await act(pick(arg), ["switch", arg.idea], "Switching"); sendGraph(); });
  cmd("ehiko.combineIdea", async arg => {
    const p = pick(arg);
    if (!p || !p.state) return act(null);
    if (!arg || !arg.idea) {
      const others = p.state.ideas.filter(i => !i.current);
      if (!others.length) return vscode.window.showInformationMessage("There's no other idea to bring in.");
      const c = await vscode.window.showQuickPick(others.map(i => ({ label: "$(git-branch) " + i.name, name: i.name })), { placeHolder: `Bring which idea into ${p.state.branch}?` });
      if (!c) return;
      arg = { idea: c.name };
    }
    const ok = await vscode.window.showInformationMessage(`Bring “${arg.idea}” into ${p.state.branch}?`, { modal: true }, "Bring it in");
    if (ok) { await act(p, ["combine", arg.idea], "Combining"); sendGraph(); }
  });
  cmd("ehiko.deleteIdea", async arg => {
    const p = pick(arg);
    const ok = await vscode.window.showWarningMessage(`Delete the idea “${arg.idea}”? Its saved versions stay in the history.`, { modal: true }, "Delete");
    if (ok) { await act(p, ["branch", "--delete", arg.idea], "Deleting idea"); sendGraph(); }
  });
  cmd("ehiko.openChange", arg => openChange(arg && arg.change ? arg : { project: pick(arg), resourceUri: arg && arg.resourceUri }));
  cmd("ehiko.diffBetween", (p, from, to, file, kind) => openVersionDiff(p, from, to, file, kind));
  cmd("ehiko.openFile", (arg, ...more) => {
    const list = [arg, ...more].filter(x => x && x.resourceUri);
    for (const x of list) vscode.commands.executeCommand("vscode.open", x.resourceUri);
  });
  cmd("ehiko.discard", async (arg, ...more) => {
    const list = [arg, ...more].filter(x => x && x.resourceUri);
    if (!list.length) return;
    const p = pick(list[0]);
    const names = list.map(x => rel(p.root, x.resourceUri.fsPath));
    if (cfg("confirmDiscard")) {
      const ok = await vscode.window.showWarningMessage(`Throw away your changes to ${names.length === 1 ? names[0] : names.length + " files"}? “Undo last action” can bring them back.`, { modal: true }, "Throw away");
      if (!ok) return;
    }
    act(p, ["discard", ...names], "Throwing away changes");
  });
  cmd("ehiko.keepMine", arg => act(pick(arg), ["keep", "mine"], "Keeping mine"));
  cmd("ehiko.keepTheirs", arg => act(pick(arg), ["keep", "theirs"], "Keeping theirs"));
  cmd("ehiko.keepBoth", arg => act(pick(arg), ["keep", "both"], "Keeping both"));
  cmd("ehiko.approve", arg => act(pick(arg), ["approve", String(arg.proposal.n)], "Approving"));
  cmd("ehiko.like", arg => act(pick(arg), ["like", String(arg.proposal.n)], "Liking"));
  cmd("ehiko.comment", async arg => {
    const text = await vscode.window.showInputBox({ prompt: `Comment on #${arg.proposal.n} ${arg.proposal.title} — posted anonymously`, ignoreFocusOut: true });
    if (text && text.trim()) act(pick(arg), ["comment", String(arg.proposal.n), text.trim()], "Commenting");
  });
  cmd("ehiko.runChecks", async arg => {
    if (!arg || !arg.proposal) return;
    const go = await vscode.window.showWarningMessage(`Run the team's checks on #${arg.proposal.n}? This runs the proposal's code on this computer. The result is posted anonymously.`, { modal: true }, "Run checks");
    if (go === "Run checks") act(pick(arg), ["check", String(arg.proposal.n), "--yes"], "Running checks");
  });
  cmd("ehiko.newIssue", async arg => {
    const p = pick(arg);
    const title = await vscode.window.showInputBox({ prompt: "Issue title — posted anonymously", placeHolder: "Saving fails on Windows", ignoreFocusOut: true });
    if (!title || !title.trim()) return;
    const body = await vscode.window.showInputBox({ prompt: "Details (optional)", ignoreFocusOut: true });
    const args = ["issue", "new", title.trim()];
    if (body && body.trim()) args.push("--body", body.trim());
    act(p, args, "Opening the issue");
  });
  cmd("ehiko.issueComment", async arg => {
    const it = await issueArgs(arg);
    if (!it) return;
    const text = await vscode.window.showInputBox({ prompt: `Comment on #${it.n} ${it.title} — posted anonymously`, ignoreFocusOut: true });
    if (text && text.trim()) act(it.p, ["issue", "comment", String(it.n), text.trim()], "Commenting");
  });
  cmd("ehiko.closeIssue", async arg => {
    const it = await issueArgs(arg);
    if (it) act(it.p, ["issue", "close", String(it.n)], "Closing the issue");
  });
  cmd("ehiko.reopenIssue", async arg => {
    const it = arg && arg.issue ? { p: pick(arg), n: arg.issue.n } : null;
    if (it) act(it.p, ["issue", "reopen", String(it.n)], "Reopening the issue");
  });
  cmd("ehiko.openProposal", async arg => {
    const p = pick(arg);
    const t = p.state.team;
    const files = (await json(p.root, ["api", "changes", t.main_full || "-", arg.proposal.full])) || [];
    openManyDiffs(p, t.main_full, arg.proposal.full, files, `#${arg.proposal.n} ${arg.proposal.title}`);
  });
  cmd("ehiko.compareVersion", async arg => {
    const p = pick(arg);
    const files = (await json(p.root, ["api", "changes", arg.version.id, "working"])) || [];
    openManyDiffs(p, arg.version.id, "working", files, `${arg.version.short} ↔ your files`);
  });
  cmd("ehiko.reverseVersion", arg => reverseVersion(arg));
  cmd("ehiko.copyVersion", async arg => {
    const p = pick(arg);
    if (!(await needsClean(p, "copy a change in"))) return;
    act(p, ["copy-change", arg.version.id], "Copying change");
  });
  cmd("ehiko.admit", arg => act(pick(arg), ["admit", arg.who], `Letting ${arg.who} in`));
  cmd("ehiko.vote", arg => act(pick(arg), ["vote", String(arg.voteN)], "Voting"));
  cmd("ehiko.fileHistory", async arg => {
    const uri = arg && arg.resourceUri ? arg.resourceUri : arg && arg.fsPath ? arg : vscode.window.activeTextEditor && vscode.window.activeTextEditor.document.uri;
    if (!uri) return;
    const p = projectFor(uri.fsPath);
    if (!p) return vscode.window.showInformationMessage("That file isn't in an ehiko project.");
    const file = rel(p.root, uri.fsPath);
    const h = (await json(p.root, ["api", "file-history", file])) || [];
    if (!h.length) return vscode.window.showInformationMessage(`${file} hasn't been saved yet.`);
    const c = await vscode.window.showQuickPick(h.map(v => ({ label: v.title || "(no title)", description: `${v.short} · ${v.kind}`, v })), { placeHolder: `History of ${file} — pick a version to see what changed` });
    if (c) openVersionDiff(p, c.v.parent, c.v.id, file, c.v.kind);
  });
  cmd("ehiko.graph", arg => openGraph(arg));
  cmd("ehiko.teamChart", async arg => {
    const p = pick(arg);
    if (!p) return act(null);
    panels.openOrg(p);
  });
  cmd("ehiko.dashboard", () => vscode.commands.executeCommand("ehiko.work.focus"));
  cmd("ehiko.invite", async arg => {
    const p = pick(arg);
    if (!p) return act(null);
    let env;
    if (!p.state || !p.state.team) {
      const ok = await vscode.window.showInformationMessage("Invite teammates? This computer starts hosting the team in the background, and you'll get a code to send.", { modal: true }, "Continue");
      if (!ok) return;
      const name = await askName("Your name on the team");
      if (!name) return;
      const pw = await askPassword("Choose a password (at least 8 characters)");
      if (!pw) return;
      env = { EHIKO_ACCOUNT: name, EHIKO_PASSWORD: pw };
    }
    const r = await act(p, ["invite"], "Making an invite code", { env, location: vscode.ProgressLocation.Notification, quiet: true });
    if (!r.ok) return;
    showCode(r.out);
  });
  cmd("ehiko.startHere", async () => {
    const where = folderForNew();
    if (!where) return;
    if (hasProject(where)) {
      await discover();
      const p = projectFor(where);
      if (!p || !p.state) {
        output.show();
        return vscode.window.showErrorMessage(`This folder has an ehiko project, but the extension couldn't read it with ${exe()}. Check that  ehiko version  in a terminal says ${require("./package.json").version} or newer, then reload VS Code.`);
      }
      vscode.commands.executeCommand("workbench.view.extension.ehiko");
      return vscode.window.showInformationMessage("Loaded the ehiko project in this folder. Your changes and history are in the ehiko panel. Ehiko doesn't use Git, so Git's \"Initialize Repository\" button isn't needed.");
    }
    if (sameDir(path.join(where, ".ehiko"), identityHome())) {
      const a = await vscode.window.showWarningMessage("This is your home folder, where ehiko keeps your identity. Open a folder for your project instead.", "Open Folder");
      if (a) vscode.commands.executeCommand("vscode.openFolder");
      return;
    }
    const old = backups().find(b => sameDir(b.origin, where));
    if (old) {
      const a = await vscode.window.showInformationMessage(`ehiko has a backup of the project that was in this folder, from ${ago(old.time)}. Bring it back?`, { modal: true }, "Bring it back", "Start a new project");
      if (!a) return;
      if (a === "Bring it back") return bringBack(old, where);
    }
    const c = await vscode.window.showQuickPick([
      { label: "Just me", detail: "No reviews needed. You can invite people later.", preset: "just-me" },
      { label: "Small team", detail: "Any teammate can approve a change.", preset: "small-team" },
      { label: "Company", detail: "2 approvals; admins decide team changes.", preset: "company" },
      { label: "Open source", detail: "Everyone votes on team changes.", preset: "open-source" }
    ], { placeHolder: "Who will work on this project? (you can change the rules later)" });
    if (!c) return;
    const r = await run(where, ["start", "--preset", c.preset]);
    output.appendLine(r.out.trimEnd());
    if (!r.ok) return vscode.window.showErrorMessage(firstLine(r.out.replace(/^ehiko:\s*/, ""), "Couldn't start the project."));
    await discover();
    const p = projectFor(where) || pick();
    if (p && p.state && p.state.changes.length) {
      const s = await act(p, ["save", "First version"], "Saving your files");
      if (!s.ok) return;
    }
    vscode.commands.executeCommand("workbench.view.extension.ehiko");
    const next = c.preset === "just-me" ? ["Open Source Control"] : ["Invite teammates", "Later"];
    vscode.window.showInformationMessage("Your ehiko project is ready.", ...next).then(a => {
      if (a === "Invite teammates") vscode.commands.executeCommand("ehiko.invite");
      if (a === "Open Source Control") vscode.commands.executeCommand("workbench.view.scm");
    });
  });
  cmd("ehiko.joinTeam", joinFlow);
  cmd("ehiko.bringBack", bringBackFlow);
  cmd("ehiko.unlock", () => locking.unlock(true));
  cmd("ehiko.lock", async () => {
    const r = await runRaw(require("os").homedir(), ["lock"]);
    vscode.window.setStatusBarMessage(`$(lock) ${firstLine(r.out, "locked")}`, 6000);
  });
  cmd("ehiko.setup", () => {
    const t = vscode.window.createTerminal({ name: "Ehiko setup" });
    t.show();
    t.sendText(`${JSON.stringify(exe())} setup`);
  });
  offerSetup(context);
  cmd("ehiko.practice", async () => {
    const where = folderForNew();
    if (!where) return;
    const out = await vscode.window.withProgress({ location: vscode.ProgressLocation.Notification, title: "Playing a practice team on this computer: Ana, Ben and Cleo review your change…" }, () => run(where, ["practice"]));
    const tour = out.out.split(/\nmade a practice project/)[0].trim();
    if (tour && output) {
      output.clear();
      output.appendLine(tour);
      output.show(true);
    }
    const m = out.out.match(/practice project in (\S+)/);
    if (!m) return vscode.window.showErrorMessage(firstLine(out.out, "Couldn't make a practice project."));
    const dir = path.join(where, m[1]);
    vscode.window.showInformationMessage(`Made a practice project in ${m[1]} — nothing in it is shared.`, "Open it", "Add to workspace").then(a => {
      if (a === "Open it") vscode.commands.executeCommand("vscode.openFolder", vscode.Uri.file(dir));
      if (a === "Add to workspace") vscode.workspace.updateWorkspaceFolders((vscode.workspace.workspaceFolders || []).length, 0, { uri: vscode.Uri.file(dir) });
    });
    discover();
  });
  cmd("ehiko.ask", async () => {
    const q = await vscode.window.showInputBox({ prompt: "What do you want to do?", placeHolder: "get back yesterday's version of a file" });
    if (!q) return;
    const p = pick();
    const r = await run(p ? p.root : process.cwd(), ["ask", q]);
    const lines = r.out.split("\n").map(l => l.trim()).filter(l => l && !/^suggestion/.test(l));
    const command = (lines.find(l => l.startsWith("ehiko ")) || "").trim();
    const why = lines.filter(l => l !== command).join(" ");
    const a = await vscode.window.showInformationMessage(command ? `${command} — ${why}` : r.out.trim(), ...(command ? ["Put it in a terminal", "Copy"] : []));
    if (a === "Copy") vscode.env.clipboard.writeText(command);
    if (a === "Put it in a terminal") {
      const term = vscode.window.createTerminal({ name: "ehiko", cwd: p ? p.root : undefined });
      term.show();
      term.sendText(command.replace(/^ehiko /, `"${exe()}" `), false);
    }
  });
  const showText = async (p, args, title) => {
    const r = await vscode.window.withProgress({ location: vscode.ProgressLocation.Notification, title }, () => run(p.root, args));
    const doc = await vscode.workspace.openTextDocument({ content: r.out, language: "plaintext" });
    vscode.window.showTextDocument(doc, { preview: true });
  };
  cmd("ehiko.access", arg => { const p = pick(arg); if (p) showText(p, ["access"], "Running the access review"); });
  cmd("ehiko.journal", async arg => {
    const p = pick(arg);
    if (!p) return;
    const v = await run(p.root, ["journal", "--verify"]);
    const l = await run(p.root, ["journal", "-n", "200"]);
    const doc = await vscode.workspace.openTextDocument({ content: v.out + "\n" + l.out, language: "plaintext" });
    vscode.window.showTextDocument(doc, { preview: true });
    if (!v.ok) vscode.window.showErrorMessage("The action journal failed its check — it may have been edited.");
  });
  cmd("ehiko.download", async () => {
    if (!storageDir) return vscode.window.showErrorMessage("VS Code didn't give the extension a place to keep ehiko.");
    try {
      const got = await vscode.window.withProgress({ location: vscode.ProgressLocation.Notification, title: "ehiko", cancellable: false }, progress => dl.download(storageDir, cfg("downloadUrl"), message => progress.report({ message })));
      if (assistView) assistView.status = null;
      vscode.window.setStatusBarMessage(`$(check) ehiko ${got.version} is ready`, 6000);
      if (await checkInstalled()) discover();
    } catch (e) {
      const a = await vscode.window.showErrorMessage(`Couldn't download ehiko: ${e.message}`, "Build it from source", "Choose ehiko…");
      if (a === "Build it from source") vscode.commands.executeCommand("ehiko.installFromSource");
      if (a === "Choose ehiko…") vscode.commands.executeCommand("ehiko.setPath");
    }
  });
  cmd("ehiko.install", () => {
    const term = vscode.window.createTerminal({ name: "Install ehiko" });
    term.show();
    term.sendText(installCommand(), false);
    vscode.window.showInformationMessage("Press Enter in the terminal to run the installer, then reload VS Code.", "Reload now").then(a => a && vscode.commands.executeCommand("workbench.action.reloadWindow"));
  });
  cmd("ehiko.setPath", async () => {
    const pickd = await vscode.window.showOpenDialog({ canSelectMany: false, title: "Where is the ehiko program?" });
    if (pickd && pickd[0]) {
      await vscode.workspace.getConfiguration("ehiko").update("path", pickd[0].fsPath, vscode.ConfigurationTarget.Global);
      if (assistView) assistView.status = null;
      if (await checkInstalled()) discover();
    }
  });
  cmd("ehiko.tour", () => vscode.commands.executeCommand("workbench.action.openWalkthrough", context.extension.id + "#ehiko.start", false));

  context.subscriptions.push(vscode.window.registerUriHandler({
    handleUri(uri) {
      const code = uri.path.replace(/^\//, "").replace(/^join\//, "");
      if (code) vscode.window.showInformationMessage(`Join the team with invite code ${code}?`, "Join").then(a => a && joinFlow(code));
    }
  }));

  let dirtyKey = "";
  context.subscriptions.push(vscode.workspace.onDidChangeTextDocument(e => {
    if (e.document.uri.scheme !== "file") return;
    const key = vscode.workspace.textDocuments.filter(d => d.isDirty).map(d => d.uri.fsPath).sort().join("|");
    if (key === dirtyKey) return;
    dirtyKey = key;
    if (workView) workView.refresh();
    if (assistView) assistView.refresh();
  }));
  context.subscriptions.push(vscode.window.onDidChangeActiveTextEditor(() => { if (assistView) assistView.refresh(); }));
  const watcher = vscode.workspace.createFileSystemWatcher("**/*");
  let timer;
  const soon = uri => {
    if (uri && /[\\/]\.ehiko([\\/]|$)/.test(uri.fsPath)) return;
    clearTimeout(timer);
    timer = setTimeout(() => refreshAll(true), 700);
  };
  watcher.onDidChange(soon);
  let found;
  watcher.onDidCreate(uri => {
    if (/[\\/]\.ehiko[\\/](format|keyring)$/.test(uri.fsPath)) { clearTimeout(found); found = setTimeout(() => discover(), 500); }
    soon(uri);
  });
  watcher.onDidDelete(soon);
  context.subscriptions.push(watcher);
  context.subscriptions.push(vscode.workspace.onDidChangeWorkspaceFolders(() => discover()));
  context.subscriptions.push(vscode.window.onDidChangeActiveTextEditor(() => { updateStatus(); }));
  const every = Math.max(10, cfg("refreshSeconds") || 30) * 1000;
  const iv = setInterval(() => (projects.length ? refreshAll() : discover()), every);
  context.subscriptions.push({ dispose: () => clearInterval(iv) });

  learnPathVersion().then(() => checkInstalled()).then(ok => { if (ok) discover(); });
}

function deactivate() {}

module.exports = { activate, deactivate, _test: { graphHtml, firstLine, hasProject, older, versionOf, needsConvert } };
