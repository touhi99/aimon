use crate::db::data_dir;
use crate::scan::load_aliases;
use chrono::{Datelike, Duration, Local, NaiveDate, TimeZone};
use rusqlite::Connection;
use serde_json::Value;
use std::collections::HashMap;
use std::fs::{self};

pub(crate) struct Price {
    i: f64,
    o: f64,
    r: f64,
    w5: f64,
    w1: f64,
}

pub(crate) fn load_prices() -> HashMap<String, Price> {
    let mut m = HashMap::new();
    let user = fs::read_to_string(data_dir().join("prices.json"))
        .ok()
        .and_then(|t| serde_json::from_str::<Value>(&t).ok());
    let built_in: Value = serde_json::from_str(include_str!("../prices.json"))
        .expect("bundled prices.json is valid JSON");
    for v in std::iter::once(&built_in).chain(user.as_ref()) {
        for (k, p) in v["models"].as_object().into_iter().flatten() {
            let f = |n: &str| p[n].as_f64().unwrap_or(0.0);
            m.insert(
                k.clone(),
                Price {
                    i: f("input"),
                    o: f("output"),
                    r: f("cache_read"),
                    w5: f("cache_write_5m"),
                    w1: f("cache_write_1h"),
                },
            );
        }
    }
    m
}

#[derive(Default, Clone)]
pub(crate) struct Agg {
    calls: i64,
    inp: i64,
    out: i64,
    cread: i64,
    cw: i64,
    cost: f64,
    unpriced: i64,
}

pub(crate) fn report(c: &Connection, since: i64, group: &str) {
    let prices = load_prices();
    let aliases = load_aliases();
    let mut st = c.prepare("SELECT project, model, COUNT(*), SUM(inp), SUM(out), SUM(cread), SUM(cw5), SUM(cw1), SUM(cost_override), cost_override IS NOT NULL FROM calls WHERE ts>=? AND kind='api' GROUP BY project, model, cost_override IS NOT NULL").expect("prepare query");
    let mut agg: HashMap<String, Agg> = HashMap::new();
    let mut total = Agg::default();
    let rows = st
        .query_map([since], |r| {
            Ok((
                r.get::<_, String>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, i64>(2)?,
                r.get::<_, i64>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, Option<f64>>(8)?,
                r.get::<_, bool>(9)?,
            ))
        })
        .expect("run query");
    for r in rows.flatten() {
        let (proj, model, n, i, o, cr, w5, w1, over, has_over) = r;
        let (cost, un) = match prices.get(&model) {
            _ if has_over => (over.unwrap_or(0.0), 0),
            Some(p) => (
                (i as f64 * p.i
                    + o as f64 * p.o
                    + cr as f64 * p.r
                    + w5 as f64 * p.w5
                    + w1 as f64 * p.w1)
                    / 1e6,
                0,
            ),
            None => (0.0, i + o + cr + w5 + w1),
        };
        let key = if group == "model" {
            model
        } else {
            aliases.get(&proj).cloned().unwrap_or(proj)
        };
        for a in [agg.entry(key).or_default(), &mut total] {
            a.calls += n;
            a.inp += i;
            a.out += o;
            a.cread += cr;
            a.cw += w5 + w1;
            a.cost += cost;
            a.unpriced += un;
        }
    }
    let mut rows: Vec<_> = agg.into_iter().collect();
    rows.sort_by(|a, b| {
        b.1.cost
            .total_cmp(&a.1.cost)
            .then((b.1.inp + b.1.out).cmp(&(a.1.inp + a.1.out)))
            .then_with(|| a.0.cmp(&b.0))
    });
    println!(
        "{:<28}{:>8}{:>11}{:>11}{:>12}{:>11}{:>10}",
        group, "calls", "input", "output", "cache read", "cache wr", "cost"
    );
    for (k, a) in rows
        .iter()
        .chain(std::iter::once(&("TOTAL".to_string(), total.clone())))
    {
        let cost = if a.unpriced > 0 && a.cost == 0.0 {
            "no price".to_string()
        } else {
            format!("${:.2}", a.cost)
        };
        println!(
            "{:<28}{:>8}{:>11}{:>11}{:>12}{:>11}{:>10}",
            k,
            a.calls,
            h(a.inp),
            h(a.out),
            h(a.cread),
            h(a.cw),
            cost
        );
    }
    if total.unpriced > 0 {
        println!(
            "\n{} tokens on models without a price (see prices.json).",
            h(total.unpriced)
        );
    }
}

pub(crate) fn h(n: i64) -> String {
    let f = n as f64;
    if f >= 1e9 {
        format!("{:.2}B", f / 1e9)
    } else if f >= 1e6 {
        format!("{:.2}M", f / 1e6)
    } else if f >= 1e3 {
        format!("{:.1}K", f / 1e3)
    } else {
        n.to_string()
    }
}

