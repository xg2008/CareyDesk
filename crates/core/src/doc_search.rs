//! Local-only document search. Keep an index on a worker thread across queries.
//! Deadlines are cooperative: a blocking filesystem call can finish after the deadline.
use quick_xml::{events::Event, Reader};
use std::collections::{HashMap, HashSet};
use std::fs::{self, File};
use std::io::{Cursor, Read};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use zip::ZipArchive;

mod pdf;
#[cfg(test)]
mod tests;

const MAX_FILE: usize = 20 * 1024 * 1024;
const MAX_EXPANDED: usize = 32 * 1024 * 1024;
const CACHE_BYTES: usize = 64 * 1024 * 1024;
const CACHE_ENTRIES: usize = 512;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct DocumentHit {
    pub path: PathBuf,
    pub snippet: String,
}

struct Entry {
    stamp: (SystemTime, u64),
    used: Instant,
    text: Box<str>,
}

#[derive(Default)]
pub struct DocumentIndex {
    entries: HashMap<PathBuf, Entry>,
    bytes: usize,
}

impl DocumentIndex {
    /// Search files or directories recursively. No writes, symlink traversal or cloud requests.
    /// A timeout returns the hits collected so far.
    pub fn search(&mut self, roots: &[impl AsRef<Path>], query: &str, timeout: Duration, limit: usize) -> Vec<DocumentHit> {
        let mut hits = Vec::new();
        let Some(until) = Instant::now().checked_add(timeout) else { return hits };
        let query = query.trim().to_ascii_lowercase();
        if query.is_empty() || query.len() > 1024 || limit == 0 {
            return hits;
        }
        let mut seen = HashSet::new();
        let mut roots = roots.iter().map(|r| r.as_ref().to_owned());
        let mut dirs: Vec<fs::ReadDir> = Vec::new();
        while Instant::now() < until && hits.len() < limit && seen.len() < 100_000 {
            let path = if let Some(dir) = dirs.last_mut() {
                match dir.next() {
                    Some(Ok(item)) => item.path(),
                    Some(Err(_)) => continue,
                    None => {
                        dirs.pop();
                        continue;
                    }
                }
            } else if let Some(root) = roots.next() {
                root
            } else {
                break;
            };
            if !seen.insert(path.clone()) {
                continue;
            }
            let Ok(meta) = fs::symlink_metadata(&path) else { continue };
            if meta.is_symlink() {
                continue;
            }
            #[cfg(windows)]
            {
                use std::os::windows::fs::MetadataExt;
                // Avoid junction cycles and offline placeholders.
                if meta.file_attributes() & (0x400 | 0x1000) != 0 {
                    continue;
                }
            }
            if meta.is_dir() && dirs.len() < 64 {
                if let Ok(dir) = fs::read_dir(path) {
                    dirs.push(dir);
                }
            } else if meta.is_file() && meta.len() <= MAX_FILE as u64 {
                let Ok(modified) = meta.modified() else { continue };
                if let Some(text) = self.lookup(&path, (modified, meta.len()), until) {
                    if let Some(snippet) = snippet(text, &query, until) {
                        hits.push(DocumentHit { path, snippet });
                    }
                }
            }
        }
        hits
    }

    fn lookup(&mut self, path: &Path, stamp: (SystemTime, u64), until: Instant) -> Option<&str> {
        if let Some(entry) = self.entries.get_mut(path) {
            if entry.stamp == stamp {
                entry.used = Instant::now();
                return self.entries.get(path).map(|e| &*e.text);
            }
            self.bytes -= entry.text.len();
            self.entries.remove(path);
        }
        let ext = extension(path)?;
        let bytes = bounded_read(File::open(path).ok()?, MAX_FILE, until)?;
        // Remember empty documents too (e.g. scans), but never cache an interrupted parse.
        let text = extract(&ext, bytes, until).unwrap_or_default().into_boxed_str();
        if Instant::now() >= until || text.len() > CACHE_BYTES {
            return None;
        }
        while self.entries.len() >= CACHE_ENTRIES || self.bytes + text.len() > CACHE_BYTES {
            let oldest = self.entries.iter().min_by_key(|(_, e)| e.used)?.0.clone();
            self.bytes -= self.entries.remove(&oldest)?.text.len();
        }
        self.bytes += text.len();
        self.entries.insert(path.to_owned(), Entry { stamp, used: Instant::now(), text });
        self.entries.get(path).map(|e| &*e.text)
    }
}

fn snippet(text: &str, query: &str, until: Instant) -> Option<String> {
    // ASCII folding preserves UTF-8 offsets. Overlap by one query so that even
    // a multi-byte character split between chunks remains searchable.
    const CHUNK: usize = 32 * 1024;
    let fold = query.bytes().any(|b| b.is_ascii_alphabetic());
    let mut buf = Vec::new();
    let finder = memchr::memmem::Finder::new(query.as_bytes());
    let mut offset = 0;
    let start = loop {
        if offset >= text.len() || Instant::now() >= until {
            return None;
        }
        let chunk = &text.as_bytes()[offset..text.len().min(offset + CHUNK + query.len() - 1)];
        let haystack = if fold {
            buf.clear();
            buf.extend_from_slice(chunk);
            buf.make_ascii_lowercase();
            buf.as_slice()
        } else {
            chunk
        };
        if let Some(i) = finder.find(haystack) {
            break offset + i;
        }
        offset += CHUNK;
    };
    let end = start + query.len();
    let left = text[..start].char_indices().rev().nth(39).map_or(0, |(i, _)| i);
    let right = text[end..].char_indices().nth(60).map_or(text.len(), |(i, _)| end + i);
    Some(text[left..right].split_whitespace().collect::<Vec<_>>().join(" "))
}

