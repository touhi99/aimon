//! What the Explorer page shows: who moved data where, a timeline, and one searchable list of events.
use crate::conns::{network, urls};
use crate::db::home;
use crate::mask::mask;
use crate::scan::{jsonl_under, load_aliases, COMMAND_TOOLS};
use chrono::Local;
use rusqlite::{params, Connection, Row};
use serde_json::{json, Value};
use std::cmp::Reverse;
use std::collections::{BTreeMap, HashMap};
use std::fs::File;
use std::io::{BufRead, BufReader, Read};

const BINS: i64 = 96;
const SHOWN: usize = 400;
const TITLE_CHARS: usize = 200;
const RESULT_CHARS: usize = 6000;
const RAW_TRAFFIC_SECS: i64 = 8 * 86400;
const RAW_BYTES: &str =
    "SELECT (ts - ?1) / ?3, SUM(din + dout) FROM net WHERE ts BETWEEN ?1 AND ?2 GROUP BY 1";
const DAILY_BYTES: &str = "SELECT (ts - ?1) / ?3, SUM(moved) FROM
    (SELECT CAST(strftime('%s', day, '+12 hours', 'utc') AS INTEGER) ts, din + dout moved FROM netday)
    WHERE ts BETWEEN ?1 AND ?2 GROUP BY 1";
const NETTOP_NAME_LEN: usize = 15;
const TEMPORARY: &str = "temporary folders";

fn program(column: &str) -> String {
    format!(
        "CASE WHEN {column} LIKE '% · tmp.%'
              THEN substr({column}, 1, instr({column}, ' · ') + 2) || '{TEMPORARY}' ELSE {column} END"
    )
}

struct Query<'a> {
    from: i64,
    to: i64,
    kind: &'a str,
    who: &'a str,
    text: String,
}

fn option<'a>(args: &'a [String], name: &str) -> &'a str {
    args.iter()
        .position(|a| a == name)
        .and_then(|at| args.get(at + 1))
        .map_or("", String::as_str)
}

fn rows<T>(
    c: &Connection,
    sql: &str,
    p: impl rusqlite::Params,
    read: impl FnMut(&Row<'_>) -> rusqlite::Result<T>,
) -> Vec<T> {
    c.prepare_cached(sql)
        .expect("prepare query")
        .query_map(p, read)
        .expect("run query")
        .map(|row| row.expect("decode query row"))
        .collect()
}

fn fail_reason(msg: &str) -> String {
    let code = msg
        .strip_prefix("Exit code ")
        .or_else(|| msg.strip_prefix("exit code "));
    if msg.contains("gave no verdict") {
        "Auto mode gave no verdict".into()
    } else if msg.contains("doesn't want") {
        "Stopped by you".into()
    } else if msg.contains("Permission to use") || msg.contains("deny rule") {
        "Blocked by a rule".into()
    } else if let Some(rest) = code {
        let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
        format!("Exit code {digits}")
    } else {
        "Tool error".into()
    }
}

fn after_assignment(command: &str) -> Option<&str> {
    let (name, value) = command.split_once('=')?;
    if name.is_empty() || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return None;
    }
    let mut quote = None;
    let mut depth = 0;
    let end = value.find(|c: char| {
        match quote {
            Some(open) if c == open => quote = None,
            None if c == '"' || c == '\'' => quote = Some(c),
            _ if c == '(' => depth += 1,
            _ if c == ')' => depth -= 1,
            None if depth == 0 => return c.is_whitespace() || c == ';' || c == '&',
            _ => {}
        }
        false
    })?;
    Some(&value[end..])
}

