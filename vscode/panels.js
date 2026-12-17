const vscode = require("vscode");

let deps;
const open = {};

const CSS = `
*{box-sizing:border-box}
body{margin:0;padding:10px 14px 20px;font-size:var(--vscode-font-size,13px);line-height:1.4;font-family:var(--vscode-font-family);color:var(--vscode-foreground);background:var(--vscode-editor-background)}
h1{font-size:14px;margin:0;font-weight:600;overflow:hidden;text-overflow:ellipsis;white-space:nowrap;min-width:0}
h2{font-size:12px;margin:0 0 6px;font-weight:600}
p{margin:0 0 4px}
.muted{opacity:.7}
.small{font-size:12px}
.mono{font-family:var(--vscode-editor-font-family);font-size:12px}
.row{display:flex;gap:6px;align-items:center;flex-wrap:wrap;min-width:0}
.toolbar{display:flex;gap:8px;align-items:center;justify-content:space-between;flex-wrap:wrap}
.grid{display:grid;gap:8px;align-content:start}
.cols2{grid-template-columns:minmax(0,1fr) 250px;align-items:start}
.cols4{grid-template-columns:repeat(4,minmax(0,1fr))}
.auto{grid-template-columns:repeat(auto-fill,minmax(190px,1fr))}
@media (max-width:1050px){.cols4{grid-template-columns:repeat(2,minmax(0,1fr))}}
@media (max-width:720px){.cols2{grid-template-columns:minmax(0,1fr)}.side{order:-1}}
@media (max-width:520px){.cols4{grid-template-columns:minmax(0,1fr)}.wide{display:none}}
.card{background:var(--vscode-sideBar-background,var(--vscode-editorWidget-background));border:1px solid var(--vscode-panel-border,var(--vscode-widget-border,#8884));border-radius:4px;padding:8px 10px;min-width:0}
.card.click{cursor:pointer}
.card.click:hover,.card.click:focus-visible{border-color:var(--vscode-focusBorder)}
.attention{border-left:3px solid var(--vscode-progressBar-background,#0e70c0);margin-top:8px}
button{font:inherit;font-size:12px;color:var(--vscode-button-foreground);background:var(--vscode-button-background);border:0;padding:2px 9px;border-radius:2px;cursor:pointer;line-height:18px;white-space:nowrap}
button:hover{background:var(--vscode-button-hoverBackground)}
button.sec{color:var(--vscode-button-secondaryForeground);background:var(--vscode-button-secondaryBackground)}
button.sec:hover{background:var(--vscode-button-secondaryHoverBackground)}
button.link{background:none;color:var(--vscode-textLink-foreground);padding:0 3px}
button.link:hover{text-decoration:underline}
button:disabled{opacity:.5;cursor:default}
input,textarea{font:inherit;color:var(--vscode-input-foreground);background:var(--vscode-input-background);border:1px solid var(--vscode-input-border,transparent);padding:3px 6px;border-radius:2px;min-width:0}
textarea{width:100%;min-height:44px;resize:vertical}
:focus-visible{outline:1px solid var(--vscode-focusBorder);outline-offset:1px}
.chip{display:inline-block;font-size:11px;line-height:16px;padding:0 6px;border-radius:8px;background:var(--vscode-badge-background);color:var(--vscode-badge-foreground);white-space:nowrap}
.chip.ok{background:var(--vscode-testing-iconPassed,#3bb273);color:#fff}
.chip.warn{background:var(--vscode-editorWarning-foreground,#cca700);color:#000}
.chip.bad{background:var(--vscode-errorForeground,#f14c4c);color:#fff}
.chip.line{background:transparent;border:1px solid var(--vscode-panel-border,#8886);color:inherit}
.barwrap{position:relative;height:4px;border-radius:2px;background:var(--vscode-input-background);overflow:hidden;margin-top:3px}
.barwrap>span{position:absolute;inset:0 auto 0 0;background:var(--vscode-progressBar-background,#0e70c0)}
.barwrap.done>span{background:var(--vscode-testing-iconPassed,#3bb273)}
.steps{display:flex;gap:4px;margin:8px 0}
.step{flex:1;min-width:0;display:flex;gap:5px;align-items:center;padding-top:4px;border-top:2px solid var(--vscode-input-background);font-size:12px;white-space:nowrap}
.step::before{content:attr(data-n);flex:none;width:15px;height:15px;border-radius:50%;background:var(--vscode-input-background);text-align:center;line-height:15px;font-size:10px;font-weight:700}
.step.done{border-top-color:var(--vscode-testing-iconPassed,#3bb273)}
.step.done::before{content:"✓";background:var(--vscode-testing-iconPassed,#3bb273);color:#fff}
.step.now{border-top-color:var(--vscode-progressBar-background,#0e70c0)}
.step.now::before{background:var(--vscode-progressBar-background,#0e70c0);color:#fff}
.step span{opacity:.7;overflow:hidden;text-overflow:ellipsis}
@media (max-width:620px){.step span{display:none}}
.tabs{display:flex;gap:2px;border-bottom:1px solid var(--vscode-panel-border,#8884);margin:8px 0;overflow-x:auto}
.tab{background:none;color:inherit;opacity:.75;padding:4px 10px;border-radius:0;border-bottom:2px solid transparent}
.tab:hover{background:none;opacity:1}
.tab[aria-selected="true"]{opacity:1;border-bottom-color:var(--vscode-panelTitle-activeBorder,var(--vscode-focusBorder))}
.avatar{display:inline-flex;align-items:center;justify-content:center;width:18px;height:18px;border-radius:50%;font-size:9px;font-weight:700;color:#fff;flex:none}
.person{display:flex;gap:6px;align-items:center;padding:2px 0;min-width:0}
.person .who{flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.badges{display:flex;gap:3px;flex-wrap:wrap}
.list>*+*{border-top:1px solid var(--vscode-panel-border,#8883)}
.item{padding:5px 0}
.file{display:flex;gap:6px;align-items:center;padding:1px 0;min-width:0}
.file .link{overflow:hidden;text-overflow:ellipsis}
.k{font-weight:700;width:12px;text-align:center;font-size:11px;flex:none}
.k.added{color:var(--vscode-gitDecoration-addedResourceForeground)}.k.changed{color:var(--vscode-gitDecoration-modifiedResourceForeground)}.k.removed{color:var(--vscode-gitDecoration-deletedResourceForeground)}
pre.diff{margin:3px 0 6px;padding:6px 8px;max-height:260px;overflow:auto;background:var(--vscode-textCodeBlock-background,#0002);font:12px/1.4 var(--vscode-editor-font-family);white-space:pre-wrap;word-break:break-word;border-radius:3px}
.add{color:var(--vscode-gitDecoration-addedResourceForeground)}.del{color:var(--vscode-gitDecoration-deletedResourceForeground)}.hunk{opacity:.6}
.comment{padding:4px 0 6px}
.comment p{margin:2px 0 0 24px}
.timeline .ev{display:flex;gap:6px;padding:1px 0;font-size:12px;min-width:0}
.timeline .ev>span:first-child{flex:1;min-width:0;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
.timeline .ev>span:last-child{opacity:.6;flex:none}
.org{display:flex;flex-direction:column;align-items:center}
.gov{width:min(420px,100%);text-align:center;border-color:var(--vscode-progressBar-background,#0e70c0)}
.connector{width:1px;height:12px;background:var(--vscode-panel-border,#8886)}
.spread{max-width:100%;display:flex;flex-wrap:wrap;justify-content:center;align-items:flex-start;gap:8px;border-top:1px solid var(--vscode-panel-border,#8886);padding-top:12px}
.spread>.card{flex:none;width:210px;max-width:100%}
.spread>.card{position:relative}
.spread>.card::before{content:"";position:absolute;left:50%;top:-13px;width:1px;height:12px;background:var(--vscode-panel-border,#8886)}
.group.decides{border-color:var(--vscode-progressBar-background,#0e70c0)}
table{border-collapse:collapse;width:100%;font-size:12px}
th,td{text-align:left;padding:3px 6px;border-bottom:1px solid var(--vscode-panel-border,#8883);vertical-align:middle}
th{font-weight:600;opacity:.75}
td .row{flex-wrap:nowrap}
.nowrap{white-space:nowrap}
.empty{opacity:.7}
.kv{display:grid;grid-template-columns:max-content 1fr;gap:3px 10px;font-size:12px}
.kv>dt{opacity:.7}.kv>dd{margin:0}
`;

