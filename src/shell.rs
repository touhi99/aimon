pub(crate) fn out_of(cmd: &str, args: &[&str]) -> String {
    std::process::Command::new(cmd)
        .args(args)
        .output()
        .map_or_default(|o| String::from_utf8_lossy(&o.stdout).to_string())
}

pub(crate) fn par_map<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    std::thread::scope(|s| {
        let f = &f;
        items
            .iter()
            .map(|x| s.spawn(move || f(x)))
            .collect::<Vec<_>>()
            .into_iter()
            .map(|h| h.join().expect("worker thread"))
            .collect()
    })
}
