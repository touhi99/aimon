use crate::db::{data_dir, home};
use chrono::Local;
use serde_json::Value;
use std::fs::{self};
use std::os::unix::fs::PermissionsExt;

pub(crate) fn option_on(key: &str) -> bool {
    fs::read_to_string(data_dir().join("config.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .is_some_and(|v| v[key].as_bool().unwrap_or(false))
}

fn option_explicitly_off(key: &str) -> bool {
    fs::read_to_string(data_dir().join("config.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .is_some_and(|v| v[key].as_bool() == Some(false))
}

pub(crate) const CONFIG_USAGE: &str =
    "usage: aimon config <claude_limits|agy_limits|ollama> <on|off>\n       aimon config workspace <folder>\n       aimon config scanner <executable|off> [hour]";

pub(crate) fn config_cmd(a: &[String]) {
    let (Some(k), Some(v)) = (a.get(2), a.get(3)) else {
        eprintln!("{CONFIG_USAGE}");
        return;
    };
    let path = data_dir().join("config.json");
    let mut cfg = fs::read_to_string(&path)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
        .filter(serde_json::Value::is_object)
        .unwrap_or(serde_json::json!({}));
    if k == "workspace" {
        let Ok(dir) =
            fs::canonicalize(v)
                .map_err(|_| ())
                .and_then(|d| if d.is_dir() { Ok(d) } else { Err(()) })
        else {
            eprintln!("{v} is not a folder");
            return;
        };
        cfg["workspace"] = serde_json::json!(dir.to_string_lossy());
        fs::write(&path, cfg.to_string()).ok();
        println!("workspace is {}", dir.display());
        return;
    }
    if k == "scanner" {
        if v == "off" {
            if let Some(obj) = cfg.as_object_mut() {
                obj.remove("scanner");
                obj.remove("scanner_hour");
            }
            fs::write(&path, cfg.to_string()).ok();
            println!("scanner is off");
            return;
        }
        let Ok(exe) = fs::canonicalize(v).map_err(|_| ()).and_then(|p| {
            let ok =
                p.is_file() && fs::metadata(&p).is_ok_and(|m| m.permissions().mode() & 0o111 != 0);
            if ok {
                Ok(p)
            } else {
                Err(())
            }
        }) else {
            eprintln!("{v} is not an executable file");
            return;
        };
        let hour = if let Some(h) = a.get(4) {
            let Some(parsed) = h.parse::<u32>().ok().filter(|&n| n < 24) else {
                eprintln!("hour must be 0..23");
                return;
            };
            cfg["scanner_hour"] = serde_json::json!(parsed);
            parsed
        } else {
            cfg["scanner_hour"]
                .as_u64()
                .and_then(|n| u32::try_from(n).ok())
                .filter(|&n| n < 24)
                .unwrap_or(9)
        };
        cfg["scanner"] = serde_json::json!(exe.to_string_lossy());
        fs::write(&path, cfg.to_string()).ok();
        println!("scanner is {} (daily at {hour:02}:00)", exe.display());
        return;
    }
    if !["claude_limits", "agy_limits", "ollama"].contains(&k.as_str())
        || !["on", "off"].contains(&v.as_str())
    {
        eprintln!("{CONFIG_USAGE}");
        return;
    }
    cfg[k.as_str()] = serde_json::json!(v == "on");
    fs::write(&path, cfg.to_string()).ok();
    fs::remove_file(data_dir().join(match k.as_str() {
        "ollama" => "ollama.json",
        "agy_limits" => "agy_limits.json",
        _ => "limits.json",
    }))
    .ok();
    fs::remove_file(data_dir().join("agy_limits_backoff")).ok();
    fs::remove_file(data_dir().join("no_keychain")).ok();
    println!("{k} is {v}");
}

pub(crate) fn fetch_limits() -> Value {
    use serde_json::json;
    if !option_on("claude_limits") {
        return json!({"source": "off"});
    }
    let cache = data_dir().join("limits.json");
    let now = Local::now().timestamp();
    let last: Option<Value> = fs::read_to_string(&cache)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok());
    if let Some(v) = &last {
        if v["fetched"].as_i64().is_some_and(|f| now - f < 300) && v["source"] == "live" {
            return v.clone();
        }
    }
    let backoff = data_dir().join("limits_backoff");
    let backing_off = fs::metadata(&backoff)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|e| e.as_secs() < 300);
    let marker = data_dir().join("no_keychain");
    let skip = fs::metadata(&marker)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|e| e.as_secs() < 86400);
    let live = (|| -> Option<Value> {
        if skip || backing_off {
            return None;
        }
        let o = std::process::Command::new("security")
            .args([
                "find-generic-password",
                "-s",
                "Claude Code-credentials",
                "-w",
            ])
            .output()
            .ok()?;
        if !o.status.success() {
            fs::write(&marker, "").ok();
            return None;
        }
        let cred: Value = serde_json::from_slice(&o.stdout).ok()?;
        let tok = cred["claudeAiOauth"]["accessToken"].as_str()?.to_string();
        let o = std::process::Command::new("curl")
            .args([
                "-s",
                "-m",
                "8",
                "https://api.anthropic.com/api/oauth/usage",
                "-H",
                &format!("Authorization: Bearer {tok}"),
                "-H",
                "anthropic-beta: oauth-2025-04-20",
            ])
            .output()
            .ok()?;
        let u: Value = serde_json::from_slice(&o.stdout).ok()?;
        u.get("five_hour")?;
        Some(u)
    })();
    if live.is_none() && !skip && !backing_off {
        fs::write(&backoff, "").ok();
    }
    let (u, source, fetched) = match live {
        Some(u) => (u, "live", now),
        None if let Some(mut v) = last => {
            v["source"] = json!("stale");
            return drop_reset_windows(v, now);
        }
        None => {
            let cj = fs::read_to_string(home().join(".claude.json"))
                .ok()
                .and_then(|t| serde_json::from_str::<Value>(&t).ok());
            match cj.as_ref().and_then(|v| v.get("cachedUsageUtilization")) {
                Some(c) => (
                    c["utilization"].clone(),
                    "stale",
                    c["fetchedAtMs"].as_i64().unwrap_or(0) / 1000,
                ),
                None => return json!({"source": "none"}),
            }
        }
    };
    let pick = |k: &str| json!({"pct": u[k]["utilization"], "resets_at": u[k]["resets_at"]});
    let out = json!({"source": source, "fetched": fetched, "session": pick("five_hour"), "weekly": pick("seven_day"),
        "weekly_sonnet": if u["seven_day_sonnet"].is_null() { Value::Null } else { pick("seven_day_sonnet") },
        "weekly_opus": if u["seven_day_opus"].is_null() { Value::Null } else { pick("seven_day_opus") }});
    if source == "live" {
        fs::write(&cache, out.to_string()).ok();
    }
    drop_reset_windows(out, now)
}

pub(crate) fn drop_reset_windows(mut v: Value, now: i64) -> Value {
    for k in ["session", "weekly", "weekly_sonnet", "weekly_opus"] {
        let past = v[k]["resets_at"]
            .as_str()
            .and_then(|t| chrono::DateTime::parse_from_rfc3339(t).ok())
            .is_some_and(|t| t.timestamp() < now);
        if past {
            v[k] = Value::Null;
        }
    }
    v
}

pub(crate) fn ed25519_seed(pem: &str) -> Option<[u8; 32]> {
    fn string(b: &[u8]) -> Option<(&[u8], &[u8])> {
        let n = u32::from_be_bytes(b.get(..4)?.try_into().ok()?) as usize;
        Some((b.get(4..4 + n)?, b.get(4 + n..)?))
    }
    use base64::{engine::general_purpose::STANDARD as B64, Engine};
    let body: String = pem.lines().filter(|l| !l.starts_with("-----")).collect();
    let raw = B64.decode(body.trim()).ok()?;
    let rest = raw.strip_prefix(b"openssh-key-v1\0")?;
    let (cipher, rest) = string(rest)?;
    if cipher != b"none" {
        return None;
    }
    let (_kdf, rest) = string(rest)?;
    let (_kdfopts, rest) = string(rest)?;
    let rest = rest.get(4..)?;
    let (_pubkey, rest) = string(rest)?;
    let (private, _) = string(rest)?;
    let p = private.get(8..)?;
    let (kind, p) = string(p)?;
    if kind != b"ssh-ed25519" {
        return None;
    }
    let (_pub, p) = string(p)?;
    let (sk, _) = string(p)?;
    sk.get(..32)?.try_into().ok()
}

pub(crate) fn fetch_ollama() -> Value {
    use base64::{engine::general_purpose::STANDARD as B64, Engine};
    use ed25519_dalek::{Signer, SigningKey};
    use serde_json::json;
    if !option_on("ollama") {
        return json!({"source": "off"});
    }
    let cache = data_dir().join("ollama.json");
    let now = Local::now().timestamp();
    if let Some(v) = fs::read_to_string(&cache)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok())
    {
        if v["fetched"].as_i64().is_some_and(|f| now - f < 90) && v["source"] == "live" {
            return v;
        }
    }
    let dir = home().join(".ollama");
    let (Ok(sk), Ok(pk)) = (
        fs::read_to_string(dir.join("id_ed25519")),
        fs::read_to_string(dir.join("id_ed25519.pub")),
    ) else {
        return json!({"source": "nokey"});
    };
    let res = (|| -> Option<Value> {
        let seed = ed25519_seed(&sk)?;
        let signing = SigningKey::from_bytes(&seed);
        let uri = format!("/api/usage?range=30d&ts={now}");
        let sig = signing.sign(format!("GET,{uri}").as_bytes());
        let auth = format!(
            "{}:{}",
            pk.split_whitespace().nth(1)?,
            B64.encode(sig.to_bytes())
        );
        let o = std::process::Command::new("curl")
            .args([
                "-s",
                "-m",
                "8",
                &format!("https://ollama.com{uri}"),
                "-H",
                &format!("Authorization: {auth}"),
            ])
            .output()
            .ok()?;
        let d: Value = serde_json::from_slice(&o.stdout).ok()?;
        d.get("totals")?;
        Some(d)
    })();
    let Some(d) = res else {
        return json!({"source": "error", "fetched": now});
    };
    let daily: Vec<f64> = d["buckets"].as_array().map_or_default(|a| {
        a.iter()
            .map(|b| b["usage_usd"].as_f64().unwrap_or(0.0))
            .collect()
    });
    let first = d["buckets"]
        .as_array()
        .and_then(|a| a.first())
        .and_then(|b| b["from"].as_str())
        .unwrap_or("")
        .to_string();
    let n = daily.len();
    let out = json!({"source": "live", "fetched": now, "first": first, "daily": daily,
        "today": daily.last().copied().unwrap_or(0.0), "week": daily.iter().skip(n.saturating_sub(7)).sum::<f64>(),
        "month": d["totals"]["usage_usd"].as_f64().unwrap_or(0.0), "requests": d["totals"]["request_count"].as_i64().unwrap_or(0)});
    fs::write(&cache, out.to_string()).ok();
    out
}

