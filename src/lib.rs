#![forbid(unsafe_code)]
//! SigmaOS-efi-variables — EFI variable store inspector.
//!
//! Parses /sys/firmware/efi/efivars files (each file = one EFI var:
//! 4-byte attributes + name\0 + data). Reports SecureBoot, BootOrder,
//! and custom SigmaOS vars.

use std::path::Path;

#[derive(Debug, Clone)]
pub struct EfiVar {
    pub name: String, // "Boot0000" etc (guid stripped)
    pub guid: String,
    pub attributes: u32,
    pub data: Vec<u8>,
    pub file: String,
}

impl EfiVar {
    /// EFI variable attributes bits.
    pub fn is_boot_service(&self) -> bool {
        self.attributes & 0x2 != 0
    }
    pub fn is_runtime(&self) -> bool {
        self.attributes & 0x4 != 0
    }
    pub fn is_nonvolatile(&self) -> bool {
        self.attributes & 0x1 != 0
    }

    /// UTF-16LE data → String (EFI strings are UCS-2).
    pub fn utf16_string(&self) -> Option<String> {
        if !self.data.len().is_multiple_of(2) {
            return None;
        }
        let units: Vec<u16> = self
            .data
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_le_bytes(*c))
            .collect();
        let s: String = units
            .iter()
            .take_while(|&&u| u != 0)
            .map(|&u| char::from_u32(u as u32).unwrap_or('\u{FFFD}'))
            .collect();
        if s.is_empty() {
            None
        } else {
            Some(s)
        }
    }

    /// Boot#### load option: UTF-16 description + device path bytes.
    pub fn boot_description(&self) -> Option<String> {
        self.utf16_string()
    }
}

/// Parse one efivars file.
pub fn parse_var(file_name: &str, data: &[u8]) -> Option<EfiVar> {
    if data.len() < 4 {
        return None;
    }
    let attributes = u32::from_le_bytes([data[0], data[1], data[2], data[3]]);
    // next 16 bytes = EFI_GUID (little-endian fields), then name\0
    if data.len() < 4 + 16 {
        return None;
    }
    let guid_bytes = &data[4..20];
    let guid = format!(
        "{:02x}{:02x}{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}-{:02x}{:02x}{:02x}{:02x}{:02x}{:02x}",
        guid_bytes[3], guid_bytes[2], guid_bytes[1], guid_bytes[0],
        guid_bytes[5], guid_bytes[4],
        guid_bytes[7], guid_bytes[6],
        guid_bytes[8], guid_bytes[9],
        guid_bytes[10], guid_bytes[11], guid_bytes[12], guid_bytes[13], guid_bytes[14], guid_bytes[15],
    );
    let rest = &data[20..];
    let nul = rest.iter().position(|&b| b == 0)?;
    let name = String::from_utf8_lossy(&rest[..nul]).to_string();
    let payload = rest[nul + 1..].to_vec();
    Some(EfiVar {
        name,
        guid,
        attributes,
        data: payload,
        file: file_name.to_string(),
    })
}

/// Scan efivars dir.
pub fn scan(dir: &Path) -> Vec<EfiVar> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else {
        return out;
    };
    for e in rd.flatten() {
        let p = e.path();
        if !p.is_file() {
            continue;
        }
        if let Ok(data) = std::fs::read(&p) {
            if let Some(v) = parse_var(&e.file_name().to_string_lossy(), &data) {
                out.push(v);
            }
        }
    }
    out.sort_by(|a, b| a.file.cmp(&b.file));
    out
}

/// Well-known EFI GUIDs (subset).
pub fn guid_name(guid: &str) -> Option<&'static str> {
    Some(match guid.to_lowercase().as_str() {
        "8be4df61-93ca-11d2-aa0d-00e098032b8c" => "global-variable",
        "77fa9abd-0359-4d32-bd60-28f4e78f784b" => "image-security-database",
        "d719b2cb-3d3a-4596-a3bc-dad00e67656f" => "secure-boot",
        "ec87d643-eba4-4bb5-a1e5-3f3e36b20da9" => "cert-db",
        "aaf32c78-947b-439a-a180-2e144ec37792" => "vendor-guid",
        _ => return None,
    })
}

/// SecureBoot state: db var "SecureBoot" = 1 means enabled.
pub fn secureboot_state(vars: &[EfiVar]) -> Option<bool> {
    vars.iter()
        .find(|v| v.name == "SecureBoot")
        .and_then(|v| v.data.first().map(|&b| b == 1))
}

/// Boot order from BootOrder var (u16 LE array).
pub fn boot_order(vars: &[EfiVar]) -> Vec<u16> {
    vars.iter()
        .find(|v| v.name == "BootOrder")
        .map(|v| {
            v.data
                .as_chunks::<2>()
                .0
                .iter()
                .map(|c| u16::from_le_bytes(*c))
                .collect()
        })
        .unwrap_or_default()
}

/// Boot#### entries sorted by BootOrder.
pub fn boot_entries(vars: &[EfiVar]) -> Vec<&EfiVar> {
    let order = boot_order(vars);
    let mut boots: Vec<&EfiVar> = vars
        .iter()
        .filter(|v| {
            v.name.starts_with("Boot")
                && v.name.len() == 8
                && v.name[4..].chars().all(|c| c.is_ascii_hexdigit())
        })
        .collect();
    boots.sort_by_key(|v| {
        let n = u16::from_str_radix(&v.name[4..], 16).unwrap_or(u16::MAX);
        order.iter().position(|&x| x == n).unwrap_or(usize::MAX)
    });
    boots
}

#[cfg(test)]
mod tests {
    use super::*;

    fn make_var(name: &str, attrs: u32, payload: &[u8]) -> Vec<u8> {
        let mut d = Vec::new();
        d.extend_from_slice(&attrs.to_le_bytes());
        // dummy guid (16 bytes)
        d.extend_from_slice(&[0xAA; 16]);
        d.extend_from_slice(name.as_bytes());
        d.push(0);
        d.extend_from_slice(payload);
        d
    }

    #[test]
    fn parse_basic() {
        let data = make_var("SecureBoot", 0x7, &[1]);
        let v = parse_var(
            "efivars/SecureBoot-8be4df61-93ca-11d2-aa0d-00e098032b8c",
            &data,
        )
        .unwrap();
        assert_eq!(v.name, "SecureBoot");
        assert_eq!(v.attributes, 0x7);
        assert_eq!(v.data, vec![1]);
        assert!(v.is_nonvolatile() && v.is_boot_service() && v.is_runtime());
    }

    #[test]
    fn utf16_decode() {
        let payload: Vec<u8> = "Hi\0"
            .encode_utf16()
            .flat_map(|u| u.to_le_bytes())
            .collect();
        let data = make_var("Test", 0x7, &payload);
        let v = parse_var("f", &data).unwrap();
        assert_eq!(v.utf16_string().as_deref(), Some("Hi"));
    }

    #[test]
    fn boot_order_parse() {
        let payload = [0x00, 0x00, 0x01, 0x00]; // Boot0000, Boot0001
        let mut d = Vec::new();
        d.extend_from_slice(&7u32.to_le_bytes());
        d.extend_from_slice(&[0xAA; 16]);
        d.extend_from_slice(b"BootOrder\0");
        d.extend_from_slice(&payload);
        let v = parse_var("f", &d).unwrap();
        assert_eq!(boot_order(&[v]), vec![0, 1]);
    }
}
