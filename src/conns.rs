//! One row per connection: which process, which address, how many bytes, and the session and command behind it.
use crate::db::home;
use crate::mask::mask;
use crate::net::is_private;
use crate::shell::out_of;
use chrono::Local;
use rusqlite::{params, Connection};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;

const KEEP_DAYS: i64 = 60;
const KEEP_TEXT_DAYS: i64 = 30;
const FIRST_TEMPORARY_PORT: u32 = 49152;
const COMMAND_MAY_RUN_SECS: i64 = 6 * 3600;
const COMMAND_SHOWS_UP_SECS: i64 = 120;
const MIN_MATCH_LEN: usize = 10;
const SESSION_FILE_DELAY_SECS: i64 = 5;
const DOWNLOADERS: [&str; 5] = [
    "curl",
    "wget",
    "aria2c",
    "git-remote-http",
    "git-remote-https",
];

pub(crate) const TABLES: &str = "
    CREATE TABLE IF NOT EXISTS conn(
        id INTEGER PRIMARY KEY, k TEXT, proc TEXT, pid INTEGER, ip TEXT, port TEXT, host TEXT DEFAULT '',
        local INTEGER, sess TEXT DEFAULT '', cause TEXT DEFAULT '', sure INTEGER DEFAULT 0,
        first_ts INTEGER, last_ts INTEGER, din INTEGER, dout INTEGER);
    CREATE INDEX IF NOT EXISTS conn_last ON conn(last_ts);
    CREATE INDEX IF NOT EXISTS conn_k ON conn(k);
    CREATE INDEX IF NOT EXISTS conn_cause ON conn(cause);
    CREATE TABLE IF NOT EXISTS prompts(id TEXT PRIMARY KEY, ts INTEGER, sess TEXT, project TEXT, text TEXT);
    CREATE INDEX IF NOT EXISTS prompts_ts ON prompts(ts);";

pub(crate) struct Seen<'a> {
    pub process: &'a str,
    pub label: &'a str,
    pub connection: &'a str,
    pub continues: bool,
    pub received: i64,
    pub sent: i64,
}

struct Running {
    parent: i64,
    age: i64,
    args: String,
}

#[derive(Default)]
pub(crate) struct Family {
    running: HashMap<i64, Running>,
    sessions: HashMap<i64, String>,
}

struct Starter {
    session: Option<String>,
    args: String,
    started: i64,
    is_gone: bool,
}

#[derive(Clone)]
struct Command {
    id: String,
    session: String,
    text: String,
    is_running: bool,
}

struct Origin {
    session: String,
    command: String,
    site: String,
    sure: bool,
}

pub(crate) fn seconds(elapsed: &str) -> i64 {
    let (days, clock) = elapsed.split_once('-').unwrap_or(("0", elapsed));
    let in_day = clock
        .split(':')
        .fold(0, |total, part| total * 60 + part.parse().unwrap_or(0));
    days.parse::<i64>().unwrap_or(0) * 86400 + in_day
}

fn claude_sessions(running: &HashMap<i64, Running>, now: i64) -> HashMap<i64, String> {
    fs::read_dir(home().join(".claude/sessions"))
        .into_iter()
        .flatten()
        .flatten()
        .filter(|f| f.path().extension().is_some_and(|e| e == "json"))
        .filter_map(|f| serde_json::from_str::<Value>(&fs::read_to_string(f.path()).ok()?).ok())
        .filter_map(|d| {
            let pid = d["pid"].as_i64()?;
            let started = now - running.get(&pid)?.age;
            let session_start = d["startedAt"].as_i64()? / 1000;
            (started <= session_start + SESSION_FILE_DELAY_SECS)
                .then(|| Some((pid, d["sessionId"].as_str()?.to_string())))?
        })
        .collect()
}

