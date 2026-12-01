use crate::db::{data_dir, home};
use chrono::{DateTime, Local};
use rusqlite::{params, Connection};
use serde_json::Value;
use std::collections::HashMap;
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};

pub(crate) fn scan_inbox(c: &Connection) {
    let dir = data_dir().join("inbox");
    fs::create_dir_all(&dir).ok();
    let Ok(rd) = fs::read_dir(&dir) else { return };
    let tx = rusqlite::Transaction::new_unchecked(c, rusqlite::TransactionBehavior::Immediate)
        .expect("begin transaction");
    for f in rd.flatten() {
        let path = f.path();
        if path.extension().is_none_or(|e| e != "jsonl") {
            continue;
        }
        let name = path
            .file_name()
            .map(|s| s.to_string_lossy().to_string())
            .unwrap_or_default();
        let Ok(txt) = fs::read_to_string(&path) else {
            continue;
        };
        for (n, line) in txt.lines().enumerate() {
            let Ok(d) = serde_json::from_str::<Value>(line) else {
                continue;
            };
            let g = |k: &str| d.get(k).and_then(serde_json::Value::as_i64).unwrap_or(0);
            let ts = d
                .get("ts")
                .and_then(|v| {
                    v.as_i64().or_else(|| {
                        v.as_str()
                            .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                            .map(|t| t.timestamp())
                    })
                })
                .unwrap_or_else(|| {
                    f.metadata()
                        .ok()
                        .and_then(|m| m.modified().ok())
                        .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                        .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX))
                });
            let project = d
                .get("project")
                .and_then(|v| v.as_str())
                .unwrap_or("unassigned");
            let model = d.get("model").and_then(|v| v.as_str()).unwrap_or("?");
            let kind = if d
                .get("local")
                .and_then(serde_json::Value::as_bool)
                .unwrap_or(false)
            {
                "local"
            } else {
                "api"
            };
            tx.execute(
                "INSERT OR REPLACE INTO calls VALUES(?,?,?,?,?,?,?,?,?,?,?,?,?)",
                params![
                    format!("inbox:{name}:{n}"),
                    ts,
                    "log",
                    project,
                    model,
                    g("in"),
                    g("out"),
                    g("cache_read"),
                    g("cache_write"),
                    0,
                    "",
                    kind,
                    d.get("cost").and_then(serde_json::Value::as_f64)
                ],
            )
            .expect("write to database");
        }
    }
    tx.commit().expect("commit transaction");
}

pub(crate) fn log_cmd(a: &[String]) {
    use std::io::Write;
    let arg = |k: &str| {
        a.iter()
            .position(|x| x == k)
            .and_then(|i| a.get(i + 1))
            .cloned()
    };
    let (Some(project), Some(model)) = (arg("--project"), arg("--model")) else {
        eprintln!(
            "usage: aimon log --project NAME --model MODEL --in N --out N [--cost USD] [--local]"
        );
        return;
    };
    let num = |k: &str| arg(k).and_then(|v| v.parse::<i64>().ok()).unwrap_or(0);
    let mut line = serde_json::json!({"ts": Local::now().timestamp(), "project": project, "model": model, "in": num("--in"), "out": num("--out"), "cache_read": num("--cache-read"), "cache_write": num("--cache-write")});
    if let Some(c) = arg("--cost").and_then(|v| v.parse::<f64>().ok()) {
        line["cost"] = c.into();
    }
    if a.iter().any(|x| x == "--local") {
        line["local"] = true.into();
    }
    let dir = data_dir().join("inbox");
    fs::create_dir_all(&dir).ok();
    let path = dir.join("manual.jsonl");
    let written = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
        .and_then(|mut f| writeln!(f, "{line}"));
    if let Err(e) = written {
        eprintln!("cannot write {}: {e}", path.display());
        std::process::exit(1);
    }
    eprintln!("logged to {}", dir.join("manual.jsonl").display());
}

pub(crate) fn project_for(cwd: &str, aliases: &HashMap<String, String>) -> String {
    for (k, name) in aliases {
        let base = match k.strip_prefix("~/") {
            Some(r) => home().join(r),
            None if k.starts_with('/') => PathBuf::from(k),
            None => continue,
        };
        if !cwd.is_empty() && Path::new(cwd).starts_with(&base) {
            return name.clone();
        }
    }
    repo_name(cwd)
}