pub(crate) fn day_start(days_back: i64) -> i64 {
    midnight(Local::now().date_naive() - Duration::days(days_back))
}

fn midnight(d: NaiveDate) -> i64 {
    Local
        .from_local_datetime(&d.and_hms_opt(0, 0, 0).expect("midnight is a valid time"))
        .earliest()
        .expect("local midnight exists")
        .timestamp()
}

pub(crate) fn date_of(ts: i64) -> NaiveDate {
    Local
        .timestamp_opt(ts, 0)
        .earliest()
        .expect("a stored time is a valid date")
        .date_naive()
}

pub(crate) fn days_between(from: NaiveDate, to: NaiveDate) -> usize {
    usize::try_from((to - from).num_days()).unwrap_or(0)
}

pub(crate) fn cost_of(
    prices: &HashMap<String, Price>,
    model: &str,
    i: i64,
    o: i64,
    cr: i64,
    w5: i64,
    w1: i64,
) -> Option<f64> {
    prices.get(model).map(|p| {
        (i as f64 * p.i + o as f64 * p.o + cr as f64 * p.r + w5 as f64 * p.w5 + w1 as f64 * p.w1)
            / 1e6
    })
}

pub(crate) fn month_report(c: &Connection, back: i64) {
    use serde_json::json;
    let prices = load_prices();
    let first = {
        let t = Local::now()
            .date_naive()
            .with_day(1)
            .expect("day 1 exists in every month");
        let mut m = t.year() * 12 + i32::try_from(t.month0()).expect("month0 is below 12")
            - i32::try_from(back).unwrap_or(i32::MAX);
        if m < 0 {
            m = 0;
        }
        NaiveDate::from_ymd_opt(m / 12, (m % 12).unsigned_abs() + 1, 1)
            .expect("the first of a month is a valid date")
    };
    let next = if first.month() == 12 {
        NaiveDate::from_ymd_opt(first.year() + 1, 1, 1)
            .expect("the first of a month is a valid date")
    } else {
        NaiveDate::from_ymd_opt(first.year(), first.month() + 1, 1)
            .expect("the first of a month is a valid date")
    };
    let (t0, t1) = (midnight(first), midnight(next));
    let ndays =
        usize::try_from((next - first).num_days()).expect("next month starts after this one");
    let mut daily = vec![0f64; ndays];
    let mut by: HashMap<String, (f64, i64)> = HashMap::new();
    let mut st = c.prepare("SELECT ts, source, project, model, inp, out, cread, cw5, cw1, cost_override FROM calls WHERE kind='api' AND ts>=? AND ts<?").expect("prepare query");
    let rows = st
        .query_map([t0, t1], |r| {
            Ok((
                r.get::<_, i64>(0)?,
                r.get::<_, String>(1)?,
                r.get::<_, String>(2)?,
                r.get::<_, String>(3)?,
                r.get::<_, i64>(4)?,
                r.get::<_, i64>(5)?,
                r.get::<_, i64>(6)?,
                r.get::<_, i64>(7)?,
                r.get::<_, i64>(8)?,
                r.get::<_, Option<f64>>(9)?,
            ))
        })
        .expect("run query");
    let mut total = 0.0;
    for (ts, src, proj, m, i, o, cr, w5, w1, over) in rows.flatten() {
        let cost = over
            .or_else(|| cost_of(&prices, &m, i, o, cr, w5, w1))
            .unwrap_or(0.0);
        let di = days_between(first, date_of(ts)).min(ndays - 1);
        daily[di] += cost;
        total += cost;
        let app = if src == "log" { proj } else { src };
        let e = by.entry(app).or_insert((0.0, 0));
        e.0 += cost;
        e.1 += i + o + cr + w5 + w1;
    }
    let mut av: Vec<_> = by.into_iter().collect();
    av.sort_by(|a, b| b.1 .0.total_cmp(&a.1 .0).then_with(|| a.0.cmp(&b.0)));
    let has_prev = c
        .prepare("SELECT 1 FROM calls WHERE kind='api' AND ts<? LIMIT 1")
        .expect("prepare query")
        .exists([t0])
        .expect("run query");
    println!(
        "{}",
        json!({"label": first.format("%B %Y").to_string(), "first": first.format("%Y-%m-%d").to_string(), "total": total, "daily": daily, "has_prev": has_prev,
        "by_app": av.iter().map(|(k,v)| json!({"name": k, "cost": v.0, "tokens": v.1})).collect::<Vec<_>>()})
    );
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spend_lands_on_its_own_day_when_the_clocks_change() {
        let first = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        for back in 0..365 {
            let day = first + Duration::days(back);
            let start = midnight(day);
            let end = midnight(date_of(start) + Duration::days(1)) - 1;
            let expected = usize::try_from(back).unwrap();
            assert_eq!(days_between(first, date_of(start)), expected);
            assert_eq!(days_between(first, date_of(end)), expected);
        }
    }
}
