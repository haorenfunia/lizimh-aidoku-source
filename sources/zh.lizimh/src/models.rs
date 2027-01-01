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
pub fn should_send_lizimh_referer(url: &str) -> bool {
    let Some(rest) = url
        .strip_prefix("https://")
        .or_else(|| url.strip_prefix("http://"))
    else {
        return false;
    };
    let host = rest
        .split(['/', '?', '#'])
        .next()
        .unwrap_or_default()
        .split(':')
        .next()
        .unwrap_or_default();
    ["lizimh.com", "lizimh.net", "imge.store", "xn--49sp21ev1t.com"]
        .iter()
        .any(|suffix| {
            host.eq_ignore_ascii_case(suffix)
                || (host.len() > suffix.len()
                    && host.as_bytes()[host.len() - suffix.len() - 1] == b'.'
                    && host[host.len() - suffix.len()..].eq_ignore_ascii_case(suffix))
        })
}
#[derive(Deserialize)]
pub struct HomeData {
    #[serde(default)]
    pub home_swiper_list: Vec<HomeSwiperDto>,
    #[serde(default)]
    pub home_tab_tags: Vec<String>,
    #[serde(default)]
    pub home_content_list: Vec<HomeSectionDto>,
}
#[derive(Deserialize)]
pub struct HomeSwiperDto {
    #[serde(default, deserialize_with = "number")]
    pub mode: i64,
    #[serde(default)]
    pub pic: String,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub extend: String,
}
impl HomeSwiperDto {
    pub fn title(&self) -> String {
        let trimmed = self.text.trim();
        if let Some((prefix, rest)) = trimmed.split_once('|')
            && prefix.trim().starts_with('#')
            && !rest.trim().is_empty()
        {
            return rest.trim().into();
        }
        trimmed.into()
    }
    pub fn comic_id(&self) -> Option<&str> {
        if self.mode != 1 {
            return None;
        }
        let ext = self.extend.trim();
        if !ext.is_empty() && ext.bytes().all(|b| b.is_ascii_digit()) {
            return Some(ext);
        }
        deep_link(ext)
    }
    pub fn external_url(&self) -> Option<&str> {
        let ext = self.extend.trim();
        (ext.starts_with("https://") || ext.starts_with("http://")).then_some(ext)
    }
    pub fn resolve_image_url(&self, host: &str) -> Option<String> {
        resolve_chapter_image_url(&self.pic, if host.is_empty() { COVER } else { host })
    }
}
#[derive(Deserialize)]
pub struct HomeSectionDto {
    #[serde(default)]
    pub title: String,
    #[serde(rename = "type", default, deserialize_with = "number")]
    pub kind: i64,
    #[serde(default, deserialize_with = "number")]
    pub show_count: i64,
    #[serde(default)]
    pub show_more: bool,
    #[serde(default)]
    pub show_sub_title: bool,
    #[serde(default, deserialize_with = "number")]
    pub sub_title_type: i64,
    #[serde(default)]
    pub comic_list: Vec<ComicItemDto>,
}
impl HomeSectionDto {
    pub fn inferred_class_id(&self) -> Option<i64> {
        let mut iter = self
            .comic_list
            .iter()
            .map(|c| c.class_id)
            .filter(|&id| id > 0);
        if let Some(first) = iter.next()
            && iter.all(|id| id == first)
        {
            return Some(first);
        }
        let title = self.title.trim();
        if title.contains("国漫") {
            Some(1)
        } else if title.contains("日漫") {
            Some(2)
        } else if title.contains("韩漫") {
            Some(3)
        } else if title.contains("美漫") {
            Some(4)
        } else if title.contains("精选推荐") {
            Some(5)
        } else {
            None
        }
    }
}
impl HomeData {
    pub fn featured_comics(&self, limit: usize) -> Vec<ComicItemDto> {
        if limit == 0 {
            return Vec::new();
        }
        let mut out = Vec::new();
        let mut seen = BTreeSet::new();

        for swiper in &self.home_swiper_list {
            let Some(id) = swiper.comic_id().and_then(|s| s.parse::<i64>().ok()) else {
                continue;
            };
            if !seen.insert(id) {
                continue;
            }
            if let Some(found) = self
                .home_content_list
                .iter()
                .flat_map(|s| s.comic_list.iter())
                .find(|c| c.id == id)
            {
                out.push(found.clone());
            } else {
                out.push(ComicItemDto {
                    id,
                    name: swiper.title(),
                    author: None,
                    tags: None,
                    content: None,
                    portrait: (!swiper.pic.trim().is_empty()).then(|| swiper.pic.clone()),
                    landscape: None,
                    isend: 0,
                    class_id: 0,
                    nums: 0,
                });
            }
            if out.len() >= limit {
                return out;
            }
        }

        let max_len = self
            .home_content_list
            .iter()
            .map(|s| s.comic_list.len())
            .max()
            .unwrap_or(0);
        for idx in 0..max_len {
            for section in &self.home_content_list {
                let Some(comic) = section.comic_list.get(idx) else {
                    continue;
                };
                if seen.insert(comic.id) {
                    out.push(comic.clone());
                    if out.len() >= limit {
                        return out;
                    }
                }
            }
        }
        out
    }
}
#[derive(Deserialize)]
pub struct RankData {
    pub rank_list: Vec<RankGroup>,
}
#[derive(Deserialize)]
pub struct RankGroup {
    #[serde(default)]
    pub name: String,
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
#[derive(Clone, Deserialize)]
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
    #[serde(rename = "class", default, deserialize_with = "number")]
    pub class_id: i64,
    #[serde(default, deserialize_with = "number")]
    pub nums: i64,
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
    pub fn list_subtitle(&self) -> Option<String> {
        let mut parts: Vec<String> = Vec::new();
        if let Some(tags) = &self.tags {
            let tag_str: Vec<&str> = tags
                .split(',')
                .map(str::trim)
                .filter(|t| !t.is_empty() && *t != "[]")
                .take(3)
                .collect();
            if !tag_str.is_empty() {
                parts.push(tag_str.join(" · "));
            }
        }
        if parts.is_empty()
            && let Some(author) = self
                .author
                .as_deref()
                .map(str::trim)
                .filter(|a| !a.is_empty() && *a != "[]")
        {
            parts.push(author.into());
        }
        if self.nums > 0 {
            let label = match self.status() {
                Status::Completed => format!("全{}话", self.nums),
                _ => format!("更新至{}话", self.nums),
            };
            parts.push(label);
        }
        (!parts.is_empty()).then(|| parts.join(" · "))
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
#[derive(Debug, Clone, PartialEq)]
pub struct ChapterMeta {
    pub chapter_number: Option<f32>,
    pub volume_number: Option<f32>,
    pub title: Option<String>,
}

const SPECIAL_PREFIXES: &[&str] = &[
    "番外",
    "特别篇",
    "特典",
    "附录",
    "后记",
    "预告",
    "特辑",
    "小剧场",
    "加笔",
    "联动",
    "访谈",
    "贺图",
    "人气投票",
];

fn is_title_sep(c: char) -> bool {
    c.is_whitespace()
        || matches!(
            c,
            '-' | '—' | '–' | '－' | ':' | '：' | '.' | '·' | '•' | '、' | '/' | '|'
        )
}

fn strip_outer_parens(mut s: &str) -> &str {
    loop {
        s = s.trim();
        let Some((open, close)) = s.chars().next().and_then(|c| match c {
            '(' => Some(('(', ')')),
            '（' => Some(('（', '）')),
            _ => None,
        }) else {
            return s;
        };
        if !s.ends_with(close) {
            return s;
        }
        let mut depth = 0usize;
        let mut closes_at_end = false;
        let total_len = s.len();
        for (idx, ch) in s.char_indices() {
            if ch == open {
                depth += 1;
            } else if ch == close {
                depth -= 1;
                if depth == 0 {
                    closes_at_end = idx + ch.len_utf8() == total_len;
                    break;
                }
            }
        }
        if !closes_at_end {
            return s;
        }
        s = &s[open.len_utf8()..total_len - close.len_utf8()];
    }
}

fn parse_number_token(tail: &str) -> Option<(f32, usize)> {
    let bytes = tail.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == 0 {
        return None;
    }
    if i + 1 < bytes.len()
        && matches!(bytes[i], b'.' | b'-' | b'_')
        && bytes[i + 1].is_ascii_digit()
    {
        i += 1;
        while i < bytes.len() && bytes[i].is_ascii_digit() {
            i += 1;
        }
        // Reject date/range tokens like 2024-05-01 or 1-2-3.
        if i + 1 < bytes.len()
            && matches!(bytes[i], b'.' | b'-' | b'_')
            && bytes[i + 1].is_ascii_digit()
        {
            return None;
        }
    }
    let num = tail[..i]
        .replace(['-', '_'], ".")
        .parse::<f32>()
        .ok()
        .filter(|n| n.is_finite())?;
    Some((num, i))
}

fn strip_marker_suffix<'a>(prefix: &'a str, markers: &[&str]) -> (&'a str, bool) {
    let trimmed = prefix.trim_end();
    for &marker in markers {
        if let Some(head) = strip_suffix_ci(trimmed, marker) {
            // Avoid stripping ASCII letters out of the middle of an English word.
            if marker.is_ascii()
                && marker.bytes().next().is_some_and(|b| b.is_ascii_alphabetic())
                && head.bytes().last().is_some_and(|b| b.is_ascii_alphanumeric())
            {
                continue;
            }
            return (head, true);
        }
    }
    (trimmed, false)
}

fn strip_suffix_ci<'a>(s: &'a str, suffix: &str) -> Option<&'a str> {
    let start = s.len().checked_sub(suffix.len())?;
    if !s.is_char_boundary(start) {
        return None;
    }
    s[start..].eq_ignore_ascii_case(suffix).then_some(&s[..start])
}

