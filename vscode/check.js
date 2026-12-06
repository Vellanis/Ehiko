const Module = require("module");
const load = Module._load;
Module._load = function (req, ...rest) {
  if (req === "vscode") return {};
  return load.call(this, req, ...rest);
};
let bad = 0;
for (const name of ["./work", "./assistant", "./panels"]) {
  const t = require(name)._test;
  for (const key of ["JS", "COMMON_JS", "ORG_JS"]) {
    if (!t[key]) continue;
    try {
      new Function(t[key]);
    } catch (e) {
      bad++;
      console.error(`${name} ${key}: ${e.message}`);
    }
  }
}
if (bad) process.exit(1);
console.log("page scripts parse");
