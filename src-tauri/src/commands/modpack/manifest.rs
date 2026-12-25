use crate::error::{AppError, AppResult};
use crate::util;
use serde_json::Value;
use std::fs;
use std::path::{Path, PathBuf};

pub(super) const INDICES: &[&str] = &[
    "mmc-pack.json",
    "modrinth.index.json",
    "mcbbs.packmeta",
    "manifest.json",
    "modpack.json",
];

pub(super) struct Manifest {
    pub title: String,
    pub mc: String,
    pub loader: String,
    pub version: String,
    pub folders: Vec<PathBuf>,
    pub mr: Vec<Value>,
    pub cf: Vec<Value>,
}

fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default().trim()
}

pub(super) fn version_id(id: &str) -> bool {
    !id.is_empty()
        && id.len() <= 100
        && !id.starts_with('.')
        && id
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-+".contains(&b))
}

fn find_index(root: &Path) -> AppResult<(PathBuf, &'static str)> {
    let find = |dir: &Path| {
        INDICES
            .iter()
            .copied()
            .find(|file| dir.join(file).is_file())
    };
    if let Some(name) = find(root) {
        return Ok((root.into(), name));
    }
    let mut found = None;
    for entry in fs::read_dir(root)? {
        let dir = entry?.path();
        if !dir.is_dir() || dir.ends_with("__MACOSX") {
            continue;
        }
        if let Some(name) = find(&dir) {
            if found.is_some() {
                return Err(AppError::param("压缩包内有多个实例，请分别打包后导入"));
            }
            found = Some((dir, name));
        }
    }
    found.ok_or_else(|| {
        AppError::param(
            "未找到整合包清单。请选择 Modrinth、CurseForge、MultiMC、HMCL 或 MCBBS 整合包",
        )
    })
}

impl Manifest {
    fn set_component(&mut self, key: &str, raw: &str) -> AppResult<()> {
        let key = match key {
            "game" | "minecraft" | "net.minecraft" => {
                self.mc = raw.to_owned();
                return Ok(());
            }
            "net.minecraftforge" | "forge" => "forge",
            "net.neoforged" | "net.neoforged.neoforge" | "neo-forge" | "neoforge" => "neoforge",
            "net.fabricmc.fabric-loader" | "fabric-loader" | "fabric" => "fabric",
            "org.quiltmc.quilt-loader" | "quilt-loader" | "quilt" => "quilt",
            "org.lwjgl"
            | "org.lwjgl3"
            | "net.fabricmc.intermediary"
            | "net.minecraft.client"
            | "com.mojang.patchy" => return Ok(()),
            _ => {
                return Err(AppError::param(format!(
                    "整合包需要暂不支持的组件 {}，请更换整合包文件",
                    key
                )))
            }
        };
        if self.loader != "vanilla" && self.loader != key {
            return Err(AppError::param("整合包同时声明了多个主加载器，请检查清单"));
        }
        self.loader = key.into();
        self.version = raw.to_string();
        Ok(())
    }

