use super::*;
use flate2::{write::ZlibEncoder, Compression};
use std::io::Write;
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

fn package(path: &Path, parts: &[(&str, &str)]) {
    let mut zip = ZipWriter::new(File::create(path).unwrap());
    let options = SimpleFileOptions::default().compression_method(CompressionMethod::Deflated);
    zip.start_file("[Content_Types].xml", options).unwrap();
    zip.write_all(br#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="xml" ContentType="application/xml"/></Types>"#).unwrap();
    for (name, content) in parts {
        zip.start_file(name, options).unwrap();
        zip.write_all(content.as_bytes()).unwrap();
    }
    zip.finish().unwrap();
}

fn pdf(content: &[u8], compress: bool) -> Vec<u8> {
    let mut bytes = b"%PDF-1.4\n".to_vec();
    let mut offsets = Vec::new();
    for (id, dict) in [
        "<< /Type /Catalog /Pages 2 0 R >>",
        "<< /Type /Pages /Kids [3 0 R] /Count 1 >>",
        "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 300 300] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>",
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>",
    ]
    .iter()
    .enumerate()
    {
        offsets.push(bytes.len());
        writeln!(bytes, "{} 0 obj\n{dict}\nendobj", id + 1).unwrap();
    }
    let (filter, data) = if compress {
        let mut z = ZlibEncoder::new(Vec::new(), Compression::default());
        z.write_all(content).unwrap();
        ("/Filter /FlateDecode", z.finish().unwrap())
    } else {
        ("", content.to_vec())
    };
    offsets.push(bytes.len());
    writeln!(bytes, "5 0 obj\n<< {filter} /Length {} >>\nstream", data.len()).unwrap();
    bytes.extend(data);
    writeln!(bytes, "\nendstream\nendobj").unwrap();
    let xref = bytes.len();
    writeln!(bytes, "xref\n0 6\n0000000000 65535 f ").unwrap();
    for offset in offsets {
        writeln!(bytes, "{offset:010} 00000 n ").unwrap();
    }
    writeln!(bytes, "trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF").unwrap();
    bytes
}

const TIME: Duration = Duration::from_secs(3);

#[test]
fn compressed_office_parts_and_nested_directory_search() {
    let root = crate::test_dir("office");
    let dir = root.join("工作");
    fs::create_dir(&dir).unwrap();
    let word = dir.join("通知.docx");
    package(
        &word,
        &[
            (
                "word/document.xml",
                r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body><w:p><w:r><w:t>年会</w:t></w:r><w:r><w:t>通知 &amp; &#x65E5;程</w:t></w:r></w:p></w:body></w:document>"#,
            ),
            ("word/styles.xml", "<t>ignore me</t>"),
        ],
    );
    let sheet = dir.join("预算.xlsx");
    package(
        &sheet,
        &[
            ("xl/sharedStrings.xml", r#"<sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><si><t>年会预算</t></si></sst>"#),
            ("xl/worksheets/sheet1.xml", r#"<worksheet><sheetData><row><c t="s"><v>0</v></c><c><v>98765</v></c></row></sheetData></worksheet>"#),
            ("xl/worksheets/sheet2.xml", r#"<worksheet><sheetData><row><c t="inlineStr"><is><t>明细</t></is></c></row></sheetData></worksheet>"#),
        ],
    );
    let slides = dir.join("演讲.pptx");
    package(
        &slides,
        &[
            (
                "ppt/slides/slide1.xml",
                r#"<p:sld xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main"><a:p><a:r><a:t>年会开场</a:t></a:r></a:p></p:sld>"#,
            ),
            ("ppt/slides/slide2.xml", "<sld><p><t>问答</t></p></sld>"),
        ],
    );
    assert_eq!(extract_text(&word).unwrap().trim(), "年会通知 & 日程");
    let mut index = DocumentIndex::default();
    for (query, expected) in [("年会通知", &word), ("年会预算", &sheet), ("98765", &sheet), ("明细", &sheet), ("问答", &slides)] {
        let hits = index.search(&[&root, &dir], query, TIME, 10);
        assert_eq!(hits.len(), 1);
        assert_eq!(&hits[0].path, expected);
        assert!(hits[0].snippet.contains(query));
    }
    assert_eq!(index.search(&[&root], "年会", TIME, 2).len(), 2);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn plain_and_compressed_pdf_strings_arrays_and_unicode() {
    let root = crate::test_dir("streams");
    let mut index = DocumentIndex::default();
    for compress in [true, false] {
        let file = root.join(format!("text-{compress}.pdf"));
        fs::write(&file, pdf(br"BT /F1 12 Tf 20 200 Td (Carey\040\(plan\)) Tj [(Win) -30 (dows)] TJ <FEFF5E744F1A> Tj ET", compress)).unwrap();
        let text = extract_text(&file).unwrap();
        assert!(text.contains("Carey (plan)Windows年会"), "{text}");
    }
    assert_eq!(index.search(&[&root], "windows年会", TIME, 4).len(), 2);
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn snippets_cache_and_invalidation() {
    let split = format!("{}年会ABC", "x".repeat(32767));
    assert!(snippet(&split, "年会abc", Instant::now() + TIME).unwrap().ends_with("年会ABC"));
    let root = crate::test_dir("cache");
    let path = root.join("记录.MD");
    fs::write(&path, format!("{}开场 CareyDesk 总结{}", "前".repeat(90), "后".repeat(90))).unwrap();
    let mut index = DocumentIndex::default();
    let hits = index.search(&[&root], "careydesk", TIME, 4);
    assert_eq!(hits[0].path, path);
    assert!(hits[0].snippet.contains("开场 CareyDesk 总结") && hits[0].snippet.chars().count() <= 109);
    let entry = index.entries[&path].text.as_ptr();
    assert_eq!(index.search(&[&root], "总结", TIME, 4).len(), 1);
    assert_eq!(entry, index.entries[&path].text.as_ptr());
    fs::write(&path, "改稿").unwrap();
    assert!(index.search(&[&root], "总结", TIME, 4).is_empty());
    let stamp = index.entries[&path].stamp;
    fs::write(&path, "定稿").unwrap();
    File::options().write(true).open(&path).unwrap().set_modified(stamp.0 + TIME).unwrap();
    assert_eq!(index.search(&[&root], "定稿", TIME, 4).len(), 1);
    assert_eq!(index.bytes, "定稿".len());
    for ext in ["txt", "json", "csv"] {
        fs::write(root.join(format!("file.{ext}")), r#"{"版本":"定稿"}"#).unwrap();
    }
    assert_eq!(index.search(&[&root], "定稿", TIME, 10).len(), 4);
    assert!(index.search(&[&root], "定稿", Duration::ZERO, 4).is_empty());
    assert!(index.search(&[&root], " ", TIME, 4).is_empty());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn unreadable_broken_or_oversize_documents_are_skipped() {
    let root = crate::test_dir("skips");
    let mut encrypted = pdf(b"BT (private) Tj ET", false);
    encrypted.extend_from_slice(b"/Encrypt 8 0 R");
    for (name, data) in [
        ("encrypted.pdf", encrypted),
        ("scan.pdf", pdf(b"q /Image1 Do Q", true)),
        ("truncated.pdf", b"%PDF-1.4\nstream\nBT (private) Tj".to_vec()),
        ("bad.pdf", pdf(b"BT (private Tj ET", true)),
        ("broken.docx", b"not a zip".to_vec()),
        ("binary.txt", vec![0, 255, 17]),
        ("skip.exe", b"private".to_vec()),
    ] {
        let file = root.join(name);
        fs::write(&file, data).unwrap();
        assert_eq!(extract_text(&file), None, "{name}");
    }
    let malformed = root.join("broken.pptx");
    package(&malformed, &[("ppt/slides/slide1.xml", "<t>private</p>")]);
    assert_eq!(extract_text(&malformed), None);
    let huge = root.join("huge.txt");
    File::create(&huge).unwrap().set_len(MAX_FILE as u64 + 1).unwrap();
    assert!(extract_text(&huge).is_none());
    assert!(bounded_read(&b"excess"[..], 2, Instant::now() + TIME).is_none());
    assert!(DocumentIndex::default().search(&[&root], "private", TIME, 10).is_empty());
    fs::remove_dir_all(root).unwrap();
}

#[test]
fn document_outputs_escape_markup_and_never_overwrite() {
    let root = crate::test_dir("document-export");
    let source = root.join("input.pdf");
    fs::write(&source, pdf(b"BT /F1 12 Tf (<b> & notes) Tj ET", false)).unwrap();
    let txt = export_text(&source, false, None).unwrap();
    assert!(fs::read_to_string(&txt.path).unwrap().contains("<b> & notes"));
    assert_ne!(txt.path, export_text(&source, false, None).unwrap().path);
    let html = export_text(&source, true, None).unwrap();
    let body = fs::read_to_string(&html.path).unwrap();
    assert!(body.contains("&lt;b&gt; &amp; notes") && !body.contains("<b>"));
    let scan = root.join("scan.pdf");
    fs::write(&scan, pdf(b"q /Image1 Do Q", false)).unwrap();
    assert!(export_text(&scan, false, None).is_err());
    assert!(!root.join("scan_converted.txt").exists());
}
