use crate::outside::{self, Contact, Outcome};
use chrono::Local;
use rusqlite::{params, Connection};
use serde_json::Value;
use std::cmp::Reverse;
use std::collections::HashMap;
use std::path::Path;

pub(crate) fn proc_name(raw: &str) -> String {
    let base = raw
        .rsplit_once('.')
        .filter(|(_, p)| p.chars().all(|c| c.is_ascii_digit()))
        .map_or(raw, |(n, _)| n);
    if base.chars().all(|c| c.is_ascii_digit() || c == '.') && base.contains('.') {
        "claude".into()
    } else {
        base.to_string()
    }
}

pub(crate) fn host_label(ip: &str) -> Option<&'static str> {
    if ip.starts_with("2607:6bc0:")
        || ip.starts_with("160.79.104.")
        || ip.starts_with("160.79.105.")
    {
        Some("api.anthropic.com")
    } else {
        None
    }
}

const WATCHED_HOSTS: [&str; 14] = [
    "api.anthropic.com",
    "claude.ai",
    "platform.claude.com",
    "mcp-proxy.anthropic.com",
    "downloads.claude.ai",
    "http-intake.logs.us5.datadoghq.com",
    "antigravity.google",
    "generativelanguage.googleapis.com",
    "cloudcode-pa.googleapis.com",
    "registry.npmjs.org",
    "github.com",
    "api.github.com",
    "gateway.discord.gg",
    "discord.com",
];

pub(crate) fn is_known(host: &str) -> bool {
    [
        "anthropic.com",
        "claude.ai",
        "datadoghq.com",
        "npmjs.org",
        "discord.gg",
        "discord.com",
        "apple.com",
        "icloud.com",
        "apple-dns.net",
        "google.com",
        "googleapis.com",
        "antigravity.google",
        "1e100.net",
        "gstatic.com",
        "yahoo.com",
        "github.com",
        "tailscale.com",
    ]
    .iter()
    .any(|d| host == *d || host.ends_with(&format!(".{d}")))
}

pub(crate) fn is_shared_hosting(host: &str) -> bool {
    [
        "cloudflare.com",
        "akamaitechnologies.com",
        "akamai.net",
        "amazonaws.com",
        "cloudfront.net",
        "googleusercontent.com",
    ]
    .iter()
    .any(|d| host.ends_with(&format!(".{d}")))
}

fn is_expected(process: &str, host: &str) -> bool {
    is_known(host) || (is_shared_hosting(host) && !is_ai_proc(process))
}

struct Conn {
    process: String,
    pid: String,
    ip: String,
    port: String,
    outcome: Outcome,
}

pub(crate) fn is_private(ip: &str) -> bool {
    ip.starts_with("127.")
        || ip == "::1"
        || ip.starts_with("192.168.")
        || ip.starts_with("10.")
        || ip.starts_with("169.254.")
        || ip.starts_with("fe80:")
        || ip.starts_with("fd")
        || ip.starts_with("100.")
}

pub(crate) fn pid_label(c: &Connection, pid: &str, base: &str) -> String {
    if !(base == "claude" || base == "agy" || base == "node" || base.starts_with("python")) {
        return base.to_string();
    }
    if let Ok(l) = c.query_row(
        "SELECT label FROM pidlabel WHERE pid=? AND base=?",
        params![pid, base],
        |r| r.get::<_, String>(0),
    ) {
        return l;
    }
    let cwd = std::process::Command::new("lsof")
        .args(["-a", "-p", pid, "-d", "cwd", "-Fn"])
        .output()
        .ok()
        .and_then(|o| {
            String::from_utf8_lossy(&o.stdout)
                .lines()
                .find_map(|l| l.strip_prefix('n').map(String::from))
        })
        .unwrap_or_default();
    let label = match Path::new(&cwd).file_name() {
        Some(n) if !cwd.is_empty() && cwd != "/" => format!("{base} · {}", n.to_string_lossy()),
        _ => base.to_string(),
    };
    c.execute(
        "INSERT OR REPLACE INTO pidlabel VALUES(?,?,?)",
        params![pid, base, label],
    )
    .ok();
    label
}

pub(crate) fn is_ai_proc(n: &str) -> bool {
    [
        "claude",
        "agy",
        "antigravity",
        "language_server",
        "python",
        "node",
        "aimon",
    ]
    .iter()
    .any(|a| n.starts_with(a))
}

pub(crate) fn net_report(c: &Connection) {
    println!("{}", net_value(c));
}

