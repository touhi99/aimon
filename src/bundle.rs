use crate::logs;
use crate::net::net_value;
use crate::pace;
use crate::repos::projects_value;
use crate::services;
use crate::snapshot::snapshot_value;
use crate::sysprobe::SysProbe;
use crate::trace::trace_value;
use crate::usage::usage_value;
use rusqlite::Connection;
use serde_json::{json, Value};

pub(crate) struct BundleOptions {
    pub(crate) include_usage: bool,
    pub(crate) include_full: bool,
}

pub(crate) fn report(c: &mut Connection, opts: &BundleOptions) {
    let include_usage = opts.include_usage;
    let include_full = opts.include_full;

    let (snap, usage_v, pace_v, net_v, trace_v, probe, projects_v, services_v) =
        std::thread::scope(|s| {
            let sys_handle = s.spawn(move || {
                let probe = SysProbe::collect();
                if include_full {
                    let (projects_v, services_v) = std::thread::scope(|inner| {
                        let p = inner.spawn(|| projects_value(&probe));
                        let sv = services::report_value(&probe);
                        (p.join().expect("projects thread"), sv)
                    });
                    (probe, projects_v, Some(services_v))
                } else {
                    let projects_v = projects_value(&probe);
                    (probe, projects_v, None)
                }
            });

            let snap = snapshot_value(c);
            let usage_v = include_usage.then(|| usage_value(c));
            let pace_v = include_usage.then(|| pace::report_value(c));
            let trace_v = include_full.then(|| trace_value(c));
            let net_v = include_full.then(|| net_value(c));
            let (probe, projects_v, services_v) = sys_handle.join().expect("system probe thread");
            (
                snap, usage_v, pace_v, net_v, trace_v, probe, projects_v, services_v,
            )
        });

    let logs_v: Option<Value> =
        include_full.then(|| logs::report_value(c, &probe.launchd, &probe.plists));

    println!(
        "{}",
        json!({
            "snapshot": snap,
            "projects": projects_v,
            "usage": usage_v,
            "pace": pace_v,
            "services": services_v,
            "logs": logs_v,
            "net": net_v,
            "trace": trace_v,
        })
    );
}
