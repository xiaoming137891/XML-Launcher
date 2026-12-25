//! 投影预览方块贴图解析。
//!
//! 贴图来源按优先级：
//! 1. 已启用的资源包（后加载的包优先）
//! 2. .minecraft/assets 下已解包的资源及当前版本 / 父版本客户端 jar
//! 3. 已安装但未启用的资源包，仅作为缺失资源的后备
//!
//! 只读取本地资源，不使用任何内置方块贴图或网络图片；找不到时返回 missing，
//! 前端显示统一的缺失占位图。

use crate::error::{ApiResp, AppError, AppResult};
use crate::util;
use base64::{engine::general_purpose::STANDARD, Engine as _};
use serde::Serialize;
use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufReader, Read};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};

const MAX_TEXTURE_BYTES: usize = 8 * 1024 * 1024;
const MAX_TEXTURE_DIMENSION: u32 = 4096;
const MAX_REQUEST_BLOCKS: usize = 4096;
const MAX_MODEL_BYTES: usize = 1024 * 1024;
const MAX_PARTS: usize = 64;
const MAX_ELEMENTS: usize = 512;
const MAX_SET_IMAGE_BYTES: usize = 16 * 1024 * 1024;
const MAX_BATCH_BYTES: usize = 64 * 1024 * 1024;
const MAX_CACHE_BYTES: usize = 96 * 1024 * 1024;
const DIRECTIONS: [&str; 6] = ["east", "west", "up", "down", "south", "north"];
const PNG_SIGNATURE: [u8; 8] = [0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];

#[derive(Debug, Clone, Serialize)]
pub struct BlockTextureSet {
    pub id: String,
    /// 去重后的 PNG base64（不含 data: 前缀）
    pub images: Vec<String>,
    /// 六面索引：+X, -X, +Y, -Y, +Z, -Z
    pub faces: Vec<u8>,
    pub missing: bool,
    /// 保留模型的局部坐标（每格 16 单位），旋转由前端应用一次。
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub parts: Vec<ModelPart>,
}

#[derive(Debug, Clone, Serialize)]
pub struct ModelPart {
    x: i32,
    y: i32,
    uvlock: bool,
    elements: Vec<ModelElement>,
}

#[derive(Debug, Clone, Serialize)]
struct ModelElement {
    from: [f32; 3],
    to: [f32; 3],
    #[serde(skip_serializing_if = "Option::is_none")]
    rotation: Option<ModelRotation>,
    faces: BTreeMap<&'static str, ModelFace>,
}

#[derive(Debug, Clone, Serialize)]
struct ModelRotation {
    axis: char,
    angle: f32,
    origin: [f32; 3],
    rescale: bool,
}

#[derive(Debug, Clone, Serialize)]
struct ModelFace {
    image: u8,
    #[serde(skip_serializing_if = "Option::is_none")]
    uv: Option<[f32; 4]>,
    #[serde(skip_serializing_if = "Option::is_none")]
    rotation: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    tintindex: Option<i32>,
}

impl BlockTextureSet {
    fn empty(id: &str) -> Self {
        Self {
            id: id.to_string(),
            images: Vec::new(),
            faces: vec![0; 6],
            missing: true,
            parts: Vec::new(),
        }
    }

    fn add_image(&mut self, data: &str) -> Option<u8> {
        if let Some(index) = self.images.iter().position(|s| s == data) {
            return Some(index as u8);
        }
        // 索引无法表示或图片过多时跳过该面，不能静默复用最后一张图片。
        let index = u8::try_from(self.images.len()).ok()?;
        if self.images.iter().map(String::len).sum::<usize>() + data.len() > MAX_SET_IMAGE_BYTES {
            return None;
        }
        self.images.push(data.to_owned());
        self.missing = false;
        Some(index)
    }

    fn estimated_bytes(&self) -> usize {
        let elements: usize = self.parts.iter().map(|p| p.elements.len()).sum();
        self.id.len() + self.images.iter().map(String::len).sum::<usize>() + elements * 1024 + 256
    }
}

#[derive(Default)]
struct TextureCache {
    sets: HashMap<String, Arc<BlockTextureSet>>,
    bytes: usize,
}

impl TextureCache {
    fn insert(&mut self, key: String, value: Arc<BlockTextureSet>) {
        let size = value.estimated_bytes();
        if self.bytes + size > MAX_CACHE_BYTES || self.sets.len() >= MAX_REQUEST_BLOCKS {
            self.sets.clear();
            self.bytes = 0;
        }
        if let Some(old) = self.sets.insert(key, value) {
            self.bytes -= old.estimated_bytes();
        }
        self.bytes += size;
    }
}

type Archives = HashMap<PathBuf, Option<zip::ZipArchive<BufReader<File>>>>;
type Textures = HashMap<String, String>;

static CACHE: OnceLock<Mutex<TextureCache>> = OnceLock::new();

fn cache() -> &'static Mutex<TextureCache> {
    CACHE.get_or_init(|| Mutex::new(TextureCache::default()))
}

