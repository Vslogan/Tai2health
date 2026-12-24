# Tai Sentry (Firefox)

[中文说明](#中文)

The Firefox extension for website time in Tai. It works like `WebExtensions/Chrome`: it sends the time of the page in front to Tai over `ws://127.0.0.1:8908/TaiWebSentry` on the same PC.

First turn on “Track websites” in Tai under Settings → Websites.

## Requirements

- Firefox 142 or later (needed for `data_collection_permissions`)

## Load it for development

1. Open `about:debugging#/runtime/this-firefox` in Firefox
2. Click “Load Temporary Add-on…” and choose `manifest.json` in this folder
3. The toolbar icon turns active once it is connected to Tai

Firefox removes a temporary add-on when it restarts. To keep it, it has to be signed by Mozilla.

## Check and pack

With Node.js and Mozilla’s [web-ext](https://github.com/mozilla/web-ext):

```powershell
npx web-ext lint
```

```powershell
npx web-ext build
```

The zip goes to `web-ext-artifacts/`, which `.gitignore` leaves out. Do not commit it.

## 中文

Tai 网页浏览统计的 Firefox 扩展，逻辑与 `WebExtensions/Chrome` 相同：通过本机的 `ws://127.0.0.1:8908/TaiWebSentry` 把当前网页的浏览时长发给 Tai。

使用前先在 Tai 的 设置 → 网站统计 中打开「启用网站浏览统计」。

- 需要 Firefox 142 或更高版本（`data_collection_permissions` 需要 142+）
- 临时加载：打开 `about:debugging#/runtime/this-firefox`，点「临时载入附加组件…」，选择本目录下的 `manifest.json`。工具栏图标变为激活状态就是连上了。Firefox 重启后临时扩展会被移除，长期使用需要经 Mozilla 签名
- 检查和打包用上面的 `web-ext` 命令，生成的 zip 在 `web-ext-artifacts/`，不要提交到仓库
