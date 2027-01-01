use crate::db::{data_dir, home};
use crate::mask::mask;
use chrono::{DateTime, Local};
use rusqlite::{params, Connection, OpenFlags};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::time::Duration;

const FULL_CHARS: usize = 4000;
const ARG_CHARS: usize = 140;
pub(crate) const COMMAND_TOOLS: [&str; 2] = ["Bash", "run_command"];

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
            .map_or_default(|s| s.to_string_lossy().to_string());
        let key = path.to_string_lossy().to_string();
        let meta = f.metadata().ok();
        let len = meta.as_ref().map_or(0, fs::Metadata::len);
        let mut off: u64 = tx
            .query_row("SELECT off FROM files WHERE path=?", [&key], |r| {
                r.get::<_, i64>(0)
            })
            .map_or(0, |v| u64::try_from(v).unwrap_or(0));
        if len == off {
            continue;
        }
        if len < off {
            tx.execute(
                "DELETE FROM calls WHERE id LIKE ?",
                [format!("inbox:{name}:%")],
            )
            .expect("write to database");
            off = 0;
        }
        let Ok(mut file) = File::open(&path) else {
            continue;
        };
        if file.seek(SeekFrom::Start(off)).is_err() {
            continue;
        }
        let fallback_ts = meta
            .as_ref()
            .and_then(|m| m.modified().ok())
            .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
            .map_or(0, |d| i64::try_from(d.as_secs()).unwrap_or(i64::MAX));
        let mut rd = BufReader::new(file);
        let mut pos = off;
        let mut line = String::new();
        let mut n: usize = 0;
        loop {
            line.clear();
            let read_n = rd.read_line(&mut line).unwrap_or(0);
            if read_n == 0 {
                break;
            }
            if !line.ends_with('\n') && serde_json::from_str::<Value>(&line).is_err() {
                break;
            }
            let line_off = pos;
            pos += read_n as u64;
            let row_id = if off == 0 {
                format!("inbox:{name}:{n}")
            } else {
                format!("inbox:{name}:b{line_off}")
            };
            n += 1;
            let Ok(d) = serde_json::from_str::<Value>(&line) else {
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
                .unwrap_or(fallback_ts);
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
                    row_id,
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
        tx.execute(
            "INSERT OR REPLACE INTO files VALUES(?,?)",
            params![key, i64::try_from(pos).unwrap_or(i64::MAX)],
        )
        .expect("write to database");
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

pub(crate) fn jsonl_under(dir: &Path) -> Vec<PathBuf> {
    let mut found = vec![];
    let mut seen = HashSet::new();
    let mut folders = vec![dir.to_path_buf()];
    while let Some(folder) = folders.pop() {
        let is_new = fs::canonicalize(&folder).is_ok_and(|real| seen.insert(real));
        if !is_new {
            continue;
        }
        for entry in fs::read_dir(&folder).into_iter().flatten().flatten() {
            let path = entry.path();
            if path.is_dir() {
                folders.push(path);
            } else if path.extension().is_some_and(|e| e == "jsonl") {
                found.push(path);
            }
        }
    }
    found
}

fn read_up_to(c: &Connection, key: &str) -> u64 {
    c.query_row("SELECT off FROM files WHERE path=?", [key], |r| {
        r.get::<_, i64>(0)
    })
    .map_or(0, |v| u64::try_from(v).unwrap_or(0))
}

pub(crate) fn scan(c: &mut Connection) -> (usize, usize) {
    let aliases = load_aliases();
    let files = jsonl_under(&home().join(".claude/projects"));
    let (mut nfiles, mut ncalls) = (0, 0);
    let mut project_cache: HashMap<String, String> = HashMap::new();
    for p in files {
        let key = p.to_string_lossy().to_string();
        let len = fs::metadata(&p).map_or(0, |m| m.len());
        if len <= read_up_to(c, &key) {
            continue;
        }
        let tx = c
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .expect("begin transaction");
        let off = read_up_to(&tx, &key);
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
            let has_tools = (line.contains("\"tool_use\"") || line.contains("\"tool_result\""))
                && !line.contains("api-request-blob");
            let may_be_prompt = line.contains("\"type\":\"user\"");
            let has_usage = line.contains("\"usage\"");
            if !has_tools && !has_usage && !may_be_prompt {
                continue;
            }
            let Ok(d) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let cwd = d.get("cwd").and_then(|v| v.as_str()).unwrap_or("");
            let project = project_cache
                .entry(cwd.to_string())
                .or_insert_with(|| project_for(cwd, &aliases))
                .clone();
            if may_be_prompt {
                note_prompt(&tx, &d, &project);
            }
            if has_tools {
                note_tools_value(&tx, &d, &project);
            }
            if !has_usage {
                continue;
            }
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
            let sess = d.get("sessionId").and_then(|v| v.as_str()).unwrap_or("");
            let kind = if model.starts_with("claude-") {
                "claude_sub"
            } else {
                "other_sub"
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
        tx.commit().expect("commit transaction");
    }
    let (af, ac) = scan_antigravity(c, &aliases);
    nfiles += af;
    ncalls += ac;
    crate::conns::prune(c, Local::now().timestamp());
    (nfiles, ncalls)
}

pub(crate) fn agy_app_dirs() -> Vec<PathBuf> {
    let g = home().join(".gemini");
    ["antigravity-cli", "antigravity"]
        .into_iter()
        .map(|d| g.join(d))
        .filter(|p| p.is_dir())
        .collect()
}

pub(crate) fn agy_transcripts() -> Vec<(String, PathBuf, PathBuf)> {
    let mut out = vec![];
    for app_dir in agy_app_dirs() {
        let Ok(dirs) = fs::read_dir(app_dir.join("brain")) else {
            continue;
        };
        for d in dirs.flatten() {
            let p = d.path().join(".system_generated/logs/transcript.jsonl");
            if p.is_file() {
                let sess = d.file_name().to_string_lossy().to_string();
                out.push((sess, app_dir.clone(), p));
            }
        }
    }
    out
}

fn file_uri_to_path(uri: &str) -> Option<String> {
    let raw = match uri.strip_prefix("file://") {
        Some(rest) => rest,
        None if uri.starts_with('/') => uri,
        None => return None,
    };
    let bytes = raw.as_bytes();
    let mut decoded = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Some(hex) = std::str::from_utf8(&bytes[i + 1..i + 3])
                .ok()
                .and_then(|s| u8::from_str_radix(s, 16).ok())
            {
                decoded.push(hex);
                i += 3;
                continue;
            }
        }
        decoded.push(bytes[i]);
        i += 1;
    }
    let path = String::from_utf8(decoded).ok()?;
    (!path.is_empty()).then_some(path)
}

fn parse_workspace_uris(raw: &str) -> Option<String> {
    if let Ok(Value::Array(items)) = serde_json::from_str::<Value>(raw) {
        for item in items {
            if let Some(p) = item.as_str().and_then(file_uri_to_path) {
                return Some(p);
            }
        }
    }
    file_uri_to_path(raw)
}

fn load_agy_workspaces(app_dir: &Path) -> HashMap<String, String> {
    let mut map: HashMap<String, String> = HashMap::new();
    if let Ok(f) = File::open(app_dir.join("history.jsonl")) {
        for line in BufReader::new(f).lines().map_while(Result::ok) {
            let Ok(d) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if let (Some(id), Some(ws)) = (
                d.get("conversationId").and_then(Value::as_str),
                d.get("workspace").and_then(Value::as_str),
            ) {
                if !id.is_empty() && !ws.is_empty() {
                    map.insert(id.to_string(), ws.to_string());
                }
            }
        }
    }
    let db_path = app_dir.join("conversation_summaries.db");
    let Ok(conn) = Connection::open_with_flags(
        &db_path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    ) else {
        return map;
    };
    conn.busy_timeout(Duration::from_millis(500)).ok();
    let Ok(mut st) = conn.prepare(
        "SELECT conversation_id, workspace_uris, parent_conversation_id FROM conversation_summaries",
    ) else {
        return map;
    };
    let mut parents: HashMap<String, String> = HashMap::new();
    if let Ok(rows) = st.query_map([], |r| {
        Ok((
            r.get::<_, String>(0)?,
            r.get::<_, String>(1)?,
            r.get::<_, String>(2)?,
        ))
    }) {
        for (id, uris, parent) in rows.flatten() {
            if let Some(path) = parse_workspace_uris(&uris) {
                map.insert(id.clone(), path);
            }
            if !parent.is_empty() {
                parents.insert(id, parent);
            }
        }
    }
    for id in parents.keys() {
        if map.contains_key(id) {
            continue;
        }
        let mut cur = id.as_str();
        for _ in 0..8 {
            let Some(next) = parents.get(cur) else {
                break;
            };
            if let Some(ws) = map.get(next).cloned() {
                map.insert(id.clone(), ws);
                break;
            }
            cur = next.as_str();
        }
    }
    map
}

fn agy_tool_text(input: &Value) -> String {
    let pick = [
        "CommandLine",
        "Path",
        "TargetFile",
        "AbsolutePath",
        "Query",
        "query",
        "Url",
        "url",
        "SearchPath",
        "Pattern",
        "Prompt",
        "toolSummary",
        "command",
        "file_path",
        "path",
        "pattern",
        "prompt",
        "description",
    ]
    .iter()
    .find_map(|k| input.get(*k).and_then(Value::as_str))
    .or_else(|| {
        input
            .as_object()
            .and_then(|o| o.values().find_map(Value::as_str))
    });
    let raw = pick.unwrap_or("");
    serde_json::from_str::<String>(raw).unwrap_or_else(|_| raw.to_string())
}

fn agy_error_detail(content: &str) -> String {
    if let Some((_, out)) = content.split_once("Command output:") {
        if let Some(line) = out.lines().map(str::trim).find(|l| !l.is_empty()) {
            return line.to_string();
        }
    }
    content
        .lines()
        .map(str::trim)
        .find(|l| {
            !l.is_empty()
                && !l.starts_with("Created At:")
                && !l.starts_with("Completed At:")
                && !l.starts_with("Command exited with code")
                && !l.starts_with("There were sandbox errors")
        })
        .unwrap_or("")
        .to_string()
}

fn agy_fail_msg(exit_code: Option<i64>, status: &str, content: &str) -> Option<String> {
    if let Some(code) = exit_code.filter(|&c| c != 0) {
        let detail = agy_error_detail(content);
        let joined = if detail.is_empty() {
            format!("Exit code {code}")
        } else {
            format!("Exit code {code}: {detail}")
        };
        return Some(joined.chars().take(160).collect());
    }
    if matches!(
        status,
        "ERROR" | "FAILED" | "DENIED" | "REJECTED" | "CANCELLED" | "CANCELED"
    ) {
        let detail = agy_error_detail(content);
        let label = status.to_lowercase();
        let joined = if detail.is_empty() {
            label
        } else {
            format!("{label}: {detail}")
        };
        return Some(joined.chars().take(160).collect());
    }
    None
}

fn scan_antigravity_line(
    tx: &rusqlite::Transaction<'_>,
    sess: &str,
    project: &str,
    line: &str,
) -> usize {
    let Ok(d) = serde_json::from_str::<Value>(line) else {
        return 0;
    };
    let Some(step_index) = d.get("step_index").and_then(Value::as_i64) else {
        return 0;
    };
    let ts = d
        .get("created_at")
        .and_then(Value::as_str)
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map_or(0, |t| t.timestamp());
    match d.get("type").and_then(Value::as_str) {
        Some("PLANNER_RESPONSE") => {
            if let Some(tcs) = d.get("tool_calls").and_then(Value::as_array) {
                for (idx, tc) in tcs.iter().enumerate() {
                    let Some(name) = tc.get("name").and_then(Value::as_str) else {
                        continue;
                    };
                    let tool = match name.strip_prefix("mcp__") {
                        Some(r) => r.replacen("__", ":", 1),
                        None => name.to_string(),
                    };
                    let text = mask(&tc.get("args").map_or_default(agy_tool_text));
                    let arg = first_line(&text);
                    let full = full_text(&tool, &text);
                    let tool_id = format!(
                        "agy:{sess}:{}",
                        step_index + 1 + i64::try_from(idx).unwrap_or(0)
                    );
                    tx.execute(
                        "INSERT INTO tools(id, ts, sess, project, tool, arg, full) VALUES(?,?,?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET arg=excluded.arg, project=excluded.project, full=excluded.full",
                        params![tool_id, ts, sess, project, tool, arg, full],
                    )
                    .expect("write to database");
                }
            }
            let Some(model) = d
                .get("model")
                .and_then(Value::as_str)
                .filter(|m| !m.is_empty())
            else {
                return 0;
            };
            let g = |k: &str| d.get(k).and_then(Value::as_i64).unwrap_or(0);
            let (inp, out, cread, cw5) = (
                g("input_tokens"),
                g("output_tokens"),
                g("cache_read_tokens"),
                g("cache_write_tokens"),
            );
            if inp + out + cread + cw5 == 0 {
                return 0;
            }
            let id = format!("agy:{sess}:{step_index}");
            tx.execute(
                "INSERT INTO calls VALUES(?,?,?,?,?,?,?,?,?,?,?,?,NULL)
                 ON CONFLICT(id) DO UPDATE SET project=excluded.project,inp=excluded.inp,out=excluded.out,cread=excluded.cread,cw5=excluded.cw5,cw1=excluded.cw1
                 WHERE excluded.out>=calls.out",
                params![
                    id,
                    ts,
                    "antigravity",
                    project,
                    model,
                    inp,
                    out,
                    cread,
                    cw5,
                    0,
                    sess,
                    "antigravity_sub"
                ],
            )
            .expect("write to database");
            1
        }
        Some("GENERIC") => {
            let exit_code = d.get("exit_code").and_then(Value::as_i64);
            let status = d.get("status").and_then(Value::as_str).unwrap_or("");
            let content = d.get("content").and_then(Value::as_str).unwrap_or("");
            let tool_id = format!("agy:{sess}:{step_index}");
            if status != "RUNNING" {
                tx.execute("UPDATE tools SET done=? WHERE id=?", params![ts, tool_id])
                    .expect("write to database");
            }
            if let Some(msg) = agy_fail_msg(exit_code, status, &mask(content)) {
                tx.execute(
                    "UPDATE tools SET err=1, msg=? WHERE id=?",
                    params![msg, tool_id],
                )
                .expect("write to database");
            }
            0
        }
        _ => 0,
    }
}

fn scan_antigravity(c: &mut Connection, aliases: &HashMap<String, String>) -> (usize, usize) {
    let mut ws_cache: HashMap<PathBuf, HashMap<String, String>> = HashMap::new();
    let (mut nfiles, mut ncalls) = (0, 0);
    for (sess, app_dir, p) in agy_transcripts() {
        let key = p.to_string_lossy().to_string();
        let len = fs::metadata(&p).map_or(0, |m| m.len());
        if len <= read_up_to(c, &key) {
            continue;
        }
        let tx = c
            .transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)
            .expect("begin transaction");
        let off = read_up_to(&tx, &key);
        if len <= off {
            continue;
        }
        let Ok(mut f) = File::open(&p) else { continue };
        if f.seek(SeekFrom::Start(off)).is_err() {
            continue;
        }
        let workspaces = ws_cache
            .entry(app_dir.clone())
            .or_insert_with(|| load_agy_workspaces(&app_dir));
        let cwd = workspaces.get(&sess).map_or("", String::as_str);
        let project = project_for(cwd, aliases);
        nfiles += 1;
        let mut rd = BufReader::new(f);
        let mut pos = off;
        let mut line = String::new();
        loop {
            line.clear();
            let n = rd.read_line(&mut line).unwrap_or(0);
            if n == 0 || !line.ends_with('\n') {
                break;
            }
            pos += n as u64;
            ncalls += scan_antigravity_line(&tx, &sess, &project, &line);
        }
        tx.execute(
            "INSERT OR REPLACE INTO files VALUES(?,?)",
            params![key, i64::try_from(pos).unwrap_or(i64::MAX)],
        )
        .expect("write to database");
        tx.commit().expect("commit transaction");
    }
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

fn note_prompt(tx: &rusqlite::Transaction<'_>, d: &Value, project: &str) {
    if !crate::pace::is_prompt(d) || d["isSidechain"] == true || d["isMeta"] == true {
        return;
    }
    let content = &d["message"]["content"];
    let text = match content {
        Value::String(t) => t.clone(),
        Value::Array(parts) => parts
            .iter()
            .filter_map(|p| p["text"].as_str())
            .collect::<Vec<_>>()
            .join("\n"),
        _ => return,
    };
    let text = text.trim();
    if text.is_empty()
        || [
            "<",
            "[SYSTEM NOTIFICATION",
            "This session is being continued",
            "[Request interrupted by user",
        ]
        .iter()
        .any(|start| text.starts_with(start))
    {
        return;
    }
    tx.execute(
        "INSERT OR IGNORE INTO prompts VALUES(?, ?, ?, ?, ?)",
        params![
            d["uuid"].as_str().unwrap_or(""),
            stamp(d),
            d["sessionId"].as_str().unwrap_or(""),
            project,
            mask(text).chars().take(FULL_CHARS).collect::<String>()
        ],
    )
    .expect("write to database");
}

fn stamp(d: &Value) -> i64 {
    d["timestamp"]
        .as_str()
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map_or(0, |t| t.timestamp())
}

fn note_tools_value(tx: &rusqlite::Transaction<'_>, d: &Value, project: &str) {
    let Some(items) = d.pointer("/message/content").and_then(|v| v.as_array()) else {
        return;
    };
    let ts = d
        .get("timestamp")
        .and_then(|v| v.as_str())
        .and_then(|s| DateTime::parse_from_rfc3339(s).ok())
        .map_or(0, |t| t.timestamp());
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
                let text = mask(b.get("input").map_or("", tool_input));
                let arg = first_line(&text);
                let full = full_text(&tool, &text);
                tx.execute("INSERT INTO tools(id, ts, sess, project, tool, arg, full) VALUES(?,?,?,?,?,?,?) ON CONFLICT(id) DO UPDATE SET arg=excluded.arg, project=excluded.project, full=excluded.full", params![id, ts, sess, project, tool, arg, full]).expect("write to database");
            }
            Some("tool_result") => {
                if let Some(id) = b.get("tool_use_id").and_then(|v| v.as_str()) {
                    tx.execute("UPDATE tools SET done=? WHERE id=?", params![ts, id])
                        .expect("write to database");
                    if b["is_error"] != true {
                        continue;
                    }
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
                    let msg: String = mask(&joined).chars().take(160).collect();
                    tx.execute("UPDATE tools SET err=1, msg=? WHERE id=?", params![msg, id])
                        .expect("write to database");
                }
            }
            _ => {}
        }
    }
}

