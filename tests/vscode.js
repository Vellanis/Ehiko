const Module = require("module");
const assert = require("assert");
const path = require("path");
const fs = require("fs");
const ext = path.join(__dirname, "..", "vscode");

const calls = { input: [], warn: [], error: [], info: [], status: [], docs: [], commands: [] };
const answers = { input: [], warn: [], quick: [], open: [] };
const fakeVscode = {
  window: {
    activeTextEditor: null,
    showInputBox: async o => { calls.input.push(o); return answers.input.shift(); },
    showWarningMessage: async (...a) => { calls.warn.push(a); return answers.warn.shift(); },
    showErrorMessage: async (...a) => { calls.error.push(a); },
    showInformationMessage: async (...a) => { calls.info.push(a); },
    setStatusBarMessage: (...a) => { calls.status.push(a); },
    showQuickPick: async () => answers.quick.shift(),
    showOpenDialog: async () => answers.open.shift(),
    showTextDocument: async d => { calls.docs.push(d); },
    withProgress: async (_o, f) => f()
  },
  workspace: { openTextDocument: async o => ({ ...o, uri: "untitled", getText: () => o.content, languageId: o.language }) },
  commands: { executeCommand: async (...a) => { calls.commands.push(a); } },
  env: { clipboard: { writeText: async () => {} } },
  ProgressLocation: { Notification: 15 },
  Uri: { file: f => ({ fsPath: f }) },
  TreeItem: class {}
};
const load = Module._load;
Module._load = function (req, ...rest) {
  if (req === "vscode") return fakeVscode;
  return load.call(this, req, ...rest);
};
const { AssistView, _test } = require(path.join(ext, "assistant"));

class Node {
  constructor(tag) {
    this.tagName = (tag || "#text").toUpperCase();
    this.attrs = {};
    this.children = [];
    this.listeners = {};
    this.style = { setProperty() {}, removeProperty() {} };
    this.value = "";
    this.text = "";
  }
  setAttribute(k, v) { this.attrs[k] = String(v); if (k === "checked") this.checked = true; if (k === "selected") this.selected = true; }
  getAttribute(k) { return k in this.attrs ? this.attrs[k] : null; }
  addEventListener(type, f) { (this.listeners[type] = this.listeners[type] || []).push(f); }
  append(...kids) { for (const k of kids) { if (k == null) continue; if (typeof k === "string") { const t = new Node(); t.text = k; this.children.push(t); } else this.children.push(k); } }
  replaceChildren(...kids) { this.children = []; this.append(...kids); }
  get textContent() { return this.tagName === "#TEXT" ? this.text : this.children.map(c => c.textContent).join(""); }
  set textContent(v) { this.children = []; const t = new Node(); t.text = String(v); this.children.push(t); }
  get classList() { return (this.attrs.class || "").split(/\s+/).filter(Boolean); }
  scrollIntoView() {}
  focus() {}
  all() { return [this, ...this.children.flatMap(c => c.all())]; }
  matches(sel) {
    return sel.split(",").some(one => {
      one = one.trim();
      if (one.startsWith(".")) return this.classList.includes(one.slice(1));
      const m = one.match(/^\[([\w-]+)="(.*)"\]$/);
      if (m) return this.attrs[m[1]] === m[2];
      return this.tagName === one.toUpperCase();
    });
  }
  querySelector(sel) { return this.all().slice(1).find(n => n.tagName !== "#TEXT" && n.matches(sel)) || null; }
  fire(type, extra) {
    const ev = { target: this, key: "", ctrlKey: false, metaKey: false, stopped: false, stopImmediatePropagation() { this.stopped = true; }, preventDefault() {}, ...(extra || {}) };
    for (const f of this.listeners[type] || []) { f(ev); if (ev.stopped) break; }
  }
}

