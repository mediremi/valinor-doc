//! The streams at the top of a compound file (MS-CFB), as .doc uses it.
//!
//! A stream is a chain of sectors.

use crate::bytes::{slice, u16_at, u32_at, usize_at};
use crate::{Refusal, Result};
use std::collections::{HashMap, HashSet};

pub const MAGIC: [u8; 8] = [0xd0, 0xcf, 0x11, 0xe0, 0xa1, 0xb1, 0x1a, 0xe1];

/// This and the one after it, for no sector, end a chain
const END_OF_CHAIN: u32 = 0xffff_fffe;
/// How many sectors of the table the file's header lists
const IN_HEADER: usize = 109;
const ENTRY_BYTES: usize = 128;
const STREAM: u8 = 2;
const MINI_BYTES: usize = 64;

pub struct Cfb<'a> {
    file: &'a [u8],
    sector_bytes: usize,
    /// The sector that comes after each
    next: Vec<u32>,
    /// Small streams share one, in smaller sectors
    mini: Vec<u8>,
    mini_next: Vec<u32>,
    /// Streams of fewer bytes are small
    cutoff: usize,
    streams: HashMap<String, Entry>,
}

#[derive(Clone, Copy)]
struct Entry {
    start: u32,
    bytes: usize,
}

impl<'a> Cfb<'a> {
    pub fn open(file: &'a [u8]) -> Result<Self> {
        let sector_bytes = match u16_at(file, 30)? {
            9 => 512,
            12 => 4096,
            _ => return Err(Refusal::Unreadable),
        };
        let mut cfb = Self {
            file,
            sector_bytes,
            next: Vec::new(),
            mini: Vec::new(),
            mini_next: Vec::new(),
            cutoff: usize_at(file, 56)?,
            streams: HashMap::new(),
        };
        cfb.read_table()?;
        let mini_table = cfb.chain(u32_at(file, 60)?, None)?;
        cfb.mini_next = numbers(&mini_table);
        cfb.read_directory()?;
        Ok(cfb)
    }

    fn sectors(&self) -> usize {
        self.file.len() / self.sector_bytes
    }

    /// The last sector of a file can be cut short.
    fn sector(&self, number: u32) -> Result<&'a [u8]> {
        let start = (number as usize + 1).saturating_mul(self.sector_bytes);
        let end = start.saturating_add(self.sector_bytes).min(self.file.len());
        self.file.get(start..end).ok_or(Refusal::Unreadable)
    }

    fn read_table(&mut self) -> Result<()> {
        let mut listed = numbers(slice(self.file, 76, 4 * IN_HEADER)?);
        let mut more = u32_at(self.file, 68)?;
        for _ in 0..self.sectors() {
            if more >= END_OF_CHAIN {
                break;
            }
            let mut sector = numbers(self.sector(more)?);
            more = sector.pop().ok_or(Refusal::Unreadable)?;
            listed.extend(sector);
        }
        for number in listed {
            // Damage could list one again and again
            if self.next.len() >= self.sectors() {
                break;
            }
            if number < END_OF_CHAIN {
                self.next.extend(numbers(self.sector(number)?));
            }
        }
        Ok(())
    }

    /// The first `bytes` of a chain of sectors, or all of it.
    fn chain(&self, start: u32, bytes: Option<usize>) -> Result<Vec<u8>> {
        follow(&self.next, start, bytes, |number| self.sector(number))
    }

    fn mini_chain(&self, start: u32, bytes: usize) -> Result<Vec<u8>> {
        follow(&self.mini_next, start, Some(bytes), |number| {
            let at = (number as usize).saturating_mul(MINI_BYTES);
            let end = at.saturating_add(MINI_BYTES).min(self.mini.len());
            self.mini.get(at..end).ok_or(Refusal::Unreadable)
        })
    }

    /// Only the entries at the top: a document in the document has streams of
    /// the same names.
    fn read_directory(&mut self) -> Result<()> {
        let directory = self.chain(u32_at(self.file, 48)?, None)?;
        let root = slice(&directory, 0, ENTRY_BYTES)?;
        if usize_at(root, 120)? > 0 {
            self.mini = self.chain(u32_at(root, 116)?, Some(usize_at(root, 120)?))?;
        }

        // They're a tree, of which each has the next to its left and right
        let mut seen = HashSet::new();
        let mut left = vec![usize_at(root, 76)?];
        while let Some(number) = left.pop() {
            let at = number.saturating_mul(ENTRY_BYTES);
            let Ok(entry) = slice(&directory, at, ENTRY_BYTES) else {
                continue;
            };
            if !seen.insert(number) {
                continue;
            }
            left.extend([usize_at(entry, 68)?, usize_at(entry, 72)?]);
            if entry[66] == STREAM {
                let stream = Entry {
                    start: u32_at(entry, 116)?,
                    bytes: usize_at(entry, 120)?,
                };
                self.streams.insert(name(entry), stream);
            }
        }
        Ok(())
    }

    pub fn has(&self, name: &str) -> bool {
        self.streams.contains_key(name)
    }

    pub fn read(&self, name: &str) -> Result<Vec<u8>> {
        let entry = self.streams.get(name).ok_or(Refusal::Unreadable)?;
        if entry.bytes < self.cutoff {
            self.mini_chain(entry.start, entry.bytes)
        } else {
            self.chain(entry.start, Some(entry.bytes))
        }
    }
}