fn gist(command: &str) -> &str {
    let mut rest = command.trim_start();
    loop {
        let after = if rest.starts_with('#') {
            rest.find('\n').map(|at| &rest[at..])
        } else if rest.starts_with("cd ") || rest.starts_with("export ") {
            rest.find(['\n', ';', '&']).map(|at| &rest[at..])
        } else {
            after_assignment(rest)
        };
        let next = after
            .unwrap_or("")
            .trim_start_matches(['\n', ';', '&', ' ']);
        if next.is_empty() {
            return rest.lines().next().unwrap_or("");
        }
        rest = next;
    }
}

fn fetches(tool: &str, text: &str) -> bool {
    tool == "WebFetch"
        || (COMMAND_TOOLS.contains(&tool)
            && ["curl ", "wget "]
                .iter()
                .any(|program| text.contains(program)))
}

struct Place {
    host: String,
    ip: String,
    port: String,
    local: bool,
    received: i64,
    sent: i64,
    first: i64,
    last: i64,
}

impl Place {
    fn json(&self) -> Value {
        json!({"host": self.host, "ip": self.ip, "port": self.port, "network": network(&self.host), "local": self.local,
            "in": self.received, "out": self.sent, "first": self.first, "last": self.last})
    }
}

fn places(c: &Connection, q: &Query<'_>) -> Vec<(String, Vec<Place>)> {
    let mut by_process: BTreeMap<String, Vec<Place>> = BTreeMap::new();
    let found = rows(
        c,
        &format!("SELECT {} program, CASE WHEN host = '' THEN ip ELSE host END h, MAX(ip), port, MAX(local), SUM(din), SUM(dout),
                MIN(first_ts), MAX(last_ts)
         FROM conn WHERE last_ts >= ? AND first_ts <= ? GROUP BY program, h, port ORDER BY SUM(din + dout) DESC", program("proc")),
        [q.from, q.to],
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                Place {
                    host: r.get(1)?,
                    ip: r.get(2)?,
                    port: r.get(3)?,
                    local: r.get(4)?,
                    received: r.get(5)?,
                    sent: r.get(6)?,
                    first: r.get(7)?,
                    last: r.get(8)?,
                },
            ))
        },
    );
    for (process, place) in found {
        by_process.entry(process).or_default().push(place);
    }
    let seen_only = rows(
        c,
        &format!("SELECT {} program, host, MIN(first_ts), MAX(last_ts) FROM reach WHERE last_ts >= ? AND first_ts <= ?
         GROUP BY program, host ORDER BY SUM(times) DESC", program("who")),
        [q.from, q.to],
        |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
            ))
        },
    );
    for (who, host, first, last) in seen_only {
        let host = host.lines().next().unwrap_or("").trim_end_matches('.');
        let process = by_process
            .keys()
            .find(|p| **p == who || (p.chars().count() == NETTOP_NAME_LEN && who.starts_with(*p)))
            .cloned()
            .unwrap_or(who);
        let list = by_process.entry(process).or_default();
        if !list.iter().any(|p| p.host == host || p.ip == host) {
            list.push(Place {
                host: host.to_string(),
                ip: String::new(),
                port: String::new(),
                local: false,
                received: 0,
                sent: 0,
                first,
                last,
            });
        }
    }
    let mut out: Vec<_> = by_process.into_iter().collect();
    out.sort_by_key(|(name, list)| {
        let moved: i64 = list.iter().map(|p| p.received + p.sent).sum();
        (Reverse(moved), Reverse(list.len()), name.clone())
    });
    out
}

