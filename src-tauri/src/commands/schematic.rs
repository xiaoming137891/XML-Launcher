//! 投影 / 原理图：递归扫描、重命名、打开、多格式 NBT 解析与 3D 预览数据。
//!
//! 支持：
//! - .litematic（Litematica）
//! - .schem（Sponge / WorldEdit）
//! - .schematic（WorldEdit / MCEdit 旧版）
//! - .schematica（Schematica）
//! - .nbt（原版结构方块 / 裸 NBT）
//!
//! 解析在 spawn_blocking 中执行，优先保留非空气方块的精确坐标，
//! 前端再分帧构建 InstancedMesh，避免大投影阻塞界面。

use crate::error::{to_resp, ApiResp, AppError, AppResult};
use crate::util;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use flate2::read::{GzDecoder, ZlibDecoder};
use serde::Serialize;
use std::collections::HashMap;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;
use walkdir::WalkDir;

const MAX_FILE_BYTES: u64 = 128 * 1024 * 1024;
const MAX_NBT_BYTES: usize = 256 * 1024 * 1024;
const MAX_ARRAY_ITEMS: usize = 64_000_000;
const MAX_BYTE_ARRAY: usize = 192 * 1024 * 1024;
const MAX_NBT_DEPTH: usize = 96;
const MAX_PREVIEW_CELLS: u64 = 524_288;
const MAX_DIMENSION: u32 = 65536;
const MAX_SCAN_VOLUME: u64 = 220_000_000;
const SUPPORTED: &[&str] = &["litematic", "schem", "schematic", "schematica", "nbt"];

const COLOR_NAMES: [&str; 16] = [
    "white",
    "orange",
    "magenta",
    "light_blue",
    "yellow",
    "lime",
    "pink",
    "gray",
    "light_gray",
    "cyan",
    "purple",
    "blue",
    "brown",
    "green",
    "red",
    "black",
];

#[derive(Debug, Clone, Serialize)]
pub struct SchematicEntry {
    /// 相对 schematics 目录的路径，统一使用 /
    pub file: String,
    pub name: String,
    pub folder: String,
    pub format: String,
    pub size: u64,
    pub modified: u64,
}

/// 材料清单的一项：id 已包含完整方块状态（若存在）。
#[derive(Debug, Clone, Serialize)]
pub struct MaterialEntry {
    pub id: String,
    pub count: u64,
}

#[derive(Debug, Clone, Serialize)]
pub struct SchematicPreview {
    pub format: String,
    pub extension: String,
    pub width: u32,
    pub height: u32,
    pub length: u32,
    pub grid_width: u32,
    pub grid_height: u32,
    pub grid_length: u32,
    pub stride: u32,
    pub downsampled: bool,
    /// palette[0] 固定为 air，blocks 中 0 表示空气
    pub palette: Vec<String>,
    /// 小端 u16 调色板索引，顺序 (y * grid_length + z) * grid_width + x
    pub blocks: String,
    /// 大投影使用“非空气方块列表”，而不是稠密网格
    pub sparse: bool,
    /// 稀疏坐标：每个方块 x,y,z 三个 u16 小端，按 y,z,x 排序
    pub sparse_positions: String,
    /// 稀疏调色板索引：每个方块一个 u16 小端
    pub sparse_pids: String,
    pub block_count: u32,
    pub non_air_blocks: u64,
    /// 精确材料统计；同一方块的不同状态分别计数
    pub materials: Vec<MaterialEntry>,
    pub warning: String,
}

fn normalize_format(ext: &str) -> String {
    let lower = ext.to_ascii_lowercase();
    if SUPPORTED.contains(&lower.as_str()) {
        lower
    } else {
        String::new()
    }
}

fn format_from_path(path: &Path) -> String {
    path.extension()
        .and_then(|e| e.to_str())
        .map(normalize_format)
        .unwrap_or_default()
}

fn schematic_path(root: &Path, file: &str) -> AppResult<PathBuf> {
    let rel = file.trim().replace('\\', "/");
    if rel.is_empty()
        || rel
            .split('/')
            .any(|p| p.is_empty() || p == "." || p == "..")
    {
        return Err(AppError::param("非法投影文件路径"));
    }
    let format = Path::new(&rel)
        .extension()
        .and_then(|e| e.to_str())
        .map(normalize_format)
        .unwrap_or_default();
    if format.is_empty() {
        return Err(AppError::param("不支持的投影格式"));
    }
    let target = util::safe_join(root, &rel).ok_or_else(|| AppError::param("非法投影文件路径"))?;
    if !target.is_file() {
        return Err(AppError::param("投影文件不存在"));
    }
    if !target.canonicalize()?.starts_with(root.canonicalize()?) {
        return Err(AppError::param("投影位于游戏目录之外"));
    }
    Ok(target)
}

// ---------------- 扫描 / 文件操作 ----------------

