// 发布用的脚本，package.yml 调用（在 app 目录运行）：
//   node scripts/release.js check [标签]            检查版本号；给了标签时还检查标签和更新签名密钥
//   node scripts/release.js verify <目录>          签过名的打包结束后，马上用公钥核对目录里每个安装包的签名
//   node scripts/release.js manifest <标签> <目录>  用目录里的安装包和 .sig 生成更新清单 latest.json（放进同一目录）
import { createHash, createPublicKey, verify } from "node:crypto";
import { readdirSync, readFileSync, writeFileSync } from "node:fs";
import { basename, join } from "node:path";
import { fileURLToPath } from "node:url";

const DOWNLOAD = "https://github.com/JupiterH/starpivot/releases/download";

/**
 * 版本号规则：正式版 x.y.z，预发布版 x.y.z-N（N 从 1 开始递增），标签是 v 加版本号。
 * Windows 的 MSI 只认数字：前两段不超过 255，后两段不超过 65535，所以不能用 beta.1 这样带字母的写法。
 * 返回问题说明，没问题返回 null。
 */
export function versionProblem(version) {
  const m = /^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)(?:-([1-9]\d*))?$/.exec(version);
  if (!m) return `版本号 ${version} 不合规则：正式版写 x.y.z，预发布版写 x.y.z-N（N 是从 1 开始的数字）`;
  const [major, minor, patch, pre = 0] = m.slice(1).map((n) => Number(n ?? 0));
  if (major > 255 || minor > 255 || patch > 65535 || pre > 65535) return `版本号 ${version} 超出 MSI 的上限（255.255.65535-65535）`;
  return null;
}

/** 发布前的检查，返回全部问题。tag 为空时只看版本号（平时打包）。 */
export function problems({ conf, pkg, tag, hasPrivateKey }) {
  const out = [versionProblem(conf.version)];
  if (conf.version !== pkg.version) out.push(`tauri.conf.json 是 ${conf.version}，package.json 是 ${pkg.version}，两边要一样`);
  if (tag) {
    if (tag !== `v${conf.version}`) out.push(`标签 ${tag} 和程序版本号 ${conf.version} 对不上，标签应该是 v${conf.version}`);
    if (!conf.plugins?.updater?.pubkey) out.push("tauri.conf.json 的 plugins.updater.pubkey 还没填更新签名公钥");
    if (!hasPrivateKey) out.push("仓库 Secrets 里没有 TAURI_SIGNING_PRIVATE_KEY（更新签名私钥）");
  }
  return out.filter(Boolean);
}

/** 公钥和签名都是「base64 包着 minisign 文本」；取出文本里第 line 行（从 0 起）的原始字节。 */
const minisign = (text, line) => Buffer.from(Buffer.from(text, "base64").toString("utf8").split("\n")[line] ?? "", "base64");

/**
 * 核对一个安装包的签名，和已安装的星枢更新时做的检查一样；不对就抛错，免得发出去一版谁也更新不了的。
 */
export function verifySignature(bytes, signature, pubkey, version) {
  const key = minisign(pubkey, 1), sig = minisign(signature, 1);
  if (key.length !== 42 || sig.length !== 74) throw new Error("公钥或签名的格式不对");
  if (!key.subarray(2, 10).equals(sig.subarray(2, 10))) throw new Error("签名用的私钥和 tauri.conf.json 里的公钥不是一对");
  const spki = Buffer.concat([Buffer.from("302a300506032b6570032100", "hex"), key.subarray(10)]);
  const hash = createHash("blake2b512").update(bytes).digest();
  if (!verify(null, hash, createPublicKey({ key: spki, format: "der", type: "spki" }), sig.subarray(10))) throw new Error("签名和文件内容对不上");
  const comment = Buffer.from(signature, "base64").toString("utf8");
  if (!comment.includes(`\tversion:${version}\n`)) throw new Error(`签名里没有写明版本 ${version}`);
}

/** 更新插件的平台名 → 安装包。装的是 msi 就更新 msi，是 setup.exe 就更新 setup.exe；都认不出时用 setup.exe。 */
const PLATFORMS = [
  ["windows-x86_64-msi", /_x64_.*\.msi$/],
  ["windows-x86_64-nsis", /_x64-setup\.exe$/],
  ["windows-x86_64", /_x64-setup\.exe$/],
  ["darwin-aarch64", /_macos-arm64\.app\.tar\.gz$/],
];

/** 更新清单。files：文件名 → 读内容的函数。缺哪个平台的安装包或签名都抛错。 */
export function manifest({ tag, files, pubkey, date }) {
  const version = tag.slice(1), platforms = {};
  for (const [platform, pattern] of PLATFORMS) {
    const name = [...files.keys()].find((n) => pattern.test(n));
    if (!name || !files.has(`${name}.sig`)) throw new Error(`${platform}：没有找到安装包或它的签名（.sig）`);
    const signature = files.get(`${name}.sig`)().toString("utf8").trim();
    try { verifySignature(files.get(name)(), signature, pubkey, version); } catch (e) { throw new Error(`${name}：${e.message}`); }
    platforms[platform] = { signature, url: `${DOWNLOAD}/${tag}/${name}` };
  }
  return { version, pub_date: date.toISOString(), platforms };
}

/** 目录（含子目录）里的文件：文件名 → 读内容的函数。 */
const filesIn = (dir) => new Map(readdirSync(dir, { recursive: true, withFileTypes: true }).filter((f) => f.isFile())
  .map((f) => [basename(f.name), () => readFileSync(join(f.parentPath, f.name))]));

if (process.argv[1] === fileURLToPath(import.meta.url)) {
  const [cmd, tag, dir] = process.argv.slice(2);
  const read = (p) => JSON.parse(readFileSync(new URL(p, import.meta.url), "utf8"));
  const conf = read("../src-tauri/tauri.conf.json");
  if (cmd === "check") {
    const found = problems({ conf, pkg: read("../package.json"), tag, hasPrivateKey: !!process.env.TAURI_SIGNING_PRIVATE_KEY });
    found.forEach((p) => console.error(`::error::${p}`));
    if (found.length) process.exit(1);
    console.log(`版本号 ${conf.version} 没问题`);
  } else if (cmd === "verify" && tag) {
    const files = filesIn(tag), signed = [...files.keys()].filter((n) => files.has(`${n}.sig`));
    if (!signed.length) throw new Error(`${tag} 里没有签过名的安装包`);
    for (const n of signed) {
      verifySignature(files.get(n)(), files.get(`${n}.sig`)().toString("utf8").trim(), conf.plugins.updater.pubkey, conf.version);
      console.log(`签名核对通过：${n}`);
    }
  } else if (cmd === "manifest" && tag && dir) {
    const files = filesIn(dir);
    const json = manifest({ tag, files, pubkey: conf.plugins.updater.pubkey, date: new Date() });
    writeFileSync(join(dir, "latest.json"), JSON.stringify(json, null, 2));
    console.log(JSON.stringify(json, null, 2));
  } else {
    console.error("用法：release.js check [标签] | verify <目录> | manifest <标签> <目录>");
    process.exit(2);
  }
}
