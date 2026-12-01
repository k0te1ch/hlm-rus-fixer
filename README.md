# Hotline Miami — Russian Language Fix (updated / HotlineGL build)

[Русская версия](README.ru.md)

[![CI](https://github.com/k0te1ch/hlm-rus-fixer/actions/workflows/ci.yml/badge.svg)](https://github.com/k0te1ch/hlm-rus-fixer/actions/workflows/ci.yml)

## Symptom

In the updated build (`HotlineGL.exe`) you select Russian — the logo and
splash screen turn Russian, but **all other text stays English**.

## Root cause

The game engine resolves the Documents folder via
`SHGetFolderPathA(CSIDL_PERSONAL)` and mangles non-ASCII characters when
converting the path from UTF-16. If the path contains Cyrillic — e.g. a
redirected `D:\Media\Документы` or a Russian Windows username — the game
can't read `hotline.cfg` and the localization data. In `debug.log` the path
shows up as `D:\Media\?????????\My Games\HotlineMiami\hotline.cfg`.
The language setting is never read, so text falls back to English. The logo
is still Russian because sprite language comes from the Steam API, not the
config file.

The classic community workaround — moving the Documents folder to an
ASCII-only path or creating a Latin-named Windows account — breaks paths
for other apps. Patching the game itself is much cleaner.

## The fix

A **single byte**: at the only call site of `SHGetFolderPathA`, the
`CSIDL_PERSONAL` argument (`0x05`, Documents) is changed to:

- `CSIDL_APPDATA` (`0x1A`, `%APPDATA%`) — when your `%APPDATA%` path is
  ASCII-only;
- `CSIDL_COMMON_APPDATA` (`0x23`, `%PROGRAMDATA%`) — when your Windows
  username is Cyrillic (so `%APPDATA%` contains Cyrillic too).
  `C:\ProgramData` is always ASCII and writable without admin rights.

The game then stores its config and saves in
`%APPDATA%\My Games\HotlineMiami` (or `%PROGRAMDATA%\...`) and the
localization loads correctly.

The patcher finds the patch location **via the PE import table**, not a
hardcoded offset, so it works on any build of the exe.

## Patcher

**Run `hlm-rus-fixer.exe`, click "Пропатчить".** It will:

- find `HotlineGL.exe` in all Steam libraries;
- create a backup (`HotlineGL.hlm-rus-fixer.bak` next to the game exe);
- patch the byte;
- migrate saves from Documents to the new location;
- relaunch itself as administrator via UAC if it lacks write access.

Download the prebuilt binary from
[Releases](https://github.com/k0te1ch/hlm-rus-fixer/releases).

Build from source (requires [Rust](https://rustup.rs)):

```
cargo build --release
```

## Manual patch (no patcher)

1. Back up `HotlineGL.exe`.
2. Open it in a hex editor.
3. Find the byte sequence `6A 00 6A 00 6A 05 6A 00 FF 15` —
   that's `push 0; push 0; push CSIDL_PERSONAL; push 0; call SHGetFolderPathA`.
4. Change `05` to `1A` (or `23` if your Windows username is Cyrillic).
5. Save, launch the game, select Russian.

## After patching

- Config and saves live in `%APPDATA%\My Games\HotlineMiami`
  (or `%PROGRAMDATA%\My Games\HotlineMiami`).
- **Verifying file integrity in Steam** or a game update restores the
  original exe — just run the patcher again.
- The old folder in Documents is no longer used by the game.

## Reverting

Either:

- click "Восстановить" in the patcher;
- delete `HotlineGL.exe` and rename `HotlineGL.hlm-rus-fixer.bak` back;
- Steam → Properties → Installed Files → Verify integrity.

## License

[MIT](LICENSE)