/// 递归扫描 schematics 下全部支持的投影文件，返回相对路径。
#[tauri::command]
pub fn scan_schematics(version: String) -> ApiResp<Vec<SchematicEntry>> {
    let r = (|| -> AppResult<Vec<SchematicEntry>> {
        if version.trim().is_empty() {
            return Err(AppError::param("请先选择一个游戏版本"));
        }
        let root = super::library::runtime_folder(&version, "schematics")?;
        let mut out = Vec::new();
        if !root.is_dir() {
            return Ok(out);
        }
        for item in WalkDir::new(&root)
            .follow_links(false)
            .max_depth(64)
            .into_iter()
            .filter_map(|e| e.ok())
        {
            if !item.file_type().is_file() {
                continue;
            }
            let path = item.path();
            let format = format_from_path(path);
            if format.is_empty() {
                continue;
            }
            let rel = match path.strip_prefix(&root) {
                Ok(p) => p.to_string_lossy().replace('\\', "/"),
                Err(_) => continue,
            };
            let name = path
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_string();
            let folder = Path::new(&rel)
                .parent()
                .map(|p| p.to_string_lossy().replace('\\', "/"))
                .unwrap_or_default();
            let meta = item.metadata().ok();
            out.push(SchematicEntry {
                file: rel,
                name,
                folder,
                format,
                size: meta.as_ref().map(|m| m.len()).unwrap_or(0),
                modified: meta
                    .and_then(|m| m.modified().ok())
                    .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
                    .map(|d| d.as_secs())
                    .unwrap_or(0),
            });
        }
        out.sort_by(|a, b| {
            a.folder
                .to_lowercase()
                .cmp(&b.folder.to_lowercase())
                .then(a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        Ok(out)
    })();
    to_resp(r)
}

fn sanitize_file_stem(input: &str) -> AppResult<String> {
    let raw = input.trim();
    if raw.is_empty() {
        return Err(AppError::param("名称不能为空"));
    }
    if raw.chars().count() > 120 {
        return Err(AppError::param("名称不能超过 120 个字符"));
    }
    if raw.contains('/') || raw.contains('\\') || raw.contains("..") {
        return Err(AppError::param("名称不能包含路径分隔符"));
    }
    let cleaned: String = raw.chars().filter(|c| !":*?\"<>|".contains(*c)).collect();
    let cleaned = cleaned.trim().trim_matches('.').trim().to_string();
    if cleaned.is_empty() {
        return Err(AppError::param("名称无效"));
    }
    Ok(cleaned)
}

#[tauri::command]
pub fn rename_schematic(version: String, file: String, new_name: String) -> ApiResp<String> {
    let r = (|| -> AppResult<String> {
        let root = super::library::writable_folder(&version, "schematics")?;
        let old = schematic_path(&root, &file)?;
        let ext = old
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or("litematic")
            .to_ascii_lowercase();
        let mut stem = sanitize_file_stem(&new_name)?;
        let lower = stem.to_ascii_lowercase();
        for supported in SUPPORTED {
            let suffix = format!(".{}", supported);
            if lower.ends_with(&suffix) {
                stem.truncate(stem.len() - suffix.len());
                break;
            }
        }
        let stem = stem.trim().trim_matches('.').trim().to_string();
        if stem.is_empty() {
            return Err(AppError::param("名称无效"));
        }
        let parent = old.parent().unwrap_or(root.as_path());
        let new_path = parent.join(format!("{}.{}", stem, ext));
        if new_path == old {
            return Err(AppError::param("新名称与当前名称相同"));
        }
        if new_path.exists() {
            return Err(AppError::param("目标文件已存在"));
        }
        fs::rename(&old, &new_path)?;
        Ok(new_path
            .strip_prefix(&root)
            .map(|p| p.to_string_lossy().replace('\\', "/"))
            .unwrap_or_else(|_| format!("{}.{}", stem, ext)))
    })();
    to_resp(r)
}

#[tauri::command]
pub fn delete_schematic(version: String, file: String) -> ApiResp<()> {
    let r = (|| -> AppResult<()> {
        let root = super::library::writable_folder(&version, "schematics")?;
        let path = schematic_path(&root, &file)?;
        fs::remove_file(path)?;
        Ok(())
    })();
    to_resp(r)
}

#[tauri::command]
pub fn open_schematic(version: String, file: String) -> ApiResp<()> {
    let r = (|| -> AppResult<()> {
        let root = super::library::runtime_folder(&version, "schematics")?;
        let path = schematic_path(&root, &file)?;
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;
            std::process::Command::new("explorer")
                .raw_arg(format!("/select,\"{}\"", path.to_string_lossy()))
                .creation_flags(0x08000000)
                .spawn()
                .map_err(|e| AppError::inner(format!("打开投影文件失败：{}", e)))?;
            Ok(())
        }
        #[cfg(not(target_os = "windows"))]
        {
            let parent = path.parent().unwrap_or(Path::new("."));
            std::process::Command::new("xdg-open")
                .arg(parent)
                .spawn()
                .map_err(|e| AppError::inner(format!("打开目录失败：{}", e)))?;
            Ok(())
        }
    })();
    to_resp(r)
}

// ---------------- NBT 解析 ----------------

#[derive(Debug, Clone)]
enum Nbt {
    End,
    Byte(i8),
    Short(i16),
    Int(i32),
    Long(i64),
    Float,
    Double,
    ByteArray(Vec<u8>),
    String(String),
    List(Vec<Nbt>),
    Compound(HashMap<String, Nbt>),
    IntArray(Vec<i32>),
    LongArray(Vec<i64>),
}

impl Nbt {
    fn as_i32(&self) -> Option<i32> {
        match self {
            Nbt::Byte(v) => Some(*v as i32),
            Nbt::Short(v) => Some(*v as i32),
            Nbt::Int(v) => Some(*v),
            Nbt::Long(v) => i32::try_from(*v).ok(),
            _ => None,
        }
    }
    fn as_compound(&self) -> Option<&HashMap<String, Nbt>> {
        if let Nbt::Compound(c) = self {
            Some(c)
        } else {
            None
        }
    }
    fn as_list(&self) -> Option<&[Nbt]> {
        if let Nbt::List(l) = self {
            Some(l)
        } else {
            None
        }
    }
    fn as_byte_array(&self) -> Option<&[u8]> {
        if let Nbt::ByteArray(v) = self {
            Some(v)
        } else {
            None
        }
    }
    fn as_int_array(&self) -> Option<Vec<i32>> {
        match self {
            Nbt::IntArray(v) => Some(v.clone()),
            Nbt::List(l) => {
                let mut out = Vec::with_capacity(l.len());
                for v in l {
                    out.push(v.as_i32()?);
                }
                Some(out)
            }
            _ => None,
        }
    }
    fn as_long_array(&self) -> Option<Vec<i64>> {
        if let Nbt::LongArray(v) = self {
            Some(v.clone())
        } else {
            None
        }
    }
    fn as_string(&self) -> Option<&str> {
        if let Nbt::String(s) = self {
            Some(s)
        } else {
            None
        }
    }
}

struct NbtReader<'a> {
    data: &'a [u8],
    pos: usize,
}

impl<'a> NbtReader<'a> {
    fn new(data: &'a [u8]) -> Self {
        Self { data, pos: 0 }
    }

    fn take(&mut self, n: usize) -> AppResult<&'a [u8]> {
        let end = self
            .pos
            .checked_add(n)
            .ok_or_else(|| AppError::param("NBT 数据长度异常"))?;
        if end > self.data.len() {
            return Err(AppError::param("NBT 数据不完整或被截断"));
        }
        let out = &self.data[self.pos..end];
        self.pos = end;
        Ok(out)
    }

    fn u8(&mut self) -> AppResult<u8> {
        Ok(self.take(1)?[0])
    }
    fn i16(&mut self) -> AppResult<i16> {
        Ok(i16::from_be_bytes(self.take(2)?.try_into().unwrap()))
    }
    fn i32(&mut self) -> AppResult<i32> {
        Ok(i32::from_be_bytes(self.take(4)?.try_into().unwrap()))
    }
    fn i64(&mut self) -> AppResult<i64> {
        Ok(i64::from_be_bytes(self.take(8)?.try_into().unwrap()))
    }
    fn f32(&mut self) -> AppResult<f32> {
        Ok(f32::from_bits(u32::from_be_bytes(
            self.take(4)?.try_into().unwrap(),
        )))
    }
    fn f64(&mut self) -> AppResult<f64> {
        Ok(f64::from_bits(u64::from_be_bytes(
            self.take(8)?.try_into().unwrap(),
        )))
    }
    fn len(&mut self) -> AppResult<usize> {
        self.len_bytes(MAX_ARRAY_ITEMS)
    }

    fn len_bytes(&mut self, max: usize) -> AppResult<usize> {
        let v = self.i32()?;
        if v < 0 {
            return Err(AppError::param("NBT 长度为负数"));
        }
        let v = v as usize;
        if v > max {
            return Err(AppError::param("NBT 数组过大，已拒绝解析"));
        }
        Ok(v)
    }
    fn string(&mut self) -> AppResult<String> {
        let len = self.i16()?;
        if len < 0 {
            return Err(AppError::param("NBT 字符串长度异常"));
        }
        let bytes = self.take(len as usize)?;
        String::from_utf8(bytes.to_vec())
            .map_err(|_| AppError::param("NBT 字符串包含非法 UTF-8 数据"))
    }

    fn payload(&mut self, tag: u8, depth: usize) -> AppResult<Nbt> {
        if depth > MAX_NBT_DEPTH {
            return Err(AppError::param("NBT 嵌套层级过深"));
        }
        match tag {
            0 => Ok(Nbt::End),
            1 => Ok(Nbt::Byte(self.u8()? as i8)),
            2 => Ok(Nbt::Short(self.i16()?)),
            3 => Ok(Nbt::Int(self.i32()?)),
            4 => Ok(Nbt::Long(self.i64()?)),
            5 => {
                self.f32()?;
                Ok(Nbt::Float)
            }
            6 => {
                self.f64()?;
                Ok(Nbt::Double)
            }
            7 => {
                let len = self.len_bytes(MAX_BYTE_ARRAY)?;
                let bytes = self.take(len)?.to_vec();
                Ok(Nbt::ByteArray(bytes))
            }
            8 => Ok(Nbt::String(self.string()?)),
            9 => {
                let elem = self.u8()?;
                let len = self.len()?;
                if elem == 0 && len > 0 {
                    return Err(AppError::param("NBT 列表元素类型非法"));
                }
                let mut list = Vec::with_capacity(len.min(1_000_000));
                for _ in 0..len {
                    list.push(self.payload(elem, depth + 1)?);
                }
                Ok(Nbt::List(list))
            }
            10 => Ok(Nbt::Compound(self.compound(depth + 1)?)),
            11 => {
                let len = self.len()?;
                if len > self.data.len().saturating_sub(self.pos) / 4 {
                    return Err(AppError::param("NBT IntArray 数据不完整"));
                }
                let mut out = Vec::with_capacity(len);
                for _ in 0..len {
                    out.push(self.i32()?);
                }
                Ok(Nbt::IntArray(out))
            }
            12 => {
                let len = self.len()?;
                if len > self.data.len().saturating_sub(self.pos) / 8 {
                    return Err(AppError::param("NBT LongArray 数据不完整"));
                }
                let mut out = Vec::with_capacity(len);
                for _ in 0..len {
                    out.push(self.i64()?);
                }
                Ok(Nbt::LongArray(out))
            }
            _ => Err(AppError::param(format!("未知的 NBT 标签类型 {}", tag))),
        }
    }

    fn compound(&mut self, depth: usize) -> AppResult<HashMap<String, Nbt>> {
        let mut out = HashMap::new();
        loop {
            let tag = self.u8()?;
            if tag == 0 {
                break;
            }
            let name = self.string()?;
            let value = self.payload(tag, depth)?;
            out.insert(name, value);
        }
        Ok(out)
    }
}