const COMMON_JS = `
const vscode = acquireVsCodeApi();
const saved = vscode.getState() || {};
function remember(k, v) { saved[k] = v; vscode.setState(saved); }
function el(t, a, ...k) { const e = document.createElement(t); for (const [x, y] of Object.entries(a || {})) { if (y === undefined || y === null || y === false) continue; if (x === "on") for (const [ev, f] of Object.entries(y)) e.addEventListener(ev, f); else if (x === "text") e.textContent = y; else if (x === "style") e.style.cssText = y; else e.setAttribute(x, y === true ? "" : y); } for (const c of k.flat()) if (c != null && c !== false) e.append(c); return e; }
function send(m) { vscode.postMessage(m); }
function color(name) { let h = 0; for (const c of name) h = (h * 31 + c.charCodeAt(0)) >>> 0; return "hsl(" + (h % 360) + " 55% 45%)"; }
function avatar(name, label) { return el("span", { class: "avatar", style: "background:" + color(name), "aria-hidden": "true", text: label || name.slice(0, 2).toUpperCase() }); }
function pseudo(who) { const m = /#(\\d+)/.exec(who); return avatar(who, m ? m[1] : "?"); }
function friendlyRule(a) { return a.replace(/^\\*(?=\\s|$)/, "all files"); }
function plural(n, w) { return n + " " + w + (n === 1 ? "" : "s"); }
function bar(has, need) { const pct = need ? Math.min(100, Math.round(has / need * 100)) : 100; return el("div", { class: "barwrap" + (has >= need ? " done" : ""), role: "progressbar", "aria-valuenow": String(has), "aria-valuemax": String(need), "aria-label": has + " of " + need }, el("span", { style: "width:" + pct + "%" })); }
function chip(text, cls) { return el("span", { class: "chip " + (cls || ""), text }); }
function diffPre(text) { const pre = el("pre", { class: "diff" }); for (const line of (text || "(no line changes)").split("\\n")) { const c = line.startsWith("+") && !line.startsWith("+++") ? "add" : line.startsWith("-") && !line.startsWith("---") ? "del" : line.startsWith("@@") ? "hunk" : ""; pre.append(el("span", { class: c, text: line + "\\n" })); } return pre; }
function kindLetter(k) { return { added: "A", changed: "M", removed: "D" }[k] || "?"; }
function tabs(defs, current, key) { return el("div", { class: "tabs", role: "tablist" }, ...defs.map(([id, label]) => el("button", { class: "tab", role: "tab", "aria-selected": String(current === id), text: label, on: { click: () => { remember(key, id); render(window.DATA); } } }))); }
function timeline(items, limit, key) { const all = saved[key]; const shown = all ? items : items.slice(0, limit); return el("div", {}, el("div", { class: "timeline" }, ...shown.map(e => el("div", { class: "ev" }, el("span", { text: e.what, title: e.what }), el("span", { text: "#" + e.height })))), items.length > limit ? el("button", { class: "link small", text: all ? "Show less" : "Show all " + items.length, on: { click: () => { remember(key, !all); render(window.DATA); } } }) : null); }
window.addEventListener("message", ev => { if (ev.data && ev.data.type === "data") { window.DATA = ev.data; render(ev.data); } if (ev.data && ev.data.type === "diff" && window.onDiff) window.onDiff(ev.data); });
send({ type: "ready" });
`;

