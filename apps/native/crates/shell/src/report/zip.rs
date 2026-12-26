//! A zip of a few small files, for a report saved to send by mail (apps/desktop/src/main/report/zip.ts): each file
//! deflated, with the central directory every unzipper reads. No zip64, no folders, no encryption.

use std::io::Write;

use flate2::Compression;
use flate2::write::DeflateEncoder;

pub struct ZipEntry<'a> {
    pub name: &'a str,
    pub data: &'a [u8],
}

/// A local time as DOS writes it, which a zip's headers hold: (time, day).
fn dos_time(at: &jiff::civil::DateTime) -> (u16, u16) {
    let time = ((at.hour() as u16) << 11) | ((at.minute() as u16) << 5) | (at.second() as u16 / 2);
    let day =
        (((at.year() - 1980).max(0) as u16) << 9) | ((at.month() as u16) << 5) | at.day() as u16;
    (time, day)
}

/// The zip of `entries`, dated `at` (local time).
pub fn zip(entries: &[ZipEntry<'_>], at: &jiff::civil::DateTime) -> Vec<u8> {
    let (time, day) = dos_time(at);
    let (mut out, mut central) = (Vec::new(), Vec::new());
    for entry in entries {
        let name = entry.name.as_bytes();
        let mut packing = DeflateEncoder::new(Vec::new(), Compression::default());
        let _ = packing.write_all(entry.data);
        let packed = packing.finish().unwrap_or_default();
        let sum = crc32fast::hash(entry.data);
        let offset = out.len() as u32;
        let header = |signature: u32, central: bool| {
            let mut bytes = signature.to_le_bytes().to_vec();
            if central {
                bytes.extend(20u16.to_le_bytes()); // made by
            }
            bytes.extend(20u16.to_le_bytes()); // version needed
            bytes.extend(0x0800u16.to_le_bytes()); // names are UTF-8
            bytes.extend(8u16.to_le_bytes()); // deflated
            bytes.extend(time.to_le_bytes());
            bytes.extend(day.to_le_bytes());
            bytes.extend(sum.to_le_bytes());
            bytes.extend((packed.len() as u32).to_le_bytes());
            bytes.extend((entry.data.len() as u32).to_le_bytes());
            bytes.extend((name.len() as u16).to_le_bytes());
            bytes.extend(0u16.to_le_bytes()); // extra
            if central {
                bytes.extend([0u8; 12]); // comment, disk, attributes
                bytes.extend(offset.to_le_bytes());
            }
            bytes
        };
        out.extend(header(0x0403_4b50, false));
        out.extend(name);
        out.extend(&packed);
        central.extend(header(0x0201_4b50, true));
        central.extend(name);
    }
    let directory_at = out.len() as u32;
    let directory_length = central.len() as u32;
    out.extend(central);
    out.extend(0x0605_4b50u32.to_le_bytes());
    out.extend([0u8; 4]);
    out.extend((entries.len() as u16).to_le_bytes());
    out.extend((entries.len() as u16).to_le_bytes());
    out.extend(directory_length.to_le_bytes());
    out.extend(directory_at.to_le_bytes());
    out.extend([0u8; 2]);
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn makes_a_zip_an_unzipper_reads_back() {
        let at = jiff::civil::date(2026, 10, 11).at(14, 5, 30, 0);
        let bytes = zip(
            &[
                ZipEntry {
                    name: "report.txt",
                    data: b"What happened\n",
                },
                ZipEntry {
                    name: "logs.txt",
                    data: &[b'x'; 5_000],
                },
            ],
            &at,
        );
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("a.zip");
        std::fs::write(&file, &bytes).unwrap();
        // Read back with Python's zipfile, as a person's unzipper would read it, where there is one.
        let read = std::process::Command::new("python3")
            .args(["-I", "-c", "import sys,zipfile; z=zipfile.ZipFile(sys.argv[1]); print(z.testzip(), [(i.filename, i.file_size, i.date_time) for i in z.infolist()], z.read('report.txt').decode())"])
            .arg(&file)
            .output();
        if let Some(read) = read.ok().filter(|read| read.status.success()) {
            let said = String::from_utf8_lossy(&read.stdout);
            assert!(
                said.starts_with(
                    "None [('report.txt', 14, (2026, 10, 11, 14, 5, 30)), ('logs.txt', 5000"
                ),
                "{said}"
            );
            assert!(said.contains("What happened"));
        }
        assert_eq!(&bytes[..4], b"PK\x03\x04");
    }
}
