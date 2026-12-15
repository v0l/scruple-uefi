pub struct Backoff {
    attempt: u32,
    base_ms: u64,
    max_ms: u64,
}

impl Backoff {
    pub const fn new(base_ms: u64, max_ms: u64) -> Self {
        Self { attempt: 0, base_ms, max_ms }
    }

    pub fn reset(&mut self) {
        self.attempt = 0;
    }

    pub fn attempts(&self) -> u32 {
        self.attempt
    }

    pub fn next_delay_ms(&mut self, entropy: u64) -> u64 {
        let scaled = self.base_ms.saturating_mul(1u64 << self.attempt.min(20));
        let delay = scaled.min(self.max_ms);
        self.attempt = self.attempt.saturating_add(1);
        delay + entropy % (delay / 4 + 1)
    }
}
