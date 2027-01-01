use alloc::{
    collections::BTreeSet,
    format,
    string::{String, ToString},
    vec::Vec,
};
use base64::{Engine, engine::general_purpose::STANDARD};
use serde::{Deserialize, Deserializer};
use serde_json::Value;

fn number<'de, D: Deserializer<'de>>(d: D) -> Result<i64, D::Error> {
    Ok(match Value::deserialize(d)? {
        Value::Number(n) => n.as_i64().unwrap_or_default(),
        Value::String(s) => s.trim().parse().unwrap_or_default(),
        _ => 0,
    })
}
#[derive(Deserialize)]
pub struct ApiEnvelope<T> {
    #[serde(deserialize_with = "number")]
    pub code: i64,
    #[serde(default)]
    pub msg: Option<String>,
    pub data: Option<T>,
}
impl<T> ApiEnvelope<T> {
    pub fn success(self) -> Option<T> {
        if matches!(self.code, 200 | 201) {
            self.data
        } else {
            None
        }
    }
}
#[derive(Deserialize)]
pub struct AdProgressData {
    #[serde(default, deserialize_with = "number")]
    pub cooldown_until: i64,
    #[serde(default, deserialize_with = "number")]
    pub remaining_count: i64,
    #[serde(default, deserialize_with = "number")]
    pub remaining_seconds: i64,
}
#[derive(Deserialize)]
pub struct ConfigV3Data {
    pub cfg_general: General,
}
#[derive(Deserialize)]
pub struct General {
    pub pic_domain: String,
    pub img_generator: Generator,
}
#[derive(Deserialize)]
pub struct Generator {
    #[serde(default)]
    pub code: String,
    #[serde(default)]
    pub generators: Vec<Line>,
}
#[derive(Deserialize)]
pub struct Line {
    pub url: Option<String>,
    pub code: Option<String>,
}
pub const HTTPS: &str = "https://i.imge.store";
pub const HTTP: &str = "http://img.xn--49sp21ev1t.com";
pub const COVER: &str = "https://x0.lizimh.net";