function webview(js) {
  const app = new Node("main");
  const posted = [];
  let onMessage = null;
  let state;
  const document = {
    documentElement: new Node("html"),
    activeElement: null,
    createElement: t => new Node(t),
    getElementById: () => app,
    addEventListener() {}
  };
  const window = { addEventListener: (t, f) => { if (t === "message") onMessage = f; } };
  const api = { postMessage: m => posted.push(m), getState: () => state, setState: s => { state = s; } };
  new Function("acquireVsCodeApi", "document", "window", "setTimeout", js || _test.JS)(() => api, document, window, f => f());
  return { app, posted, send: data => onMessage({ data }) };
}

const text = n => n.textContent;
const find = (root, pred) => root.all().find(pred);
const button = (root, label) => find(root, n => n.tagName === "BUTTON" && text(n) === label);
const chipBox = (root, label) => { const c = find(root, n => n.tagName === "LABEL" && text(n) === label); return c && c.children.find(k => k.tagName === "INPUT"); };
const link = (root, label) => find(root, n => n.tagName === "A" && text(n) === label);

const data = {
  type: "data",
  status: { running: true, model: "llama3.2", models: ["llama3.2:latest", "qwen2.5-coder:7b"], installed: true, label: "local" },
  ai: { current: "studio", current_model: "coder", team_model: "coder", models: [{ name: "studio", label: "studio (coder on this computer)" }], permissions: { read: true, edit: true, propose: false, run: ["cargo test"] } },
  state: { changes: [], conflicts: [], team: { proposals: [{ n: 1, title: "Fix login", full: "abc" }] } },
  unsaved: 0,
  file: null
};

let passed = 0;
async function check(name, f) {
  try { await f(); passed++; console.log("  PASS  " + name); } catch (e) { console.error("  FAIL  " + name + "\n" + (e && e.stack || e)); process.exitCode = 1; }
}

