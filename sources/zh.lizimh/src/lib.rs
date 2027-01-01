#![cfg_attr(target_arch = "wasm32", no_std)]
extern crate alloc;
pub mod crypto;
pub mod models;
#[cfg(target_arch = "wasm32")]
mod net;
#[cfg(target_arch = "wasm32")]
mod settings;
#[cfg(test)]
mod tests;
#[cfg(target_arch = "wasm32")]
mod source {
    use crate::{
        crypto::{OBFUSCATED_BYTES, decode_image, derive_seed, is_valid_image_header},
        models::*,
        net, settings,
    };
    use ::alloc::{
        format,
        string::{String, ToString},
        vec,
        vec::Vec,
    };
    use aidoku::{
        helpers::uri::encode_uri_component,
        imports::{canvas::ImageRef, net::Request},
        *,
    };

    struct Lizimh;
    fn csv(s: Option<String>) -> Option<Vec<String>> {
        let items: Vec<_> = s?
            .split(',')
            .map(str::trim)
            .filter(|t| !t.is_empty() && *t != "[]")
            .map(String::from)
            .collect();
        (!items.is_empty()).then_some(items)
    }
    fn manga(c: ComicItemDto, host: &str) -> Manga {
        Manga {
            key: c.id.to_string(),
            cover: c.resolve_cover_url(host),
            status: match c.status() {
                Status::Ongoing => MangaStatus::Ongoing,
                Status::Completed => MangaStatus::Completed,
                _ => MangaStatus::Unknown,
            },
            title: c.name,
            authors: csv(c.author),
            description: c.content,
            tags: csv(c.tags),
            url: Some(format!("https://lizimh.com/?id={}", c.id)),
            ..Default::default()
        }
    }
    fn browse(
        query: &str,
        page: i32,
        filters: Vec<FilterValue>,
        popular: bool,
    ) -> Result<MangaPageResult> {
        let mut rank = popular;
        let mut params = format!("&page={}", page.max(1));
        for filter in filters {
            if let FilterValue::Select { id, value } = filter {
                if id == "class" && value == "popular" {
                    rank = true
                } else if matches!(id.as_str(), "class" | "isend" | "tag") && !value.is_empty() {
                    params.push_str(&format!("&{id}={}", encode_uri_component(value)))
                }
            }
        }
        let single = rank || !query.is_empty();
        if single && page > 1 {
            return Ok(MangaPageResult {
                entries: vec![],
                has_next_page: false,
            });
        }
        net::ensure_config();
        let items = if !query.is_empty() {
            net::read::<SearchData>(
                "/app/api/search/full",
                &format!("&q={}", encode_uri_component(query)),
            )?
            .search_full
        } else if rank {
            net::read::<RankData>("/app/api/rank/list", "")?.unique()
        } else {
            net::read::<CategoryData>("/app/api/category/list", &params)?.category_list
        };
        let host = settings::get("cachedPicDomain");
        Ok(MangaPageResult {
            has_next_page: !single && items.len() >= 15,
            entries: items.into_iter().map(|c| manga(c, &host)).collect(),
        })
    }
    impl Source for Lizimh {
        fn new() -> Self {
            Self
        }
        fn get_search_manga_list(
            &self,
            query: Option<String>,
            page: i32,
            filters: Vec<FilterValue>,
        ) -> Result<MangaPageResult> {
            browse(
                query.as_deref().unwrap_or_default().trim(),
                page,
                filters,
                false,
            )
        }
        fn get_manga_update(
            &self,
            mut entry: Manga,
            details: bool,
            chapters: bool,
        ) -> Result<Manga> {
            if !details && !chapters {
                return Ok(entry);
            }
            let id = entry
                .key
                .parse::<u64>()
                .map_err(|_| AidokuError::message("漫画 ID 无效"))?;
            net::ensure_config();
            let data: DetailData = net::read(&format!("/app/api/v2/detail/{id}"), "")?;
            if details {
                let old = entry.chapters.take();
                entry = manga(data.comic, &settings::get("cachedPicDomain"));
                entry.chapters = old;
            }
            if chapters {
                let hosts = net::hosts();
                entry.chapters = Some(
                    sorted_chapters(data.chapters, &settings::get("chapterMode"))
                        .into_iter()
                        .map(|c| Chapter {
                            key: c.id.to_string(),
                            chapter_number: c.chapter_number(),
                            date_uploaded: c.date(),
                            thumbnail: c.cover.as_deref().and_then(|s| {
                                let trimmed = s.trim();
                                (!trimmed.starts_with("$jp$"))
                                    .then(|| resolve_chapter_image_url(trimmed, &hosts[0]))
                                    .flatten()
                            }),
                            scanlators: Some(vec![
                                match c.kind {
                                    2 => "番外",
                                    3 => "单行本",
                                    _ => "单话",
                                }
                                .into(),
                            ]),
                            title: Some(c.name),
                            ..Default::default()
                        })
                        .collect(),
                )
            }
            Ok(entry)
        }
        fn get_page_list(&self, _: Manga, chapter: Chapter) -> Result<Vec<Page>> {
            let id = chapter
                .key
                .parse()
                .map_err(|_| AidokuError::message("章节 ID 无效"))?;
            net::ensure_config();
            let pics = match net::get_chapter_pages(id) {
                Ok(pics) => pics,
                Err(err) => {
                    let reason = match err {
                        AidokuError::Message(message) => message,
                        other => format!("读取章节时发生错误（{}）", other.error_code()),
                    };
                    return Ok(vec![Page {
                        content: PageContent::text(format!(
                            "## 章节加载失败\n\n原因：{reason}\n\n\
                             - 未登录或登录已失效：请前往「源设置 → 账号登录」，或填写有效 Token。\n\
                             - 阅读时长不足：自动领取广告奖励失败时，请先在栗子漫画官方 App 解锁本章，或在源设置中检查「自动领取广告奖励」开关。\n\
                             - 网络异常：请在源设置中切换 API 线路后重试。"
                        )),
                        ..Default::default()
                    }]);
                }
            };
            let hosts = net::hosts();
            pics.into_iter()
                .map(|pic| {
                    let url = resolve_chapter_image_url(&pic, &hosts[0])
                        .ok_or_else(|| AidokuError::message("章节图片地址无效"))?;
                    let mut ctx = PageContext::new();
                    if let Some(path) = extract_normalized_path_and_query(&url) {
                        ctx.insert("path".into(), path);
                        if !pic.contains("://") {
                            ctx.insert("hosts".into(), hosts[1..].join(","));
                        }
                    }
                    Ok(Page {
                        content: PageContent::url_context(url, ctx),
                        ..Default::default()
                    })
                })
                .collect()
        }
    }
    impl ListingProvider for Lizimh {
        fn get_manga_list(&self, listing: Listing, page: i32) -> Result<MangaPageResult> {
            browse("", page, vec![], listing.id == "popular")
        }
    }
    impl ImageRequestProvider for Lizimh {
        fn get_image_request(&self, url: String, _: Option<PageContext>) -> Result<Request> {
            net::image(&url)
        }
    }
    fn header_ci<'a>(headers: &'a HashMap<String, String>, names: &[&str]) -> Option<&'a str> {
        for (k, v) in headers {
            if names.iter().any(|name| k.eq_ignore_ascii_case(name)) {
                let trimmed = v.trim();
                if !trimmed.is_empty() {
                    return Some(trimmed);
                }
            }
        }
        None
    }

    fn decode_payload(
        data: &[u8],
        header_seed: Option<u32>,
        version: Option<&str>,
        max_bytes: usize,
        path_and_query: Option<&str>,
    ) -> Option<ImageRef> {
        if data.is_empty() {
            return None;
        }
        if is_valid_image_header(data) {
            return Some(ImageRef::new(data));
        }
        let derived_seed = path_and_query.map(|path| derive_seed(path, version));
        let decoded = decode_image(data, header_seed, derived_seed, max_bytes)?;
        Some(ImageRef::new(&decoded))
    }

    impl PageImageProcessor for Lizimh {
        fn process_page_image(
            &self,
            response: ImageResponse,
            context: Option<PageContext>,
        ) -> Result<ImageRef> {
            let path_from_req = response
                .request
                .url
                .as_deref()
                .and_then(extract_normalized_path_and_query);
            let path_from_ctx = context.as_ref().and_then(|c| c.get("path")).cloned();
            let norm_path = path_from_req.as_deref().or(path_from_ctx.as_deref());

            if response.code == 200 {
                if response.image.width() > 0.0 {
                    return Ok(response.image);
                }
                let data = response.image.data();
                let header_seed = header_ci(
                    &response.headers,
                    &["x-amz-meta-image-enc-seed", "x-image-enc-seed"],
                )
                .and_then(|v| v.parse::<u32>().ok());
                let max_bytes = header_ci(
                    &response.headers,
                    &["x-amz-meta-image-enc-bytes", "x-image-enc-bytes"],
                )
                .and_then(|v| v.parse::<usize>().ok())
                .unwrap_or(OBFUSCATED_BYTES);
                let version = header_ci(
                    &response.headers,
                    &["x-amz-meta-image-enc-version", "x-image-enc-version"],
                );
                if let Some(img) =
                    decode_payload(&data, header_seed, version, max_bytes, norm_path)
                {
                    return Ok(img);
                }
            }

            if let Some(ctx) = context
                && let (Some(path), Some(hosts)) = (ctx.get("path"), ctx.get("hosts"))
            {
                for host in hosts
                    .split(',')
                    .map(str::trim)
                    .filter(|h| h.starts_with("https://") || h.starts_with("http://"))
                {
                    let url = format!("{host}{path}");
                    let Ok(res) = net::image(&url).and_then(|r| Ok(r.send()?)) else {
                        continue;
                    };
                    if res.status_code() != 200 {
                        continue;
                    }
                    let Ok(data) = res.get_data() else {
                        continue;
                    };
                    let header_seed = res
                        .get_header("x-amz-meta-image-enc-seed")
                        .or_else(|| res.get_header("x-image-enc-seed"))
                        .and_then(|v| v.trim().parse::<u32>().ok());
                    let max_bytes = res
                        .get_header("x-amz-meta-image-enc-bytes")
                        .or_else(|| res.get_header("x-image-enc-bytes"))
                        .and_then(|v| v.trim().parse::<usize>().ok())
                        .unwrap_or(OBFUSCATED_BYTES);
                    let version = res
                        .get_header("x-amz-meta-image-enc-version")
                        .or_else(|| res.get_header("x-image-enc-version"));
                    if let Some(img) = decode_payload(
                        &data,
                        header_seed,
                        version.as_deref(),
                        max_bytes,
                        Some(path.as_str()),
                    ) {
                        return Ok(img);
                    }
                }
            }
            Err(AidokuError::message("图片加载或解码失败，请切换图片线路"))
        }
    }
    impl BasicLoginHandler for Lizimh {
        fn handle_basic_login(
            &self,
            key: String,
            username: String,
            password: String,
        ) -> Result<bool> {
            if key != "accountLogin" {
                return Ok(false);
            }
            settings::clear_account();
            if username.trim().is_empty() || password.is_empty() {
                return Ok(false);
            }
            net::login(username.trim(), &password).map(|_| true)
        }
    }
    impl NotificationHandler for Lizimh {
        fn handle_notification(&self, notification: String) {
            if notification == "accountLoginChanged" {
                settings::account_changed()
            }
        }
    }
    impl DeepLinkHandler for Lizimh {
        fn handle_deep_link(&self, url: String) -> Result<Option<DeepLinkResult>> {
            Ok(deep_link(&url).map(|id| DeepLinkResult::Manga { key: id.into() }))
        }
    }
    register_source!(
        Lizimh,
        ListingProvider,
        ImageRequestProvider,
        PageImageProcessor,
        BasicLoginHandler,
        NotificationHandler,
        DeepLinkHandler
    );
}