pub(crate) fn repo_name(cwd: &str) -> String {
    let last = |p: &Path| {
        p.file_name()
            .map_or_else(|| "?".into(), |s| s.to_string_lossy().to_string())
    };
    if cwd.is_empty() {
        return "?".into();
    }
    if let Some(root) = Path::new(cwd).ancestors().find(|a| a.join(".git").exists()) {
        return last(root);
    }
    let holds_repos = |dir: &Path| {
        fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .any(|e| e.path().join(".git").exists())
    };
    let home = home();
    if Path::new(cwd).is_dir() {
        if let Some(ws) = Path::new(cwd)
            .ancestors()
            .take_while(|a| *a != home && a.starts_with(&home))
            .find(|a| holds_repos(a))
        {
            return format!("{} (workspace)", last(ws));
        }
    }
    last(Path::new(cwd))
}

pub(crate) fn scan(c: &mut Connection) -> (usize, usize) {
    let aliases = load_aliases();
    let root = home().join(".claude/projects");
    let mut files = vec![];
    if let Ok(dirs) = fs::read_dir(&root) {
        for d in dirs.flatten() {
            if let Ok(fs_) = fs::read_dir(d.path()) {
                for f in fs_.flatten() {
                    if f.path().extension().is_some_and(|e| e == "jsonl") {
                        files.push(f.path());
                    }
                }
            }
        }
    }
    let tx = c
        .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
        .expect("begin transaction");
    let (mut nfiles, mut ncalls) = (0, 0);
    for p in files {
        let key = p.to_string_lossy().to_string();
        let len = fs::metadata(&p).map_or(0, |m| m.len());
        let off: u64 = tx
            .query_row("SELECT off FROM files WHERE path=?", [&key], |r| {
                r.get::<_, i64>(0)
            })
            .map_or(0, |v| u64::try_from(v).unwrap_or(0));
        if len <= off {
            continue;
        }
        let Ok(mut f) = File::open(&p) else { continue };
        if f.seek(SeekFrom::Start(off)).is_err() {
            continue;
        }
        nfiles += 1;
        let mut rd = BufReader::new(f);
        let mut pos = off;
        let mut line = String::new();
        loop {
            line.clear();
            let n = rd.read_line(&mut line).unwrap_or(0);
            if n == 0 {
                break;
            }
            if !line.ends_with('\n') {
                break;
            }
            pos += n as u64;
            if (line.contains("\"tool_use\"") || line.contains("\"is_error\":true"))
                && !line.contains("api-request-blob")
            {
                note_tools(&tx, &line);
            }
            if !line.contains("\"usage\"") {
                continue;
            }
            let Ok(d) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let Some(m) = d.get("message") else { continue };
            let Some(u) = m.get("usage") else { continue };
            let Some(id) = m.get("id").and_then(|v| v.as_str()) else {
                continue;
            };
            let model = m.get("model").and_then(|v| v.as_str()).unwrap_or("?");
            if model == "<synthetic>" {
                continue;
            }
            let g = |v: &Value, k: &str| v.get(k).and_then(serde_json::Value::as_i64).unwrap_or(0);
            let (w5, w1) = match u.get("cache_creation") {
                Some(cc) if cc.is_object() => (
                    g(cc, "ephemeral_5m_input_tokens"),
                    g(cc, "ephemeral_1h_input_tokens"),
                ),
                _ => (g(u, "cache_creation_input_tokens"), 0),
            };
            let ts = d
                .get("timestamp")
                .and_then(|v| v.as_str())
                .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
                .map_or(0, |t| t.timestamp());
            let cwd = d.get("cwd").and_then(|v| v.as_str()).unwrap_or("");
            let project = project_for(cwd, &aliases);
            let sess = d.get("sessionId").and_then(|v| v.as_str()).unwrap_or("");
            let kind = if model.starts_with("claude-") {
                "claude_sub"
            } else {
                "ollama_sub"
            };
            tx.execute("INSERT INTO calls VALUES(?,?,?,?,?,?,?,?,?,?,?,?,NULL)
                ON CONFLICT(id) DO UPDATE SET project=excluded.project,inp=excluded.inp,out=excluded.out,cread=excluded.cread,cw5=excluded.cw5,cw1=excluded.cw1
                WHERE excluded.out>=calls.out",
                params![id, ts, "claude-code", project, model, g(u,"input_tokens"), g(u,"output_tokens"), g(u,"cache_read_input_tokens"), w5, w1, sess, kind]).expect("write to database");
            ncalls += 1;
        }
        tx.execute(
            "INSERT OR REPLACE INTO files VALUES(?,?)",
            params![key, i64::try_from(pos).unwrap_or(i64::MAX)],
        )
        .expect("write to database");
    }
    tx.commit().expect("commit transaction");
    (nfiles, ncalls)
}

