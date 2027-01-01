use crate::{crypto::*, models::*};
use serde::de::DeserializeOwned;
use std::{fs, path::PathBuf};

#[test]
fn api_error_messages() {
    for (body, code, msg) in [
        (r#"{"code":400,"msg":"阅读时长不足"}"#, 400, "阅读时长不足"),
        (
            r#"{"code":"401","msg":"登录已失效","data":null}"#,
            401,
            "登录已失效",
        ),
        (r#"{"code":403,"msg":"无权阅读"}"#, 403, "无权阅读"),
    ] {
        let envelope: ApiEnvelope<ChapterPagesData> = serde_json::from_str(body).unwrap();
        assert_eq!(envelope.code, code);
        assert_eq!(envelope.msg.as_deref(), Some(msg));
        assert!(envelope.success().is_none());
    }
}

#[test]
fn source_version() {
    let source: serde_json::Value =
        serde_json::from_str(include_str!("../res/source.json")).unwrap();
    assert_eq!(source["info"]["version"], 4);
}

#[test]
fn chapter_meta_deduplication_and_kinds() {
    let make = |kind: i64, name: &str| ChapterDto {
        id: 1,
        name: name.into(),
        cover: None,
        kind,
        order: 1,
        created_at: 0,
    };

    for (kind, name, ch, vol, title) in [
        (1, "第36话 (AI翻译)", Some(36.0), None, Some("AI翻译")),
        (1, "第22话", Some(22.0), None, None),
        (1, "第01话", Some(1.0), None, None),
        (1, "第3.1话", Some(3.1), None, None),
        (1, "第14-2话", Some(14.2), None, None),
        (1, "6.1话", Some(6.1), None, None),
        (1, "08话", Some(8.0), None, None),
        (1, "第66话 (第一季完结)", Some(66.0), None, Some("第一季完结")),
        (1, "第1话 恶魔", Some(1.0), None, Some("恶魔")),
        (1, "第679回 G-5真汉子", Some(679.0), None, Some("G-5真汉子")),
        (1, "第00话前传", Some(0.0), None, Some("前传")),
        (1, "第12话：标题", Some(12.0), None, Some("标题")),
        (1, "第12话 (上) (AI翻译)", Some(12.0), None, Some("(上) (AI翻译)")),
        (1, "机翻06话", Some(6.0), None, Some("机翻")),
        (1, "0.序章", Some(0.0), None, Some("序章")),
        (1, "1.冰霜女王之心", Some(1.0), None, Some("冰霜女王之心")),
        (1, "序章", None, None, Some("序章")),
        (1, "休息周·圣诞快乐！", None, None, Some("休息周·圣诞快乐！")),
        (1, "番外1话", None, None, Some("番外1话")),
        (1, "2024-05-01公告", None, None, Some("2024-05-01公告")),
        (3, "第01卷", None, Some(1.0), None),
        (3, "第15卷 特别版", None, Some(15.0), Some("特别版")),
        (3, "单行本特别篇", None, None, Some("单行本特别篇")),
        (2, "番外篇01", None, None, Some("番外篇01")),
        (2, "1-3卷附赠", None, None, Some("1-3卷附赠")),
        (2, "2027新年贺图", None, None, Some("2027新年贺图")),
    ] {
        let meta = make(kind, name).meta();
        assert_eq!(meta.chapter_number, ch, "chapter_number for {name:?}");
        assert_eq!(meta.volume_number, vol, "volume_number for {name:?}");
        assert_eq!(meta.title.as_deref(), title, "title for {name:?}");
    }

    assert!(!has_multiple_chapter_kinds(&[]));
    assert!(!has_multiple_chapter_kinds(&[make(1, "第1话"), make(1, "第2话")]));
    assert!(has_multiple_chapter_kinds(&[make(1, "第1话"), make(2, "番外")]));
    assert!(has_multiple_chapter_kinds(&[make(1, "第1话"), make(3, "第01卷")]));
}

#[test]
fn ad_reward_helpers() {
    let id = build_trans_id(1_700_000_000, 1);
    let parts: Vec<&str> = id.split('_').collect();
    assert_eq!(parts.len(), 3);
    assert_eq!(parts[0].len(), 32);
    assert!(parts[0].chars().all(|c| c.is_ascii_hexdigit()));
    assert_eq!(parts[1].len(), 8);
    assert_eq!(parts[2].len(), 13);
    assert!(parts[2].starts_with("1700000000"));
    assert!(is_reading_time_error("阅读时长不足，请观看广告领取"));
    assert!(!is_reading_time_error("无权阅读"));
    let p: AdProgressData = serde_json::from_str(
        r#"{"cooldown_until":"1700000000","remaining_count":3,"remaining_seconds":"0"}"#,
    )
    .unwrap();
    assert_eq!((p.remaining_seconds, p.remaining_count, p.cooldown_until), (0, 3, 1_700_000_000));
}

#[test]
fn signature() {
    assert_eq!(
        sign_api_path("/app/api/rank/list", 1700000000),
        "cf5887667f71124b0a706d7e6231ac71"
    );
}
#[test]
fn image_formats() {
    for h in [
        &b"\xff\xd8\xff\xe0\x00\x10JFIF\x00\x01"[..],
        b"\x89PNG\r\n\x1a\n\x00\x00\x00\r",
        b"GIF89a\x01\x00\x01\x00\x80\x00",
        b"RIFF\x12\x34\x00\x00WEBP",
    ] {
        assert!(is_valid_image_header(h))
    }
    assert!(!is_valid_image_header(b"RIFF\x12\x34\x00\x00WAVE"));
    assert!(!is_valid_image_header(b""));
}

#[test]
fn v7_decode_roundtrip() {
    let mut plain = vec![
        0xFF, 0xD8, 0xFF, 0xE0, 0x00, 0x10, b'J', b'F', b'I', b'F', 0x00, 0x01, 0x01, 0x00, 0x00,
        0x01,
    ];
    plain.extend_from_slice(&[0xAB; 128]);
    plain.extend_from_slice(&[0xFF, 0xD9]);
    let path = "/3/46659/933030/197/11.jpg";
    let seed = derive_seed(path, Some("v7"));
    assert_ne!(seed, 0);

    let mut enc = plain.clone();
    let mut state = seed;
    for byte in enc.iter_mut().take(64) {
        state = xorshift32(state);
        *byte ^= state as u8;
    }
    assert!(!is_valid_image_header(&enc));

    // Tier 1: header seed
    assert_eq!(decode_image(&enc, Some(seed), None, 64).as_deref(), Some(plain.as_slice()));
    // Tier 2: derived seed
    assert_eq!(decode_image(&enc, None, Some(seed), 64).as_deref(), Some(plain.as_slice()));
    // Tier 3: GF(2) seed recovery
    assert_eq!(recover_seed_gf2(&enc), Some(seed));
    assert_eq!(decode_image(&enc, None, None, 64).as_deref(), Some(plain.as_slice()));
    // Plaintext images are not modified
    assert_eq!(decode_image(&plain, Some(seed), Some(seed), 64), None);
}
#[test]
fn urls_and_credentials() {
    assert_eq!(clean_token("  bEaReR abc  "), "abc");
    assert_eq!(clean_token(" JWT:  abc "), "abc");
    assert_eq!(
        deep_link("https://www.lizimh.com/read?comic_id=46659"),
        Some("46659")
    );
    assert_eq!(deep_link("https://mh.lizimh.net/detail/42"), Some("42"));
    assert_eq!(deep_link("https://lizimh.com.example.org/42"), None);
    assert_eq!(
        extract_proxy_src_host("https://gimg1.baidu.com/app=a&src=https%3A%2F%2Fx0.lizimh.net")
            .as_deref(),
        Some(COVER)
    );
    assert_eq!(
        resolve_chapter_image_url("$jp$cf//3/1.jpg", HTTPS).unwrap(),
        "https://i.imge.store/3/1.jpg"
    );
    assert_eq!(
        extract_normalized_path_and_query("https://i.imge.store//3/1.jpg?q=1#x").unwrap(),
        "/3/1.jpg?q=1"
    );
}
#[test]
fn inline_dtos() {
    let d:ApiEnvelope<DetailData>=serde_json::from_str(r#"{"code":"200","data":{"id":"2","name":"书","picY":"","picX":"cover.jpg","isend":"2","chapters":[{"id":1,"name":"第14-2话","order":"9","created_at":0},{"id":"2","name":"第1话","order":2},{"id":3,"name":"A","type":"2"},{"id":4,"name":"B","type":2},{"id":5,"name":"卷","type":3}]}}"#).unwrap();
    let d = d.success().unwrap();
    assert_eq!(d.comic.status(), Status::Completed);
    assert_eq!(
        d.comic.resolve_cover_url("").unwrap(),
        "https://x0.lizimh.net/cover.jpg"
    );
    let chapters = sorted_chapters(d.chapters, "chapter");
    assert_eq!(
        chapters.iter().map(|c| c.id).collect::<Vec<_>>(),
        [1, 2, 4, 3]
    );
    assert_eq!(chapters[0].chapter_number(), Some(14.2));
    assert_eq!(chapters[0].date(), None);
    let rank:RankData=serde_json::from_str(r#"{"rank_list":[{"comic_list":[{"id":1,"name":"A"}]},{"comic_list":[{"id":"1","name":"B"}]}]}"#).unwrap();
    assert_eq!(rank.unique()[0].name, "A");
}
#[test]
fn resources() {
    let f: serde_json::Value = serde_json::from_str(include_str!("../res/filters.json")).unwrap();
    assert_eq!(f[1]["ids"], serde_json::json!(["", "1", "2"]));
    for filter in f.as_array().unwrap() {
        assert_eq!(
            filter["ids"].as_array().unwrap().len(),
            filter["options"].as_array().unwrap().len()
        )
    }
    let settings: serde_json::Value =
        serde_json::from_str(include_str!("../res/settings.json")).unwrap();
    assert_eq!(settings[0]["items"][1]["secure"], true);
    let source: serde_json::Value =
        serde_json::from_str(include_str!("../res/source.json")).unwrap();
    assert_eq!(source["info"]["id"], "zh.lizimh");
}

#[test]
#[ignore = "set LIZIMH_PROBE to a directory of captured API responses"]
fn captured_responses_and_webp() {
    let root = PathBuf::from(std::env::var_os("LIZIMH_PROBE").expect("LIZIMH_PROBE"));
    fn read<T: DeserializeOwned>(path: PathBuf) -> T {
        serde_json::from_slice::<ApiEnvelope<T>>(&fs::read(path).unwrap())
            .unwrap()
            .success()
            .unwrap()
    }
    let config: ConfigV3Data = read(root.join("config"));
    let g = config.cfg_general;
    assert_eq!(
        extract_proxy_src_host(&g.pic_domain).as_deref(),
        Some(COVER)
    );
    assert_eq!(g.img_generator.hosts(), [HTTPS, HTTP]);
    let rank: RankData = read(root.join("rank"));
    assert_eq!(rank.unique().len(), 96);
    assert_eq!(
        read::<CategoryData>(root.join("cat")).category_list.len(),
        15
    );
    assert_eq!(
        read::<SearchData>(root.join("search")).search_full.len(),
        19
    );
    for (mode, count) in [("all", 658), ("chapter", 545), ("volume", 133)] {
        let d: DetailData = read(root.join("detail"));
        assert_eq!(d.comic.id, 46659);
        assert_eq!(d.comic.status(), Status::Ongoing);
        let c = sorted_chapters(d.chapters, mode);
        assert_eq!(c.len(), count);
        assert!(
            c.windows(2)
                .all(|p| p[0].kind < p[1].kind
                    || (p[0].kind == p[1].kind && p[0].order >= p[1].order))
        );
    }
    let cover = fs::read(root.join("cover")).unwrap();
    assert!(is_valid_image_header(&cover));
    assert_eq!(&cover[8..12], b"WEBP");
    assert_eq!(
        u32::from_le_bytes(cover[4..8].try_into().unwrap()) as usize + 8,
        cover.len()
    );
    assert_eq!(decode_image(&cover, None, None, OBFUSCATED_BYTES), None);

    // Real captured obfuscated chapter images: img0 (no header seed), img1 (header seed 2230823250), old2 (header seed 2629763857)
    let img0 = fs::read(root.join("img0")).unwrap();
    let img1 = fs::read(root.join("img1")).unwrap();
    let old2 = fs::read(root.join("old2")).unwrap();
    assert_eq!(img0, img1);
    assert!(!is_valid_image_header(&img0));
    assert!(!is_valid_image_header(&old2));

    let img1_path = "/3/46659/933030/197/11.jpg";
    let old2_path = "/3/46659/9832/5.jpg";
    let img1_derived = derive_seed(img1_path, Some("v7"));
    let old2_derived = derive_seed(old2_path, Some("v7"));
    assert_eq!(img1_derived, 2230823250);
    assert_eq!(old2_derived, 2629763857);

    // Tier 1 (header seed), Tier 2 (derived seed on headerless img0), Tier 3 (GF(2) recovery)
    let dec_img1_hdr = decode_image(&img1, Some(2230823250), None, OBFUSCATED_BYTES).unwrap();
    let dec_img0_derived = decode_image(&img0, None, Some(img1_derived), OBFUSCATED_BYTES).unwrap();
    let dec_img0_gf2 = decode_image(&img0, None, None, OBFUSCATED_BYTES).unwrap();
    assert_eq!(dec_img1_hdr, dec_img0_derived);
    assert_eq!(dec_img1_hdr, dec_img0_gf2);
    assert!(is_valid_image_header(&dec_img1_hdr));
    assert!(dec_img1_hdr.starts_with(&[0xFF, 0xD8, 0xFF]));
    assert!(dec_img1_hdr.ends_with(&[0xFF, 0xD9]));

    let dec_old2_hdr = decode_image(&old2, Some(2629763857), None, OBFUSCATED_BYTES).unwrap();
    let dec_old2_gf2 = decode_image(&old2, None, None, OBFUSCATED_BYTES).unwrap();
    assert_eq!(dec_old2_hdr, dec_old2_gf2);
    assert!(is_valid_image_header(&dec_old2_hdr));
    assert!(dec_old2_hdr.starts_with(&[0xFF, 0xD8, 0xFF]));
    assert!(dec_old2_hdr.ends_with(&[0xFF, 0xD9]));
}
