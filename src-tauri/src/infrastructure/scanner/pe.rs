//! Đọc tối thiểu PE version resource. Chỉ seek/read các section cần thiết,
//! không đọc toàn bộ file thực thi.

use std::{
    fs::File,
    io::{Read, Seek, SeekFrom},
    path::Path,
};

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct PeInfo {
    pub product_name: Option<String>,
    pub company_name: Option<String>,
    pub file_description: Option<String>,
    pub original_filename: Option<String>,
    pub file_version: Option<String>,
    pub product_version: Option<String>,
}

fn u16at(bytes: &[u8], offset: usize) -> Option<u16> {
    let slice = bytes.get(offset..offset + 2)?;
    Some(u16::from_le_bytes(slice.try_into().ok()?))
}

fn u32at(bytes: &[u8], offset: usize) -> Option<u32> {
    let slice = bytes.get(offset..offset + 4)?;
    Some(u32::from_le_bytes(slice.try_into().ok()?))
}

fn align4(value: usize) -> usize {
    (value + 3) & !3
}

fn utf16_at(bytes: &[u8], offset: usize, max_bytes: usize) -> Option<(String, usize)> {
    let end = offset.saturating_add(max_bytes).min(bytes.len());
    let mut units = Vec::new();
    let mut cursor = offset;
    while cursor + 2 <= end {
        let code = u16at(bytes, cursor)?;
        if code == 0 {
            return Some((String::from_utf16_lossy(&units), cursor + 2 - offset));
        }
        units.push(code);
        cursor += 2;
    }
    if units.is_empty() {
        None
    } else {
        Some((String::from_utf16_lossy(&units), cursor - offset))
    }
}

fn version_string(ms: u32, ls: u32) -> String {
    format!("{}.{}.{}.{}", ms >> 16, ms & 0xffff, ls >> 16, ls & 0xffff)
}

#[derive(Debug, Clone, Copy)]
struct Section {
    virtual_address: u32,
    virtual_size: u32,
    raw_pointer: u32,
    raw_size: u32,
}

fn rva_to_offset(rva: u32, size: u32, sections: &[Section]) -> Option<usize> {
    let end = rva.checked_add(size)?;
    for section in sections {
        let span = section.virtual_size.max(section.raw_size);
        if rva >= section.virtual_address && end <= section.virtual_address.saturating_add(span) {
            let delta = rva - section.virtual_address;
            if delta <= section.raw_size {
                return Some(section.raw_pointer as usize + delta as usize);
            }
        }
    }
    None
}

/// Tìm entry đầu tiên có ID numeric trong IMAGE_RESOURCE_DIRECTORY.
fn directory_entry(resource: &[u8], base: usize, wanted_id: Option<u32>) -> Option<(u32, bool)> {
    let named = u16at(resource, base + 12)? as usize;
    let ids = u16at(resource, base + 14)? as usize;
    let total = named + ids;
    let entries = base + 16;
    for index in 0..total {
        let at = entries + index * 8;
        let name = u32at(resource, at)?;
        let offset = u32at(resource, at + 4)?;
        let is_dir = offset & 0x8000_0000 != 0;
        if wanted_id.is_none() || (index >= named && Some(name) == wanted_id) {
            return Some((offset & 0x7fff_ffff, is_dir));
        }
    }
    None
}

fn parse_string_tables(resource: &[u8], mut cursor: usize, limit: usize, info: &mut PeInfo) {
    while cursor + 6 <= limit {
        let Some(block_len) = u16at(resource, cursor) else {
            break;
        };
        let block_len = block_len as usize;
        if block_len < 6 || cursor + block_len > limit {
            break;
        }
        let Some(value_len) = u16at(resource, cursor + 2) else {
            break;
        };
        let value_len = value_len as usize;
        let Some(is_text) = u16at(resource, cursor + 4) else {
            break;
        };
        let Some((key, key_len)) = utf16_at(resource, cursor + 6, block_len - 6) else {
            break;
        };
        let value_at = align4(6 + key_len);
        let block_end = cursor + block_len;
        let value_width = if is_text == 1 { 2 } else { 1 };

        if value_len == 0 && value_at < block_len {
            // `StringFileInfo` và bảng ngôn ngữ (VD `040904b0`) đều là node chứa block con.
            parse_string_tables(resource, cursor + value_at, block_end, info);
        } else if value_len > 0 && value_at + value_len * value_width <= block_len {
            if let Some((value, _)) = utf16_at(resource, cursor + value_at, block_len - value_at) {
                match key.to_lowercase().as_str() {
                    "productname" => info.product_name = Some(value),
                    "companyname" => info.company_name = Some(value),
                    "filedescription" => info.file_description = Some(value),
                    "originalfilename" => info.original_filename = Some(value),
                    _ => {}
                }
            }
        }
        cursor = block_end;
    }
}

