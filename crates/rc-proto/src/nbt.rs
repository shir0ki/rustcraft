//! Binary NBT, UUID, and biome palette parsing helpers for Java Edition packets.

use crate::ProtoError;
use crate::chunk::read_i32_be;

pub(crate) fn read_i16_be(buf: &[u8], cursor: &mut usize) -> Result<i16, ProtoError> {
    if *cursor + 2 > buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let v = i16::from_be_bytes([buf[*cursor], buf[*cursor + 1]]);
    *cursor += 2;
    Ok(v)
}

pub(crate) fn read_uuid(buf: &[u8], cursor: &mut usize) -> Result<[u8; 16], ProtoError> {
    if *cursor + 16 > buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let mut out = [0u8; 16];
    out.copy_from_slice(&buf[*cursor..*cursor + 16]);
    *cursor += 16;
    Ok(out)
}

pub(crate) fn read_nbt_color_field(
    buf: &[u8],
    cursor: &mut usize,
    tag: u8,
) -> Result<Option<u32>, ProtoError> {
    match tag {
        3 => {
            if *cursor + 4 > buf.len() {
                return Err(ProtoError::UnexpectedEof);
            }
            let v = i32::from_be_bytes([
                buf[*cursor],
                buf[*cursor + 1],
                buf[*cursor + 2],
                buf[*cursor + 3],
            ]);
            *cursor += 4;
            Ok(Some((v as u32) & 0x00FF_FFFF))
        }
        8 => {
            if *cursor + 2 > buf.len() {
                return Err(ProtoError::UnexpectedEof);
            }
            let slen = u16::from_be_bytes([buf[*cursor], buf[*cursor + 1]]) as usize;
            *cursor += 2;
            if *cursor + slen > buf.len() {
                return Err(ProtoError::UnexpectedEof);
            }
            let s = std::str::from_utf8(&buf[*cursor..*cursor + slen]).unwrap_or("");
            *cursor += slen;
            Ok(crate::java_registry::parse_biome_color_str(s))
        }
        other => {
            skip_nbt_payload(buf, cursor, other, 1)?;
            Ok(None)
        }
    }
}

#[allow(dead_code)]
pub(crate) fn parse_biome_nbt_compound(
    buf: &[u8],
    cursor: &mut usize,
    entry_id: &str,
) -> Result<crate::java_registry::BiomeAtmosphere, ProtoError> {
    use crate::java_registry::{BiomeAtmosphere, srgb_u32_to_linear};
    let mut atmo = BiomeAtmosphere {
        id: entry_id.to_owned(),
        sky_color: srgb_u32_to_linear(0x78A7FF),
        fog_color: srgb_u32_to_linear(0xC0D8FF),
        water_color: srgb_u32_to_linear(0x3F76E4),
        grass_color: None,
        foliage_color: None,
        temperature: 0.8,
    };
    loop {
        if *cursor >= buf.len() {
            return Err(ProtoError::UnexpectedEof);
        }
        let child_tag = buf[*cursor];
        *cursor += 1;
        if child_tag == 0 {
            break;
        }
        if *cursor + 2 > buf.len() {
            return Err(ProtoError::UnexpectedEof);
        }
        let nlen = u16::from_be_bytes([buf[*cursor], buf[*cursor + 1]]) as usize;
        *cursor += 2;
        if *cursor + nlen > buf.len() {
            return Err(ProtoError::UnexpectedEof);
        }
        let key = std::str::from_utf8(&buf[*cursor..*cursor + nlen]).unwrap_or("");
        *cursor += nlen;

        if key == "temperature" && child_tag == 5 {
            if *cursor + 4 > buf.len() {
                return Err(ProtoError::UnexpectedEof);
            }
            let temp = f32::from_be_bytes([
                buf[*cursor],
                buf[*cursor + 1],
                buf[*cursor + 2],
                buf[*cursor + 3],
            ]);
            if temp.is_finite() {
                atmo.temperature = temp.clamp(-2.0, 4.0);
            }
            *cursor += 4;
        } else if (key == "effects" || key == "attributes") && child_tag == 10 {
            loop {
                if *cursor >= buf.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let etag = buf[*cursor];
                *cursor += 1;
                if etag == 0 {
                    break;
                }
                if *cursor + 2 > buf.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let elen = u16::from_be_bytes([buf[*cursor], buf[*cursor + 1]]) as usize;
                *cursor += 2;
                if *cursor + elen > buf.len() {
                    return Err(ProtoError::UnexpectedEof);
                }
                let ekey = std::str::from_utf8(&buf[*cursor..*cursor + elen]).unwrap_or("");
                *cursor += elen;
                match ekey {
                    "grass_color" => {
                        if let Some(rgb) = read_nbt_color_field(buf, cursor, etag)? {
                            atmo.grass_color = Some(srgb_u32_to_linear(rgb));
                        }
                    }
                    "foliage_color" => {
                        if let Some(rgb) = read_nbt_color_field(buf, cursor, etag)? {
                            atmo.foliage_color = Some(srgb_u32_to_linear(rgb));
                        }
                    }
                    "water_color" => {
                        if let Some(rgb) = read_nbt_color_field(buf, cursor, etag)? {
                            atmo.water_color = srgb_u32_to_linear(rgb);
                        }
                    }
                    "fog_color" | "minecraft:visual/fog_color" => {
                        if let Some(rgb) = read_nbt_color_field(buf, cursor, etag)? {
                            atmo.fog_color = srgb_u32_to_linear(rgb);
                        }
                    }
                    "sky_color" | "minecraft:visual/sky_color" => {
                        if let Some(rgb) = read_nbt_color_field(buf, cursor, etag)? {
                            atmo.sky_color = srgb_u32_to_linear(rgb);
                        }
                    }
                    _ => skip_nbt_payload(buf, cursor, etag, 2)?,
                }
            }
        } else {
            skip_nbt_payload(buf, cursor, child_tag, 1)?;
        }
    }
    Ok(atmo)
}

