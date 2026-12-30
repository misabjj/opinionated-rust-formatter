const assert = require("node:assert/strict");
const test = require("node:test");
const path = require("node:path");
const fs = require("node:fs");
const os = require("node:os");
const { execFileSync } = require("node:child_process");
const { formatSource, initializeConfig } = require("./extension");
const binary = path.resolve("bin", process.platform === "win32" ? "orustfmt.exe" : "orustfmt");

test("bundled formatter matches the extension version", () => {
    assert.equal(execFileSync(binary, ["--version"], {encoding:"utf8"}).trim(), "orustfmt " + require("./package.json").version);
});

test("format the live buffer and respect configuration without writing to disk", async context => {
    const folder = fs.mkdtempSync(path.join(os.tmpdir(), "orustfmt test "));
    context.after(() => fs.rmSync(folder, {recursive:true,force:true}));
    const file = path.join(folder, "demo.rs");
    const config = await initializeConfig(binary, folder);
    const defaults = JSON.parse(fs.readFileSync(config, "utf8"));
    const schema = require("./orustfmt.schema.json").properties;
    assert.equal(defaults.maxWidth, schema.maxWidth.default);
    assert.equal(defaults.indentSize, schema.indentSize.default);
    await assert.rejects(initializeConfig(binary, folder));
    const format = source => formatSource(binary,source,file,new AbortController().signal);
    fs.writeFileSync(config, '{"indentSize":2}');
    const result = await format("fn main(){run();return;}");
    assert.equal(result, "fn main() {\n  run();\n\n  return;\n}\n");
    assert.equal(await format(result), result);
    await assert.rejects(format("fn ("));
    fs.writeFileSync(config, '{"ignore":["demo.rs"]}');
    assert.equal(await format("invalid !"), "invalid !");
    assert.equal(fs.existsSync(file),false);
});
