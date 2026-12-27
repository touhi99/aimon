use rusqlite::Connection;
use std::fs::{self};
use std::path::PathBuf;

pub(crate) type CallRow = (
    i64,
    String,
    String,
    String,
    i64,
    i64,
    i64,
    i64,
    i64,
    String,
    Option<f64>,
);

pub(crate) fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").expect("HOME is set for a login user"))
}

pub(crate) fn data_dir() -> PathBuf {
    let d = home().join("Library/Application Support/aimon");
    fs::create_dir_all(&d).ok();
    d
}

pub(crate) fn open_db() -> Connection {
    let c = Connection::open(data_dir().join("aimon.db")).expect("open aimon.db");
    c.busy_timeout(std::time::Duration::from_secs(10))
        .expect("set busy timeout");
    c.execute_batch("PRAGMA synchronous=NORMAL;")
        .expect("configure database");
    let ver: i64 = c
        .query_row("PRAGMA user_version", [], |r| r.get(0))
        .unwrap_or(0);
    if ver >= 7 {
        return c;
    }
    if ver < 2 {
        c.execute_batch(
            "DROP TABLE IF EXISTS calls; DROP TABLE IF EXISTS files; PRAGMA user_version=2;",
        )
        .expect("write to database");
    }
    if ver < 3 {
        c.execute_batch("DROP TABLE IF EXISTS files; PRAGMA user_version=3;")
            .expect("write to database");
    }
    if ver < 4 {
        c.execute_batch("DROP TABLE IF EXISTS files; PRAGMA user_version=4;")
            .expect("write to database");
    }
    c.execute_batch("
        PRAGMA journal_mode=WAL;
        CREATE TABLE IF NOT EXISTS calls(
            id TEXT PRIMARY KEY, ts INTEGER, source TEXT, project TEXT, model TEXT,
            inp INTEGER, out INTEGER, cread INTEGER, cw5 INTEGER, cw1 INTEGER, session TEXT,
            kind TEXT, cost_override REAL);
        CREATE INDEX IF NOT EXISTS calls_ts ON calls(ts);
        CREATE INDEX IF NOT EXISTS calls_session ON calls(session);
        CREATE TABLE IF NOT EXISTS files(path TEXT PRIMARY KEY, off INTEGER);
        CREATE TABLE IF NOT EXISTS tools(id TEXT PRIMARY KEY, ts INTEGER, sess TEXT, project TEXT, tool TEXT, err INTEGER DEFAULT 0);
        CREATE INDEX IF NOT EXISTS tools_sess ON tools(sess);
        CREATE INDEX IF NOT EXISTS tools_ts ON tools(ts);
        CREATE TABLE IF NOT EXISTS netprev(k TEXT PRIMARY KEY, bin INTEGER, bout INTEGER);
        CREATE TABLE IF NOT EXISTS net(ts INTEGER, proc TEXT, din INTEGER, dout INTEGER);
        CREATE INDEX IF NOT EXISTS net_ts ON net(ts);
        CREATE TABLE IF NOT EXISTS logmark(path TEXT, off INTEGER, ts INTEGER, pid INTEGER, base INTEGER);
        CREATE INDEX IF NOT EXISTS logmark_path ON logmark(path, off);
        CREATE TABLE IF NOT EXISTS netday(day TEXT, proc TEXT, din INTEGER, dout INTEGER, PRIMARY KEY(day, proc));
        CREATE TABLE IF NOT EXISTS rdns(ip TEXT PRIMARY KEY, name TEXT);
        CREATE TABLE IF NOT EXISTS fwd(host TEXT PRIMARY KEY, ips TEXT, ts INTEGER);
        CREATE TABLE IF NOT EXISTS pidlabel(pid TEXT, base TEXT, label TEXT, PRIMARY KEY(pid, base));
        CREATE TABLE IF NOT EXISTS uses(ts INTEGER, key TEXT, via TEXT);
        CREATE INDEX IF NOT EXISTS uses_key ON uses(key, ts);
        CREATE TABLE IF NOT EXISTS spent(day TEXT, key TEXT, secs INTEGER, PRIMARY KEY(day, key));
        CREATE INDEX IF NOT EXISTS spent_key ON spent(key, day);
        CREATE TABLE IF NOT EXISTS pacefile(path TEXT PRIMARY KEY, len INTEGER, runs TEXT);
        CREATE TABLE IF NOT EXISTS hw(
            ts INTEGER PRIMARY KEY, secs REAL, system_w REAL, gpu_w REAL, apps_w REAL, chip_c REAL, drive_c REAL,
            fan_rpm REAL, cpu_pct REAL, gpu_pct REAL, mem_used REAL, mem_compressed REAL, swap_used REAL,
            read_rate REAL, write_rate REAL, battery_pct REAL);
        CREATE TABLE IF NOT EXISTS hwapp(
            ts INTEGER, app TEXT, gpu_j REAL, cpu_j REAL, mem REAL, written REAL, PRIMARY KEY(ts, app)) WITHOUT ROWID;
    ").expect("write to database");
    c.execute_batch(crate::outside::TABLE)
        .expect("write to database");
    c.execute("ALTER TABLE tools ADD COLUMN arg TEXT", []).ok();
    c.execute(
        "INSERT OR IGNORE INTO netday SELECT date(ts, 'unixepoch', 'localtime'), proc, SUM(din), SUM(dout) FROM net
         WHERE NOT EXISTS (SELECT 1 FROM netday) GROUP BY 1, 2",
        [],
    )
    .expect("write to database");
    c.execute("ALTER TABLE tools ADD COLUMN msg TEXT", []).ok();
    c.execute_batch("PRAGMA user_version=7;")
        .expect("write to database");
    c
}