fn find_agy() -> Option<std::path::PathBuf> {
    let candidates = [
        home().join(".local/bin/agy"),
        home().join(".gemini/antigravity-cli/bin/agy"),
        std::path::PathBuf::from("/opt/homebrew/bin/agy"),
        std::path::PathBuf::from("/usr/local/bin/agy"),
    ];
    for p in candidates {
        if p.is_file() {
            return Some(p);
        }
    }
    let path_var = std::env::var_os("PATH")?;
    for dir in std::env::split_paths(&path_var) {
        let p = dir.join("agy");
        if p.is_file() {
            return Some(p);
        }
    }
    None
}

fn parse_agy_usage(raw: &Value, source: &str, fetched: i64) -> Option<Value> {
    use serde_json::json;
    let raw_groups = raw
        .pointer("/command/data/groups")
        .and_then(Value::as_array)?;
    let mut groups: Vec<Value> = vec![];
    let mut primary_session = Value::Null;
    let mut primary_weekly = Value::Null;
    for g in raw_groups {
        let name = g.get("name").and_then(Value::as_str).unwrap_or("");
        let desc = g.get("description").and_then(Value::as_str);
        let mut buckets: Vec<Value> = vec![];
        for b in g
            .get("buckets")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(rem_frac) = b.get("remaining_fraction").and_then(Value::as_f64) else {
                continue;
            };
            let rem = (rem_frac.clamp(0.0, 1.0)) * 100.0;
            let used = ((1.0 - rem_frac).clamp(0.0, 1.0)) * 100.0;
            let window = b.get("window").and_then(Value::as_str).unwrap_or("");
            let resets_at = b
                .get("reset_time")
                .and_then(Value::as_str)
                .filter(|s| !s.is_empty());
            let id = b.get("id").and_then(Value::as_str).unwrap_or(window);
            let bname = b.get("name").and_then(Value::as_str).unwrap_or(window);
            let entry = json!({
                "id": id,
                "name": bname,
                "window": window,
                "pct": used,
                "remaining_pct": rem,
                "resets_at": resets_at,
            });
            buckets.push(entry);
        }
        buckets.sort_by_key(|b| match b["window"].as_str() {
            Some("5h") => 0u8,
            Some("weekly") => 1u8,
            _ => 2u8,
        });
        let is_primary =
            name.contains("Gemini") || (primary_session.is_null() && primary_weekly.is_null());
        if is_primary {
            for b in &buckets {
                let lim = json!({
                    "pct": b["pct"],
                    "remaining_pct": b["remaining_pct"],
                    "resets_at": b["resets_at"],
                });
                match b["window"].as_str() {
                    Some("5h") => primary_session = lim,
                    Some("weekly") => primary_weekly = lim,
                    _ => {}
                }
            }
        }
        groups.push(json!({
            "name": name,
            "description": desc,
            "buckets": buckets,
        }));
    }
    if groups.is_empty() {
        return None;
    }
    Some(json!({
        "source": source,
        "fetched": fetched,
        "session": primary_session,
        "weekly": primary_weekly,
        "groups": groups,
    }))
}

