//! Authored choreography. Offsets refer to presentation frames, not simulation ticks.
#[derive(Clone, Copy, Debug)]
pub struct Impact {
    pub frame: u32,
    /// Additional exposures of the contact pose. Sparks continue on the presentation clock.
    pub hold: u32,
    pub strength: f32,
}
impl Impact {
    pub fn age(self, frame: f32) -> f32 {
        frame - self.frame as f32
    }
    pub fn decay(self, frame: f32, life: f32) -> f32 {
        let t = self.age(frame);
        if t < 0. || life <= 0. {
            0.
        } else {
            self.strength * (1. - t / life).max(0.).powi(2)
        }
    }
    pub fn recoil(self, frame: f32, frequency: f32, loss: f32) -> f32 {
        let t = (self.age(frame) - self.hold as f32).max(0.);
        self.strength * (frequency * t).sin() * (-loss * t).exp()
    }
}
#[derive(Clone, Copy)]
pub enum Curve {
    Linear,
    Smooth,
    Accelerate,
    Out,
}
impl Curve {
    pub fn sample(self, t: f32) -> f32 {
        let t = t.clamp(0., 1.);
        match self {
            Self::Linear => t,
            Self::Smooth => t * t * (3. - 2. * t),
            Self::Accelerate => t * t,
            Self::Out => 1. - (1. - t).powi(3),
        }
    }
}
/// Each key specifies the easing into its pose. A contact consumes part of
/// the following interval without shifting any subsequent authored keys.
pub struct Timeline<'a, const N: usize> {
    keys: &'a [(u32, Curve, [f32; N])],
    impacts: &'a [Impact],
}
impl<'a, const N: usize> Timeline<'a, N> {
    pub fn new(keys: &'a [(u32, Curve, [f32; N])], impacts: &'a [Impact]) -> Result<Self, String> {
        if keys.is_empty() || keys.windows(2).any(|w| w[1].0 <= w[0].0) {
            return Err("expected strictly increasing keys".into());
        }
        for e in impacts {
            let i = keys
                .binary_search_by_key(&e.frame, |k| k.0)
                .map_err(|_| "missing contact key")?;
            if keys.get(i + 1).is_none_or(|k| k.0 - e.frame <= e.hold) {
                return Err("hold overlaps following key".into());
            }
        }
        Ok(Self { keys, impacts })
    }
    pub fn sample(&self, frame: f32) -> [f32; N] {
        let i = self.keys.partition_point(|k| k.0 as f32 <= frame);
        if i == 0 {
            return self.keys[0].2;
        }
        let (a, _, from) = self.keys[i - 1];
        let Some(&(b, ease, to)) = self.keys.get(i) else {
            return from;
        };
        let start = a + self
            .impacts
            .iter()
            .find(|e| e.frame == a)
            .map_or(0, |e| e.hold);
        let t = ease.sample((frame - start as f32) / (b - start) as f32);
        std::array::from_fn(|j| from[j] + (to[j] - from[j]) * t)
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn independent_clocks() {
        let keys = [(2, Curve::Linear, [2.]), (8, Curve::Linear, [10.])];
        let events = [Impact {
            frame: 2,
            hold: 2,
            strength: 1.,
        }];
        let t = Timeline::new(&keys, &events).unwrap();
        assert_eq!(t.sample(4.), [2.]);
        assert_eq!(t.sample(6.), [6.]);
        assert_eq!(t.sample(8.), [10.]);
        assert!(events[0].decay(4., 10.) < 1.);
        assert_eq!(events[0].recoil(4., 1., 0.2), 0.);
        assert!(Timeline::new(
            &keys,
            &[Impact {
                hold: 6,
                ..events[0]
            }]
        )
        .is_err());
    }
}