#[derive(Clone)]
enum PackRoot {
    Dir(PathBuf),
    Zip(PathBuf),
}

impl PackRoot {
    fn same_path(&self, other: &Path) -> bool {
        match self {
            PackRoot::Dir(p) | PackRoot::Zip(p) => p == other,
        }
    }
}

#[derive(Default)]
struct Resolver {
    /// 已启用的资源包（高优先级在前）
    packs: Vec<PackRoot>,
    /// 原版资源（客户端 jar / 已解包 assets）
    vanilla: Vec<PackRoot>,
    /// 已安装但未启用的资源包，仅作为缺少贴图时的后备来源
    fallback_packs: Vec<PackRoot>,
    // 每个请求只打开一次各个压缩包。无效的压缩包也会缓存失败结果。
    archives: Archives,
    json_cache: HashMap<String, Option<Arc<Value>>>,
    texture_cache: HashMap<String, Option<Arc<str>>>,
    bytes_read: usize,
}

impl Resolver {
    fn new(version: &str) -> Self {
        Self::for_game(&util::game_dir(), version)
    }

    fn for_game(game: &Path, version: &str) -> Self {
        let bases = resourcepack_bases(game, version);
        let mut packs = Vec::new();
        let mut fallback_packs = Vec::new();
        let mut seen = Vec::new();

        let enabled = enabled_pack_names(game, version);
        // options.txt 中后加入的资源包优先级更高，因此倒序读取
        for name in enabled.iter().rev() {
            for base in &bases {
                if let Some(root) = pack_root_in(base, name) {
                    if !seen.iter().any(|p: &PathBuf| root.same_path(p)) {
                        seen.push(root_path(&root));
                        packs.push(root);
                    }
                    break;
                }
            }
        }
        // 其他已安装但未启用的资源包：只在原版资源也缺失时作为后备
        for base in &bases {
            let mut installed = installed_pack_names(base);
            installed.sort_by(|a, b| a.to_lowercase().cmp(&b.to_lowercase()));
            for name in installed {
                if let Some(root) = pack_root_in(base, &name) {
                    if !seen.iter().any(|p: &PathBuf| root.same_path(p)) {
                        seen.push(root_path(&root));
                        fallback_packs.push(root);
                    }
                }
            }
        }

        let mut vanilla = vec![PackRoot::Dir(game.to_path_buf())];
        for jar in version_jars(game, version) {
            vanilla.push(PackRoot::Zip(jar));
        }

        Self {
            packs,
            vanilla,
            fallback_packs,
            ..Self::default()
        }
    }

    fn read_file(&mut self, path: &str, limit: usize) -> Option<Vec<u8>> {
        let limit = limit.min(MAX_BATCH_BYTES.saturating_sub(self.bytes_read));
        if limit == 0 {
            return None;
        }
        for root in self
            .packs
            .iter()
            .chain(&self.vanilla)
            .chain(&self.fallback_packs)
        {
            if let Some(data) = root.read(path, limit, &mut self.archives) {
                self.bytes_read += data.len();
                return Some(data);
            }
        }
        None
    }

    fn read_json(&mut self, path: &str) -> Option<Arc<Value>> {
        if let Some(v) = self.json_cache.get(path) {
            return v.clone();
        }
        let parsed = self
            .read_file(path, MAX_MODEL_BYTES)
            .and_then(|bytes| serde_json::from_slice::<Value>(&bytes).ok())
            .map(Arc::new);
        self.json_cache.insert(path.to_owned(), parsed.clone());
        parsed
    }

    fn read_texture(&mut self, ns: &str, texture_path: &str) -> Option<Arc<str>> {
        let path = format!(
            "assets/{}/textures/{}.png",
            ns,
            texture_path
                .trim_start_matches("textures/")
                .trim_end_matches(".png")
        );
        if let Some(v) = self.texture_cache.get(&path) {
            return v.clone();
        }
        let data = self
            .read_file(&path, MAX_TEXTURE_BYTES)
            .filter(|bytes| valid_png(bytes))
            .map(|bytes| Arc::<str>::from(STANDARD.encode(bytes)));
        self.texture_cache.insert(path, data.clone());
        data
    }

