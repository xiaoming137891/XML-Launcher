// Keep Windows resources, updater, package managers and WebView on the same release.
import { readFileSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const root = new URL('../', import.meta.url);
const files = new Map();
function load(name) {
  if (!files.has(name)) {
    const text = readFileSync(new URL(name, root), 'utf8');
    files.set(name, { original: text, next: text });
  }
  return files.get(name);
}
const mode = process.argv[2] ?? 'check';
if (!['check','sync','patch','minor','major'].includes(mode)) throw new Error('未知的版本操作');
const pkg = JSON.parse(load('package.json').original);
const current = pkg.version;
if (!/^(0|[1-9]\d*)\.(0|[1-9]\d*)\.(0|[1-9]\d*)$/.test(current)) throw new Error('请使用正式的三段版本号');
const parts = current.split('.').map(Number);
const increment = ['major','minor','patch'].indexOf(mode);
if (increment >= 0) {
  parts[increment]++;
  parts.fill(0, increment + 1);
}
if (parts.some(n => n > 65535)) throw new Error('超出 Windows 版本号范围');
const version = parts.join('.');
function replace(name, pattern) {
  const file = load(name);
  const matched = file.next.match(pattern);
  if (!matched) throw new Error('找不到版本字段 ' + name);
  file.next = file.next.replace(pattern, (_, prefix) => prefix + version);
}
const jsonVersion = /("version"\s*:\s*")\d+\.\d+\.\d+(?=")/;
replace('package.json', jsonVersion);
replace('package-lock.json', jsonVersion);
replace('package-lock.json', /("packages"\s*:\s*{\s*""\s*:\s*{[^}]*?"version"\s*:\s*")\d+\.\d+\.\d+(?=")/);
replace('src-tauri/Cargo.toml', /(\[package\][^\[]*?\bversion\s*=\s*")\d+\.\d+\.\d+(?=")/);
replace('src-tauri/Cargo.lock', /(name = "mc-launcher"\r?\nversion = ")\d+\.\d+\.\d+(?=")/);
replace('src-tauri/tauri.conf.json', jsonVersion);
replace('src-tauri/tauri.conf.json', /("title"\s*:\s*"XML v)\d+\.\d+\.\d+(?=")/);
replace('src/app.html', /(<title>XML v)\d+\.\d+\.\d+(?=<\/title>)/);
replace('src/lib/version.ts', /(export const APP_VERSION = ')\d+\.\d+\.\d+(?=')/);
const changed = [...files].filter(([, f]) => f.original !== f.next);
if (mode === 'check' && changed.length) throw new Error('版本不一致 ' + changed.map(([n]) => n).join(', '));
const written = [];
try {
  for (const [name, file] of changed) {
    const path = fileURLToPath(new URL(name, root));
    written.push([path, file.original]);
    writeFileSync(path, file.next);
  }
} catch (error) {
  for (const [path, original] of written.reverse()) writeFileSync(path, original);
  throw error;
}
console.log('XML v' + version + (changed.length ? ' 已同步版本信息' : ' 版本信息一致'));