impl Generator {
    pub fn hosts(&self) -> Vec<String> {
        let mut hosts = Vec::new();
        let mut add = |s: &str| {
            if [HTTPS, HTTP].contains(&s) && !hosts.iter().any(|h| h == s) {
                hosts.push(s.to_string())
            }
        };
        for line in &self.generators {
            if let Some(url) = &line.url {
                add(url.trim_end_matches('/'))
            }
        }
        // Treat generator scripts as text only. Never evaluate remote code.
        for code in core::iter::once(&self.code)
            .chain(self.generators.iter().filter_map(|l| l.code.as_ref()))
        {
            if let Ok(bytes) = STANDARD.decode(code) {
                let text = String::from_utf8_lossy(&bytes);
                for literal in text.split(['\'', '"']) {
                    add(literal.trim_end_matches('/'))
                }
            }
        }
        hosts.sort_by_key(|h| !h.starts_with("https://"));
        hosts
    }
}
pub fn extract_proxy_src_host(url: &str) -> Option<String> {
    let src = if url.starts_with("https://gimg1.baidu.com/") {
        url.split(['&', '?', '/'])
            .find_map(|x| x.strip_prefix("src="))?
    } else {
        url
    };
    let decoded = src
        .replace("%3A", ":")
        .replace("%3a", ":")
        .replace("%2F", "/")
        .replace("%2f", "/");
    let host = decoded.strip_prefix("https://")?.split('/').next()?;
    (host.ends_with(".lizimh.net")
        && host
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b".-".contains(&b)))
    .then(|| format!("https://{host}"))
}
pub fn parse_image_value(value: &str) -> Option<(&str, bool)> {
    let v = value.trim();
    let v = v
        .strip_prefix("$jp$cf")
        .or_else(|| v.strip_prefix("$jp$"))
        .unwrap_or(v);
    let abs = v.starts_with("https://") || v.starts_with("http://");
    let v = v.trim_start_matches('/');
    (!v.is_empty()).then_some((v, abs))
}
pub fn resolve_chapter_image_url(value: &str, host: &str) -> Option<String> {
    let (path, abs) = parse_image_value(value)?;
    Some(if abs {
        path.into()
    } else {
        format!("{}/{path}", host.trim_end_matches('/'))
    })
}
pub fn extract_normalized_path_and_query(url: &str) -> Option<String> {
    let (v, abs) = parse_image_value(url.split('#').next()?)?;
    let path = if abs {
        v.split_once("://")?.1.split_once('/')?.1
    } else {
        v
    };
    Some(format!("/{}", path.trim_start_matches('/')))
}
#[derive(Deserialize)]
pub struct RankData {
    pub rank_list: Vec<RankGroup>,
}
#[derive(Deserialize)]
pub struct RankGroup {
    pub comic_list: Vec<ComicItemDto>,
}
impl RankData {
    pub fn unique(self) -> Vec<ComicItemDto> {
        let mut seen = BTreeSet::new();
        self.rank_list
            .into_iter()
            .flat_map(|g| g.comic_list)
            .filter(|c| seen.insert(c.id))
            .collect()
    }
}
#[derive(Deserialize)]
pub struct CategoryData {
    pub category_list: Vec<ComicItemDto>,
}
#[derive(Deserialize)]
pub struct SearchData {
    pub search_full: Vec<ComicItemDto>,
}
#[derive(Deserialize)]
pub struct ChapterPagesData {
    pub pics: Vec<String>,
}
#[derive(Deserialize)]
pub struct LoginData {
    pub token: String,
}
#[derive(Deserialize)]
pub struct ComicItemDto {
    #[serde(deserialize_with = "number")]
    pub id: i64,
    pub name: String,
    pub author: Option<String>,
    pub tags: Option<String>,
    pub content: Option<String>,
    #[serde(rename = "picY")]
    pub portrait: Option<String>,
    #[serde(rename = "picX")]
    pub landscape: Option<String>,
    #[serde(default, deserialize_with = "number")]
    pub isend: i64,
}
#[derive(Debug, PartialEq)]
pub enum Status {
    Ongoing,
    Completed,
    Unknown,
}
impl ComicItemDto {
    pub fn status(&self) -> Status {
        match self.isend {
            1 => Status::Ongoing,
            2 => Status::Completed,
            _ => Status::Unknown,
        }
    }
    pub fn resolve_cover_url(&self, host: &str) -> Option<String> {
        [self.portrait.as_deref(), self.landscape.as_deref()]
            .into_iter()
            .flatten()
            .find_map(|p| resolve_chapter_image_url(p, if host.is_empty() { COVER } else { host }))
    }
}
#[derive(Deserialize)]
pub struct DetailData {
    #[serde(flatten)]
    pub comic: ComicItemDto,
    #[serde(default)]
    pub chapters: Vec<ChapterDto>,
}
fn one() -> i64 {
    1
}
#[derive(Deserialize)]
pub struct ChapterDto {
    #[serde(deserialize_with = "number")]
    pub id: i64,
    pub name: String,
    pub cover: Option<String>,
    #[serde(rename = "type", default = "one", deserialize_with = "number")]
    pub kind: i64,
    #[serde(default, deserialize_with = "number")]
    pub order: i64,
    #[serde(default, deserialize_with = "number")]
    pub created_at: i64,
}
impl ChapterDto {
    pub fn date(&self) -> Option<i64> {
        match self.created_at {
            ..=0 => None,
            n if n >= 1_000_000_000_000 => Some(n / 1000),
            n => Some(n),
        }
    }
    pub fn chapter_number(&self) -> Option<f32> {
        if self.kind != 1 {
            return None;
        }
        let s = self.name.trim();
        let start = s.find(|c: char| c.is_ascii_digit())?;
        let tail = &s[start..];
        let end = tail
            .find(|c: char| !c.is_ascii_digit() && !matches!(c, '.' | '-' | '_'))
            .unwrap_or(tail.len());
        let suffix = tail[end..].trim_start();
        if !suffix.is_empty()
            && !suffix.starts_with(['话', '話', '回', '章', '集', '幕'])
            && !tail[end..].starts_with(char::is_whitespace)
        {
            return None;
        }
        tail[..end]
            .replace(['-', '_'], ".")
            .parse::<f32>()
            .ok()
            .filter(|n| n.is_finite())
    }
}
pub fn sorted_chapters(mut chapters: Vec<ChapterDto>, mode: &str) -> Vec<ChapterDto> {
    let keep = |c: &ChapterDto| match mode {
        "volume" => c.kind != 1,
        "all" => true,
        _ => c.kind != 3,
    };
    if chapters.iter().any(keep) {
        chapters.retain(keep)
    }
    chapters.sort_by_key(|c| c.kind);
    for group in chapters.chunk_by_mut(|a, b| a.kind == b.kind) {
        if group.iter().any(|c| c.order > 0) {
            group.sort_by_key(|c| core::cmp::Reverse(c.order))
        } else {
            group.reverse()
        }
    }
    chapters
}
pub fn clean_token(token: &str) -> &str {
    let t = token.trim();
    for prefix in ["Bearer ", "jwt:"] {
        if t.get(..prefix.len())
            .is_some_and(|v| v.eq_ignore_ascii_case(prefix))
        {
            return t[prefix.len()..].trim();
        }
    }
    t
}
pub fn deep_link(url: &str) -> Option<&str> {
    let rest = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))?
        .split('#')
        .next()?;
    let (host, path) = rest.split_once('/')?;
    if !matches!(host, "lizimh.com" | "www.lizimh.com" | "mh.lizimh.net") {
        return None;
    }
    let (path, q) = path.split_once('?').unwrap_or((path, ""));
    q.split('&')
        .filter_map(|p| {
            p.strip_prefix("id=")
                .or_else(|| p.strip_prefix("comic_id="))
        })
        .chain(path.rsplit('/'))
        .find(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit()))
}