fn full_text(tool: &str, text: &str) -> Option<String> {
    (COMMAND_TOOLS.contains(&tool) || tool == "WebFetch")
        .then(|| text.chars().take(FULL_CHARS).collect())
}

fn tool_input(input: &Value) -> &str {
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
}

fn first_line(text: &str) -> String {
    text.lines()
        .map(str::trim)
        .find(|l| !l.is_empty())
        .unwrap_or("")
        .chars()
        .take(ARG_CHARS)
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_file_uris() {
        let uri = format!(
            r#"["{}"]"#,
            ["file:", "", "", "Users", "alice", "My%20Repo"].join("/")
        );
        assert_eq!(
            parse_workspace_uris(&uri).as_deref(),
            Some("/Users/alice/My Repo")
        );
        assert_eq!(
            file_uri_to_path("/Users/alice/repo").as_deref(),
            Some("/Users/alice/repo")
        );
        assert_eq!(file_uri_to_path("https://example.com"), None);
    }

    #[test]
    fn unquotes_agy_tool_args() {
        let args = serde_json::json!({
            "CommandLine": "\"ls -la /Users/alice/coding\"",
            "WaitMsBeforeAsync": "5000"
        });
        assert_eq!(agy_tool_text(&args), "ls -la /Users/alice/coding");
    }

    #[test]
    fn classifies_agy_failures() {
        let exit = agy_fail_msg(
            Some(1),
            "DONE",
            "Created At: 2026-12-20\nCommand exited with code 1.\n\nCommand output:\nError: bad flag\n",
        );
        assert_eq!(exit.as_deref(), Some("Exit code 1: Error: bad flag"));
        assert_eq!(fail_kind(exit.as_deref().unwrap()), "exit");

        let denied = agy_fail_msg(None, "DENIED", "User rejected command");
        assert_eq!(denied.as_deref(), Some("denied: User rejected command"));
        assert_eq!(fail_kind(denied.as_deref().unwrap()), "blocked");

        assert_eq!(agy_fail_msg(Some(0), "DONE", "ok"), None);
    }

    #[test]
    fn scans_agy_calls_tools_and_errors() {
        let mut c = Connection::open_in_memory().unwrap();
        c.execute_batch(
            "CREATE TABLE calls(id TEXT PRIMARY KEY, ts INTEGER, source TEXT, project TEXT, model TEXT,
                inp INTEGER, out INTEGER, cread INTEGER, cw5 INTEGER, cw1 INTEGER, session TEXT,
                kind TEXT, cost_override REAL);
             CREATE TABLE tools(id TEXT PRIMARY KEY, ts INTEGER, sess TEXT, project TEXT, tool TEXT,
                err INTEGER DEFAULT 0, arg TEXT, msg TEXT, full TEXT, done INTEGER);",
        )
        .unwrap();
        let tx = c.transaction().unwrap();
        let planner = r#"{"step_index":1,"source":"MODEL","type":"PLANNER_RESPONSE","status":"DONE","created_at":"2026-12-19T23:31:24Z","model":"gemini-4-neon-high","input_tokens":13820,"cache_read_tokens":500,"output_tokens":270,"tool_calls":[{"name":"run_command","args":{"CommandLine":"\"ls -la\""}},{"name":"read_file","args":{"Path":"\"/tmp/a.txt\""}}]}"#;
        let fail_step = r#"{"step_index":2,"source":"MODEL","type":"GENERIC","status":"DONE","exit_code":1,"created_at":"2026-12-19T23:31:29Z","content":"Created At: x\nCommand exited with code 1.\n\nCommand output:\nPermission denied\n"}"#;
        let ok_step = r#"{"step_index":3,"source":"MODEL","type":"GENERIC","status":"DONE","created_at":"2026-12-19T23:31:29Z","content":"hello"}"#;

        assert_eq!(scan_antigravity_line(&tx, "s1", "aimon", planner), 1);
        assert_eq!(scan_antigravity_line(&tx, "s1", "aimon", fail_step), 0);
        assert_eq!(scan_antigravity_line(&tx, "s1", "aimon", ok_step), 0);
        tx.commit().unwrap();

        let (src, model, inp, out, cread, kind): (String, String, i64, i64, i64, String) = c
            .query_row(
                "SELECT source, model, inp, out, cread, kind FROM calls WHERE id='agy:s1:1'",
                [],
                |r| {
                    Ok((
                        r.get(0)?,
                        r.get(1)?,
                        r.get(2)?,
                        r.get(3)?,
                        r.get(4)?,
                        r.get(5)?,
                    ))
                },
            )
            .unwrap();
        assert_eq!(src, "antigravity");
        assert_eq!(model, "gemini-4-neon-high");
        assert_eq!((inp, out, cread), (13820, 270, 500));
        assert_eq!(kind, "antigravity_sub");

        let (tool, arg, err, msg): (String, String, i64, Option<String>) = c
            .query_row(
                "SELECT tool, arg, err, msg FROM tools WHERE id='agy:s1:2'",
                [],
                |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)),
            )
            .unwrap();
        assert_eq!(tool, "run_command");
        assert_eq!(arg, "ls -la");
        assert_eq!(err, 1);
        assert_eq!(msg.as_deref(), Some("Exit code 1: Permission denied"));

        let err2: i64 = c
            .query_row("SELECT err FROM tools WHERE id='agy:s1:3'", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(err2, 0);
    }
}
