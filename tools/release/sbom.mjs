// Development tool. Use Cargo's actual release artifacts to decide which crates
// were compiled. Cargo metadata by itself includes tests and development tools.
import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import { readFileSync } from "node:fs";
import { join } from "node:path";
import { pathToFileURL } from "node:url";

const registry = "registry+https://github.com/rust-lang/crates.io-index";
const binaries = ["yylva", "yylva-d", "yylva-tui"];
const digest = data => createHash("sha256").update(data).digest("hex");
const hashes = content => [{ alg: "SHA-256", content }];
const property = (name, value) => ({ name: `yylva:${name}`, value });

function licenses(expression) {
  assert(expression, "A packaged component has no declared license");
  // Cargo historically accepted slash for a choice of two licenses.
  return [{ expression: expression.replaceAll("/", " OR ") }];
}

function packageUrl(pkg) {
  assert(pkg.source === null || pkg.source === registry,
    `Review provenance before packaging a new source for ${pkg.name}`);
  const namespace = pkg.source ? "cargo" : "generic/yylva";
  return `pkg:${namespace}/${encodeURIComponent(pkg.name)}@${encodeURIComponent(pkg.version)}`;
}

// Cargo has already parsed and checked the lockfile with --locked. Metadata
// v1 omits checksums. Read only the corresponding generated v4 package fields,
// refusing an unfamiliar format instead of silently dropping a digest.
function lockChecksums(lock) {
  assert.match(lock, /^version = 4$/m, "Expected Cargo.lock v4");
  const sums = new Map();
  for (const section of lock.split(/^\[\[package\]\]$/m).slice(1)) {
    const pkg = {};
    for (const [, key, value] of section.matchAll(/^(name|version|source|checksum) = "([^"]+)"$/gm)) {
      pkg[key] = value;
    }
    if (pkg.source !== registry) continue;
    assert.match(pkg.checksum ?? "", /^[0-9a-f]{64}$/, `Missing checksum for ${pkg.name}`);
    sums.set(packageUrl(pkg), pkg.checksum);
  }
  return sums;
}

// The workspace-wide metadata graph enables optional features used only in
// tests. Read the selected product graph from Cargo's depth-prefixed output.
// Each line starts with e.g. "2|crate v1.2.3". Ignore paths and repeat markers.
function selectedGraph(tree) {
  const path = [];
  const graph = new Map();
  for (const line of tree.split(/\r?\n/)) {
    if (!line) continue;
    const match = /^(\d+)\|(\S+) v(\S+)(?: |$)/.exec(line);
    assert(match, "Unexpected cargo tree output");
    const depth = Number(match[1]);
    assert(depth <= path.length, "Missing parent in cargo tree");
    const key = `${match[2]}@${match[3]}`;
    if (!graph.has(key)) graph.set(key, new Set());
    path.length = depth;
    if (depth) graph.get(path.at(-1)).add(key);
    path.push(key);
  }
  return graph;
}

