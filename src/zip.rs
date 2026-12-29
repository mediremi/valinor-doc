//! The files in a zip, as .docx uses it.

use crate::bytes::{slice, u16_at, u32_at, usize_at};
use crate::{Refusal, Result};
use std::collections::HashMap;

/// Of all that's read from one zip, and decompressed. A document of a thousand pages has
/// some 20 MB.
const MAX_BYTES: usize = 128 * 1024 * 1024;

/// How much of a compressed file is read for its start
const MAX_START: usize = 4096;

/// The end of a zip, before a comment of up to 64 KB
const END_BYTES: usize = 22;
const MAX_COMMENT: usize = 65_535;

pub struct Zip<'a> {
    file: &'a [u8],
    entries: HashMap<String, Entry<'a>>,
    bytes_left: usize,
}

struct Entry<'a> {
    /// Its place in the zip's list, and its name as it is there
    index: u16,
    name: &'a [u8],
    flags: u16,
    method: u16,
    /// When it was changed: two bytes of time, then two of date
    time: u32,
    /// What its content's checksum should be
    checksum: u32,
    compressed: usize,
    /// How long it says that its content is
    size: usize,
    at: usize,
}

impl<'a> Zip<'a> {
    pub fn open(file: &'a [u8]) -> Result<Self> {
        let last = file
            .len()
            .checked_sub(END_BYTES)
            .ok_or(Refusal::Unreadable)?;
        let end = (last.saturating_sub(MAX_COMMENT)..=last)
            .rev()
            .find(|&at| file[at..].starts_with(b"PK\x05\x06"))
            .ok_or(Refusal::Unreadable)?;

        let mut entries = HashMap::new();
        let mut at = usize_at(file, end + 16)?;
        for index in 0..u16_at(file, end + 10)? {
            if slice(file, at, 4)? != b"PK\x01\x02" {
                return Err(Refusal::Unreadable);
            }
            let name_length = u16_at(file, at + 28)? as usize;
            let extra_length = u16_at(file, at + 30)? as usize;
            let comment_length = u16_at(file, at + 32)? as usize;
            let name = slice(file, at + 46, name_length)?;
            let mut entry = Entry {
                index,
                name,
                flags: u16_at(file, at + 8)?,
                method: u16_at(file, at + 10)?,
                time: u32_at(file, at + 12)?,
                checksum: u32_at(file, at + 16)?,
                compressed: usize_at(file, at + 20)?,
                size: usize_at(file, at + 24)?,
                at: usize_at(file, at + 42)?,
            };
            let extra = slice(file, at + 46 + name_length, extra_length)?;
            entry.read_long_sizes(extra)?;
            let name = simple(&String::from_utf8_lossy(name));
            entries.entry(name).or_insert(entry);
            at += 46 + name_length + extra_length + comment_length;
        }
        Ok(Self {
            file,
            entries,
            bytes_left: MAX_BYTES,
        })
    }

    /// A file's content, or None if there's no such file.
    pub fn read(&mut self, name: &str) -> Result<Option<Vec<u8>>> {
        let Some(entry) = self.entries.get(&simple(name)) else {
            return Ok(None);
        };
        let data = entry.data(self.file)?;
        // Something small can take long to decompress to nothing, for many names
        let left = self.bytes_left.checked_sub(data.len());
        self.bytes_left = left.ok_or(Refusal::TooMuch)?;
        let content = match entry.method {
            0 => data.to_vec(),
            8 => inflate(data, self.bytes_left)?,
            _ => return Err(Refusal::Unreadable),
        };
        if checksum(&content) != entry.checksum {
            return Err(Refusal::Unreadable);
        }
        self.bytes_left = self.bytes_left.saturating_sub(content.len());
        Ok(Some(content))
    }

    /// Up to so many bytes of a file's start, which aren't checked, and how long it says
    /// that it is.
    pub fn start_of(&self, name: &str, most: usize) -> Result<Option<(Vec<u8>, usize)>> {
        use miniz_oxide::inflate::decompress_to_vec_with_limit;
        let Some(entry) = self.entries.get(&simple(name)) else {
            return Ok(None);
        };
        // The rest isn't needed for so little
        let data = entry.data(self.file)?;
        let data = &data[..data.len().min(MAX_START)];
        let mut start = match entry.method {
            0 => data[..data.len().min(most)].to_vec(),
            8 => decompress_to_vec_with_limit(data, most).unwrap_or_else(|error| error.output),
            _ => return Err(Refusal::Unreadable),
        };
        start.truncate(most);
        Ok(Some((start, entry.size)))
    }

