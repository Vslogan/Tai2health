# 包管理器

| 渠道 | 文件 | 状态 |
| --- | --- | --- |
| Scoop | [`bucket/tai.json`](../bucket/tai.json) | 本仓库就是 bucket，合并到 master 后生效 |
| winget | [`winget/woijfwefw.Tai`](winget/woijfwefw.Tai) | 2.5.0 已提交到 [microsoft/winget-pkgs](https://github.com/microsoft/winget-pkgs/pull/514991)，等审核合并 |

两边都要等 Release 正式发布（不是草稿）以后再更新，否则下载地址打不开。

## Scoop：发新版后更新

装了 Scoop 的话，在仓库根目录用 PowerShell 运行下面的命令，版本号、下载地址和 sha256 会一起改好：

```powershell
& "$(scoop prefix scoop)\bin\checkver.ps1" tai .\bucket -Update
```

没装 Scoop 就手动改 `bucket/tai.json` 里的 `version`、`url` 和 `hash`，`hash` 在 Release 附带的 `Tai_x.y.z_x64_portable.zip.sha256` 里。

改完提交并推送到 master，用户运行 `scoop update tai` 就能升级。

## winget：第一次提交

提交会用你的 GitHub 账号 fork microsoft/winget-pkgs 并提一个 PR。

1. 安装工具：`winget install Microsoft.WingetCreate`
2. 检查清单：

   ```powershell
   winget validate --manifest packaging\winget\woijfwefw.Tai\2.5.0
   ```

3. 提交，按提示在浏览器里登录 GitHub：

   ```powershell
   wingetcreate submit --prtitle "New package: woijfwefw.Tai version 2.5.0" packaging\winget\woijfwefw.Tai\2.5.0
   ```

   也可以用 token：在 GitHub 建一个 classic token，只勾 `public_repo`（不支持 fine-grained token），放进环境变量 `WINGET_CREATE_GITHUB_TOKEN`。不要写在命令行里，也不要提交到仓库。

4. 第一次提 PR 时，机器人会要求签 CLA，按它的提示回复即可。PR 合并后才能用 `winget install woijfwefw.Tai` 安装，合并前不要在 README 里写可以用 winget 安装。

如果第一次提交时已经有更新的版本，先按那个版本改好清单（文件夹名、`PackageVersion`、`InstallerUrl`、`InstallerSha256`、`ReleaseDate`、`ReleaseNotesUrl`）再提交。

## winget：发新版后更新

第一次的 PR 合并以后，每个新版本运行：

```powershell
wingetcreate update woijfwefw.Tai --version x.y.z --urls https://github.com/woijfwefw/Tai/releases/download/vx.y.z/Tai_x.y.z_x64-setup.exe --out packaging\winget
```

它会下载安装包、算好 sha256，把新清单放在 `packaging\winget\manifests\w\woijfwefw\Tai\x.y.z`。把 `x.y.z` 文件夹移到 `packaging\winget\woijfwefw.Tai\` 下，检查 `ReleaseDate` 和 `ReleaseNotesUrl` 是不是新版本的，再用上面的 `wingetcreate submit` 提交这个文件夹。

安装包在系统里登记的发布者是 `github`（Tauri 从应用标识 `io.github.woijfwefw.tai` 里取的），所以清单里有 `AppsAndFeaturesEntries`，更新时要保留。
