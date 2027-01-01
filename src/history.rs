use serde_json::json;

pub fn commits(path: &str) {
    let mut by_day: std::collections::BTreeMap<String, i64> = std::collections::BTreeMap::new();
    for d in crate::shell::out_of(
        "git",
        &[
            "-C",
            path,
            "log",
            "--since=371.days",
            "--format=%ad",
            "--date=format-local:%Y-%m-%d",
        ],
    )
    .lines()
    {
        *by_day.entry(d.to_string()).or_default() += 1;
    }
    println!(
        "{}",
        json!({"days": by_day.keys().collect::<Vec<_>>(), "counts": by_day.values().collect::<Vec<_>>()})
    );
}