fn bins(c: &Connection, q: &Query<'_>) -> Value {
    let width = ((q.to - q.from) / BINS).max(1);
    let count = usize::try_from(BINS).unwrap_or(0);
    let filled = |sql: &str| {
        let mut out = vec![0i64; count];
        for (at, n) in rows(c, sql, params![q.from, q.to, width], |r| {
            Ok((r.get::<_, i64>(0)?, r.get::<_, i64>(1)?))
        }) {
            if let Some(bin) = usize::try_from(at)
                .ok()
                .and_then(|at| out.get_mut(at.min(count - 1)))
            {
                *bin += n;
            }
        }
        out
    };
    json!({
        "width": width,
        "bytes": filled(if q.from < Local::now().timestamp() - RAW_TRAFFIC_SECS { DAILY_BYTES } else { RAW_BYTES }),
        "tools": filled("SELECT (ts - ?1) / ?3, COUNT(*) FROM tools WHERE ts BETWEEN ?1 AND ?2 GROUP BY 1"),
        "fails": filled("SELECT (ts - ?1) / ?3, COUNT(*) FROM tools WHERE err = 1 AND ts BETWEEN ?1 AND ?2 GROUP BY 1"),
        "models": filled("SELECT (ts - ?1) / ?3, COUNT(*) FROM calls WHERE session <> '' AND ts BETWEEN ?1 AND ?2 GROUP BY 1"),
    })
}

fn tool_events(c: &Connection, q: &Query<'_>, session: &str) -> Vec<Value> {
    rows(
        c,
        "SELECT id, ts, sess, project, tool, COALESCE(arg, ''), COALESCE(full, arg, ''), err, COALESCE(msg, ''), done
         FROM tools WHERE ts BETWEEN ?1 AND ?2 AND (?3 = '' OR sess = ?3) ORDER BY ts DESC",
        params![q.from, q.to, session],
        |r| {
            let (tool, arg, full): (String, String, String) = (r.get(4)?, r.get(5)?, r.get(6)?);
            let (ts, failed, done): (i64, bool, Option<i64>) = (r.get(1)?, r.get(7)?, r.get(9)?);
            let title = if COMMAND_TOOLS.contains(&tool.as_str()) {
                gist(&full).chars().take(TITLE_CHARS).collect()
            } else {
                arg
            };
            let links = if fetches(&tool, &full) { urls(&full) } else { vec![] };
            Ok(json!({"kind": "tool", "id": r.get::<_, String>(0)?, "t": ts, "session": r.get::<_, String>(2)?,
                "who": r.get::<_, String>(3)?, "tool": tool, "title": title, "text": full, "urls": links,
                "fail": if failed { fail_reason(&r.get::<_, String>(8)?) } else { String::new() },
                "secs": done.map(|d| (d - ts).max(0))}))
        },
    )
}

fn model_events(c: &Connection, q: &Query<'_>, session: &str) -> Vec<Value> {
    rows(
        c,
        "SELECT id, ts, session, project, model, inp + cread + cw5 + cw1, out FROM calls
         WHERE ts BETWEEN ?1 AND ?2 AND session <> '' AND (?3 = '' OR session = ?3) ORDER BY ts DESC",
        params![q.from, q.to, session],
        |r| {
            Ok(json!({"kind": "model", "id": r.get::<_, String>(0)?, "t": r.get::<_, i64>(1)?, "session": r.get::<_, String>(2)?,
                "who": r.get::<_, String>(3)?, "title": r.get::<_, String>(4)?, "read": r.get::<_, i64>(5)?, "wrote": r.get::<_, i64>(6)?}))
        },
    )
}

fn prompt_events(c: &Connection, q: &Query<'_>, session: &str) -> Vec<Value> {
    rows(
        c,
        "SELECT id, ts, sess, project, text FROM prompts WHERE ts BETWEEN ?1 AND ?2 AND (?3 = '' OR sess = ?3) ORDER BY ts DESC",
        params![q.from, q.to, session],
        |r| {
            let text: String = r.get(4)?;
            Ok(json!({"kind": "prompt", "id": r.get::<_, String>(0)?, "t": r.get::<_, i64>(1)?, "session": r.get::<_, String>(2)?,
                "who": r.get::<_, String>(3)?, "title": text.lines().next().unwrap_or(""), "text": text}))
        },
    )
}

