pub const CLOCK_TICK_SECS: f32 = 1.0;

pub fn dashboard_wake(animating: bool) -> Option<f32> {
    if animating { Some(0.0) } else { Some(CLOCK_TICK_SECS) }
}

pub struct Watch<T> {
    last: Option<T>,
    changed: bool,
}

impl<T: PartialEq> Watch<T> {
    pub fn new() -> Watch<T> {
        Watch { last: None, changed: true }
    }

    pub fn observe(&mut self, value: T) {
        if self.last.as_ref() != Some(&value) {
            self.last = Some(value);
            self.changed = true;
        }
    }

    pub fn force(&mut self) {
        self.changed = true;
    }

    pub fn take(&mut self) -> bool {
        core::mem::replace(&mut self.changed, false)
    }

    pub fn current(&self) -> Option<&T> {
        self.last.as_ref()
    }
}