fn follow<'a>(
    table: &[u32],
    start: u32,
    bytes: Option<usize>,
    sector: impl Fn(u32) -> Result<&'a [u8]>,
) -> Result<Vec<u8>> {
    let most = bytes.unwrap_or(usize::MAX);
    let mut content = Vec::new();
    let mut number = start;
    // One that's longer than its table goes round in a circle
    for _ in 0..=table.len() + 1 {
        if content.len() >= most || number >= END_OF_CHAIN {
            if bytes.is_some_and(|bytes| content.len() < bytes) {
                break;
            }
            content.truncate(most);
            return Ok(content);
        }
        content.extend_from_slice(sector(number)?);
        // Some of the files that macOS writes have a few sectors more than their
        // table, which has nothing after them
        let next = table.get(number as usize).copied();
        number = next.unwrap_or(END_OF_CHAIN);
    }
    Err(Refusal::Unreadable)
}

fn numbers(bytes: &[u8]) -> Vec<u32> {
    let (numbers, _) = bytes.as_chunks();
    numbers
        .iter()
        .map(|four| u32::from_le_bytes(*four))
        .collect()
}

fn name(entry: &[u8]) -> String {
    let (units, _) = entry[..64].as_chunks();
    let units = units
        .iter()
        .map(|two| u16::from_le_bytes(*two))
        .take_while(|&unit| unit != 0);
    char::decode_utf16(units)
        .map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::made::cfb;

    #[test]
    fn it_reads_small_and_big_streams() {
        let big: Vec<u8> = (0..100_000u32).map(|n| (n / 7) as u8).collect();
        let small = &big[..1_000];
        let file = cfb(&[("Small", small), ("Big", &big), ("None", b"")]);
        let cfb = Cfb::open(&file).unwrap();
        assert_eq!(cfb.read("Small").unwrap(), small);
        assert_eq!(cfb.read("Big").unwrap(), big);
        assert_eq!(cfb.read("None").unwrap(), b"");
        assert!(!cfb.has("Other"));
    }

    #[test]
    fn the_directory_can_be_after_the_tables_last_sector() {
        let big = vec![7; 128 * 512];
        let mut file = cfb(&[("Big", &big)]);
        // The second of the table's own sectors, which has the directory's
        file[80..84].fill(0xff);
        assert_eq!(Cfb::open(&file).unwrap().read("Big").unwrap(), big);
    }

    #[test]
    fn a_chain_that_goes_round_is_refused() {
        let round = |start| follow(&[1, 0], start, Some(9), |_| Ok(b""));
        assert_eq!(round(0), Err(Refusal::Unreadable));
        assert_eq!(follow(&[0], 0, None, |_| Ok(b"a")), Err(Refusal::Unreadable));
    }
}
