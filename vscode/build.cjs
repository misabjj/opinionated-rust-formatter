const { execFileSync } = require("node:child_process");
const { copyFileSync, mkdirSync } = require("node:fs");
const path = require("node:path");
process.chdir(__dirname);
const executable = process.platform === "win32" ? "orfmt.exe" : "orfmt";
execFileSync("cargo", ["build", "--release", "--locked", "--target-dir", "target"], {
    cwd: path.resolve(".."), stdio: "inherit"
});
mkdirSync("bin", { recursive: true });
copyFileSync(path.join("..", "target", "release", executable), path.join("bin", executable));
copyFileSync("../LICENSE", "LICENSE");
