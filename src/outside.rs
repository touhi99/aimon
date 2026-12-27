//! Where traffic goes: destinations seen on open connections, and the ones programs report themselves.
use crate::db::data_dir;
use chrono::Local;
use rusqlite::{params, Connection};
use serde_json::{json, Value};
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Seek, SeekFrom};

const KEEP_DAYS: i64 = 60;
const KEEP_REPORTS_DAYS: i64 = 14;
const NO_ANSWER: &str = "no answer";

pub(crate) const TABLE: &str = "
    CREATE TABLE IF NOT EXISTS reach(
        day TEXT, who TEXT, host TEXT, folder TEXT, why TEXT, reported INTEGER,
        times INTEGER, waiting INTEGER, refused INTEGER, first_ts INTEGER, last_ts INTEGER, open_ts INTEGER,
        PRIMARY KEY(day, who, host, why, reported));";

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Outcome {
    Open,
    Waiting,
    Refused,
}

pub(crate) struct Contact<'a> {
    pub who: &'a str,
    pub host: &'a str,
    pub folder: &'a str,
    pub why: &'a str,
    pub reported: bool,
    pub outcome: Outcome,
    pub ts: i64,
}

pub(crate) fn save(c: &Connection, contact: &Contact<'_>) {
    let open_ts = if contact.outcome == Outcome::Open {
        contact.ts
    } else {
        0
    };
    c.execute(
        "INSERT INTO reach VALUES(date(?1, 'unixepoch', 'localtime'), ?2, ?3, ?4, ?5, ?6, 1, ?7, ?8, ?1, ?1, ?9)
         ON CONFLICT(day, who, host, why, reported) DO UPDATE SET
            times = times + 1, waiting = waiting + excluded.waiting, refused = refused + excluded.refused,
            last_ts = MAX(last_ts, excluded.last_ts), open_ts = MAX(open_ts, excluded.open_ts)",
        params![
            contact.ts,
            contact.who,
            contact.host,
            contact.folder,
            contact.why,
            contact.reported,
            contact.outcome == Outcome::Waiting,
            contact.outcome == Outcome::Refused,
            open_ts
        ],
    )
    .expect("write to database");
}

pub(crate) fn read_reports(c: &Connection) {
    let Ok(listed) = fs::read_dir(data_dir().join("outside")) else {
        return;
    };
    let tx = rusqlite::Transaction::new_unchecked(c, rusqlite::TransactionBehavior::Immediate)
        .expect("begin transaction");
    let today = Local::now().date_naive();
    let oldest = (today - chrono::Duration::days(KEEP_REPORTS_DAYS)).to_string();
    for path in listed.flatten().map(|f| f.path()) {
        if path.extension().is_none_or(|e| e != "jsonl") {
            continue;
        }
        let key = path.to_string_lossy().to_string();
        let day = path.file_stem().map(|s| s.to_string_lossy().to_string());
        if day.is_some_and(|d| d < oldest) {
            fs::remove_file(&path).ok();
            tx.execute("DELETE FROM files WHERE path=?", [&key]).ok();
            continue;
        }
        let from: i64 = tx
            .query_row("SELECT off FROM files WHERE path=?", [&key], |r| r.get(0))
            .unwrap_or(0);
        let Ok(mut file) = File::open(&path) else {
            continue;
        };
        let mut at = u64::try_from(from).unwrap_or(0);
        if file.seek(SeekFrom::Start(at)).is_err() {
            continue;
        }
        let mut reader = BufReader::new(file);
        let mut line = String::new();
        while reader.read_line(&mut line).unwrap_or(0) > 0 && line.ends_with('\n') {
            at += line.len() as u64;
            if let Ok(row) = serde_json::from_str::<Value>(&line) {
                save_report(&tx, &row);
            }
            line.clear();
        }
        tx.execute(
            "INSERT OR REPLACE INTO files VALUES(?,?)",
            params![key, i64::try_from(at).unwrap_or(i64::MAX)],
        )
        .expect("write to database");
    }
    let first_kept = (today - chrono::Duration::days(KEEP_DAYS)).to_string();
    tx.execute("DELETE FROM reach WHERE day < ?", [first_kept])
        .ok();
    tx.commit().expect("commit transaction");
}

fn save_report(c: &Connection, row: &Value) {
    let text = |k: &str| row[k].as_str().unwrap_or_default();
    let (Some(ts), who, host) = (row["ts"].as_i64(), text("project"), text("host")) else {
        return;
    };
    if who.is_empty() || host.is_empty() {
        return;
    }
    let outcome = if row["refused"].as_bool().unwrap_or(false) {
        Outcome::Refused
    } else if text("why") == NO_ANSWER {
        Outcome::Waiting
    } else {
        Outcome::Open
    };
    save(
        c,
        &Contact {
            who,
            host,
            folder: text("folder"),
            why: text("why"),
            reported: true,
            outcome,
            ts,
        },
    );
}

pub(crate) fn recent_hosts(c: &Connection, since: i64) -> HashMap<String, Vec<String>> {
    let mut st = c
        .prepare(
            "SELECT CASE WHEN reported AND folder <> '' THEN folder ELSE who END, host FROM reach
             WHERE last_ts >= ? AND open_ts > 0 GROUP BY 1, 2 ORDER BY reported DESC, SUM(times) DESC",
        )
        .expect("prepare query");
    let mut hosts: HashMap<String, Vec<String>> = HashMap::new();
    for (key, host) in st
        .query_map([since], |r| {
            Ok((r.get::<_, String>(0)?, r.get::<_, String>(1)?))
        })
        .expect("run query")
        .flatten()
    {
        hosts.entry(key).or_default().push(host);
    }
    hosts
}

pub(crate) fn report(c: &Connection, days: i64) {
    let from = (Local::now().date_naive() - chrono::Duration::days(days.max(1) - 1)).to_string();
    let mut st = c
        .prepare(
            "SELECT who, host, MAX(folder), why, reported, SUM(times), SUM(waiting), SUM(refused),
                    MIN(first_ts), MAX(last_ts), MAX(open_ts)
             FROM reach WHERE day >= ? GROUP BY who, host, why, reported ORDER BY MAX(last_ts) DESC",
        )
        .expect("prepare query");
    let rows: Vec<Value> = st
        .query_map([from], |r| {
            Ok(json!({
                "who": r.get::<_, String>(0)?, "host": r.get::<_, String>(1)?,
                "folder": r.get::<_, String>(2)?, "why": r.get::<_, String>(3)?,
                "reported": r.get::<_, bool>(4)?, "times": r.get::<_, i64>(5)?,
                "waiting": r.get::<_, i64>(6)?, "refused": r.get::<_, i64>(7)?,
                "first": r.get::<_, i64>(8)?, "last": r.get::<_, i64>(9)?, "open": r.get::<_, i64>(10)?,
            }))
        })
        .expect("run query")
        .map(|row| row.expect("decode query row"))
        .collect();
    println!("{}", json!({ "rows": rows }));
}
