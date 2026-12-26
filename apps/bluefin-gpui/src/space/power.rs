/// One-second wall-clock movement that retargets from the displayed power.
#[derive(Clone, Copy, Default)]
pub struct PowerFade {
    from: f32,
    target: f32,
    at: Option<f64>,
}
impl PowerFade {
    pub fn reset(&mut self, level: f32) {
        self.from = level;
        self.target = level;
        self.at = Some(f64::NEG_INFINITY);
    }
    fn value(&self, now: f64) -> f32 {
        let progress = self
            .at
            .map_or(1., |at| ((now - at) / 1000.).clamp(0., 1.) as f32);
        let t = progress * progress * (3. - 2. * progress);
        self.from + (self.target - self.from) * t
    }
    pub fn step(&mut self, now: f64, target: f32) -> (f32, bool) {
        if self.at.is_none() {
            self.reset(target);
            self.at = Some(now - 1000.);
        }
        if target != self.target {
            self.from = self.value(now);
            self.target = target;
            self.at = Some(now);
        }
        let active = self.at.is_some_and(|at| now - at < 1000.) && self.from != self.target;
        (self.value(now), active)
    }
}