    fn texture_set(&mut self, id: &str) -> BlockTextureSet {
        let (ns, block_path) = split_id(id);
        let mut set = BlockTextureSet::empty(id);
        let path = format!("assets/{ns}/blockstates/{block_path}.json");
        if let Some(json) = self.read_json(&path) {
            let state = parse_state_properties(id);
            let mut remaining = MAX_ELEMENTS;
            let mut first_textures = None;
            for apply in select_models(&json, &state) {
                if remaining == 0 {
                    break;
                }
                let Some(model) = apply.get("model").and_then(Value::as_str) else {
                    continue;
                };
                let (textures, source) = self.model_data(&ns, model);
                let mut elements = Vec::new();
                if let Some(source) = source {
                    if let Some(raw) = source.get("elements").and_then(Value::as_array) {
                        for element in raw.iter().take(remaining) {
                            remaining -= 1;
                            if let Some(parsed) = self.element(&ns, &textures, element, &mut set) {
                                elements.push(parsed);
                            }
                        }
                    }
                }
                if !elements.is_empty() {
                    set.parts.push(ModelPart {
                        x: angle(apply.get("x")).unwrap_or(0),
                        y: angle(apply.get("y")).unwrap_or(0),
                        uvlock: apply
                            .get("uvlock")
                            .and_then(Value::as_bool)
                            .unwrap_or(false),
                        elements,
                    });
                } else if first_textures.is_none() && !textures.is_empty() {
                    first_textures = Some(textures);
                }
            }

            if !set.parts.is_empty() {
                // 旧渲染器使用局部六面顺序。多层面的第一层是基础纹理。
                for (i, direction) in DIRECTIONS.iter().enumerate() {
                    if let Some(face) = set
                        .parts
                        .iter()
                        .flat_map(|p| &p.elements)
                        .find_map(|element| element.faces.get(direction))
                    {
                        set.faces[i] = face.image;
                    }
                }
                return set;
            }

            // 水、岩浆等动态模型没有 elements，沿用六面贴图回退。
            if let Some(textures) = first_textures {
                let top = self.resolve_face_texture(
                    &ns,
                    &textures,
                    &["top", "up", "all", "texture", "end", "particle", "base"],
                );
                let bottom = self.resolve_face_texture(
                    &ns,
                    &textures,
                    &[
                        "bottom", "down", "all", "texture", "end", "particle", "base",
                    ],
                );
                let side = self.resolve_face_texture(
                    &ns,
                    &textures,
                    &[
                        "side", "all", "texture", "particle", "top", "bottom", "end", "base",
                        "planks", "wall", "cross", "plant",
                    ],
                );
                let front = self.resolve_face_texture(
                    &ns,
                    &textures,
                    &[
                        "front", "side", "all", "texture", "particle", "top", "bottom", "end",
                        "base",
                    ],
                );
                if top.is_some() || bottom.is_some() || side.is_some() || front.is_some() {
                    return build_faces(id, top, bottom, side, front);
                }
            }
        }
        for candidate in texture_candidates(&block_path) {
            if let Some(image) = self.read_texture(&ns, &format!("block/{candidate}")) {
                set.add_image(&image);
                break;
            }
        }
        set
    }

    /// 先收集子模型，再沿 parent 继承未覆盖的材质和最近的 elements。
    /// 所有 #别名在继承完成后解析，保证子模型的材质可覆盖父模型的同名键。
    fn model_data(&mut self, ns: &str, model: &str) -> (Textures, Option<Arc<Value>>) {
        let mut textures = Textures::new();
        let mut source = None;
        let mut current = model.to_string();
        let mut visited = HashSet::new();
        for _ in 0..=12 {
            let (mns, mpath) = split_resource(&current, ns);
            let path = format!("assets/{mns}/models/{mpath}.json");
            if !visited.insert(path.clone()) {
                break;
            }
            let Some(json) = self.read_json(&path) else {
                break;
            };
            if let Some(map) = json.get("textures").and_then(Value::as_object) {
                for (key, value) in map {
                    // 26.1 的红石等模型还支持 { "sprite": "...", ... }。
                    if let Some(text) = texture_name(value) {
                        textures
                            .entry(key.clone())
                            .or_insert_with(|| text.to_owned());
                    }
                }
            }
            if source.is_none() && json.get("elements").is_some_and(Value::is_array) {
                source = Some(json.clone());
            }
            let Some(parent) = json.get("parent").and_then(Value::as_str) else {
                break;
            };
            current = parent.to_owned();
        }
        (textures, source)
    }

    fn element(
        &mut self,
        ns: &str,
        textures: &Textures,
        raw: &Value,
        set: &mut BlockTextureSet,
    ) -> Option<ModelElement> {
        let from = coordinates(raw.get("from")?)?;
        let to = coordinates(raw.get("to")?)?;
        let rotation = raw.get("rotation").and_then(element_rotation);
        let mut faces = BTreeMap::new();
        let map = raw.get("faces")?.as_object()?;
        for direction in DIRECTIONS {
            let Some(face) = map.get(direction) else {
                continue;
            };
            let Some(reference) = face.get("texture").and_then(texture_name) else {
                continue;
            };
            let Some(data) = self.resolve_texture_ref(ns, textures, reference, 0) else {
                continue;
            };
            let Some(image) = set.add_image(&data) else {
                continue;
            };
            faces.insert(
                direction,
                ModelFace {
                    image,
                    uv: face.get("uv").and_then(coordinates),
                    rotation: angle(face.get("rotation")),
                    tintindex: face
                        .get("tintindex")
                        .and_then(Value::as_i64)
                        .and_then(|v| i32::try_from(v).ok()),
                },
            );
        }
        // 零厚度的草、红石线等平面也必须保留。
        (!faces.is_empty()).then_some(ModelElement {
            from,
            to,
            rotation,
            faces,
        })
    }

