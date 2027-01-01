use crate::{
    crypto::sign_api_path,
    models::*,
    settings::{self, get, set},
};
use aidoku::{
    AidokuError, Result,
    imports::{net::Request, std::current_date},
};
use alloc::{format, string::String, vec::Vec};
use serde::de::DeserializeOwned;
use serde_json::{Value, json};

const MAIN: &str = "https://mh.lizimh.net";
const BACKUP: &str = "https://cdn.xn--49sp21ev1t.com";
const LOGIN: &str = "请在源设置中登录自己的栗子漫画账号或填写有效 Token";
enum Failure {
    Auth(Option<String>),
    Business(i64, Option<String>),
    Network,
    Rejected(Option<String>),
}
impl From<Failure> for AidokuError {
    fn from(e: Failure) -> Self {
        match e {
            Failure::Auth(msg) => AidokuError::message(msg.as_deref().unwrap_or(LOGIN)),
            Failure::Business(code, msg) => AidokuError::message(format!(
                "{}（错误码：{code}）",
                msg.as_deref().unwrap_or("栗子漫画拒绝了请求")
            )),
            Failure::Network => AidokuError::message("栗子漫画线路连接失败，请切换 API 线路"),
            Failure::Rejected(msg) => AidokuError::message(
                msg.as_deref()
                    .unwrap_or("栗子漫画未返回可用数据，请检查账号权限或稍后重试"),
            ),
        }
    }
}
enum Action<'a> {
    Read,
    Login(Vec<u8>),
    Chapter(&'a str),
}
fn api<T: DeserializeOwned>(
    path: &str,
    params: &str,
    action: Action,
) -> core::result::Result<T, Failure> {
    let choice = get("apiHost");
    let hosts: &[&str] = match choice.as_str() {
        MAIN => &[MAIN],
        BACKUP => &[BACKUP],
        _ if get("cachedApiHost") == BACKUP => &[BACKUP, MAIN],
        _ => &[MAIN, BACKUP],
    };
    let t = current_date();
    let signature = sign_api_path(path, t);
    for &host in hosts {
        let url = format!("{host}{path}?lzsign={signature}&t={t}{params}");
        let req = match &action {
            Action::Read => Request::get(&url),
            Action::Login(body) => {
                Request::post(&url).map(|r| r.header("Content-Type", "application/json").body(body))
            }
            Action::Chapter(token) => Request::get(&url).map(|r| r.header("authorization", token)),
        };
        let Ok(req) = req else { continue };
        let Ok(response) = req
            .header("User-Agent", "Dart/3.5 (dart:io)")
            .header("Accept", "application/json")
            .send()
        else {
            continue;
        };
        let status = response.status_code();
        if !matches!(status, 200..=299 | 400 | 401 | 403) {
            continue;
        }
        let bytes = response.get_data().unwrap_or_default();
        let envelope = match serde_json::from_slice::<ApiEnvelope<Value>>(&bytes) {
            Ok(envelope) => envelope,
            Err(_) if status >= 400 => {
                // HTTP errors may omit code. A non-JSON 403 can be a proxy failure.
                let json = serde_json::from_slice::<Value>(&bytes).ok();
                if status == 403 && json.is_none() {
                    continue;
                }
                ApiEnvelope {
                    code: status.into(),
                    msg: json
                        .as_ref()
                        .and_then(|v| v["msg"].as_str())
                        .map(String::from),
                    data: None,
                }
            }
            Err(_) => continue,
        };
        let code = envelope.code;
        let msg = envelope.msg.filter(|s| !s.trim().is_empty());
        if status == 401
            || code == 401
            || (matches!(action, Action::Chapter(_)) && (status == 403 || code == 403))
        {
            return Err(Failure::Auth(msg));
        }
        if !matches!(code, 200 | 201) && code < 500 {
            return Err(Failure::Business(code, msg));
        }
        if matches!(status, 400 | 403) {
            return Err(Failure::Business(status.into(), msg));
        }
        if code >= 500 {
            continue;
        }
        let data = envelope.data.ok_or(Failure::Rejected(msg))?;
        let Ok(parsed) = serde_json::from_value(data) else {
            continue;
        };
        set("cachedApiHost", host);
        return Ok(parsed);
    }
    Err(Failure::Network)
}
pub fn read<T: DeserializeOwned>(path: &str, params: &str) -> Result<T> {
    Ok(api(path, params, Action::Read)?)
}
pub fn ensure_config() {
    let last = get("configTime").parse::<i64>().unwrap_or_default();
    if (0..21600).contains(&(current_date() - last)) {
        return;
    }
    if let Ok(config) = read::<ConfigV3Data>(
        "/app/api/configv3",
        "&platform=android&packname=com.rexvcs.vip&appsign256=20B59075C649E453EE8559612641B0014F26BAAD3BCC36F38C1301B82F3B34BD",
    ) {
        let g = config.cfg_general;
        set(
            "cachedPicDomain",
            &extract_proxy_src_host(&g.pic_domain).unwrap_or_else(|| COVER.into()),
        );
        set("cachedImgHosts", &g.img_generator.hosts().join(","));
        set("configTime", &format!("{}", current_date()));
    }
}
pub fn hosts() -> Vec<String> {
    let mut hosts = Vec::new();
    let preferred = get("imageHost");
    let cached = get("cachedImgHosts");
    for host in core::iter::once(preferred.as_str())
        .chain(cached.split(','))
        .chain([HTTPS, HTTP])
        .map(str::trim)
    {
        if (host.starts_with("https://") || host.starts_with("http://"))
            && !hosts.iter().any(|h| h == host)
        {
            hosts.push(host.into())
        }
    }
    hosts
}
pub fn login(email: &str, pwd: &str) -> Result<String> {
    let body = serde_json::to_vec(&json!({"email":email,"pwd":pwd}))
        .map_err(|_| AidokuError::message("登录参数无效"))?;
    let data: LoginData = api("/app/api/user/login", "", Action::Login(body))?;
    let token = clean_token(&data.token);
    if token.is_empty() {
        return Err(AidokuError::message(LOGIN));
    }
    set("savedEmail", email);
    set("savedPassword", pwd);
    set("cachedToken", token);
    Ok(token.into())
}
pub fn get_chapter_pages(id: i64) -> Result<Vec<String>> {
    let manual = get("manualToken");
    let mut token = clean_token(&manual).into();
    let (email, pwd) = settings::credentials();
    let saved = !email.is_empty() && !pwd.is_empty();
    if String::is_empty(&token) {
        token = get("cachedToken")
    }
    let refreshed = token.is_empty();
    if refreshed {
        if !saved {
            return Err(AidokuError::message(LOGIN));
        }
        token = login(&email, &pwd)?;
    }
    let path = format!("/app/api/chapter/v3/{id}");
    let fetch = |token: &str| api::<ChapterPagesData>(&path, "", Action::Chapter(token));
    let data = match fetch(&token) {
        Err(Failure::Auth(_)) if saved && !refreshed => fetch(&login(&email, &pwd)?)?,
        other => other?,
    };
    if data.pics.is_empty() {
        return Err(AidokuError::message("章节暂无可用图片，请检查阅读权限"));
    }
    Ok(data.pics)
}
pub fn image(url: &str) -> Result<Request> {
    Ok(Request::get(url)?.header("Referer","https://www.lizimh.com/").header("User-Agent","Mozilla/5.0 (iPhone; CPU iPhone OS 17_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/17.0 Mobile/15E148 Safari/604.1"))
}
