> [!IMPORTANT]
> **Vote: which logo for Tai?** Someone proposed a new one. Pick your favourite in [discussion #439](https://github.com/woijfwefw/Tai/discussions/439).
>
> **What should a minimal mode show?** Some users find the pages too crowded, so we plan a mode that shows only the basics. Tell us what you would keep and how you want to switch in [#432](https://github.com/woijfwefw/Tai/issues/432), in English or Chinese.

<div align="center">
    <p>English | <a href="README.zh-CN.md">简体中文</a></p>
    <img src="rust/app/public/logo.png" alt="Tai" width="96"/>
    <h1>Tai - app and website time tracker for Windows</h1>
    <p>See how long you use each app and website. Your data stays on your PC.</p>
    <p>Version 2 is rewritten in Rust + Tauri: lighter, faster, with a new interface. It reads the data of 1.x.</p>
</div>

## Screenshots

<table>
  <tr>
    <td align="center" colspan="2"><b>Overview</b>: screen time, insights, hours, categories, websites, top apps and trends on one screen</td>
  </tr>
  <tr>
    <td colspan="2" align="center"><img src="docs/screenshots/en/overview.png" alt="Overview" width="800"/></td>
  </tr>
  <tr>
    <td align="center" colspan="2"><b>Dark mode</b>: follows Windows, or switch it yourself</td>
  </tr>
  <tr>
    <td colspan="2" align="center"><img src="docs/screenshots/en/overview_dark.png" alt="Dark mode" width="800"/></td>
  </tr>
  <tr>
    <td align="center" colspan="2"><b>Activity · Apps</b>: every app you used, hour by hour. On the right: when you use them, which ones go together, and since when</td>
  </tr>
  <tr>
    <td colspan="2" align="center"><img src="docs/screenshots/en/apps.png" alt="Activity, apps" width="800"/></td>
  </tr>
  <tr>
    <td align="center" colspan="2"><b>Activity · Websites</b>: with the titles of the pages you read</td>
  </tr>
  <tr>
    <td colspan="2" align="center"><img src="docs/screenshots/en/sites.png" alt="Activity, websites" width="800"/></td>
  </tr>
  <tr>
    <td align="center"><b>App details</b></td>
    <td align="center"><b>Website details</b></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/en/app_detail.png" alt="App details" width="400"/></td>
    <td><img src="docs/screenshots/en/site_detail.png" alt="Website details" width="400"/></td>
  </tr>
  <tr>
    <td align="center" colspan="2"><b>Categories</b>: where your time goes, the last 13 months, what changed, and the top category of each day. The biggest uncategorized apps are listed first</td>
  </tr>
  <tr>
    <td colspan="2" align="center"><img src="docs/screenshots/en/categories.png" alt="Categories" width="800"/></td>
  </tr>
  <tr>
    <td align="center"><b>Inside a category</b></td>
    <td align="center"><b>Settings</b></td>
  </tr>
  <tr>
    <td><img src="docs/screenshots/en/members.png" alt="Inside a category" width="400"/></td>
    <td><img src="docs/screenshots/en/settings.png" alt="Settings" width="400"/></td>
  </tr>
</table>

## Features

| Feature | What it does |
| --- | --- |
| App time | Records how long each window is in front, added up by hour. It pauses when you leave the PC (you can turn this off or choose after how many minutes). A gamepad counts as using the PC |
| Camera presence check | Optional, off by default. After a short idle (60 s) it opens the camera for one photo, looks whether someone sits in front of the marked area and counts you away at once instead of after the full idle minutes. Nothing is saved: the frame is compared in memory and the file the old versions wrote is deleted. Pick the camera and its pixel format when several are fitted |
| Health reminders | Optional. Eight rules for sitting too long, eyes, wrists, typing, water and late nights, each with its own threshold and cooldown, shown as a corner banner, a card, a full-screen sheet or a Windows notification. Banner and card never take the focus; quiet hours, lock and away suspend them. Nothing about the reminders is stored |
| Cron alarms | Optional. Write a standard five-field cron expression and get a card, banner, sheet or notification when it is due, with an optional countdown and a mode that requires you to acknowledge it. Shares the popup window with the health reminders, reads and writes nothing else |
| Website time | With the browser extension (Chrome / Edge / Firefox) it records the time and title of each page |
| Windows of an app | Shows how long you used each document, mini program or emulator window of an app. Windows can count in another category by their title |
| Periods | Every page can show a day, week, month, year or your own range, compared with the period before |
| Insights | Says in plain words what is different today, such as “1.5 hours more than usual” |
| Categories | Group apps and websites. Rules sort them automatically by name, folder or address. A website can count in an app category, its time is then taken out of the browser. Categorize many at once or by dragging, with undo |
| Merge apps | When a renamed program shows up twice, right-click to merge the two. Time under the old name counts there from then on. A backup is saved first |
| Ignore list and allowlist | Leave out apps and websites by process name, address or regular expression, or track only the apps or websites on the allowlist |
| Linked apps | For work on several screens: a group of apps counts time together |
| Reminders | Set minutes per day for an app, a website or a category and get a Windows notification when you reach them |
| Live display | See how long you have used the current app on the taskbar, and today’s total, categories and hours on your desktop. Both are off by default: Settings → Live display |
| Backup and merging | Saves a copy to a folder of your choice automatically, a cloud folder works too. Records of another computer can be merged in without counting anything twice |
| Export | Saves any period as CSV (UTF-8 with BOM, opens in Excel), or copies it as a table to paste |
| Languages | English and Simplified Chinese. New installs follow Windows, and you can change it in Settings → General |
| Appearance | Light, dark or like Windows. Chart colors come from the icons of your apps and websites. Zoom, font and corners can be changed |

## Getting started

### 1. Install

#### Download (recommended)

1. Open the releases page: https://github.com/woijfwefw/Tai/releases
2. Pick one file under `Assets` of the latest version:
   - `Tai_x.y.z_x64-setup.exe`: installer. It installs for your user only and needs no administrator rights. To update, install over the old version, your data is kept
   - `Tai_x.y.z_x64_portable.zip`: portable. Unzip it anywhere and run `tai-app.exe`. The data is saved next to the exe
3. Tai starts and shows an icon in the system tray

#### Scoop

```powershell
scoop bucket add tai https://github.com/woijfwefw/Tai
scoop install tai/tai
```

Quit Tai before you update (right-click the tray icon), then run `scoop update tai`. The data is in Scoop’s `persist\tai` folder and survives updates.

winget is not available yet.

> Do not run Tai as administrator. It also tracks apps that run as administrator. If you tick “Run this program as an administrator” for Tai, Windows blocks it at sign-in and it no longer starts with Windows.
>
> Tai 2 needs the Microsoft Edge WebView2 Runtime. Windows 10 and 11 usually have it, and the installer downloads it if it is missing.

### 2. Track websites (optional)

1. Turn on “Track websites” in Settings → Websites
2. Install the browser extension:
   - Chrome / Edge:
     1. Download `Tai_extension_chrome_x.y.z.zip` from the [latest release](https://github.com/woijfwefw/Tai/releases/latest) and unzip it into a folder that you keep. The folder [WebExtensions/Chrome](WebExtensions/Chrome) of the source works too
     2. Open `chrome://extensions` (`edge://extensions` in Edge) and turn on “Developer mode”
     3. Click “Load unpacked” and choose the folder
     4. An extension installed this way does not update itself: after a new version of Tai, unzip the new file over this folder and click the reload button of the extension on that page
   - Firefox: install [Tai Sentry](https://addons.mozilla.org/firefox/addon/tai-sentry/) from the Mozilla store (maintained by the community). After you come back to the PC, version 0.2 in the store counts again only once you switch tabs or windows. [WebExtensions/Firefox](WebExtensions/Firefox) in this repository has the fix but is not in the store yet
3. The extension sends the time of the current page to Tai over `ws://127.0.0.1:8908/TaiWebSentry` on your own PC. No other server is involved

### 3. Import old data, change computers

**Move from 1.x**

1. Quit 1.x (right-click the tray icon)
2. On its first start, Tai 2 looks for the data of 1.x and asks whether to import it (records, icons, settings). It only copies, the old files stay as they are
3. If it finds nothing, choose the folder of 1.x yourself in Settings → Data → Import data
4. Then turn off “start with Windows” in 1.x, or both versions run at the same time. Tai reminds you of this after the import

**Merge or replace**

When Tai 2 already has records, you can choose:

- **Merge** adds the records you do not have yet and keeps your settings. Importing the same data again counts nothing twice. If both computers were used at the same time, the time is added up, at most 1 hour per app per hour
- **Replace** puts that data in place of all your records and categories

Both save your present records in `Data\backup` first.

**Back up and restore**

Choose a folder in Settings → Data → Automatic backup, and Tai saves a copy of your records there from time to time. A cloud folder works too. To restore, choose the backup file in Import data, then “Replace”. A backup holds records and categories, but no settings, icons or window titles.

**Take only the categories**

Settings → Data → Categories exports the categories, their rules and what is sorted into them as a file for another computer. It contains app names, website domains and window title rules, but no times.

### 4. Uninstall

1. Turn off “Start with Windows” in Settings → Startup, if it is on
2. Uninstall Tai, or delete its folder

## Run from source

### What you need

- Windows 10 / 11 (x64)
- [Rust](https://www.rust-lang.org/tools/install): the version is set in `rust/rust-toolchain.toml`, rustup installs it by itself
- [Node.js](https://nodejs.org/) 20.19+ or 22.12+
- Microsoft C++ Build Tools and WebView2, see the [Tauri prerequisites](https://tauri.app/start/prerequisites/)
- Tauri CLI (optional): `cargo install tauri-cli --version "^2" --locked`. Without it, use `npm run tauri` in place of `cargo tauri` below

### Get the code

```bash
git clone https://github.com/woijfwefw/Tai.git
cd Tai/rust/app
npm ci
```

### Start in development mode

```bash
cargo tauri dev
# or with the Tauri CLI of the project, nothing else to install:
npm run tauri dev
```

Use a separate data folder, so that the Tai you use every day is not touched:

```powershell
$env:TAI_ROOT = "D:\tai-dev"; cargo tauri dev
```

### Run the tests

```bash
cd rust
cargo test -p tai-core
cargo clippy -p tai-core -p tai-app
```

### Build

```bash
cd rust/app
cargo tauri build
```

The installer is `rust/target/release/bundle/nsis/Tai_<version>_x64-setup.exe`, the program itself `rust/target/release/tai-app.exe`.

### Publish a new version

1. Set the version (in `tauri.conf.json`, `package.json`, `package-lock.json`, `Cargo.toml` and `Cargo.lock` at once):

   ```bash
   node rust/scripts/set-version.mjs x.y.z
   ```

2. Commit and push, then tag it and push the tag:

   ```bash
   git push
   git tag vx.y.z
   git push origin vx.y.z
   ```

3. GitHub Actions builds everything and creates a draft release with the installer, the portable version (each with a `.sha256` file) and the browser extensions
4. Check the text and the files on the releases page, then publish it
5. Afterwards update the Scoop and winget manifests, see [packaging/README.md](packaging/README.md) (in Chinese)

> For a test build without a release, use Run workflow in Actions → Release on GitHub (the button appears once the workflow file is in master). The files are under Artifacts of that run.
>
> The build stops with an error when the tag does not match the version numbers.

### Folders

| Folder | Content |
| --- | --- |
| `rust/crates/tai-core` | The core: tracking the window in front, SQLite storage, statistics, settings, WebSocket server for the extension |
| `rust/app/src-tauri` | The Tauri shell: window, tray, single instance, start with Windows, commands |
| `rust/app/src` | The interface: Vue 3 + TypeScript |
| `rust/app/locales` | The texts in each language |
| `rust/app/design` | Design notes for the pages (in Chinese) |
| `WebExtensions` | The browser extensions for Chrome / Edge and Firefox |
| `bucket`, `packaging` | Manifests for Scoop and winget |
| `Core`, `UI`, `Updater` | Source of the C# / WPF version 1.x |

## Data and privacy

- Everything is stored in the program folder on your PC, in `Data\data.db` (SQLite, not encrypted) and `Data\AppConfig.json`
- Window titles (such as document or chat names) are stored only on this PC. You can turn this off in Settings or exclude single apps. Browsers and password managers are left out by default. Automatic backups contain no window titles; exported CSV and category files may
- Tai goes online in two cases only: to download website icons when website tracking is on, and to ask GitHub for the latest version and its release notes when you click “Check for updates” or turn on “Check on start” (off by default)
- Tai does not collect or upload anything about you
- The browser extension talks only to Tai on the same PC
- The camera is used only after you switch the presence check on: pixels are compared in memory, **no picture is written to disk**, the device is held for one photo (1-2 s) and released, and the result never leaves the PC. Only the debugging switch (Settings → Camera presence → keep the latest frame) saves one picture, and it is overwritten each time and deleted again when you turn it off
- The "continuous typing" health rule installs a keyboard hook only while that rule is on, and it counts **how often and when**, never which keys; switching the rule off removes it at once

## Disclaimer

1. This is an open source tool, provided as is. There is no guarantee that the numbers are accurate or complete.
2. The data can be private (page titles, window titles, which apps you use). Take care of the `Data` folder, and check screenshots and exported files before you share them.
3. Follow the law and the rules of your workplace when you use it.

## Thanks to

1. **[Planshit/Tai](https://github.com/Planshit/Tai)**: the author of Tai 1.x
2. **[Tauri](https://tauri.app/)**
3. **[Vue](https://vuejs.org/)**
4. **[rusqlite](https://github.com/rusqlite/rusqlite)**

## Contributing

Issues and pull requests are welcome, in English or Chinese. To add a language, see [docs/translating.md](docs/translating.md).
