use crate::db::{data_dir, home};
use crate::shell::{out_of, par_map};
use chrono::{DateTime, Local};
use rusqlite::Connection;
use serde_json::Value;
use std::collections::HashMap;
use std::fs::{self};
use std::path::{Path, PathBuf};

pub(crate) fn all_repos() -> (Option<PathBuf>, Vec<(String, PathBuf, String)>) {
    let dir = home().join("Library/Application Support/Backtrail");
    let Some(cfg) = fs::read_to_string(dir.join("config.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
    else {
        return own_workspace();
    };
    let Some(ws) = cfg["workspace"].as_str().map(PathBuf::from) else {
        return own_workspace();
    };
    let Ok(c) = Connection::open_with_flags(
        dir.join("backtrail.db"),
        rusqlite::OpenFlags::SQLITE_OPEN_READ_ONLY,
    ) else {
        return (Some(ws), vec![]);
    };
    let states: HashMap<String, String> = c
        .prepare("SELECT name, state FROM threads")
        .and_then(|mut q| {
            q.query_map([], |r| Ok((r.get(0)?, r.get(1)?)))
                .map(|r| r.flatten().collect())
        })
        .unwrap_or_default();
    let repos = cfg["repos"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            let t = r[1].as_str()?.to_string();
            let s = states.get(&t).cloned().unwrap_or_default();
            Some((t, ws.join(r[0].as_str()?), s))
        })
        .filter(|(_, p, _)| p.join(".git").exists())
        .collect();
    (Some(ws), repos)
}

pub(crate) fn own_workspace() -> (Option<PathBuf>, Vec<(String, PathBuf, String)>) {
    let Some(ws) = fs::read_to_string(data_dir().join("config.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v["workspace"].as_str().map(PathBuf::from))
    else {
        return (None, vec![]);
    };
    let repos = fs::read_dir(&ws)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.join(".git").exists())
        .map(|p| {
            let name = p
                .file_name()
                .map_or(String::new(), |n| n.to_string_lossy().to_string());
            let dir = p.to_string_lossy().to_string();
            let recent = !out_of(
                "git",
                &[
                    "-C",
                    &dir,
                    "log",
                    "-1",
                    "--since=28 days ago",
                    "--format=%h",
                ],
            )
            .trim()
            .is_empty();
            (
                name,
                p,
                if recent {
                    "moving".to_string()
                } else {
                    String::new()
                },
            )
        })
        .collect();
    (Some(ws), repos)
}

pub(crate) fn workspace_repos() -> (Option<PathBuf>, Vec<(String, PathBuf, String)>) {
    let (ws, mut repos) = all_repos();
    repos.retain(|r| r.2 != "dropped");
    let known: Vec<PathBuf> = repos.iter().map(|r| r.1.clone()).collect();
    if let Some(dir) = ws.as_ref().and_then(|w| fs::read_dir(w).ok()) {
        for p in dir.flatten().map(|e| e.path()) {
            if p.join(".git").exists() && !known.contains(&p) {
                let name = p
                    .file_name()
                    .map_or(String::new(), |n| n.to_string_lossy().to_string());
                repos.push((name, p, String::new()));
            }
        }
    }
    (ws, repos)
}

pub(crate) fn projects_report() {
    let (root, found) = workspace_repos();
    let Some(root) = root else {
        println!("{}", serde_json::json!({"root": null, "projects": []}));
        return;
    };
    let repos: Vec<PathBuf> = found.iter().map(|f| f.1.clone()).collect();
    let owner = |p: &str| {
        repos
            .iter()
            .position(|r| !p.is_empty() && Path::new(p).starts_with(r))
    };

    let mut agents: HashMap<usize, (i64, Vec<String>)> = HashMap::new();
    let listed = out_of("launchctl", &["list"]);
    let pids: HashMap<&str, &str> = listed
        .lines()
        .filter_map(|l| {
            let mut f = l.split('\t');
            let pid = f.next()?;
            f.next()?;
            Some((f.next()?, pid))
        })
        .collect();
    let procs = out_of("ps", &["-axo", "command="]);
    if let Ok(rd) = fs::read_dir(home().join("Library/LaunchAgents")) {
        let plists: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "plist"))
            .collect();
        let parsed = par_map(&plists, |p| {
            serde_json::from_str::<Value>(&out_of(
                "plutil",
                &["-convert", "json", "-o", "-", &p.to_string_lossy()],
            ))
        });
        for d in parsed {
            let Ok(d) = d else {
                continue;
            };
            let Some(label) = d["Label"].as_str() else {
                continue;
            };
            if d["KeepAlive"].is_null() || d["KeepAlive"] == false {
                continue;
            }
            let prog = d["ProgramArguments"][0]
                .as_str()
                .or(d["Program"].as_str())
                .unwrap_or("");
            let Some(i) =
                owner(d["WorkingDirectory"].as_str().unwrap_or("")).or_else(|| owner(prog))
            else {
                continue;
            };
            let a = agents.entry(i).or_default();
            let full_cmd = d["ProgramArguments"]
                .as_array()
                .map(|arr| {
                    arr.iter()
                        .filter_map(Value::as_str)
                        .collect::<Vec<_>>()
                        .join(" ")
                })
                .filter(|s| !s.is_empty())
                .unwrap_or_else(|| prog.to_string());
            let base = Path::new(prog)
                .file_name()
                .map_or_default(|n| n.to_string_lossy().to_lowercase());
            let generic_interp = matches!(base.as_str(), "sh" | "zsh" | "bash" | "env" | "node")
                || base.starts_with("python");
            let alive = pids.get(label).is_some_and(|p| *p != "-")
                || (!full_cmd.is_empty()
                    && if generic_interp {
                        procs.lines().any(|l| l.starts_with(&full_cmd))
                    } else {
                        procs.lines().any(|l| l.starts_with(prog))
                    });
            if alive {
                a.0 += 1;
            } else {
                a.1.push(label.to_string());
            }
        }
    }

    let mut by_pid: HashMap<String, Vec<i64>> = HashMap::new();
    let mut pid = String::new();
    for l in out_of("lsof", &["-nP", "-iTCP", "-sTCP:LISTEN", "-Fpn"]).lines() {
        if let Some(p) = l.strip_prefix('p') {
            pid = p.to_string();
        } else if let Some(port) = l
            .strip_prefix('n')
            .and_then(|n| n.rsplit(':').next())
            .and_then(|x| x.parse().ok())
        {
            by_pid.entry(pid.clone()).or_default().push(port);
        }
    }
    let mut ports: HashMap<usize, Vec<i64>> = HashMap::new();
    if !by_pid.is_empty() {
        let list = by_pid.keys().cloned().collect::<Vec<_>>().join(",");
        for l in out_of("lsof", &["-a", "-d", "cwd", "-Fpn", "-p", &list]).lines() {
            if let Some(p) = l.strip_prefix('p') {
                pid = p.to_string();
            } else if let Some(i) = l.strip_prefix('n').and_then(owner) {
                ports
                    .entry(i)
                    .or_default()
                    .extend(by_pid.get(&pid).cloned().unwrap_or_default());
            }
        }
    }

    let security: HashMap<String, Value> =
        fs::read_to_string(home().join("Library/Application Support/aimon/security.json"))
            .ok()
            .and_then(|t| serde_json::from_str::<Value>(&t).ok())
            .map_or_default(|v| {
                v["repos"]
                    .as_array()
                    .cloned()
                    .unwrap_or_default()
                    .into_iter()
                    .filter_map(|mut r| {
                        let path = r["path"].as_str()?.to_string();
                        r["checked"] = v["checked"].clone();
                        Some((path, r))
                    })
                    .collect()
            });

    let statuses = par_map(&repos, |r| {
        let dir = r.to_string_lossy();
        (
            out_of(
                "git",
                &[
                    "--no-optional-locks",
                    "-C",
                    &dir,
                    "status",
                    "--porcelain=v2",
                    "--branch",
                ],
            ),
            !out_of("git", &["-C", &dir, "remote"]).trim().is_empty(),
        )
    });
    let mut rows: Vec<Value> = repos.iter().zip(statuses).enumerate().map(|(i, (r, (status, remote)))| {
        let dir = r.to_string_lossy();
        let ahead = status.lines().find_map(|l| l.strip_prefix("# branch.ab +")).and_then(|x| x.split(' ').next()).and_then(|x| x.parse::<i64>().ok()).unwrap_or(0);
        let (running, down) = agents.remove(&i).unwrap_or_default();
        let mut p = ports.remove(&i).unwrap_or_default();
        p.sort_unstable(); p.dedup();
        serde_json::json!({
            "name": found[i].0, "state": found[i].2,
            "path": dir, "running": running, "down": down, "ports": p,
            "remote": remote,
            "upstream": status.contains("# branch.upstream "),
            "ahead": ahead,
            "changed": status.lines().filter(|l| !l.starts_with('#')).count(),
            "security": security.get(&*dir).map(|s| serde_json::json!({"secrets": s["secrets"], "advisories": s["advisories"], "items": s["items"], "checked": s["checked"]})),
        })
    }).collect();
    rows.sort_by_key(|r| {
        (
            r["down"].as_array().is_none_or(std::vec::Vec::is_empty),
            r["name"].as_str().unwrap_or("").to_lowercase(),
        )
    });
    println!(
        "{}",
        serde_json::json!({"root": root.to_string_lossy(), "projects": rows})
    );
}

