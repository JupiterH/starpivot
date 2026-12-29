// 发布脚本：版本号规则、发布前检查、更新清单和签名核对。
import { test } from "node:test";
import assert from "node:assert/strict";
import { createHash, generateKeyPairSync, sign } from "node:crypto";
import { readFileSync } from "node:fs";
import { manifest, problems, versionProblem } from "../scripts/release.js";

const read = (p) => JSON.parse(readFileSync(new URL(p, import.meta.url), "utf8"));

test("仓库里现在的版本号合规则，两个文件一致", () => {
  assert.deepEqual(problems({ conf: read("../src-tauri/tauri.conf.json"), pkg: read("../package.json") }), []);
});

test("版本号：x.y.z 或 x.y.z-N；MSI 不认的写法都拒绝", () => {
  for (const ok of ["0.1.0", "0.1.10", "0.2.0-1", "0.2.0-65535", "255.255.65535"]) assert.equal(versionProblem(ok), null, ok);
  for (const bad of ["0.1.0-beta.3", "0.2.0-1.2", "0.2.0-0", "0.2.0-01", "0.2.0-65536", "256.0.0", "0.2", "v0.2.0", "0.2.0+1"]) assert.ok(versionProblem(bad), bad);
});

test("发布：标签要等于 v 加版本号，公钥私钥都要有", () => {
  const conf = { version: "0.2.0-1", plugins: { updater: { pubkey: "x" } } }, pkg = { version: "0.2.0-1" };
  assert.deepEqual(problems({ conf, pkg, tag: "v0.2.0-1", hasPrivateKey: true }), []);
  assert.equal(problems({ conf, pkg, tag: "v0.2.0-beta.1", hasPrivateKey: true }).length, 1);
  assert.equal(problems({ conf: { version: "0.2.0-1" }, pkg: { version: "0.2.0" }, tag: "v0.2.0-1", hasPrivateKey: false }).length, 3);
});

// ---------- 更新清单：用临时生成的密钥按 minisign 的格式签名 ----------
const id = Buffer.from("12345678");
const b64 = (s) => Buffer.from(s).toString("base64");
function keypair() {
  const { publicKey, privateKey } = generateKeyPairSync("ed25519");
  const raw = publicKey.export({ format: "der", type: "spki" }).subarray(-32);
  return { privateKey, pubkey: b64(`untrusted comment: test\n${Buffer.concat([Buffer.from("Ed"), id, raw]).toString("base64")}\n`) };
}
const signed = (privateKey, bytes, version) => {
  const sig = sign(null, createHash("blake2b512").update(bytes).digest(), privateKey);
  return b64(`untrusted comment: test\n${Buffer.concat([Buffer.from("ED"), id, sig]).toString("base64")}\ntrusted comment: timestamp:1\tfile:x\tversion:${version}\nAAAA\n`);
};
const { privateKey, pubkey } = keypair();
const date = new Date("2026-12-29T00:00:00Z");
function dist(version, change = () => {}) {
  const files = new Map();
  for (const n of [`Starpivot_${version}_x64_en-US.msi`, `Starpivot_${version}_x64-setup.exe`, `Starpivot_${version}_macos-arm64.app.tar.gz`]) {
    files.set(n, () => Buffer.from(n));
    files.set(`${n}.sig`, () => Buffer.from(signed(privateKey, Buffer.from(n), version)));
  }
  files.set(`Starpivot_${version}_macos-arm64.zip`, () => Buffer.from("zip"));
  change(files);
  return files;
}

test("更新清单：每个平台指向自己的安装包", () => {
  const m = manifest({ tag: "v0.2.0-1", files: dist("0.2.0-1"), pubkey, date });
  assert.equal(m.version, "0.2.0-1");
  const url = (p) => m.platforms[p].url.replace("https://github.com/JupiterH/starpivot/releases/download/v0.2.0-1/", "");
  assert.equal(url("windows-x86_64-msi"), "Starpivot_0.2.0-1_x64_en-US.msi");
  assert.equal(url("windows-x86_64-nsis"), "Starpivot_0.2.0-1_x64-setup.exe");
  assert.equal(url("windows-x86_64"), "Starpivot_0.2.0-1_x64-setup.exe");
  assert.equal(url("darwin-aarch64"), "Starpivot_0.2.0-1_macos-arm64.app.tar.gz");
});

test("更新清单：缺安装包、缺签名、签名不对、版本不对都不生成", () => {
  const make = (files, key = pubkey) => () => manifest({ tag: "v0.2.0", files, pubkey: key, date });
  assert.throws(make(dist("0.2.0", (f) => f.delete("Starpivot_0.2.0_x64_en-US.msi.sig"))), /没有找到/);
  assert.throws(make(dist("0.2.0", (f) => f.delete("Starpivot_0.2.0_macos-arm64.app.tar.gz"))), /没有找到/);
  assert.throws(make(dist("0.2.0", (f) => f.set("Starpivot_0.2.0_x64_en-US.msi", () => Buffer.from("坏的")))), /对不上/);
  assert.throws(make(dist("0.2.0"), keypair().pubkey), /对不上/);
  assert.throws(make(dist("0.1.9")), /没有写明版本 0.2.0/);
});