fn read_limited<R: Read>(mut reader: R, max: usize) -> AppResult<Vec<u8>> {
    let mut out = Vec::new();
    reader
        .by_ref()
        .take(max as u64 + 1)
        .read_to_end(&mut out)
        .map_err(|e| AppError::param(format!("解压 NBT 失败：{}", e)))?;
    if out.len() > max {
        return Err(AppError::param("NBT 解压后数据过大，已拒绝解析"));
    }
    Ok(out)
}

fn load_nbt(path: &Path) -> AppResult<HashMap<String, Nbt>> {
    let meta = fs::metadata(path)?;
    if meta.len() == 0 {
        return Err(AppError::param("投影文件为空"));
    }
    if meta.len() > MAX_FILE_BYTES {
        return Err(AppError::param(format!(
            "投影文件超过 {} MB，暂不支持预览",
            MAX_FILE_BYTES / 1024 / 1024
        )));
    }
    let raw = fs::read(path)?;
    let data = if raw.starts_with(&[0x1f, 0x8b]) {
        read_limited(GzDecoder::new(&raw[..]), MAX_NBT_BYTES)?
    } else if raw.len() > 2 && raw[0] == 0x78 {
        read_limited(ZlibDecoder::new(&raw[..]), MAX_NBT_BYTES)?
    } else {
        if raw.len() > MAX_NBT_BYTES {
            return Err(AppError::param("NBT 数据过大"));
        }
        raw
    };
    let mut reader = NbtReader::new(&data);
    let tag = reader.u8()?;
    if tag != 10 {
        return Err(AppError::param("投影文件根节点不是 NBT Compound"));
    }
    let _name = reader.string()?;
    reader.compound(0)
}

// ---------------- 方块名称与调色板 ----------------

fn normalize_base_name(base: &str) -> String {
    let base = base.trim();
    if base.is_empty() {
        return "minecraft:air".to_string();
    }
    let mut lower = base.to_ascii_lowercase();
    if !lower.contains(':') {
        lower = format!("minecraft:{}", lower);
    }
    if lower == "minecraft:air" || lower == "minecraft:cave_air" || lower == "minecraft:void_air" {
        "minecraft:air".to_string()
    } else {
        lower
    }
}

fn normalize_properties(raw: &str) -> Vec<(String, String)> {
    let mut props = Vec::new();
    for part in raw.split(',') {
        let mut kv = part.splitn(2, '=');
        let Some(key) = kv.next().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        let Some(value) = kv.next().map(str::trim).filter(|s| !s.is_empty()) else {
            continue;
        };
        props.push((key.to_ascii_lowercase(), value.to_ascii_lowercase()));
    }
    props.sort_by(|a, b| a.0.cmp(&b.0));
    props.dedup_by(|a, b| a.0 == b.0);
    props
}

fn join_state(base: &str, props: &[(String, String)]) -> String {
    if props.is_empty() {
        base.to_string()
    } else {
        format!(
            "{}[{}]",
            base,
            props
                .iter()
                .map(|(k, v)| format!("{}={}", k, v))
                .collect::<Vec<_>>()
                .join(",")
        )
    }
}

/// 保留完整方块状态，并按属性名排序，保证同状态的统计键稳定。
fn normalize_block_name(name: &str) -> String {
    let trimmed = name.trim();
    let (base_raw, prop_raw) = match trimmed.find('[') {
        Some(i) => {
            let rest = trimmed[i + 1..].trim_end_matches(']');
            (&trimmed[..i], rest)
        }
        None => (trimmed, ""),
    };
    let base = normalize_base_name(base_raw);
    if base == "minecraft:air" {
        return base;
    }
    let props = normalize_properties(prop_raw);
    join_state(&base, &props)
}

/// 从 Litematica / 结构方块的 palette 条目中读取 Name + Properties。
fn compound_state_name(c: &HashMap<String, Nbt>) -> AppResult<String> {
    let name = c
        .get("Name")
        .and_then(|v| v.as_string())
        .ok_or_else(|| AppError::param("投影调色板缺少方块 Name"))?;
    let mut props = Vec::new();
    if let Some(properties) = c.get("Properties").and_then(|v| v.as_compound()) {
        for (key, value) in properties {
            if let Some(text) = value.as_string() {
                props.push((key.to_ascii_lowercase(), text.to_ascii_lowercase()));
            }
        }
    }
    props.sort_by(|a, b| a.0.cmp(&b.0));
    props.dedup_by(|a, b| a.0 == b.0);
    Ok(normalize_block_name(&join_state(name, &props)))
}

fn bump_material(counts: &mut Vec<u64>, pid: u16) {
    if pid == 0 {
        return;
    }
    let idx = pid as usize;
    if idx >= counts.len() {
        counts.resize(idx + 1, 0);
    }
    counts[idx] = counts[idx].saturating_add(1);
}

fn materials_from_counts(counts: &[u64], palette: &[String]) -> Vec<MaterialEntry> {
    let mut out: Vec<MaterialEntry> = counts
        .iter()
        .enumerate()
        .skip(1)
        .filter(|(_, count)| **count > 0)
        .map(|(pid, count)| MaterialEntry {
            id: palette
                .get(pid)
                .cloned()
                .unwrap_or_else(|| "minecraft:unknown".to_string()),
            count: *count,
        })
        .collect();
    out.sort_by(|a, b| b.count.cmp(&a.count).then_with(|| a.id.cmp(&b.id)));
    out
}

struct PaletteOut {
    names: Vec<String>,
    map: HashMap<String, u16>,
    unknown: u16,
}

impl PaletteOut {
    fn new() -> Self {
        let mut map = HashMap::new();
        map.insert("minecraft:air".to_string(), 0u16);
        Self {
            names: vec!["minecraft:air".to_string()],
            map,
            unknown: u16::MAX,
        }
    }