    fn resolve_face_texture(
        &mut self,
        ns: &str,
        textures: &HashMap<String, String>,
        keys: &[&str],
    ) -> Option<Arc<str>> {
        for key in keys {
            let Some(value) = textures.get(*key) else {
                continue;
            };
            if let Some(bytes) = self.resolve_texture_ref(ns, textures, value, 0) {
                return Some(bytes);
            }
        }
        None
    }

    fn resolve_texture_ref(
        &mut self,
        ns: &str,
        textures: &HashMap<String, String>,
        value: &str,
        depth: usize,
    ) -> Option<Arc<str>> {
        if depth > 8 {
            return None;
        }
        let value = value.trim();
        if let Some(key) = value.strip_prefix('#') {
            let next = textures.get(key)?;
            return self.resolve_texture_ref(ns, textures, next, depth + 1);
        }
        let (tns, tpath) = split_texture_ref(value, ns);
        let candidates = texture_ref_candidates(&tpath);
        for candidate in candidates {
            if let Some(bytes) = self.read_texture(&tns, &candidate) {
                return Some(bytes);
            }
        }
        None
    }
}

fn texture_name(value: &Value) -> Option<&str> {
    value.as_str().or_else(|| value.get("sprite")?.as_str())
}

fn coordinates<const N: usize>(value: &Value) -> Option<[f32; N]> {
    let values = value.as_array()?;
    if values.len() != N {
        return None;
    }
    let mut result = [0.0; N];
    for (out, item) in result.iter_mut().zip(values) {
        let v = item.as_f64()? as f32;
        if !v.is_finite() || v.abs() > 4096.0 {
            return None;
        }
        *out = v;
    }
    Some(result)
}

fn angle(value: Option<&Value>) -> Option<i32> {
    let v = i32::try_from(value?.as_i64()?).ok()?;
    (v % 90 == 0).then_some(v.rem_euclid(360))
}

fn element_rotation(value: &Value) -> Option<ModelRotation> {
    let axis = match value.get("axis")?.as_str()? {
        "x" => 'x',
        "y" => 'y',
        "z" => 'z',
        _ => return None,
    };
    let angle = value.get("angle")?.as_f64()? as f32;
    if !angle.is_finite() || angle.abs() > 360.0 {
        return None;
    }
    Some(ModelRotation {
        axis,
        angle,
        origin: coordinates(value.get("origin")?)?,
        rescale: value
            .get("rescale")
            .and_then(Value::as_bool)
            .unwrap_or(false),
    })
}

impl PackRoot {
    fn read(&self, name: &str, limit: usize, archives: &mut Archives) -> Option<Vec<u8>> {
        let name = name.replace('\\', "/");
        if name
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == ".." || part.contains(':'))
        {
            return None;
        }
        match self {
            PackRoot::Dir(root) => {
                let path = root.join(&name);
                let meta = fs::metadata(&path).ok()?;
                if !meta.is_file() || meta.len() == 0 || meta.len() > limit as u64 {
                    return None;
                }
                let file = File::open(path).ok()?;
                read_bounded(file, meta.len(), limit)
            }
            PackRoot::Zip(zip_path) => {
                let archive = archives
                    .entry(zip_path.clone())
                    .or_insert_with(|| {
                        let file = File::open(zip_path).ok()?;
                        zip::ZipArchive::new(BufReader::new(file)).ok()
                    })
                    .as_mut()?;
                let entry = archive.by_name(&name).ok()?;
                let size = entry.size();
                read_bounded(entry, size, limit)
            }
        }
    }
}

fn read_bounded(reader: impl Read, size: u64, limit: usize) -> Option<Vec<u8>> {
    if size == 0 || size > limit as u64 {
        return None;
    }
    let mut out = Vec::with_capacity(size as usize);
    reader.take(size + 1).read_to_end(&mut out).ok()?;
    (out.len() == size as usize).then_some(out)
}

fn root_path(root: &PackRoot) -> PathBuf {
    match root {
        PackRoot::Dir(p) | PackRoot::Zip(p) => p.clone(),
    }
}

fn options_pack_names(path: &Path) -> Vec<String> {
    let Ok(text) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let Some(line) = text.lines().find(|line| line.starts_with("resourcePacks:")) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    let bytes = line.as_bytes();
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'"' {
            i += 1;
            let start = i;
            while i < bytes.len() && bytes[i] != b'"' {
                i += 1;
            }
            let value = String::from_utf8_lossy(&bytes[start..i]).to_string();
            if let Some(name) = value.strip_prefix("file/") {
                if !name.trim().is_empty() {
                    out.push(name.to_string());
                }
            }
        }
        i += 1;
    }
    out
}

/// 全局资源包 + 当前版本（以及 inheritsFrom 父版本）的隔离资源包目录。
fn resourcepack_bases(game: &Path, version: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for v in version_chain(game, version) {
        out.push(game.join("versions").join(v.as_str()).join("resourcepacks"));
    }
    out.push(game.join("resourcepacks"));
    out
}

