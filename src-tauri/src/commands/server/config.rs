use super::*;
use serde_json::Map;
const LIMIT: u64 = 4 * 1024 * 1024;
pub(super) fn decode(bytes: &[u8]) -> AppResult<(String, &'static str)> {
    if let Ok(s) = std::str::from_utf8(bytes) {
        return Ok((
            s.trim_start_matches('\u{feff}').into(),
            if s.starts_with('\u{feff}') {
                "UTF-8 BOM"
            } else {
                "UTF-8"
            },
        ));
    }
    let (s, _, bad) = encoding_rs::GBK.decode(bytes);
    require(!bad, "无法识别此文件的编码，请用外部编辑器转换为 UTF-8")?;
    Ok((s.into_owned(), "GBK"))
}
fn encode(source: &str, encoding: &str) -> AppResult<Vec<u8>> {
    Ok(match encoding {
        "GBK" => {
            let (raw, _, bad) = encoding_rs::GBK.encode(source);
            require(!bad, "新文字无法以 GBK 保存")?;
            raw.into_owned()
        }
        "UTF-8 BOM" => format!("\u{feff}{source}").into_bytes(),
        _ => source.as_bytes().to_vec(),
    })
}
pub(super) fn raw(p: &Path) -> AppResult<Vec<u8>> {
    if !p.exists() {
        return Ok(Vec::new());
    }
    require(
        p.is_file() && p.metadata()?.len() <= LIMIT,
        "仅支持 4 MB 以内的文本配置",
    )?;
    Ok(fs::read(p)?)
}
pub(super) fn hash(p: &Path) -> AppResult<String> {
    Ok(util::sha1_bytes(&raw(p)?))
}
fn split(line: &str) -> Option<(&str, &str)> {
    let line = line.trim_start();
    if line.starts_with(['#', '!']) || line.is_empty() {
        return None;
    }
    let (k, v) = line.split_once(['=', ':']).unwrap_or((line, ""));
    Some((k.trim(), v.trim_start()))
}
fn unescape(v: &str) -> String {
    let mut out = String::new();
    let mut it = v.chars();
    while let Some(c) = it.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match it.next() {
            Some('u') => {
                let s: String = it.by_ref().take(4).collect();
                if let Ok(code) = u32::from_str_radix(&s, 16) {
                    out.push(char::from_u32(code).unwrap_or('\u{fffd}'));
                } else {
                    out.push_str("\\u");
                    out.push_str(&s);
                }
            }
            Some('n') => out.push('\n'),
            Some('t') => out.push('\t'),
            Some('r') => out.push('\r'),
            Some(c) => out.push(c),
            None => out.push('\\'),
        }
    }
    out
}
fn escape(v: &str) -> String {
    v.replace('\\', "\\\\")
        .replace('\n', "\\n")
        .replace('\r', "\\r")
}
fn props(source: &str) -> Value {
    Value::Object(
        source
            .lines()
            .filter_map(split)
            .map(|(k, v)| (k.into(), json!(unescape(v))))
            .collect(),
    )
}
pub(super) fn snapshot(p: &Path) -> AppResult<(Value, String)> {
    let bytes = raw(p)?;
    Ok((props(&decode(&bytes)?.0), util::sha1_bytes(&bytes)))
}
pub(super) fn properties(p: &Path) -> AppResult<Value> {
    Ok(props(&decode(&raw(p)?)?.0))
}
fn validate_props(o: &Value) -> AppResult<()> {
    for (key, min, max) in [
        ("server-port", 1, 65535),
        ("max-players", 1, 100000),
        ("view-distance", 2, 32),
        ("simulation-distance", 2, 32),
        ("spawn-protection", 0, 100000),
    ] {
        if let Some(v) = o.get(key) {
            require(
                v.as_str()
                    .unwrap_or_default()
                    .parse::<i32>()
                    .is_ok_and(|n| (min..=max).contains(&n)),
                &format!("{key} 需要在 {min} 到 {max} 之间"),
            )?;
        }
    }
    if let Some(v) = o.get("level-name") {
        require(
            safe_name(v.as_str().unwrap_or_default()),
            "世界名称必须是有效的文件夹名",
        )?;
    }
    Ok(())
}
fn patch_props(before: &str, changes: &Value) -> AppResult<String> {
    let nl = if before.contains("\r\n") {
        "\r\n"
    } else {
        "\n"
    };
    let mut edits = Map::new();
    for (k, v) in changes.as_object().ok_or_else(|| param("配置字段为空"))? {
        require(
            !k.is_empty()
                && !k.contains(['\r', '\n', '=', ':'])
                && !v.is_object()
                && !v.is_array()
                && !v.is_null(),
            "配置键值错误",
        )?;
        edits.insert(
            k.clone(),
            json!(v
                .as_str()
                .map(str::to_owned)
                .unwrap_or_else(|| v.to_string())),
        );
    }
    let mut lines = Vec::new();
    let mut used = std::collections::HashSet::new();
    for line in before.lines() {
        if let Some((key, _)) = split(line) {
            if let Some(v) = edits.get(key) {
                lines.push(format!("{key}={}", escape(v.as_str().unwrap())));
                used.insert(key);
                continue;
            }
        }
        lines.push(line.into());
    }
    for (k, v) in edits {
        if !used.contains(k.as_str()) {
            lines.push(format!("{k}={}", escape(v.as_str().unwrap())));
        }
    }
    let out = lines.join(nl) + nl;
    validate_props(&props(&out))?;
    Ok(out)
}
pub(super) fn set_props(path: &Path, changes: &Value) -> AppResult<()> {
    let source = patch_props("", changes)?;
    write_atomic(path, source.as_bytes())
}
fn ext(p: &Path) -> &str {
    p.extension().and_then(|x| x.to_str()).unwrap_or_default()
}
pub(super) fn supported(p: &Path) -> bool {
    matches!(ext(p), "json" | "toml" | "yml" | "yaml")
}
fn parse(p: &Path, source: &str) -> AppResult<Value> {
    match ext(p) {
        "properties" => {
            let v = props(source);
            validate_props(&v)?;
            Ok(v)
        }
        "json" => Ok(serde_json::from_str(source)?),
        "toml" => Ok(serde_json::to_value(
            toml::from_str::<toml::Value>(source).map_err(err)?,
        )?),
        "yml" | "yaml" => serde_yaml_ng::from_str(source).map_err(err),
        _ => Err(param("此文件类型不支持可视化编辑")),
    }
}
fn diffs<'a>(a: &'a Value, b: &'a Value, key: &'a str, out: &mut Vec<(&'a str, &'a Value)>) {
    if a == b {
        return;
    }
    match (a, b) {
        (Value::Object(o), Value::Object(n)) => {
            for (k, v) in n {
                diffs(&o[k], v, k, out);
            }
        }
        (Value::Array(o), Value::Array(n)) => {
            for (i, v) in n.iter().enumerate() {
                if let Some(old) = o.get(i) {
                    diffs(old, v, "", out);
                }
            }
        }
        _ => out.push((key, b)),
    }
}
// Only accept edits whose full parsed result matches exactly. Preserve whitespace,
// comments and ordering by changing the smallest scalar token possible.
fn visual(p: &Path, source: &str, tree: &Value) -> AppResult<String> {
    let before = parse(p, source)?;
    let mut changes = vec![];
    diffs(&before, tree, "", &mut changes);
    if changes.is_empty() {
        return Ok(source.into());
    }
    if ext(p) == "properties" {
        return patch_props(
            source,
            &Value::Object(
                changes
                    .into_iter()
                    .map(|(k, v)| (k.to_owned(), v.clone()))
                    .collect(),
            ),
        );
    }
    if ext(p) == "json" {
        let mut out = serde_json::to_string_pretty(tree)?;
        if source.contains("\r\n") {
            out = out.replace('\n', "\r\n");
        }
        return Ok(out);
    }
    let mut out = source.to_string();
    let sep = if ext(p) == "toml" { '=' } else { ':' };
    let mut goal = before.clone();
    fn update(root: &mut Value, current: &Value, new: &Value, target: &Value) {
        match new {
            Value::Object(o) => {
                for (k, v) in o {
                    update(&mut root[k], &current[k], v, target)
                }
            }
            Value::Array(a) => {
                for (i, v) in a.iter().enumerate() {
                    update(&mut root[i], &current[i], v, target)
                }
            }
            _ => {
                if std::ptr::eq(new, target) {
                    *root = new.clone();
                }
            }
        }
    }
    for (k, v) in changes {
        update(&mut goal, &before, tree, v);
        let mut pos = 0;
        let mut found = None;
        for line in out.split_inclusive('\n') {
            let start = pos;
            pos += line.len();
            let trimmed = line.trim_start();
            let tail = if k.is_empty() {
                trimmed.strip_prefix("- ")
            } else {
                trimmed
                    .split_once(sep)
                    .filter(|(key, _)| key.trim().trim_matches(['\'', '"']) == k)
                    .map(|(_, x)| x)
            };
            let Some(tail) = tail else {
                continue;
            };
            let data = tail.trim_start();
            let offset = start + line.len() - data.len();
            let old = data.split(" #").next().unwrap_or_default().trim_end();
            if old.is_empty() {
                continue;
            }
            let mut attempt = out.clone();
            attempt.replace_range(offset..offset + old.len(), &v.to_string());
            if parse(p, &attempt).is_ok_and(|x| x == goal) {
                found = Some(attempt);
                break;
            }
        }
        out = found.ok_or_else(|| {
            param("此结构无法无损修改，请切换到源码模式编辑（如内联数组或多行值）")
        })?;
    }
    require(parse(p, &out)? == *tree, "请使用源码模式保留此文件结构")?;
    Ok(out)
}
fn backup_path(s: &Server, path: &Path) -> PathBuf {
    s.data()
        .join("config-history")
        .join(util::sha1_bytes(path.to_string_lossy().as_bytes()))
}
fn commit(s: &Server, path: &Path, expected: &str, bytes: &[u8]) -> AppResult<()> {
    let old = raw(path)?;
    require(
        util::sha1_bytes(&old) == expected,
        "文件已被外部修改，请重新载入后再保存",
    )?;
    let b = backup_path(s, path);
    fs::create_dir_all(b.parent().unwrap())?;
    write_atomic(&b, &old)?;
    require(hash(path)? == expected, "文件刚被修改，请重新读取")?;
    write_atomic(path, bytes)
}
pub(super) fn save_props(s: &Server, p: &Value) -> AppResult<()> {
    let path = s.props()?;
    let (source, codec) = decode(&raw(&path)?)?;
    let out = patch_props(&source, &p["properties"])?;
    commit(s, &path, text(p, "hash"), &encode(&out, codec)?)
}
pub(super) fn edit(s: &Server, op: &str, p: &Value) -> AppResult<Value> {
    if op == "icon" {
        let image = raw(Path::new(text(p, "path")))?;
        let decoder = png::Decoder::new(std::io::Cursor::new(&image));
        let reader = decoder.read_info().map_err(err)?;
        require(
            reader.info().width == 64 && reader.info().height == 64,
            "服务器图标需要 64×64 的 PNG",
        )?;
        let path = child(&s.dir, "server-icon.png")?;
        commit(s, &path, &hash(&path)?, &image)?;
        return Ok(Value::Null);
    }
    let name = text(p, "file");
    let path = child(&s.dir, name)?;
    require(
        name == "server.properties"
            || (matches!(
                name.split('/').next(),
                Some("config" | "defaultconfigs" | "plugins")
            ) && supported(&path)
                && path.is_file()),
        "请选择服务器配置文件",
    )?;
    let old = raw(&path)?;
    let (source, codec) = decode(&old)?;
    let hash = util::sha1_bytes(&old);
    let backup = backup_path(s, &path);
    if op == "read" {
        let parsed = parse(&path, &source);
        return Ok(
            json!({"source":source,"codec":codec,"hash":hash,"tree":parsed.as_ref().ok(),"error":parsed.as_ref().err().map(|e|&e.msg),"undo":backup.is_file()}),
        );
    }
    require(
        text(p, "hash") == hash,
        "文件已被外部修改，请重新载入后再保存",
    )?;
    if op == "undo" {
        require(backup.is_file(), "没有可回退的副本")?;
        commit(s, &path, &hash, &raw(&backup)?)?;
        return Ok(Value::Null);
    }
    let next = if yes(p, "visual") {
        visual(&path, &source, &p["tree"])?
    } else {
        text(p, "source").to_owned()
    };
    parse(&path, &next)?;
    let bytes = encode(&next, codec)?;
    require(bytes.len() as u64 <= LIMIT, "配置超过 4 MB")?;
    if op == "config" {
        commit(s, &path, &hash, &bytes)?;
    }
    Ok(json!(next))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn new_and_existing_properties_keep_unrelated_fields() {
        let old = "# existing\r\nunknown=keep\\:this\r\nmotd=old\r\n";
        let new = patch_props(
            old,
            &json!({"motd":"中文\n第二行","online-mode":true,"server-port":25565}),
        )
        .unwrap();
        assert!(new.starts_with("# existing\r\nunknown=keep\\:this\r\n"));
        assert_eq!(props(&new)["motd"], "中文\n第二行");
        assert_eq!(props(&new)["online-mode"], "true");
        assert!(patch_props(old, &json!({"server-port":"0"})).is_err());
        assert!(patch_props(old, &json!({"level-name":"../world"})).is_err());
    }
    #[test]
    fn nested_scalars_only_modify_target_and_keep_comments() {
        for (path, source) in [
            ("a.yml", "a:\n  speed: 2 # comment\nb:\n  speed: 3\n"),
            ("a.toml", "[a]\nspeed = 2 # comment\n[b]\nspeed = 3\n"),
        ] {
            let out = visual(
                Path::new(path),
                source,
                &json!({"a":{"speed":2},"b":{"speed":4}}),
            )
            .unwrap();
            assert_eq!(out, source.replace('3', "4"));
        }
        assert!(parse(Path::new("a.json"), "{").is_err());
        assert!(parse(Path::new("a.yml"), "[").is_err());
        assert!(parse(Path::new("a.toml"), "x=").is_err());
    }
    #[test]
    fn preserve_bom() {
        let (v, c) = decode(b"\xef\xbb\xbftest").unwrap();
        assert_eq!(encode(&v, c).unwrap(), b"\xef\xbb\xbftest");
    }
}
