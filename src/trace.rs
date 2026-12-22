use crate::scan::{fail_kind, load_aliases};
use crate::spend::day_start;
use chrono::Local;
use rusqlite::Connection;
use serde_json::Value;
use std::collections::HashMap;

pub(crate) fn sessions_in(
    c: &Connection,
    aliases: &HashMap<String, String>,
    from: i64,
    to: i64,
) -> Vec<Value> {
    use serde_json::json;
    let mut st = c.prepare("SELECT session, MIN(project), MIN(ts), MAX(ts), SUM(inp+out+cread+cw5+cw1), COUNT(*), MIN(source) FROM calls
        WHERE source IN ('claude-code', 'antigravity') AND session!='' AND ts>=? AND ts<? GROUP BY session ORDER BY MAX(ts) DESC LIMIT 150").expect("prepare query");
    let rows: Vec<(String, String, i64, i64, i64, i64, String)> = st
        .query_map([from, to], |r| {
            Ok((
                r.get(0)?,
                r.get(1)?,
                r.get(2)?,
                r.get(3)?,
                r.get(4)?,
                r.get(5)?,
                r.get(6)?,
            ))
        })
        .expect("run query")
        .map(|row| row.expect("decode query row"))
        .collect();
    let mut sessions = vec![];
    let mut st_model = c
        .prepare_cached(
            "SELECT model FROM calls WHERE session=? GROUP BY model ORDER BY SUM(out) DESC LIMIT 1",
        )
        .expect("prepare query");
    let mut st_counts = c
        .prepare_cached("SELECT COUNT(*), COALESCE(SUM(err),0) FROM tools WHERE sess=?")
        .expect("prepare query");
    let mut st_top = c
        .prepare_cached(
            "SELECT tool, COUNT(*), SUM(err) FROM tools WHERE sess=? GROUP BY tool ORDER BY COUNT(*) DESC LIMIT 12",
        )
        .expect("prepare query");
    let mut st_fails = c
        .prepare_cached(
            "SELECT tool, COALESCE(arg,''), COALESCE(msg,'') FROM tools WHERE sess=? AND err=1 ORDER BY ts DESC LIMIT 30",
        )
        .expect("prepare query");
    for (sess, proj, t0, t1, tok, calls, src) in rows {
        let model: String = st_model
            .query_row([&sess], |r| r.get(0))
            .unwrap_or_default();
        let (nt, ne): (i64, i64) = st_counts
            .query_row([&sess], |r| Ok((r.get(0)?, r.get(1)?)))
            .unwrap_or((0, 0));
        let top: Vec<Value> = st_top
            .query_map([&sess], |r| {
                Ok(json!({"name": r.get::<_,String>(0)?, "n": r.get::<_,i64>(1)?, "err": r.get::<_,i64>(2)?}))
            })
            .expect("run query")
            .map(|row| row.expect("decode query row"))
            .collect();
        let fails: Vec<Value> = st_fails
            .query_map([&sess], |r| {
                let m: String = r.get(2)?;
                Ok(json!({"tool": r.get::<_,String>(0)?, "arg": r.get::<_,String>(1)?, "kind": fail_kind(&m), "msg": m}))
            })
            .expect("run query")
            .map(|row| row.expect("decode query row"))
            .collect();
        sessions.push(json!({"id": sess, "source": src, "fails": fails, "project": aliases.get(&proj).cloned().unwrap_or(proj), "model": model, "start": t0, "end": t1,
            "tokens": tok, "calls": calls, "tools": nt, "errors": ne, "top": top}));
    }
    sessions
}

pub(crate) fn trace_report(c: &Connection) {
    println!("{}", trace_value(c));
}

pub(crate) fn trace_value(c: &Connection) -> Value {
    use serde_json::json;
    let aliases = load_aliases();
    let now = Local::now().timestamp();
    let sessions = sessions_in(c, &aliases, now - 7 * 86400, i64::MAX);
    let mut tt = c.prepare("SELECT tool, COUNT(*), SUM(err) FROM tools WHERE ts>=? GROUP BY tool ORDER BY COUNT(*) DESC LIMIT 20").expect("prepare query");
    let top24: Vec<Value> = tt.query_map([now - 86400], |r| Ok(json!({"name": r.get::<_,String>(0)?, "n": r.get::<_,i64>(1)?, "err": r.get::<_,i64>(2)?}))).expect("run query").map(|row| row.expect("decode query row")).collect();
    let (n24, e24): (i64, i64) = c
        .query_row(
            "SELECT COUNT(*), COALESCE(SUM(err),0) FROM tools WHERE ts>=?",
            [now - 86400],
            |r| Ok((r.get(0)?, r.get(1)?)),
        )
        .unwrap_or((0, 0));
    let mut fr = c.prepare("SELECT tool, COALESCE(arg,''), COALESCE(msg,''), ts, project FROM tools WHERE err=1 AND ts>=? ORDER BY ts DESC").expect("prepare query");
    let all: Vec<(String, String, String, i64, String)> = fr
        .query_map([now - 86400], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))
        })
        .expect("run query")
        .map(|row| row.expect("decode query row"))
        .collect();
    let mut kinds: HashMap<&str, i64> = HashMap::new();
    for f in &all {
        *kinds.entry(fail_kind(&f.2)).or_insert(0) += 1;
    }
    let mut fd = c
        .prepare("SELECT ts, err, COALESCE(msg,'') FROM tools WHERE ts>=?")
        .expect("prepare query");
    let mut daily = vec![(0i64, 0i64, 0i64, 0i64); 7];
    let day_starts: Vec<i64> = (0..7).map(|k| day_start(6 - k)).collect();
    let day0 = day_starts[0];
    for (ts, err, msg) in fd
        .query_map([day0], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, i64>(1)?,
                r.get::<_, String>(2)?,
            ))
        })
        .expect("run query")
        .flatten()
    {
        let Some(d) = (0..7).rev().find(|&k| ts >= day_starts[k]) else {
            continue;
        };
        let e = &mut daily[d];
        e.0 += 1;
        if err == 1 {
            match fail_kind(&msg) {
                "exit" => e.1 += 1,
                "blocked" => e.2 += 1,
                _ => e.3 += 1,
            }
        }
    }
    let fails_daily: Vec<Value> = daily
        .iter()
        .enumerate()
        .map(|(k, d)| json!({"day": day_starts[k], "calls": d.0, "exit": d.1, "blocked": d.2, "error": d.3}))
        .collect();
    let recent: Vec<Value> = all.iter().take(40).map(|f| json!({"tool": f.0, "arg": f.1, "msg": f.2, "kind": fail_kind(&f.2), "ts": f.3, "project": aliases.get(&f.4).cloned().unwrap_or(f.4.clone())})).collect();
    json!({"sessions": sessions, "tools_24h": n24, "errors_24h": e24, "top_24h": top24, "kinds_24h": kinds, "recent_fails": recent, "daily": fails_daily})
}
