import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import test from "node:test";
import { inventory } from "../../tools/release/sbom.mjs";

const registry = "registry+https://github.com/rust-lang/crates.io-index";
const digest = value => createHash("sha256").update(value).digest("hex");

function fixture() {
  const members = ["cli", "daemon", "tui"];
  const targets = ["yylva", "yylva-d", "yylva-tui"];
  return {
    revision: "a".repeat(40),
    target: "x86_64-unknown-linux-gnu",
    archive: Buffer.from("candidate"),
    tree: [
      "0|cli v0.1.0 (/private-build/cli)",
      "0|daemon v0.1.0 (/private-build/daemon)",
      "1|library v1.0.0+build",
      "1|unused-build-tool v0.1.0",
      "",
      "0|tui v0.1.0 (/private-build/tui)",
      "1|library v1.0.0+build (*)"
    ].join("\n"),
    lock: `version = 4

[[package]]
name = "library"
version = "1.0.0+build"
source = "${registry}"
checksum = "${"c".repeat(64)}"`,
    metadata: {
      workspace_members: members,
      packages: [
        ...members.map(id => ({ id, name: id, version: "0.1.0", license: "Apache-2.0", source: null })),
        { id: "lib", name: "library", version: "1.0.0+build", license: "MIT/Apache-2.0", source: registry },
        { id: "test", name: "unused-dev-tool", source: registry }
      ]
    },
    events: [
      ...members.map((id, i) => ({
        reason: "compiler-artifact", package_id: id, executable: "/private-build/" + targets[i],
        profile: { test: false, debug_assertions: false, opt_level: "3" },
        target: { name: targets[i], kind: ["bin"] }
      })),
      { reason: "compiler-artifact", package_id: "lib", target: { kind: ["lib"] } },
      { reason: "build-finished", success: true }
    ],
    staged: path => path.startsWith("libexec/") ? path : JSON.stringify({
      id: path.split("/")[3], name: "Panel", license: "MIT", version: "0.1.0"
    })
  };
}

test("unifies compiled crates with their normal and build edges and omits dev-only inputs", () => {
  const data = fixture();
  const bom = inventory(data);
  const component = name => bom.components.find(c => c.name === name);
  const deps = name => bom.dependencies.find(d => d.ref === component(name).purl).dependsOn;
  const pkg = component("library");
  assert.equal(bom.components.length, 6);
  assert(!component("unused-dev-tool"));
  assert.equal(pkg.purl, "pkg:cargo/library@1.0.0%2Bbuild");
  assert.equal(pkg.licenses[0].expression, "MIT OR Apache-2.0");
  assert.equal(pkg.hashes[0].content, "c".repeat(64));
  assert.deepEqual(deps("cli"), []);
  assert.deepEqual(deps("daemon"), [pkg.purl]);
  assert.deepEqual(deps("tui"), [pkg.purl]);
  assert.equal(component("cli").hashes[0].content, digest("libexec/yylva"));
  assert.equal(bom.metadata.component.hashes[0].content, digest(data.archive));
  assert(!JSON.stringify(bom).includes("/private-build/"));
});

test("compiler scheduling order cannot change the sidecar", () => {
  const data = fixture();
  data.metadata.packages.find(pkg => pkg.id === "tui").license = "MIT";
  const expected = JSON.stringify(inventory(data));
  data.events = [...data.events.slice(0, -1).reverse(), data.events.at(-1)];
  data.metadata.packages.reverse();
  assert.equal(JSON.stringify(inventory(data)), expected);
});

test("missing or contradictory build evidence cannot make a release SBOM", () => {
  const data = fixture();
  assert.throws(() => inventory({ ...data, lock: data.lock.replace("checksum", "other") }), /checksum/);
  assert.throws(() => inventory({ ...data, events: data.events.slice(0, -1) }), /did not finish/);
  assert.throws(() => inventory({ ...data, tree: "3|cli v0.1.0" }), /Missing parent/);
  assert.throws(() => inventory({ ...data, tree: "0|cli v0.1.0" }), /Missing or ambiguous/);
  assert.throws(() => inventory({ ...data, events: data.events.slice(1) }));
  data.metadata.packages.find(pkg => pkg.id === "lib").source = "git+file:///fixture/repo";
  assert.throws(() => inventory(data), /provenance/);
});