impl Family {
    pub(crate) fn read() -> Self {
        let mut running = HashMap::new();
        for line in out_of("ps", &["-Awwo", "pid=,ppid=,etime=,args="]).lines() {
            let mut fields = line.split_whitespace();
            let (Some(pid), Some(parent), Some(age)) =
                (fields.next(), fields.next(), fields.next())
            else {
                continue;
            };
            if let (Ok(pid), Ok(parent)) = (pid.parse(), parent.parse()) {
                let args = fields.collect::<Vec<_>>().join(" ");
                running.insert(
                    pid,
                    Running {
                        parent,
                        age: seconds(age),
                        args,
                    },
                );
            }
        }
        let sessions = claude_sessions(&running, Local::now().timestamp());
        Self { running, sessions }
    }

    fn session(&self, pid: i64) -> Option<&String> {
        let mut at = pid;
        for _ in 0..16 {
            if let Some(found) = self.sessions.get(&at) {
                return Some(found);
            }
            at = self.running.get(&at)?.parent;
        }
        None
    }

    fn starter(&self, pid: i64, now: i64) -> Option<Starter> {
        let process = self.running.get(&pid)?;
        let session = self.session(pid).cloned();
        let is_agent = self.sessions.contains_key(&pid);
        let may_be_command = !process.args.contains(".app/Contents/")
            && !process.args.starts_with("/System/")
            && !process.args.starts_with("/usr/libexec/");
        (session.is_some() || may_be_command).then(|| Starter {
            session,
            args: if is_agent {
                String::new()
            } else {
                mask(&process.args)
            },
            started: now - process.age,
            is_gone: false,
        })
    }
}

impl Starter {
    fn origin(&self, c: &Connection) -> Option<Origin> {
        if self.is_gone {
            return self.only_command_running(c);
        }
        let found = if self.args.is_empty() {
            None
        } else {
            let commands = commands_before(c, self.started, self.session.as_ref());
            let shares = |command: &&Command| shares_an_argument(&command.text, &self.args);
            let runs_it =
                |command: &&Command| command.is_running && names_program(&command.text, &self.args);
            if self.session.is_some() {
                commands
                    .iter()
                    .find(shares)
                    .or_else(|| commands.iter().find(runs_it))
                    .cloned()
            } else {
                let mut fitting = commands.iter().filter(shares).filter(runs_it);
                let first = fitting.next().cloned();
                first.filter(|_| fitting.next().is_none())
            }
        };
        match (&self.session, found) {
            (Some(s), found) => Some(Origin {
                session: s.clone(),
                command: found.map_or_else(String::new, |f| f.id),
                site: String::new(),
                sure: true,
            }),
            (None, Some(found)) => Some(Origin {
                session: found.session,
                command: found.id,
                site: String::new(),
                sure: false,
            }),
            (None, None) => None,
        }
    }
}

impl Starter {
    fn only_command_running(&self, c: &Connection) -> Option<Origin> {
        let mut found: Vec<(String, String, String)> = c
            .prepare_cached(
                "SELECT id, sess, COALESCE(full, arg, '') FROM tools
                 WHERE ts BETWEEN ?1 - 600 AND ?1 + 2 AND (done IS NULL OR done >= ?1 - 2)
                   AND tool IN ('Bash', 'run_command')",
            )
            .expect("prepare query")
            .query_map([self.started], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get::<_, String>(2)?))
            })
            .expect("run query")
            .map(|row| row.expect("decode query row"))
            .filter(|(_, _, text)| names_program(text, &self.args))
            .collect();
        let (command, session, text) = found.pop()?;
        found.is_empty().then_some(Origin {
            session,
            command,
            site: downloaded_from(&self.args, &text).unwrap_or_default(),
            sure: false,
        })
    }
}

struct Waiting {
    row: i64,
    starter: Starter,
    until: i64,
}

#[derive(Default)]
pub(crate) struct Causes {
    waiting: Vec<Waiting>,
}

