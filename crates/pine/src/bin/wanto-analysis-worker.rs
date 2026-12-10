//! Bounded JSON job adapter for the browser. No filesystem, network or user store.
use opentern_core::{Bar, Timeframe};
use opentern_pine::{Env, compile};
use opentern_series::study::{InputKind, Inputs, Instance, Meta, Output, Value as InputValue};
use serde_json::{Value, json};
use std::io::{self, Read};

fn metadata(m: &Meta, inputs: &Inputs) -> Value {
    json!({"id":m.id,"name":m.name,"short":m.short,"placement":format!("{:?}",m.placement),
      "inputs":m.inputs.iter().map(|i|json!({"id":i.id,"title":i.title,"default":i.default,
        "kind":match &i.kind{InputKind::Int{..}=>"int",InputKind::Float{..}=>"float",InputKind::Bool=>"bool",InputKind::Color=>"color",_=>"text"},
        "options":match &i.kind{InputKind::Choice(v)=>json!(v),_=>Value::Null}})).collect::<Vec<_>>(),
      "plots":m.plots.iter().enumerate().map(|(i,p)|json!({"title":p.title,"style":p.style,"offset":m.offset(i,inputs),"width":p.width,"base":p.base,"visible":p.visible,
        "colors":p.colors.iter().map(|(_,c)|c.0).collect::<Vec<_>>(),"shape":p.shape.as_ref().map(|s|json!({"kind":s.kind,"location":s.location,"text":s.text,"size":s.size}))})).collect::<Vec<_>>(),
      "hlines":m.hlines.iter().map(|h|json!({"title":h.title,"value":h.value,"color":h.color.0,"style":h.style,"visible":h.visible})).collect::<Vec<_>>()})
}
fn output(out: &Output) -> Value {
    json!({"plots":out.plots,"colors":out.colors,"raw":out.raw,"fills":out.fills,"fillRaw":out.fill_raw,"background":out.bg,"barColors":out.bar})
}
fn inputs(m: &Meta, q: &Value) -> Inputs {
    let mut result = m.default_inputs();
    if let Some(values) = q.as_object() {
        for (id, v) in values {
            if let Some(spec) = m.input(id) {
                let v = match &spec.default {
                    InputValue::Int(_) => v.as_i64().map(InputValue::Int),
                    InputValue::Float(_) => v.as_f64().map(InputValue::Float),
                    InputValue::Bool(_) => v.as_bool().map(InputValue::Bool),
                    InputValue::Text(_) => v.as_str().map(|s| InputValue::Text(s.into())),
                };
                if let Some(v) = v {
                    result.set(id, v);
                }
            }
        }
    }
    result.normalized(m)
}
fn run(q: Value) -> Result<Value, String> {
    if q["method"] == "catalog" {
        return Ok(
            json!({"studies":opentern_series::builtins::all().iter().map(|m|metadata(m,&m.default_inputs())).collect::<Vec<_>>()}),
        );
    }
    let bars: Vec<Bar> = serde_json::from_value(q["bars"].clone()).map_err(|_| "Invalid bars")?;
    if bars.is_empty()
        || bars.len() > 5000
        || bars.windows(2).any(|w| w[0].time >= w[1].time)
        || bars.iter().any(|b| {
            [b.open, b.high, b.low, b.close, b.volume]
                .iter()
                .any(|v| !v.is_finite())
                || b.high < b.low
        })
    {
        return Err("Invalid bounded chronological history".into());
    }
    let tf: Timeframe = serde_json::from_value(q["timeframe"].clone()).map_err(|_| "Invalid timeframe")?;
    let mut env = Env::default();
    if let Some(s) = q["symbol"]["id"].as_str() {
        env.tickerid = s.into();
    }
    if let Some(s) = q["symbol"]["timezone"].as_str() {
        env.timezone = s.into();
    }
    if let Some(s) = q["symbol"]["currency"].as_str() {
        env.currency = s.into();
    }
    if let Some(s) = q["symbol"]["description"].as_str() {
        env.description = s.into();
    }
    if let Some(s) = q["kind"].as_str() {
        env.kind = s.into();
    }
    if let Some(v) = q["symbol"]["tick_size"].as_f64() {
        env.mintick = v;
    }
    if let Some(libraries) = q["libraries"].as_array() {
        for item in libraries.iter().take(20) {
            if let Some(source) = item["source"].as_str().filter(|s| s.len() <= 262144)
                && let Some(title) = opentern_pine::library_title(source)
            {
                env.libraries.push((title, source.into()));
            }
        }
    }
    if let Some(feeds) = q["feeds"].as_array() {
        if feeds.len() > 16 {
            return Err("Too many external feeds".into());
        }
        for f in feeds {
            let rows: Vec<Bar> = serde_json::from_value(f["bars"].clone()).map_err(|_| "Invalid external feed")?;
            if rows.len() > 5000 {
                return Err("External feed too long".into());
            }
            let tf: Timeframe =
                serde_json::from_value(f["timeframe"].clone()).map_err(|_| "Invalid external timeframe")?;
            env.feeds.write().unwrap().insert(
                opentern_pine::feed_key(f["symbol"].as_str().ok_or("Invalid external symbol")?, tf),
                std::sync::Arc::new(rows),
            );
        }
    }
    if let Some(id) = q["builtin"].as_str() {
        let m = opentern_series::builtins::all()
            .iter()
            .find(|m| m.id == id)
            .ok_or("Unknown built-in")?;
        let inputs = inputs(m, &q["inputs"]);
        let mut instance = Instance::new(m, &inputs);
        let tz = jiff::tz::TimeZone::get(&env.timezone).unwrap_or(jiff::tz::TimeZone::UTC);
        instance.recompute(&bars, &opentern_series::study::sessions(&bars, tf, &tz), tf);
        return Ok(
            json!({"meta":metadata(m,&inputs),"output":output(&instance.out),"drawings":instance.drawings,"alerts":[],"logs":[]}),
        );
    }
    let source = q["source"]
        .as_str()
        .filter(|s| s.len() <= 262144)
        .ok_or("Script source too large")?;
    let script = compile(source, "browser.pine", env).map_err(|e| e.to_string())?;
    let script = if q["properties"].is_object() {
        script.with_props(&q["properties"])
    } else {
        script
    };
    let inputs = inputs(script.meta(), &q["inputs"]);
    let mut study = script.study(&inputs);
    let out = study.run(&bars, tf);
    if let Some(e) = study.error() {
        return Err(e.to_string());
    }
    let report=study.broker().map(|b|json!({"metrics":opentern_engine::Report::new(b,&bars),"trades":b.trades,"fills":b.fills,"equity":b.equity,"position":b.position,"properties":b.props}));
    Ok(
        json!({"meta":metadata(script.meta(),&inputs),"output":output(&out),"drawings":study.drawings(),"alerts":study.alerts().iter().map(|a|json!({"bar":a.bar,"time":a.time,"message":a.message,"title":a.title,"freq":a.freq})).collect::<Vec<_>>(),"logs":study.logs(),"report":report,
      "wanted":study.wanted().iter().map(|(s,t)|json!({"symbol":s,"timeframe":t})).collect::<Vec<_>>() ,"conditions":script.alert_conditions()}),
    )
}
fn main() {
    let mut input = String::new();
    let result = io::stdin()
        .take(12 * 1024 * 1024)
        .read_to_string(&mut input)
        .map_err(|_| "Invalid input".to_string())
        .and_then(|_| serde_json::from_str(&input).map_err(|_| "Invalid JSON".to_string()))
        .and_then(run);
    println!(
        "{}",
        match result {
            Ok(value) => json!({"ok":true,"data":value}),
            Err(error) => json!({"ok":false,"error":error}),
        }
    );
}
