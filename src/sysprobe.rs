use crate::db::home;
use crate::shell::{out_of, par_map};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::os::unix::fs::MetadataExt;
use std::path::PathBuf;

pub(crate) struct Listener {
    pub(crate) pid: i64,
    pub(crate) port: u16,
    pub(crate) proc_name: String,
    pub(crate) cwd: String,
}

pub(crate) struct ProcEntry {
    pub(crate) pid: i64,
    pub(crate) rss: u64,
    pub(crate) etime: String,
    pub(crate) cmd: String,
}

pub(crate) struct SysProbe {
    pub(crate) launchd: LaunchdJobs,
    pub(crate) procs: Vec<ProcEntry>,
    pub(crate) listeners: Vec<Listener>,
    pub(crate) plists: Vec<Value>,
}

impl SysProbe {
    pub(crate) fn collect() -> Self {
        std::thread::scope(|s| {
            let h_launchd = s.spawn(launchd_state);
            let h_procs = s.spawn(ps_table);
            let h_listeners = s.spawn(listeners);
            let plists = launch_agent_plists();
            Self {
                launchd: h_launchd.join().expect("launchd probe thread"),
                procs: h_procs.join().expect("ps probe thread"),
                listeners: h_listeners.join().expect("lsof probe thread"),
                plists,
            }
        })
    }
}

type LaunchdJobs = HashMap<String, (Option<i64>, i64)>;

pub(crate) fn launchd_state() -> LaunchdJobs {
    let listed: LaunchdJobs = out_of("launchctl", &["list"])
        .lines()
        .skip(1)
        .filter_map(launchd_job)
        .collect();
    if listed.is_empty() {
        printed_launchd_state()
    } else {
        listed
    }
}

fn printed_launchd_state() -> LaunchdJobs {
    let Ok(owner) = fs::metadata(home()) else {
        return HashMap::new();
    };
    out_of("launchctl", &["print", &format!("gui/{}", owner.uid())])
        .lines()
        .skip_while(|l| *l != "\tservices = {")
        .skip(1)
        .take_while(|l| *l != "\t}")
        .filter_map(launchd_job)
        .collect()
}

fn launchd_job(line: &str) -> Option<(String, (Option<i64>, i64))> {
    let mut f = line.split_whitespace();
    let pid = f.next()?.parse().ok().filter(|pid| *pid != 0);
    let status = f.next()?.parse().unwrap_or(0);
    Some((f.collect::<Vec<_>>().join(" "), (pid, status)))
}

pub(crate) fn ps_table() -> Vec<ProcEntry> {
    out_of("ps", &["-Ao", "pid=,rss=,etime=,command="])
        .lines()
        .filter_map(|l| {
            let s = l.trim_start();
            let (pid_s, rest) = s.split_once(char::is_whitespace)?;
            let rest = rest.trim_start();
            let (rss_s, rest) = rest.split_once(char::is_whitespace)?;
            let rest = rest.trim_start();
            let (etime, cmd) = rest.split_once(char::is_whitespace)?;
            Some(ProcEntry {
                pid: pid_s.parse::<i64>().ok()?,
                rss: rss_s.parse::<u64>().unwrap_or(0),
                etime: etime.trim().to_string(),
                cmd: cmd.trim().to_string(),
            })
        })
        .collect()
}

pub(crate) fn listeners() -> Vec<Listener> {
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

pub(crate) fn launch_agent_plists() -> Vec<Value> {
    let Ok(rd) = fs::read_dir(home().join("Library/LaunchAgents")) else {
        return Vec::new();
    };
    let plists: Vec<PathBuf> = rd
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "plist"))
        .collect();
    par_map(&plists, |p| {
        serde_json::from_str::<Value>(&out_of(
            "plutil",
            &["-convert", "json", "-o", "-", &p.to_string_lossy()],
        ))
        .ok()
    })
    .into_iter()
    .flatten()
    .collect()
}
