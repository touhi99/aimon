use crate::db::{data_dir, home};
use crate::repos::workspace_repos;
use crate::shell::{out_of, par_map};
use crate::usage::{app_bundles, repo_of_app};
use chrono::Local;
use serde_json::{json, Value};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::io::{Read, Write};
use std::net::{SocketAddr, TcpStream};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

struct AgentInfo {
    label: String,
    kind: String,
    project: Option<String>,
    pid: Option<i64>,
    exit_status: i64,
    has_log: bool,
}

struct Listener {
    pid: i64,
    port: u16,
    proc_name: String,
    cwd: String,
}

struct ProbeResult {
    ok: bool,
    status_code: u16,
    latency_ms: u64,
    body: String,
}

fn http_get(port: u16, path: &str) -> Option<ProbeResult> {
    let addr = SocketAddr::from(([127, 0, 0, 1], port));
    let start = Instant::now();
    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(200)).ok()?;
    stream
        .set_read_timeout(Some(Duration::from_millis(240)))
        .ok();
    stream
        .set_write_timeout(Some(Duration::from_millis(200)))
        .ok();
    let req = format!("GET {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nConnection: close\r\n\r\n");
    if stream.write_all(req.as_bytes()).is_err() {
        return None;
    }
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    while buf.len() < 32768 {
        match stream.read(&mut chunk) {
            Ok(0) | Err(_) => break,
            Ok(n) => buf.extend_from_slice(&chunk[..n]),
        }
    }
    let latency_ms = u64::try_from(start.elapsed().as_millis()).unwrap_or(0);
    let raw = String::from_utf8_lossy(&buf).to_string();
    let status_code = raw
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|c| c.parse::<u16>().ok())
        .unwrap_or(0);
    let body = raw
        .split_once("\r\n\r\n")
        .map_or_else(String::new, |(_, b)| b.to_string());
    Some(ProbeResult {
        ok: (200..400).contains(&status_code),
        status_code,
        latency_ms,
        body,
    })
}

#[derive(Clone, Copy)]
enum ProbeMode {
    Single,
    Multi,
}

fn probe_service_port(port: u16, mode: ProbeMode) -> Option<ProbeResult> {
    let paths: &[&str] = match mode {
        ProbeMode::Multi => &["/api/manifest", "/api/health", "/health", "/"],
        ProbeMode::Single => &[
            "/api/health",
            "/health",
            "/api/ping",
            "/api/manifest",
            "/api/today",
            "/",
        ],
    };
    let mut last: Option<ProbeResult> = None;
    for path in paths {
        let Some(res) = http_get(port, path) else {
            return last;
        };
        if res.ok {
            return Some(res);
        }
        let code = res.status_code;
        last = Some(res);
        if code != 404 && code != 405 {
            break;
        }
    }
    last
}

fn launchd_state() -> HashMap<String, (Option<i64>, i64)> {
    out_of("launchctl", &["list"])
        .lines()
        .skip(1)
        .filter_map(|l| {
            let mut f = l.split('\t');
            let pid = f.next()?.parse().ok();
            let status = f.next()?.parse().unwrap_or(0);
            Some((f.next()?.to_string(), (pid, status)))
        })
        .collect()
}

fn ps_table() -> Vec<(i64, u64, String, String)> {
    out_of("ps", &["-Ao", "pid=,rss=,etime=,command="])
        .lines()
        .filter_map(|l| {
            let s = l.trim_start();
            let (pid_s, rest) = s.split_once(char::is_whitespace)?;
            let rest = rest.trim_start();
            let (rss_s, rest) = rest.split_once(char::is_whitespace)?;
            let rest = rest.trim_start();
            let (etime, cmd) = rest.split_once(char::is_whitespace)?;
            Some((
                pid_s.parse::<i64>().ok()?,
                rss_s.parse::<u64>().unwrap_or(0),
                etime.trim().to_string(),
                cmd.trim().to_string(),
            ))
        })
        .collect()
}

