const fs = require("fs");
const path = require("path");
const http = require("http");
const https = require("https");
const crypto = require("crypto");

const BAKED_KEY = "__EHIKO_RELEASE_PUBKEY__";
const DEFAULT_FEED = "https://github.com/Vellanis/Ehiko/releases/latest/download/manifest.txt";

function releaseKey() {
  if (/^[0-9a-f]{64}$/i.test(BAKED_KEY)) return BAKED_KEY;
  const dev = process.env.EHIKO_RELEASE_PUBKEY || "";
  return /^[0-9a-f]{64}$/i.test(dev.trim()) ? dev.trim() : null;
}

function platform() {
  const os = process.platform === "win32" ? "windows" : process.platform === "darwin" ? "macos" : "linux";
  const arch = process.arch === "arm64" ? "aarch64" : "x86_64";
  return `${os}-${arch}`;
}

function binaryName() {
  return process.platform === "win32" ? "ehiko.exe" : "ehiko";
}

function storedPath(storageDir) {
  return path.join(storageDir, "bin", binaryName());
}

function get(url, redirects = 6) {
  return new Promise((resolve, reject) => {
    if (url.startsWith("file://")) {
      try { return resolve(fs.readFileSync(decodeURIComponent(url.slice(7)))); } catch (e) { return reject(new Error(`can't read ${url}`)); }
    }
    let u;
    try { u = new URL(url); } catch (e) { return reject(new Error(`bad address: ${url}`)); }
    const loopback = ["127.0.0.1", "localhost", "[::1]"].includes(u.hostname);
    if (u.protocol !== "https:" && !(u.protocol === "http:" && loopback)) return reject(new Error("downloads must use https"));
    const lib = u.protocol === "https:" ? https : http;
    const req = lib.get(u, { headers: { "User-Agent": "ehiko-vscode" } }, res => {
      if ([301, 302, 303, 307, 308].includes(res.statusCode) && res.headers.location) {
        res.resume();
        if (redirects <= 0) return reject(new Error("too many redirects"));
        return resolve(get(new URL(res.headers.location, u).toString(), redirects - 1));
      }
      if (res.statusCode !== 200) {
        res.resume();
        return reject(new Error(res.statusCode === 404 ? "no release has been published yet" : `the server answered ${res.statusCode}`));
      }
      const chunks = [];
      res.on("data", c => chunks.push(c));
      res.on("end", () => resolve(Buffer.concat(chunks)));
      res.on("error", reject);
    });
    req.setTimeout(60000, () => req.destroy(new Error("the download timed out")));
    req.on("error", reject);
  });
}

function verifyManifest(text, keyHex) {
  text = text.replace(/\r\n/g, "\n");
  const i = text.lastIndexOf("\nsig ");
  if (i < 0) throw new Error("the release isn't signed");
  const body = text.slice(0, i + 1);
  const sig = Buffer.from(text.slice(i + 5).trim(), "hex");
  const spki = Buffer.concat([Buffer.from("302a300506032b6570032100", "hex"), Buffer.from(keyHex, "hex")]);
  const key = crypto.createPublicKey({ key: spki, format: "der", type: "spki" });
  if (sig.length !== 64 || !crypto.verify(null, Buffer.from(body), key, sig)) throw new Error("the release's signature doesn't match ehiko's release key — not installing it");
  const lines = body.split("\n");
  if (lines[0] !== "ehiko-release 1") throw new Error("unknown release format");
  let version = "";
  const files = [];
  for (const l of lines.slice(1)) {
    const f = l.trim().split(/\s+/);
    if (f[0] === "version" && f.length === 2) version = f[1];
    if (f[0] === "file" && (f.length === 5 || f.length === 6)) files.push({ plat: f[1], name: f[2], size: Number(f[4]), sha512: f[5] || null });
  }
  if (!version) throw new Error("the release has no version");
  return { version, files };
}

async function download(storageDir, feed, report) {
  const key = releaseKey();
  if (!key) throw new Error("this copy of the extension can't download ehiko yet (it was built before ehiko's first signed release)");
  feed = feed || DEFAULT_FEED;
  report && report("Checking the latest release…");
  const m = verifyManifest((await get(feed)).toString("utf8"), key);
  const plat = platform();
  const f = m.files.find(x => x.plat === plat);
  if (!f) throw new Error(`ehiko ${m.version} has no build for ${plat} yet`);
  if (!f.sha512) throw new Error("this release is missing the fingerprint the extension checks");
  const url = /:\/\//.test(f.name) ? f.name : feed.slice(0, feed.lastIndexOf("/") + 1) + f.name;
  report && report(`Downloading ehiko ${m.version}…`);
  const data = await get(url);
  if (data.length !== f.size || crypto.createHash("sha512").update(data).digest("hex") !== f.sha512.toLowerCase()) throw new Error("the download doesn't match the signed release — nothing was installed");
  const target = storedPath(storageDir);
  fs.mkdirSync(path.dirname(target), { recursive: true });
  const tmp = target + ".part";
  fs.writeFileSync(tmp, data, { mode: 0o755 });
  try { fs.renameSync(tmp, target); } catch (e) { fs.copyFileSync(tmp, target); fs.unlinkSync(tmp); }
  if (process.platform !== "win32") fs.chmodSync(target, 0o755);
  fs.writeFileSync(path.join(path.dirname(target), "version"), m.version);
  return { path: target, version: m.version };
}

module.exports = { download, storedPath, platform, verifyManifest, releaseKey, DEFAULT_FEED };
