# Notes: shipping, releases, website

Moved out of `CLAUDE.md` (Nov 2026) to keep the briefing short. Keep it current: update it in the same commit as the code.

## Phase 14: repo, CI, packages, screenshots

### Consistent Windows packages and local updates

0.3.8 adds automatic local module packs and user-triggered module upgrades.
Follow `docs/local-modules.md`: the module release is separate from the stable
main-app release, and local build outputs are not a public download service until
the maintainer approves publishing the exact assets.

For the native homepage without a server URL, use
`scripts/package-local-windows.ps1 -InstallerCompiler <ISCC.exe>` with the same
portable toolchain options. It wraps the checked native ZIP build and produces
`wantotrading-local-windows-x64-setup.exe`, capped at 50 MB. It contains no
optional module runtimes, cloud backend or private machine configuration. The
original native AppID/upgrade GUID remain compatible; `/QA=1` uses its own local
installer test identity and never modifies real shortcuts. First launch is the
normal local PC chart UI, with no server setup page.

**Server-connected edition.** Use
`scripts/package-online-windows.ps1` for the small, online-only PC client,
which shares the current PC chart interface and explicitly loaded optional
workspaces with phones/web browsers. It is separate from the legacy local
desktop installer below. See `docs/online-edition.md`; a public server/domain
has not been deployed. The old large offline candidate was superseded before
release; its final recipient check found editable Python paths and a Unicode
recursive-copy abort, both now fixed in the public bundling/host code.

For one-file sharing, add `-Installer -InstallerCompiler <ISCC.exe>` to the
`-Local -Complete -BundleConfiguration` invocation. This prepares a slim public
payload instead of an intermediate multi-GB ZIP, then compiles
`wantotrading-complete-windows-x64-setup.exe`. It includes all four applications,
fixed WebView2, Node, Python, MongoDB, app-local C++ DLLs, licenses and sources.
The compiler is a verified build tool, not a recipient dependency. The manifest
and explicit Inno file list reject private state and outside paths. Exact
installed production dependencies (including nested versions) are retained;
browser build tools, source maps, tests and the unused mongos/redistributable
installer are omitted. Research keeps Vite for user-editable pages.

The full installer is per-user, offers English/Simplified Chinese, defaults to a
desktop shortcut, uses content-hashed EXE/icon names and the established shell
AppID/upgrade GUID. Restart Manager requests a normal application close; it does
not force-terminate unsaved work. No AppData workspace is an uninstall target.
For isolated installation QA, `/QA=1 /DIR=<owned-test-dir> /VERYSILENT
/SUPPRESSMSGBOXES /NORESTART` uses a separate uninstall identity, creates no
shortcuts and never launches the real workspace. Test install, repeat install,
module launches and uninstall with a user-data sentinel before sharing.

The intelligence host reads Next's serialized production config, like the
heatmap host: it must not require an SWC/npm download on first launch. Global
UI translation walks only changed subtrees in bounded batches; frame decoding
uses native `Uint8Array.fromBase64` when available, with a byte-identical fallback.

For sharing the integrated product, use `package-windows.ps1 -Local -Complete
-BundleConfiguration <private-build-inputs.json>`. The normal updater archive
stays unchanged; the additional `wantotrading-complete-windows-x64.zip` contains
the four prepared public applications, Node/Python/MongoDB, optional fixed
WebView2 and the matching app-local C++ runtime DLLs. Its independent complete
manifest checks every payload file; fixed order/timestamps keep repeated inputs
deterministic. `scripts/package-complete-windows.py` documents the machine-local
input format. Include flat prepared npm dependencies for research's editable
frontend to avoid pnpm junctions and Windows long-path extraction failures.
For large prepared dependency trees, the private configuration can set `zip_tool`
to a 7-Zip executable. Parallel file hashes and the optional threaded ZIP writer
retain the independent per-file SHA verification. The compressor binary's digest
is recorded, timestamps are disabled, and regression checks compare repeated
identical-input archives with `WANTO_PACKAGE_TEST_7ZIP` set to that executable.
Never place build input paths, private runtime.json, account secrets or databases
in that ZIP. Public source ZIPs and component licenses remain included.
Recipients extract the whole archive and open `opentern.exe`; the app creates
module manifests under their own workspace using executable-relative paths.

