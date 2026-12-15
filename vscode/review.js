const vscode = require("vscode");

let ctl = null;
let deps = null;
const shown = new Map();

function parse(uri) {
  if (uri.scheme !== "ehiko") return null;
  try {
    const q = JSON.parse(uri.query);
    if (!q.root || !q.ref || q.ref === "-") return null;
    return { root: q.root, ref: q.ref, file: uri.path.replace(/^\//, "") };
  } catch (e) {
    return null;
  }
}

function proposalFor(at) {
  const p = deps.projects().find(x => x.root === at.root);
  const list = (p && p.state && p.state.team && p.state.team.proposals) || [];
  const x = list.find(y => y.full === at.ref);
  return x ? { project: p, proposal: x } : null;
}

function asComment(c) {
  return {
    body: new vscode.MarkdownString(c.text + (c.resolved ? "\n\n_resolved_" : "")),
    author: { name: c.who },
    mode: vscode.CommentMode.Preview,
    contextValue: c.resolved ? "resolved" : "open",
    ehikoId: c.id
  };
}

async function showThreads(doc) {
  const at = parse(doc.uri);
  if (!at) return;
  const found = proposalFor(at);
  if (!found) return;
  const key = doc.uri.toString();
  for (const t of shown.get(key) || []) t.dispose();
  const data = await deps.json(at.root, ["api", "proposal", String(found.proposal.n)]);
  const mine = ((data && data.comments) || []).filter(c => c.file === at.file && c.version === at.ref);
  const byLine = new Map();
  for (const c of mine) {
    if (!byLine.has(c.line)) byLine.set(c.line, []);
    byLine.get(c.line).push(c);
  }
  const threads = [];
  for (const [line, list] of byLine) {
    const t = ctl.createCommentThread(doc.uri, new vscode.Range(line - 1, 0, line - 1, 0), list.map(asComment));
    t.label = `#${found.proposal.n} line ${line} · names are never shown`;
    t.ehikoIds = list.map(c => c.id);
    t.contextValue = list.every(c => c.resolved) ? "resolved" : "open";
    t.collapsibleState = list.every(c => c.resolved) ? vscode.CommentThreadCollapsibleState.Collapsed : vscode.CommentThreadCollapsibleState.Expanded;
    threads.push(t);
  }
  shown.set(key, threads);
}

async function post(reply) {
  const at = parse(reply.thread.uri);
  const found = at && proposalFor(at);
  const text = (reply.text || "").trim();
  if (!found || !text) return;
  const line = reply.thread.range.start.line + 1;
  const r = await deps.act(found.project, ["comment", String(found.proposal.n), text, "--file", at.file, "--line", String(line)], "Commenting on the line");
  if (!reply.thread.ehikoIds) reply.thread.dispose();
  if (r && r.ok) {
    const doc = vscode.workspace.textDocuments.find(d => d.uri.toString() === reply.thread.uri.toString());
    if (doc) await showThreads(doc);
  }
}

async function resolve(thread, reopen) {
  const at = parse(thread.uri);
  const found = at && proposalFor(at);
  if (!found || !thread.ehikoIds) return;
  for (const id of thread.ehikoIds) {
    await deps.act(found.project, reopen ? ["resolve", id, "--reopen"] : ["resolve", id], reopen ? "Reopening" : "Resolving");
  }
  const doc = vscode.workspace.textDocuments.find(d => d.uri.toString() === thread.uri.toString());
  if (doc) await showThreads(doc);
}

function init(context, d) {
  deps = d;
  ctl = vscode.comments.createCommentController("ehiko.review", "Ehiko review");
  ctl.options = { prompt: "Comment on this line — posted without your name", placeHolder: "What should change here?" };
  ctl.commentingRangeProvider = {
    provideCommentingRanges(doc) {
      const at = parse(doc.uri);
      if (!at || !proposalFor(at)) return [];
      return [new vscode.Range(0, 0, Math.max(0, doc.lineCount - 1), 0)];
    }
  };
  context.subscriptions.push(ctl);
  const cmd = (id, fn) => context.subscriptions.push(vscode.commands.registerCommand(id, fn));
  cmd("ehiko.postLineComment", post);
  cmd("ehiko.resolveThread", t => resolve(t, false));
  cmd("ehiko.reopenThread", t => resolve(t, true));
  context.subscriptions.push(vscode.workspace.onDidOpenTextDocument(doc => showThreads(doc)));
  context.subscriptions.push(vscode.workspace.onDidCloseTextDocument(doc => {
    for (const t of shown.get(doc.uri.toString()) || []) t.dispose();
    shown.delete(doc.uri.toString());
  }));
  for (const doc of vscode.workspace.textDocuments) showThreads(doc);
}

module.exports = { init, _test: { parse } };