pub(crate) fn skip_nbt_payload(
    buf: &[u8],
    c: &mut usize,
    tag: u8,
    depth: u8,
) -> Result<(), ProtoError> {
    if depth > 24 {
        return Err(ProtoError::Io("NBT skip depth exceeded".to_owned()));
    }
    let advance = |buf: &[u8], c: &mut usize, n: usize| -> Result<(), ProtoError> {
        if (*c).checked_add(n).is_none_or(|end| end > buf.len()) {
            return Err(ProtoError::UnexpectedEof);
        }
        *c += n;
        Ok(())
    };
    let read_u8 = |buf: &[u8], c: &mut usize| -> Result<u8, ProtoError> {
        if *c >= buf.len() {
            return Err(ProtoError::UnexpectedEof);
        }
        let v = buf[*c];
        *c += 1;
        Ok(v)
    };
    let read_u16_be = |buf: &[u8], c: &mut usize| -> Result<u16, ProtoError> {
        if *c + 2 > buf.len() {
            return Err(ProtoError::UnexpectedEof);
        }
        let v = u16::from_be_bytes([buf[*c], buf[*c + 1]]);
        *c += 2;
        Ok(v)
    };
    match tag {
        0 => Ok(()),
        1 => advance(buf, c, 1),
        2 => advance(buf, c, 2),
        3 | 5 => advance(buf, c, 4),
        4 | 6 => advance(buf, c, 8),
        7 => {
            let n = read_i32_be(buf, c)?;
            if n < 0 {
                return Err(ProtoError::Io(format!("negative NBT byte array len: {n}")));
            }
            advance(buf, c, n as usize)
        }
        8 => {
            let n = read_u16_be(buf, c)? as usize;
            advance(buf, c, n)
        }
        9 => {
            let elem_tag = read_u8(buf, c)?;
            let n = read_i32_be(buf, c)?;
            if n < 0 || (elem_tag == 0 && n > 0) || (n as usize) > buf.len().saturating_sub(*c) {
                return Err(ProtoError::Io(format!(
                    "invalid NBT list len: {n} (elem={elem_tag})"
                )));
            }
            for _ in 0..(n as usize) {
                skip_nbt_payload(buf, c, elem_tag, depth + 1)?;
            }
            Ok(())
        }
        10 => loop {
            let t = read_u8(buf, c)?;
            if t == 0 {
                return Ok(());
            }
            let name_len = read_u16_be(buf, c)? as usize;
            advance(buf, c, name_len)?;
            skip_nbt_payload(buf, c, t, depth + 1)?;
        },
        11 => {
            let n = read_i32_be(buf, c)?;
            if n < 0 {
                return Err(ProtoError::Io(format!("negative NBT int array len: {n}")));
            }
            let bytes = (n as usize)
                .checked_mul(4)
                .ok_or_else(|| ProtoError::Io("NBT int array overflow".to_owned()))?;
            advance(buf, c, bytes)
        }
        12 => {
            let n = read_i32_be(buf, c)?;
            if n < 0 {
                return Err(ProtoError::Io(format!("negative NBT long array len: {n}")));
            }
            let bytes = (n as usize)
                .checked_mul(8)
                .ok_or_else(|| ProtoError::Io("NBT long array overflow".to_owned()))?;
            advance(buf, c, bytes)
        }
        other => Err(ProtoError::Io(format!("unknown NBT tag: {other}"))),
    }
}

pub(crate) fn skip_anonymous_nbt(buf: &[u8], c: &mut usize) -> Result<(), ProtoError> {
    if *c >= buf.len() {
        return Err(ProtoError::UnexpectedEof);
    }
    let tag = buf[*c];
    *c += 1;
    skip_nbt_payload(buf, c, tag, 0)
}