fn add_pack_names(out: &mut Vec<String>, path: &Path) {
    for name in options_pack_names(path) {
        if let Some(pos) = out.iter().position(|v| v == &name) {
            out.remove(pos);
        }
        out.push(name);
    }
}

fn enabled_pack_names(game: &Path, version: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    add_pack_names(&mut out, &game.join("options.txt"));
    let chain = version_chain(game, version);
    for v in chain.iter().rev() {
        add_pack_names(
            &mut out,
            &game.join("versions").join(v.as_str()).join("options.txt"),
        );
    }
    out
}

fn installed_pack_names(base: &Path) -> Vec<String> {
    let Ok(entries) = fs::read_dir(base) else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in entries.filter_map(|e| e.ok()) {
        let path = entry.path();
        let is_dir = path.is_dir();
        let is_zip = path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("zip"))
            .unwrap_or(false);
        if !is_dir && !is_zip {
            continue;
        }
        if let Some(name) = path.file_name().and_then(|n| n.to_str()) {
            out.push(name.to_string());
        }
    }
    out
}

fn pack_root_in(base: &Path, name: &str) -> Option<PackRoot> {
    let rel = name.trim().replace('\\', "/");
    if rel.is_empty()
        || rel
            .split('/')
            .any(|part| part.is_empty() || part == "." || part == ".." || part.contains(':'))
    {
        return None;
    }
    let mut path = base.to_path_buf();
    for part in rel.split('/') {
        path.push(part);
    }
    if path.is_dir() {
        return Some(PackRoot::Dir(path));
    }
    if path.is_file()
        && path
            .extension()
            .and_then(|e| e.to_str())
            .map(|e| e.eq_ignore_ascii_case("zip"))
            .unwrap_or(false)
    {
        return Some(PackRoot::Zip(path));
    }
    None
}

fn version_chain(game: &Path, version: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut current = version.trim().to_string();
    for _ in 0..6 {
        if current.is_empty() || out.iter().any(|v| v == &current) {
            break;
        }
        out.push(current.clone());
        let json_path = game
            .join("versions")
            .join(&current)
            .join(format!("{}.json", current));
        let next = fs::read_to_string(&json_path)
            .ok()
            .and_then(|text| serde_json::from_str::<Value>(&text).ok())
            .and_then(|v| {
                v.get("inheritsFrom")
                    .and_then(|s| s.as_str())
                    .map(|s| s.to_string())
            });
        match next {
            Some(next) if next != current => current = next,
            _ => break,
        }
    }
    out
}

fn version_jars(game: &Path, version: &str) -> Vec<PathBuf> {
    let mut out = Vec::new();
    for current in version_chain(game, version) {
        let dir = game.join("versions").join(&current);
        let exact = dir.join(format!("{}.jar", current));
        let jar = if exact.is_file() {
            Some(exact)
        } else {
            fs::read_dir(&dir).ok().and_then(|entries| {
                entries.filter_map(|e| e.ok()).map(|e| e.path()).find(|p| {
                    p.extension()
                        .and_then(|e| e.to_str())
                        .map(|e| e.eq_ignore_ascii_case("jar"))
                        .unwrap_or(false)
                })
            })
        };
        if let Some(jar) = jar {
            if !out.iter().any(|p| p == &jar) {
                out.push(jar);
            }
        }
    }
    out
}

fn split_id(id: &str) -> (String, String) {
    let base = id.split('[').next().unwrap_or(id).trim();
    let (ns, path) = base.split_once(':').unwrap_or(("minecraft", base));
    (
        ns.trim().to_ascii_lowercase(),
        path.trim().to_ascii_lowercase(),
    )
}

fn split_resource(value: &str, default_ns: &str) -> (String, String) {
    let value = value.trim();
    let (ns, path) = value.split_once(':').unwrap_or((default_ns, value));
    let path = path
        .trim()
        .trim_start_matches("models/")
        .trim_end_matches(".json");
    (ns.trim().to_ascii_lowercase(), path.to_string())
}

fn split_texture_ref(value: &str, default_ns: &str) -> (String, String) {
    let value = value.trim();
    let (ns, path) = value.split_once(':').unwrap_or((default_ns, value));
    let path = path
        .trim()
        .trim_start_matches("textures/")
        .trim_end_matches(".png")
        .to_string();
    (ns.trim().to_ascii_lowercase(), path)
}

fn texture_ref_candidates(path: &str) -> Vec<String> {
    let mut out = vec![path.to_string()];
    if let Some(stripped) = path.strip_prefix("block/") {
        out.push(stripped.to_string());
    } else {
        out.push(format!("block/{}", path));
    }
    out
}

