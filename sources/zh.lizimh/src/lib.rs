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
                let list = sorted_chapters(data.chapters, &settings::get("chapterMode"));
                let show_kind = has_multiple_chapter_kinds(&list);
                entry.chapters = Some(
                    list.into_iter()
                        .map(|c| {
                            let meta = c.meta();
                            Chapter {
                                key: c.id.to_string(),
                                chapter_number: meta.chapter_number,
                                volume_number: meta.volume_number,
                                date_uploaded: c.date(),
                                scanlators: show_kind.then(|| vec![c.kind_label().into()]),
                                title: meta.title,
                                ..Default::default()
                            }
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
    fn manga_link(c: ComicItemDto, host: &str) -> Link {
        let subtitle = c.list_subtitle();
        let entry = manga(c, host);
        Link {
            title: entry.title.clone(),
            subtitle,
            image_url: entry.cover.clone(),
            value: Some(LinkValue::Manga(entry)),
        }
    }
    impl Home for Lizimh {
        fn get_home(&self) -> Result<HomeLayout> {
            net::ensure_config();
            let home_data: HomeData = net::read("/app/api/home/data", "")?;
            let host = settings::get("cachedPicDomain");
            let mut components = Vec::new();

            let banner_links: Vec<Link> = home_data
                .home_swiper_list
                .into_iter()
                .filter_map(|swiper| {
                    let image_url = swiper.resolve_image_url(&host)?;
                    let title = swiper.title();
                    let value = if let Some(id) = swiper.comic_id() {
                        Some(LinkValue::Manga(Manga {
                            key: id.into(),
                            title: title.clone(),
                            cover: Some(image_url.clone()),
                            url: Some(format!("https://lizimh.com/?id={id}")),
                            ..Default::default()
                        }))
                    } else {
                        swiper
                            .external_url()
                            .map(|url| LinkValue::Url(url.into()))
                    };
                    Some(Link {
                        title,
                        subtitle: None,
                        image_url: Some(image_url),
                        value,
                    })
                })
                .collect();
            if !banner_links.is_empty() {
                let auto_scroll = (banner_links.len() > 1).then_some(5.0);
                components.push(HomeComponent {
                    title: None,
                    value: HomeComponentValue::ImageScroller {
                        links: banner_links,
                        auto_scroll_interval: auto_scroll,
                        width: Some(340),
                        height: Some(191),
                    },
                    ..Default::default()
                });
            }

            for section in home_data.home_content_list {
                if section.comic_list.is_empty() {
                    continue;
                }
                let title = {
                    let t = section.title.trim();
                    if t.is_empty() {
                        String::from("精选推荐")
                    } else {
                        t.into()
                    }
                };
                let listing = section.show_more.then(|| {
                    let id = match section.inferred_class_id() {
                        Some(class_id) => format!("class:{class_id}"),
                        None => format!("home:{title}"),
                    };
                    Listing {
                        id,
                        name: title.clone(),
                        ..Default::default()
                    }
                });
                let entries: Vec<Link> = section
                    .comic_list
                    .into_iter()
                    .map(|c| manga_link(c, &host))
                    .collect();
                components.push(HomeComponent {
                    title: Some(title),
                    value: HomeComponentValue::Scroller { entries, listing },
                    ..Default::default()
                });
            }

            if let Ok(rank) = net::read::<RankData>("/app/api/rank/list", "") {
                let entries: Vec<Link> = rank
                    .unique()
                    .into_iter()
                    .take(15)
                    .map(|c| manga_link(c, &host))
                    .collect();
                if !entries.is_empty() {
                    components.push(HomeComponent {
                        title: Some("热门排行".into()),
                        value: HomeComponentValue::MangaList {
                            ranking: true,
                            page_size: Some(3),
                            entries,
                            listing: Some(Listing {
                                id: "popular".into(),
                                name: "热门排行".into(),
                                ..Default::default()
                            }),
                        },
                        ..Default::default()
                    });
                }
            }

            if let Ok(latest) = net::read::<CategoryData>("/app/api/category/list", "&page=1") {
                let entries: Vec<Link> = latest
                    .category_list
                    .into_iter()
                    .map(|c| manga_link(c, &host))
                    .collect();
                if !entries.is_empty() {
                    components.push(HomeComponent {
                        title: Some("最新更新".into()),
                        value: HomeComponentValue::Scroller {
                            entries,
                            listing: Some(Listing {
                                id: "latest".into(),
                                name: "最新更新".into(),
                                ..Default::default()
                            }),
                        },
                        ..Default::default()
                    });
                }
            }

            let tag_filters: Vec<FilterItem> = home_data
                .home_tab_tags
                .into_iter()
                .map(|t| t.trim().to_string())
                .filter(|t| !t.is_empty())
                .map(|tag| FilterItem {
                    title: tag.clone(),
                    values: Some(vec![FilterValue::Select {
                        id: "tag".into(),
                        value: tag,
                    }]),
                })
                .collect();
            if !tag_filters.is_empty() {
                components.push(HomeComponent {
                    title: Some("热门标签".into()),
                    value: HomeComponentValue::Filters(tag_filters),
                    ..Default::default()
                });
            }

            let class_filters: Vec<FilterItem> = [
                ("国漫", "class", "1"),
                ("日漫", "class", "2"),
                ("韩漫", "class", "3"),
                ("美漫", "class", "4"),
                ("精选推荐", "class", "5"),
                ("已完结", "isend", "2"),
            ]
            .into_iter()
            .map(|(title, id, value)| FilterItem {
                title: title.into(),
                values: Some(vec![FilterValue::Select {
                    id: id.into(),
                    value: value.into(),
                }]),
            })
            .collect();
            components.push(HomeComponent {
                title: Some("分类导航".into()),
                value: HomeComponentValue::Filters(class_filters),
                ..Default::default()
            });

            if components.is_empty() {
                return Err(AidokuError::message("首页暂无可用内容"));
            }
            Ok(HomeLayout { components })
        }
    }
    impl ListingProvider for Lizimh {
        fn get_manga_list(&self, listing: Listing, page: i32) -> Result<MangaPageResult> {
            if let Some(class_id) = listing.id.strip_prefix("class:") {
                return browse(
                    "",
                    page,
                    vec![FilterValue::Select {
                        id: "class".into(),
                        value: class_id.into(),
                    }],
                    false,
                );
            }
            if let Some(section_title) = listing.id.strip_prefix("home:") {
                if page > 1 {
                    return Ok(MangaPageResult {
                        entries: vec![],
                        has_next_page: false,
                    });
                }
                net::ensure_config();
                let data: HomeData = net::read("/app/api/home/data", "")?;
                let host = settings::get("cachedPicDomain");
                let entries = data
                    .home_content_list
                    .into_iter()
                    .find(|s| s.title.trim() == section_title)
                    .map(|s| {
                        s.comic_list
                            .into_iter()
                            .map(|c| manga(c, &host))
                            .collect()
                    })
                    .unwrap_or_default();
                return Ok(MangaPageResult {
                    entries,
                    has_next_page: false,
                });
            }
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
        Home,
        ListingProvider,
        ImageRequestProvider,
        PageImageProcessor,
        BasicLoginHandler,
        NotificationHandler,
        DeepLinkHandler
    );
}
