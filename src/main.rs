mod bundle;
mod conns;
mod db;
mod explore;
mod hardware;
mod history;
mod limits;
mod local;
mod logs;
mod mask;
mod net;
mod outside;
mod pace;
mod repos;
mod scan;
mod services;
mod shell;
mod snapshot;
mod spend;
mod sysprobe;
mod tokens;
mod trace;
mod usage;

use crate::db::open_db;
use crate::limits::config_cmd;
use crate::net::net_report;
use crate::repos::{projects_report, security_report};
use crate::scan::{log_cmd, scan, scan_inbox};
use crate::snapshot::snapshot;
use crate::spend::{day_start, month_report, report};
use crate::trace::trace_report;
use crate::usage::{time_cmd, usage_report, use_cmd};

fn exit_quietly_on_closed_stdout() {
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = info.payload();
        let msg = payload
            .downcast_ref::<String>()
            .map(String::as_str)
            .or_else(|| payload.downcast_ref::<&str>().copied())
            .unwrap_or("");
        if msg.starts_with("failed printing to stdout") && msg.contains("Broken pipe") {
            std::process::exit(0);
        }
        default(info);
    }));
}

const USAGE: &str = "usage: aimon [today | by-project N | by-model N | month [N] | tokens [DAYS] | local [DAYS] | hardware [HOURS | FROM TO] | explore [FROM TO] [--kind K] [--who P] [--reason R] [--search TEXT | --search -] | session ID | event ID [--result] | commits PATH | logs | services | snapshot | bundle [--usage] [--full] | trace | net | watch | outside [DAYS] | scan | log ...]\n       aimon usage | pace | projects | security | use <target> | config <claude_limits|agy_limits> <on|off> | config workspace <folder> | config scanner <executable|off> [hour]";

fn main() {
    exit_quietly_on_closed_stdout();
    let raw: Vec<String> = std::env::args().collect();
    let no_scan = raw.iter().any(|x| x == "--no-scan");
    let a: Vec<String> = raw.into_iter().filter(|x| x != "--no-scan").collect();
    if a.get(1).map(String::as_str) == Some("config") {
        config_cmd(&a);
        return;
    }
    if a.get(1).map(String::as_str) == Some("watch") {
        if a.iter().any(|x| x == "--feed") {
            net::watch_feed(&open_db());
        } else {
            net::watch(&open_db());
        }
        return;
    }
    if a.get(1).map(String::as_str) == Some("projects") {
        projects_report();
        return;
    }
    if a.get(1).map(String::as_str) == Some("local") {
        local::report(a.get(2).and_then(|s| s.parse().ok()).unwrap_or(7));
        return;
    }
    if a.get(1).map(String::as_str) == Some("hardware") {
        hardware::command(&mut open_db(), &a);
        return;
    }
    if a.get(1).map(String::as_str) == Some("services") {
        services::report();
        return;
    }
    if a.get(1).map(String::as_str) == Some("security") {
        security_report();
        return;
    }
    if a.get(1).map(String::as_str) == Some("use") {
        use_cmd(&a);
        return;
    }
    if a.get(1).map(String::as_str) == Some("time") {
        time_cmd(&a);
        return;
    }
    if a.get(1).map(String::as_str) == Some("pace") {
        pace::report();
        return;
    }
    if a.get(1).map(String::as_str) == Some("logs") {
        logs::report();
        return;
    }
    if a.get(1).map(String::as_str) == Some("commits") {
        history::commits(a.get(2).map_or(".", String::as_str));
        return;
    }
    if a.get(1).map(String::as_str) == Some("usage") {
        usage_report();
        return;
    }
    if !matches!(
        a.get(1).map(String::as_str),
        None | Some(
            "today"
                | "by-project"
                | "by-model"
                | "scan"
                | "log"
                | "snapshot"
                | "bundle"
                | "trace"
                | "net"
                | "explore"
                | "session"
                | "event"
                | "outside"
                | "tokens"
                | "month"
        )
    ) {
        eprintln!("{USAGE}");
        return;
    }
    let mut c = open_db();
    if !no_scan {
        let (nf, nc) = scan(&mut c);
        scan_inbox(&c);
        eprintln!("scanned {nf} files, {nc} usage rows");
    }
    let days: i64 = a.get(2).and_then(|s| s.parse().ok()).unwrap_or(1);
    match a.get(1).map(String::as_str) {
        Some("today") | None => report(&c, day_start(0), "project"),
        Some("by-project") => report(&c, day_start(days - 1), "project"),
        Some("by-model") => report(&c, day_start(days - 1), "model"),
        Some("scan") => {}
        Some("log") => log_cmd(&a),
        Some("snapshot") => snapshot(&c),
        Some("bundle") => bundle::report(
            &mut c,
            &bundle::BundleOptions {
                include_usage: a.iter().any(|x| x == "--usage"),
                include_full: a.iter().any(|x| x == "--full"),
            },
        ),
        Some("trace") => trace_report(&c),
        Some("net") => net_report(&c),
        Some("explore") => explore::report(&c, &a),
        Some("session") => explore::session(&c, a.get(2).map_or("", String::as_str)),
        Some("event") => explore::event(
            &c,
            a.get(2).map_or("", String::as_str),
            if a.iter().any(|x| x == "--result") {
                explore::Output::Shown
            } else {
                explore::Output::LeftOut
            },
        ),
        Some("outside") => {
            outside::read_reports(&c);
            outside::report(&c, days);
        }
        Some("tokens") => tokens::report(&c, a.get(2).and_then(|s| s.parse().ok()).unwrap_or(14)),
        Some("month") => month_report(&c, a.get(2).and_then(|s| s.parse().ok()).unwrap_or(0)),
        _ => eprintln!("{USAGE}"),
    }
}