pub(crate) fn security_report() {
    let path = home().join("Library/Application Support/aimon/security.json");
    let Some(v) = fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
    else {
        println!("No scan results. A scanner writes {}.", path.display());
        return;
    };
    let age = v["checked"]
        .as_str()
        .and_then(|c| DateTime::parse_from_rfc3339(c).ok())
        .map(|d| (Local::now().signed_duration_since(d)).num_days());
    println!(
        "Security scan: {}",
        match age {
            Some(0) => "today".to_string(),
            Some(d) => format!("{d} days ago"),
            None => "date unknown".into(),
        }
    );
    let repos = v["repos"].as_array().cloned().unwrap_or_default();
    let width = repos
        .iter()
        .filter_map(|r| r["path"].as_str())
        .map(|p| p.rsplit('/').next().unwrap_or(p).len())
        .max()
        .unwrap_or(0);
    for r in &repos {
        let name = r["path"]
            .as_str()
            .map_or("?", |p| p.rsplit('/').next().unwrap_or(p));
        let (s, d) = (
            r["secrets"].as_i64().unwrap_or(0),
            r["advisories"].as_i64().unwrap_or(0),
        );
        let state = if s > 0 {
            "SECRETS"
        } else if d > 0 {
            "advisories"
        } else {
            "clean"
        };
        println!("{name:<width$}  {state:<10}  secrets {s}  advisories {d}");
        for i in r["items"].as_array().into_iter().flatten() {
            println!(
                "{:width$}    {} {} {}: {}",
                "",
                i["package"].as_str().unwrap_or("?"),
                i["version"].as_str().unwrap_or("?"),
                i["id"].as_str().unwrap_or("?"),
                i["summary"].as_str().unwrap_or("")
            );
        }
    }
    let (s, d): (i64, i64) = repos.iter().fold((0, 0), |a, r| {
        (
            a.0 + r["secrets"].as_i64().unwrap_or(0),
            a.1 + r["advisories"].as_i64().unwrap_or(0),
        )
    });
    println!("{} repositories, {s} secrets, {d} advisories", repos.len());
}
