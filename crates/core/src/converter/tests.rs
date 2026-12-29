use super::*;
use flate2::read::ZlibDecoder;
use std::io::Read;

fn png(path: &Path, value: u8, alpha: u8) {
    RgbaImage::from_pixel(320, 160, image::Rgba([value, 10, 20, alpha])).save(path).unwrap();
}

#[test]
fn image_round_trips_and_collision_protection() {
    let dir = crate::test_dir("formats");
    let src = dir.join("图片.PNG");
    png(&src, 123, 255);
    assert_eq!(available_targets(&src).len(), 6);
    assert!(!available_targets(&src).contains(&ConvertTarget::Png));
    assert!(available_targets(Path::new("file.pdf")).is_empty());
    let out = dir.join("out");
    for (target, magic) in
        [(ConvertTarget::Jpeg, b"\xff\xd8\xff".as_slice()), (ConvertTarget::WebP, b"RIFF"), (ConvertTarget::Bmp, b"BM"), (ConvertTarget::Ico, b"\0\0\x01\0"), (ConvertTarget::Gif, b"GIF8")]
    {
        let result = convert_file(&src, target, Some(&out)).unwrap();
        assert_eq!(result.path.parent(), Some(out.as_path()));
        let bytes = fs::read(&result.path).unwrap();
        assert!(bytes.starts_with(magic));
        let decoded = image::load_from_memory(&bytes).unwrap();
        let dimensions = if target == ConvertTarget::Ico { (256, 256) } else { (320, 160) };
        assert_eq!((decoded.width(), decoded.height()), dimensions);
        let back = convert_file(&result.path, ConvertTarget::Png, None).unwrap();
        assert_eq!(image::image_dimensions(&back.path).unwrap(), dimensions);
    }
    let occupied = dir.join("图片_converted.webp");
    fs::write(&occupied, b"keep").unwrap();
    let next = convert_file(&src, ConvertTarget::WebP, None).unwrap();
    assert_eq!(next.path, dir.join("图片_converted (1).webp"));
    assert_eq!(fs::read(occupied).unwrap(), b"keep");
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn single_and_multi_page_pdf_have_valid_xref_and_lossless_streams() {
    let dir = crate::test_dir("pdf");
    let a = dir.join("a.png");
    let b = dir.join("b.png");
    png(&a, 100, 255);
    png(&b, 200, 120);
    let one = convert_file(&a, ConvertTarget::Pdf, None).unwrap();
    assert_eq!(one.pages, 1);
    assert!(String::from_utf8_lossy(&fs::read(&one.path).unwrap()).contains("/Count 1 /Kids [3 0 R "));
    let both = images_to_pdf(&[&a, &b], None).unwrap();
    assert_eq!(both.pages, 2);
    assert_ne!(one.path, both.path);
    let bytes = fs::read(both.path).unwrap();
    assert!(bytes.starts_with(b"%PDF-1.4\n") && bytes.ends_with(b"%%EOF\n"));
    let text = String::from_utf8_lossy(&bytes);
    assert!(text.contains("/Count 2 /Kids [3 0 R 6 0 R "));
    assert!(text.contains("/SMask 9 0 R"));
    let xref: usize = text.lines().rev().nth(1).unwrap().parse().unwrap();
    let mut lines = std::str::from_utf8(&bytes[xref..]).unwrap().lines();
    assert_eq!(lines.next(), Some("xref"));
    assert_eq!(lines.next(), Some("0 10"));
    assert_eq!(lines.next(), Some("0000000000 65535 f "));
    for id in 1..=9 {
        let offset: usize = lines.next().unwrap()[..10].parse().unwrap();
        let obj = &bytes[offset..];
        assert!(obj.starts_with(format!("{id} 0 obj\n").as_bytes()));
        if matches!(id, 5 | 8 | 9) {
            let start = obj.windows(7).position(|w| w == b"stream\n").unwrap() + 7;
            let mut pixels = Vec::new();
            let header = std::str::from_utf8(&obj[..start]).unwrap();
            let length: usize = header.split("/Length").nth(1).unwrap().split_whitespace().next().unwrap().parse().unwrap();
            assert!(obj[start + length..].starts_with(b"\nendstream"));
            ZlibDecoder::new(&obj[start..start + length]).read_to_end(&mut pixels).unwrap();
            let pixel: &[u8] = match id {
                5 => &[100, 10, 20],
                8 => &[200, 10, 20],
                _ => &[120],
            };
            assert_eq!(pixels, pixel.repeat(320 * 160));
        }
    }
    fs::remove_dir_all(dir).unwrap();
}

#[test]
fn failed_batch_does_not_leave_partial_output() {
    let dir = crate::test_dir("bad-batch");
    let a = dir.join("a.png");
    let b = dir.join("bad.png");
    png(&a, 0, 255);
    fs::write(&b, b"not a png").unwrap();
    assert!(images_to_pdf(&[a, b], None).is_err());
    assert!(!dir.join("a_converted.pdf").exists());
    assert!(matches!(images_to_pdf(&[] as &[&Path], None), Err(ConvertError::EmptyInput)));
    fs::remove_dir_all(dir).unwrap();
}
