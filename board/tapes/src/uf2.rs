//! Turns the program of the board into the file that is copied onto it. Holding the button BOOTSEL while the cable goes in
//! makes a Pico show itself as a stick. The file is dropped there.

const PAGE: usize = 256;
const BLOCK: usize = 512;
const FLASH: std::ops::Range<u32> = 0x1000_0000..0x1040_0000;
/// Which chip and which mode the file is for: the numbers of Raspberry Pi's `boot/uf2.h`.
const RP2350_ARM: u32 = 0xe48b_ff59;
const ABSOLUTE: u32 = 0xe48b_ff57;

fn two(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u16::from_le_bytes(bytes.get(at..at + 2)?.try_into().ok()?).into())
}

fn four(bytes: &[u8], at: usize) -> Option<u32> {
    Some(u32::from_le_bytes(bytes.get(at..at + 4)?.try_into().ok()?))
}

fn block(address: u32, number: u32, of: u32, family: u32, page: &[u8]) -> [u8; BLOCK] {
    let mut out = [0; BLOCK];
    let head = [0x0a32_4655, 0x9e5d_5157, 0x2000, address, PAGE as u32, number, of, family];
    for (place, word) in out.as_chunks_mut::<4>().0.iter_mut().zip(head) {
        *place = word.to_le_bytes();
    }
    out[32..32 + page.len()].copy_from_slice(page);
    out[BLOCK - 4..].copy_from_slice(&0x0ab1_6f30u32.to_le_bytes());
    out
}

/// The parts of an ELF file that go into flash, as whole pages.
pub fn pages(elf: &[u8]) -> Result<Vec<(u32, Vec<u8>)>, String> {
    let parts = || -> Option<Vec<(u32, &[u8])>> {
        (elf.get(..6)? == b"\x7fELF\x01\x01").then_some(())?;
        let (table, size, count) = (four(elf, 28)? as usize, two(elf, 42)? as usize, two(elf, 44)? as usize);
        let mut parts = Vec::new();
        for i in 0..count {
            let head = table + i * size;
            let (kind, from, address, long) = (
                four(elf, head)?,
                four(elf, head + 4)? as usize,
                four(elf, head + 12)?,
                four(elf, head + 16)? as usize,
            );
            // 1: something to load.
            if kind == 1 && long > 0 {
                parts.push((address, elf.get(from..from + long)?));
            }
        }
        Some(parts)
    };
    let mut parts = parts().ok_or("this is no program for the board")?;
    parts.sort_by_key(|(address, _)| *address);
    let mut pages: Vec<(u32, Vec<u8>)> = Vec::new();
    for (address, bytes) in parts {
        let end = u64::from(address) + bytes.len() as u64;
        if !FLASH.contains(&address) || end > u64::from(FLASH.end) {
            return Err(format!("a part of the program lies at {address:#x}, outside the flash"));
        }
        for (at, byte) in (address..).zip(bytes) {
            let page = at & !(PAGE as u32 - 1);
            if pages.last().is_none_or(|(last, _)| *last != page) {
                pages.push((page, vec![0; PAGE]));
            }
            pages.last_mut().unwrap().1[(at - page) as usize] = *byte;
        }
    }
    Ok(pages)
}

pub fn uf2(elf: &[u8]) -> Result<Vec<u8>, String> {
    let pages = pages(elf)?;
    // The first chips (stepping A2) need a block that means nothing in front, or they can miss the real first one (fault
    // RP2350-E10). picotool writes the same one.
    let mut out = block(0x10ff_ff00, 0, 2, ABSOLUTE, &[0xef; PAGE]).to_vec();
    out[8..12].copy_from_slice(&0xa000u32.to_le_bytes());
    out[32 + PAGE..36 + PAGE].copy_from_slice(&0x9957_e304u32.to_le_bytes());
    for (i, (address, page)) in pages.iter().enumerate() {
        out.extend(block(*address, i as u32, pages.len() as u32, RP2350_ARM, page));
    }
    Ok(out)
}
