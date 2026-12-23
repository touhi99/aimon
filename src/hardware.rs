use crate::local::busiest_model;
use chrono::Local;
use rusqlite::{params, Connection};
use serde_json::{json, Value};

const KEEP_MINUTES: i64 = 90 * 86400;
const KEEP_APPS: i64 = 8 * 86400;
const FAN_GAP: i64 = 3 * 60;
const HEAT_LEAD: i64 = 3 * 60;
const MAIN_CAUSE_SHARE: f64 = 0.5;

const READINGS: [&str; 14] = [
    "system_w",
    "gpu_w",
    "apps_w",
    "chip_c",
    "drive_c",
    "fan_rpm",
    "cpu_pct",
    "gpu_pct",
    "mem_used",
    "mem_compressed",
    "swap_used",
    "read_rate",
    "write_rate",
    "battery_pct",
];

struct FanRun {
    start: i64,
    stop: i64,
    peak_rpm: f64,
}

pub(crate) fn add(c: &mut Connection, minute: &str) -> Result<(), String> {
    let v: Value = serde_json::from_str(minute).map_err(|e| e.to_string())?;
    let ts = v["ts"].as_i64().ok_or("minute has no ts")?;
    let secs = v["secs"].as_f64().ok_or("minute has no secs")?;
    store(c, ts, secs, &v).map_err(|e| e.to_string())
}

fn store(c: &mut Connection, ts: i64, secs: f64, v: &Value) -> rusqlite::Result<()> {
    let tx = c.transaction()?;
    let slots = vec!["?"; READINGS.len() + 2].join(",");
    let mut row: Vec<rusqlite::types::Value> = vec![ts.into(), secs.into()];
    row.extend(READINGS.iter().map(|k| v[*k].as_f64().into()));
    tx.execute(
        &format!(
            "INSERT OR REPLACE INTO hw(ts, secs, {}) VALUES({slots})",
            READINGS.join(",")
        ),
        rusqlite::params_from_iter(row),
    )?;
    for a in v["apps"].as_array().into_iter().flatten() {
        tx.execute(
            "INSERT OR REPLACE INTO hwapp(ts, app, gpu_j, cpu_j, mem, written) VALUES(?,?,?,?,?,?)",
            params![
                ts,
                a["name"].as_str().unwrap_or("unknown"),
                a["gpu_j"].as_f64().unwrap_or(0.0),
                a["cpu_j"].as_f64().unwrap_or(0.0),
                a["mem"].as_f64().unwrap_or(0.0),
                a["written"].as_f64().unwrap_or(0.0)
            ],
        )?;
    }
    tx.execute("DELETE FROM hw WHERE ts < ?", [ts - KEEP_MINUTES])?;
    tx.execute("DELETE FROM hwapp WHERE ts < ?", [ts - KEEP_APPS])?;
    tx.commit()
}

fn points(c: &Connection, from: i64, to: i64, step: i64) -> rusqlite::Result<Vec<Value>> {
    let columns: Vec<String> = READINGS
        .iter()
        .map(|k| match *k {
            "fan_rpm" => "MAX(fan_rpm)".to_string(),
            _ => format!("SUM({k} * secs) / SUM(CASE WHEN {k} IS NOT NULL THEN secs END)"),
        })
        .collect();
    let sql = format!(
        "SELECT ts / {step} * {step}, {} FROM hw WHERE ts >= ? AND ts < ? GROUP BY 1 ORDER BY 1",
        columns.join(", ")
    );
    let mut st = c.prepare(&sql)?;
    let rows = st.query_map([from, to], |r| {
        let mut point = json!({"ts": r.get::<_, i64>(0)?});
        for (i, k) in READINGS.iter().enumerate() {
            point[*k] = json!(r.get::<_, Option<f64>>(i + 1)?);
        }
        Ok(point)
    })?;
    rows.collect()
}

fn apps(c: &Connection, from: i64, to: i64) -> rusqlite::Result<Vec<Value>> {
    let mut st = c.prepare(
        "SELECT app, SUM(gpu_j), SUM(cpu_j), MAX(mem), SUM(written) FROM hwapp
         WHERE ts >= ? AND ts < ? GROUP BY app ORDER BY SUM(gpu_j) + SUM(cpu_j) DESC, app",
    )?;
    let rows = st.query_map([from, to], |r| {
        Ok(json!({
            "name": r.get::<_, String>(0)?,
            "gpu_j": r.get::<_, f64>(1)?,
            "cpu_j": r.get::<_, f64>(2)?,
            "mem": r.get::<_, f64>(3)?,
            "written": r.get::<_, f64>(4)?,
        }))
    })?;
    rows.collect()
}

