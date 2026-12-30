//! Made-up input for the tests of other crates. One seed gives the same input on each computer, so that a failed input can be
//! made again. Only tests depend on this crate.
pub mod hostile;
pub mod shell;

/// Numbers that look random and are the same for one seed.
pub struct Seeded(u64);

impl Seeded {
    pub fn new(seed: u64) -> Seeded {
        Seeded(seed)
    }

    /// A number under `most`, which is not 0.
    pub fn below(&mut self, most: usize) -> usize {
        // SplitMix64: two seeds side by side give unlike numbers, so each input can have the next seed.
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        ((mixed ^ (mixed >> 31)) % most as u64) as usize
    }

    pub fn one_of<'a>(&mut self, all: &[&'a str]) -> &'a str {
        all[self.below(all.len())]
    }
}
