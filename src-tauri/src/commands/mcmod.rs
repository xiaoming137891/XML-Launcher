//! MC百科（mcmod.cn）中文介绍查询
//!
//! 按模组英文名搜索 MC百科，取最匹配的词条并提取「Mod介绍」正文，
//! 供 Modrinth / CurseForge 模组详情页展示中文简介。

use std::collections::HashSet;
use std::sync::OnceLock;
use std::time::Duration;

use regex::Regex;
use serde::Serialize;

use crate::error::{to_resp, ApiResp, AppError, AppResult};

const SEARCH_URL: &str = "https://search.mcmod.cn/s";
const CLASS_URL: &str = "https://www.mcmod.cn/class";
const UA: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/124.0 Safari/537.36";

#[derive(Debug, Clone, Serialize)]
pub struct McmodInfo {
    pub found: bool,
    pub id: String,
    pub title: String,
    pub url: String,
    pub summary: String,
}

impl McmodInfo {
    fn none() -> Self {
        Self {
            found: false,
            id: String::new(),
            title: String::new(),
            url: String::new(),
            summary: String::new(),
        }
    }
}

#[derive(Debug, Clone)]
struct Candidate {
    id: String,
    title: String,
}

fn client() -> &'static reqwest::Client {
    static C: OnceLock<reqwest::Client> = OnceLock::new();
    C.get_or_init(|| {
        reqwest::Client::builder()
            .user_agent(UA)
            .timeout(Duration::from_secs(20))
            .build()
            .unwrap_or_else(|_| reqwest::Client::new())
    })
}

/// 查询 MC百科中文介绍
#[tauri::command]
pub async fn mcmod_lookup(name: String) -> ApiResp<McmodInfo> {
    to_resp(lookup(&name).await)
}

async fn lookup(name: &str) -> AppResult<McmodInfo> {
    let query = name.trim();
    if query.is_empty() {
        return Err(AppError::param("缺少模组名称"));
    }

    let resp = client()
        .get(SEARCH_URL)
        .query(&[("key", query), ("site", "all"), ("filter", "0")])
        .header("Accept-Language", "zh-CN,zh;q=0.9")
        .header("Referer", "https://www.mcmod.cn/")
        .send()
        .await?;
    if !resp.status().is_success() {
        return Err(AppError::api(format!(
            "MC百科搜索失败（HTTP {}）",
            resp.status()
        )));
    }
    let html = resp.text().await?;
    let candidates = parse_results(&html);
    if candidates.is_empty() {
        return Ok(McmodInfo::none());
    }

    let best = pick_best(query, &candidates);
    let url = format!("{}/{}.html", CLASS_URL, best.id);
    let page = client()
        .get(&url)
        .header("Accept-Language", "zh-CN,zh;q=0.9")
        .header("Referer", "https://www.mcmod.cn/")
        .send()
        .await?;
    if !page.status().is_success() {
        return Err(AppError::api(format!(
            "MC百科词条读取失败（HTTP {}）",
            page.status()
        )));
    }
    let page_html = page.text().await?;
    let title = page_title(&page_html).unwrap_or_else(|| best.title.clone());
    let summary = extract_intro(&page_html);

    Ok(McmodInfo {
        found: true,
        id: best.id,
        title,
        url,
        summary,
    })
}

fn parse_results(html: &str) -> Vec<Candidate> {
    static RE_LINK: OnceLock<Regex> = OnceLock::new();
    let re = RE_LINK.get_or_init(|| {
        Regex::new(
            r#"(?is)<a[^>]+href="(?:(?:https?:)?//(?:www\.)?mcmod\.cn)?/class/(\d+)\.html"[^>]*>(.*?)</a>"#,
        )
        .expect("valid mcmod link regex")
    });

    let mut seen = HashSet::new();
    let mut out = Vec::new();
    for cap in re.captures_iter(html) {
        let id = cap.get(1).map(|m| m.as_str()).unwrap_or("");
        if id.is_empty() || !seen.insert(id.to_string()) {
            continue;
        }
        let raw = cap.get(2).map(|m| m.as_str()).unwrap_or("");
        let title = html_to_plain(raw);
        if title.is_empty() || title.contains("/class/") || title.starts_with("www.") {
            continue;
        }
        out.push(Candidate {
            id: id.to_string(),
            title,
        });
    }
    out
}

fn pick_best(query: &str, items: &[Candidate]) -> Candidate {
    let mut best = 0usize;
    let mut best_score = f64::MIN;
    for (i, item) in items.iter().enumerate() {
        // 搜索页本身即为相关度排序，越靠前加权越高
        let order_bonus = (20.0 - i as f64 * 2.0).max(0.0);
        let score = score_title(query, &item.title) + order_bonus;
        if score > best_score {
            best_score = score;
            best = i;
        }
    }
    items[best].clone()
}

fn score_title(query: &str, title: &str) -> f64 {
    let q = normalize(query);
    let t = normalize(title);
    if q.is_empty() || t.is_empty() {
        return 0.0;
    }
    if q == t {
        return 100.0;
    }
    if t.contains(&q) || q.contains(&t) {
        let diff = (t.chars().count() as f64 - q.chars().count() as f64).abs();
        return 80.0 - diff.min(30.0);
    }
    let words: Vec<String> = query
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| w.chars().count() > 1)
        .map(|w| w.to_string())
        .collect();
    if words.is_empty() {
        return 0.0;
    }
    let lower = title.to_lowercase();
    let hit = words.iter().filter(|w| lower.contains(w.as_str())).count();
    hit as f64 / words.len() as f64 * 60.0
}