const ORG_JS = `
function roles(m, d) {
  return el("div", { class: "badges" },
    m.decides ? chip("decides") : null,
    m.auditor ? chip("auditor", "line") : null,
    d.total_votes && m.votes ? chip(plural(m.votes, "vote"), "line") : null,
    m.validator ? chip("validator", "ok") : null);
}
function person(m, extra) {
  return el("div", { class: "person" }, avatar(m.name), el("span", { class: "who", title: m.name }, el("span", { text: m.name }), m.you ? el("span", { class: "muted", text: " (you)" }) : null), extra || null);
}
function chartTab(t, byName) {
  const deciders = t.members.filter(m => m.decides);
  const gov = el("div", { class: "card gov" },
    el("div", { class: "small" }, el("b", { text: "Team changes" }), el("span", { class: "muted", text: " · " + t.governance.label + " · " + plural(t.governance.needed, "vote") + " needed" })),
    el("div", { class: "row", style: "justify-content:center;margin-top:4px" }, ...deciders.map(m => el("span", { class: "row small", style: "gap:3px" }, avatar(m.name), el("span", { text: m.name })))),
    t.decider ? el("div", { class: "row small", style: "justify-content:center;margin-top:4px" },
      el("button", { class: "link", text: "who decides…", on: { click: () => send({ type: "setting", name: "who-decides" }) } }),
      el("button", { class: "link", text: "votes needed…", on: { click: () => send({ type: "setting", name: "votes-needed" }) } })) : null);
  const groups = t.groups.slice().sort((a, b) => (b.decides - a.decides) || ((a.name === "everyone") - (b.name === "everyone")) || a.name.localeCompare(b.name));
  const spread = el("div", { class: "spread" }, ...groups.map(g => el("div", { class: "card group" + (g.decides ? " decides" : "") },
    el("div", { class: "toolbar" }, el("b", { text: g.name }), el("span", { class: "muted small", text: String(g.members.length) })),
    el("div", { class: "badges", style: "margin:3px 0" }, g.decides ? chip("decides") : null, ...g.approves.map(a => chip("approves " + friendlyRule(a), "line")), g.writes.includes("*") ? chip("changes all files", "line") : null, ...g.writes.filter(w => w !== "*").map(w => chip("changes " + w, "line"))),
    g.members.length ? el("div", {}, ...g.members.map(n => byName[n] ? person(byName[n]) : null)) : el("p", { class: "empty small", text: "nobody yet" }))));
  return el("div", { class: "org" }, gov, el("div", { class: "connector" }), spread);
}
function membersTab(t) {
  return el("table", {}, el("thead", {}, el("tr", {}, el("th", { text: "Member" }), el("th", { text: "Groups" }), el("th", { text: "Roles" }), el("th", { class: "wide", text: "Joined" }), el("th", { text: "" }))),
    el("tbody", {}, ...t.members.map(m => el("tr", {},
      el("td", {}, person(m)),
      el("td", { text: m.groups.join(", ") }),
      el("td", {}, roles(m, t)),
      el("td", { class: "muted nowrap wide", text: m.added === null ? "founder" : "#" + m.added }),
      el("td", {}, el("div", { class: "row", style: "justify-content:flex-end" },
        !m.you && t.my_vote !== null ? el("button", { class: "link", text: t.my_vote === m.name ? "has your vote" : "give vote", disabled: t.my_vote === m.name, on: { click: () => send({ type: "delegate", to: m.name }) } }) : null,
        t.decider ? el("button", { class: "link", text: "groups…", on: { click: () => send({ type: "groups", who: m.name, current: m.groups }) } }) : null,
        t.decider && !m.you ? el("button", { class: "link", text: "remove", on: { click: () => send({ type: "remove", who: m.name }) } }) : null))))));
}
function rulesTab(t) {
  return el("div", {},
    el("table", {}, el("thead", {}, el("tr", {}, el("th", { text: "Files" }), el("th", { text: "Who changes" }), el("th", { text: "Who approves" }), el("th", { text: "Needed" }))),
      el("tbody", {}, ...t.rules.map(r => el("tr", {}, el("td", { class: "mono", text: r.pattern === "*" ? "* (all)" : r.pattern }), el("td", { text: r.write }), el("td", { text: r.approve }), el("td", { text: String(r.approvals) }))))),
    el("div", { class: "row small", style: "margin-top:6px" }, el("span", { class: "muted", text: "The last matching line wins." }), el("button", { class: "link", text: "Edit ehiko.policy", on: { click: () => send({ type: "policy" }) } })));
}
function moreTab(t, d) {
  const kv = (...pairs) => el("dl", { class: "kv" }, ...pairs.flatMap(([k, v]) => [el("dt", { text: k }), el("dd", {}, v)]));
  const vote = t.my_vote === null ? "not confirmed yet" : t.my_vote === "keep" ? "you keep it" : "given to " + t.my_vote;
  return el("div", { class: "grid cols2" },
    el("div", { class: "card" }, el("h2", { text: "Recent team changes" }), t.recent.length ? timeline(t.recent, 12, "recentAll") : el("p", { class: "muted small", text: "None yet." })),
    el("div", { class: "card" }, el("h2", { text: "Settings" }), kv(
      ["Your vote", el("span", {}, vote, t.my_vote && t.my_vote !== "keep" ? el("button", { class: "link", text: "take back", on: { click: () => send({ type: "delegate", to: "me" }) } }) : null)],
      ["Host", el("span", { class: "mono", text: t.host })],
      ["Blocks", el("span", {}, t.ordering === "validators" ? (t.in_consensus ? "members agree" : "members agree (starting)") : "host orders", t.decider ? el("button", { class: "link", text: "change…", on: { click: () => send({ type: "ordering", value: t.ordering === "validators" ? "host" : "validators" }) } }) : null)],
      ["Reveal author", el("span", { text: !t.auditors ? "not set up" : t.auditors.majority ? "majority vote of all members (" + t.auditors.threshold + " of " + t.auditors.accounts.length + ")" : t.auditors.threshold + " of " + t.auditors.accounts.length + " auditors (" + t.auditors.accounts.join(", ") + ")" })]),
      el("div", { class: "row", style: "margin-top:8px" }, el("button", { class: "sec", text: "Access review", on: { click: () => send({ type: "access" }) } }))));
}
function render(d) {
  const app = document.getElementById("app");
  if (d.error) { app.replaceChildren(el("p", { class: "empty", text: d.error })); return; }
  const t = d.team, byName = Object.fromEntries(t.members.map(m => [m.name, m]));
  const tab = saved.tab || "chart";
  const head = el("div", { class: "toolbar" },
    el("div", { class: "row" }, el("h1", { text: "Team" }), chip(d.online ? "online" : "offline", d.online ? "ok" : "bad"), el("span", { class: "muted small", text: plural(t.members.length, "member") + " · block #" + t.height })),
    el("div", { class: "row" }, el("button", { class: "sec", text: "Invite", on: { click: () => send({ type: "invite" }) } }), el("button", { class: "sec", text: "Refresh", on: { click: () => send({ type: "refresh" }) } })));
  const todo = [
    ...t.waiting.map(n => el("div", { class: "toolbar small item" }, el("span", { class: "row" }, avatar(n), el("b", { text: n }), el("span", { class: "muted", text: "wants to join" })), t.decider ? el("button", { text: "Let in", on: { click: () => send({ type: "admit", who: n }) } }) : el("span", { class: "muted", text: "waiting for a decider" }))),
    ...t.votes.map(v => el("div", { class: "item small" }, el("div", { class: "toolbar" }, el("span", { text: v.what }), el("span", { class: "row" }, el("span", { class: "muted", text: v.have + "/" + v.need }), t.decider ? el("button", { text: "Vote yes", on: { click: () => send({ type: "vote", n: v.n }) } }) : null)), bar(v.have, v.need)))];
  const body = tab === "members" ? membersTab(t) : tab === "rules" ? rulesTab(t) : tab === "more" ? moreTab(t, d) : chartTab(t, byName);
  app.replaceChildren(head, todo.length ? el("div", { class: "card attention list" }, ...todo) : null,
    tabs([["chart", "Org chart"], ["members", "Members " + t.members.length], ["rules", "Rules " + t.rules.length], ["more", "History & settings"]], tab, "tab"), body);
}
`;