pub(crate) fn fetch_agy_limits() -> Value {
    use serde_json::json;
    if option_explicitly_off("agy_limits") {
        return json!({"source": "off"});
    }
    let Some(bin) = find_agy() else {
        return json!({"source": "none"});
    };
    let cache = data_dir().join("agy_limits.json");
    let now = Local::now().timestamp();
    let last: Option<Value> = fs::read_to_string(&cache)
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok());
    if let Some(v) = &last {
        if v["fetched"].as_i64().is_some_and(|f| now - f < 180) && v["source"] == "live" {
            return v.clone();
        }
    }
    let backoff = data_dir().join("agy_limits_backoff");
    let backing_off = fs::metadata(&backoff)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .is_some_and(|e| e.as_secs() < 300);
    let live = (|| -> Option<Value> {
        if backing_off {
            return None;
        }
        let stdout = crate::shell::out_of_timeout(
            &bin.to_string_lossy(),
            &["usage", "--json"],
            std::time::Duration::from_secs(8),
        )?;
        let raw: Value = serde_json::from_slice(&stdout).ok().or_else(|| {
            let s = std::str::from_utf8(&stdout).ok()?;
            let start = s.find('{')?;
            serde_json::from_str(&s[start..]).ok()
        })?;
        parse_agy_usage(&raw, "live", now)
    })();
    if live.is_none() && !backing_off {
        fs::write(&backoff, "").ok();
    }
    match live {
        Some(out) => {
            fs::write(&cache, out.to_string()).ok();
            out
        }
        None => match last {
            Some(mut v) => {
                v["source"] = json!("stale");
                v
            }
            None => json!({"source": "none"}),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_agy_usage_groups() {
        let raw = serde_json::json!({
            "status": "SUCCESS",
            "command": {
                "name": "usage",
                "data": {
                    "groups": [
                        {
                            "name": "Gemini Models",
                            "description": "Gemini group",
                            "buckets": [
                                {"id": "gemini-weekly", "name": "Weekly Limit Remaining", "window": "weekly", "remaining_fraction": 0.94, "reset_time": "2026-12-26T23:19:25Z"},
                                {"id": "gemini-5h", "name": "Five Hour Limit Remaining", "window": "5h", "remaining_fraction": 0.77, "reset_time": "2026-12-20T04:19:25Z"}
                            ]
                        },
                        {
                            "name": "Claude and GPT models",
                            "buckets": [
                                {"id": "3p-weekly", "name": "Weekly Limit Remaining", "window": "weekly", "remaining_fraction": 1.0},
                                {"id": "3p-5h", "name": "Five Hour Limit Remaining", "window": "5h", "remaining_fraction": 1.0}
                            ]
                        }
                    ]
                }
            }
        });
        let out = parse_agy_usage(&raw, "live", 1000).unwrap();
        assert_eq!(out["source"], "live");
        assert!((out["session"]["remaining_pct"].as_f64().unwrap() - 77.0).abs() < 0.01);
        assert!((out["session"]["pct"].as_f64().unwrap() - 23.0).abs() < 0.01);
        assert_eq!(out["session"]["resets_at"], "2026-12-20T04:19:25Z");
        assert!((out["weekly"]["remaining_pct"].as_f64().unwrap() - 94.0).abs() < 0.01);
        assert_eq!(out["groups"][0]["buckets"][0]["window"], "5h");
        assert_eq!(out["groups"][0]["buckets"][1]["window"], "weekly");
        assert_eq!(out["groups"][1]["name"], "Claude and GPT models");
        assert!(out["groups"][1]["buckets"][0]["resets_at"].is_null());
    }
}