fn texture_candidates(block_path: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut push = |value: String| {
        if !value.is_empty() && !out.contains(&value) {
            out.push(value);
        }
    };
    push(block_path.to_string());
    let suffix_bases = [
        ("_stairs", ""),
        ("_slab", ""),
        ("_wall", ""),
        ("_fence_gate", ""),
        ("_fence", ""),
        ("_button", ""),
        ("_pressure_plate", ""),
        ("_trapdoor", ""),
        ("_door", ""),
    ];
    for (suffix, replacement) in suffix_bases {
        if let Some(base) = block_path.strip_suffix(suffix) {
            if !base.is_empty() {
                push(format!("{}{}", base, replacement));
                push(format!("{}_planks", base));
                if suffix == "_door" || suffix == "_trapdoor" {
                    push(format!("{}_door_top", base));
                    push(format!("{}_door_bottom", base));
                }
            }
        }
    }
    push(format!("{}_top", block_path));
    push(format!("{}_side", block_path));
    push(format!("{}_bottom", block_path));
    push(format!("{}_front", block_path));
    out
}

fn parse_state_properties(id: &str) -> HashMap<String, String> {
    let mut out = HashMap::new();
    let Some(start) = id.find('[') else {
        return out;
    };
    let raw = id[start + 1..].trim_end_matches(']');
    for part in raw.split(',') {
        let mut kv = part.splitn(2, '=');
        if let (Some(k), Some(v)) = (kv.next(), kv.next()) {
            out.insert(k.trim().to_ascii_lowercase(), v.trim().to_ascii_lowercase());
        }
    }
    out
}

fn variant_key_matches(key: &str, state: &HashMap<String, String>) -> Option<usize> {
    let key = key.trim();
    if key.is_empty() {
        return Some(0);
    }
    let mut count = 0;
    for part in key.split(',') {
        let mut kv = part.splitn(2, '=');
        let k = kv.next()?.trim().to_ascii_lowercase();
        let v = kv.next()?.trim().to_ascii_lowercase();
        if state.get(&k) != Some(&v) {
            return None;
        }
        count += 1;
    }
    Some(count)
}

/// apply 数组表示随机候选，对同一状态固定取第一个有效候选。multipart
/// 中各条 apply 则是独立的几何组件，必须把所有匹配项一起传给前端。
fn model_choice(value: &Value) -> Option<&Value> {
    let valid = |v: &&Value| {
        v.get("model")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty())
    };
    if let Some(list) = value.as_array() {
        list.iter().find(valid)
    } else {
        Some(value).filter(valid)
    }
}

fn select_models<'a>(json: &'a Value, state: &HashMap<String, String>) -> Vec<&'a Value> {
    if let Some(variants) = json.get("variants").and_then(Value::as_object) {
        let best = variants
            .iter()
            .filter_map(|(key, value)| {
                Some((variant_key_matches(key, state)?, model_choice(value)?))
            })
            .max_by_key(|(score, _)| *score);
        if let Some((_, value)) = best {
            return vec![value];
        }
    }
    json.get("multipart")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|part| multipart_matches(part.get("when"), state))
        .filter_map(|part| model_choice(part.get("apply")?))
        .take(MAX_PARTS)
        .collect()
}

fn matches_property(expected: &Value, actual: &str) -> bool {
    match expected {
        Value::String(s) => {
            let values = s.trim_start_matches('!');
            values.split('|').any(|v| v == actual) != s.starts_with('!')
        }
        Value::Bool(v) => actual == if *v { "true" } else { "false" },
        Value::Number(v) => v.to_string() == actual,
        Value::Array(items) => items.iter().any(|v| matches_property(v, actual)),
        _ => false,
    }
}

fn multipart_matches(when: Option<&Value>, state: &HashMap<String, String>) -> bool {
    let Some(when) = when else {
        return true;
    };
    let Some(obj) = when.as_object() else {
        return false;
    };
    obj.iter().all(|(key, value)| match key.as_str() {
        "OR" => value.as_array().is_some_and(|items| {
            items
                .iter()
                .any(|item| multipart_matches(Some(item), state))
        }),
        "AND" => value.as_array().is_some_and(|items| {
            items
                .iter()
                .all(|item| multipart_matches(Some(item), state))
        }),
        _ => state
            .get(&key.to_ascii_lowercase())
            .is_some_and(|actual| matches_property(value, actual)),
    })
}

fn valid_png(bytes: &[u8]) -> bool {
    if bytes.len() < 24 || !bytes.starts_with(&PNG_SIGNATURE) {
        return false;
    }
    let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
    let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
    width > 0
        && height > 0
        && width <= MAX_TEXTURE_DIMENSION
        && height <= MAX_TEXTURE_DIMENSION
        && bytes.len() <= MAX_TEXTURE_BYTES
}

fn build_faces(
    id: &str,
    top: Option<Arc<str>>,
    bottom: Option<Arc<str>>,
    side: Option<Arc<str>>,
    front: Option<Arc<str>>,
) -> BlockTextureSet {
    let mut set = BlockTextureSet::empty(id);
    let top_idx = top.and_then(|data| set.add_image(&data));
    let bottom_idx = bottom.and_then(|data| set.add_image(&data));
    let side_idx = side.and_then(|data| set.add_image(&data));
    let front_idx = front.and_then(|data| set.add_image(&data));
    let fallback = side_idx
        .or(front_idx)
        .or(top_idx)
        .or(bottom_idx)
        .unwrap_or(0);
    set.faces.fill(fallback);
    set.faces[2] = top_idx.unwrap_or(fallback);
    set.faces[3] = bottom_idx.unwrap_or(fallback);
    set.faces[5] = front_idx.unwrap_or(fallback);
    set
}