impl Causes {
    pub(crate) fn resolve(&mut self, c: &Connection, now: i64) {
        self.waiting.retain(|w| {
            let found = w.starter.origin(c).filter(|o| !o.command.is_empty());
            if let Some(origin) = &found {
                write_origin(c, w.row, origin);
            }
            found.is_none() && now < w.until
        });
    }
}

fn write_origin(c: &Connection, row: i64, origin: &Origin) {
    c.prepare_cached("UPDATE conn SET sess = ?1, cause = ?2, sure = ?3, host = IIF(?5 = '', host, ?5) WHERE k = (SELECT k FROM conn WHERE id = ?4) AND cause = ''")
        .expect("prepare query")
        .execute(params![origin.session, origin.command, origin.sure, row, origin.site])
        .expect("write to database");
}

fn commands_before(c: &Connection, started: i64, session: Option<&String>) -> Vec<Command> {
    c.prepare_cached(
        "SELECT id, sess, COALESCE(full, arg, ''), done IS NULL OR done >= ?2 - 4 FROM tools
         WHERE ts BETWEEN ?1 AND ?2 AND tool IN ('Bash', 'run_command') AND (?3 = '' OR sess = ?3)
         ORDER BY ts DESC LIMIT 400",
    )
    .expect("prepare query")
    .query_map(
        params![
            started - COMMAND_MAY_RUN_SECS,
            started + 2,
            session.map_or("", String::as_str)
        ],
        |r| {
            Ok(Command {
                id: r.get(0)?,
                session: r.get(1)?,
                text: r.get(2)?,
                is_running: r.get(3)?,
            })
        },
    )
    .expect("run query")
    .map(|row| row.expect("decode query row"))
    .collect()
}

fn shares_an_argument(command: &str, args: &str) -> bool {
    args.split_whitespace()
        .skip(1)
        .filter(|a| a.len() >= MIN_MATCH_LEN && !a.starts_with('-'))
        .any(|a| command.contains(a))
}

fn names_program(command: &str, args: &str) -> bool {
    args.split_whitespace()
        .next()
        .and_then(|p| p.rsplit('/').next())
        .is_some_and(|program| {
            command
                .split(|ch: char| !ch.is_alphanumeric() && !"-_.".contains(ch))
                .any(|word| word == program)
        })
}

pub(crate) fn urls(command: &str) -> Vec<String> {
    let mut found: Vec<String> = vec![];
    for start in ["https://", "http://"] {
        for (at, _) in command.match_indices(start) {
            let url: String = command[at..]
                .chars()
                .take_while(|c| !c.is_whitespace() && !"'\"<>|`\\)".contains(*c))
                .collect();
            let url = url.trim_end_matches(['.', ',', ';']).to_string();
            let host = url.trim_start_matches(start);
            let here = ["127.0.0.1", "localhost", "[::1]"]
                .iter()
                .any(|h| host.starts_with(h));
            if !here && url.len() > start.len() && !found.contains(&url) {
                found.push(url);
            }
        }
    }
    found
}

fn asked_host(args: &str) -> Option<String> {
    let mut hosts: Vec<String> = urls(args)
        .iter()
        .filter_map(|u| u.split(['/', '?', '#']).nth(2))
        .map(|h| h.rsplit('@').next().unwrap_or(h))
        .map(|h| h.split(':').next().unwrap_or(h).to_lowercase())
        .filter(|h| {
            h.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '.' || c == '-')
        })
        .collect();
    hosts.dedup();
    (hosts.len() == 1).then(|| hosts.remove(0))
}

fn downloaded_from(program: &str, command: &str) -> Option<String> {
    let program = program.split_whitespace().next()?.rsplit('/').next()?;
    DOWNLOADERS
        .contains(&program)
        .then(|| asked_host(command))
        .flatten()
}

fn address(connection: &str) -> Option<(&str, &str)> {
    let (_, remote) = connection.split_once("<->")?;
    let (ip, port) = if remote.matches(':').count() > 1 {
        remote.rsplit_once('.')?
    } else {
        remote.rsplit_once(':')?
    };
    (ip != "*").then_some((ip, port))
}

