use crate::db::home;
use crate::spend::day_start;
use chrono::Local;
use rusqlite::{Connection, OpenFlags};
use serde_json::{json, Value};

fn per_second(tokens: i64, secs: f64) -> Option<f64> {
    (secs > 0.0).then(|| (tokens as f64 / secs * 10.0).round() / 10.0)
}

fn query(uri: &str, sql: &str, since: i64) -> rusqlite::Result<Vec<Value>> {
    let c = Connection::open_with_flags(
        uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )?;
    let mut st = c.prepare(sql)?;
    let rows = st.query_map([since], |r| {
        let prompt: i64 = r.get(2)?;
        let generated: i64 = r.get(3)?;
        let cached: i64 = r.get(4)?;
        Ok(json!({
            "name": r.get::<_, String>(0)?,
            "requests": r.get::<_, i64>(1)?,
            "tokens": prompt + generated,
            "prompt_tokens": prompt,
            "generated_tokens": generated,
            "cached_tokens": cached,
            "prompt_tps": per_second(prompt - cached, r.get(5)?),
            "generated_tps": per_second(generated, r.get(6)?),
            "busy_secs": r.get::<_, f64>(7)?.round(),
        }))
    })?;
    rows.collect()
}

fn grouped(path: &str, key: &str, since: i64) -> rusqlite::Result<Vec<Value>> {
    let sql = format!(
        "SELECT {key}, SUM(requests), SUM(prompt_tokens), SUM(completion_tokens), SUM(cached_tokens),
                SUM(prefill_seconds), SUM(generation_seconds), SUM(request_seconds)
         FROM model_usage_hourly WHERE timestamp_hour >= ? GROUP BY 1 ORDER BY 1"
    );
    query(&format!("file:{path}?mode=ro"), &sql, since)
        .or_else(|_| query(&format!("file:{path}?immutable=1"), &sql, since))
}

fn collect(path: &str, days: i64) -> rusqlite::Result<Value> {
    let last_day = Local::now().timestamp() - 24 * 3600;
    Ok(json!({
        "available": true,
        "source": "oMLX",
        "days": grouped(path, "date(timestamp_hour, 'unixepoch', 'localtime')", day_start(days - 1))?,
        "models": grouped(path, "model_id", day_start(days - 1))?,
        "hours": grouped(path, "strftime('%Y-%m-%d %H:00', timestamp_hour, 'unixepoch', 'localtime')", last_day)?,
    }))
}

pub(crate) fn report(days: i64) {
    let file = home().join(".omlx/usage.sqlite3");
    let out = if file.is_file() {
        collect(&file.to_string_lossy(), days.clamp(1, 366))
            .unwrap_or_else(|e| json!({"available": false, "reason": e.to_string()}))
    } else {
        json!({"available": false, "reason": "oMLX has not recorded any usage on this Mac"})
    };
    println!("{out}");
}

fn top_model(uri: &str, from: i64, to: i64) -> rusqlite::Result<String> {
    let c = Connection::open_with_flags(
        uri,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_URI,
    )?;
    c.query_row(
        "SELECT model_id FROM model_usage_hourly WHERE timestamp_hour > ? AND timestamp_hour < ?
         GROUP BY 1 ORDER BY SUM(request_seconds) DESC LIMIT 1",
        [from - 3600, to],
        |r| r.get(0),
    )
}

pub(crate) fn busiest_model(from: i64, to: i64) -> Option<String> {
    let file = home().join(".omlx/usage.sqlite3");
    let path = file.to_string_lossy();
    top_model(&format!("file:{path}?mode=ro"), from, to)
        .or_else(|_| top_model(&format!("file:{path}?immutable=1"), from, to))
        .ok()
}