fn resolve_blocks(
    version: &str,
    blocks: Vec<String>,
    refresh: bool,
) -> AppResult<Vec<BlockTextureSet>> {
    if version.trim().is_empty() {
        return Err(AppError::param("请先选择一个游戏版本"));
    }
    if blocks.is_empty() {
        return Ok(Vec::new());
    }
    if blocks.len() > MAX_REQUEST_BLOCKS {
        return Err(AppError::param("单次请求的方块类型过多"));
    }

    let lock_cache = || {
        cache()
            .lock()
            .map_err(|_| AppError::inner("贴图缓存锁定失败"))
    };
    if refresh {
        let prefix = format!("{}|", version);
        let mut guard = lock_cache()?;
        guard.sets.retain(|key, _| !key.starts_with(&prefix));
        guard.bytes = guard.sets.values().map(|s| s.estimated_bytes()).sum();
    }

    let mut seen = HashSet::new();
    let mut resolver = None;
    let mut out = Vec::new();
    let mut bytes = 0;
    for id in blocks.iter().map(|s| s.trim()) {
        if id.is_empty() || !seen.insert(id) {
            continue;
        }
        let key = format!("{}|{}", version, id);
        // 读取资源和解压期间不占用全局缓存锁。
        let cached = lock_cache()?.sets.get(&key).cloned();
        let set = if let Some(hit) = cached {
            hit
        } else {
            let resolver = resolver.get_or_insert_with(|| Resolver::new(version));
            let set = Arc::new(resolver.texture_set(id));
            if resolver.bytes_read < MAX_BATCH_BYTES {
                lock_cache()?.insert(key, set.clone());
            }
            set
        };
        bytes += set.estimated_bytes();
        if bytes > MAX_BATCH_BYTES {
            return Err(AppError::param(
                "单次预览模型和贴图数据过大，请减少请求的方块数量",
            ));
        }
        out.push((*set).clone());
    }
    Ok(out)
}

