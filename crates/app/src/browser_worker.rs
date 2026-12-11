//! Browser backend for the real egui application. All application state is
//! inside the gateway-assigned account workspace, never the desktop workspace.
use crate::app::App;
use base64::Engine;
use egui::{Event, Modifiers, PointerButton, RawInput, pos2, vec2};
use serde_json::{Value, json};
use std::io::{self, BufRead, Write};
use std::path::Path;
use std::sync::{Mutex, OnceLock};

static LINKS: OnceLock<Mutex<Vec<String>>> = OnceLock::new();
static COMMANDS: OnceLock<Mutex<Vec<Value>>> = OnceLock::new();
static RAIL_TARGETS: OnceLock<Mutex<std::collections::BTreeMap<String, Value>>> = OnceLock::new();
type Pickers = std::collections::HashMap<u64, crossbeam_channel::Sender<Vec<std::path::PathBuf>>>;
static PICKERS: OnceLock<Mutex<Pickers>> = OnceLock::new();
static NEXT_PICKER: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
pub(crate) fn enabled() -> bool {
    std::env::var_os("WANTO_BROWSER_WORKER").is_some()
}
pub(crate) fn guest() -> bool {
    std::env::var("WANTO_BROWSER_GUEST").as_deref() == Ok("1")
}
pub(crate) fn require_login() -> bool {
    if guest() {
        open("https://wantotrading.invalid/workspace/account");
        true
    } else {
        false
    }
}
pub(crate) fn rail_target(key: &str, label: &str, rect: egui::Rect) {
    if enabled() {
        RAIL_TARGETS.get_or_init(Default::default).lock().unwrap().insert(
            key.into(),
            json!({"key":key,"label":label,"rect":[rect.min.x,rect.min.y,rect.max.x,rect.max.y]}),
        );
    }
}
pub(crate) fn open(url: &str) {
    LINKS.get_or_init(Default::default).lock().unwrap().push(url.into());
}
pub(crate) fn notify(title: &str, body: &str, sound: bool) {
    COMMANDS
        .get_or_init(Default::default)
        .lock()
        .unwrap()
        .push(json!({"type":"notification","title":title,"body":body,"sound":sound}));
}
pub(crate) fn download(path: &Path) {
    COMMANDS
        .get_or_init(Default::default)
        .lock()
        .unwrap()
        .push(json!({"type":"download","path":path}));
}
pub(crate) fn pick(kind: &str) -> crossbeam_channel::Receiver<Vec<std::path::PathBuf>> {
    let (tx, rx) = crossbeam_channel::bounded(1);
    let id = NEXT_PICKER.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    PICKERS.get_or_init(Default::default).lock().unwrap().insert(id, tx);
    COMMANDS
        .get_or_init(Default::default)
        .lock()
        .unwrap()
        .push(json!({"type":"picker","kind":kind,"id":id}));
    rx
}
fn b64(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}
fn mods(v: &Value) -> Modifiers {
    Modifiers {
        alt: v["alt"].as_bool().unwrap_or(false),
        ctrl: v["ctrl"].as_bool().unwrap_or(false),
        shift: v["shift"].as_bool().unwrap_or(false),
        mac_cmd: v["meta"].as_bool().unwrap_or(false),
        command: v["ctrl"].as_bool().unwrap_or(false) || v["meta"].as_bool().unwrap_or(false),
    }
}
fn events(q: &Value) -> Vec<Event> {
    let mut result = vec![Event::ModifiersChanged(mods(q))];
    for v in q["events"].as_array().into_iter().flatten().take(256) {
        let at = pos2(
            v["x"].as_f64().unwrap_or(0.) as f32,
            v["y"].as_f64().unwrap_or(0.) as f32,
        );
        match v["type"].as_str().unwrap_or("") {
            "move" => result.push(Event::PointerMoved(at)),
            "button" => result.push(Event::PointerButton {
                pos: at,
                button: match v["button"].as_u64().unwrap_or(0) {
                    1 => PointerButton::Middle,
                    2 => PointerButton::Secondary,
                    _ => PointerButton::Primary,
                },
                pressed: v["pressed"].as_bool().unwrap_or(false),
                modifiers: mods(v),
            }),
            "wheel" => result.push(Event::MouseWheel {
                phase: egui::TouchPhase::Move,
                unit: egui::MouseWheelUnit::Point,
                delta: vec2(
                    v["dx"].as_f64().unwrap_or(0.) as f32,
                    v["dy"].as_f64().unwrap_or(0.) as f32,
                ),
                modifiers: mods(v),
            }),
            "text" => {
                if let Some(s) = v["text"].as_str().filter(|s| s.len() < 262144) {
                    result.push(Event::Text(s.into()));
                }
            }
            "paste" => {
                if let Some(s) = v["text"].as_str().filter(|s| s.len() < 262144) {
                    result.push(Event::Paste(s.into()));
                }
            }
            "key" => {
                if let Some(key) = v["key"].as_str().and_then(egui::Key::from_name) {
                    result.push(Event::Key {
                        key,
                        physical_key: None,
                        pressed: v["pressed"].as_bool().unwrap_or(false),
                        repeat: v["repeat"].as_bool().unwrap_or(false),
                        modifiers: mods(v),
                    });
                }
            }
            "mods" => result.push(Event::ModifiersChanged(mods(v))),
            "copy" => result.push(Event::Copy),
            "cut" => result.push(Event::Cut),
            "leave" => result.push(Event::PointerGone),
            _ => {}
        }
    }
    result
}
pub(crate) fn run(dir: &Path) -> Result<(), String> {
    // This is a dedicated subprocess: these flags cannot affect a desktop instance.
    unsafe {
        std::env::set_var("WANTO_BROWSER_WORKER", "1");
        std::env::set_var("WANTO_SECRET_FILE", dir.join("native-secrets.enc"));
        std::env::set_var("OPENTERN_HEADLESS", "1");
    }
    opentern_core::transfer::apply_pending(dir);
    let mut store = opentern_core::Store::open(dir).map_err(|e| e.to_string())?;
    if store.value(crate::i18n::KEY).is_none() {
        let _ = store.set_value(
            crate::i18n::KEY,
            &std::env::var("WANTO_BROWSER_LANG")
                .ok()
                .filter(|s| crate::i18n::Lang::from_code(s).is_some())
                .unwrap_or_else(|| "zh-Hans".into()),
        );
    }
    if store.value(crate::timezones::KEY).is_none()
        && let Ok(tz) = std::env::var("WANTO_BROWSER_TZ")
        && jiff::tz::TimeZone::get(&tz).is_ok()
    {
        let _ = store.set_value(crate::timezones::KEY, &json!({"Zone":tz}).to_string());
    }
    let scripts = dir.join("scripts");
    std::fs::create_dir_all(&scripts).map_err(|e| e.to_string())?;
    store
        .set_value("scripts_dir", &scripts.to_string_lossy())
        .map_err(|e| e.to_string())?;
    let ctx = egui::Context::default();
    let mut app = App::with_context(&ctx, Default::default(), store, false);
    let started = std::time::Instant::now();
    let mut output = io::BufWriter::new(io::stdout());
    let mut pending_events: std::collections::HashMap<i64, Value> = Default::default();
    let mut event_versions: std::collections::HashMap<i64, (Vec<_>, bool, Option<i64>)> = Default::default();
    for line in io::stdin().lock().lines() {
        let line = line.map_err(|e| e.to_string())?;
        if line.len() > 16 * 1024 * 1024 {
            return Err("Frame input too large".into());
        }
        let q: Value = serde_json::from_str(&line).map_err(|_| "Invalid frame")?;
        let mut sync_applied = None;
        if let Some(data) = q.get("syncData").filter(|v| v.is_object()) {
            let data: opentern_core::transfer::CloudData =
                serde_json::from_value(data.clone()).map_err(|_| "Invalid sync data")?;
            let expected: Option<opentern_core::transfer::CloudData> = q
                .get("syncExpected")
                .filter(|v| v.is_object())
                .and_then(|v| serde_json::from_value(v.clone()).ok());
            sync_applied = Some(app.cloud_apply(&data, expected.as_ref())?);
        }
        if let Some(route) = q["navigate"].as_str() {
            use crate::shell::{Tab, Widget};
            app.chart_home();
            app.layout.widget = match route {
                "world" => Some(Widget::WorldMonitor),
                "intel" => Some(Widget::Osiris),
                "research" => Some(Widget::TickStock),
                "markets" => Some(Widget::OpenStock),
                "agent" => Some(Widget::Claude),
                "alerts" => Some(Widget::Alerts),
                "scanner" => Some(Widget::MarketScan),
                _ => Some(Widget::Watchlist),
            };
            if route == "scripts" {
                app.layout.tab = Some(Tab::Editor);
            }
        }
        if let Some(action) = q["railAction"].as_str() {
            use crate::shell::Widget;
            match action {
                "home" => app.chart_home(),
                "theme" => app.toggle_dark(&ctx),
                "shortcuts" => app.open_settings(crate::settings::Cat::Shortcuts),
                "language" => app.account.language_open = !app.account.language_open,
                "lang:en" | "lang:zh-Hans" => {
                    let code = action.strip_prefix("lang:").unwrap();
                    let lang = crate::i18n::Lang::from_code(code).unwrap();
                    let _ = app.store.set_value(crate::i18n::KEY, code);
                    app.set_language(lang, &ctx);
                    app.account.language_open = false;
                }
                "account" => {
                    app.chart_home();
                    open("https://wantotrading.invalid/workspace/account");
                }
                key => {
                    if let Ok(widget) = serde_json::from_value::<Widget>(json!(key)) {
                        app.layout.widget = if app.layout.widget == Some(widget) {
                            None
                        } else {
                            Some(widget)
                        };
                    }
                }
            }
            if !matches!(
                action,
                "theme" | "account" | "WorldMonitor" | "Osiris" | "TickStock" | "OpenStock"
            ) {
                open("https://wantotrading.invalid/workspace/terminal");
            }
        }
        if let Some(acks) = q["nativeAcks"].as_array() {
            for ack in acks.iter().take(2000) {
                if let Some(id) = ack["id"].as_i64()
                    && pending_events.get(&id).is_some_and(|v| v["version"] == ack["version"])
                {
                    pending_events.remove(&id);
                }
            }
        }
        let width = q["width"].as_f64().unwrap_or(1400.).clamp(640., 2560.) as f32;
        let height = q["height"].as_f64().unwrap_or(900.).clamp(480., 1600.) as f32;
        if let Some(picker) = q["picker"]["id"].as_u64()
            && let Some(sender) = PICKERS.get_or_init(Default::default).lock().unwrap().remove(&picker)
        {
            let paths = q["picker"]["paths"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|v| v.as_str())
                .map(std::path::PathBuf::from)
                .filter(|p| p.starts_with(dir))
                .collect();
            let _ = sender.send(paths);
        }
        if let Some(ids) = q["readEvents"].as_array() {
            let ids: Vec<i64> = ids.iter().filter_map(|v| v.as_i64()).take(2000).collect();
            app.alerts.mark_read(&mut app.store, &ids);
        }
        if let Some(controls) = q["alertControls"].as_array() {
            for control in controls.iter().take(100) {
                if let Some(id) = control["id"].as_i64() {
                    if control["action"] == "delete" {
                        app.delete_alert(id);
                    } else if let Some(mut alert) =
                        app.alerts.list.iter().find(|(a, _)| a.id == id).map(|(a, _)| a.clone())
                        && let Some(active) = control["enabled"].as_bool()
                    {
                        alert.active = active;
                        app.alerts.save(&mut app.store, alert);
                    }
                }
            }
        }
        let mut ev = events(&q);
        if let Some(image) = q["screenshot"]
            .as_str()
            .filter(|s| s.len() < 12 * 1024 * 1024)
            .and_then(|s| base64::engine::general_purpose::STANDARD.decode(s).ok())
            .and_then(|bytes| {
                let decoder = png::Decoder::new(std::io::Cursor::new(bytes));
                let mut reader = decoder.read_info().ok()?;
                if reader.info().width > 2560 || reader.info().height > 1600 {
                    return None;
                }
                let mut pixels = vec![0; reader.output_buffer_size()?];
                let info = reader.next_frame(&mut pixels).ok()?;
                let pixels = &pixels[..info.buffer_size()];
                let colors = match info.color_type {
                    png::ColorType::Rgba => pixels
                        .as_chunks::<4>()
                        .0
                        .iter()
                        .map(|p| egui::Color32::from_rgba_unmultiplied(p[0], p[1], p[2], p[3]))
                        .collect(),
                    png::ColorType::Rgb => pixels
                        .as_chunks::<3>()
                        .0
                        .iter()
                        .map(|p| egui::Color32::from_rgb(p[0], p[1], p[2]))
                        .collect(),
                    _ => return None,
                };
                Some(egui::ColorImage::new(
                    [info.width as usize, info.height as usize],
                    colors,
                ))
            })
        {
            ev.push(Event::Screenshot {
                viewport_id: egui::ViewportId::ROOT,
                user_data: egui::UserData::default(),
                image: std::sync::Arc::new(image),
            });
        }
        let raw = RawInput {
            screen_rect: Some(egui::Rect::from_min_size(egui::Pos2::ZERO, vec2(width, height))),
            time: Some(started.elapsed().as_secs_f64()),
            events: ev,
            focused: true,
            ..Default::default()
        };
        RAIL_TARGETS.get_or_init(Default::default).lock().unwrap().clear();
        let mut out = ctx.run_ui(raw, |ui| {
            if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| app.frame(ui))).is_err() {
                app.recover();
            }
        });
        let textures:Vec<Value>=out.textures_delta.set.iter().flat_map(|(id,deltas)|deltas.iter().map(move |delta|{
   let egui::ImageData::Color(image)=&delta.image;let mut bytes=Vec::with_capacity(image.pixels.len()*4);for pixel in &image.pixels{bytes.extend_from_slice(&pixel.to_array());}
   json!({"id":format!("{id:?}"),"width":image.size[0],"height":image.size[1],"position":delta.pos,"pixels":b64(&bytes)})
  })).collect();
        let primitives = ctx.tessellate(out.shapes, out.pixels_per_point);
        let mut meshes = Vec::new();
        for primitive in primitives {
            if let egui::epaint::Primitive::Mesh(mesh) = primitive.primitive {
                let mut vertices = Vec::with_capacity(mesh.vertices.len() * 20);
                for v in &mesh.vertices {
                    for f in [v.pos.x, v.pos.y, v.uv.x, v.uv.y] {
                        vertices.extend_from_slice(&f.to_le_bytes());
                    }
                    vertices.extend_from_slice(&v.color.to_array());
                }
                let mut indices = Vec::with_capacity(mesh.indices.len() * 4);
                for i in &mesh.indices {
                    indices.extend_from_slice(&i.to_le_bytes());
                }
                meshes.push(json!({"texture":format!("{:?}",mesh.texture_id),"clip":[primitive.clip_rect.min.x,primitive.clip_rect.min.y,primitive.clip_rect.max.x,primitive.clip_rect.max.y],"vertices":b64(&vertices),"indices":b64(&indices),"count":mesh.indices.len()}));
            }
        }
        let mut commands = Vec::new();
        for command in out.platform_output.commands {
            match command {
                egui::OutputCommand::CopyText(text) => commands.push(json!({"type":"copy","text":text})),
                egui::OutputCommand::OpenUrl(url) => commands.push(json!({"type":"url","url":url.url})),
                egui::OutputCommand::CopyImage(image) => {
                    if let Ok(bytes) = crate::snapshot::png_bytes(&image) {
                        commands.push(json!({"type":"copyImage","data":b64(&bytes)}));
                    }
                }
            }
        }
        for url in LINKS.get_or_init(Default::default).lock().unwrap().drain(..) {
            commands.push(json!({"type":"url","url":url}));
        }
        commands.extend(COMMANDS.get_or_init(Default::default).lock().unwrap().drain(..));
        let mut close = false;
        for viewport in out.viewport_output.values() {
            for command in &viewport.commands {
                match command {
                    egui::ViewportCommand::Screenshot(_) => commands.push(json!({"type":"screenshot"})),
                    egui::ViewportCommand::Close => {
                        commands.push(json!({"type":"restart"}));
                        close = true;
                    }
                    _ => {}
                }
            }
        }
        for f in &app.alerts.log {
            let read = app.alerts.is_read(f.id);
            let changed = event_versions.get(&f.id).is_none_or(|(results, was_read, completed)| {
                results != &f.results || *was_read != read || *completed != f.completed
            });
            if changed {
                event_versions.insert(f.id, (f.results.clone(), read, f.completed));
                let mut value = json!({"id":f.id,"alertId":f.alert_id,"name":f.name,"symbol":f.symbol,"tf":f.tf,"time":f.time,"message":f.message,"read":read,"completed":f.completed,"status":f.status(),"receipts":f.results.iter().map(|r|json!({"channel":crate::i18n::tr(&r.channel).to_string(),"status":r.status,"reason":r.reason.as_ref().map(|s|crate::i18n::trm(s).to_string())})).collect::<Vec<_>>() });
                let encoded = serde_json::to_vec(&value).unwrap_or_default();
                value["version"] = json!(opentern_core::transfer::script_hash(&encoded));
                pending_events.insert(f.id, value);
            }
        }
        let live: std::collections::HashSet<_> = app.alerts.log.iter().map(|f| f.id).collect();
        event_versions.retain(|id, _| live.contains(id));
        pending_events.retain(|id, _| live.contains(id));
        let native_events: Vec<_> = pending_events.values().cloned().collect();
        let result = json!({"width":width,"height":height,"meshes":meshes,"textures":textures,"free":out.textures_delta.free.iter().map(|id|format!("{id:?}")).collect::<Vec<_>>(),"cursor":format!("{:?}",out.platform_output.cursor_icon),"commands":commands,"activeAlerts":if crate::daemon::background_on(&app.store){app.alerts.list.iter().filter(|(a,_)|a.active).count()}else{0},"nativeAlerts":app.alerts.list.iter().take(1000).map(|(a,_)|json!({"id":a.id,"name":a.name,"symbol":a.symbol,"tf":a.tf,"enabled":a.active})).collect::<Vec<_>>(),"nativeEvents":native_events});
        let mut result = result;
        result["chartContext"] = json!({"symbol":app.chart.symbol.id,"tf":app.chart.tf.label(),"bars":app.chart.bars.len(),"close":app.chart.bars.last().map(|b|b.close),"time":app.chart.bars.last().map(|b|b.time)});
        result["language"] = json!(crate::i18n::current().code());
        if let Some(applied) = sync_applied {
            result["syncApplied"] = json!(applied);
        }
        if q["syncExport"].as_bool() == Some(true) {
            result["syncSnapshot"] = json!(app.cloud_snapshot()?);
        }
        result["surface"] = app.browser_surface();
        result["rail"] = json!(
            RAIL_TARGETS
                .get_or_init(Default::default)
                .lock()
                .unwrap()
                .values()
                .collect::<Vec<_>>()
        );
        out.textures_delta.clear();
        serde_json::to_writer(&mut output, &result).map_err(|e| e.to_string())?;
        output.write_all(b"\n").map_err(|e| e.to_string())?;
        output.flush().map_err(|e| e.to_string())?;
        if close {
            break;
        }
    }
    eframe::App::on_exit(&mut app, None);
    Ok(())
}