function nonce() {
  return [...Array(32)].map(() => Math.random().toString(36)[2]).join("");
}

function html(title, js) {
  const n = nonce();
  return `<!DOCTYPE html><html lang="en"><head><meta charset="utf-8"><meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'nonce-${n}'; script-src 'nonce-${n}';"><title>${title}</title><style nonce="${n}">${CSS}</style></head><body><main id="app" aria-live="polite"><p class="empty">Loading…</p></main><script nonce="${n}">${COMMON_JS}${js}</script></body></html>`;
}

function panel(key, title, js, project, onMessage, load) {
  if (open[key]) {
    open[key].project = project;
    open[key].load = load;
    open[key].panel.title = title;
    open[key].panel.reveal();
    open[key].refresh();
    return open[key];
  }
  const p = vscode.window.createWebviewPanel("ehiko." + key.split(":")[0], title, vscode.ViewColumn.Active, { enableScripts: true, retainContextWhenHidden: true });
  const entry = { panel: p, project, load };
  entry.refresh = async () => {
    try {
      p.webview.postMessage({ type: "data", ...(await entry.load(entry.project)) });
    } catch (e) {
      p.webview.postMessage({ type: "data", error: String(e && e.message ? e.message : e) });
    }
  };
  p.webview.html = html(title, js);
  p.webview.onDidReceiveMessage(async m => {
    if (m.type === "ready" || m.type === "refresh") return entry.refresh();
    await onMessage(entry, m);
  });
  p.onDidDispose(() => { delete open[key]; });
  open[key] = entry;
  return entry;
}

