//! Localization: Simplified Chinese (default for CareyDesk), English, and Polish.
use std::collections::HashMap;
use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::OnceLock;

const ZH: u8 = 0;
const EN: u8 = 1;
const PL: u8 = 2;

static LANG: AtomicU8 = AtomicU8::new(ZH);

pub fn set_lang(lang: crate::config::Lang, _sys_polish: bool) {
    let code = match lang {
        crate::config::Lang::Auto | crate::config::Lang::Zh => ZH,
        crate::config::Lang::En => EN,
        crate::config::Lang::Pl => PL,
    };
    LANG.store(code, Ordering::Relaxed);
}

pub fn set_polish(on: bool) {
    LANG.store(if on { PL } else { EN }, Ordering::Relaxed);
}
pub fn polish() -> bool {
    LANG.load(Ordering::Relaxed) == PL
}
pub fn chinese() -> bool {
    LANG.load(Ordering::Relaxed) == ZH
}

fn pl_table() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| include_str!("pl.txt").lines().filter_map(|l| l.split_once(" = ")).collect())
}

fn zh_table() -> &'static HashMap<&'static str, &'static str> {
    static T: OnceLock<HashMap<&'static str, &'static str>> = OnceLock::new();
    T.get_or_init(|| include_str!("zh.txt").lines().filter_map(|l| l.split_once(" = ")).collect())
}

pub fn tr(en: &'static str) -> &'static str {
    match LANG.load(Ordering::Relaxed) {
        ZH => zh_table().get(en).copied().unwrap_or(en),
        PL => pl_table().get(en).copied().unwrap_or(en),
        _ => en,
    }
}
pub fn known(en: &str) -> bool {
    pl_table().contains_key(en)
}

/// `n` of something, with localized plural forms.
pub fn plural(n: u64, one: &str, many: &str, pl: [&str; 3]) -> String {
    match LANG.load(Ordering::Relaxed) {
        ZH => {
            let zh = match one {
                "app" => "个应用",
                "window" => "个窗口",
                "file" => "个文件",
                "item" => "项",
                "note" | "notification" => "条通知",
                "agent waits for you" => "个智能体等待回复",
                "agent at work" => "个智能体正在工作",
                "day" => "天",
                "hour" => "小时",
                "minute" | "min" => "分钟",
                _ => one,
            };
            format!("{n} {zh}")
        }
        PL => {
            let word = match (n, n % 10, n % 100) {
                (1, ..) => pl[0],
                (_, 2..=4, t) if !(12..=14).contains(&t) => pl[1],
                _ => pl[2],
            };
            format!("{n} {word}")
        }
        _ => {
            let word = if n == 1 { one } else { many };
            format!("{n} {word}")
        }
    }
}

const MONTHS: [&str; 12] = ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
const MONTHS_ZH: [&str; 12] = ["1月", "2月", "3月", "4月", "5月", "6月", "7月", "8月", "9月", "10月", "11月", "12月"];
const MONTHS_PL: [&str; 12] = ["stycznia", "lutego", "marca", "kwietnia", "maja", "czerwca", "lipca", "sierpnia", "września", "października", "listopada", "grudnia"];
const MONTHS_PL_NOM: [&str; 12] = ["Styczeń", "Luty", "Marzec", "Kwiecień", "Maj", "Czerwiec", "Lipiec", "Sierpień", "Wrzesień", "Październik", "Listopad", "Grudzień"];
const DAYS: [&str; 7] = ["Monday", "Tuesday", "Wednesday", "Thursday", "Friday", "Saturday", "Sunday"];
const DAYS_ZH: [&str; 7] = ["星期一", "星期二", "星期三", "星期四", "星期五", "星期六", "星期日"];
const SHORT_ZH: [&str; 7] = ["周一", "周二", "周三", "周四", "周五", "周六", "周日"];
const DAYS_PL: [&str; 7] = ["poniedziałek", "wtorek", "środa", "czwartek", "piątek", "sobota", "niedziela"];
const SHORT_PL: [&str; 7] = ["pon.", "wt.", "śr.", "czw.", "pt.", "sob.", "niedz."];

pub fn weekday(w: usize) -> &'static str {
    match LANG.load(Ordering::Relaxed) {
        ZH => DAYS_ZH[w % 7],
        PL => DAYS_PL[w % 7],
        _ => DAYS[w % 7],
    }
}
pub fn weekday_short(w: usize) -> &'static str {
    match LANG.load(Ordering::Relaxed) {
        ZH => SHORT_ZH[w % 7],
        PL => SHORT_PL[w % 7],
        _ => &DAYS[w % 7][..3],
    }
}
pub fn month(m: u8) -> &'static str {
    let i = (m.max(1) as usize - 1) % 12;
    match LANG.load(Ordering::Relaxed) {
        ZH => MONTHS_ZH[i],
        PL => MONTHS_PL_NOM[i],
        _ => MONTHS[i],
    }
}
/// Polish names of days are written small, but not at the beginning of a line.
pub fn capital(s: &str) -> String {
    let mut c = s.chars();
    c.next().map_or(String::new(), |f| f.to_uppercase().collect::<String>() + c.as_str())
}
/// `12月24日 星期四` / `Thursday, December 24` / `czwartek, 24 grudnia`.
pub fn long_date(d: crate::date::Date) -> String {
    let i = (d.m.max(1) as usize - 1) % 12;
    match LANG.load(Ordering::Relaxed) {
        ZH => format!("{}月{}日 {}", d.m, d.d, weekday(d.weekday())),
        PL => format!("{}, {} {}", weekday(d.weekday()), d.d, MONTHS_PL[i]),
        _ => format!("{}, {} {}", weekday(d.weekday()), MONTHS[i], d.d),
    }
}
