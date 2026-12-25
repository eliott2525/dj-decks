//! The files that the tools write: the drawing of the pins, and the program for the board.
use board_tapes::{drawing, uf2};

#[test]
fn the_drawing_is_the_table_of_today() {
    let there = std::fs::read_to_string(concat!(env!("CARGO_MANIFEST_DIR"), "/../pins.svg")).unwrap_or_default();
    assert!(there == drawing::pins(), "run: cargo run -p board-tapes --bin draw-pins");
}

/// An ELF file with these parts, just enough of one.
fn elf(parts: &[(u32, &[u8])]) -> Vec<u8> {
    let mut out = vec![0; 52 + 32 * parts.len()];
    out[..6].copy_from_slice(b"\x7fELF\x01\x01");
    out[28] = 52;
    out[42] = 32;
    out[44] = parts.len() as u8;
    for (i, (address, bytes)) in parts.iter().enumerate() {
        let words = [1, out.len() as u32, 0x2000_0000, *address, bytes.len() as u32];
        for (j, word) in words.iter().enumerate() {
            out[52 + 32 * i + 4 * j..][..4].copy_from_slice(&word.to_le_bytes());
        }
        out.extend_from_slice(bytes);
    }
    out
}

fn four(bytes: &[u8], at: usize) -> u32 {
    u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap())
}

#[test]
fn the_file_for_the_board_holds_every_byte_at_its_address() {
    // The second part begins in the last page of the first.
    let program = elf(&[(0x1000_0000, &[1; 300]), (0x1000_0130, &[2; 10])]);
    let file = uf2::uf2(&program).unwrap();
    let blocks: Vec<&[u8]> = file.chunks(512).collect();
    assert_eq!(blocks.len(), 3);
    for block in &blocks {
        assert_eq!((four(block, 0), four(block, 4), four(block, 508)), (0x0a32_4655, 0x9e5d_5157, 0x0ab1_6f30));
        assert_eq!(four(block, 16), 256);
    }
    let heads: Vec<_> = blocks.iter().map(|b| (four(b, 12), four(b, 20), four(b, 24), four(b, 28))).collect();
    assert_eq!(heads[0], (0x10ff_ff00, 0, 2, 0xe48b_ff57), "the block for fault RP2350-E10");
    assert_eq!(heads[1..], [(0x1000_0000, 0, 2, 0xe48b_ff59), (0x1000_0100, 1, 2, 0xe48b_ff59)]);
    let second = &blocks[2][32..288];
    assert!(second[..44].iter().all(|b| *b == 1) && second[44..48] == [0; 4] && second[48..58] == [2; 10]);
    assert!(second[58..].iter().all(|b| *b == 0));
}

#[test]
fn a_file_that_is_no_program_is_refused() {
    assert!(uf2::uf2(b"nothing").is_err());
    let good = elf(&[(0x1000_0000, &[1; 300])]);
    assert!(uf2::uf2(&good[..good.len() - 1]).is_err(), "cut off");
    assert!(uf2::uf2(&elf(&[(0x2000_0000, &[1; 4])])).is_err(), "not in flash");
    assert!(uf2::uf2(&elf(&[(0x103f_fffe, &[1; 4])])).is_err(), "past the end");
}
