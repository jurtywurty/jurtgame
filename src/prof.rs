//! Frame timing for hunting hitches, off unless `JURTGAME_PROFILE` is set: frames slower
//! than 25 ms are printed with the time each part of the frame took, and a summary of every
//! frame comes at the end of a soak test (see `JURTGAME_SCENE=soak`).


/// Seconds on a clock that also works in a browser.
fn now() -> f64 {
    macroquad::miniquad::date::now()
}

pub struct Prof {
    pub on: bool,
    start: f64,
    last: f64,
    parts: Vec<(&'static str, f32)>,
    /// Every frame's length in milliseconds.
    pub frames: Vec<f32>,
}

impl Prof {
    pub fn new() -> Prof {
        let now = now();
        Prof { on: std::env::var_os("JURTGAME_PROFILE").is_some(), start: now, last: now, parts: vec![], frames: vec![] }
    }

    pub fn begin(&mut self) {
        if !self.on {
            return;
        }
        let now = now();
        let total = (now - self.start) as f32 * 1000.0;
        if !self.parts.is_empty() {
            self.frames.push(total);
            if total > 25.0 {
                let parts: Vec<String> = self.parts.iter().filter(|p| p.1 >= 1.0).map(|(n, ms)| format!("{n} {ms:.1}")).collect();
                eprintln!("slow frame {total:.1} ms: {}", parts.join(", "));
            }
        }
        self.parts.clear();
        self.start = now;
        self.last = now;
    }

    /// Time since the last mark goes to `name`.
    pub fn mark(&mut self, name: &'static str) {
        if !self.on {
            return;
        }
        let now = now();
        self.parts.push((name, (now - self.last) as f32 * 1000.0));
        self.last = now;
    }

    pub fn summary(&self) -> String {
        let mut v = self.frames.clone();
        if v.is_empty() {
            return "no frames".into();
        }
        v.sort_by(|a, b| a.total_cmp(b));
        let at = |q: f32| v[((v.len() - 1) as f32 * q) as usize];
        let over = |ms: f32| v.iter().filter(|f| **f > ms).count();
        format!(
            "{} frames: median {:.1} ms, 99% {:.1} ms, worst {:.1} ms, over 33 ms {}, over 100 ms {}",
            v.len(),
            at(0.5),
            at(0.99),
            v[v.len() - 1],
            over(33.0),
            over(100.0)
        )
    }
}
