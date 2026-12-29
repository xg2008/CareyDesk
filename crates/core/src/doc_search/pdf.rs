//! Small PDF content-stream reader. No OCR, custom font CMaps or document execution.
use super::{bounded_read, utf16, Instant, MAX_EXPANDED};
use flate2::read::ZlibDecoder;
use memchr::memmem::{find, rfind};

pub(super) fn extract(bytes: &[u8], until: Instant) -> Option<String> {
    if !bytes.starts_with(b"%PDF-") || find(bytes, b"/Encrypt").is_some() {
        return None;
    }
    let mut text = String::new();
    let mut rest = bytes;
    let mut remaining = MAX_EXPANDED;
    while let Some(at) = find(rest, b"stream") {
        if Instant::now() >= until {
            return None;
        }
        let before = &rest[..at];
        rest = &rest[at + 6..];
        let Some(stream) = rest.strip_prefix(b"\r\n").or_else(|| rest.strip_prefix(b"\n")).or_else(|| rest.strip_prefix(b"\r")) else { continue };
        let dict = &before[rfind(before, b"obj").unwrap_or(0)..];
        let end = find(stream, b"endstream")?;
        let data = &stream[..end];
        rest = &stream[end + 9..];
        if find(dict, b"/Image").is_some() || find(dict, b"/FontFile").is_some() {
            continue;
        }
        if find(dict, b"/FlateDecode").is_some() || find(dict, b"/Fl ").is_some() {
            let decoded = bounded_read(ZlibDecoder::new(data), remaining, until)?;
            remaining -= decoded.len();
            content(&decoded, &mut text, until)?;
        } else if find(dict, b"/Filter").is_none() {
            remaining = remaining.checked_sub(data.len())?;
            content(data, &mut text, until)?;
        }
    }
    Some(text)
}

fn delimiter(b: u8) -> bool {
    b.is_ascii_whitespace() || b"()<>[]{}/%\0".contains(&b)
}

// Recognise string operands only within text objects. TJ arrays may split a word
// into many strings interleaved with numeric kerning adjustments.
fn content(mut s: &[u8], text: &mut String, until: Instant) -> Option<()> {
    if find(s, b"BT").is_none() {
        return Some(());
    }
    let mut active = false;
    let mut pending = String::new();
    while let Some((&first, tail)) = s.split_first() {
        if Instant::now() >= until {
            return None;
        }
        s = tail;
        match first {
            b'%' => s = &s[s.iter().position(|&b| matches!(b, b'\r' | b'\n')).unwrap_or(s.len())..],
            b'(' => {
                let bytes = literal(&mut s)?;
                if active {
                    append(&bytes, &mut pending);
                }
            }
            b'<' if s.starts_with(b"<") => s = &s[1..],
            b'<' => {
                let end = memchr::memchr(b'>', s)?;
                if active {
                    let mut bytes = Vec::new();
                    let mut high = None;
                    for &b in &s[..end] {
                        if b.is_ascii_whitespace() {
                            continue;
                        }
                        let nibble = (b as char).to_digit(16)? as u8;
                        if let Some(h) = high.take() {
                            bytes.push(h | nibble);
                        } else {
                            high = Some(nibble << 4);
                        }
                    }
                    if let Some(h) = high {
                        bytes.push(h);
                    }
                    append(&bytes, &mut pending);
                }
                s = &s[end + 1..];
            }
            b'/' => s = &s[s.iter().position(|&b| delimiter(b)).unwrap_or(s.len())..],
            _ if delimiter(first) => {}
            _ => {
                let len = s.iter().position(|&b| delimiter(b)).unwrap_or(s.len());
                let word = &tail[..len];
                s = &s[len..];
                match (first, word) {
                    (b'B', b"T") => {
                        active = true;
                        pending.clear();
                    }
                    (b'E', b"T") => {
                        active = false;
                        pending.clear();
                        text.push('\n');
                    }
                    (b'T', b"j" | b"J") | (b'\'' | b'"', b"") if active => {
                        if first != b'T' {
                            text.push('\n');
                        }
                        text.push_str(&pending);
                        pending.clear();
                    }
                    (b'T', b"d" | b"D" | b"*") if active => text.push('\n'),
                    _ => {}
                }
            }
        }
        if text.len() + pending.len() > MAX_EXPANDED {
            return None;
        }
    }
    Some(())
}

fn append(bytes: &[u8], text: &mut String) {
    if let Some(decoded) = utf16(bytes) {
        text.push_str(&decoded);
    } else if let Ok(s) = std::str::from_utf8(bytes) {
        text.push_str(s);
    } else {
        text.extend(bytes.iter().copied().map(char::from));
    }
}

// Escaped parentheses, nesting, octal byte escapes and continued lines (PDF 1.4 §3.2).
fn literal(s: &mut &[u8]) -> Option<Vec<u8>> {
    let mut depth = 1;
    let mut bytes = Vec::new();
    while let Some((&b, tail)) = s.split_first() {
        *s = tail;
        match b {
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth == 0 {
                    return Some(bytes);
                }
            }
            b'\\' => {
                let (&escaped, rest) = s.split_first()?;
                *s = rest;
                bytes.push(match escaped {
                    b'n' => b'\n',
                    b'r' => b'\r',
                    b't' => b'\t',
                    b'b' => 8,
                    b'f' => 12,
                    b'\n' => continue,
                    b'\r' => {
                        *s = s.strip_prefix(b"\n").unwrap_or(s);
                        continue;
                    }
                    b'0'..=b'7' => {
                        let mut value = escaped - b'0';
                        for _ in 0..2 {
                            let Some((&d @ b'0'..=b'7', rest)) = s.split_first() else { break };
                            value = (value << 3) | (d - b'0');
                            *s = rest;
                        }
                        value
                    }
                    other => other,
                });
                continue;
            }
            _ => {}
        }
        bytes.push(b);
    }
    None
}
