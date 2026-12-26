//! Random numbers from a seed, the same every run (mulberry32, as the TypeScript store's tests draw them): a test that
//! picks at random picks the same each time it runs with a seed, and says the seed where it fails.

pub struct Random {
    state: u32,
}

impl Random {
    pub fn seeded(seed: u32) -> Random {
        Random { state: seed }
    }

    /// A number from 0 up to 1.
    pub fn fraction(&mut self) -> f64 {
        self.state = self.state.wrapping_add(0x6d2b_79f5);
        let mut t = self.state;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        f64::from(t ^ (t >> 14)) / 4_294_967_296.0
    }

    /// A whole number from 0 up to `below`.
    pub fn below(&mut self, below: u32) -> u32 {
        (self.fraction() * f64::from(below)).floor() as u32
    }

    /// One of them; none for none.
    pub fn pick<A: Clone>(&mut self, among: &[A]) -> Option<A> {
        let at = (self.fraction() * among.len() as f64).floor() as usize;
        among.get(at).cloned()
    }

    /// True this part of the time.
    pub fn chance(&mut self, part: f64) -> bool {
        self.fraction() < part
    }

    /// Them in an order of its own.
    pub fn shuffle<A>(&mut self, mut among: Vec<A>) -> Vec<A> {
        for index in (1..among.len()).rev() {
            let other = (self.fraction() * (index + 1) as f64).floor() as usize;
            among.swap(index, other);
        }
        among
    }
}
