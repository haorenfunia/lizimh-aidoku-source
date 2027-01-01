# 栗子漫画 · Aidoku 原生源

适用于 Aidoku 0.7.1 及以上版本。支持热门排行、最新更新、关键词搜索、分类 / 状态 / 标签筛选、漫画详情、章节分组、深链、API 主备切换、图床容错切换，以及 `imgio-fast-obfuscation-v7` 章节图片原生解码阅读。

**鉴权说明：**章节页只取官方接口 `/app/api/chapter/v3/{id}` 返回的清单。账号剩余阅读时长为 0 时，源会自动伪造广告奖励回执（`/app/api/ad/reward/query`）把时长补上再重取，开关在「源设置 → 阅读与线路 → 阅读时长不足时自动领取广告奖励」。请在源设置的「账号登录」中输入自己的栗子漫画邮箱和密码，或直接填写官方 Token。

在源设置的「账号登录」中输入自己的栗子漫画邮箱和密码。新版章节需要有效账号及相应阅读权限。也可以填写官方 Token，支持带 `Bearer ` 或 `jwt:` 前缀的值。手动 Token 优先，退出账号时请单独清空该字段。为支持凭证过期后重试，账号、密码和登录 Token 会保存在源的本地 defaults 中。图片请求不附加登录凭证。

## 本地构建

在本目录使用稳定版 Rust。Windows 若缺少 MSVC 链接器且已安装 GNU 工具链，可在当前 PowerShell 设置 `$env:RUSTUP_TOOLCHAIN='stable-x86_64-pc-windows-gnu'`。

```sh
rustup target add wasm32-unknown-unknown
cargo test
cargo build --release --target wasm32-unknown-unknown
cargo install --git https://github.com/Aidoku/aidoku-rs --rev e1320b0a2e11afb59e4dee374883a2212d325699 aidoku-cli --locked
aidoku package sources/zh.lizimh
aidoku build sources/zh.lizimh/package.aix --name "栗子漫画 Aidoku Source"
```

WASM 位于 `target/wasm32-unknown-unknown/release/lizimh.wasm`。可选样本测试：把 `LIZIMH_PROBE` 环境变量设为包含 `config`、`rank`、`cat`、`search`、`detail` 和明文 `cover` 的原始样本目录，再运行 `cargo test -- --include-ignored`。普通测试和 CI 无需这些文件。

如果本机没有 `aidoku-cli`，完成 Release 编译后可运行 `python scripts/package_local.py`。脚本只依赖 Python 标准库，生成 `public/sources/zh.lizimh-v1.aix`、`public/icons/zh.lizimh-v1.png` 和 `public/index.min.json`。运行 `python scripts/package_local.py --verify` 可只读核对当前构建产物、WASM 函数导出、ZIP 内容及索引。`public/` 已由 Git 忽略。

## GitHub Pages

以本目录为独立仓库根目录，在 Settings → Pages 选择 GitHub Actions。在 `main` 分支手动运行工作流或更新该分支后，Actions 将发布 `public/`。在 Aidoku 中添加 Pages 站点下的 `index.min.json` 地址。

图标来自 `iszhangyt/lizimh-mihon` 的 `mipmap-xxxhdpi/ic_launcher.png`，许可见 [ICON-LICENSE](ICON-LICENSE)。
