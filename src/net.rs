use crate::conns;
use crate::outside::{self, Contact, Outcome};
use chrono::Local;
use rusqlite::{params, Connection};
use serde_json::Value;
use std::cmp::Reverse;
use std::collections::{HashMap, HashSet};
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const WRITE_EVERY: Duration = Duration::from_secs(5);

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
    let bare = ip.split('%').next().unwrap_or(ip);
    match bare.parse::<IpAddr>().map(|a| a.to_canonical()) {
        Ok(IpAddr::V4(a)) => {
            let [first, second, ..] = a.octets();
            a.is_loopback()
                || a.is_private()
                || a.is_link_local()
                || (first == 100 && (64..128).contains(&second))
        }
        Ok(IpAddr::V6(a)) => a.is_loopback() || a.is_unique_local() || a.is_unicast_link_local(),
        Err(_) => false,
    }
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

struct Traffic {
    process: String,
    connection: String,
    received: i64,
    sent: i64,
}

fn link<'a>(connection: &'a str, process: &str) -> &'a str {
    connection
        .strip_prefix(process)
        .unwrap_or(connection)
        .trim()
}

impl Traffic {
    fn link(&self) -> &str {
        link(&self.connection, &self.process)
    }
}

fn parse_traffic(listing: &str) -> Vec<Traffic> {
    let mut process = "";
    let mut out = vec![];
    for line in listing.lines().skip(1) {
        let fields: Vec<&str> = line.split(',').collect();
        let [name, received, sent, ..] = fields[..] else {
            continue;
        };
        if !name.contains("<->") {
            process = name;
            continue;
        }
        if let (Ok(received), Ok(sent)) = (received.parse(), sent.parse()) {
            out.push(Traffic {
                process: process.to_string(),
                connection: format!("{process} {name}"),
                received,
                sent,
            });
        }
    }
    out
}

fn listing() -> Vec<Traffic> {
    std::process::Command::new("nettop")
        .args(["-n", "-L", "1", "-m", "tcp", "-J", "bytes_in,bytes_out"])
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map_or_default(|o| parse_traffic(&String::from_utf8_lossy(&o.stdout)))
}

struct Moved {
    process: String,
    received: i64,
    sent: i64,
}

#[derive(Clone, Copy, PartialEq)]
enum Source {
    Feed,
    Nettop,
}

impl Source {
    fn wrote(self, connection: &str) -> bool {
        let by_feed = connection.contains(" tcp ") || connection.contains(" udp ");
        by_feed == (self == Self::Feed)
    }
}

#[derive(Default)]
struct Counter {
    before: HashMap<String, (i64, i64)>,
    unsaved: HashMap<String, Moved>,
    causes: conns::Causes,
}

impl Counter {
    fn resume(c: &Connection, source: Source) -> Self {
        let before = c
            .prepare("SELECT k, bin, bout FROM netprev WHERE k LIKE '%<->%'")
            .expect("prepare query")
            .query_map([], |r| Ok((r.get(0)?, (r.get(1)?, r.get(2)?))))
            .expect("run query")
            .map(|row| row.expect("decode query row"))
            .filter(|(k, _): &(String, _)| source.wrote(k))
            .collect();
        Self {
            before,
            ..Self::default()
        }
    }

    fn read(&mut self, c: &Connection, now: i64) {
        let open = listing();
        if open.is_empty() {
            return;
        }
        let listed: HashSet<String> = open.iter().map(|t| t.connection.clone()).collect();
        self.add(c, open, now);
        self.before.retain(|k, _| listed.contains(k));
    }

    fn add(&mut self, c: &Connection, open: Vec<Traffic>, now: i64) {
        let new_outside = open
            .iter()
            .any(|t| !self.before.contains_key(&t.connection) && conns::is_outside(t.link()));
        let family = new_outside.then(conns::Family::read).unwrap_or_default();
        let baseline = self.before.is_empty();
        for t in open {
            let earlier = self
                .before
                .get(&t.connection)
                .filter(|(r, s)| t.received >= *r && t.sent >= *s);
            let (received, sent) = match earlier {
                Some((r, s)) => (t.received - r, t.sent - s),
                None if baseline => (0, 0),
                None => (t.received, t.sent),
            };
            if earlier.is_none() {
                let pid = t.process.rsplit_once('.').map_or("0", |x| x.1);
                let label = pid_label(c, pid, &proc_name(&t.process));
                let seen = conns::Seen {
                    process: &t.process,
                    label: &label,
                    connection: t.link(),
                    continues: false,
                    received: 0,
                    sent: 0,
                };
                conns::save(c, &family, &mut self.causes, &seen, now);
            }
            if received + sent > 0 {
                let moved = self
                    .unsaved
                    .entry(t.connection.clone())
                    .or_insert_with(|| Moved {
                        process: t.process.clone(),
                        received: 0,
                        sent: 0,
                    });
                moved.received += received;
                moved.sent += sent;
            }
            self.before.insert(t.connection, (t.received, t.sent));
        }
    }