    pub fn read(root: &Path, fallback: &str) -> AppResult<Self> {
        let (base, index) = find_index(root)?;
        let data = fs::read_to_string(base.join(index))?;
        let v: Value = serde_json::from_str(data.trim_start_matches('\u{feff}'))
            .map_err(|e| AppError::param(format!("{} 读取失败：{}", index, e)))?;
        let mut pack = Self {
            title: text(&v["name"]).to_owned(),
            mc: String::new(),
            loader: "vanilla".into(),
            version: String::new(),
            folders: vec![],
            mr: vec![],
            cf: vec![],
        };
        match index {
            "modrinth.index.json" => {
                if v.get("game").is_some_and(|val| val != "minecraft")
                    || v.get("formatVersion").is_some_and(|val| val != 1)
                {
                    return Err(AppError::param("请选择 Minecraft 的 Modrinth 1 格式整合包"));
                }
                let deps = v["dependencies"]
                    .as_object()
                    .ok_or_else(|| AppError::param("Modrinth 清单缺少 dependencies"))?;
                for (key, val) in deps {
                    pack.set_component(key, text(val))?;
                }
                pack.mr = contents(&v)?;
                pack.folders = vec![base.join("overrides"), base.join("client-overrides")];
            }
            "mmc-pack.json" => {
                if let Ok(cfg) = fs::read_to_string(base.join("instance.cfg")) {
                    if let Some(title) = cfg.lines().find_map(|l| l.trim().strip_prefix("name=")) {
                        pack.title = title.trim().to_string();
                    }
                }
                for c in v["components"]
                    .as_array()
                    .ok_or_else(|| AppError::param("MultiMC 缺少 components"))?
                {
                    pack.set_component(text(&c["uid"]), text(&c["version"]))?;
                }
                pack.folders.push(if base.join("minecraft").is_dir() {
                    base.join("minecraft")
                } else {
                    base.join(".minecraft")
                });
            }
            "modpack.json" => {
                pack.mc = text(&v["gameVersion"]).into();
                let config = util::read_json(&base.join("minecraft/pack.json")).unwrap_or_default();
                if let Some(patches) = config["patches"].as_array() {
                    for patch in patches {
                        let key = text(&patch["id"]);
                        if matches!(
                            key,
                            "forge"
                                | "neoforge"
                                | "fabric"
                                | "quilt"
                                | "fabric-loader"
                                | "quilt-loader"
                        ) {
                            pack.set_component(key, text(&patch["version"]))?;
                        }
                    }
                }
                pack.folders.push(base.join("minecraft"));
            }
            _ if v["addons"].is_array() => {
                for c in v["addons"].as_array().unwrap() {
                    pack.set_component(text(&c["id"]), text(&c["version"]))?;
                }
                pack.folders.push(base.join("overrides"));
                if let Some(files) = v["files"].as_array() {
                    for f in files {
                        if f["type"] == "curse" || f["type"] == "curseforge" {
                            pack.cf.push(serde_json::json!({"projectID": f.get("projectID").unwrap_or(&f["projectId"]), "fileID":f.get("fileID").unwrap_or(&f["fileId"])}));
                        }
                    }
                }
            }
            _ => {
                pack.mc = text(&v["minecraft"]["version"]).into();
                if let Some(loaders) = v["minecraft"]["modLoaders"].as_array() {
                    if let Some(main) = loaders
                        .iter()
                        .find(|l| l["primary"] == true)
                        .or_else(|| loaders.first())
                    {
                        let (key, ver) = text(&main["id"])
                            .split_once('-')
                            .ok_or_else(|| AppError::param("无法识别 CurseForge 加载器版本"))?;
                        pack.set_component(key, ver)?;
                    }
                }
                pack.cf = contents(&v)?;
                let overrides = text(&v["overrides"]);
                let folder = if overrides.is_empty() {
                    "overrides"
                } else {
                    overrides
                };
                pack.folders.push(normal_path(&base, folder)?);
                pack.folders.push(base.join("client-overrides"));
            }
        }
        if pack.title.trim().is_empty() {
            pack.title = fallback.to_string();
        }
        if !version_id(&pack.mc) {
            return Err(AppError::param("整合包缺少有效的 Minecraft 版本"));
        }
        if pack.loader == "forge" {
            if let Some(ver) = pack.version.strip_prefix(&format!("{}-", pack.mc)) {
                pack.version = ver.to_owned();
            }
        }
        if pack.loader != "vanilla" && !version_id(&pack.version) {
            return Err(AppError::param("整合包未声明可用的加载器版本"));
        }
        Ok(pack)
    }
}

fn contents(v: &Value) -> AppResult<Vec<Value>> {
    v["files"]
        .as_array()
        .cloned()
        .ok_or_else(|| AppError::param("整合包缺少有效的文件列表 files"))
}

// A manifest path is relative to the new instance only, even on Windows.
pub(super) fn normal_path(root: &Path, raw: &str) -> AppResult<PathBuf> {
    let bad = || AppError::param(format!("整合包路径无效：{}", raw));
    if raw.starts_with(['/', '\\'])
        || raw.contains([':', '\0'])
        || raw.split(['/', '\\']).any(|s| {
            s == ".." || (s != "." && s.ends_with(['.', ' '])) || s.chars().any(char::is_control)
        })
    {
        return Err(bad());
    }
    util::safe_join(root, raw).ok_or_else(bad)
}
