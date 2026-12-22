//! 落盘日志：一天一个文件，只留最近 7 天。
//! **从 Finder 双击启动看不到 stderr**，所以日志必须落盘，不能只 eprintln。
//!
//! 用 log 门面而不是自写函数：gpui / clipboard-rs / tray-icon 内部也走 log，
//! 装上 logger 就白捡它们的 warn/error（UTI 非法、窗口创建失败、热键被独占）——
//! 那正是这个项目最难查的一类问题，自写函数一个字都收不到。
//!
//! **隐私红线：只记 id / kind / 格式名 / 字节数 / 条数。**
//! 剪贴板正文、items.title（它就是内容前 200 字）、搜索词一律不进日志。

use crate::utils::time::{local_offset, now_secs};
use std::fs::{File, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// 保留天数，含今天
const KEEP_DAYS: usize = 7;

struct Sink {
    dir: PathBuf,
    /// 当前文件是哪天，跨日就换文件并顺手清一次旧的
    day: i64,
    file: Option<File>,
}

/// 按天数编号，不用日期字符串做算式 —— 日期比较要处理月末年末，天序号直接减。
fn day_of(ts: i64) -> i64 {
    ::time::OffsetDateTime::from_unix_timestamp(ts)
        .unwrap_or(::time::OffsetDateTime::UNIX_EPOCH)
        .to_offset(local_offset())
        .date()
        .to_julian_day() as i64
}

fn name_of(day: i64) -> String {
    let d = ::time::Date::from_julian_day(day as i32).unwrap_or(::time::Date::MIN);
    // time 的 Month 没有序号方法，u8::from 转换（1..=12），不用 match 十二个月
    let (y, m, dd) = (d.year(), u8::from(d.month()), d.day());
    format!("romi-{y:04}-{m:02}-{dd:02}.log")
}

/// 装 logger。**写不了日志也要让程序跑起来** —— 初始化失败只 eprintln，不 panic。
/// `ROMI_DEBUG=1` 把级别提到 Debug（此时库内部的 debug 也会进来，噪音换排查力）；
/// `ROMI_DEBUG=0` 显式关掉，用来做「开日志 / 关日志」的对照。
/// 时区偏移由 main 第一行的 `utils::init_local_offset()` 取好，这里直接用。
pub fn init(dir: PathBuf) {
    // ROMI_DEBUG=0 显式关掉。用 var_os().is_some() 判的话 =0 也算开，
    // 「带日志跑一次 / 不带日志跑一次」的对照实验就做不成。
    let level = if std::env::var("ROMI_DEBUG").is_ok_and(|v| v != "0" && !v.is_empty()) {
        log::LevelFilter::Debug
    } else {
        log::LevelFilter::Info
    };
    if let Err(e) = std::fs::create_dir_all(&dir) {
        eprintln!("建日志目录失败，本次不落盘: {e}");
        return;
    }
    let day = day_of(now_secs());
    let sink = Sink {
        dir: dir.clone(),
        day,
        file: open(&dir, day),
    };
    if let Err(e) = log::set_boxed_logger(Box::new(Logger(Mutex::new(sink)))) {
        eprintln!("装日志失败: {e}");
        return;
    }
    log::set_max_level(level);
    prune(&dir, day);
    log::info!(
        "启动 v{} {} 日志={}",
        env!("CARGO_PKG_VERSION"),
        std::env::consts::OS,
        dir.display()
    );
}

fn open(dir: &Path, day: i64) -> Option<File> {
    let f = OpenOptions::new()
        .create(true)
        .append(true)
        .open(dir.join(name_of(day)));
    match f {
        Ok(f) => Some(f),
        Err(e) => {
            eprintln!("开日志文件失败: {e}");
            None
        }
    }
}

/// 删掉 7 天前的日志。按**文件名里的日期**判断，不看 mtime ——
/// 拷贝/备份会改 mtime，据此删会误伤。文件名对不上一律不动。
fn prune(dir: &Path, today: i64) {
    let Ok(rd) = std::fs::read_dir(dir) else {
        return;
    };
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        if let Some(day) = day_in_name(&name) {
            if today - day >= KEEP_DAYS as i64 {
                let _ = std::fs::remove_file(e.path());
            }
        }
    }
}

