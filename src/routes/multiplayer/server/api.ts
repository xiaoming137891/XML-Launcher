import { call, CMD } from '$lib/api';
import { open } from '@tauri-apps/plugin-dialog';
import { hint } from '$lib/stores/hint';
export type Server = {
  origin?:string; id:string; name:string; dir:string; backup:string; export:string; publicAddress:string;
  mc:string; loader:string; loaderVersion:string; java:string; ram:number; jvm:string; args:string;
  entry:string; script:string; original:boolean; instance:string; mods:string[];
};
export type Library = {items:Server[];home:string;last:string;backup:string;export:string};
export type Properties = Record<string,string|number|boolean>;
export type Details = {properties:Properties;hash:string;entries:string[];mods:string[];files:string[];backups:string[];history:string[]; ops:{name:string}[];bans:{name:string}[];whitelist:{name:string}[];eula:boolean};
export type Running = {id:string;port:number;ready:boolean;seconds:number;players:string[];cpu:number;memory:number;stopping:boolean;force:boolean};
export type Status = {active:Running|null;id:string;seq:number;error:string;lines:string[];progress:{msg:string;done:number;total:number}|null};
export type Script = {source:string;codec:string;hash:string;approved:boolean};
export type Results = {archive:boolean;folder:string;bytes:number;options:{root:string;entries:string[];mods:number;worlds:string[];loader:string;mc:string}[];scripts:Record<string,{complex:boolean;java?:string;ram?:number;jvm?:string;entry?:string;args?:string}>};
export type Instance = {mods:{side:string;name:string}[];worlds:string[]};
export const loaders: Record<string,string> = {vanilla:'原版',fabric:'Fabric',forge:'Forge',neoforge:'NeoForge'};
export const join = (dir:string,name:string) => dir.replace(/[\\/]+$/,'')+'\\'+name;
export function fresh(lib:Library):Server {
  return {id:'',name:'我的服务器',dir:'',backup:lib.backup,export:lib.export,publicAddress:'',mc:'1.20.1',loader:'vanilla',loaderVersion:'',java:'',ram:2048,jvm:'',args:'',entry:'',script:'',original:false,instance:'',mods:[]};
}
export async function server<T=void>(op:string,p:Record<string,unknown>={}):Promise<T>{
  const result=await call<T>(CMD.serverAction,{op,p});
  if(result.code!==200) throw new Error(result.msg);
  return result.data as T;
}
export async function request<T>(cmd:string,args:Record<string,unknown>={}):Promise<T>{
  const result=await call<T>(cmd,args);
  if(result.code!==200) throw new Error(result.msg);
  return result.data as T;
}
export function report(error:unknown){hint('error',error instanceof Error?error.message:String(error));}
export async function browse(title:string,extensions:string[]=[],defaultPath?:string){
  try {return await open({title,multiple:false,directory:!extensions.length,defaultPath:defaultPath||undefined,filters:extensions.length?[{name:title,extensions}]:undefined});}
  catch(e){report(e);return null;}
}
export async function copy(text:string){try{await navigator.clipboard.writeText(text);hint('success','已复制到剪贴板');}catch {hint('error','无法写入剪贴板');}}
export function reveal(path:string){void request(CMD.openPath,{path}).catch(report);}
export const defaults:Properties = {
  'motd':'我的服务器','server-port':25565,'max-players':10,'online-mode':true,'white-list':false,'gamemode':'survival','difficulty':'normal',
  'hardcore':false,'pvp':true,'allow-flight':false,'enable-command-block':false,'spawn-protection':16,'level-name':'world','level-seed':'','level-type':'minecraft:normal','view-distance':10,'simulation-distance':10,'generate-structures':true
};
export function delta(current:Properties,original:Properties){return Object.fromEntries(Object.entries(current).filter(([key,v])=>String(v)!==String(original[key])));}
export function duration(sec:number){return [Math.floor(sec/3600),Math.floor(sec/60)%60,sec%60].map(n=>String(n).padStart(2,'0')).join(':');}
