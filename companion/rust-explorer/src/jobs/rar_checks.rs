//! archiveint can return a damaged stored RAR entry without checking its CRC.
//! Collect file checksums in stream order before allowing source removal.
use super::Progress;
use crate::zipx::crc32;
use std::io::{self, Read, Seek, SeekFrom};

fn invalid() -> io::Error {
    io::Error::other("RAR 校验信息缺失、分卷或数据损坏")
}
fn bytes<const N: usize>(input: &mut impl Read) -> io::Result<[u8; N]> {
    let mut buf = [0; N];
    input.read_exact(&mut buf)?;
    Ok(buf)
}
fn vint(input: &mut impl Read) -> io::Result<u64> {
    let mut value = 0;
    for shift in (0..63).step_by(7) {
        let [byte] = bytes(input)?;
        value |= u64::from(byte & 127) << shift;
        if byte < 128 {
            return Ok(value);
        }
    }
    Err(invalid())
}
fn block5(f: &mut impl Read, entries: &mut Vec<u32>) -> io::Result<Option<u64>> {
    let crc = u32::from_le_bytes(bytes(f)?);
    let mut raw = vec![];
    for _ in 0..4 {
        let [b] = bytes(f)?;
        raw.push(b);
        if b < 128 {
            break;
        }
    }
    let len = vint(&mut &raw[..])?;
    if len > 2 * 1024 * 1024 {
        return Err(invalid());
    }
    let offset = raw.len();
    raw.resize(offset + len as usize, 0);
    f.read_exact(&mut raw[offset..])?;
    if crc32(0, &raw) != crc {
        return Err(invalid());
    }
    let mut h = &raw[offset..];
    let kind = vint(&mut h)?;
    let flags = vint(&mut h)?;
    if flags & 24 != 0 {
        return Err(invalid());
    }
    if flags & 1 != 0 {
        vint(&mut h)?;
    }
    let data = if flags & 2 != 0 { vint(&mut h)? } else { 0 };
    match kind {
        1 => {
            if vint(&mut h)? & 1 != 0 {
                return Err(invalid());
            }
        }
        2 => {
            let file_flags = vint(&mut h)?;
            vint(&mut h)?;
            vint(&mut h)?;
            if file_flags & 2 != 0 {
                bytes::<4>(&mut h)?;
            }
            if file_flags & 1 == 0 {
                if file_flags & 4 == 0 {
                    return Err(invalid());
                }
                entries.push(u32::from_le_bytes(bytes(&mut h)?));
            }
        }
        3 => {} // service header
        5 if vint(&mut h)? & 1 == 0 => return Ok(None),
        _ => return Err(invalid()),
    }
    Ok(Some(data))
}
fn block4(f: &mut impl Read, entries: &mut Vec<u32>) -> io::Result<Option<u64>> {
    let crc = u16::from_le_bytes(bytes(f)?);
    let mut h = bytes::<5>(f)?.to_vec();
    let flags = u16::from_le_bytes([h[1], h[2]]);
    let len = u16::from_le_bytes([h[3], h[4]]) as usize;
    if len < 7 {
        return Err(invalid());
    }
    h.resize(len - 2, 0);
    f.read_exact(&mut h[5..])?;
    if crc32(0, &h) as u16 != crc {
        return Err(invalid());
    }
    let word = |i| -> io::Result<u32> { Ok(u32::from_le_bytes(bytes(&mut h.get(i..).ok_or_else(invalid)?)?)) };
    let mut data = if flags & 0x8000 != 0 { word(5)? as u64 } else { 0 };
    match h[0] {
        0x73 if flags & 1 != 0 => return Err(invalid()),
        0x74 => {
            if flags & 7 != 0 {
                return Err(invalid());
            }
            if flags & 0x100 != 0 {
                data |= (word(30)? as u64) << 32
            }
            if flags & 0xe0 != 0xe0 {
                entries.push(word(14)?)
            }
        }
        0x7b if flags & 1 == 0 => return Ok(None),
        0x7b => return Err(invalid()),
        _ => {}
    }
    Ok(Some(data))
}

pub(super) fn checksums(f: &mut std::fs::File, p: &Progress) -> io::Result<Vec<u32>> {
    let v5 = match &bytes::<7>(f)? {
        b"Rar!\x1a\x07\0" => false,
        b"Rar!\x1a\x07\x01" if bytes::<1>(f)? == [0] => true,
        _ => return Err(invalid()),
    };
    let mut entries = vec![];
    loop {
        if !p.wait() {
            return Err(io::Error::other("已取消"));
        }
        let n = if v5 { block5(f, &mut entries)? } else { block4(f, &mut entries)? };
        let Some(n) = n else { break };
        f.seek(SeekFrom::Current(n.try_into().map_err(|_| invalid())?))?;
    }
    if f.stream_position()? != f.metadata()?.len() {
        return Err(invalid());
    }
    Ok(entries)
}