fn combine_title(prefix: &str, suffix: &str) -> Option<String> {
    let p = prefix.trim_end_matches(is_title_sep).trim();
    let s = suffix.trim_start_matches(is_title_sep).trim();
    match (p.is_empty(), s.is_empty()) {
        (true, true) => None,
        (true, false) => {
            let cleaned = strip_outer_parens(s);
            (!cleaned.is_empty()).then(|| cleaned.into())
        }
        (false, true) => {
            let cleaned = strip_outer_parens(p);
            (!cleaned.is_empty()).then(|| cleaned.into())
        }
        (false, false) => Some(format!("{p} {s}")),
    }
}

fn parse_numbered(
    raw_name: &str,
    markers: &[&str],
    units: &[char],
    allow_bare_leading: bool,
) -> Option<(f32, Option<String>)> {
    let s = raw_name.trim();
    let start = s.find(|c: char| c.is_ascii_digit())?;
    let raw_prefix = &s[..start];
    if SPECIAL_PREFIXES.iter().any(|kw| raw_prefix.contains(kw)) {
        return None;
    }
    let tail = &s[start..];
    let (num, num_len) = parse_number_token(tail)?;
    let (prefix_rest, has_marker) = strip_marker_suffix(raw_prefix, markers);
    let after = &tail[num_len..];
    let after_ws = after.trim_start();

    if let Some(unit) = after_ws.chars().next().filter(|c| units.contains(c)) {
        let rest = &after_ws[unit.len_utf8()..];
        return Some((num, combine_title(prefix_rest, rest)));
    }
    if has_marker
        && (after.is_empty() || after.starts_with(is_title_sep))
    {
        return Some((num, combine_title(prefix_rest, after)));
    }
    if allow_bare_leading
        && raw_prefix.is_empty()
        && (after.is_empty()
            || after.starts_with(char::is_whitespace)
            || after.starts_with(['.', '、', '：', ':']))
    {
        return Some((num, combine_title("", after)));
    }
    None
}

