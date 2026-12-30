const { execFileSync } = require("node:child_process");
const { copyFileSync, mkdirSync } = require("node:fs");
const path = require("node:path");
process.chdir(__dirname);
const executable = process.platform === "win32" ? "orustfmt.exe" : "orustfmt";
const target = process.env.ORUSTFMT_TARGET;
const args = ["build", "--release", "--locked", "--target-dir", "target"];
if (target) args.push("--target", target);
execFileSync("cargo", args, {
    cwd: path.resolve(".."), stdio: "inherit"
});
mkdirSync("bin", { recursive: true });
copyFileSync(path.join("..", "target", target || "", "release", executable), path.join("bin", executable));
copyFileSync("../LICENSE", "LICENSE");
copyFileSync("../CHANGELOG.md", "CHANGELOG.md");
