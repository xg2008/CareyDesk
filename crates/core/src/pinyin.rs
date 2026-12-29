//! Filename and app-name matching. The plain syllable table is embedded at build time.
use ::pinyin::ToPinyin;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MatchKind {
    Literal,
    FullPinyin,
    Initials,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PinyinMatch {
    pub kind: MatchKind,
    pub score: i32,
}

fn ranked(text: &str, query: &str, kind: MatchKind, base: i32) -> Option<PinyinMatch> {
    let pos = text.find(query)?;
    let bonus = if text == query {
        100
    } else if pos == 0 {
        60
    } else {
        40 - pos.min(40) as i32
    };
    Some(PinyinMatch { kind, score: base + bonus })
}

/// Higher scores rank first. Literal hits outrank full syllables, then abbreviations.
pub fn match_query(text: &str, query: &str) -> Option<PinyinMatch> {
    let query = query.trim().to_lowercase();
    if query.is_empty() {
        return None;
    }
    if let Some(hit) = ranked(&text.to_lowercase(), &query, MatchKind::Literal, 900) {
        return Some(hit);
    }
    let mixed_query = query.bytes().any(|b| b.is_ascii_alphabetic());
    let mut key = String::with_capacity(query.len());
    for c in query.chars().filter(|c| !c.is_whitespace()) {
        if mixed_query {
            if let Some(py) = c.to_pinyin() {
                key.push_str(py.plain());
                continue;
            }
        }
        key.push(c);
    }
    let mut full = String::with_capacity(text.len());
    let mut initials = String::new();
    let mut mixed = String::new();
    let mut previous = ' ';
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if let Some(py) = c.to_pinyin() {
            let syllable = match (previous, c, chars.peek().copied()) {
                (_, '重', Some('庆' | '复' | '新')) => "chong",
                ('音', '乐', _) => "yue",
                ('银', '行', _) => "hang",
                _ => py.plain(),
            };
            full.push_str(syllable);
            if let Some(initial) = syllable.chars().next() {
                initials.push(initial);
                mixed.push(initial);
            }
        } else if c.is_alphanumeric() {
            let lower = c.to_lowercase();
            full.extend(lower.clone());
            mixed.extend(lower.clone());
            if !previous.is_alphanumeric() || previous.to_pinyin().is_some() || (previous.is_lowercase() && c.is_uppercase()) || c.is_ascii_digit() {
                initials.extend(lower);
            }
        }
        previous = c;
    }
    ranked(&full, &key, MatchKind::FullPinyin, 700).or_else(|| ranked(&mixed, &key, MatchKind::Initials, 500)).or_else(|| ranked(&initials, &key, MatchKind::Initials, 500))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_dictionary_covers_common_hanzi() {
        assert!(('一'..='龥').filter(|c| c.to_pinyin().is_some()).count() >= 3500);
    }

    #[test]
    fn literal_full_and_initials_rank_in_order() {
        let direct = match_query("微信", "微信").unwrap();
        let full = match_query("微信", "Wei Xin").unwrap();
        let short = match_query("微信", "wx").unwrap();
        assert!(direct.score > full.score && full.score > short.score);
        assert_eq!(match_query("企业微信", "weixin").unwrap().kind, MatchKind::FullPinyin);
        assert_eq!(match_query("年会通知.docx", "会通").unwrap().kind, MatchKind::Literal);
        for (name, query) in [("计算器", "JSQ"), ("年会通知.docx", "nht"), ("CareyDesk", "cd"), ("Visual Studio Code", "vsc")] {
            assert_eq!(match_query(name, query).unwrap().kind, MatchKind::Initials);
        }
    }

    #[test]
    fn mixed_names_and_misses() {
        assert!(match_query("微信", "微xin").is_some());
        assert!(match_query("微信", "wei信").is_some());
        for (name, query) in [("CareyDesk", "careydesk"), ("微信PC版", "weixinpc"), ("微信PC版", "wxpc"), ("CareyDesk文档", "cdwd"), ("QQ音乐", "qqyinyue"), ("重庆银行", "chongqingyinhang")]
        {
            assert!(match_query(name, query).is_some(), "{query}");
        }
        for query in ["", "  ", "wz", "不存在", "123"] {
            assert_eq!(match_query("微信", query), None);
        }
    }
}