impl ChapterDto {
    pub fn date(&self) -> Option<i64> {
        match self.created_at {
            ..=0 => None,
            n if n >= 1_000_000_000_000 => Some(n / 1000),
            n => Some(n),
        }
    }
    pub fn kind_label(&self) -> &'static str {
        match self.kind {
            2 => "番外",
            3 => "单行本",
            _ => "单话",
        }
    }
    pub fn meta(&self) -> ChapterMeta {
        let trimmed = self.name.trim();
        let fallback = (!trimmed.is_empty()).then(|| trimmed.into());
        match self.kind {
            1 => {
                if let Some((num, title)) = parse_numbered(
                    trimmed,
                    &["第", "chapter.", "chapter", "ch.", "ch", "ep.", "ep", "#"],
                    &['话', '話', '回', '章', '集', '幕'],
                    true,
                ) {
                    ChapterMeta {
                        chapter_number: Some(num),
                        volume_number: None,
                        title,
                    }
                } else {
                    ChapterMeta {
                        chapter_number: None,
                        volume_number: None,
                        title: fallback,
                    }
                }
            }
            3 => {
                if let Some((num, title)) = parse_numbered(
                    trimmed,
                    &["第", "卷", "volume.", "volume", "vol.", "vol"],
                    &['卷', '冊', '册', '本'],
                    false,
                ) {
                    ChapterMeta {
                        chapter_number: None,
                        volume_number: Some(num),
                        title,
                    }
                } else {
                    ChapterMeta {
                        chapter_number: None,
                        volume_number: None,
                        title: fallback,
                    }
                }
            }
            _ => ChapterMeta {
                chapter_number: None,
                volume_number: None,
                title: fallback,
            },
        }
    }
    pub fn chapter_number(&self) -> Option<f32> {
        self.meta().chapter_number
    }
}
pub fn has_multiple_chapter_kinds(chapters: &[ChapterDto]) -> bool {
    chapters
        .first()
        .is_some_and(|first| chapters.iter().any(|c| c.kind != first.kind))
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
