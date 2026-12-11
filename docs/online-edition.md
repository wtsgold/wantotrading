# Online edition and deferred workspaces

For a homepage that works without configuring a server, use the native local
chart installer from `scripts/package-local-windows.ps1`. It packages the same
desktop engine and icon checks through `package-windows.ps1 -Local`, followed by
an x64 Inno installer capped at 50,000,000 bytes. Charts, drawings, native Pine and
built-in indicators run locally; live data still needs provider connectivity.
No website URL, web database or account is needed to open the homepage. Cloud
sync and hosted alerts still need a deployment. The four optional applications
and their large runtimes are excluded from this core package; they require
separately installed module payloads. This installer preserves the native
upgrade identity and user data; it is separate from the small online client.

The default homepage uses the existing PC egui interface and rendering path on
web, the online Windows client and phone browsers: the same top toolbar, left
drawing tools, right icon rail, indicators and chart controls. Charts and drawing
work before login. The previous separate basic shell and its toggle were removed;
an old `wanto-experience=lite` browser setting is migrated away. Performance and
small-client requirements must not introduce a different chart interface.

The four independently hosted workspaces still show a Load module button on
first entry. Only that button obtains a launch grant, starts the module runtime
and loads its iframe. Loaded iframes stay attached during navigation. Signing out
destroys them. Chart/indicator/drawing tools belong to the default PC interface
and do not have a separate Load gate. Existing native PC/web account sync remains
in place; guest drawings can be claimed after explicit confirmation at login.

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