(async () => {
  await check("the scripts inside each panel parse", async () => {
    for (const name of ["work", "assistant", "panels"]) {
      const t = require(path.join(ext, name))._test;
      for (const key of ["JS", "COMMON_JS", "ORG_JS"]) if (t[key]) new Function(t[key]);
    }
  });
  console.log("== the assistant panel");
  await check("shows models, the team's choice and the permission switches", () => {
    const w = webview();
    w.send(data);
    const all = text(w.app);
    for (const s of ["Let it work", "Read files", "Edit in a new idea", "Propose to the team", "Run: cargo test", "Allow a command…", "Your team agreed on coder (in use)"]) assert.ok(all.includes(s), s);
    const sel = find(w.app, n => n.tagName === "SELECT" && n.attrs["aria-label"] === "Model");
    const opts = sel.children.map(o => [o.value, text(o), !!o.selected]);
    assert.deepStrictEqual(opts.find(o => o[0] === "studio"), ["studio", "studio (coder on this computer)", true]);
    assert.ok(opts.some(o => o[0] === "__add") && opts.some(o => o[0] === "__pull"));
    assert.ok(!opts.find(o => o[0] === "llama3.2:latest")[2]);
    assert.strictEqual(chipBox(w.app, "Read files").checked, true);
    assert.ok(!chipBox(w.app, "Propose to the team").checked);
    assert.ok(button(w.app, "Review with several models"));
  });
  await check("switches send permission changes", () => {
    const w = webview();
    w.send(data);
    chipBox(w.app, "Propose to the team").fire("change", { target: { checked: true } });
    chipBox(w.app, "Run: cargo test").fire("change", { target: { checked: false } });
    assert.deepStrictEqual(w.posted.filter(m => m.type === "perm"), [{ type: "perm", what: "propose", on: true }, { type: "perm", what: "run", cmd: "cargo test", on: false }]);
    link(w.app, "Allow a command…").fire("click");
    assert.ok(w.posted.some(m => m.type === "allowRun"));
  });
  await check("tasks, swarms and reviews are sent with their text", () => {
    const w = webview();
    w.send(data);
    assert.ok(button(w.app, "Do it").attrs.disabled !== undefined);
    const box = find(w.app, n => n.tagName === "TEXTAREA" && n.attrs["aria-label"] === "Task");
    box.fire("input", { target: { value: "add a login test" } });
    w.send(data);
    button(w.app, "Do it").fire("click");
    assert.deepStrictEqual(w.posted.filter(m => m.type === "task").pop(), { type: "task", kind: "do", q: "add a login test" });
    assert.ok(text(w.app).includes("Working on it"));
    w.send({ type: "result", kind: "do", title: "Done · the change is in ai/add-a-login-test", text: "the assistant changed 1 file", idea: "ai/add-a-login-test" });
    button(w.app, "Use a swarm").fire("click");
    assert.strictEqual(w.posted.filter(m => m.type === "task").pop().kind, "swarm");
    w.send({ type: "result", kind: "swarm", title: "Done", text: "ok", idea: null });
    button(w.app, "Review with several models").fire("click");
    assert.deepStrictEqual(w.posted.filter(m => m.type === "task").pop(), { type: "task", kind: "review", n: 1 });
  });
  await check("a finished task links to its idea", () => {
    const w = webview();
    w.send(data);
    w.send({ type: "result", kind: "do", title: "Done · the change is in ai/x", text: "summary", idea: "ai/x" });
    for (const [label, how] of [["See the change", "compare"], ["Switch to it", "switch"], ["Take it", "combine"]]) {
      link(w.app, label).fire("click");
      assert.deepStrictEqual(w.posted.pop(), { type: "idea", how, name: "ai/x" });
    }
  });
  await check("choosing a model or adding a server", () => {
    const w = webview();
    w.send(data);
    const sel = find(w.app, n => n.tagName === "SELECT" && n.attrs["aria-label"] === "Model");
    sel.fire("change", { target: { value: "qwen2.5-coder:7b" } });
    assert.deepStrictEqual(w.posted.pop(), { type: "model", name: "qwen2.5-coder:7b" });
    sel.fire("change", { target: { value: "__add" } });
    assert.deepStrictEqual(w.posted.pop(), { type: "addServer" });
  });
  await check("without a model server it explains and offers to add one", () => {
    const w = webview();
    w.send({ ...data, status: { running: false, model: "llama3.2", models: [], error: "no model server at 127.0.0.1:11434" } });
    assert.ok(text(w.app).includes("Couldn't reach your model"));
    assert.ok(text(w.app).includes("LM Studio"));
    button(w.app, "Add a model server…").fire("click");
    assert.deepStrictEqual(w.posted.pop(), { type: "addServer" });
  });
  await check("nothing allowed yet: Do it waits for read permission", () => {
    const w = webview();
    w.send({ ...data, ai: { ...data.ai, permissions: { read: false, edit: false, propose: false, run: [] } } });
    const box = find(w.app, n => n.tagName === "TEXTAREA" && n.attrs["aria-label"] === "Task");
    box.fire("input", { target: { value: "anything" } });
    w.send({ ...data, ai: { ...data.ai, permissions: { read: false, edit: false, propose: false, run: [] } } });
    assert.ok(button(w.app, "Do it").attrs.disabled !== undefined);
    assert.ok(button(w.app, "Use a swarm").attrs.disabled !== undefined);
  });

  console.log("== the extension side");
  const ran = [];
  const acted = [];
  let replies = [];
  let saved = 0, refreshed = 0;
  const p = { root: "/proj", state: data.state, scm: { inputBox: {} }, refresh: async () => {} };
  const deps = {
    pick: () => p,
    run: async (cwd, args) => { ran.push(args); return replies.shift() || { ok: true, stdout: "{}", out: "" }; },
    act: async (_p, args) => { acted.push(args); },
    refreshAll: async () => { refreshed++; },
    saveEditors: async () => { saved++; },
    palette: () => null,
    whichEhiko: async () => [],
    unsaved: () => 0
  };
  const view = new AssistView(deps);
  const posted = [];
  view.view = { visible: true, webview: { postMessage: m => posted.push(m) } };
  const reset = () => { ran.length = 0; acted.length = 0; posted.length = 0; replies = []; };

  await check("permissions run the matching command", async () => {
    reset();
    await view.onMessage({ type: "perm", what: "edit", on: true });
    await view.onMessage({ type: "perm", what: "run", cmd: "cargo test", on: false });
    assert.deepStrictEqual(ran.filter(a => a[0] === "ai" && a[1] !== "--json"), [["ai", "allow", "edit"], ["ai", "deny", "run", "cargo test"]]);
  });
  await check("a task runs, saves open files first and reports the idea", async () => {
    reset();
    const before = saved;
    replies = [{ ok: true, stdout: "working on it\n\nAdded a test.\n\nthe assistant changed 2 files in a new idea: ai/add-a-test\n  see the change:  ehiko compare @ ai/add-a-test\n", out: "" }];
    await view.onMessage({ type: "task", kind: "do", q: "add a test" });
    assert.deepStrictEqual(ran[0], ["ai", "do", "add a test"]);
    assert.ok(saved > before);
    const r = posted.find(m => m.type === "result");
    assert.strictEqual(r.idea, "ai/add-a-test");
    assert.ok(r.title.includes("ai/add-a-test"));
  });
  await check("swarm, review and questions use the new commands", async () => {
    reset();
    await view.onMessage({ type: "task", kind: "swarm", q: "split it" });
    await view.onMessage({ type: "task", kind: "review", n: 1 });
    await view.onMessage({ type: "task", kind: "prompt", q: "why?", withFile: true, file: "src/a.rs", withChanges: true });
    assert.deepStrictEqual(ran, [["ai", "swarm", "split it"], ["ai", "review", "1"], ["ai", "ask", "why?", "--file", "src/a.rs", "--changes"]]);
  });
  await check("a refused task shows the reason", async () => {
    reset();
    replies = [{ ok: false, stdout: "", out: "ehiko: the assistant has no permissions in this project yet\n" }];
    await view.onMessage({ type: "task", kind: "do", q: "x" });
    const r = posted.find(m => m.type === "result");
    assert.ok(r.error.startsWith("the assistant has no permissions"), r.error);
  });
  await check("adding a local server picks a name and uses it", async () => {
    reset();
    answers.input.push("http://127.0.0.1:1234", "lmstudio");
    await view.onMessage({ type: "addServer" });
    const asked = calls.input.slice(-1)[0];
    assert.strictEqual(asked.value, "lmstudio");
    assert.deepStrictEqual(ran.slice(0, 2), [["ai", "add", "lmstudio", "http://127.0.0.1:1234"], ["ai", "use", "lmstudio"]]);
  });
  await check("a server on another computer needs a yes", async () => {
    reset();
    answers.input.push("192.168.1.9:11434", "gpu box");
    answers.warn.push("Use it");
    replies = [{ ok: false, out: "ehiko: 192.168.1.9:11434 is another computer. It would receive your code unencrypted. If you trust it, add --remote" }, { ok: true, out: "added" }, { ok: true, out: "" }];
    await view.onMessage({ type: "addServer" });
    assert.deepStrictEqual(ran.slice(0, 3), [["ai", "add", "gpu-box", "192.168.1.9:11434"], ["ai", "add", "gpu-box", "192.168.1.9:11434", "--remote"], ["ai", "use", "gpu-box"]]);
    reset();
    answers.input.push("192.168.1.9:11434", "gpu");
    answers.warn.push(undefined);
    replies = [{ ok: false, out: "ehiko: 192.168.1.9:11434 is another computer." }];
    await view.onMessage({ type: "addServer" });
    assert.ok(!ran.some(a => a.includes("--remote")));
  });
  await check("a teammate's share code is recognized", async () => {
    reset();
    const code = "192.168.1.20:7290/" + "ab".repeat(32);
    answers.input.push(code, undefined);
    await view.onMessage({ type: "addServer" });
    assert.strictEqual(calls.input.slice(-1)[0].value, "team");
  });
  await check("ideas can be compared, switched to and taken", async () => {
    reset();
    replies = [{ ok: true, stdout: "+hello\n", out: "" }];
    await view.onMessage({ type: "idea", how: "compare", name: "ai/x" });
    assert.deepStrictEqual(ran[0], ["compare", "@", "ai/x"]);
    assert.strictEqual(calls.docs.slice(-1)[0].language, "diff");
    await view.onMessage({ type: "idea", how: "switch", name: "ai/x" });
    await view.onMessage({ type: "idea", how: "combine", name: "ai/x" });
    assert.deepStrictEqual(acted, [["switch", "ai/x"], ["combine", "ai/x"]]);
  });
  await check("allowing a command asks which one", async () => {
    reset();
    answers.input.push("npm test");
    await view.onMessage({ type: "allowRun" });
    assert.deepStrictEqual(ran[0], ["ai", "allow", "run", "npm test"]);
  });
  await check("the panel loads model status and permissions together", async () => {
    reset();
    replies = [{ ok: true, stdout: JSON.stringify(data.status) }, { ok: true, stdout: JSON.stringify(data.ai) }];
    await view.refresh(true);
    assert.ok(ran.some(a => a.join(" ") === "assist status") && ran.some(a => a.join(" ") === "ai --json"));
    const d = posted.find(m => m.type === "data");
    assert.strictEqual(d.ai.current, "studio");
  });

  await check("a locked Ehiko asks for the password once, unlocks and retries", async () => {
    const lock = require(path.join(ext, "lock"));
    const calls = [];
    let unlocked = false;
    const asked = [];
    const answers = ["wrong-one", "right-one"];
    const notes = [];
    const l = lock.create({
      home: () => "/home",
      ask: async p => { asked.push(p); return answers.shift(); },
      notify: (what) => notes.push(what),
      runRaw: async (cwd, args, env) => {
        calls.push([args.join(" "), env && env.EHIKO_UNLOCK]);
        if (args[0] === "unlock") {
          if (env.EHIKO_UNLOCK === "right-one") { unlocked = true; return { ok: true, out: "unlocked for 8 hours" }; }
          return { ok: false, out: "ehiko: wrong password" };
        }
        return unlocked ? { ok: true, out: "fine" } : { ok: false, out: "ehiko: Ehiko is locked. Run  ehiko unlock  and type your password" };
      }
    });
    const [a, b] = await Promise.all([l.run("/p", ["api", "state"]), l.run("/p", ["history"])]);
    assert.ok(a.ok && b.ok);
    assert.strictEqual(asked.length, 2, "one prompt, then one retry after the wrong password");
    assert.deepStrictEqual(notes, ["unlocked"]);
    assert.ok(calls.some(c => c[0] === "unlock" && c[1] === "right-one"));
  });

  await check("a dismissed password box stays quiet for a while, the lock item reopens it", async () => {
    const lock = require(path.join(ext, "lock"));
    let t = 0;
    let asked = 0;
    const notes = [];
    const l = lock.create({
      home: () => "/home",
      now: () => t,
      ask: async () => { asked++; return undefined; },
      notify: what => notes.push(what),
      runRaw: async () => ({ ok: false, out: "ehiko: Ehiko is locked. Run  ehiko unlock  and type your password" })
    });
    await l.run("/p", ["api", "state"]);
    await l.run("/p", ["api", "state"]);
    assert.strictEqual(asked, 1);
    assert.deepStrictEqual(notes, ["dismissed"]);
    t += 6 * 60 * 1000;
    await l.run("/p", ["api", "state"]);
    assert.strictEqual(asked, 2);
    await l.unlock(true);
    assert.strictEqual(asked, 3);
  });

  await check("bringing back a backup asks for the password and passes it on", async () => {
    const lock = require(path.join(ext, "lock"));
    const seen = [];
    const l = lock.create({
      home: () => "/home",
      ask: async () => "the-password",
      notify: () => {},
      runRaw: async (cwd, args, env) => {
        seen.push(env && env.EHIKO_UNLOCK);
        return env && env.EHIKO_UNLOCK === "the-password" ? { ok: true, out: "brought back p" } : { ok: false, out: "ehiko: this needs your Ehiko password: run it in a terminal" };
      }
    });
    const r = await l.run("/home", ["bring-back", "1"]);
    assert.ok(r.ok);
    assert.deepStrictEqual(seen, [undefined, "the-password"]);
  });

  await check("line comments only attach to files of a proposal version", async () => {
    const review = require(path.join(ext, "review"));
    const uri = (scheme, query, p) => ({ scheme, query, path: p });
    assert.deepStrictEqual(review._test.parse(uri("ehiko", JSON.stringify({ root: "/p", ref: "abc" }), "/src/a.rs")), { root: "/p", ref: "abc", file: "src/a.rs" });
    assert.strictEqual(review._test.parse(uri("ehiko", JSON.stringify({ root: "/p", ref: "-" }), "/a")), null);
    assert.strictEqual(review._test.parse(uri("file", "", "/p/a")), null);
    assert.strictEqual(review._test.parse(uri("ehiko", "not json", "/a")), null);
  });

  await check("projects made by new and old versions of Ehiko are both found, and the newer program is used", async () => {
    const { _test: t } = require(path.join(ext, "extension"));
    const base = fs.mkdtempSync(path.join(require("os").tmpdir(), "ehiko-find-"));
    const make = (name, marker) => { fs.mkdirSync(path.join(base, name, ".ehiko"), { recursive: true }); if (marker) fs.writeFileSync(path.join(base, name, ".ehiko", marker), ""); return path.join(base, name); };
    assert.strictEqual(t.hasProject(make("new", "format")), true);
    assert.strictEqual(t.hasProject(make("old", "keyring")), true);
    assert.strictEqual(t.hasProject(make("empty", null)), false);
    assert.strictEqual(t.hasProject(path.join(base, "missing")), false);
    assert.strictEqual(t.older([0, 1, 0], [0, 16, 2]), true);
    assert.strictEqual(t.older([0, 16, 2], [0, 16, 2]), false);
    assert.strictEqual(t.older([0, 17, 0], [0, 16, 9]), false);
    assert.strictEqual(t.older(null, [0, 16, 2]), true);
    assert.strictEqual(t.older([0, 16, 2], null), false);
    assert.strictEqual(t.needsConvert("ehiko: this project was made by ehiko 0.14 or older. To keep its history, run  ehiko convert. To start over without it, delete the .ehiko folder"), true);
    assert.strictEqual(t.needsConvert("ehiko: not inside an Ehiko project"), false);
    assert.strictEqual(t.needsConvert(""), false);
    assert.deepStrictEqual(t.versionOf("ehiko 0.16.2\n"), [0, 16, 2]);
    fs.rmSync(base, { recursive: true, force: true });
  });

  await check("every command in package.json is registered, and the reverse", async () => {
    const pkg = JSON.parse(fs.readFileSync(path.join(ext, "package.json"), "utf8"));
    const js = fs.readdirSync(ext).filter(f => f.endsWith(".js")).map(f => fs.readFileSync(path.join(ext, f), "utf8")).join("\n");
    const declared = pkg.contributes.commands.map(c => c.command);
    const registered = [...js.matchAll(/cmd\("([^"]+)"/g)].map(m => m[1]);
    const internal = [...js.matchAll(/command: \{ command: "([^"]+)"/g)].map(m => m[1]);
    assert.deepStrictEqual(declared.filter(id => !registered.includes(id)), [], "declared but not registered");
    assert.deepStrictEqual(registered.filter(id => !declared.includes(id) && !internal.includes(id)), [], "registered but not declared");
    const refs = [];
    for (const list of Object.values(pkg.contributes.menus)) for (const m of list) refs.push(m.command);
    for (const k of pkg.contributes.keybindings || []) refs.push(k.command);
    assert.deepStrictEqual([...new Set(refs.filter(r => !declared.includes(r)))], [], "menus or keys point to unknown commands");
    const ran = [...js.matchAll(/executeCommand\("(ehiko\.[^"]+)"/g)].map(m => m[1]).filter(id => !id.endsWith(".focus"));
    assert.deepStrictEqual(ran.filter(id => !registered.includes(id)), [], "the extension runs commands that don't exist");
  });

  console.log(`\n${passed} passed${process.exitCode ? ", some failed" : ""}`);
})();