fn connection_events(c: &Connection, q: &Query<'_>, filter: &str, value: &str) -> Vec<Value> {
    rows(
        c,
        &format!(
            "SELECT MIN(id), MIN(first_ts), MAX(last_ts), MAX(sess), {}, MAX(CASE WHEN host = '' THEN ip ELSE host END),
                    MAX(ip), port, SUM(din), SUM(dout), MAX(cause), MAX(sure)
             FROM conn WHERE NOT local AND last_ts >= ?1 AND first_ts <= ?2 AND {filter} GROUP BY k ORDER BY 2 DESC",
            program("proc")
        ),
        params![q.from, q.to, value],
        |r| {
            let (from, to): (i64, i64) = (r.get(1)?, r.get(2)?);
            let (received, sent): (i64, i64) = (r.get(8)?, r.get(9)?);
            let host: String = r.get(5)?;
            Ok(json!({"kind": "connection", "id": r.get::<_, i64>(0)?.to_string(), "t": from, "secs": to - from,
                "session": r.get::<_, String>(3)?, "who": r.get::<_, String>(4)?, "title": host, "ip": r.get::<_, String>(6)?,
                "port": r.get::<_, String>(7)?, "network": network(&host), "in": received, "out": sent,
                "cause": r.get::<_, String>(10)?, "sure": r.get::<_, bool>(11)?}))
        },
    )
}

fn holds(event: &Value, wanted: &str) -> bool {
    ["title", "text", "who", "tool", "fail", "ip", "network"]
        .iter()
        .filter_map(|k| event[*k].as_str())
        .any(|v| v.to_lowercase().contains(wanted))
}

fn belongs_to(event: &Value, process: &str) -> bool {
    let fetched = event["urls"].as_array().is_some_and(|u| !u.is_empty());
    event["who"] == process && event["kind"] == "connection"
        || fetched
            && match event["tool"].as_str() {
                Some("WebFetch") => process.starts_with("claude"),
                _ => process == "curl" || process == "wget",
            }
}

fn events(c: &Connection, q: &Query<'_>) -> Vec<Value> {
    let searching = !q.text.is_empty() || !q.who.is_empty();
    let wants = |kind: &str| q.kind == kind || (q.kind.is_empty() && searching);
    let mut out = vec![];
    if wants("tool") || q.kind == "fail" || q.kind == "traffic" {
        out.extend(tool_events(c, q, "").into_iter().filter(|e| match q.kind {
            "fail" => e["fail"] != "",
            "traffic" => e["urls"].as_array().is_some_and(|u| !u.is_empty()),
            _ => true,
        }));
    }
    if wants("model") {
        out.extend(model_events(c, q, ""));
    }
    if wants("prompt") {
        out.extend(prompt_events(c, q, ""));
    }
    if wants("traffic") {
        out.extend(connection_events(c, q, "?3 = ''", ""));
    }
    if q.kind == "fail" || (wants("log") && q.who.is_empty()) {
        out.extend(crate::logs::lines_between(c, q.from, q.to, &q.text));
    }
    out.retain(|e| {
        (q.text.is_empty() || holds(e, &q.text)) && (q.who.is_empty() || belongs_to(e, q.who))
    });
    out.sort_by_key(|e| Reverse(e["t"].as_i64()));
    out
}