async function teamSettingFlow(d, project, name) {
  if (name === "who-decides") {
    const t = await d.json(project.root, ["api", "team"]);
    const groups = (t ? t.groups.map(g => g.name) : ["admins", "everyone"]).filter((v, i, a) => a.indexOf(v) === i);
    const c = await vscode.window.showQuickPick(groups.map(g => ({ label: g, description: g === "everyone" ? "the whole team votes" : `members of ${g} vote` })), { placeHolder: "Who should decide team changes? (this is itself a team change that needs votes)" });
    if (c) await d.act(project, ["settings", "who-decides", c.label], "Voting");
  } else {
    const n = await vscode.window.showInputBox({ prompt: "How many votes should a team change need?", validateInput: v => (/^[1-9]\d?$/.test(v) ? null : "A number from 1 to 99") });
    if (n) await d.act(project, ["settings", "votes-needed", n], "Voting");
  }
}

async function openOrg(project) {
  const d = deps;
  if (!project.state || !project.state.team) {
    const a = await vscode.window.showInformationMessage("This project is only on your computer, so there's no team yet.", "Invite teammates");
    if (a) vscode.commands.executeCommand("ehiko.invite");
    return;
  }
  panel(`org:${project.root}`, `Team — ${project.name()}`, ORG_JS, project, async (e, m) => {
    const p = e.project;
    if (m.type === "admit") await d.act(p, ["admit", m.who], `Letting ${m.who} in`);
    if (m.type === "vote") await d.act(p, ["vote", String(m.n)], "Voting");
    if (m.type === "delegate") await d.act(p, ["delegate", m.to], m.to === "me" ? "Taking your vote back" : `Giving your vote to ${m.to}`);
    if (m.type === "setting") await teamSettingFlow(d, p, m.name);
    if (m.type === "ordering") {
      const ok = await vscode.window.showInformationMessage(m.value === "validators" ? "Vote to let members' computers agree on every block? Members who keep a vote should run “ehiko validate”." : "Vote to let the host order blocks again?", { modal: true }, "Vote");
      if (ok) await d.act(p, ["settings", "ordering", m.value], "Voting");
    }
    if (m.type === "groups") {
      const team = await d.json(p.root, ["api", "team"]);
      const all = (team ? team.groups.map(g => g.name) : []).filter(g => g !== "everyone");
      const extra = "$(add) A new group…";
      const picks = await vscode.window.showQuickPick([...all.map(g => ({ label: g, picked: m.current.includes(g) })), { label: extra }], { canPickMany: true, placeHolder: `Groups for ${m.who} (everyone is always included). This is a team change that needs votes.` });
      if (!picks) return;
      let names = picks.map(x => x.label).filter(x => x !== extra);
      if (picks.some(x => x.label === extra)) {
        const g = await vscode.window.showInputBox({ prompt: "Name of the new group", validateInput: v => (/^[A-Za-z0-9._-]+$/.test(v) ? null : "Letters, digits, dots, dashes or underscores") });
        if (g) names.push(g);
      }
      await d.act(p, ["admin", "groups", m.who, "--groups", names.length ? names.join(",") : "everyone"], "Voting");
    }
    if (m.type === "remove") {
      const ok = await vscode.window.showWarningMessage(`Vote to remove ${m.who} from the team? They lose access at the next block once enough people vote.`, { modal: true }, "Vote to remove");
      if (ok) await d.act(p, ["admin", "remove", m.who], "Voting");
    }
    if (m.type === "invite") vscode.commands.executeCommand("ehiko.invite", p);
    if (m.type === "access") vscode.commands.executeCommand("ehiko.access", p);
    if (m.type === "policy") vscode.commands.executeCommand("vscode.open", vscode.Uri.file(require("path").join(p.root, "ehiko.policy")));
    e.refresh();
  }, async proj => {
    const t = await d.json(proj.root, ["api", "team"]);
    if (!t) return { error: "Couldn't load the team — is the host reachable? Your work is safe on this computer." };
    return { team: t, online: t.online };
  });
}

function refreshOpen() {
  for (const e of Object.values(open)) e.refresh();
}

function init(d) {
  deps = d;
}

module.exports = { init, openOrg, refreshOpen, _test: { html, CSS, COMMON_JS, ORG_JS } };