pub(crate) fn is_outside(connection: &str) -> bool {
    address(connection).is_some_and(|(ip, _)| !is_private(ip))
}

pub(crate) fn save(
    c: &Connection,
    family: &Family,
    causes: &mut Causes,
    seen: &Seen<'_>,
    now: i64,
) {
    let Some((ip, port)) = address(seen.connection) else {
        return;
    };
    let pid: i64 = seen
        .process
        .rsplit_once('.')
        .and_then(|(_, p)| p.parse().ok())
        .unwrap_or(0);
    let local = is_private(ip);
    let fixed_port = port.parse::<u32>().is_ok_and(|p| p < FIRST_TEMPORARY_PORT);
    let port = if local && !fixed_port { "" } else { port };
    let key = if local {
        format!("{} {ip} {port}", seen.label)
    } else {
        format!("{} {}", seen.process, seen.connection)
    };
    if local && seen.received + seen.sent == 0 {
        return;
    }
    let before = (local || seen.continues)
        .then(|| latest_part(c, &key))
        .flatten();
    let host = before.as_ref().map_or_else(String::new, |b| b.host.clone());
    let host = if host.is_empty() && !local {
        family
            .running
            .get(&pid)
            .and_then(|p| downloaded_from(&p.args, &p.args))
            .unwrap_or_default()
    } else {
        host
    };
    let this_hour = before.as_ref().filter(|b| b.hour == now / 3600);
    let id = if let Some(part) = this_hour {
        c.prepare_cached(
            "UPDATE conn SET last_ts = ?, din = din + ?, dout = dout + ? WHERE id = ?",
        )
        .expect("prepare query")
        .execute(params![now, seen.received, seen.sent, part.id])
        .expect("write to database");
        part.id
    } else {
        c.prepare_cached(
            "INSERT INTO conn(k, proc, pid, ip, port, host, local, first_ts, last_ts, din, dout)
             VALUES(?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?8, ?9, ?10)",
        )
        .expect("prepare query")
        .execute(params![
            key,
            seen.label,
            pid,
            ip,
            port,
            host,
            local,
            now,
            seen.received,
            seen.sent
        ])
        .expect("write to database");
        let id = c.last_insert_rowid();
        if let Some(part) = &before {
            c.prepare_cached("UPDATE conn SET (sess, cause, sure) = (SELECT sess, cause, sure FROM conn WHERE id = ?) WHERE id = ?")
                .expect("prepare query")
                .execute([part.id, id])
                .expect("write to database");
        }
        id
    };
    if local || before.is_some() {
        return;
    }
    let starter = if family.running.contains_key(&pid) {
        family.starter(pid, now)
    } else {
        Some(Starter {
            session: None,
            args: crate::net::proc_name(seen.process),
            started: now,
            is_gone: true,
        })
    };
    if let Some(starter) = starter {
        let origin = starter.origin(c);
        if let Some(origin) = &origin {
            write_origin(c, id, origin);
        }
        if !starter.args.is_empty() && origin.is_none_or(|o| o.command.is_empty()) {
            causes.waiting.push(Waiting {
                row: id,
                starter,
                until: now + COMMAND_SHOWS_UP_SECS,
            });
        }
    }
}

struct Part {
    id: i64,
    hour: i64,
    host: String,
}

fn latest_part(c: &Connection, key: &str) -> Option<Part> {
    c.prepare_cached(
        "SELECT id, first_ts / 3600, host FROM conn WHERE k = ? ORDER BY id DESC LIMIT 1",
    )
    .expect("prepare query")
    .query_row([key], |r| {
        Ok(Part {
            id: r.get(0)?,
            hour: r.get(1)?,
            host: r.get(2)?,
        })
    })
    .ok()
}