pub fn parse_version_resource(resource: &[u8]) -> Option<PeInfo> {
    let (type_offset, type_is_dir) = directory_entry(resource, 0, Some(16))?;
    if !type_is_dir {
        return None;
    }
    let (name_offset, name_is_dir) = directory_entry(resource, type_offset as usize, None)?;
    if !name_is_dir {
        return None;
    }
    let (lang_offset, lang_is_dir) = directory_entry(resource, name_offset as usize, None)?;
    if lang_is_dir {
        return None;
    }

    let data_entry = lang_offset as usize;
    let blob_rva = u32at(resource, data_entry)? as usize;
    let blob_size = u32at(resource, data_entry + 4)? as usize;
    let blob = resource.get(blob_rva..blob_rva + blob_size)?;

    let _block_len = u16at(blob, 0)? as usize;
    let value_len = u16at(blob, 2)? as usize;
    let (key, key_len) = utf16_at(blob, 6, blob.len().saturating_sub(6))?;
    if !key.eq_ignore_ascii_case("VS_VERSION_INFO") {
        return None;
    }

    let mut info = PeInfo::default();
    let fixed_at = align4(6 + key_len);
    if value_len >= 52 {
        if let Some(signature) = u32at(blob, fixed_at) {
            if signature == 0xfeef04bd {
                let file_ms = u32at(blob, fixed_at + 8)?;
                let file_ls = u32at(blob, fixed_at + 12)?;
                let product_ms = u32at(blob, fixed_at + 16)?;
                let product_ls = u32at(blob, fixed_at + 20)?;
                info.file_version = Some(version_string(file_ms, file_ls));
                info.product_version = Some(version_string(product_ms, product_ls));
            }
        }
        let strings_at = align4(fixed_at + 52);
        parse_string_tables(blob, strings_at, blob.len(), &mut info);
    }
    Some(info)
}