    /// The files' names, in lower case.
    pub fn names(&self) -> impl Iterator<Item = &str> {
        self.entries.keys().map(String::as_str)
    }

    /// A copy of the zip in which some files, by their names in lower case, have
    /// other contents, or aren't there. The rest are copied as they are, compressed.
    pub fn with(&self, changes: &HashMap<String, Option<Vec<u8>>>) -> Result<Vec<u8>> {
        let mut entries: Vec<_> = self.entries.iter().collect();
        entries.sort_by_key(|(_, entry)| entry.index);
        let mut out = Vec::new();
        let mut directory = Vec::new();
        let mut count: u16 = 0;
        for (name, entry) in entries {
            let packed;
            let (method, checksum, data, size) = match changes.get(name) {
                Some(None) => continue,
                Some(Some(content)) => {
                    packed = miniz_oxide::deflate::compress_to_vec(content, 6);
                    (8, checksum(content), packed.as_slice(), content.len())
                },
                None => (entry.method, entry.checksum, entry.data(self.file)?, entry.size),
            };
            // From the version that's needed to the length of the name's extra data. Of
            // the flags, the name's encoding is still so.
            let mut about = vec![20, 0];
            about.extend((entry.flags & 0x0800).to_le_bytes());
            about.extend(method.to_le_bytes());
            about.extend(entry.time.to_le_bytes());
            about.extend(checksum.to_le_bytes());
            for length in [data.len(), size] {
                about.extend(short(length)?.to_le_bytes());
            }
            about.extend((entry.name.len() as u16).to_le_bytes());
            about.extend([0; 2]);

            directory.extend(b"PK\x01\x02\x14\x00");
            directory.extend(&about);
            directory.extend([0; 10]);
            directory.extend(short(out.len())?.to_le_bytes());
            directory.extend(entry.name);

            out.extend(b"PK\x03\x04");
            out.extend(&about);
            out.extend(entry.name);
            out.extend(data);
            count += 1;
        }
        let start = short(out.len())?;
        let length = short(directory.len())?;
        out.extend(directory);
        out.extend(b"PK\x05\x06\x00\x00\x00\x00");
        out.extend(count.to_le_bytes());
        out.extend(count.to_le_bytes());
        out.extend(length.to_le_bytes());
        out.extend(start.to_le_bytes());
        out.extend([0; 2]);
        Ok(out)
    }
}

/// A size or a place of the zips that it writes, which are small.
fn short(number: usize) -> Result<u32> {
    u32::try_from(number).map_err(|_| Refusal::TooMuch)
}

impl Entry<'_> {
    fn data<'a>(&self, file: &'a [u8]) -> Result<&'a [u8]> {
        if self.flags & 1 != 0 {
            return Err(Refusal::Protected);
        }
        if slice(file, self.at, 4)? != b"PK\x03\x04" {
            return Err(Refusal::Unreadable);
        }
        let name_length = u16_at(file, self.at + 26)? as usize;
        let extra_length = u16_at(file, self.at + 28)? as usize;
        slice(file, self.at + 30 + name_length + extra_length, self.compressed)
    }

    /// Some programs write sizes in 64 bits even if they're small.
    fn read_long_sizes(&mut self, extra: &[u8]) -> Result<()> {
        const LONG: usize = u32::MAX as usize;
        let mut at = 0;
        while at + 4 <= extra.len() {
            let length = u16_at(extra, at + 2)? as usize;
            if u16_at(extra, at)? == 1 {
                let mut from = at + 4;
                for number in [&mut self.size, &mut self.compressed, &mut self.at] {
                    if *number == LONG {
                        // Nothing that fits in memory needs the upper half
                        *number = usize_at(extra, from)?;
                        from += 8;
                    }
                }
            }
            at += 4 + length;
        }
        Ok(())
    }
}

fn inflate(data: &[u8], most: usize) -> Result<Vec<u8>> {
    use miniz_oxide::inflate::{decompress_to_vec_with_limit, TINFLStatus};
    decompress_to_vec_with_limit(data, most).map_err(|error| match error.status {
        TINFLStatus::HasMoreOutput => Refusal::TooMuch,
        _ => Refusal::Unreadable,
    })
}

/// CRC-32, as zips have it.
fn checksum(content: &[u8]) -> u32 {
    const TABLE: [u32; 256] = {
        let mut table = [0; 256];
        let mut index = 0;
        while index < 256 {
            let mut value = index as u32;
            let mut bit = 0;
            while bit < 8 {
                value = (value >> 1) ^ (0xedb8_8320 * (value & 1));
                bit += 1;
            }
            table[index] = value;
            index += 1;
        }
        table
    };
    !content
        .iter()
        .fold(!0, |sum, byte| (sum >> 8) ^ TABLE[usize::from(sum as u8 ^ byte)])
}