pub(crate) fn load_aliases() -> HashMap<String, String> {
    let mut m: HashMap<String, String> = HashMap::new();
    if let Some(v) = fs::read_to_string(data_dir().join("aliases.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
    {
        if let Some(o) = v.as_object() {
            for (k, x) in o {
                if let Some(x) = x.as_str() {
                    m.insert(k.clone(), x.to_string());
                }
            }
        }
    }
    m
}

pub(crate) fn note_tools(tx: &rusqlite::Transaction<'_>, line: &str) {
    let Ok(d) = serde_json::from_str::<Value>(line) else {
        return;
    };
    let Some(items) = d.pointer("/message/content").and_then(|v| v.as_array()) else {
        return;
    };
    let ts = d
        .get("timestamp")
        .and_then(|v| v.as_str())
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map_or(0, |t| t.timestamp());
    let cwd = d.get("cwd").and_then(|v| v.as_str()).unwrap_or("");
    let project = repo_name(cwd);
    let sess = d.get("sessionId").and_then(|v| v.as_str()).unwrap_or("");
    for b in items {
        match b.get("type").and_then(|v| v.as_str()) {
            Some("tool_use") if d.get("type").and_then(|v| v.as_str()) == Some("assistant") => {
                let (Some(id), Some(name)) = (
                    b.get("id").and_then(|v| v.as_str()),
                    b.get("name").and_then(|v| v.as_str()),
                ) else {
                    continue;
                };
                let tool = match name.strip_prefix("mcp__") {
                    Some(r) => r.replacen("__", ":", 1),
                    None => name.to_string(),
                };
                let arg = b.get("input").map(tool_arg).unwrap_or_default();
                tx.execute("INSERT INTO tools(id, ts, sess, project, tool, arg) VALUES(?,?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET arg=excluded.arg, project=excluded.project", params![id, ts, sess, project, tool, arg]).expect("write to database");
            }
            Some("tool_result")
                if b.get("is_error").and_then(serde_json::Value::as_bool) == Some(true) =>
            {
                if let Some(id) = b.get("tool_use_id").and_then(|v| v.as_str()) {
                    let text = match b.get("content") {
                        Some(Value::String(t)) => t.clone(),
                        Some(Value::Array(a)) => a
                            .iter()
                            .filter_map(|x| x.get("text").and_then(|t| t.as_str()))
                            .collect::<Vec<_>>()
                            .join(" "),
                        _ => String::new(),
                    };
                    let mut ls = text.lines().map(str::trim).filter(|l| !l.is_empty());
                    let first = ls.next().unwrap_or("");
                    let joined = if first.starts_with("Exit code") {
                        match ls.next() {
                            Some(n) => format!("{first}: {n}"),
                            None => first.to_string(),
                        }
                    } else {
                        first.to_string()
                    };
                    let msg: String = joined.chars().take(160).collect();
                    tx.execute("UPDATE tools SET err=1, msg=? WHERE id=?", params![msg, id])
                        .expect("write to database");
                }
            }
            _ => {}
        }
    }
}

pub(crate) fn tool_arg(input: &Value) -> String {
    let pick = [
        "command",
        "file_path",
        "path",
        "query",
        "url",
        "pattern",
        "prompt",
        "description",
    ]
    .iter()
    .find_map(|k| input.get(*k).and_then(|v| v.as_str()))
    .or_else(|| {
        input
            .as_object()
            .and_then(|o| o.values().find_map(|v| v.as_str()))
    });
    pick.unwrap_or("")
        .lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("")
        .chars()
        .take(140)
        .collect()
}

pub(crate) fn fail_kind(msg: &str) -> &'static str {
    let m = msg.to_lowercase();
    if m.starts_with("exit code") {
        "exit"
    } else if m.contains("classifier")
        || m.contains("denied")
        || m.contains("rejected")
        || m.contains("doesn't want")
        || m.contains("permission")
    {
        "blocked"
    } else {
        "error"
    }
}
