# Add a language

Every text of Tai is in `rust/app/locales/`, one file per language. The window, the tray and the notifications read the same files.

1. Copy `en.json` to a file named after the language, for example `de.json` or `zh-TW.json`, and translate the right side of each line. What you leave out shows in English, so you can start small: delete the lines you have not done yet.
2. Add the language to `LANGS` in `rust/crates/tai-core/src/i18n.rs`: the name of the file, the name of the language in that language, the [Windows language id](https://learn.microsoft.com/windows/win32/intl/language-identifier-constants-and-strings) and the rule for plural forms.
3. Check the file:

   ```bash
   node rust/scripts/check-i18n.mjs --fix
   ```

4. Start Tai in the new language and look at every page, also in a small window:

   ```powershell
   $env:TAI_ROOT = "D:\tai-dev"; $env:TAI_LANG = "de"; cargo tauri dev
   ```

5. Open a pull request. A part of the texts is fine too.

## What the signs mean

| In the text | Meaning |
| --- | --- |
| `{n}`, `{name}`, `{dur}` | Filled in by Tai. Keep them, in any order |
| `**text**` | Bold |
| `((text))` | Smaller and gray |
| `[[text]]` | The name of an app or website |
| `key_one`, `key_other` | The forms for 1 and for other numbers. Use the forms of your language: `_zero`, `_one`, `_two`, `_few`, `_many`, `_other` |

- Keys with `date.`, `clock.`, `num.` and `period.` say in which order the parts of a date or number go. They may leave out parts.
- Keys that end in `.kw` are words for the search in the settings. Use the words people in your language would type.
- Keep it short: many texts are in narrow columns. `node rust/scripts/i18n-cdp.mjs wide <code>` lists the texts that do not fit (see the top of the file for how to start Tai for it).
