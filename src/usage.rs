use crate::db::{data_dir, home, open_db};
use crate::repos::all_repos;
use crate::shell::{out_of, par_map};
use crate::spend::day_start;
use chrono::{DateTime, Local, NaiveDate, TimeZone};
use rusqlite::{params, Connection};
use serde_json::Value;
use std::collections::HashMap;
use std::fs::{self};
use std::path::{Path, PathBuf};

pub(crate) const USE_GAP: i64 = 600;

pub(crate) fn use_cmd(a: &[String]) {
    let Some(key) = a.get(2).filter(|k| !k.starts_with("--")) else {
        eprintln!("usage: aimon use <app path|repo folder|thread> [--via app|web|cli]");
        return;
    };
    let via = a
        .iter()
        .position(|x| x == "--via")
        .and_then(|i| a.get(i + 1))
        .map_or("cli", |s| s.as_str());
    let c = open_db();
    let now = Local::now().timestamp();
    let recent: i64 = c
        .query_row(
            "SELECT COUNT(*) FROM uses WHERE key=? AND ts>?",
            params![key, now - USE_GAP],
            |r| r.get(0),
        )
        .unwrap_or(0);
    if recent == 0 {
        c.execute("INSERT INTO uses VALUES(?,?,?)", params![now, key, via])
            .ok();
    }
}

pub(crate) fn time_cmd(a: &[String]) {
    let (Some(key), Some(secs)) = (
        a.get(2),
        a.get(3)
            .and_then(|x| x.parse::<i64>().ok())
            .filter(|n| (1..=600).contains(n)),
    ) else {
        eprintln!("usage: aimon time <app path|repo folder|thread> <seconds>");
        return;
    };
    let day = Local::now().date_naive().to_string();
    open_db()
        .execute(
            "INSERT INTO spent VALUES(?,?,?) ON CONFLICT(day, key) DO UPDATE SET secs = secs + excluded.secs",
            params![day, key, secs],
        )
        .ok();
}

fn walk_apps(dir: &Path, depth: usize, out: &mut Vec<PathBuf>) {
    if depth == 0 {
        return;
    }
    let Ok(rd) = fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let p = e.path();
        if !p.is_dir() {
            continue;
        }
        let name = e.file_name();
        let name = name.to_string_lossy();
        if name == ".build"
            || name == "node_modules"
            || name == "target"
            || name == ".git"
            || name == ".venv"
        {
            continue;
        }
        if p.extension().is_some_and(|x| x == "app") {
            out.push(p);
        } else {
            walk_apps(&p, depth - 1, out);
        }
    }
}

pub(crate) fn app_bundles(repos: &[(String, PathBuf, String)]) -> Vec<PathBuf> {
    let mut out = vec![];
    for d in [PathBuf::from("/Applications"), home().join("Applications")] {
        if let Ok(rd) = fs::read_dir(d) {
            out.extend(
                rd.flatten()
                    .map(|e| e.path())
                    .filter(|p| p.extension().is_some_and(|x| x == "app")),
            );
        }
    }
    for (_, r, _) in repos {
        walk_apps(r, 3, &mut out);
    }
    out
}

pub(crate) fn repo_of_app(
    app: &Path,
    repos: &[(String, PathBuf, String)],
    ws: &Path,
    apps: &Value,
) -> Option<usize> {
    if let Some(i) = repos.iter().position(|r| app.starts_with(&r.1)) {
        return Some(i);
    }
    let file = app.file_name()?.to_string_lossy().to_string();
    if let Some(rel) = apps[file.as_str()].as_str() {
        return repos.iter().position(|r| r.1 == ws.join(rel));
    }
    let stem = file.trim_end_matches(".app").to_lowercase();
    repos.iter().position(|r| {
        r.1.file_name()
            .is_some_and(|n| n.to_string_lossy().to_lowercase() == stem)
    })
}

pub(crate) fn usage_report() {
    let c = open_db();
    println!("{}", usage_value(&c));
}