fn normalize(s: &str) -> String {
    let trimmed = s.trim();
    // 去掉 MC百科常见的 [缩写] 前缀
    let core = if trimmed.starts_with('[') {
        match trimmed.find(']') {
            Some(i) => &trimmed[i + 1..],
            None => trimmed,
        }
    } else {
        trimmed
    };
    core.chars()
        .filter(|c| c.is_alphanumeric())
        .flat_map(|c| c.to_lowercase())
        .collect()
}

fn page_title(html: &str) -> Option<String> {
    static RE_TITLE: OnceLock<Regex> = OnceLock::new();
    let re = RE_TITLE.get_or_init(|| Regex::new(r"(?is)<title>(.*?)</title>").expect("title regex"));
    let cap = re.captures(html)?;
    let raw = cap.get(1)?.as_str();
    let text = html_to_plain(raw);
    let name = text
        .split(" - MC百科")
        .next()
        .unwrap_or(&text)
        .trim()
        .to_string();
    if name.is_empty() {
        None
    } else {
        Some(name)
    }
}

/// 提取「Mod介绍」标签页正文
fn extract_intro(html: &str) -> String {
    let marker = "text-area common-text font14";
    let Some(pos) = html.find(marker) else {
        return String::new();
    };
    let Some(tag_end) = html[pos..].find('>') else {
        return String::new();
    };
    let start = pos + tag_end + 1;
    let rest = &html[start..];
    let end = rest
        .find("<li data-id=\"2\"")
        .or_else(|| rest.find("<div class=\"swiper-container common-menu-page class-menu-page\" data-frame=\"3\""))
        .unwrap_or_else(|| rest.len().min(20000));
    let snippet = &rest[..end.min(rest.len())];
    let text = html_to_plain(snippet);
    clip(&text, 700)
}

fn html_to_plain(html: &str) -> String {
    static RE_SCRIPT: OnceLock<Regex> = OnceLock::new();
    static RE_LINE: OnceLock<Regex> = OnceLock::new();
    static RE_TAG: OnceLock<Regex> = OnceLock::new();

    let script = RE_SCRIPT.get_or_init(|| {
        Regex::new(r"(?is)<script[^>]*>.*?</script>|<style[^>]*>.*?</style>")
            .expect("script regex")
    });
    let line = RE_LINE.get_or_init(|| {
        Regex::new(r"(?i)<(?:br|/p|/li|/div|/h[1-6])[^>]*>").expect("line regex")
    });
    let tag = RE_TAG.get_or_init(|| Regex::new(r"(?is)<[^>]+>").expect("tag regex"));

    let s = script.replace_all(html, " ");
    let s = line.replace_all(&s, " ");
    let s = tag.replace_all(&s, "");
    let s = decode_entities(&s);

    let mut out = String::with_capacity(s.len());
    let mut last_space = false;
    for ch in s.chars() {
        if ch.is_whitespace() {
            if !last_space && !out.is_empty() {
                out.push(' ');
                last_space = true;
            }
        } else {
            out.push(ch);
            last_space = false;
        }
    }
    out.trim().to_string()
}

fn decode_entities(s: &str) -> String {
    static RE_DEC: OnceLock<Regex> = OnceLock::new();
    static RE_HEX: OnceLock<Regex> = OnceLock::new();
    let dec = RE_DEC.get_or_init(|| Regex::new(r"&#(\d+);").expect("decimal entity regex"));
    let hex = RE_HEX.get_or_init(|| Regex::new(r"(?i)&#x([0-9a-f]+);").expect("hex entity regex"));

    let mut text = dec
        .replace_all(s, |caps: &regex::Captures| {
            caps.get(1)
                .and_then(|m| m.as_str().parse::<u32>().ok())
                .and_then(char::from_u32)
                .map(|c| c.to_string())
                .unwrap_or_default()
        })
        .into_owned();
    text = hex
        .replace_all(&text, |caps: &regex::Captures| {
            caps.get(1)
                .and_then(|m| u32::from_str_radix(m.as_str(), 16).ok())
                .and_then(char::from_u32)
                .map(|c| c.to_string())
                .unwrap_or_default()
        })
        .into_owned();

    for (pat, rep) in [
        ("&nbsp;", " "),
        ("&amp;", "&"),
        ("&lt;", "<"),
        ("&gt;", ">"),
        ("&quot;", "\""),
        ("&#39;", "'"),
        ("&apos;", "'"),
        ("&ldquo;", "“"),
        ("&rdquo;", "”"),
        ("&lsquo;", "‘"),
        ("&rsquo;", "’"),
        ("&hellip;", "…"),
        ("&mdash;", "—"),
        ("&ndash;", "–"),
        ("&middot;", "·"),
        ("&times;", "×"),
        ("&laquo;", "«"),
        ("&raquo;", "»"),
    ] {
        text = text.replace(pat, rep);
    }
    text
}

fn clip(text: &str, max: usize) -> String {
    let chars: Vec<char> = text.chars().collect();
    if chars.len() <= max {
        return text.to_string();
    }
    let mut end = max;
    for i in (max / 2..max).rev() {
        if matches!(chars[i], '。' | '！' | '？' | '；' | '.' | '!' | '?') {
            end = i + 1;
            break;
        }
    }
    let mut out: String = chars[..end].iter().collect();
    out.push('…');
    out
}