fn listeners() -> Vec<Listener> {
    let mut raw: Vec<(i64, String, u16)> = Vec::new();
    let mut pid: i64 = 0;
    let mut proc_name = String::new();
    for l in out_of("lsof", &["-nP", "-iTCP", "-sTCP:LISTEN", "-Fpcn"]).lines() {
        if let Some(p) = l.strip_prefix('p') {
            pid = p.parse().unwrap_or(0);
        } else if let Some(c) = l.strip_prefix('c') {
            proc_name = c.to_string();
        } else if let Some(port) = l
            .strip_prefix('n')
            .and_then(|n| n.rsplit(':').next())
            .and_then(|x| x.parse::<u16>().ok())
        {
            if pid > 0 {
                raw.push((pid, proc_name.clone(), port));
            }
        }
    }
    let mut seen: HashSet<(i64, u16)> = HashSet::new();
    raw.retain(|(p, _, port)| seen.insert((*p, *port)));
    if raw.is_empty() {
        return Vec::new();
    }
    let pids: Vec<String> = raw
        .iter()
        .map(|(p, _, _)| p.to_string())
        .collect::<HashSet<_>>()
        .into_iter()
        .collect();
    let mut cwds: HashMap<i64, String> = HashMap::new();
    let mut cur_pid: i64 = 0;
    for l in out_of("lsof", &["-a", "-d", "cwd", "-Fpn", "-p", &pids.join(",")]).lines() {
        if let Some(p) = l.strip_prefix('p') {
            cur_pid = p.parse().unwrap_or(0);
        } else if let Some(n) = l.strip_prefix('n') {
            if cur_pid > 0 {
                cwds.insert(cur_pid, n.to_string());
            }
        }
    }
    raw.into_iter()
        .map(|(p, name, port)| Listener {
            pid: p,
            port,
            proc_name: name,
            cwd: cwds.get(&p).cloned().unwrap_or_default(),
        })
        .collect()
}

fn load_agents(
    repos: &[(String, PathBuf, String)],
    state: &HashMap<String, (Option<i64>, i64)>,
) -> Vec<AgentInfo> {
    let Ok(rd) = fs::read_dir(home().join("Library/LaunchAgents")) else {
        return Vec::new();
    };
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
    let mut out = Vec::new();
    for d in parsed.into_iter().flatten() {
        let Some(label) = d["Label"].as_str() else {
            continue;
        };
        let prog = d["ProgramArguments"][0]
            .as_str()
            .or(d["Program"].as_str())
            .unwrap_or("");
        let wd = d["WorkingDirectory"].as_str().unwrap_or("");
        let project = repos
            .iter()
            .find(|(_, r, _)| {
                (!wd.is_empty() && Path::new(wd).starts_with(r))
                    || (!prog.is_empty() && Path::new(prog).starts_with(r))
            })
            .map(|(n, _, _)| n.clone());
        let is_dev = label.starts_with("dev.");
        if !is_dev && project.is_none() {
            continue;
        }
        let kind = if !d["KeepAlive"].is_null() && d["KeepAlive"] != false {
            "always"
        } else if !d["StartInterval"].is_null() || !d["StartCalendarInterval"].is_null() {
            "scheduled"
        } else {
            "on_demand"
        };
        let has_log = [&d["StandardOutPath"], &d["StandardErrorPath"]]
            .iter()
            .filter_map(|v| v.as_str())
            .any(|p| p != "/dev/null");
        let (pid, exit_status) = state.get(label).copied().unwrap_or((None, 0));
        out.push(AgentInfo {
            label: label.to_string(),
            kind: kind.to_string(),
            project,
            pid,
            exit_status,
            has_log,
        });
    }
    out
}

fn title_case(id: &str) -> String {
    match id {
        "omlx" => "oMLX".into(),
        "ollama" => "Ollama".into(),
        "lmstudio" => "LM Studio".into(),
        "aimon" => "AI Monitor".into(),
        _ => id
            .split(['-', '_'])
            .filter(|part| !part.is_empty())
            .map(|part| {
                let mut chars = part.chars();
                chars.next().map_or_else(String::new, |c| {
                    let mut out: String = c.to_uppercase().collect();
                    out.push_str(chars.as_str());
                    out
                })
            })
            .collect::<Vec<_>>()
            .join(" "),
    }
}