`scripts/package-windows.ps1` is the Windows build entry point. It runs fmt,
clippy and workspace tests, then builds the final executable once. `-Local`
uses the optimized development build; `-CargoRunner`, `-BinaryPath`,
`-PythonExecutable` and `-OutputDirectory` support an external portable toolchain.
Release mode retains the updater's x64/ARM64 archive names and Inno installer.
No packaging/install step strips or patches the compiled executable.

GNU Windows builds import `WebView2Loader.dll`; MSVC builds link it statically.
The packager inspects PE imports, includes the DLL only when required, extracts
the matching architecture from the Cargo.lock-verified crate archive, and records
its checksum. Verification rejects a missing/extra/wrong-architecture loader.
Native icon checks run from an isolated folder containing the actual archive
payload, and installation copies every verified manifest member. This prevents
a development PATH from hiding a loader missing from the installed program.

`windows_package.py` verifies the GUI PE subsystem and every embedded icon
image against the source ICO (including 16/32/48/256 sizes). Native builds also
run `--verify-package`, which checks a hidden window's small/large icon handles
and the explicit Windows process identity without opening a workspace or making
network requests. Cross-architecture packages record that native verification
was not run. Archives have an exact file allowlist, fixed order/timestamps,
per-file SHA256 manifest and a sidecar archive checksum. Packaging twice from
the same inputs must produce identical ZIP bytes. This does not promise identical
compiler output across different toolchains or different source trees.

Windows shell identity is `packaging/windows/app-id.txt`, shared by startup,
archive checks and Inno shortcuts. `with_app_id` alone is Wayland-specific.
Both title-bar and taskbar icons remain explicitly installed for both renderers.
Inno's upgrade AppId GUID is unchanged.

`scripts/install-windows-package.ps1` validates before copying and refuses to
replace a running application window. Once the package is verified, it holds
the normal `app.lock` handover lock until background alert workers exit on
their own (bounded wait, no forced termination or alert-setting changes).
It installs the executable unchanged, writes
direct EXE shortcuts with the same AppUserModelID, a content-addressed executable
filename and a hash-named icon, reads
their properties back, and checks both installed EXE hashes. The unchanged
`Opentern.exe` copy remains for compatibility; shortcuts use the content-addressed
copy to avoid stale Explorer icon entries at the previous executable path.
Managed files and
shortcuts are backed up and restored if installation fails. Only its own fresh
staging directory is removed. Data directories and private scripts are not moved.
Optional Python/temp settings live in an untracked `opentern-runtime.json`
beside the installed executable and are applied before threads start. They
replace a cmd.exe intermediary without writing global environment variables.

Regression checks: `test_windows_package.py` with `OPENTERN_PACKAGE_TEST_EXE`
pointing to a GUI build checks deterministic packaging, tampering, missing icons,
private-file/traversal rejection. `test-windows-install.ps1` checks repeated
installation, direct shortcut metadata, rollback after a late failure and an
untouched workspace sentinel in a disposable folder. The packaging entry point
runs these checks (installation checks only for the native architecture).
Actual Explorer/taskbar rendering still requires a visual desktop check; native
icon handles and shortcut metadata cannot prove the shell cache's appearance.

`macos-preview.yml` builds development branch pushes (`dev/**`) or manual runs
without publishing a release. It reuses `bundle-macos.sh` on `macos-15-intel`,
checks both binary architectures, the ad-hoc signature and bundled icon, and
uploads DMG/ZIP packages with SHA256SUMS and the source commit for 30 days.
These previews use thin LTO and remain ad-hoc signed, without Apple notarization.
The architecture check passes the input binary before `-verify_arch`; its trailing
arguments are architecture names only. Preserve the Rust cache on failed runs too.