    fn index(&mut self, name: &str) -> u16 {
        let n = normalize_block_name(name);
        if n == "minecraft:air" {
            return 0;
        }
        if let Some(v) = self.map.get(&n) {
            return *v;
        }
        if self.names.len() < u16::MAX as usize {
            let idx = self.names.len() as u16;
            self.names.push(n.clone());
            self.map.insert(n, idx);
            return idx;
        }
        if self.unknown == u16::MAX {
            let idx = u16::MAX;
            self.names.push("minecraft:unknown".to_string());
            self.unknown = idx;
        }
        self.unknown
    }
}

fn legacy_colored_name(prefix: &str, _id: u16, data: u8) -> String {
    if data < 16 {
        format!("minecraft:{}_{}", COLOR_NAMES[data as usize], prefix)
    } else {
        format!("minecraft:{}", prefix)
    }
}

fn legacy_block_name(id: u16, data: u8) -> String {
    let name = match id {
        0 => return "minecraft:air".to_string(),
        1 => "stone",
        2 => "grass_block",
        3 => "dirt",
        4 => "cobblestone",
        5 => "oak_planks",
        6 => "oak_sapling",
        7 => "bedrock",
        8 | 9 => "water",
        10 | 11 => "lava",
        12 => "sand",
        13 => "gravel",
        14 => "gold_ore",
        15 => "iron_ore",
        16 => "coal_ore",
        17 => "oak_log",
        18 => "oak_leaves",
        19 => "sponge",
        20 => "glass",
        21 => "lapis_ore",
        22 => "lapis_block",
        23 => "dispenser",
        24 => "sandstone",
        25 => "note_block",
        26 => "red_bed",
        27 => "powered_rail",
        28 => "detector_rail",
        29 => "sticky_piston",
        30 => "cobweb",
        31 => "grass",
        32 => "dead_bush",
        33 => "piston",
        34 => "piston_head",
        35 => return legacy_colored_name("wool", id, data),
        37 => "dandelion",
        38 => "poppy",
        39 => "brown_mushroom",
        40 => "red_mushroom",
        41 => "gold_block",
        42 => "iron_block",
        43 => "smooth_stone_slab",
        44 => "stone_slab",
        45 => "bricks",
        46 => "tnt",
        47 => "bookshelf",
        48 => "mossy_cobblestone",
        49 => "obsidian",
        50 => "torch",
        51 => "fire",
        52 => "spawner",
        53 => "oak_stairs",
        54 => "chest",
        55 => "redstone_wire",
        56 => "diamond_ore",
        57 => "diamond_block",
        58 => "crafting_table",
        59 => "wheat",
        60 => "farmland",
        61 => "furnace",
        62 => "furnace",
        63 => "oak_sign",
        64 => "oak_door",
        65 => "ladder",
        66 => "rail",
        67 => "cobblestone_stairs",
        68 => "oak_wall_sign",
        69 => "lever",
        70 => "stone_pressure_plate",
        71 => "iron_door",
        72 => "oak_pressure_plate",
        73 => "redstone_ore",
        74 => "redstone_ore",
        75 => "redstone_torch",
        76 => "redstone_torch",
        77 => "stone_button",
        78 => "snow",
        79 => "ice",
        80 => "snow_block",
        81 => "cactus",
        82 => "clay",
        83 => "sugar_cane",
        84 => "jukebox",
        85 => "oak_fence",
        86 => "pumpkin",
        87 => "netherrack",
        88 => "soul_sand",
        89 => "glowstone",
        90 => "nether_portal",
        91 => "carved_pumpkin",
        92 => "cake",
        93 => "repeater",
        94 => "repeater",
        95 => return legacy_colored_name("stained_glass", id, data),
        96 => "oak_trapdoor",
        97 => "infested_stone",
        98 => "stone_bricks",
        99 => "brown_mushroom_block",
        100 => "red_mushroom_block",
        101 => "iron_bars",
        102 => "glass_pane",
        103 => "melon",
        104 => "pumpkin_stem",
        105 => "melon_stem",
        106 => "vine",
        107 => "oak_fence_gate",
        108 => "brick_stairs",
        109 => "stone_brick_stairs",
        110 => "mycelium",
        111 => "lily_pad",
        112 => "nether_bricks",
        113 => "nether_brick_fence",
        114 => "nether_brick_stairs",
        115 => "nether_wart",
        116 => "enchanting_table",
        117 => "brewing_stand",
        118 => "cauldron",
        119 => "end_portal",
        120 => "end_portal_frame",
        121 => "end_stone",
        122 => "dragon_egg",
        123 => "redstone_lamp",
        124 => "redstone_lamp",
        125 => "oak_slab",
        126 => "oak_slab",
        127 => "cocoa",
        128 => "sandstone_stairs",
        129 => "emerald_ore",
        130 => "ender_chest",
        131 => "tripwire_hook",
        132 => "tripwire",
        133 => "emerald_block",
        134 => "spruce_stairs",
        135 => "birch_stairs",
        136 => "jungle_stairs",
        137 => "command_block",
        138 => "beacon",
        139 => "cobblestone_wall",
        140 => "flower_pot",
        141 => "carrots",
        142 => "potatoes",
        143 => "oak_button",
        144 => "skeleton_skull",
        145 => "anvil",
        146 => "trapped_chest",
        147 => "light_weighted_pressure_plate",
        148 => "heavy_weighted_pressure_plate",
        149 => "comparator",
        150 => "comparator",
        151 => "daylight_detector",
        152 => "redstone_block",
        153 => "nether_quartz_ore",
        154 => "hopper",
        155 => "quartz_block",
        156 => "quartz_stairs",
        157 => "activator_rail",
        158 => "dropper",
        159 => return legacy_colored_name("terracotta", id, data),
        160 => return legacy_colored_name("stained_glass_pane", id, data),
        161 => "acacia_leaves",
        162 => "acacia_log",
        163 => "acacia_stairs",
        164 => "dark_oak_stairs",
        165 => "slime_block",
        166 => "barrier",
        167 => "iron_trapdoor",
        168 => "prismarine",
        169 => "sea_lantern",
        170 => "hay_block",
        171 => return legacy_colored_name("carpet", id, data),
        172 => "terracotta",
        173 => "coal_block",
        174 => "packed_ice",
        175 => "sunflower",
        176 => "white_banner",
        177 => "white_wall_banner",
        178 => "daylight_detector",
        179 => "red_sandstone",
        180 => "red_sandstone_stairs",
        181 => "red_sandstone_slab",
        182 => "red_sandstone_slab",
        183 => "spruce_fence_gate",
        184 => "birch_fence_gate",
        185 => "jungle_fence_gate",
        186 => "dark_oak_fence_gate",
        187 => "acacia_fence_gate",
        188 => "spruce_fence",
        189 => "birch_fence",
        190 => "jungle_fence",
        191 => "dark_oak_fence",
        192 => "acacia_fence",
        193 => "spruce_door",
        194 => "birch_door",
        195 => "jungle_door",
        196 => "acacia_door",
        197 => "dark_oak_door",
        198 => "end_rod",
        199 => "chorus_plant",
        200 => "chorus_flower",
        201 => "purpur_block",
        202 => "purpur_pillar",
        203 => "purpur_stairs",
        204 => "purpur_slab",
        205 => "purpur_slab",
        206 => "end_stone_bricks",
        207 => "beetroots",
        208 => "dirt_path",
        209 => "end_gateway",
        210 => "repeating_command_block",
        211 => "chain_command_block",
        212 => "frosted_ice",
        213 => "magma_block",
        214 => "nether_wart_block",
        215 => "red_nether_bricks",
        216 => "bone_block",
        217 => "structure_void",
        218 => "observer",
        219 => "white_shulker_box",
        220 => "orange_shulker_box",
        221 => "magenta_shulker_box",
        222 => "light_blue_shulker_box",
        223 => "yellow_shulker_box",
        224 => "lime_shulker_box",
        225 => "pink_shulker_box",
        226 => "gray_shulker_box",
        227 => "light_gray_shulker_box",
        228 => "cyan_shulker_box",
        229 => "purple_shulker_box",
        230 => "blue_shulker_box",
        231 => "brown_shulker_box",
        232 => "green_shulker_box",
        233 => "red_shulker_box",
        234 => "black_shulker_box",
        235 => "white_glazed_terracotta",
        236 => "orange_glazed_terracotta",
        237 => "magenta_glazed_terracotta",
        238 => "light_blue_glazed_terracotta",
        239 => "yellow_glazed_terracotta",
        240 => "lime_glazed_terracotta",
        241 => "pink_glazed_terracotta",
        242 => "gray_glazed_terracotta",
        243 => "light_gray_glazed_terracotta",
        244 => "cyan_glazed_terracotta",
        245 => "purple_glazed_terracotta",
        246 => "blue_glazed_terracotta",
        247 => "brown_glazed_terracotta",
        248 => "green_glazed_terracotta",
        249 => "red_glazed_terracotta",
        250 => "black_glazed_terracotta",
        251 => return legacy_colored_name("concrete", id, data),
        252 => return legacy_colored_name("concrete_powder", id, data),
        255 => "structure_block",
        _ => "",
    };
    if name.is_empty() {
        format!("minecraft:legacy_{}_{}", id, data)
    } else {
        format!("minecraft:{}", name)
    }
}

