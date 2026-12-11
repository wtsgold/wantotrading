# Accounts, guest charts and device sync

The website homepage opens the original chart and drawing tools without signing
in. A random, HttpOnly 12-hour guest session owns a separate workspace. Guests
cannot use personal scripts, alert monitoring, providers, agents, account APIs,
file upload/download or module administration. Signing in can import that guest's
layouts and drawings; the checkbox is explicit. Expired guest workspaces are
cleaned on the server. Public raw native execution is still prohibited: configure
the isolated container image before opening the complete UI to public visitors.

The PC account icon uses the same Better Auth email/password account. Enter the
website origin, using HTTPS except for loopback previews. Device bearer tokens
are held in the OS keychain, stored hashed on the server, and tied to a live
Better Auth session. Disabling a user, revoking a session or signing out the
device revokes access. The device token cannot administer users or configure AI.

Each PC account has its own local cache. Existing offline workspaces remain
separate. First sign-in defaults to downloading cloud data; the optional merge
checkbox backs up the current portable data before merging it. Offline account
edits are retained and merged on reconnection. Both editions exchange snapshots
about every five seconds, with optimistic versions and a three-way merge.
Independent entries merge; conflicting changes retain the server value and keep
the local change in a downloadable backup (the five latest server backups) and
the PC's `.sync-conflict.json`. No screen edit is replaced while a newer edit is
still pending locally. Local layout recency timestamps are excluded from sync.

Synced categories: named watchlists, layouts and chart indicator configurations,
drawings, templates, favorites, alert definitions, supported indicator file types
and portable settings (including theme, language, timezone and shortcuts). The
limit is 4 MB per account snapshot, 200 files and 256 KB per file. Python copied
from another device remains held until the user approves its execution. Device
paths, AI/provider passwords, keychains, caches and embedded applications' private
databases are not copied. Each integration retains its own per-account local
state; this is not cross-device replication of every upstream application's DB.

Cloud account alerts run on the server, not simultaneously on both PCs and the
browser. Native message receipts and read status flow back to the PC. Configure
notification credentials on the server account; a PC's private token is not
uploaded automatically. The server must stay running for cloud monitoring.

The bottom-right global language control switches Simplified Chinese / English
and forwards the choice to cached integrated pages. User scripts, company names,
source news and AI answers retain their original text; existing news translation
buttons remain available. More native languages remain in General settings.

The original PC AI agent uses a locally installed and authorized Claude / Codex
CLI. Windows Codex desktop's bundled executable is also discovered when it is
outside PATH. The browser AI panel uses the current account's separately
encrypted OpenAI-compatible API configuration (OpenAI or DeepSeek), not the
server owner's CLI login. A provider model name and API key are required; site
sign-in is not AI authorization. Tests inject a fake model transport; no real
paid model call or external notification is needed to validate the flow.