fn slug(s: &str) -> String {
    s.to_lowercase()
        .replace(' ', "-")
        .trim_end_matches(".app")
        .to_string()
}

fn app_runtime_hint(app_key: &str) -> (bool, bool, Option<String>) {
    let base = home().join(format!(".{app_key}"));
    if !base.is_dir() {
        return (false, false, None);
    }
    let run_dir = base.join("run");
    let has_sock = fs::read_dir(&run_dir)
        .into_iter()
        .flatten()
        .flatten()
        .any(|e| e.path().extension().is_some_and(|x| x == "sock"));
    let stopped = base.join("STOP").exists();
    let phase = fs::read_to_string(run_dir.join("status.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .and_then(|v| v["phase"].as_str().map(String::from));
    (has_sock, stopped, phase)
}

fn parse_manifest_meta(body: &str) -> Option<(String, Option<String>)> {
    let start = body.find('{')?;
    let end = body.rfind('}')?;
    if start > end {
        return None;
    }
    let v = serde_json::from_str::<Value>(&body[start..=end]).ok()?;
    let id = v["service"]
        .as_str()
        .or_else(|| v["id"].as_str())
        .or_else(|| v["app"].as_str())
        .or_else(|| v["name"].as_str())
        .map(slug)?;
    let display = v["name"].as_str().map(String::from);
    Some((id, display))
}

fn infer_agent_id(label: &str, project: Option<&str>) -> String {
    let parts: Vec<&str> = label.split('.').collect();
    if parts.len() >= 2 && matches!(parts[0], "dev" | "com" | "org" | "io" | "local") {
        let mid = parts[1].to_lowercase();
        if !matches!(mid.as_str(), "agents" | "local" | "app") {
            return mid;
        }
    }
    project.map_or_else(|| slug(label), slug)
}

fn loopback_url(port: u16) -> String {
    format!("http:\x2f\x2f127.0.0.1:{port}")
}

fn load_config_deps(cfg: &Value) -> HashMap<String, Vec<String>> {
    let mut out = HashMap::new();
    if let Some(obj) = cfg["deps"].as_object() {
        for (k, v) in obj {
            let list: Vec<String> = v
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|x| x.as_str().map(String::from))
                .collect();
            if !list.is_empty() {
                out.insert(k.clone(), list);
            }
        }
    }
    out
}

fn infer_dependencies(nodes: &mut [Value], cfg_deps: &HashMap<String, Vec<String>>) {
    let mut by_project: HashMap<String, Vec<String>> = HashMap::new();
    let mut by_label: HashMap<String, Vec<String>> = HashMap::new();
    let mut all_ids: HashSet<String> = HashSet::new();
    let mut infra_ids: HashSet<String> = HashSet::new();

    for n in nodes.iter() {
        let Some(id) = n["id"].as_str() else {
            continue;
        };
        all_ids.insert(id.to_string());
        let group = n["group"].as_str().unwrap_or("");
        if group == "infra" {
            infra_ids.insert(id.to_string());
        }
        if matches!(group, "service" | "tool") {
            if let Some(proj) = n["project"].as_str() {
                by_project
                    .entry(proj.to_lowercase())
                    .or_default()
                    .push(id.to_string());
            }
            if let Some(label) = n["label"].as_str() {
                by_label
                    .entry(label.to_string())
                    .or_default()
                    .push(id.to_string());
            }
        }
    }

    for n in nodes.iter_mut() {
        let Some(id) = n["id"].as_str().map(String::from) else {
            continue;
        };
        let group = n["group"].as_str().unwrap_or("").to_string();
        let project = n["project"].as_str().map(str::to_lowercase);
        let label = n["label"].as_str().map(String::from);
        let mut deps: Vec<String> = cfg_deps.get(&id).cloned().unwrap_or_default();

        if group == "app" {
            let stem = id.strip_prefix("app:").unwrap_or(&id);
            if all_ids.contains(stem) {
                deps.push(stem.to_string());
            }
            if let Some(proj) = &project {
                if let Some(svcs) = by_project.get(proj) {
                    deps.extend(svcs.iter().cloned());
                }
                let root_word = proj.split_whitespace().next().unwrap_or("");
                if !root_word.is_empty() && all_ids.contains(root_word) {
                    deps.push(root_word.to_string());
                }
            }
            if id == "app:aimon" && all_ids.contains("backtrail") {
                deps.push("backtrail".into());
            }
        } else if group == "service" {
            if let Some(lbl) = &label {
                if let Some(siblings) = by_label.get(lbl) {
                    if siblings.len() > 1 {
                        let first_word = project
                            .as_deref()
                            .and_then(|p| p.split_whitespace().next())
                            .unwrap_or("");
                        if id == first_word {
                            for sib in siblings {
                                if sib != &id {
                                    deps.push(sib.clone());
                                }
                            }
                        }
                    }
                }
            }
            if id == "backtrail" && infra_ids.contains("ollama") {
                deps.push("ollama".into());
            }
        }

        deps.retain(|d| d != &id && all_ids.contains(d));
        deps.sort();
        deps.dedup();
        n["depends_on"] = json!(deps);
    }
}

#[expect(
    clippy::too_many_lines,
    reason = "top-level collector assembling one JSON payload"
)]
pub(crate) fn report() {
    let now = Local::now().timestamp();
    let (ws, repos) = workspace_repos();
    let cfg = fs::read_to_string(data_dir().join("config.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .unwrap_or(Value::Null);
    let cfg_deps = load_config_deps(&cfg);
    let state = launchd_state();
    let procs = ps_table();
    let all_listeners = listeners();
    let agents = load_agents(&repos, &state);

    let proc_by_pid: HashMap<i64, (u64, &str, &str)> = procs
        .iter()
        .map(|(pid, rss, etime, cmd)| (*pid, (*rss, etime.as_str(), cmd.as_str())))
        .collect();
    let mut ports_by_pid: HashMap<i64, Vec<&Listener>> = HashMap::new();
    for l in &all_listeners {
        ports_by_pid.entry(l.pid).or_default().push(l);
    }

    let mut nodes: Vec<Value> = Vec::new();
    let mut claimed_ports: HashSet<u16> = HashSet::new();

    let infra_specs: [(&str, &str, u16, &str); 3] = [
        ("omlx", "oMLX", 8010, "/v1/models"),
        ("ollama", "Ollama", 11434, "/api/tags"),
        ("lmstudio", "LM Studio", 1234, "/v1/models"),
    ];
    let infra_probes = par_map(&infra_specs, |(_, _, port, path)| http_get(*port, path));
    for ((id, name, port, _), probe) in infra_specs.iter().zip(infra_probes) {
        let listener = all_listeners.iter().find(|l| l.port == *port);
        let up = probe.as_ref().is_some_and(|p| p.ok) || listener.is_some();
        if up {
            claimed_ports.insert(*port);
        }
        let model_count = probe.as_ref().and_then(|p| {
            serde_json::from_str::<Value>(&p.body).ok().and_then(|v| {
                v["data"]
                    .as_array()
                    .or_else(|| v["models"].as_array())
                    .map(Vec::len)
            })
        });
        let detail = if let Some(p) = &probe {
            match model_count {
                Some(n) if n > 0 => format!(
                    ":{port} · {n} model{} · {}ms",
                    if n == 1 { "" } else { "s" },
                    p.latency_ms
                ),
                _ => format!(":{port} · {}ms", p.latency_ms),
            }
        } else if listener.is_some() {
            format!(":{port} listening")
        } else {
            format!(":{port} offline")
        };
        let pid = listener.map(|l| l.pid);
        let mem_mb = pid
            .and_then(|p| proc_by_pid.get(&p))
            .map(|(rss, _, _)| *rss / 1024);
        nodes.push(json!({
            "id": id,
            "name": name,
            "group": "infra",
            "kind": "infra",
            "status": if up { "up" } else { "idle" },
            "port": port,
            "ports": [port],
            "url": loopback_url(*port),
            "health": probe.as_ref().map(|p| if p.ok { "ok" } else { "fail" }),
            "latency_ms": probe.as_ref().map(|p| p.latency_ms),
            "label": Value::Null,
            "pid": pid,
            "mem_mb": mem_mb,
            "app_path": Value::Null,
            "project": Value::Null,
            "detail": detail,
            "depends_on": [],
        }));
    }

    let mut service_probe_targets: Vec<(usize, u16, ProbeMode)> = Vec::new();
    let mut pending_agents: Vec<&AgentInfo> = Vec::new();
    for ag in &agents {
        if ag.label == "dev.aimon.app" {
            continue;
        }
        let is_helper = ag.label.ends_with(".keepawake")
            || ag.label.ends_with(".backup")
            || ag.label.ends_with(".app-install");
        let agent_ports: Vec<u16> =
            ag.pid
                .and_then(|p| ports_by_pid.get(&p))
                .map_or_default(|ls| {
                    let mut ps: Vec<u16> = ls.iter().map(|l| l.port).collect();
                    ps.sort_unstable();
                    ps.dedup();
                    ps
                });
        if is_helper && ag.exit_status == 0 {
            continue;
        }
        let idx = pending_agents.len();
        pending_agents.push(ag);
        let mode = if agent_ports.len() > 1 {
            ProbeMode::Multi
        } else {
            ProbeMode::Single
        };
        for port in agent_ports {
            claimed_ports.insert(port);
            service_probe_targets.push((idx, port, mode));
        }
    }

    let svc_probes = par_map(&service_probe_targets, |(_, port, mode)| {
        probe_service_port(*port, *mode)
    });
    let mut probes_by_agent: HashMap<usize, Vec<(u16, Option<ProbeResult>)>> = HashMap::new();
    for ((idx, port, _), res) in service_probe_targets.into_iter().zip(svc_probes) {
        probes_by_agent.entry(idx).or_default().push((port, res));
    }

    for (idx, ag) in pending_agents.into_iter().enumerate() {
        let probed = probes_by_agent.remove(&idx).unwrap_or_default();
        let mem_mb = ag
            .pid
            .and_then(|p| proc_by_pid.get(&p))
            .map(|(rss, _, _)| *rss / 1024);
        let uptime = ag
            .pid
            .and_then(|p| proc_by_pid.get(&p))
            .map(|(_, e, _)| (*e).to_string());
        if probed.len() > 1 {
            for (port, res) in probed {
                let (id, display) = res
                    .as_ref()
                    .and_then(|r| parse_manifest_meta(&r.body))
                    .unwrap_or_else(|| (format!("svc-{port}"), None));
                let ok = res.as_ref().is_some_and(|r| r.ok);
                let lat = res.as_ref().map(|r| r.latency_ms);
                let detail = match lat {
                    Some(ms) => format!(":{port} · {ms}ms · {}", ag.label),
                    None => format!(":{port} · {}", ag.label),
                };
                nodes.push(json!({
                    "id": id,
                    "name": display.unwrap_or_else(|| title_case(&id)),
                    "group": "service",
                    "kind": ag.kind,
                    "status": if ok { "up" } else { "degraded" },
                    "port": port,
                    "ports": [port],
                    "url": loopback_url(port),
                    "health": if ok { "ok" } else { "fail" },
                    "latency_ms": lat,
                    "label": if ag.has_log { Value::String(ag.label.clone()) } else { Value::Null },
                    "pid": ag.pid,
                    "mem_mb": mem_mb,
                    "uptime": uptime,
                    "app_path": Value::Null,
                    "project": ag.project,
                    "detail": detail,
                    "depends_on": [],
                }));
            }
            continue;
        }

        let id = infer_agent_id(&ag.label, ag.project.as_deref());
        let (port, res) = probed
            .into_iter()
            .next()
            .map_or((None, None), |(p, r)| (Some(p), r));
        let status = if ag.pid.is_some() {
            if res.as_ref().is_some_and(|r| !r.ok) {
                "degraded"
            } else {
                "up"
            }
        } else if ag.kind == "always" || ag.exit_status != 0 {
            "down"
        } else {
            "idle"
        };
        let detail = match (port, &res, status) {
            (Some(p), Some(r), _) if r.ok => format!(":{p} · {}ms", r.latency_ms),
            (Some(p), Some(_), _) => format!(":{p} · health check failed"),
            (Some(p), None, _) => format!(":{p} listening"),
            (None, _, "down") => {
                if ag.exit_status != 0 {
                    format!("stopped (exit {})", ag.exit_status)
                } else {
                    "stopped".into()
                }
            }
            (None, _, "idle") => format!("{} · standby", ag.kind.replace('_', " ")),
            _ => ag.label.clone(),
        };
        let url = port.map(loopback_url);
        let group = if ag.kind == "always" {
            "service"
        } else {
            "tool"
        };
        nodes.push(json!({
            "id": id,
            "name": title_case(&id),
            "group": group,
            "kind": ag.kind,
            "status": status,
            "port": port,
            "ports": port.map_or_else(Vec::new, |p| vec![p]),
            "url": url,
            "health": res.as_ref().map(|r| if r.ok { "ok" } else { "fail" }),
            "latency_ms": res.as_ref().map(|r| r.latency_ms),
            "label": if ag.has_log { Value::String(ag.label.clone()) } else { Value::Null },
            "pid": ag.pid,
            "mem_mb": mem_mb,
            "uptime": uptime,
            "app_path": Value::Null,
            "project": ag.project,
            "detail": detail,
            "depends_on": [],
        }));
    }

    let dev_listeners: Vec<&Listener> = all_listeners
        .iter()
        .filter(|l| !claimed_ports.contains(&l.port))
        .filter(|l| {
            let p = l.proc_name.to_lowercase();
            let internal_cli = matches!(p.as_str(), "agy" | "claude" | "codex")
                || p.starts_with("language_server");
            !internal_cli && l.port < 49152
        })
        .filter(|l| {
            !l.cwd.is_empty()
                && (repos
                    .iter()
                    .any(|(_, r, _)| Path::new(&l.cwd).starts_with(r))
                    || ws
                        .as_ref()
                        .is_some_and(|w| Path::new(&l.cwd).starts_with(w)))
        })
        .collect();
    let dev_probes = par_map(&dev_listeners, |l| {
        probe_service_port(l.port, ProbeMode::Single)
    });
    for (l, res) in dev_listeners.into_iter().zip(dev_probes) {
        claimed_ports.insert(l.port);
        let proj = repos
            .iter()
            .find(|(_, r, _)| Path::new(&l.cwd).starts_with(r))
            .map(|(n, _, _)| n.clone());
        let id = proj
            .as_deref()
            .map_or_else(|| format!("port-{}", l.port), slug);
        let mem_mb = proc_by_pid.get(&l.pid).map(|(rss, _, _)| *rss / 1024);
        let uptime = proc_by_pid.get(&l.pid).map(|(_, e, _)| (*e).to_string());
        let lat = res.as_ref().map(|r| r.latency_ms);
        let detail = match lat {
            Some(ms) => format!(":{} · {} · {ms}ms", l.port, l.proc_name),
            None => format!(":{} · {}", l.port, l.proc_name),
        };
        nodes.push(json!({
            "id": format!("dev:{id}:{}", l.port),
            "name": proj.clone().unwrap_or_else(|| title_case(&l.proc_name)),
            "group": "tool",
            "kind": "on_demand",
            "status": "up",
            "port": l.port,
            "ports": [l.port],
            "url": loopback_url(l.port),
            "health": res.as_ref().map(|r| if r.ok { "ok" } else { "fail" }),
            "latency_ms": lat,
            "label": Value::Null,
            "pid": l.pid,
            "mem_mb": mem_mb,
            "uptime": uptime,
            "app_path": Value::Null,
            "project": proj,
            "detail": detail,
            "depends_on": [],
        }));
    }

    if let Some(ws_path) = &ws {
        let mut seen_apps: HashSet<String> = HashSet::new();
        for bundle in app_bundles(&repos) {
            let Some(repo_idx) = repo_of_app(&bundle, &repos, ws_path, &cfg["apps"]) else {
                continue;
            };
            let Some(stem) = bundle.file_stem().map(|s| s.to_string_lossy().to_string()) else {
                continue;
            };
            let app_key = stem.to_lowercase();
            if !seen_apps.insert(app_key.clone()) {
                continue;
            }
            let app_id = format!("app:{app_key}");
            let bundle_str = bundle.to_string_lossy().to_string();
            let marker = format!("{stem}.app/Contents/MacOS/");
            let running = procs.iter().find(|(_, _, _, cmd)| cmd.contains(&marker));
            let pid = running.map(|(p, _, _, _)| *p);
            let mem_mb = running.map(|(_, rss, _, _)| *rss / 1024);
            let uptime = running.map(|(_, _, e, _)| e.clone());
            let mut status = if pid.is_some() { "up" } else { "idle" };
            let mut detail = if let Some(u) = &uptime {
                format!("desktop app · up {u}")
            } else {
                "desktop app · not open".into()
            };
            let mut label: Option<String> = None;
            if app_key == "aimon" {
                label = Some("dev.aimon.app".into());
                detail = if let Some(u) = &uptime {
                    format!("menu bar · up {u}")
                } else {
                    "menu bar".into()
                };
            } else {
                let (has_sock, kill_stop, phase) = app_runtime_hint(&app_key);
                if kill_stop {
                    status = "degraded";
                    detail = "STOP kill-switch active".into();
                } else if pid.is_some() && (has_sock || phase.is_some()) {
                    detail = match (has_sock, phase) {
                        (true, Some(ph)) => format!("menu bar · {ph} · socket ok"),
                        (true, None) => "menu bar · socket ok".into(),
                        (false, Some(ph)) => format!("desktop app · {ph}"),
                        (false, None) => detail,
                    };
                }
            }
            let project = repos[repo_idx].0.clone();
            nodes.push(json!({
                "id": app_id,
                "name": stem,
                "group": "app",
                "kind": "desktop",
                "status": status,
                "port": Value::Null,
                "ports": [],
                "url": Value::Null,
                "health": Value::Null,
                "latency_ms": Value::Null,
                "label": label,
                "pid": pid,
                "mem_mb": mem_mb,
                "uptime": uptime,
                "app_path": bundle_str,
                "project": project,
                "detail": detail,
                "depends_on": [],
            }));
        }
    }

    infer_dependencies(&mut nodes, &cfg_deps);

    let status_rank = |s: &str| match s {
        "down" => 0,
        "degraded" => 1,
        "up" => 2,
        _ => 3,
    };
    let group_rank = |g: &str| match g {
        "app" => 0,
        "service" => 1,
        "tool" => 2,
        _ => 3,
    };
    nodes.sort_by_key(|n| {
        (
            group_rank(n["group"].as_str().unwrap_or("")),
            status_rank(n["status"].as_str().unwrap_or("")),
            n["name"].as_str().unwrap_or("").to_lowercase(),
        )
    });

    let up = nodes.iter().filter(|n| n["status"] == "up").count();
    let down = nodes.iter().filter(|n| n["status"] == "down").count();
    let degraded = nodes.iter().filter(|n| n["status"] == "degraded").count();
    let idle = nodes.iter().filter(|n| n["status"] == "idle").count();
    let infra_up = nodes
        .iter()
        .filter(|n| n["group"] == "infra" && n["status"] == "up")
        .count();

    println!(
        "{}",
        json!({
            "generated": now,
            "nodes": nodes,
            "summary": {
                "up": up,
                "down": down,
                "degraded": degraded,
                "idle": idle,
                "infra_up": infra_up,
            }
        })
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_manifest_ids() {
        let meta = parse_manifest_meta(r#"{"id":"Demo","name":"Demo Service"}"#);
        assert_eq!(meta, Some(("demo".into(), Some("Demo Service".into()))));
        assert_eq!(
            parse_manifest_meta(r#"{"app":"sample-app"}"#),
            Some(("sample-app".into(), None))
        );
        assert_eq!(parse_manifest_meta("not json"), None);
        assert_eq!(parse_manifest_meta("}{"), None);
    }

    #[test]
    fn infers_agent_ids() {
        assert_eq!(infer_agent_id("dev.backtrail.serve", None), "backtrail");
        assert_eq!(infer_agent_id("com.sample.server", None), "sample");
        assert_eq!(infer_agent_id("dev.finder-svc.serve", None), "finder-svc");
    }
}
