// One Ed25519 identity per distributor. Never put the signing key in the project.
import { createPrivateKey, createPublicKey, generateKeyPairSync } from 'node:crypto';
import { existsSync, mkdirSync, readFileSync, writeFileSync } from 'node:fs';
import { join } from 'node:path';

if (!process.env.LOCALAPPDATA) throw new Error('需要 Windows 用户目录 LOCALAPPDATA');
const dir = join(process.env.LOCALAPPDATA, 'XML-Launcher', 'keys');
const secret = join(dir, 'update.pk8');
const publicFile = new URL('../src-tauri/update-public.key', import.meta.url);
const existing = existsSync(publicFile) && readFileSync(publicFile, 'utf8').trim();
if (existing && !existsSync(secret)) {
  throw new Error('此项目已有验签公钥。请从私人备份还原 ' + secret + '，不要覆盖公钥。');
}
mkdirSync(dir, {recursive:true});
if (!existsSync(secret)) {
  const {privateKey} = generateKeyPairSync('ed25519');
  writeFileSync(secret, privateKey.export({type:'pkcs8', format:'der'}), {flag:'wx', mode:0o600});
}
const key = createPrivateKey({key:readFileSync(secret), format:'der', type:'pkcs8'});
const pub = createPublicKey(key).export({format:'jwk'});
if (pub.crv !== 'Ed25519') throw new Error('需要 Ed25519 密钥');
const encoded = Buffer.from(pub.x, 'base64url').toString('base64');
if (existing && existing !== encoded) throw new Error('签名私钥与项目公钥不匹配，请检查备份。');
if (!existing) writeFileSync(publicFile, encoded, {flag:'wx'});
console.log('验签公钥已核对。请离线备份并妥善保管私钥，禁止上传。');
