//! Reads what `dm-log-writes` recorded, and builds the disk as it was at any moment of it.
//!
//! The format is described in `drivers/md/dm-log-writes.c` of Linux and in
//! <https://docs.kernel.org/admin-guide/device-mapper/log-writes.html>. The first sector says how many entries there
//! are. Each entry has one sector with its place, its length and its kind, and then the bytes that were written. Linux
//! writes down what the disk had finished before a flush, then the flush. So everything before a flush is safe.

use std::collections::HashMap;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom};
use std::os::unix::fs::FileExt;
use std::path::Path;
use std::sync::Arc;

/// The smallest piece that a disk writes. All our disks use 512.
pub const SECTOR: usize = 512;
const BLOCK: usize = 4096;

#[derive(Debug, Clone, PartialEq)]
pub enum Entry {
    /// `forced`: safe as soon as it is done, without a flush (FUA).
    Write {
        at: u64,
        data: Vec<u8>,
        forced: bool,
    },
    Flush,
    Mark(String),
}

fn number(bytes: &[u8], at: usize) -> u64 {
    u64::from_le_bytes(bytes[at..at + 8].try_into().unwrap())
}

/// Reads a whole record.
pub fn read(path: &Path) -> io::Result<Vec<Entry>> {
    let wrong = |text: String| io::Error::new(io::ErrorKind::InvalidData, text);
    let mut file = BufReader::with_capacity(1 << 20, File::open(path)?);
    let mut sector = [0; SECTOR];
    file.read_exact(&mut sector)?;
    let (magic, version, count) = (number(&sector, 0), number(&sector, 8), number(&sector, 16));
    let size = u32::from_le_bytes(sector[24..28].try_into().unwrap());
    if (magic, version, size) != (0x006a_7366_7773_6872, 1, SECTOR as u32) {
        return Err(wrong(format!("Not a record: {magic:x}, version {version}, sectors of {size}")));
    }
    let mut entries = Vec::new();
    for _ in 0..count {
        file.read_exact(&mut sector)?;
        let (at, sectors, kind, length) =
            (number(&sector, 0), number(&sector, 8), number(&sector, 16), number(&sector, 24) as usize);
        let [flush, forced, discard, mark] = [1, 2, 4, 8].map(|bit| kind & bit != 0);
        if mark {
            // A short text is in the same sector, after the four numbers.
            let text = sector.get(32..32 + length).ok_or_else(|| wrong(format!("A mark of {length} bytes")))?;
            entries.push(Entry::Mark(String::from_utf8_lossy(text).trim_end_matches('\0').to_owned()));
            continue;
        }
        if discard {
            return Err(wrong("The disk was told to forget something. This isn't expected here.".into()));
        }
        if flush {
            entries.push(Entry::Flush);
        }
        if sectors > 0 {
            let mut data = vec![0; sectors as usize * SECTOR];
            file.read_exact(&mut data)?;
            entries.push(Entry::Write { at, data, forced });
        }
    }
    // Everything was read up to here. The rest of the file is empty.
    file.seek(SeekFrom::Start(0))?;
    Ok(entries)
}

/// The content of a disk. Pieces that are only zeros aren't kept, so copying one is cheap.
#[derive(Clone)]
pub struct Disk {
    blocks: HashMap<u64, Arc<[u8; BLOCK]>>,
    size: u64,
}

impl Disk {
    #[cfg(test)]
    pub fn empty(size: u64) -> Disk {
        Disk { blocks: HashMap::new(), size }
    }

    pub fn load(path: &Path) -> io::Result<Disk> {
        let mut file = File::open(path)?;
        let size = file.metadata()?.len();
        let mut disk = Disk { blocks: HashMap::new(), size };
        let mut block = [0; BLOCK];
        for at in 0..size / BLOCK as u64 {
            file.read_exact(&mut block)?;
            if block != [0; BLOCK] {
                disk.blocks.insert(at, Arc::new(block));
            }
        }
        Ok(disk)
    }

    /// Writes these bytes. `sector` is the place on the disk.
    pub fn write(&mut self, sector: u64, data: &[u8]) {
        for (i, piece) in data.chunks(SECTOR).enumerate() {
            let at = (sector + i as u64) * SECTOR as u64;
            let block = self.blocks.entry(at / BLOCK as u64).or_insert_with(|| Arc::new([0; BLOCK]));
            let start = at as usize % BLOCK;
            Arc::make_mut(block)[start..start + piece.len()].copy_from_slice(piece);
        }
    }

    /// Makes an image file with holes where there is nothing.
    pub fn save(&self, path: &Path) -> io::Result<()> {
        if path.exists() {
            std::fs::remove_file(path)?;
        }
        let file = File::create(path)?;
        file.set_len(self.size)?;
        for (at, block) in &self.blocks {
            file.write_all_at(&block[..], at * BLOCK as u64)?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(at: u64, sectors: u64, kind: u64, inside: &[u8], after: &[u8]) -> Vec<u8> {
        let mut bytes: Vec<u8> =
            [at, sectors, kind, inside.len() as u64].iter().flat_map(|number| number.to_le_bytes()).collect();
        bytes.extend(inside);
        bytes.resize(SECTOR, 0);
        bytes.extend(after);
        bytes
    }

    #[test]
    fn a_record_is_read_and_played() {
        let mut bytes: Vec<u8> = [0x006a_7366_7773_6872, 1, 4].iter().flat_map(|n: &u64| n.to_le_bytes()).collect();
        bytes.extend(512u32.to_le_bytes());
        bytes.resize(SECTOR, 0);
        bytes.extend(entry(7, 2, 16, &[], &[5; 1024]));
        bytes.extend(entry(0, 0, 1, &[], &[]));
        bytes.extend(entry(0, 0, 8, b"end 3", &[]));
        bytes.extend(entry(8, 1, 3, &[], &[6; 512]));
        let folder = std::env::temp_dir().join(format!("library-torture-log-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let path = folder.join("log.img");
        std::fs::write(&path, bytes).unwrap();
        let entries = read(&path).unwrap();
        let data = vec![6; 512];
        assert_eq!(entries[0], Entry::Write { at: 7, data: vec![5; 1024], forced: false });
        assert_eq!(entries[1..3], [Entry::Flush, Entry::Mark("end 3".into())]);
        assert_eq!(entries[3..], [Entry::Flush, Entry::Write { at: 8, data, forced: true }]);

        std::fs::write(&path, vec![1; 40960]).unwrap();
        let mut disk = Disk::load(&path).unwrap();
        let before = disk.clone();
        for entry in &entries {
            if let Entry::Write { at, data, .. } = entry {
                disk.write(*at, data);
            }
        }
        disk.save(&path).unwrap();
        let now = std::fs::read(&path).unwrap();
        // Sector 7 is the end of the first block, and sector 8 begins the next one.
        assert_eq!((now[3583], now[3584], now[4095], now[4096], now[4608]), (1, 5, 5, 6, 1));
        before.save(&path).unwrap();
        assert_eq!(std::fs::read(&path).unwrap(), vec![1; 40960]);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