#[tauri::command]
pub async fn read_block_textures(
    version: String,
    blocks: Vec<String>,
    refresh: bool,
) -> ApiResp<Vec<BlockTextureSet>> {
    let result =
        tokio::task::spawn_blocking(move || resolve_blocks(&version, blocks, refresh)).await;
    match result {
        Ok(Ok(items)) => ApiResp::ok(items),
        Ok(Err(e)) => ApiResp::err(e.code, e.msg),
        Err(e) => ApiResp::err(500, format!("贴图解析线程失败：{}", e)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn json_resource(resolver: &mut Resolver, name: &str, data: Value) {
        resolver.json_cache.insert(
            format!("assets/minecraft/{name}.json"),
            Some(Arc::new(data)),
        );
    }

    fn image(resolver: &mut Resolver, name: &str) {
        resolver.texture_cache.insert(
            format!("assets/minecraft/textures/block/{name}.png"),
            Some(Arc::from(name)),
        );
    }

    #[test]
    fn variants_inherit_faces_and_override_sprites() {
        let mut r = Resolver::default();
        json_resource(
            &mut r,
            "blockstates/observer",
            json!({"variants": {
                "": {"model":"block/missing"},
                "powered=true,facing=east": [{"model":"minecraft:block/observer/on","y":90,"uvlock":true}]
            }}),
        );
        json_resource(
            &mut r,
            "models/block/observer/on",
            json!({
                "parent":"block/observer/off",
                "textures":{"side":{"sprite":"minecraft:block/side_on","force_translucent":true}, "front":"block/front_on"}
            }),
        );
        json_resource(
            &mut r,
            "models/block/observer/off",
            json!({
                "textures":{"side":"block/side_off","north":"#front","loop":"#loop"},
                "elements":[
                    {"from":[0,0,0],"to":[16,16,16],"faces":{
                        "east":{"texture":"#side","uv":[16,0,0,16],"rotation":90},
                        "west":{"texture":"#side"},
                        "north":{"texture":"#north","tintindex":0},
                        "down":{"texture":"#loop"}
                    }},
                    {"from":[0,0,0],"to":[0,0,0],"faces":{"up":{"texture":"#unknown"}}}
                ]
            }),
        );
        image(&mut r, "side_on");
        image(&mut r, "front_on");
        let set = r.texture_set("minecraft:observer[facing=east,powered=true,waterlogged=false]");
        assert!(!set.missing);
        assert_eq!(set.images, vec!["side_on", "front_on"]);
        assert_eq!(set.parts.len(), 1);
        let part = &set.parts[0];
        assert_eq!((part.x, part.y, part.uvlock), (0, 90, true));
        assert_eq!(part.elements.len(), 1);
        let faces = &part.elements[0].faces;
        assert_eq!(faces.len(), 3);
        assert_eq!(faces["east"].image, faces["west"].image);
        assert_eq!(faces["east"].uv, Some([16., 0., 0., 16.]));
        assert_eq!(faces["east"].rotation, Some(90));
        assert_eq!(faces["north"].tintindex, Some(0));
        assert_eq!(set.faces[5], 1);
    }

    #[test]
    fn multipart_keeps_all_matching_planes_and_local_rotations() {
        let mut r = Resolver::default();
        json_resource(
            &mut r,
            "blockstates/wire",
            json!({"multipart":[
                {"apply":{"model":"block/dot"}},
                {"when":{"OR":[{"east":"side|up"},{"west":"side|up"}]},"apply":{"model":"block/dot","y":270}},
                {"when":{"AND":[{"east":"!none"},{"west":"none"}]},"apply":{"model":"block/dot","x":90}},
                {"when":{"west":"side|up"},"apply":{"model":"block/dot","y":180}}
            ]}),
        );
        json_resource(
            &mut r,
            "models/block/dot",
            json!({
                "textures":{"line":"block/dot"},
                "elements":[{"from":[0,0.25,0],"to":[16,0.25,16],
                    "rotation":{"origin":[8,8,8],"axis":"y","angle":22.5,"rescale":true},
                    "faces":{"up":{"texture":"#line"},"down":{"texture":"#line"}}}]
            }),
        );
        image(&mut r, "dot");
        let set = r.texture_set("minecraft:wire[east=up,west=none]");
        assert_eq!(set.images.len(), 1);
        assert_eq!(set.parts.len(), 3);
        assert_eq!(set.parts[1].y, 270);
        assert_eq!(set.parts[2].x, 90);
        let element = &set.parts[0].elements[0];
        assert_eq!(element.to[1], element.from[1]);
        let rotation = element.rotation.as_ref().unwrap();
        assert_eq!(
            (rotation.axis, rotation.angle, rotation.rescale),
            ('y', 22.5, true)
        );
        let value = serde_json::to_value(&set).unwrap();
        assert_eq!(value["parts"][2]["elements"][0]["faces"]["up"]["image"], 0);
    }

    #[test]
    fn particle_only_model_keeps_legacy_fallback_and_bounds() {
        let mut r = Resolver::default();
        json_resource(
            &mut r,
            "blockstates/water",
            json!({"variants":{"":{"model":"block/water"}}}),
        );
        json_resource(
            &mut r,
            "models/block/water",
            json!({"textures":{"particle":"block/water_still"}}),
        );
        image(&mut r, "water_still");
        let set = r.texture_set("minecraft:water[level=0]");
        assert!(!set.missing);
        assert!(set.parts.is_empty());
        assert_eq!(set.faces, vec![0; 6]);
        assert!(serde_json::to_value(&set).unwrap().get("parts").is_none());
        assert!(r.texture_set("minecraft:unknown").missing);
        assert!(read_bounded(&b"1234"[..], 4, 3).is_none());
        assert!(read_bounded(&b"1234"[..], 3, 4).is_none());
        let mut capped = BlockTextureSet::empty("test");
        for i in 0..=255u8 {
            assert_eq!(capped.add_image(&i.to_string()), Some(i));
        }
        assert_eq!(capped.add_image("over limit"), None);
        assert_eq!(capped.add_image("1"), Some(1));
    }

    #[test]
    #[ignore = "需要指定本地客户端 SCHEMATIC_GAME_DIR 和 SCHEMATIC_VERSION"]
    fn local_block_models() {
        let game = PathBuf::from(std::env::var_os("SCHEMATIC_GAME_DIR").unwrap());
        let version = std::env::var("SCHEMATIC_VERSION").unwrap();
        let start = std::time::Instant::now();
        let mut r = Resolver::for_game(&game, &version);
        let cases = [
            "minecraft:piston[extended=false,facing=up]",
            "minecraft:observer[facing=east,powered=true]",
            "minecraft:oak_fence[east=true,north=false,south=false,west=true,waterlogged=false]",
            "minecraft:redstone_wire[east=side,north=up,power=10,south=none,west=none]",
            "minecraft:dandelion",
            "minecraft:oak_slab[type=top,waterlogged=false]",
        ];
        for id in cases {
            let set = r.texture_set(id);
            assert!(!set.parts.is_empty(), "{id}");
            for part in &set.parts {
                for elem in &part.elements {
                    assert!(elem
                        .faces
                        .values()
                        .all(|f| (f.image as usize) < set.images.len()));
                }
            }
            if id.contains("oak_fence") {
                assert_eq!(set.parts.len(), 3);
            }
            if id.contains("redstone_wire") {
                assert!(set.parts.len() >= 3);
            }
            if id.contains("piston") {
                assert_eq!(set.parts[0].x, 270);
            }
        }
        eprintln!(
            "解析 {} 种本地方块用时 {:?}，打开 {} 个归档",
            cases.len(),
            start.elapsed(),
            r.archives.len()
        );
    }
}
