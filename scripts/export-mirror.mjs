// Export only an already signed GitHub Release. No account, write token or private key required.
import { createHash, createPublicKey, verify } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, statSync, writeFileSync } from 'node:fs';
import { join, resolve } from 'node:path';
import { fileURLToPath } from 'node:url';

const repo = 'xiaoming137891/xml-launcher';
const root = fileURLToPath(new URL('../', import.meta.url));
const manifestName = 'XML-update.json';
const exeName = 'XML.exe';
const maxBytes = 256 * 1024 * 1024;

function readAsset(path, limit) {
  const info = statSync(path);
  if (!info.isFile() || info.size > limit) throw new Error('附件大小或类型异常');
  return readFileSync(path);
}

function validate(raw) {
  const signed = JSON.parse(raw.toString('utf8'));
  const { manifest: m, signature } = signed;
  // Match the launcher's deny_unknown_fields before publishing a new mirror.
  if (Object.keys(signed).length !== 2 || !m || Object.keys(m).length !== 5 ||
      m.repository !== repo || typeof m.version !== 'string' ||
      !/^(0|[1-9]\d{0,19})\.(0|[1-9]\d{0,19})\.(0|[1-9]\d{0,19})$/.test(m.version) ||
      m.version.split('.').some(part => BigInt(part) > 0xffff_ffff_ffff_ffffn) ||
      typeof m.sha256 !== 'string' || !/^[a-f0-9]{64}$/.test(m.sha256) ||
      !Number.isSafeInteger(m.size) || m.size < 1 || m.size > maxBytes ||
      typeof m.notes !== 'string' || Buffer.byteLength(m.notes) > 16384 ||
      typeof signature !== 'string') throw new Error('清单内容或仓库不匹配');
  const x = Buffer.from(readFileSync(join(root, 'src-tauri/update-public.key'),'utf8').trim(),'base64');
  const publicKey = createPublicKey({key:{kty:'OKP',crv:'Ed25519',x:x.toString('base64url')},format:'jwk'});
  // Match the field order of Manifest::message() in commands/update/mod.rs.
  const {repository,version,sha256,size,notes} = m;
  const message = Buffer.from('XML:windows-x64:manifest:1\0' + JSON.stringify({repository,version,sha256,size,notes}));
  if (!verify(null, message, publicKey, Buffer.from(signature,'base64'))) throw new Error('更新签名无效');
  return m;
}

function deltas(source,m) {
  const path = join(source,'XML-delta.json');
  if (!existsSync(path)) return [];
  const raw = readAsset(path,96*1024);
  const {index, signature}=JSON.parse(raw);
  const {repository,version,target,patches}=index;
  const x=Buffer.from(readFileSync(join(root,'src-tauri/update-public.key'),'utf8').trim(),'base64');
  const key=createPublicKey({key:{kty:'OKP',crv:'Ed25519',x:x.toString('base64url')},format:'jwk'});
  const msg=Buffer.from('XML:windows-x64:zstd-prefix:1\0'+JSON.stringify(index));
  if(repository!==repo || version!==m.version || target!==m.sha256 || !Array.isArray(patches) || patches.length>3 ||
     !verify(null,msg,key,Buffer.from(signature,'base64'))) throw Error('补丁签名或目标不匹配');
  const assets=[['XML-delta.json',raw]];
  for(const {from,base,sha256,size} of patches) {
    if(!/^\d+\.\d+\.\d+$/.test(from)|| !/^[a-f0-9]{64}$/.test(base)||!Number.isSafeInteger(size)||size<1||size>m.size*0.8) throw Error('补丁条目无效');
    const name=`XML-${from}-to-${version}.patch`;
    const data=readAsset(join(source,name),size);
    if(data.length!==size || createHash('sha256').update(data).digest('hex')!==sha256) throw Error('补丁已损坏');
    assets.push([name,data]);
  }
  return assets;
}

function main() {
  const source = process.argv[2];
  if (!source || process.argv.length > 3) throw new Error('用法为 npm run mirror:export -- <同一次正式发布的附件目录>');
  const raw = readAsset(join(source, manifestName), 96 * 1024);
  const m = validate(raw);
  const exe = readAsset(join(source, exeName), m.size);
  if (exe.length !== m.size || createHash('sha256').update(exe).digest('hex') !== m.sha256) {
    throw new Error('XML.exe 与已签名的清单不匹配');
  }
  const patches=deltas(source,m);
  // Never mix files from previous exports or overwrite a release in place.
  const out = resolve(root, '发布包', 'mirror-v' + m.version);
  mkdirSync(join(root, '发布包'), {recursive:true});
  mkdirSync(out);
  const folder = join(out, 'v' + m.version);
  mkdirSync(folder);
  for (const [name,data] of patches) writeFileSync(join(folder,name),data,{flag:'wx'});
  writeFileSync(join(folder, exeName), exe, {flag:'wx'});
  writeFileSync(join(out, manifestName), raw, {flag:'wx'});
  console.log('已在本地生成镜像目录 ' + out + '，未上传任何文件。');
}
try { main(); }
catch (error) { console.error(error.message); process.exitCode = 1; }