fn sessions(c: &Connection, q: &Query<'_>) -> Vec<Value> {
    rows(
        c,
        "SELECT session, MIN(project), MIN(ts), MAX(ts), COUNT(*), SUM(inp + out + cread + cw5 + cw1), MIN(source),
                (SELECT COUNT(*) FROM tools WHERE sess = session AND ts BETWEEN ?1 AND ?2),
                (SELECT COALESCE(SUM(err), 0) FROM tools WHERE sess = session AND ts BETWEEN ?1 AND ?2),
                (SELECT text FROM prompts WHERE sess = session AND ts <= ?2 ORDER BY ts DESC LIMIT 1),
                (SELECT COALESCE(SUM(din + dout), 0) FROM conn WHERE sess = session AND last_ts >= ?1 AND first_ts <= ?2)
         FROM calls WHERE session <> '' AND ts BETWEEN ?1 AND ?2 GROUP BY session ORDER BY MAX(ts) DESC LIMIT 200",
        [q.from, q.to],
        |r| {
            let prompt: Option<String> = r.get(9)?;
            Ok(json!({"id": r.get::<_, String>(0)?, "project": r.get::<_, String>(1)?, "start": r.get::<_, i64>(2)?, "end": r.get::<_, i64>(3)?,
                "calls": r.get::<_, i64>(4)?, "tokens": r.get::<_, i64>(5)?, "source": r.get::<_, String>(6)?,
                "tools": r.get::<_, i64>(7)?, "fails": r.get::<_, i64>(8)?,
                "prompt": prompt.and_then(|p| p.lines().next().map(String::from)).unwrap_or_default(), "bytes": r.get::<_, i64>(10)?}))
        },
    )
}

fn rename_projects(list: &mut [Value], key: &str) {
    let aliases: HashMap<String, String> = load_aliases();
    for item in list {
        if let Some(name) = item[key].as_str().and_then(|n| aliases.get(n)) {
            item[key] = json!(name);
        }
    }
}

fn searched(args: &[String]) -> String {
    let given = option(args, "--search");
    if given != "-" {
        return given.to_string();
    }
    let mut typed = String::new();
    std::io::stdin().read_to_string(&mut typed).ok();
    typed.trim().to_string()
}

pub(crate) fn report(c: &Connection, args: &[String]) {
    let now = Local::now().timestamp();
    let time =
        |at: usize, default: i64| args.get(at).and_then(|a| a.parse().ok()).unwrap_or(default);
    let q = Query {
        from: time(2, now - 86400),
        to: time(3, now),
        kind: option(args, "--kind"),
        who: option(args, "--who"),
        text: searched(args).to_lowercase(),
    };
    let flows: Vec<Value> = places(c, &q)
        .into_iter()
        .map(|(name, list)| {
            let (received, sent) = list
                .iter()
                .fold((0, 0), |(i, o), p| (i + p.received, o + p.sent));
            json!({"name": name, "in": received, "out": sent, "places": list.iter().map(Place::json).collect::<Vec<_>>()})
        })
        .collect();
    let mut found = events(c, &q);
    let mut reasons: BTreeMap<String, i64> = BTreeMap::new();
    for reason in found
        .iter()
        .filter_map(|e| e["fail"].as_str())
        .filter(|r| !r.is_empty())
    {
        *reasons.entry(reason.to_string()).or_default() += 1;
    }
    let mut reasons: Vec<_> = reasons.into_iter().collect();
    reasons.sort_by_key(|(_, n)| Reverse(*n));
    let reason = option(args, "--reason");
    found.retain(|e| reason.is_empty() || e["fail"] == reason);
    let total = found.len();
    found.truncate(SHOWN);
    for event in &mut found {
        event["text"] = Value::Null;
    }
    rename_projects(&mut found, "who");
    let mut sessions = sessions(c, &q);
    rename_projects(&mut sessions, "project");
    let since: Option<i64> = c
        .query_row("SELECT MIN(first_ts) FROM conn", [], |r| r.get(0))
        .ok()
        .flatten();
    println!(
        "{}",
        json!({"from": q.from, "to": q.to, "since": since, "flows": flows, "bins": bins(c, &q), "events": found, "total": total,
            "reasons": reasons.iter().map(|(r, n)| json!({"name": r, "n": n})).collect::<Vec<_>>(), "sessions": sessions})
    );
}

fn everything() -> Query<'static> {
    Query {
        from: 0,
        to: i64::MAX,
        kind: "",
        who: "",
        text: String::new(),
    }
}