**Phase 14 (started 16 Oct 2026, the maintainer's go):** `ahaan-shah/opentern`
   on GitHub, **public since 21 Oct 2026** (v0.1.2, the maintainer's go after a
   full history scan for secrets and personal data: clean). CI runs leaks, `cargo audit`, fmt, clippy
   and tests on Linux, plus clippy and tests on macOS 15 and Windows
   (since 0.2.5). Pushes that only change Markdown or `docs/` (except
   `docs/scripting.md`, compiled in) skip `ci.yml`; the leak check is its own
   `leaks.yml` and runs on every push. `release.yml` on a `v*` tag builds Linux x86-64 +
   ARM64 tarballs (`scripts/package-linux.sh`), a universal macOS `.app` as
   `.dmg` + `.zip` (`scripts/bundle-macos.sh`, ad-hoc signed, not notarized),
   Windows x64 + ARM64 zips and an Inno Setup installer
   (`scripts/package-windows.ps1`, `packaging/windows/opentern.iss`; never
   change its AppId), plus `SHA256SUMS`, `install.sh` (Linux) and `install.ps1`
   (Windows). Asset names are a contract with the updater.
   `THIRD-PARTY-LICENSES.txt` (`scripts/third-party-licenses.py`; re-run after
   dependency or asset changes) ships in every package and in the binary
   (`opentern --licenses`).
   The updater falls back to the `gh` CLI on a 404 (private repo) for the check
   and the download, and now **requires** SHA256SUMS. Settings → About: logo,
   version, Check for updates, the launch-check toggle. Screenshots (README
   and website) are `site/media/*.webp`: demo data, taken with `OPENTERN_STILL`
   plus `OPENTERN_STILL_NOINPUT=1` (ignores mouse and keys, so no stray
   crosshair or typed keys), a fresh `--data-dir` per shot, `theme:<name>` for
   the theme deck; 2160x1350 grabs scaled to 1880x1175 WebP. Release history is
   in `CHANGELOG.md`. The macOS and Windows builds have been tested on a real
   Mac and PC and work. Website shots
   of a tiled window: a temporary Hyprland rule floats new opentern windows
   at 1080x675 (`hyprctl eval 'otShot = hl.window_rule({ name =
   "opentern-shot", match = { class = "^opentern$" }, float = true, size =
   {1080, 675}, move = {17, 59} })'`, then `otShot:set_enabled(false)`); grab
   only after `hyprctl activewindow` shows your own pid; `widget:none` closes
   the side panel. Still to do: notarizing the macOS app.

## Updates and the install lines (0.3.6)
- **The updater never waits without a limit** (`update::Limits`): 10 s to
  connect (ureq shares it across a host's addresses, so one that doesn't
  answer falls through to the next), 30 s for a response, and downloads in
  2 MB HTTP ranges with 90 s each, a stalled or dropped piece asked for again
  from the byte it got to (four tries without progress). Before 0.3.6 there
  were no limits: one of GitHub's four download addresses not answering on the
  maintainer's network held each request for Linux's ~2 min TCP timeout, and
  the bar sat at 100% while `SHA256SUMS` was fetched. Tests: `update::tests`
  (a local server that stalls, drops, ignores ranges, never answers) and
  `live_release_download` (ignored; the real release through GitHub's redirect).
- Steps (`update::Step`) show in Settings → About and on the top-bar button; a
  failed install is `Phase::Retry` with the reason in words
  (`updater::reason`) and Try again. Work folders of interrupted updates
  (`.opentern-update-<pid>` beside the binary) are cleared on launch.
- **`install.sh`**: curl with `--connect-timeout 10 --retry 4 --speed-limit
  1024 --speed-time 30`; a download or unpack that can't be saved in
  `$TMPDIR` (a full `/tmp`, or a per-user quota) moves to the cache folder;
  curl's exit codes are said in words. **`install.ps1`**: 60 s per request,
  four tries, `%LOCALAPPDATA%` when the temp folder is full, `SHA256SUMS`
  required. CI's `installers` job runs both for real on every push (Linux with
  a 1 MB temp folder).
- `bundle-macos.sh` sizes the `.dmg` itself: `hdiutil`'s own guess fell short
  once the app grew (0.3.5's first tag).

## Website
**Screenshots (refreshed 24 Nov 2026):** demo data in a seed workspace
(`scripts/ma_cross.pine`, an MA Cross 12/30 strategy; five NSE sector indices
written into settings `custom_indices`), a fresh copy per shot, the window
floated to 1080x675 on ws10 and grabbed with `grim -T` (see
`CLAUDE.local.md`), then `magick -resize 1880x1175 -quality 86` to WebP.
Stills: home `script:ma_cross.pine,add:bb,add:rsi` (+`light`, or
`theme:<name>` for the theme deck), `tab:script`, `tab:strategy r`,
`lab:heatmap`, `grid:Four`, `screen`, `tab:indices,max,widget:none`,
`symbol:NSE:RELIANCE,tf:1D,tab:seasonality,max,widget:none`,
`settings:general,scroll:196` (past Folders, whose paths would show),
`overview`, and the agent with `agent:claude,claude-model:sonnet,claude:<msg>`
plus `OPENTERN_CLAUDE` pointed at a throwaway stand-in CLI that replays one
scripted turn (like `claude/fake_claude.py`; keep it out of the repo).
`site/` (static: `index.html`, `style.css`, `site.js`, fonts, `media/`) in
Spotsie's style and Opentern's theme colours, published by `pages.yml` to
https://ahaan-shah.github.io/opentern/ on pushes touching `site/`. Install lines
must match `install.sh` / `install.ps1` and the README.

## Releasing (only when asked; same as Magpie and Spotsie)
0. **Ask the maintainer whether to run a whole-app code review first.** Only on
   a yes: review the entire app (not just the diff since the last tag), fix what
   it finds (into `## Unreleased`), report, and stop until they've looked and
   say go. On a no, carry on.
1. Bump `version` in `Cargo.toml` (workspace) and every `opentern-* = { version
   = … }` path dep in `crates/*/Cargo.toml`, README's `OPENTERN_VERSION=`
   example; `cargo update -w`.
2. **What's new notes**: an entry for the version at the top of
   `whatsnew::RELEASES` (a test fails without it). Then the
   `CHANGELOG.md` entry (`## X.Y.Z (date)`; if there's a `## Unreleased`
   section, rename it and check it covers everything since the last tag): a short plain summary, then New /
   Changed / Fixed / Removed, each item leading with a bold user-facing result.
   The release notes are cut from it (the publish job fails without one). Never
   placeholder notes.
3. **Exchange holidays (yearly, and when an exchange announces next
   year's):** `uv run --with exchange_calendars scripts/exchange-holidays.py`,
   add one-off announcements to its `EXTRA_*` lists, check the diff of
   `venue_days.rs`; add NSE's new year to `NSE_HOLIDAYS` by hand.
   If dependencies or bundled assets changed: `python3
   scripts/third-party-licenses.py`. Run `cargo audit` (CI fails on advisories).
4. fmt / clippy / test / `scripts/check-leaks.sh`, plus the cross-checks
   against second sources (`cargo test -p opentern-data --test crosscheck --
   --ignored --nocapture --test-threads=1`: US closes = Nasdaq's to the cent,
   Binance vs Coinbase, NSE vs BSE listings, old prices pinned). Then commit, push `main`, and
   **wait until every CI job is green on that commit** before tagging
   (CI covers Linux, macOS and Windows since 0.2.5). Also look at the
   annotations of the last CI and Release runs (`gh run view <id>`) for
   runner-image deprecation notices: 0.2.5's first tag hit a scheduled
   macOS 14 brownout (GitHub retired it 2 Nov 2026) and its macOS job
   was cancelled before it started. Images are pinned; move `ci.yml` and
   `release.yml` together when one is announced for retirement.
5. `git tag -a vX.Y.Z -m "Opentern X.Y.Z" && git push origin vX.Y.Z`; watch
   `release.yml` with `gh run watch`. A `workflow_dispatch` run builds every
   platform without publishing (do one after changing packaging).
6. Don't install the new version locally (`install.sh` or otherwise) unless
   the maintainer asks.
**Gate before step 5 (tagging): the maintainer tests it** (their rule, 24 Nov 2026):
   build (`cargo build --profile fast`), open it for them on workspace 10
   (see `CLAUDE.local.md`), and wait for their go. Skip only when they
   say so, and even then suggest they try it first.
7. Asset names are a contract with `install.sh`, `install.ps1` and
   `update::asset_name`. Don't rename them.

### wantotrading fork branding (December 2026)

Public product titles, Windows/macOS archive names, app bundles, shortcuts and the two optional dashboard wordmarks use wantotrading. Update checks and download scripts point to wtsgold/wantotrading. Keep the original MIT notices and each dashboard's separate attribution/license. Internal Cargo/SDK names, archive payload executable, workspace/keyring/protocol identifiers, Windows shell identity and installer upgrade GUID remain stable for compatibility. The Windows updater resolves the stable archive payload even when launched from a hash-named shortcut. Old theme names resolve to the renamed themes. No account server or admin console is supplied by rebranding.
