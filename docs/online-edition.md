# Online edition and deferred workspaces

The default experience is the same lightweight, responsive chart homepage on
desktop browsers, phones and the Windows online client. It starts without an
account and without spawning a native terminal or an integrated workspace.
Public OHLC/catalog/search requests use the shared, bounded market cache;
anonymous callers cannot use private settings, agents, scripts or arbitrary
worker commands. Chart pan, timeframes, MA/EMA/RSI and trend/horizontal drawings
work immediately. Guest changes stay in this browser session. The explicit
login checkbox can save the guest chart/drawings to that account.

The selector switches to the original full trading workspace when requested.
The four independently hosted workspaces show a Load module button on first
entry. Only that button obtains a launch grant/starts the server runtime and
loads the iframe. Loaded iframes stay attached and keep state during navigation
and basic/full mode switches. Logout destroys them. This is a resource-loading
choice, not a paid tier. Custom studies/scans/alerts remain available through
the full workspace and the account tools. Existing native PC/web account sync
remains in place; the online Windows client uses the same browser account and
site preferences as the web/phone UI.

The online client is `crates/online-client` (`wanto-online.exe`). It embeds only a
small WebView host and branded icons, not egui/Pine, Node, Python, MongoDB or the
four projects. It uses a private per-Windows-user browser profile. First launch
asks for the deployed site URL; F10 changes it. Only HTTPS site roots and HTTP
loopback previews are accepted. Credentials/query tokens are rejected in the
configured URL. Native setup IPC is confined to the local setup page with a
random per-process nonce; remote pages cannot change the saved server URL.

`scripts/package-online-windows.ps1` is the fixed build/check/package entry.
Supply a verified Inno compiler and the Microsoft-signed Evergreen WebView2
bootstrapper. The package validates all embedded ICO images, the DLL's locked
crate checksum, the bootstrapper signature, source metadata and a 50,000,000-byte
installer ceiling. The optional VerificationURL exercises setup, a real native
WebView, icons and the unloaded homepage using a fresh isolated profile. Missing
WebView2 is installed by Microsoft's bundled small bootstrapper; this may require
an extra one-time Microsoft runtime download. No project components are installed
on the recipient. The online installer has its own stable upgrade identity and
does not replace the older local edition or its data.

Deploy the server from `web/README.md` with the isolated images and same-site
workspace subdomains in `web/workspaces.example.json`. All four backends run on
the server. A small client does not make server images, RAM or computation small.
The local Windows test proves the frontend/client and account flow; public Linux
Docker builds, cross-account concurrent load and firewall isolation still need
verification on the actual deployment host. No server/domain or public deployment
was created as part of this change. `http://127.0.0.1:8787` works only on the host
running that local preview; it is not a shareable public address.

The older large offline candidate is superseded and was not released. Its final
recipient checks exposed editable Python `.pth` paths and a Node recursive-copy
abort on Chinese asset paths. Public packaging now rebases those pointers to the
bundle, rejects unmapped paths and uses an explicit seed copy that rejects links.
