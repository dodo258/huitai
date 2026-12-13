//! 夏令时切换那天的「今天零点」：按本地日历算，不拿现在的偏移去套零点。
//! 单独一个测试文件（单独的进程）：进程开头设 TZ，不影响别的测试。

use std::time::{Duration, SystemTime, UNIX_EPOCH};

use huitai::quota::local_midnight;

fn at(secs: i64) -> SystemTime {
    UNIX_EPOCH + Duration::from_secs(secs as u64)
}

#[test]
fn midnight_on_dst_switch_days_in_los_angeles() {
    // SAFETY: 这个测试文件只有这一个测试，设 TZ 时没有别的线程在读环境变量。
    unsafe { std::env::set_var("TZ", "America/Los_Angeles") };
    // 2026-03-08 中午（PDT，-7）：零点还是 PST（-8），2026-03-08T08:00:00Z。
    assert_eq!(
        local_midnight(at(1_772_996_400), None),
        1_772_956_800,
        "3 月 8 日"
    );
    // 2026-11-01 中午（PST，-8）：零点还是 PDT（-7），2026-11-01T07:00:00Z。
    assert_eq!(
        local_midnight(at(1_793_563_200), None),
        1_793_516_400,
        "11 月 1 日"
    );
    // 平常日子：2026-07-04 中午 PDT，零点 2026-07-04T07:00:00Z。
    assert_eq!(local_midnight(at(1_783_191_600), None), 1_783_148_400);
}