// ---------------- 尺寸与采样 ----------------

fn div_ceil(v: u64, s: u64) -> u64 {
    if s <= 1 {
        v
    } else {
        (v + s - 1) / s
    }
}

fn sampled_shape(w: u64, h: u64, l: u64) -> (u64, u64, u64, u64) {
    let volume = w.saturating_mul(h).saturating_mul(l);
    if volume <= MAX_PREVIEW_CELLS {
        return (1, w, h, l);
    }
    let mut stride = ((volume as f64 / MAX_PREVIEW_CELLS as f64).cbrt().ceil() as u64).max(1);
    loop {
        let sw = div_ceil(w, stride);
        let sh = div_ceil(h, stride);
        let sl = div_ceil(l, stride);
        if sw.saturating_mul(sh).saturating_mul(sl) <= MAX_PREVIEW_CELLS {
            return (stride, sw, sh, sl);
        }
        stride += 1;
    }
}

fn output_index(x: u64, y: u64, z: u64, sw: u64, sl: u64) -> usize {
    ((y * sl + z) * sw + x) as usize
}

// ---------------- 各格式解析 ----------------

struct ParsedSparse {
    positions: String,
    pids: String,
    count: u32,
}

struct Parsed {
    format: String,
    extension: String,
    width: u32,
    height: u32,
    length: u32,
    stride: u32,
    grid_width: u32,
    grid_height: u32,
    grid_length: u32,
    palette: Vec<String>,
    grid: Vec<u16>,
    non_air: u64,
    materials: Vec<MaterialEntry>,
    warning: String,
    sparse: Option<ParsedSparse>,
}

fn dim_u32(v: i32, label: &str) -> AppResult<u32> {
    if v <= 0 {
        return Err(AppError::param(format!("{}必须大于 0", label)));
    }
    let v = v as u32;
    if v > MAX_DIMENSION {
        return Err(AppError::param(format!(
            "{}超过 {}，无法预览",
            label, MAX_DIMENSION
        )));
    }
    Ok(v)
}

fn compound_view<'a>(
    root: &'a HashMap<String, Nbt>,
    key: &str,
) -> Option<&'a HashMap<String, Nbt>> {
    root.get(key).and_then(|v| v.as_compound())
}

/// Litematica 新版本把 Position / Size 存成 {x,y,z} Compound，旧版为 IntArray。
fn vec3_field(compound: &HashMap<String, Nbt>, key: &str) -> Option<[i32; 3]> {
    if let Some(arr) = compound.get(key).and_then(|v| v.as_int_array()) {
        if arr.len() >= 3 {
            return Some([arr[0], arr[1], arr[2]]);
        }
    }
    let c = compound.get(key).and_then(|v| v.as_compound())?;
    Some([
        c.get("x").and_then(|v| v.as_i32())?,
        c.get("y").and_then(|v| v.as_i32())?,
        c.get("z").and_then(|v| v.as_i32())?,
    ])
}

/// Litematica 的 BlockStates 是连续位流（值可以跨两个 long），不是按 long 对齐。
fn packed_value(data: &[u64], bits: usize, index: usize) -> u64 {
    let bit_start = index.saturating_mul(bits);
    let word = bit_start / 64;
    let offset = bit_start % 64;
    let mask = if bits >= 64 {
        u64::MAX
    } else {
        (1u64 << bits) - 1
    };
    let mut value = data.get(word).copied().unwrap_or(0) >> offset;
    if offset + bits > 64 && word + 1 < data.len() {
        value |= data[word + 1] << (64 - offset);
    }
    value & mask
}

fn pick_compound<'a>(root: &'a HashMap<String, Nbt>) -> &'a HashMap<String, Nbt> {
    if let Some(s) = compound_view(root, "Schematic") {
        if s.contains_key("Blocks") || s.contains_key("Palette") || s.contains_key("BlockData") {
            return s;
        }
    }
    root
}

/// 小投影直接写网格。大外框先保存精确的非空气坐标，只有实际方块数
/// 也超限时才合并相邻格子。不能按遍历序号取样，否则会周期性删掉整列。
struct PreviewGrid {
    dims: [u32; 3],
    stride: u64,
    shape: [u64; 3],
    cells: Vec<u16>,
    blocks: Vec<(u16, u16, u16, u16)>,
}

impl PreviewGrid {
    fn new(w: u32, h: u32, l: u32) -> Self {
        let (stride, sw, sh, sl) = sampled_shape(w as u64, h as u64, l as u64);
        Self {
            dims: [w, h, l],
            stride,
            shape: [sw, sh, sl],
            cells: if stride == 1 {
                vec![0; (sw * sh * sl) as usize]
            } else {
                Vec::new()
            },
            blocks: Vec::new(),
        }
    }

    fn push(&mut self, x: u64, y: u64, z: u64, pid: u16) {
        if pid == 0 {
            return;
        }
        let [sw, sh, sl] = self.shape;
        let step = self.stride;
        if self.cells.is_empty() {
            if self.blocks.len() < MAX_PREVIEW_CELLS as usize {
                self.blocks.push((x as u16, y as u16, z as u16, pid));
                return;
            }
            self.cells = vec![0; (sw * sh * sl) as usize];
            for (bx, by, bz, id) in std::mem::take(&mut self.blocks) {
                self.cells
                    [output_index(bx as u64 / step, by as u64 / step, bz as u64 / step, sw, sl)] =
                    id;
            }
        }
        // 每个有方块的单元都要保留，后续的空气不能抹掉薄墙和边缘。
        self.cells[output_index(x / step, y / step, z / step, sw, sl)] = pid;
    }

