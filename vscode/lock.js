"use strict";

const LOCKED = /Ehiko is locked/;
const NEEDS = /needs your Ehiko password/;
const WRONG = /wrong password/;
const QUIET_MS = 5 * 60 * 1000;

function create({ runRaw, ask, notify, home, now = () => Date.now() }) {
  let pending = null;
  let dismissed = -Infinity;

  async function unlock(force) {
    if (pending) return pending;
    if (!force && now() - dismissed < QUIET_MS) return false;
    pending = (async () => {
      for (let i = 0; i < 3; i++) {
        const pw = await ask(i ? "Wrong password. Try again to unlock Ehiko" : "Ehiko is locked. Type your password to unlock it");
        if (!pw) {
          dismissed = now();
          notify("dismissed", "");
          return false;
        }
        const r = await runRaw(home(), ["unlock"], { EHIKO_UNLOCK: pw });
        if (r.ok) {
          notify("unlocked", r.out);
          return true;
        }
        if (!WRONG.test(r.out)) {
          notify("error", r.out);
          return false;
        }
      }
      dismissed = now();
      notify("dismissed", "");
      return false;
    })();
    try {
      return await pending;
    } finally {
      pending = null;
    }
  }

  async function run(cwd, args, env) {
    let r = await runRaw(cwd, args, env);
    if (!r.ok && LOCKED.test(r.out) && args[0] !== "unlock" && (await unlock(false))) {
      r = await runRaw(cwd, args, env);
    }
    if (!r.ok && NEEDS.test(r.out) && !(env && env.EHIKO_UNLOCK)) {
      for (let i = 0; i < 3; i++) {
        const pw = await ask(i ? "Wrong password. Try again" : "Type your Ehiko password");
        if (!pw) break;
        r = await runRaw(cwd, args, { ...(env || {}), EHIKO_UNLOCK: pw });
        if (r.ok || !WRONG.test(r.out)) break;
      }
    }
    return r;
  }

  return { run, unlock, locked: out => LOCKED.test(out || "") };
}

module.exports = { create };
