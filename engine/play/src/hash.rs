//! A number that changes when any bit of what went in changes. Not made to stop someone who wants to cheat.

use deck_core::Frame;

pub struct Hash(u64);

impl Default for Hash {
    fn default() -> Hash {
        Hash(0xCBF2_9CE4_8422_2325)
    }
}

impl Hash {
    pub fn bits(&mut self, bits: u64) {
        self.0 = (self.0 ^ bits).wrapping_mul(0x9E37_79B9_7F4A_7C15).rotate_left(29);
    }

    pub fn sound(&mut self, sound: &[Frame]) {
        for [left, right] in sound {
            self.bits(u64::from(left.to_bits()) << 32 | u64::from(right.to_bits()));
        }
    }

    pub fn bytes(&mut self, bytes: &[u8]) {
        for eight in bytes.chunks(8) {
            let mut bits = [0; 8];
            bits[..eight.len()].copy_from_slice(eight);
            self.bits(u64::from_le_bytes(bits));
        }
        // Zeros at the end count too.
        self.bits(bytes.len() as u64);
    }

    pub fn whole(&self) -> u64 {
        self.0
    }

    /// Four letters: enough to notice a difference, and too few to find out what went in.
    pub fn mark(&self) -> String {
        format!("{:04x}", (self.0 ^ self.0 >> 16 ^ self.0 >> 32 ^ self.0 >> 48) & 0xFFFF)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_hash_sees_each_bit_and_the_order() {
        let sounds: [&[Frame]; 6] =
            [&[], &[[0.0, 0.0]], &[[-0.0, 0.0]], &[[0.0, -0.0]], &[[0.0, 0.0]; 2], &[[0.0, 0.0], [0.0, 1.0]]];
        let hashes = sounds.map(|sound| {
            let mut hash = Hash::default();
            hash.sound(sound);
            hash
        });
        let mut all: Vec<_> = hashes.iter().map(Hash::whole).collect();
        let mut marks: Vec<_> = hashes.iter().map(Hash::mark).collect();
        all.sort_unstable();
        all.dedup();
        marks.sort_unstable();
        marks.dedup();
        assert_eq!((all.len(), marks.len()), (sounds.len(), sounds.len()));
        assert!(marks.iter().all(|mark| mark.len() == 4));
    }
}