    fn finish(self, extension: &str, format: &str, palette: Vec<String>, counts: &[u64]) -> Parsed {
        let [w, h, l] = self.dims;
        let sparse = self.cells.is_empty().then(|| sparse_data(self.blocks));
        let (stride, [sw, sh, sl]) = if sparse.is_some() {
            (1, [w as u64, h as u64, l as u64])
        } else {
            (self.stride, self.shape)
        };
        let warning = if stride > 1 {
            format!(
                "投影较大，预览已合并相邻方块（{}×{}×{} → {}×{}×{}）。材料数量按原文件统计。",
                w, h, l, sw, sh, sl
            )
        } else {
            String::new()
        };
        Parsed {
            format: format.to_string(),
            extension: extension.to_string(),
            width: w,
            height: h,
            length: l,
            stride: stride as u32,
            grid_width: sw as u32,
            grid_height: sh as u32,
            grid_length: sl as u32,
            materials: materials_from_counts(counts, &palette),
            palette,
            grid: self.cells,
            non_air: counts.iter().sum(),
            warning,
            sparse,
        }
    }
}

fn sparse_data(mut blocks: Vec<(u16, u16, u16, u16)>) -> ParsedSparse {
    blocks.sort_unstable_by_key(|&(x, y, z, _)| (y, z, x));
    // 多选区重叠时每格仅生成一个实例，避免共面闪烁。
    blocks.dedup_by_key(|(x, y, z, _)| (*x, *y, *z));
    let mut pos = Vec::with_capacity(blocks.len() * 6);
    let mut pids = Vec::with_capacity(blocks.len() * 2);
    for (x, y, z, pid) in &blocks {
        pos.extend_from_slice(&x.to_le_bytes());
        pos.extend_from_slice(&y.to_le_bytes());
        pos.extend_from_slice(&z.to_le_bytes());
        pids.extend_from_slice(&pid.to_le_bytes());
    }
    ParsedSparse {
        positions: STANDARD.encode(pos),
        pids: STANDARD.encode(pids),
        count: blocks.len() as u32,
    }
}

fn parse_litematic(root: &HashMap<String, Nbt>, extension: &str) -> AppResult<Parsed> {
    let regions = compound_view(root, "Regions")
        .ok_or_else(|| AppError::param("Litematica 文件缺少 Regions 数据"))?;
    struct Region {
        min: [i64; 3],
        size: [u64; 3],
        palette: Vec<String>,
        data: Vec<u64>,
        bits: usize,
    }
    let mut parsed_regions = Vec::new();
    for (_, value) in regions.iter() {
        let Some(region) = value.as_compound() else {
            continue;
        };
        let Some(pos) = vec3_field(region, "Position") else {
            continue;
        };
        let Some(size) = vec3_field(region, "Size") else {
            continue;
        };
        let mut min = [0i64; 3];
        let mut dims = [0u64; 3];
        for axis in 0..3 {
            let p = pos[axis] as i64;
            let s = size[axis] as i64;
            if s == 0 {
                dims[axis] = 0;
            } else if s > 0 {
                min[axis] = p;
                dims[axis] = s as u64;
            } else {
                min[axis] = p + s + 1;
                dims[axis] = (-s) as u64;
            }
        }
        if dims.iter().any(|v| *v == 0) {
            continue;
        }
        if dims.iter().any(|v| *v > MAX_DIMENSION as u64) {
            return Err(AppError::param("Litematica 区域尺寸过大，无法预览"));
        }
        let palette_list = region
            .get("BlockStatePalette")
            .and_then(|v| v.as_list())
            .ok_or_else(|| AppError::param("Litematica 区域缺少 BlockStatePalette"))?;
        if palette_list.is_empty() {
            return Err(AppError::param("Litematica 区域调色板为空"));
        }
        if palette_list.len() > 65_536 {
            return Err(AppError::param("Litematica 调色板条目过多，文件可能已损坏"));
        }
        let mut palette = Vec::with_capacity(palette_list.len());
        for item in palette_list {
            let compound = item
                .as_compound()
                .ok_or_else(|| AppError::param("Litematica 调色板条目格式错误"))?;
            palette.push(compound_state_name(compound)?);
        }
        let data = region
            .get("BlockStates")
            .and_then(|v| v.as_long_array())
            .ok_or_else(|| AppError::param("Litematica 区域缺少 BlockStates"))?
            .into_iter()
            .map(|x| x as u64)
            .collect::<Vec<_>>();
        if data.is_empty() {
            return Err(AppError::param("Litematica BlockStates 为空"));
        }
        let volume = dims[0].saturating_mul(dims[1]).saturating_mul(dims[2]);
        if volume == 0 || volume > MAX_SCAN_VOLUME {
            return Err(AppError::param("Litematica 区域体积过大，无法安全解析"));
        }
        let bits = if palette.len() <= 1 {
            2
        } else {
            (32u32 - ((palette.len() - 1) as u32).leading_zeros()) as usize
        }
        .max(2);
        let required_longs = ((volume as u128 * bits as u128 + 63) / 64) as usize;
        if data.len() < required_longs {
            return Err(AppError::param(format!(
                "Litematica BlockStates 数据不完整：需要 {} 个 long，实际 {} 个",
                required_longs,
                data.len()
            )));
        }
        parsed_regions.push(Region {
            min,
            size: dims,
            palette,
            data,
            bits,
        });
    }
    if parsed_regions.is_empty() {
        return Err(AppError::param("Litematica 中没有可读取的区域"));
    }
    let total_volume: u64 = parsed_regions
        .iter()
        .map(|r| {
            r.size[0]
                .saturating_mul(r.size[1])
                .saturating_mul(r.size[2])
        })
        .fold(0u64, u64::saturating_add);
    if total_volume > MAX_SCAN_VOLUME {
        return Err(AppError::param("Litematica 总体积过大，无法安全解析"));
    }
    let mut gmin = [i64::MAX; 3];
    let mut gmax = [i64::MIN; 3];
    for r in &parsed_regions {
        for a in 0..3 {
            gmin[a] = gmin[a].min(r.min[a]);
            gmax[a] = gmax[a].max(r.min[a] + r.size[a] as i64);
        }
    }
    let w = (gmax[0] - gmin[0]).max(0) as u32;
    let h = (gmax[1] - gmin[1]).max(0) as u32;
    let l = (gmax[2] - gmin[2]).max(0) as u32;
    let w = dim_u32(w as i32, "宽度")?;
    let h = dim_u32(h as i32, "高度")?;
    let l = dim_u32(l as i32, "长度")?;
    let mut grid = PreviewGrid::new(w, h, l);
    let mut out_palette = PaletteOut::new();
    let region_maps: Vec<Vec<u16>> = parsed_regions
        .iter()
        .map(|r| {
            r.palette
                .iter()
                .map(|name| out_palette.index(name))
                .collect()
        })
        .collect();
    let mut counts = vec![0u64; out_palette.names.len()];
    for (ri, r) in parsed_regions.iter().enumerate() {
        for ly in 0..r.size[1] {
            for lz in 0..r.size[2] {
                for lx in 0..r.size[0] {
                    let idx = ((ly * r.size[2] + lz) * r.size[0] + lx) as usize;
                    let pidx = packed_value(&r.data, r.bits, idx) as usize;
                    if pidx >= r.palette.len() {
                        return Err(AppError::param(format!(
                            "Litematica 方块索引越界：{} / {}",
                            pidx,
                            r.palette.len()
                        )));
                    }
                    let mapped = region_maps[ri][pidx];
                    if mapped == 0 {
                        continue;
                    }
                    bump_material(&mut counts, mapped);
                    let gx = r.min[0] + lx as i64;
                    let gy = r.min[1] + ly as i64;
                    let gz = r.min[2] + lz as i64;
                    let dx = gx - gmin[0];
                    let dy = gy - gmin[1];
                    let dz = gz - gmin[2];
                    if dx < 0 || dy < 0 || dz < 0 {
                        continue;
                    }
                    let (dx, dy, dz) = (dx as u64, dy as u64, dz as u64);
                    grid.push(dx, dy, dz, mapped);
                }
            }
        }
    }
    Ok(grid.finish(extension, "litematic", out_palette.names, &counts))
}