    fn write(&mut self, c: &Connection, now: i64) {
        let tx = rusqlite::Transaction::new_unchecked(c, rusqlite::TransactionBehavior::Immediate)
            .expect("begin transaction");
        let family = conns::Family::default();
        let mut by_label: HashMap<String, (i64, i64)> = HashMap::new();
        for (connection, moved) in self.unsaved.drain() {
            let pid = moved.process.rsplit_once('.').map_or("0", |x| x.1);
            let label = pid_label(&tx, pid, &proc_name(&moved.process));
            let seen = conns::Seen {
                process: &moved.process,
                label: &label,
                connection: link(&connection, &moved.process),
                continues: true,
                received: moved.received,
                sent: moved.sent,
            };
            conns::save(&tx, &family, &mut self.causes, &seen, now);
            let sum = by_label.entry(label).or_default();
            sum.0 += moved.received;
            sum.1 += moved.sent;
        }
        for (label, (received, sent)) in by_label {
            let minute = now - now % 60;
            let added = tx
                .execute(
                    "UPDATE net SET din = din + ?3, dout = dout + ?4 WHERE ts = ?1 AND proc = ?2",
                    params![minute, label, received, sent],
                )
                .expect("write to database");
            if added == 0 {
                tx.execute(
                    "INSERT INTO net VALUES(?,?,?,?)",
                    params![minute, label, received, sent],
                )
                .expect("write to database");
            }
            tx.execute(
                "INSERT INTO netday VALUES(date(?, 'unixepoch', 'localtime'), ?, ?, ?)
                 ON CONFLICT(day, proc) DO UPDATE SET din = din + excluded.din, dout = dout + excluded.dout",
                params![now, label, received, sent],
            )
            .expect("write to database");
        }
        tx.execute("DELETE FROM netprev", [])
            .expect("write to database");
        for (connection, (received, sent)) in &self.before {
            tx.execute(
                "INSERT OR REPLACE INTO netprev VALUES(?,?,?)",
                params![connection, received, sent],
            )
            .expect("write to database");
        }
        self.causes.resolve(&tx, now);
        tx.commit().expect("commit transaction");
    }
}

fn watching() -> PathBuf {
    crate::db::data_dir().join("watching")
}

fn is_watched() -> bool {
    std::fs::metadata(watching())
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|age| age < 3 * WRITE_EVERY)
}

pub(crate) fn watch(c: &Connection) {
    let parent = std::os::unix::process::parent_id();
    let mut counter = Counter::resume(c, Source::Nettop);
    let mut written: Option<Instant> = None;
    while std::os::unix::process::parent_id() == parent {
        let now = Local::now().timestamp();
        counter.read(c, now);
        if written.is_none_or(|at| at.elapsed() >= WRITE_EVERY) {
            counter.write(c, now);
            std::fs::write(watching(), "").ok();
            written = Some(Instant::now());
        }
        std::thread::sleep(Duration::from_secs(1));
    }
    counter.write(c, Local::now().timestamp());
}

fn fed(line: &str) -> Option<(bool, Traffic)> {
    let fields: Vec<&str> = line.split('\t').collect();
    let [state, process, link, received, sent] = fields[..] else {
        return None;
    };
    Some((
        state == "end",
        Traffic {
            process: process.to_string(),
            connection: format!("{process} {link}"),
            received: received.parse().ok()?,
            sent: sent.parse().ok()?,
        },
    ))
}

pub(crate) fn watch_feed(c: &Connection) {
    let mut counter = Counter::resume(c, Source::Feed);
    let mut written: Option<Instant> = None;
    let mut open = vec![];
    let mut ended = vec![];
    let mut first = true;
    for line in std::io::stdin().lines().map_while(Result::ok) {
        if let Some((end, traffic)) = fed(&line) {
            if end {
                ended.push(traffic.connection.clone());
            }
            open.push(traffic);
        }
        if line != "." {
            continue;
        }
        let now = Local::now().timestamp();
        if first && !open.is_empty() {
            let listed: HashSet<&String> = open.iter().map(|t| &t.connection).collect();
            counter.before.retain(|k, _| listed.contains(k));
            first = false;
        }
        counter.add(c, std::mem::take(&mut open), now);
        for connection in ended.drain(..) {
            counter.before.remove(&connection);
        }
        if written.is_none_or(|at| at.elapsed() >= WRITE_EVERY) {
            counter.write(c, now);
            std::fs::write(watching(), "").ok();
            written = Some(Instant::now());
        }
    }
    counter.write(c, Local::now().timestamp());
}

fn count_traffic(c: &Connection, now: i64) {
    if is_watched() {
        return;
    }
    let mut counter = Counter::resume(c, Source::Nettop);
    counter.read(c, now);
    counter.write(c, now);
}

pub(crate) fn net_value(c: &Connection) -> Value {
    use serde_json::json;
    let now = Local::now().timestamp();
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
    tx.execute("DELETE FROM net WHERE ts<?", [now - 8 * 86400])
        .ok();
    tx.commit().expect("commit transaction");
    count_traffic(c, now);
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
                        .and_then(|s| s.lines().next())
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
        conns::name(c, &conn.ip, &host);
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
    for ip in conns::unnamed(c, 6) {
        conns::name(c, &ip, &name_of(&ip));
    }
    conns::prune(c, now);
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
    json!({"procs": procs, "since": now - 86400})
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_local_addresses_are_private() {
        for ip in [
            "127.0.0.1",
            "192.168.1.4",
            "172.20.0.2",
            "100.101.5.6",
            "::1",
            "fe80::1",
            "fd7a::1",
        ] {
            assert!(is_private(ip), "{ip} stays on the local network");
        }
        for ip in [
            "100.20.5.6",
            "100.200.5.6",
            "172.217.1.1",
            "8.8.8.8",
            "2607:6bc0::10",
        ] {
            assert!(!is_private(ip), "{ip} is on the internet");
        }
    }
}