pub(crate) fn session(c: &Connection, id: &str) {
    let q = everything();
    let mut list = prompt_events(c, &q, id);
    list.extend(model_events(c, &q, id));
    list.extend(tool_events(c, &q, id));
    let linked = connection_events(c, &q, "sess = ?3", id);
    let caused: Vec<Value> = linked.into_iter().filter(|e| e["cause"] != "").collect();
    list.extend(caused);
    let rank = |e: &Value| match e["kind"].as_str() {
        Some("prompt") => 0,
        Some("model") => 1,
        Some("tool") => 2,
        _ => 3,
    };
    list.sort_by_key(|e| (e["t"].as_i64(), rank(e)));
    for event in &mut list {
        event["text"] = Value::Null;
    }
    rename_projects(&mut list, "who");
    println!("{}", json!({ "events": list }));
}

fn result_text(session: &str, id: &str) -> Option<String> {
    let files = jsonl_under(&home().join(".claude/projects"));
    for path in files
        .iter()
        .filter(|p| p.to_string_lossy().contains(session))
    {
        let Ok(file) = File::open(path) else { continue };
        for line in BufReader::new(file).lines().map_while(Result::ok) {
            if !line.contains(id) || !line.contains("\"tool_result\"") {
                continue;
            }
            let Ok(d) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let found = d["message"]["content"]
                .as_array()
                .into_iter()
                .flatten()
                .find(|b| b["tool_use_id"] == id);
            if let Some(block) = found {
                let text = match &block["content"] {
                    Value::String(t) => t.clone(),
                    Value::Array(parts) => parts
                        .iter()
                        .filter_map(|p| p["text"].as_str())
                        .collect::<Vec<_>>()
                        .join("\n"),
                    _ => String::new(),
                };
                return Some(text);
            }
        }
    }
    None
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Output {
    Shown,
    LeftOut,
}

pub(crate) fn event(c: &Connection, id: &str, output: Output) {
    let q = everything();
    let by_connection = id.parse::<i64>().is_ok();
    let found = if by_connection {
        connection_events(c, &q, "k = (SELECT k FROM conn WHERE id = ?3)", id)
    } else {
        let session: String = c
            .query_row(
                "SELECT sess FROM tools WHERE id = ?1 UNION SELECT sess FROM prompts WHERE id = ?1",
                [id],
                |r| r.get(0),
            )
            .unwrap_or_default();
        let mut list = tool_events(c, &q, &session);
        list.extend(prompt_events(c, &q, &session));
        list
    };
    let Some(mut event) = found.into_iter().find(|e| by_connection || e["id"] == id) else {
        println!(
            "{}",
            json!({ "event": null, "chain": [], "connections": [] })
        );
        return;
    };
    if event["kind"] == "tool" {
        let result = result_text(event["session"].as_str().unwrap_or(""), id);
        event["result_chars"] = json!(result.as_ref().map(|r| r.chars().count()));
        if output == Output::Shown {
            let shown = result.map(|r| mask(&r).chars().take(RESULT_CHARS).collect::<String>());
            event["result"] = json!(shown);
        }
    }
    let tool_id = event[if by_connection { "cause" } else { "id" }]
        .as_str()
        .unwrap_or("")
        .to_string();
    let session = event["session"].as_str().unwrap_or("").to_string();
    let mut chain = vec![];
    if !tool_id.is_empty() {
        if let Some(tool) = tool_events(c, &q, &session)
            .into_iter()
            .find(|e| e["id"] == tool_id.as_str())
        {
            let at = tool["t"].as_i64();
            if let Some(prompt) = prompt_events(c, &q, &session)
                .into_iter()
                .find(|e| e["t"].as_i64() <= at)
            {
                chain.push(prompt);
            }
            chain.push(tool);
        }
    }
    let connections = if by_connection || tool_id.is_empty() {
        vec![]
    } else {
        connection_events(c, &q, "cause = ?3", &tool_id)
    };
    println!(
        "{}",
        json!({ "event": event, "chain": chain, "connections": connections })
    );
}