pub(crate) fn usage_value(c: &Connection) -> Value {
    let (ws, repos) = all_repos();
    let Some(ws) = ws else {
        return serde_json::json!({"since": null, "rows": [], "untracked": []});
    };
    let repos: Vec<_> = repos.into_iter().filter(|r| r.2 != "dropped").collect();
    let cfg = fs::read_to_string(data_dir().join("config.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .unwrap_or(Value::Null);
    let mut apps: HashMap<usize, Vec<String>> = HashMap::new();
    for b in app_bundles(&repos) {
        if let Some(i) = repo_of_app(&b, &repos, &ws, &cfg["apps"]) {
            apps.entry(i)
                .or_default()
                .push(b.to_string_lossy().to_string());
        }
    }
    let now = Local::now().timestamp();
    let since: Option<i64> = c
        .query_row("SELECT MIN(ts) FROM uses", [], |r| r.get(0))
        .ok()
        .flatten();
    let rows_of = |keys: &[String]| -> Vec<i64> {
        let mut v = vec![];
        for k in keys {
            if let Ok(mut q) = c.prepare("SELECT ts FROM uses WHERE key=?") {
                v.extend(
                    q.query_map([k], |r| r.get::<_, i64>(0))
                        .map_or_default(|r| r.flatten().collect::<Vec<_>>()),
                );
            }
        }
        v
    };
    let days_in = |ts: &[i64], n: i64| -> usize {
        let from = day_start(n - 1);
        let mut d: Vec<NaiveDate> = ts
            .iter()
            .filter(|t| **t >= from)
            .filter_map(|t| Local.timestamp_opt(*t, 0).single())
            .map(|t| t.date_naive())
            .collect();
        d.sort();
        d.dedup();
        d.len()
    };
    let app_lists: Vec<Vec<String>> = (0..repos.len())
        .map(|i| apps.remove(&i).unwrap_or_default())
        .collect();
    let probes = par_map(
        &repos.iter().zip(&app_lists).collect::<Vec<_>>(),
        |((_, path, _), app_list)| {
            let seen = app_list
                .iter()
                .filter_map(|a| {
                    DateTime::parse_from_str(
                        out_of("mdls", &["-raw", "-name", "kMDItemLastUsedDate", a]).trim(),
                        "%Y-%m-%d %H:%M:%S %z",
                    )
                    .ok()
                })
                .map(|d| d.timestamp())
                .max();
            let commits = |days: i64| {
                out_of(
                    "git",
                    &[
                        "-C",
                        &path.to_string_lossy(),
                        "rev-list",
                        "--count",
                        &format!("--since={days}.days"),
                        "HEAD",
                    ],
                )
                .trim()
                .parse::<i64>()
                .unwrap_or(0)
            };
            (seen, commits(7), commits(28))
        },
    );
    let mut rows = vec![];
    let mut untracked = vec![];
    for ((name, path, state), (app_list, (seen, c7, c28))) in
        repos.iter().zip(app_lists.into_iter().zip(probes))
    {
        let rel = path
            .strip_prefix(&ws)
            .map_or_default(|p| p.to_string_lossy().to_string());
        let mut keys = app_list.clone();
        keys.push(rel.clone());
        keys.push(name.clone());
        let mut ts = rows_of(&keys);
        let web = cfg["web"]
            .as_array()
            .is_some_and(|w| w.iter().any(|x| x.as_str() == Some(rel.as_str())));
        if app_list.is_empty() && ts.is_empty() && !web {
            untracked.push(name.clone());
            continue;
        }
        let last = ts.iter().copied().max().into_iter().chain(seen).max();
        ts.extend(seen);
        let idle = last.map(|l| (now - l) / 86400);
        let tracked_days = since.map_or(0, |s| (now - s) / 86400);
        let status = match idle {
            Some(d) if d <= 7 => "used",
            Some(d) if d <= 14 => "quiet",
            None if tracked_days < 14 => "new",
            _ if c28 > 0 => "built_unused",
            _ => "idle",
        };
        let mut per_day: std::collections::BTreeMap<NaiveDate, (usize, i64)> =
            std::collections::BTreeMap::new();
        let since370 = day_start(370);
        for d in ts
            .iter()
            .filter(|t| **t >= since370)
            .filter_map(|t| Local.timestamp_opt(*t, 0).single())
            .map(|t| t.date_naive())
        {
            per_day.entry(d).or_default().0 += 1;
        }
        for k in &keys {
            if let Ok(mut q) = c.prepare("SELECT day, secs FROM spent WHERE key=?") {
                for (d, n) in q
                    .query_map([k], |r| Ok((r.get::<_, String>(0)?, r.get::<_, i64>(1)?)))
                    .map_or_default(|r| r.flatten().collect::<Vec<_>>())
                {
                    if let Ok(d) = d.parse::<NaiveDate>() {
                        per_day.entry(d).or_default().1 += n;
                    }
                }
            }
        }
        let today = Local::now().date_naive();
        let sum_back = |from: i64, to: i64| -> (usize, i64) {
            per_day
                .iter()
                .filter(|(d, _)| {
                    let back = (today - **d).num_days();
                    back >= from && back < to
                })
                .fold((0, 0), |a, (_, v)| (a.0 + v.0, a.1 + v.1))
        };
        let wk: Vec<(usize, i64)> = (0..12).rev().map(|k| sum_back(7 * k, 7 * k + 7)).collect();
        let weeks: Vec<usize> = wk.iter().map(|w| w.0).collect();
        let week_secs: Vec<i64> = wk.iter().map(|w| w.1).collect();
        let (uses7, secs7) = sum_back(0, 7);
        let (uses28, secs28) = sum_back(0, 28);
        rows.push(serde_json::json!({"name": name, "path": path.to_string_lossy(), "state": state, "apps": app_list,
            "days7": days_in(&ts, 7), "days28": days_in(&ts, 28), "uses7": uses7, "uses28": uses28, "secs7": secs7, "secs28": secs28, "last": last, "commits7": c7, "commits28": c28, "status": status,
            "weeks": weeks, "days": per_day.keys().map(std::string::ToString::to_string).collect::<Vec<_>>(),
            "counts": per_day.values().map(|v| v.0).collect::<Vec<_>>(),
            "day_secs": per_day.values().map(|v| v.1).collect::<Vec<_>>(), "week_secs": week_secs}));
    }
    let rank = |s: &str| match s {
        "built_unused" => 0,
        "used" => 1,
        "quiet" => 2,
        "new" => 3,
        _ => 4,
    };
    rows.sort_by_key(|r| {
        (
            rank(r["status"].as_str().unwrap_or("")),
            -r["uses28"].as_i64().unwrap_or(0),
        )
    });
    serde_json::json!({"since": since, "rows": rows, "untracked": untracked})
}