fn energy(c: &Connection, from: i64, to: i64) -> rusqlite::Result<Value> {
    c.query_row(
        "SELECT COALESCE(SUM(system_w * secs), 0), COALESCE(SUM(gpu_w * secs), 0), COALESCE(SUM(apps_w * secs), 0)
         FROM hw WHERE ts >= ? AND ts < ?",
        [from, to],
        |r| {
            Ok(json!({
                "system_j": r.get::<_, f64>(0)?,
                "gpu_j": r.get::<_, f64>(1)?,
                "apps_j": r.get::<_, f64>(2)?,
            }))
        },
    )
}

fn fan_runs(c: &Connection, from: i64) -> rusqlite::Result<Vec<FanRun>> {
    let mut st =
        c.prepare("SELECT ts, fan_rpm FROM hw WHERE ts >= ? AND fan_rpm > 0 ORDER BY ts")?;
    let rows = st.query_map([from], |r| Ok((r.get::<_, i64>(0)?, r.get::<_, f64>(1)?)))?;
    let mut runs: Vec<FanRun> = Vec::new();
    for row in rows {
        let (ts, rpm) = row?;
        match runs.last_mut() {
            Some(run) if ts - run.stop <= FAN_GAP => {
                run.stop = ts + 60;
                run.peak_rpm = run.peak_rpm.max(rpm);
            }
            _ => runs.push(FanRun {
                start: ts,
                stop: ts + 60,
                peak_rpm: rpm,
            }),
        }
    }
    Ok(runs)
}

fn describe(c: &Connection, run: &FanRun) -> rusqlite::Result<Value> {
    let from = run.start - HEAT_LEAD;
    let (joules, traced, secs): (f64, f64, f64) = c.query_row(
        "SELECT COALESCE(SUM(system_w * secs), 0), COALESCE(SUM((gpu_w + apps_w) * secs), 0), COALESCE(SUM(secs), 0)
         FROM hw WHERE ts >= ? AND ts < ?",
        [from, run.stop],
        |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
    )?;
    let ranked = apps(c, from, run.stop)?;
    let cause = ranked.first().and_then(|a| {
        let spent = a["gpu_j"].as_f64()? + a["cpu_j"].as_f64()?;
        (traced > 0.0 && spent / traced >= MAIN_CAUSE_SHARE).then(|| a["name"].as_str())?
    });
    Ok(json!({
        "start": run.start,
        "stop": run.stop,
        "peak_rpm": run.peak_rpm,
        "mean_w": if secs > 0.0 { joules / secs } else { 0.0 },
        "cause": cause,
        "model": cause.filter(|n| *n == "oMLX").and_then(|_| busiest_model(from, run.stop)),
    }))
}

fn report_value(c: &Connection, from: i64, to: i64) -> rusqlite::Result<Value> {
    let first: Option<i64> =
        c.query_row("SELECT MIN(ts) FROM hw WHERE ts >= ?", [from], |r| r.get(0))?;
    let step = match to - first.unwrap_or(from) {
        ..=7200 => 60,
        7201..=172_800 => 300,
        _ => 1800,
    };
    let fans: rusqlite::Result<Vec<Value>> = fan_runs(c, to - 7 * 86400)?
        .iter()
        .map(|run| describe(c, run))
        .collect();
    Ok(json!({
        "from": from,
        "to": to,
        "step": step,
        "energy": energy(c, from, to)?,
        "points": points(c, from, to, step)?,
        "apps": apps(c, from, to)?,
        "fans": fans?,
    }))
}

pub(crate) fn command(c: &mut Connection, a: &[String]) {
    let now = Local::now().timestamp();
    let number = |i: usize| a.get(i).and_then(|s| s.parse::<i64>().ok());
    let done = match (a.get(2).map(String::as_str), number(2), number(3)) {
        (Some("add"), _, _) => add(c, a.get(3).map_or("", String::as_str)),
        (_, Some(from), Some(to)) => print_report(c, from, to),
        (_, hours, _) => print_report(c, now - hours.unwrap_or(24).clamp(1, 24 * 90) * 3600, now),
    };
    if let Err(e) = done {
        eprintln!("hardware: {e}");
        std::process::exit(1);
    }
}

fn print_report(c: &Connection, from: i64, to: i64) -> Result<(), String> {
    println!("{}", report_value(c, from, to).map_err(|e| e.to_string())?);
    Ok(())
}
