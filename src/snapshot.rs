use crate::db::CallRow;
use crate::limits::{fetch_agy_limits, fetch_limits, fetch_ollama};
use crate::scan::load_aliases;
use crate::spend::{cost_of, day_start, load_prices};
use chrono::{Datelike, Local, TimeZone};
use rusqlite::Connection;
use serde_json::Value;
use std::collections::HashMap;

pub(crate) fn snapshot(c: &Connection) {
    println!("{}", snapshot_value(c));
}

pub(crate) fn snapshot_value(c: &Connection) -> Value {
    use serde_json::json;
    std::thread::scope(|s| {
        let h_limits = s.spawn(fetch_limits);
        let h_agy = s.spawn(fetch_agy_limits);
        let h_ollama = s.spawn(fetch_ollama);
        let prices = load_prices();
        let aliases = load_aliases();
        let now = Local::now().timestamp();
        let today0 = day_start(0);
        let week0 = day_start(6);
        let month0 = {
            let d = Local::now()
                .date_naive()
                .with_day(1)
                .expect("day 1 exists in every month");
            Local
                .from_local_datetime(&d.and_hms_opt(0, 0, 0).expect("midnight is a valid time"))
                .earliest()
                .expect("local midnight exists")
                .timestamp()
        };
        let fortnight0 = day_start(13);
        let since = fortnight0.min(month0);
        let mut st = c.prepare("SELECT ts, source, project, model, inp, out, cread, cw5, cw1, kind, cost_override FROM calls WHERE ts>=?").expect("prepare query");
        let rows: Vec<CallRow> = st
            .query_map([since], |r| {
                Ok((
                    r.get(0)?,
                    r.get(1)?,
                    r.get(2)?,
                    r.get(3)?,
                    r.get(4)?,
                    r.get(5)?,
                    r.get(6)?,
                    r.get(7)?,
                    r.get(8)?,
                    r.get(9)?,
                    r.get(10)?,
                ))
            })
            .expect("run query")
            .map(|row| row.expect("decode query row"))
            .collect();

        let mut hourly = vec![[0i64; 3]; 24];
        let mut daily_tokens = vec![0i64; 14];
        let mut api_daily = vec![0f64; 14];
        let (mut api_today, mut api_week, mut api_month) = (0f64, 0f64, 0f64);
        let mut api_by: HashMap<String, (f64, i64)> = HashMap::new();
        let mut proj: HashMap<String, (i64, f64)> = HashMap::new();
        let mut proj_daily: HashMap<String, Vec<i64>> = HashMap::new();
        let mut models: HashMap<String, (i64, String)> = HashMap::new();
        let (mut c_tok, mut o_tok, mut c_in, mut c_out, mut c_cr, mut c_cw) =
            (0i64, 0i64, 0i64, 0i64, 0i64, 0i64);
        let (mut a_tok, mut a_in, mut a_out, mut a_cr, mut a_cw) = (0i64, 0i64, 0i64, 0i64, 0i64);
        let (mut c_week, mut o_week, mut a_week) = (0i64, 0i64, 0i64);
        for (ts, source, pr, m, i, o, cr, w5, w1, kind, over) in &rows {
            let tok = i + o + cr + w5 + w1;
            let didx = if *ts >= today0 {
                13
            } else {
                13 - usize::try_from(((today0 - ts + 86399) / 86400).min(13)).unwrap_or(0)
            };
            let in_chart = *ts >= fortnight0;
            if in_chart {
                daily_tokens[didx] += tok;
            }
            let cost = over
                .or_else(|| cost_of(&prices, m, *i, *o, *cr, *w5, *w1))
                .unwrap_or(0.0);
            if kind == "api" {
                if in_chart {
                    api_daily[didx] += cost;
                }
                if *ts >= today0 {
                    api_today += cost;
                }
                if *ts >= week0 {
                    api_week += cost;
                }
                if *ts >= month0 {
                    api_month += cost;
                }
                if *ts >= month0 {
                    let e = api_by
                        .entry(if source == "log" {
                            pr.clone()
                        } else {
                            source.clone()
                        })
                        .or_insert((0.0, 0));
                    e.0 += cost;
                    e.1 += tok;
                }
            }
            let is_project_source =
                source == "claude-code" || source == "antigravity" || source == "log";
            if in_chart && is_project_source {
                proj_daily
                    .entry(aliases.get(pr).cloned().unwrap_or_else(|| pr.clone()))
                    .or_insert_with(|| vec![0; 14])[didx] += i + o;
            }
            if *ts >= week0 {
                if is_project_source {
                    let e = proj
                        .entry(aliases.get(pr).cloned().unwrap_or_else(|| pr.clone()))
                        .or_insert((0, 0.0));
                    e.0 += i + o;
                    if kind == "api" {
                        e.1 += cost;
                    }
                }
                models
                    .entry(format!("{m}|{kind}"))
                    .or_insert((0, kind.clone()))
                    .0 += tok;
                match kind.as_str() {
                    "claude_sub" => c_week += tok,
                    "ollama_sub" => o_week += tok,
                    "antigravity_sub" => a_week += tok,
                    _ => {}
                }
            }
            if now - ts < 86400 {
                let h = usize::try_from(23 - ((now - ts) / 3600).min(23)).unwrap_or(23);
                let k = match kind.as_str() {
                    "claude_sub" => 0,
                    "ollama_sub" => 1,
                    _ => 2,
                };
                hourly[h][k] += tok;
            }
            if *ts >= today0 && kind == "claude_sub" {
                c_tok += tok;
                c_in += i;
                c_out += o;
                c_cr += cr;
                c_cw += w5 + w1;
            }
            if *ts >= today0 && kind == "antigravity_sub" {
                a_tok += tok;
                a_in += i;
                a_out += o;
                a_cr += cr;
                a_cw += w5 + w1;
            }
            if *ts >= today0 && kind == "ollama_sub" {
                o_tok += tok;
            }
        }
        let mut pv: Vec<_> = proj.into_iter().collect();
        pv.sort_by(|a, b| b.1 .0.cmp(&a.1 .0).then_with(|| a.0.cmp(&b.0)));
        let mut mv: Vec<_> = models.into_iter().collect();
        mv.sort_by(|a, b| b.1 .0.cmp(&a.1 .0).then_with(|| a.0.cmp(&b.0)));
        let mut av: Vec<_> = api_by.into_iter().collect();
        av.sort_by(|a, b| b.1 .0.total_cmp(&a.1 .0).then_with(|| a.0.cmp(&b.0)));
        let denom = (c_cr + c_in + c_cw).max(1) as f64;
        let a_denom = (a_cr + a_in + a_cw).max(1) as f64;
        let all_denom = (c_cr + c_in + c_cw + a_cr + a_in + a_cw).max(1) as f64;
        let limits = h_limits.join().expect("claude limits thread");
        let agy_limits = h_agy.join().expect("agy limits thread");
        let ollama_limits = h_ollama.join().expect("ollama limits thread");
        json!({
            "generated": now,
            "limits": limits,
            "agy_limits": agy_limits,
            "ollama_limits": ollama_limits,
            "api": {"today": api_today, "week": api_week, "month": api_month,
                    "daily": api_daily, "by_app": av.iter().map(|(k,v)| json!({"name": k, "cost": v.0, "tokens": v.1})).collect::<Vec<_>>()},
            "claude": {"today_tokens": c_tok, "week_tokens": c_week, "output": c_out, "cache_read": c_cr, "cache_hit": c_cr as f64 / denom},
            "antigravity": {"today_tokens": a_tok, "week_tokens": a_week, "output": a_out, "cache_read": a_cr, "cache_hit": a_cr as f64 / a_denom},
            "cache_hit": (c_cr + a_cr) as f64 / all_denom,
            "ollama": {"today_tokens": o_tok, "week_tokens": o_week},
            "hourly": hourly.iter().map(|h| json!({"claude": h[0], "ollama": h[1], "other": h[2]})).collect::<Vec<_>>(),
            "daily_tokens": daily_tokens,
            "projects": pv.iter().map(|(k,v)| json!({"name": k, "tokens": v.0, "cost": v.1, "daily": proj_daily.get(k)})).collect::<Vec<_>>(),
            "models": mv.iter().map(|(k,v)| json!({"name": k.split('|').next().expect("split yields at least one part"), "tokens": v.0, "kind": v.1})).collect::<Vec<_>>(),
        })
    })
}