export function inventory({ metadata, tree, events, lock, revision, target, archive, staged }) {
  assert.match(revision, /^(?:[a-f0-9]{40}|[a-f0-9]{64})$/);
  assert(events.at(-1)?.reason === "build-finished" && events.at(-1).success,
    "Cargo release build did not finish");
  const sums = lockChecksums(lock);
  const packages = new Map(metadata.packages.map(pkg => [pkg.id, pkg]));
  const graph = selectedGraph(tree);
  const compiled = new Set();
  const programs = new Map();
  for (const event of events) {
    if (event.reason !== "compiler-artifact") continue;
    const id = event.package_id;
    assert(packages.has(id), "Compiled package missing from Cargo metadata");
    compiled.add(id);
    if (event.target.kind.includes("bin")) {
      assert(!event.profile.test && !event.profile.debug_assertions && event.profile.opt_level !== "0" && event.executable,
        "Expected an optimized executable");
      assert(metadata.workspace_members.includes(id), "Unexpected external executable");
      programs.set(id, event.target.name);
    }
  }
  assert.deepEqual([...programs.values()].sort(), binaries);
  const [cli] = [...programs].find(([, binary]) => binary === "yylva");
  const versions = new Set([...programs.keys()].map(id => packages.get(id).version));
  assert.equal(versions.size, 1, "Release binaries must have a single version");
  const [version] = versions;
  const root = `pkg:generic/yylva@${version}`;
  const components = new Map();
  const edges = new Map([[root, new Set()]]);
  function add(component, dependencies, direct) {
    const ref = component.purl;
    assert(!edges.has(ref), `Duplicate component ${ref}`);
    components.set(ref, { "bom-ref": ref, ...component });
    edges.set(ref, new Set(dependencies));
    if (direct) edges.get(root).add(ref);
  }

  const refs = new Map();
  for (const id of compiled) {
    const pkg = packages.get(id);
    const key = `${pkg.name}@${pkg.version}`;
    assert(graph.has(key) && !refs.has(key), `Missing or ambiguous compiled package: ${key}`);
    refs.set(key, packageUrl(pkg));
  }
  for (const id of compiled) {
    const pkg = packages.get(id);
    const key = `${pkg.name}@${pkg.version}`;
    const purl = refs.get(key);
    const binary = programs.get(id);
    const component = {
      type: binary ? "application" : "library",
      name: pkg.name, version: pkg.version, purl, licenses: licenses(pkg.license)
    };
    if (pkg.source) {
      assert(sums.has(purl), `No locked checksum for ${purl}`);
      component.hashes = hashes(sums.get(purl));
    } else {
      assert(metadata.workspace_members.includes(id), "Untracked path dependency");
      if (binary) {
        const path = `libexec/${binary}`;
        component.hashes = hashes(digest(staged(path)));
        component.properties = [property("binary", path)];
      }
    }
    // Cargo may resolve an unused build dependency even if a crate has no
    // build script. Only report edges between actually compiled artifacts.
    const deps = [...graph.get(key)].filter(dep => refs.has(dep)).map(dep => refs.get(dep));
    add(component, deps, !!binary);
  }

  for (const id of ["yylva", "yylva.agents"]) {
    const path = `share/yylva/qml/${id}/manifest.json`;
    const manifest = JSON.parse(staged(path));
    assert.equal(manifest.id, id);
    add({
      type: "application", name: manifest.name, version: manifest.version,
      purl: `pkg:generic/yylva/qml-${id}@${manifest.version}`,
      licenses: licenses(manifest.license), properties: [property("manifest", path)]
    }, [], true);
  }
  const reachable = new Set([root]);
  for (const ref of reachable) {
    for (const dep of edges.get(ref)) reachable.add(dep);
  }
  assert.equal(reachable.size, edges.size, "Unreachable compiled dependency");
  return {
    $schema: "https://cyclonedx.org/schema/bom-1.6.schema.json",
    bomFormat: "CycloneDX", specVersion: "1.6", version: 1,
    metadata: {
      component: {
        type: "application", name: "yylva_", version, "bom-ref": root, purl: root,
        licenses: licenses(packages.get(cli).license),
        hashes: hashes(digest(archive))
      },
      properties: [property("git:revision", revision), property("target", target),
        property("cargo:lock-sha256", digest(lock))]
    },
    components: [...components.keys()].sort().map(ref => components.get(ref)),
    dependencies: [...edges.keys()].sort().map(ref => ({ ref, dependsOn: [...edges.get(ref)].sort() }))
  };
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  const [, , work, stage, revision, target, archive] = process.argv;
  const bom = inventory({
    metadata: JSON.parse(readFileSync(join(work, "metadata.json"))),
    tree: readFileSync(join(work, "tree.txt"), "utf8"),
    events: readFileSync(join(work, "build.jsonl"), "utf8").trim().split("\n").map(line => JSON.parse(line)),
    lock: readFileSync(join(work, "src/Cargo.lock"), "utf8"),
    archive: readFileSync(archive), revision, target,
    staged: path => readFileSync(join(stage, path))
  });
  process.stdout.write(JSON.stringify(bom, null, 2) + "\n");
}