/// 从 romi-YYYY-MM-DD.log 取天序号。不是这个名字就 None。
fn day_in_name(name: &str) -> Option<i64> {
    let stem = name.strip_prefix("romi-")?.strip_suffix(".log")?;
    let mut p = stem.split('-');
    let (y, m, d) = (
        p.next()?.parse::<i32>().ok()?,
        p.next()?.parse::<u8>().ok()?,
        p.next()?.parse::<u8>().ok()?,
    );
    if p.next().is_some() {
        return None;
    }
    let month = ::time::Month::try_from(m).ok()?;
    Some(
        ::time::Date::from_calendar_date(y, month, d)
            .ok()?
            .to_julian_day() as i64,
    )
}

struct Logger(Mutex<Sink>);

impl log::Log for Logger {
    fn enabled(&self, m: &log::Metadata) -> bool {
        m.level() <= log::max_level()
    }

    // ponytail: 同步写 + 一把锁。日志是低频事件（每次复制/点菜单才几行），
    // 不上 tracing-appender 那套异步 writer —— 它的 guard 一 drop 就丢尾部日志，
    // 这个项目已经在 _watch/_hotkey/_tray 上踩过一次生命周期坑。
    // 多实例同时 append 可能交错整行（单次 write < 4KB 基本原子），不做文件锁。
    fn log(&self, m: &log::Record) {
        if m.level() > log::max_level() {
            return;
        }
        let ts = now_secs();
        let dt = ::time::OffsetDateTime::from_unix_timestamp(ts)
            .unwrap_or(::time::OffsetDateTime::UNIX_EPOCH)
            .to_offset(local_offset());
        let line = format!(
            "{:02}-{:02} {:02}:{:02}:{:02} {:<5} [{}] {}\n",
            u8::from(dt.month()),
            dt.day(),
            dt.hour(),
            dt.minute(),
            dt.second(),
            m.level(),
            m.target().trim_start_matches("romi::"),
            m.args()
        );
        let Ok(mut s) = self.0.lock() else { return };
        let day = day_of(ts);
        if day != s.day {
            s.day = day;
            s.file = open(&s.dir, day);
            prune(&s.dir, day);
        }
        if let Some(f) = &mut s.file {
            let _ = f.write_all(line.as_bytes());
        }
    }

    fn flush(&self) {
        if let Ok(mut s) = self.0.lock() {
            if let Some(f) = &mut s.file {
                let _ = f.flush();
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 只留最近 7 天（含今天），且**只碰自己的文件名** —— 别把用户放同目录的东西删了。
    #[test]
    fn test_prune_keeps_7_days() {
        let dir = std::env::temp_dir().join(format!("romi-log-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let today = day_of(now_secs());
        for back in 0..10 {
            std::fs::write(dir.join(name_of(today - back)), b"x").unwrap();
        }
        std::fs::write(dir.join("romi-不是日期.log"), b"x").unwrap();
        std::fs::write(dir.join("别人的文件.txt"), b"x").unwrap();

        prune(&dir, today);

        let left: Vec<String> = std::fs::read_dir(&dir)
            .unwrap()
            .flatten()
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect();
        assert_eq!(left.len(), KEEP_DAYS + 2, "剩下的是 {left:?}");
        for back in 0..KEEP_DAYS as i64 {
            assert!(left.contains(&name_of(today - back)), "第 {back} 天被误删");
        }
        assert!(left.contains(&"romi-不是日期.log".to_string()));
        assert!(left.contains(&"别人的文件.txt".to_string()));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// 文件名 ↔ 天序号必须能原样往返，否则 prune 会把当天的也删掉
    #[test]
    fn test_day_name_roundtrip() {
        for ts in [0i64, 1_700_000_000, 1_767_225_600, 2_000_000_000] {
            let day = day_of(ts);
            assert_eq!(day_in_name(&name_of(day)), Some(day));
        }
        assert_eq!(day_in_name("romi-2026-02-30.log"), None);
        assert_eq!(day_in_name("romi-2026-13-01.log"), None);
        assert_eq!(day_in_name("romi-2026-12-11.log.bak"), None);
        assert_eq!(day_in_name("romi.sqlite"), None);
    }
}