pub(crate) fn net_value(c: &Connection) -> Value {
    use serde_json::json;
    let now = Local::now().timestamp();
    let nettop_out = std::process::Command::new("nettop")
        .args([
            "-P",
            "-n",
            "-L",
            "1",
            "-m",
            "tcp",
            "-J",
            "bytes_in,bytes_out",
        ])
        .output()
        .ok();
    let tx = rusqlite::Transaction::new_unchecked(c, rusqlite::TransactionBehavior::Immediate)
        .expect("begin transaction");
    tx.execute(
        "DELETE FROM pidlabel WHERE rowid IN (SELECT rowid FROM pidlabel ORDER BY rowid DESC LIMIT -1 OFFSET 400)",
        [],
    )
    .ok();
    tx.execute(
        "DELETE FROM rdns WHERE rowid IN (SELECT rowid FROM rdns ORDER BY rowid DESC LIMIT -1 OFFSET 1000)",
        [],
    )
    .ok();
    if let Some(o) = nettop_out {
        for l in String::from_utf8_lossy(&o.stdout).lines().skip(1) {
            let f: Vec<&str> = l.split(',').collect();
            if f.len() < 3 {
                continue;
            }
            let (Ok(bi), Ok(bo)) = (f[1].parse::<i64>(), f[2].parse::<i64>()) else {
                continue;
            };
            let prev: Option<(i64, i64)> = tx
                .query_row("SELECT bin, bout FROM netprev WHERE k=?", [f[0]], |r| {
                    Ok((r.get(0)?, r.get(1)?))
                })
                .ok();
            let (di, dout) = match prev {
                Some((pi, po)) if bi >= pi && bo >= po => (bi - pi, bo - po),
                Some(_) => (bi, bo),
                None => (0, 0),
            };
            if di + dout > 0 {
                let pid = f[0].rsplit_once('.').map_or("0", |x| x.1);
                let label = pid_label(&tx, pid, &proc_name(f[0]));
                tx.execute(
                    "INSERT INTO net VALUES(?,?,?,?)",
                    params![now, label, di, dout],
                )
                .expect("write to database");
                tx.execute(
                    "INSERT INTO netday VALUES(date(?, 'unixepoch', 'localtime'), ?, ?, ?)
                     ON CONFLICT(day, proc) DO UPDATE SET din = din + excluded.din, dout = dout + excluded.dout",
                    params![now, label, di, dout],
                )
                .expect("write to database");
            }
            tx.execute(
                "INSERT OR REPLACE INTO netprev VALUES(?,?,?)",
                params![f[0], bi, bo],
            )
            .expect("write to database");
        }
    }
    tx.execute("DELETE FROM net WHERE ts<?", [now - 8 * 86400])
        .ok();
    tx.execute(
        "DELETE FROM netprev WHERE rowid IN (SELECT rowid FROM netprev ORDER BY rowid DESC LIMIT -1 OFFSET 500)",
        [],
    )
    .ok();
    tx.commit().expect("commit transaction");
    let mut conns: Vec<Conn> = vec![];
    if let Ok(o) = std::process::Command::new("lsof")
        .args(["-iTCP", "-sTCP:ESTABLISHED,SYN_SENT", "-nP", "-FpcnT"])
        .output()
    {
        let (mut pid, mut base) = (String::new(), String::new());
        let mut last_is_outside = false;
        for l in String::from_utf8_lossy(&o.stdout).lines() {
            if let Some(x) = l.strip_prefix('p') {
                pid = x.to_string();
            } else if let Some(x) = l.strip_prefix('c') {
                base = proc_name(&format!("{x}.0"));
            } else if l == "TST=SYN_SENT" {
                if let Some(last) = conns.last_mut().filter(|_| last_is_outside) {
                    last.outcome = Outcome::Waiting;
                }
            } else if let Some(n) = l.strip_prefix('n') {
                last_is_outside = false;
                let Some((_, remote)) = n.split_once("->") else {
                    continue;
                };
                let Some((ip, port)) = remote.rsplit_once(':') else {
                    continue;
                };
                let ip = ip.trim_matches(|c| c == '[' || c == ']');
                if is_private(ip) {
                    continue;
                }
                last_is_outside = true;
                conns.push(Conn {
                    process: pid_label(c, &pid, &base),
                    pid: pid.clone(),
                    ip: ip.to_string(),
                    port: port.to_string(),
                    outcome: Outcome::Open,
                });
            }
        }
    }
    let mut up: HashMap<String, String> = HashMap::new();
    if let Ok(o) = std::process::Command::new("ps")
        .args(["-Ao", "pid=,etime="])
        .output()
    {
        for l in String::from_utf8_lossy(&o.stdout).lines() {
            let mut it = l.split_whitespace();
            if let (Some(p), Some(e)) = (it.next(), it.next()) {
                up.insert(p.to_string(), e.to_string());
            }
        }
    }
    c.execute(
        "DELETE FROM fwd WHERE host NOT IN (SELECT value FROM json_each(?))",
        [serde_json::json!(WATCHED_HOSTS).to_string()],
    )
    .ok();
    for h in WATCHED_HOSTS {
        let fresh = c
            .query_row("SELECT ts FROM fwd WHERE host=?", [h], |r| {
                r.get::<_, i64>(0)
            })
            .is_ok_and(|t| now - t < 6 * 3600);
        if fresh {
            continue;
        }
        let mut ips = vec![];
        for rt in ["A", "AAAA"] {
            if let Ok(o) = std::process::Command::new("dig")
                .args(["+short", "+time=1", "+tries=1", rt, h])
                .output()
            {
                ips.extend(
                    String::from_utf8_lossy(&o.stdout)
                        .lines()
                        .filter(|l| {
                            l.chars().next().is_some_and(|c| c.is_ascii_hexdigit())
                                && l.contains(['.', ':'])
                        })
                        .map(String::from),
                );
            }
        }
        if !ips.is_empty() {
            c.execute(
                "INSERT OR REPLACE INTO fwd VALUES(?,?,?)",
                params![h, format!(" {} ", ips.join(" ")), now],
            )
            .ok();
        }
    }
    let mut budget = 6;
    let mut name_cache: HashMap<String, String> = HashMap::new();
    let mut name_of = |ip: &str| -> String {
        if let Some(cached) = name_cache.get(ip) {
            return cached.clone();
        }
        let resolved = if let Some(h) = host_label(ip) {
            h.to_string()
        } else if let Ok(h) = c.query_row(
            "SELECT host FROM fwd WHERE ips LIKE '% ' || ? || ' %' LIMIT 1",
            [ip],
            |r| r.get::<_, String>(0),
        ) {
            h
        } else if let Ok(n) = c.query_row("SELECT name FROM rdns WHERE ip=?", [ip], |r| {
            r.get::<_, String>(0)
        }) {
            if n.is_empty() {
                ip.to_string()
            } else {
                n
            }
        } else if budget == 0 {
            ip.to_string()
        } else {
            budget -= 1;
            let n = std::process::Command::new("host")
                .args(["-W", "1", ip])
                .output()
                .ok()
                .and_then(|o| {
                    String::from_utf8_lossy(&o.stdout)
                        .split("domain name pointer ")
                        .nth(1)
                        .map(|s| s.trim().trim_end_matches('.').to_string())
                })
                .unwrap_or_default();
            c.execute("INSERT OR REPLACE INTO rdns VALUES(?,?)", params![ip, n])
                .ok();
            if n.is_empty() {
                ip.to_string()
            } else {
                n
            }
        };
        name_cache.insert(ip.to_string(), resolved.clone());
        resolved
    };
    for conn in &conns {
        let host = name_of(&conn.ip);
        let contact = Contact {
            who: &conn.process,
            host: &host,
            folder: "",
            why: "",
            reported: false,
            outcome: conn.outcome,
            ts: now,
        };
        outside::save(c, &contact);
    }
    outside::read_reports(c);
    let reached = outside::recent_hosts(c, now - 86400);
    let mut st = c
        .prepare("SELECT proc, SUM(din), SUM(dout) FROM net WHERE ts>=? GROUP BY proc")
        .expect("prepare query");
    let rows: Vec<(String, i64, i64)> = st
        .query_map([now - 86400], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .expect("run query")
        .map(|row| row.expect("decode query row"))
        .collect();
    let mut names: Vec<String> = rows.iter().map(|r| r.0.clone()).collect();
    for k in conns.iter().map(|x| &x.process) {
        if !names.contains(k) {
            names.push(k.clone());
        }
    }
    let is_ai = is_ai_proc;
    let mut procs: Vec<Value> = names.iter().map(|n| {
        let (bi, bo) = rows.iter().find(|r| &r.0 == n).map_or((0, 0), |r| (r.1, r.2));
        let mine: Vec<&Conn> = conns.iter().filter(|x| &x.process == n).collect();
        let mut hs: Vec<(String, i64)> = vec![];
        for x in &mine { let h = name_of(&x.ip); match hs.iter_mut().find(|e| e.0 == h) { Some(e) => e.1 += 1, None => hs.push((h, 1)) } }
        hs.sort_by_key(|e| Reverse(e.1));
        let mut hosts: Vec<String> = hs.into_iter().map(|h| h.0).collect();
        let folder = n.rsplit_once(" · ").map_or("", |(_, folder)| folder);
        for host in [folder, n].iter().filter_map(|key| reached.get(*key)).flatten() {
            if !hosts.contains(host) { hosts.push(host.clone()); }
        }
        let detail: Vec<Value> = mine.iter().take(12).map(|x| json!({"host": name_of(&x.ip), "ip": x.ip, "port": x.port, "known": is_expected(n, &name_of(&x.ip)), "waiting": x.outcome == Outcome::Waiting, "pid": x.pid, "up": up.get(&x.pid).cloned().unwrap_or_default()})).collect();
        json!({"name": n, "in": bi, "out": bo, "ai": is_ai(n), "conns": mine.len(), "unknown": mine.iter().filter(|x| !is_expected(n, &name_of(&x.ip))).count(), "hosts": hosts.iter().take(12).collect::<Vec<_>>(), "detail": detail})
    }).filter(|p| p["in"].as_i64().unwrap_or(0) + p["out"].as_i64().unwrap_or(0) > 0 || p["conns"].as_i64().unwrap_or(0) > 0).collect();
    procs.sort_by_key(|p| {
        (
            !p["ai"].as_bool().unwrap_or(false),
            -(p["in"].as_i64().unwrap_or(0) + p["out"].as_i64().unwrap_or(0)),
        )
    });
    json!({"procs": procs.into_iter().take(12).collect::<Vec<_>>(), "since": now - 86400})
}