fn extension(path: &Path) -> Option<String> {
    let ext = path.extension()?.to_str()?.to_ascii_lowercase();
    matches!(ext.as_str(), "docx" | "xlsx" | "pptx" | "pdf" | "txt" | "md" | "csv" | "json").then_some(ext)
}

/// Returns None for unsupported, unreadable, oversized, encrypted or textless files.
pub fn extract_text(path: &Path) -> Option<String> {
    let until = Instant::now() + Duration::from_secs(5);
    let ext = extension(path)?;
    let meta = fs::symlink_metadata(path).ok()?;
    if !meta.is_file() || meta.len() > MAX_FILE as u64 {
        return None;
    }
    extract(&ext, bounded_read(File::open(path).ok()?, MAX_FILE, until)?, until)
}

/// Export only the text available to local search, without running Office or embedding active content.
pub fn export_text(src: &Path, html: bool, dir: Option<&Path>) -> Result<crate::converter::ConvertOutput, crate::converter::ConvertError> {
    use std::io::{self, Write};
    let text = extract_text(src).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "无法提取文字，请检查文档大小、加密状态或是否为扫描件"))?;
    crate::converter::write_output(src, if html { "html" } else { "txt" }, dir, 1, |out| {
        if html {
            out.write_all(b"<!doctype html><meta charset=utf-8><pre style='white-space:pre-wrap'>")?;
            for line in text.split_inclusive('\n') {
                out.write_all(line.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").as_bytes())?;
            }
            out.write_all(b"</pre>")?;
        } else {
            out.write_all(text.as_bytes())?;
        }
        Ok(())
    })
}

fn bounded_read(mut reader: impl Read, max: usize, until: Instant) -> Option<Vec<u8>> {
    let mut out = Vec::new();
    let mut buf = [0; 16384];
    while Instant::now() < until {
        let n = reader.read(&mut buf).ok()?;
        if n == 0 {
            return Some(out);
        }
        if out.len() + n > max {
            return None;
        }
        out.extend_from_slice(&buf[..n]);
    }
    None
}

fn extract(ext: &str, bytes: Vec<u8>, until: Instant) -> Option<String> {
    let text = match ext {
        "pdf" => pdf::extract(&bytes, until)?,
        "docx" | "xlsx" | "pptx" => office(ext, &bytes, until)?,
        _ => {
            if let Some(s) = utf16(&bytes) {
                s
            } else {
                let s = String::from_utf8(bytes).ok()?;
                if s.contains('\0') {
                    return None;
                }
                s.strip_prefix('\u{feff}').map(str::to_owned).unwrap_or(s)
            }
        }
    };
    (!text.trim().is_empty() && Instant::now() < until).then_some(text)
}

fn utf16(bytes: &[u8]) -> Option<String> {
    let decode = match bytes.get(..2)? {
        b"\xfe\xff" => u16::from_be_bytes,
        b"\xff\xfe" => u16::from_le_bytes,
        _ => return None,
    };
    Some(char::decode_utf16(bytes[2..].as_chunks::<2>().0.iter().copied().map(decode)).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect())
}

fn office(ext: &str, bytes: &[u8], until: Instant) -> Option<String> {
    let mut archive = ZipArchive::new(Cursor::new(bytes)).ok()?;
    if archive.len() > 10_000 {
        return None;
    }
    let mut remaining = MAX_EXPANDED;
    let mut text = String::new();
    for i in 0..archive.len() {
        if Instant::now() >= until {
            return None;
        }
        let name = archive.name_for_index(i)?.ok()?;
        let wanted = match ext {
            "docx" => name == "word/document.xml",
            "xlsx" => name == "xl/sharedStrings.xml" || (name.starts_with("xl/worksheets/sheet") && name.ends_with(".xml")),
            "pptx" => name.starts_with("ppt/slides/slide") && name.ends_with(".xml"),
            _ => false,
        };
        if !wanted {
            continue;
        }
        let file = archive.by_index(i).ok()?;
        if file.size() > remaining as u64 {
            return None;
        }
        let xml = bounded_read(file, remaining, until)?;
        remaining -= xml.len();
        xml_text(&xml, &mut text, until)?;
        text.push('\n');
    }
    Some(text)
}

// Preserve words split across formatting runs, separating paragraphs, cells and shared strings.
fn xml_text(xml: &[u8], text: &mut String, until: Instant) -> Option<()> {
    let mut reader = Reader::from_reader(xml);
    let mut in_text = false;
    let mut depth = 0u32;
    while Instant::now() < until {
        match reader.read_event().ok()? {
            Event::Start(e) => {
                depth += 1;
                if depth > 256 {
                    return None;
                }
                in_text = matches!(e.local_name().as_ref(), b"t" | b"v");
            }
            Event::End(e) => {
                depth = depth.checked_sub(1)?;
                in_text = false;
                if matches!(e.local_name().as_ref(), b"p" | b"c" | b"si" | b"row") {
                    text.push('\n');
                }
            }
            Event::Empty(e) if matches!(e.local_name().as_ref(), b"br" | b"tab") => text.push(' '),
            Event::Text(e) if in_text => text.push_str(&e.decode().ok()?),
            Event::CData(e) if in_text => text.push_str(&e.decode().ok()?),
            Event::GeneralRef(e) if in_text => {
                if let Some(c) = e.resolve_char_ref().ok()? {
                    text.push(c);
                } else {
                    text.push_str(quick_xml::escape::resolve_xml_entity(&e.decode().ok()?)?);
                }
            }
            Event::DocType(_) => return None,
            Event::Eof => return (depth == 0).then_some(()),
            _ => {}
        }
    }
    None
}