pub fn read_info(path: &Path) -> Option<PeInfo> {
    let mut file = File::open(path).ok()?;
    let mut dos = [0u8; 64];
    file.read_exact(&mut dos).ok()?;
    let pe_offset = u32at(&dos, 0x3c)? as u64;
    file.seek(SeekFrom::Start(pe_offset)).ok()?;

    let mut pe = [0u8; 24];
    file.read_exact(&mut pe).ok()?;
    if &pe[0..4] != b"PE\0\0" {
        return None;
    }
    let section_count = u16at(&pe, 6)? as usize;
    let optional_size = u16at(&pe, 20)? as usize;
    let mut optional = vec![0u8; optional_size];
    file.read_exact(&mut optional).ok()?;

    let magic = u16at(&optional, 0)?;
    let directories = match magic {
        0x10b => 96,
        0x20b => 112,
        _ => return None,
    };
    let resource_rva = u32at(&optional, directories + 16)?;
    let resource_size = u32at(&optional, directories + 20)?;
    if resource_rva == 0 || resource_size == 0 || resource_size > 16 * 1024 * 1024 {
        return None;
    }

    let mut sections = Vec::with_capacity(section_count);
    for _ in 0..section_count {
        let mut section = [0u8; 40];
        file.read_exact(&mut section).ok()?;
        sections.push(Section {
            virtual_size: u32at(&section, 8)?,
            virtual_address: u32at(&section, 12)?,
            raw_size: u32at(&section, 16)?,
            raw_pointer: u32at(&section, 20)?,
        });
    }

    let resource_offset = rva_to_offset(resource_rva, resource_size, &sections)?;
    file.seek(SeekFrom::Start(resource_offset as u64)).ok()?;
    let mut resource = vec![0u8; resource_size as usize];
    file.read_exact(&mut resource).ok()?;
    parse_version_resource(&resource)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(key: &str, value: Option<&str>, extra: &[u8]) -> Vec<u8> {
        let key_utf16: Vec<u8> = key
            .encode_utf16()
            .flat_map(|u| u.to_le_bytes())
            .chain([0, 0])
            .collect();
        let value_bytes: Vec<u8> = value
            .unwrap_or("")
            .encode_utf16()
            .flat_map(|u| u.to_le_bytes())
            .chain([0, 0])
            .collect();
        let value_len = value
            .map(|_| value.unwrap().encode_utf16().count())
            .unwrap_or(0) as u16;
        let mut body = key_utf16;
        while !(6 + body.len()).is_multiple_of(4) {
            body.push(0);
        }
        if value.is_some() {
            body.extend_from_slice(&value_bytes);
        }
        body.extend_from_slice(extra);
        let mut out = Vec::new();
        out.extend_from_slice(&((6 + body.len()) as u16).to_le_bytes());
        out.extend_from_slice(&value_len.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&body);
        out
    }

    #[test]
    fn parses_fixed_version_and_strings() {
        let mut fixed = vec![0u8; 52];
        fixed[0..4].copy_from_slice(&0xfeef04bdu32.to_le_bytes());
        fixed[8..12].copy_from_slice(&0x00010002u32.to_le_bytes());
        fixed[12..16].copy_from_slice(&0x00030004u32.to_le_bytes());
        fixed[16..20].copy_from_slice(&0x00050006u32.to_le_bytes());
        fixed[20..24].copy_from_slice(&0x00070008u32.to_le_bytes());

        let product = block("ProductName", Some("VS Code"), &[]);
        let company = block("CompanyName", Some("Microsoft"), &[]);
        let table = block("040904b0", None, &[product, company].concat());
        let strings = block("StringFileInfo", None, &table);
        let mut blob = block("VS_VERSION_INFO", None, &[fixed, strings].concat());
        blob[2..4].copy_from_slice(&52u16.to_le_bytes()); // wValueLength của VS_FIXEDFILEINFO

        // Bao quanh blob bằng resource directory tối giản (type 16 → name → lang → data).
        let mut resource = vec![0u8; 16];
        resource[14..16].copy_from_slice(&1u16.to_le_bytes()); // 1 id entry
        resource.extend_from_slice(&16u32.to_le_bytes());
        resource.extend_from_slice(&(0x8000_0000u32 | 24).to_le_bytes());

        let mut type_dir = vec![0u8; 16];
        type_dir[14..16].copy_from_slice(&1u16.to_le_bytes());
        type_dir.extend_from_slice(&1u32.to_le_bytes());
        type_dir.extend_from_slice(&(0x8000_0000u32 | 48).to_le_bytes());

        let mut lang_dir = vec![0u8; 16];
        lang_dir[14..16].copy_from_slice(&1u16.to_le_bytes());
        lang_dir.extend_from_slice(&0x0409u32.to_le_bytes());
        lang_dir.extend_from_slice(&72u32.to_le_bytes());

        let mut data_entry = Vec::new();
        data_entry.extend_from_slice(&88u32.to_le_bytes());
        data_entry.extend_from_slice(&(blob.len() as u32).to_le_bytes());
        data_entry.extend_from_slice(&0u32.to_le_bytes());
        data_entry.extend_from_slice(&0u32.to_le_bytes());

        resource.extend_from_slice(&type_dir);
        resource.extend_from_slice(&lang_dir);
        resource.extend_from_slice(&data_entry);
        resource.extend_from_slice(&blob);

        let info = parse_version_resource(&resource).unwrap();
        assert_eq!(info.file_version.as_deref(), Some("1.2.3.4"));
        assert_eq!(info.product_version.as_deref(), Some("5.6.7.8"));
        assert_eq!(info.product_name.as_deref(), Some("VS Code"));
        assert_eq!(info.company_name.as_deref(), Some("Microsoft"));
    }
}
