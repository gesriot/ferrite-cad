// SPDX-License-Identifier: MIT
//! Three fixed ASCII part names, stored verbatim. No extra fields or clock.

use ferritecad_types::{CadError, Result};

const TYPES: &[u8] = br#"<?xml version="1.0" encoding="UTF-8"?>
<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">
<Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>
<Default Extension="model" ContentType="application/vnd.ms-package.3dmanufacturing-3dmodel+xml"/>
</Types>"#;
const RELS: &[u8] = br#"<?xml version="1.0" encoding="UTF-8"?>
<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">
<Relationship Id="rel0" Type="http://schemas.microsoft.com/3dmanufacturing/2013/01/3dmodel" Target="/3D/3dmodel.model"/>
</Relationships>"#;

fn crc32(bytes: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0; 256];
        let mut i = 0;
        while i < 256 {
            let mut crc = i as u32;
            let mut bit = 0;
            while bit < 8 {
                crc = (crc >> 1) ^ (0xedb88320 * (crc & 1));
                bit += 1;
            }
            table[i] = crc;
            i += 1;
        }
        table
    };
    !bytes.iter().fold(u32::MAX, |crc, b| {
        TABLE[((crc as u8) ^ b) as usize] ^ (crc >> 8)
    })
}

fn size(n: usize) -> Result<u32> {
    u32::try_from(n)
        .ok()
        .filter(|n| *n < u32::MAX)
        .ok_or_else(|| CadError::input("3MF exceeds the 4 GiB ZIP limit. Choose a coarser mesh."))
}

pub(super) fn package(model: &[u8]) -> Result<Vec<u8>> {
    size(model.len().saturating_add(TYPES.len() + RELS.len() + 512))?;
    let mut out = Vec::with_capacity(model.len() + 1024);
    let mut directory = Vec::new();
    let parts = [
        ("[Content_Types].xml", TYPES),
        ("_rels/.rels", RELS),
        ("3D/3dmodel.model", model),
    ];
    for (name, data) in parts {
        let offset = size(out.len())?;
        let length = size(data.len())?;
        let crc = crc32(data);
        out.extend_from_slice(b"PK\x03\x04");
        directory.extend_from_slice(b"PK\x01\x02");
        directory.extend(20u16.to_le_bytes());
        for header in [&mut out, &mut directory] {
            // Version, flags, method, midnight on 1980-01-01.
            for field in [20u16, 0, 0, 0, 33] {
                header.extend(field.to_le_bytes());
            }
            for field in [crc, length, length] {
                header.extend(field.to_le_bytes());
            }
            header.extend((name.len() as u16).to_le_bytes());
            header.extend([0; 2]);
        }
        directory.extend([0; 10]);
        directory.extend(offset.to_le_bytes());
        directory.extend_from_slice(name.as_bytes());
        out.extend_from_slice(name.as_bytes());
        out.extend_from_slice(data);
    }
    let start = size(out.len())?;
    out.extend_from_slice(&directory);
    out.extend_from_slice(b"PK\x05\x06");
    for field in [0u16, 0, parts.len() as u16, parts.len() as u16] {
        out.extend(field.to_le_bytes());
    }
    out.extend(size(directory.len())?.to_le_bytes());
    out.extend(start.to_le_bytes());
    out.extend([0; 2]);
    Ok(out)
}

#[test]
fn standard_crc() {
    assert_eq!(crc32(b"123456789"), 0xcbf43926);
}