/// Names are the same whatever their case.
pub fn simple(name: &str) -> String {
    name.trim_start_matches('/')
        .replace('\\', "/")
        .to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made::zip;

    #[test]
    fn it_reads_files_whatever_their_names_case() {
        for is_compressed in [false, true] {
            let file = zip(&[("Word/A.xml", b"uno"), ("b", b"")], is_compressed);
            let mut zip = Zip::open(&file).unwrap();
            assert_eq!(zip.read("/word/a.xml").unwrap().unwrap(), b"uno");
            assert_eq!(zip.read("b").unwrap().unwrap(), b"");
            assert_eq!(zip.read("c"), Ok(None));
        }
    }

    #[test]
    fn sizes_can_be_in_64_bits() {
        let mut entry = Entry {
            index: 0,
            name: b"",
            flags: 0,
            method: 0,
            time: 0,
            checksum: 0,
            compressed: u32::MAX as usize,
            size: u32::MAX as usize,
            at: 5,
        };
        let mut extra = vec![9, 9, 1, 0, 0, 1, 0, 16, 0];
        extra.extend(700u64.to_le_bytes());
        extra.extend(300u64.to_le_bytes());
        entry.read_long_sizes(&extra).unwrap();
        assert_eq!((entry.size, entry.compressed, entry.at), (700, 300, 5));
    }

    #[test]
    fn the_start_of_a_file_is_only_that() {
        for is_compressed in [false, true] {
            let file = zip(&[("A", &b"foja".repeat(9_000))], is_compressed);
            let zip = Zip::open(&file).unwrap();
            assert_eq!(zip.start_of("a", 6), Ok(Some((b"fojafo".to_vec(), 36_000))));
            assert_eq!(zip.start_of("b", 6), Ok(None));
        }
    }

    #[test]
    fn a_copy_has_the_same_files_but_those_that_change() {
        let files: [(&str, &[u8]); 4] = [("B", b"uno"), ("a", b"dos"), ("c/", b""), ("d", b"x")];
        for is_compressed in [false, true] {
            let mut file = zip(&files, is_compressed);
            // Sizes after the data rather than before it
            file[6] |= 8;
            file[14..26].fill(0);
            let changes = [("a".into(), Some(b"tres".to_vec())), ("d".into(), None)];
            let copy = Zip::open(&file).unwrap().with(&changes.into()).unwrap();
            let mut copy = Zip::open(&copy).unwrap();
            assert_eq!(copy.read("b").unwrap().unwrap(), b"uno");
            assert_eq!(copy.read("a").unwrap().unwrap(), b"tres");
            assert_eq!(copy.read("c/").unwrap().unwrap(), b"");
            assert_eq!(copy.read("d"), Ok(None));
            let mut entries: Vec<_> = copy.entries.values().collect();
            entries.sort_by_key(|entry| entry.index);
            assert_eq!(
                entries.iter().map(|e| e.name).collect::<Vec<_>>(),
                [&b"B"[..], b"a", b"c/"]
            );
        }
    }

    #[test]
    fn content_that_was_changed_is_refused() {
        assert_eq!(checksum(b"123456789"), 0xcbf4_3926);
        for is_compressed in [false, true] {
            let mut file = zip(&[("a", b"foja 12")], is_compressed);
            // After the start of the entry, and its name
            file[30 + 1 + 4] ^= 1;
            let read = Zip::open(&file).unwrap().read("a");
            assert_eq!(read, Err(Refusal::Unreadable));
        }
    }

    #[test]
    fn what_decompresses_to_nothing_counts_too() {
        // Blocks with nothing in them, and the last one
        let mut blocks = [0, 0, 0, 0xff, 0xff].repeat(400_000);
        blocks.extend([1, 0, 0, 0xff, 0xff]);
        let mut file = zip(&[("a", &blocks)], false);
        let entry = file.len() - 22 - 47;
        file[entry + 10] = 8;
        file[entry + 16..entry + 20].fill(0);
        let mut zip = Zip::open(&file).unwrap();
        assert_eq!(zip.read("a").unwrap().unwrap(), b"");
        assert!((0..100).any(|_| zip.read("a") == Err(Refusal::TooMuch)));
    }

    #[test]
    fn all_that_is_read_has_one_limit() {
        let half = vec![0; MAX_BYTES / 2 + 1];
        let file = zip(&[("a", &half)], true);
        let mut zip = Zip::open(&file).unwrap();
        assert!(zip.read("a").is_ok());
        assert_eq!(zip.read("a"), Err(Refusal::TooMuch));
    }
}