fn parse_sponge(root: &HashMap<String, Nbt>, extension: &str) -> AppResult<Parsed> {
    let root = pick_compound(root);
    let w = root.get("Width").and_then(|v| v.as_i32()).unwrap_or(0);
    let h = root.get("Height").and_then(|v| v.as_i32()).unwrap_or(0);
    let l = root.get("Length").and_then(|v| v.as_i32()).unwrap_or(0);
    let w = dim_u32(w, "宽度")?;
    let h = dim_u32(h, "高度")?;
    let l = dim_u32(l, "长度")?;
    let palette_comp =
        compound_view(root, "Palette").ok_or_else(|| AppError::param("Sponge 投影缺少 Palette"))?;
    let mut max_idx = 0i32;
    for (_, v) in palette_comp.iter() {
        if let Some(i) = v.as_i32() {
            max_idx = max_idx.max(i);
        }
    }
    if max_idx < 0 || max_idx > 65_000 {
        return Err(AppError::param("Sponge 调色板索引异常"));
    }
    let mut source_palette = vec!["minecraft:air".to_string(); (max_idx + 1) as usize];
    for (name, v) in palette_comp.iter() {
        if let Some(i) = v.as_i32() {
            if i >= 0 && (i as usize) < source_palette.len() {
                source_palette[i as usize] = normalize_block_name(name);
            }
        }
    }
    let data = root
        .get("BlockData")
        .and_then(|v| v.as_byte_array())
        .ok_or_else(|| AppError::param("Sponge 投影缺少 BlockData"))?;
    let volume = (w as u64) * (h as u64) * (l as u64);
    if volume > MAX_SCAN_VOLUME {
        return Err(AppError::param("投影体积过大，无法预览"));
    }
    let mut out_palette = PaletteOut::new();
    let source_map: Vec<u16> = source_palette
        .iter()
        .map(|name| out_palette.index(name))
        .collect();
    let mut grid = PreviewGrid::new(w, h, l);
    let mut counts = vec![0u64; out_palette.names.len()];
    let mut pos = 0usize;
    for y in 0..h as u64 {
        for z in 0..l as u64 {
            for x in 0..w as u64 {
                let mut value: u32 = 0;
                let mut shift = 0u32;
                loop {
                    let byte = *data
                        .get(pos)
                        .ok_or_else(|| AppError::param("Sponge BlockData 数据不完整"))?;
                    pos += 1;
                    value |= ((byte & 0x7f) as u32) << shift;
                    if byte & 0x80 == 0 {
                        break;
                    }
                    shift += 7;
                    if shift > 28 {
                        return Err(AppError::param("Sponge BlockData 变长整数异常"));
                    }
                }
                let mapped = source_map
                    .get(value as usize)
                    .copied()
                    .unwrap_or_else(|| out_palette.index("minecraft:unknown"));
                if mapped != 0 {
                    bump_material(&mut counts, mapped);
                }
                grid.push(x, y, z, mapped);
            }
        }
    }
    Ok(grid.finish(extension, "schem", out_palette.names, &counts))
}

fn parse_legacy(root: &HashMap<String, Nbt>, extension: &str) -> AppResult<Parsed> {
    let root = pick_compound(root);
    let w = root.get("Width").and_then(|v| v.as_i32()).unwrap_or(0);
    let h = root.get("Height").and_then(|v| v.as_i32()).unwrap_or(0);
    let l = root.get("Length").and_then(|v| v.as_i32()).unwrap_or(0);
    let w = dim_u32(w, "宽度")?;
    let h = dim_u32(h, "高度")?;
    let l = dim_u32(l, "长度")?;
    let blocks = root
        .get("Blocks")
        .and_then(|v| v.as_byte_array())
        .ok_or_else(|| AppError::param("旧版投影缺少 Blocks 数据"))?;
    let volume = (w as u64) * (h as u64) * (l as u64);
    if volume > MAX_SCAN_VOLUME {
        return Err(AppError::param("投影体积过大，无法预览"));
    }
    if (blocks.len() as u64) < volume {
        return Err(AppError::param("旧版投影 Blocks 数据不完整"));
    }
    let add_blocks = root.get("AddBlocks").and_then(|v| v.as_byte_array());
    let metadata = root.get("Data").and_then(|v| v.as_byte_array());
    let mut out_palette = PaletteOut::new();
    let mut name_cache: HashMap<(u16, u8), u16> = HashMap::new();
    let mut grid = PreviewGrid::new(w, h, l);
    let mut counts = vec![0u64; out_palette.names.len()];
    for y in 0..h as u64 {
        for z in 0..l as u64 {
            for x in 0..w as u64 {
                let idx = ((y * l as u64 + z) * w as u64 + x) as usize;
                let low = blocks.get(idx).copied().unwrap_or(0) as u16;
                let high = if let Some(add) = add_blocks {
                    add.get(idx / 2)
                        .map(|b| {
                            if idx % 2 == 0 {
                                (b & 0x0f) as u16
                            } else {
                                (b >> 4) as u16
                            }
                        })
                        .unwrap_or(0)
                } else {
                    0
                };
                let id = low | (high << 8);
                let mapped = if id == 0 {
                    0
                } else {
                    let data = metadata.and_then(|d| d.get(idx)).copied().unwrap_or(0);
                    let cache_key = (id, data);
                    if let Some(v) = name_cache.get(&cache_key) {
                        *v
                    } else {
                        let v = out_palette.index(&legacy_block_name(id, data));
                        name_cache.insert(cache_key, v);
                        v
                    }
                };
                if mapped != 0 {
                    bump_material(&mut counts, mapped);
                }
                grid.push(x, y, z, mapped);
            }
        }
    }
    Ok(grid.finish(
        extension,
        if extension == "schematica" {
            "schematica"
        } else {
            "schematic"
        },
        out_palette.names,
        &counts,
    ))
}

fn structure_palette(root: &HashMap<String, Nbt>) -> AppResult<Vec<String>> {
    let collect = |list: &[Nbt]| -> AppResult<Vec<String>> {
        let mut out = Vec::with_capacity(list.len());
        for item in list {
            let compound = item
                .as_compound()
                .ok_or_else(|| AppError::param("结构 NBT palette 条目格式错误"))?;
            out.push(compound_state_name(compound)?);
        }
        if out.is_empty() {
            return Err(AppError::param("结构 NBT palette 为空"));
        }
        Ok(out)
    };
    if let Some(list) = root.get("palette").and_then(|v| v.as_list()) {
        return collect(list);
    }
    if let Some(first) = root
        .get("palettes")
        .and_then(|v| v.as_list())
        .and_then(|list| list.first())
        .and_then(|v| v.as_list())
    {
        return collect(first);
    }
    Err(AppError::param("结构 NBT 缺少 palette"))
}

