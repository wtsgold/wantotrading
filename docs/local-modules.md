# Optional local desktop modules

Windows x64 uses the existing PC chart interface and local engine. The homepage
does not require an account, website URL, Node, Python or MongoDB. A right-rail
module that has not been installed shows its download and disk estimate and a
single **Download and open** button. That explicit action installs its payload
and dependencies locally. Cached modules open without another download and keep
their existing page while the user visits another section.

## Layout and downloads

`crates/app/assets/modules/windows-x64.json` is the initial catalog compiled into
the app. It fixes the release origin, allowed module identifiers, ZIP names,
SHA256 checksums, compressed/uncompressed sizes, disjoint mount prefixes and
required entry points. Only the product's GitHub Releases origin is accepted.
The installer has no user-editable production download URL.

Public payloads are under `optional-modules/<release-version>` in the base
desktop workspace. A custom `--data-dir` therefore keeps downloads on that same
drive, including an existing D-drive workspace. Logged-in accounts share these
public dependencies; mutable module settings/databases/browser profiles remain
inside the current account's private workspace. Installer upgrades and uninstalls
do not remove that workspace or its cached modules.

Seven independent packs cover shared Node/host scripts/WebView2 bootstrapper,
Python, MongoDB and the four applications. The official Microsoft-signed small
WebView2 installer is invoked only if the system web component is missing. Its
own download is additional to the module estimate. A fixed 940 MiB browser
runtime is not included in each module. Source archives and notices accompany
the module payloads. The first prepared version totals 739,957,113 download bytes:

| First module on a clean machine | Download bytes, including dependencies |
| --- | ---: |
| Global dashboard | 183,930,808 |
| Intelligence hub | 154,265,304 |
| Stock research | 356,118,112 |
| Market heatmap | 174,395,173 |

Previously installed dependencies within that release are reused. All four use
about 2 GB of uncompressed public files, plus runtime/user caches and optional
system browser installation. Download ZIPs are removed after successful install;
unfinished downloads are retained for resumption. Interrupted extraction staging
is reclaimed under a version-wide cross-process lock. User data is never an
extraction or cleanup target.

The Rust installer accepts bounded Range responses, verifies the entire ZIP and
each declared file, rejects traversal, case duplicates, links and undeclared
members, and extracts into a fresh owned staging directory. Completion markers
are written only after installation. These checks do not isolate arbitrary user
Python or the user's local CLI agents; the existing native execution model stays
unchanged.

## Updates

Main-app updates retain the existing verified ZIP updater. The new desktop
version is 0.3.8, so earlier 0.3.7 installations can discover it once published.
Checks run after launch and every 12 hours while enabled; manual checks remain
in Settings → About. Installation/restart require the user's click.

Module checks read the product's published GitHub release metadata and the
highest newer `desktop-modules-YYYY.MM.DD.N` release catalog. Drafts and catalogs
outside the product repository are ignored/rejected. Pack integrity is checked
against that trusted HTTPS catalog. No packs are downloaded during an update
check. Cache scans are bounded to once per 30 seconds rather than each frame.
Available module updates create one notification per version per session and
appear with an **Upgrade module** button under Settings → About.

An upgrade installs into a separate version directory, then atomically selects
that catalog for the one module after successful installation. Private workspace
data stays in place. Failure or cancellation keeps the previous selection and
payload; prior public versions remain available for recovery. Different modules
may use different versions until the user upgrades each one. Old public caches
are currently retained rather than automatically purged.

## Build and publication

1. Prepare public runtime/module roots with the existing complete bundle builder.
2. Run `scripts/package-module-packs.py` with that prepared stage, the verified
   Microsoft bootstrapper, an output directory, a versioned module release tag
   and the compiled catalog destination. It rejects machine-local Python hooks.
3. Run the Rust checks and opt-in UI/recipient verification, then build the small
   homepage installer with `scripts/package-local-windows.ps1`.
4. After the maintainer approves public publication, upload all seven packs,
   `module-catalog.json` and `SHA256SUMS` to the exact module release tag. Mark it
   prerelease / not Latest so it does not replace the main-app update channel.
5. Publish the main 0.3.8 installer, native updater ZIP and matching SHA256SUMS in
   the separate stable `v0.3.8` release. Never publish an unverified/dirty build.

Preparing code and local packs does **not** publish their GitHub download URLs.
Before publication, other computers receive the clear “download not published”
message. No personal server/domain is needed to distribute these static assets.

## Verification and boundaries

Core tests cover checksum tampering, traversal, undeclared paths, cancellation,
Range resumption, no-network cache reuse, version ordering and keeping the old
payload when a new version fails. An explicit ignored UI test uses owned
loopback sources and isolated caches to exercise the real Download/Upgrade
controls without touching the developer's workspace:

```
WANTO_MODULE_QA_CONFIG=<owned-config> cargo test -p opentern local_module_download_and_upgrade_from_the_real_ui -- --ignored
```

The QA configuration accepts only explicit loopback origins and does not change
the normal app's server or download settings. Separate native recipient checks
install all four actual packs, open real child webviews, check branding,
resize/visibility, cached page retention, source links and stock chart handoff,
with the developer's Node/Python/Mongo directories removed from PATH.

This module mechanism currently targets Windows x64. Mobile/web clients still
need their hosted backends; they cannot install Windows runtimes. Local public
market/news/ship/X/prediction-market sources remain subject to their own network
availability, provider keys and coverage. Account sync requires a deployed
account service; monitoring while the PC is off requires a cloud alert service.