pub(crate) fn name(c: &Connection, ip: &str, host: &str) {
    if ip == host {
        return;
    }
    c.prepare_cached("UPDATE conn SET host = ? WHERE ip = ? AND host = ''")
        .expect("prepare query")
        .execute([host, ip])
        .expect("write to database");
}

pub(crate) fn unnamed(c: &Connection, limit: usize) -> Vec<String> {
    c.prepare(
        "SELECT ip FROM conn WHERE host = '' AND NOT local AND ip NOT IN (SELECT ip FROM rdns)
         GROUP BY ip ORDER BY SUM(din + dout) DESC LIMIT ?",
    )
    .expect("prepare query")
    .query_map([i64::try_from(limit).unwrap_or(0)], |r| r.get(0))
    .expect("run query")
    .flatten()
    .collect()
}

pub(crate) fn prune(c: &Connection, now: i64) {
    let text_from = now - KEEP_TEXT_DAYS * 86400;
    c.execute(
        "DELETE FROM conn WHERE last_ts < ?",
        [now - KEEP_DAYS * 86400],
    )
    .expect("write to database");
    let prompts = c
        .execute("DELETE FROM prompts WHERE ts < ?", [text_from])
        .expect("write to database");
    let commands = c
        .execute(
            "UPDATE tools SET full = NULL, arg = NULL, msg = NULL
             WHERE ts < ? AND COALESCE(full, arg, msg) IS NOT NULL",
            [text_from],
        )
        .expect("write to database");
    if prompts + commands > 0 && c.is_autocommit() {
        crate::db::empty_journal(c);
    }
}

pub(crate) fn network(host: &str) -> &'static str {
    const NAMES: [(&str, &str); 16] = [
        ("anthropic.com", "Anthropic"),
        ("claude.ai", "Anthropic"),
        ("github.com", "GitHub"),
        ("akamai", "Akamai"),
        ("cloudfront.net", "Amazon CloudFront"),
        ("amazonaws.com", "Amazon AWS"),
        ("googleusercontent.com", "Google Cloud"),
        ("1e100.net", "Google"),
        ("google", "Google"),
        ("yahoo", "Yahoo"),
        ("discord", "Discord"),
        ("apple", "Apple"),
        ("icloud", "Apple"),
        ("huggingface.co", "Hugging Face"),
        ("wikimedia.org", "Wikimedia"),
        ("tailscale", "Tailscale"),
    ];
    const PREFIXES: [(&str, &str); 24] = [
        ("2607:6bc0:", "Anthropic"),
        ("160.79.104.", "Anthropic"),
        ("151.101.", "Fastly"),
        ("146.75.", "Fastly"),
        ("2a04:4e42:", "Fastly"),
        ("2600:9000:", "Amazon CloudFront"),
        ("2606:4700:", "Cloudflare"),
        ("2a06:98c", "Cloudflare"),
        ("188.114.9", "Cloudflare"),
        ("162.159.", "Cloudflare"),
        ("104.16.", "Cloudflare"),
        ("104.17.", "Cloudflare"),
        ("104.18.", "Cloudflare"),
        ("2603:10", "Microsoft"),
        ("13.107.", "Microsoft"),
        ("20.250.", "Microsoft"),
        ("40.79.", "Microsoft"),
        ("2001:4860:", "Google"),
        ("2a00:1450:", "Google"),
        ("2600:1901:", "Google Cloud"),
        ("2606:50c0:", "GitHub"),
        ("2a05:d018:", "Amazon AWS"),
        ("2a01:b740:", "Apple"),
        ("17.", "Apple"),
    ];
    let numeric = host.parse::<std::net::IpAddr>().is_ok();
    let table: &[(&str, &str)] = if numeric { &PREFIXES } else { &NAMES };
    table
        .iter()
        .find(|(part, _)| {
            if numeric {
                host.starts_with(part)
            } else {
                host.contains(part)
            }
        })
        .map_or("", |(_, name)| name)
}