fn parse_structure(root: &HashMap<String, Nbt>, extension: &str) -> AppResult<Parsed> {
    let root = pick_compound(root);
    let palette_names = structure_palette(root)?;
    let blocks = root
        .get("blocks")
        .and_then(|v| v.as_list())
        .ok_or_else(|| AppError::param("结构 NBT 缺少 blocks"))?;
    let size = root
        .get("size")
        .and_then(|v| v.as_int_array())
        .unwrap_or_default();
    let mut w = size.first().copied().unwrap_or(0).max(0) as u32;
    let mut h = size.get(1).copied().unwrap_or(0).max(0) as u32;
    let mut l = size.get(2).copied().unwrap_or(0).max(0) as u32;
    if w == 0 || h == 0 || l == 0 {
        for block in blocks {
            let Some(c) = block.as_compound() else {
                continue;
            };
            let Some(pos) = c.get("pos").and_then(|v| v.as_int_array()) else {
                continue;
            };
            if pos.len() >= 3 {
                w = w.max((pos[0].max(0) as u32).saturating_add(1));
                h = h.max((pos[1].max(0) as u32).saturating_add(1));
                l = l.max((pos[2].max(0) as u32).saturating_add(1));
            }
        }
    }
    let w = dim_u32(w as i32, "宽度")?;
    let h = dim_u32(h as i32, "高度")?;
    let l = dim_u32(l as i32, "长度")?;
    let mut grid = PreviewGrid::new(w, h, l);
    let mut out_palette = PaletteOut::new();
    let source_map: Vec<u16> = palette_names
        .iter()
        .map(|name| out_palette.index(name))
        .collect();
    let mut counts = vec![0u64; out_palette.names.len()];
    for block in blocks {
        let Some(c) = block.as_compound() else {
            continue;
        };
        let Some(pos) = c.get("pos").and_then(|v| v.as_int_array()) else {
            continue;
        };
        if pos.len() < 3 {
            continue;
        }
        let x = pos[0];
        let y = pos[1];
        let z = pos[2];
        if x < 0 || y < 0 || z < 0 || x as u32 >= w || y as u32 >= h || z as u32 >= l {
            continue;
        }
        let state = c.get("state").and_then(|v| v.as_i32()).unwrap_or(0);
        if state < 0 || state as usize >= source_map.len() {
            return Err(AppError::param(format!(
                "结构 NBT 方块状态索引越界：{} / {}",
                state,
                source_map.len()
            )));
        }
        let mapped = source_map[state as usize];
        if mapped != 0 {
            bump_material(&mut counts, mapped);
        }
        let x = x as u64;
        let y = y as u64;
        let z = z as u64;
        grid.push(x, y, z, mapped);
    }
    Ok(grid.finish(extension, "nbt", out_palette.names, &counts))
}

fn parse_root(root: &HashMap<String, Nbt>, extension: &str, depth: usize) -> AppResult<Parsed> {
    if depth > 4 {
        return Err(AppError::param("投影嵌套层级过深"));
    }
    if root.contains_key("Regions") {
        return parse_litematic(root, extension);
    }
    if let Some(nested) = compound_view(root, "Schematic") {
        if nested.contains_key("Palette")
            || nested.contains_key("BlockData")
            || nested.contains_key("Blocks")
            || nested.contains_key("Regions")
        {
            return parse_root(nested, extension, depth + 1);
        }
    }
    if root.contains_key("Palette") && root.contains_key("BlockData") {
        return parse_sponge(root, extension);
    }
    if root.contains_key("Blocks") {
        return parse_legacy(root, extension);
    }
    if root.contains_key("size") && root.contains_key("blocks") {
        return parse_structure(root, extension);
    }
    Err(AppError::param(
        "无法识别的投影格式：支持 .litematic / .schem / .schematic / .schematica / .nbt",
    ))
}

fn parse_schematic_file(path: &Path) -> AppResult<SchematicPreview> {
    let extension = format_from_path(path);
    if extension.is_empty() {
        return Err(AppError::param("不支持的投影格式"));
    }
    let root = load_nbt(path)?;
    let parsed = parse_root(&root, &extension, 0)?;
    if let Some(sparse) = parsed.sparse {
        return Ok(SchematicPreview {
            format: parsed.format,
            extension: parsed.extension,
            width: parsed.width,
            height: parsed.height,
            length: parsed.length,
            grid_width: parsed.width,
            grid_height: parsed.height,
            grid_length: parsed.length,
            stride: 1,
            downsampled: false,
            palette: parsed.palette,
            blocks: String::new(),
            sparse: true,
            sparse_positions: sparse.positions,
            sparse_pids: sparse.pids,
            block_count: sparse.count,
            non_air_blocks: parsed.non_air,
            materials: parsed.materials,
            warning: parsed.warning,
        });
    }
    let mut raw = Vec::with_capacity(parsed.grid.len() * 2);
    for value in &parsed.grid {
        raw.extend_from_slice(&value.to_le_bytes());
    }
    let count = parsed.grid.iter().filter(|&&pid| pid != 0).count() as u32;
    Ok(SchematicPreview {
        format: parsed.format,
        extension: parsed.extension,
        width: parsed.width,
        height: parsed.height,
        length: parsed.length,
        grid_width: parsed.grid_width,
        grid_height: parsed.grid_height,
        grid_length: parsed.grid_length,
        stride: parsed.stride,
        downsampled: parsed.stride > 1,
        palette: parsed.palette,
        blocks: STANDARD.encode(raw),
        non_air_blocks: parsed.non_air,
        warning: parsed.warning,
        sparse: false,
        sparse_positions: String::new(),
        sparse_pids: String::new(),
        block_count: count,
        materials: parsed.materials,
    })
}

/// 解析投影并返回预览数据。解析在工作线程中执行，避免阻塞 UI。
#[tauri::command]
pub async fn read_schematic_preview(version: String, file: String) -> ApiResp<SchematicPreview> {
    let path = match super::library::runtime_folder(&version, "schematics")
        .and_then(|root| schematic_path(&root, &file))
    {
        Ok(p) => p,
        Err(e) => return ApiResp::err(e.code, e.msg),
    };
    let result = tokio::task::spawn_blocking(move || {
        match std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| parse_schematic_file(&path)))
        {
            Ok(r) => r,
            Err(_) => Err(AppError::inner("投影解析发生异常，文件可能已损坏")),
        }
    })
    .await;
    match result {
        Ok(r) => to_resp(r),
        Err(e) => ApiResp::err(500, format!("投影解析线程失败：{}", e)),
    }
}

#[cfg(test)]
mod preview_grid_tests {
    use super::*;

    #[test]
    fn sparse_build_keeps_every_original_layer() {
        let mut grid = PreviewGrid::new(176, 352, 192);
        grid.push(175, 351, 191, 2);
        grid.push(1, 2, 3, 1);
        grid.push(1, 2, 3, 1);
        let preview = grid.finish(
            "litematic",
            "litematic",
            vec!["air".into(), "stone".into(), "sand".into()],
            &[0, 2, 1],
        );
        assert_eq!((preview.stride, preview.grid_height), (1, 352));
        let sparse = preview.sparse.unwrap();
        assert_eq!(sparse.count, 2);
        assert_eq!(
            STANDARD.decode(sparse.positions).unwrap(),
            [1, 0, 2, 0, 3, 0, 175, 0, 95, 1, 191, 0]
        );
        assert_eq!(STANDARD.decode(sparse.pids).unwrap(), [1, 0, 2, 0]);
    }

    #[test]
    fn coarse_grid_preserves_off_grid_walls_and_edges() {
        let mut grid = PreviewGrid::new(129, 128, 128);
        for y in 0..128 {
            for z in 0..128 {
                for x in 0..33 {
                    grid.push(x, y, z, 1);
                }
                grid.push(93, y, z, 2);
                grid.push(94, y, z, 0);
            }
        }
        grid.push(128, 127, 127, 3);
        assert!(grid.stride > 1 && grid.cells.len() <= MAX_PREVIEW_CELLS as usize);
        let [sw, sh, sl] = grid.shape;
        for sy in 0..sh {
            for sz in 0..sl {
                assert_eq!(
                    grid.cells[output_index(93 / grid.stride, sy, sz, sw, sl)],
                    2
                );
            }
        }
        assert_eq!(grid.cells.last(), Some(&3));
        assert_eq!(grid.cells[0], 1);
    }
}
