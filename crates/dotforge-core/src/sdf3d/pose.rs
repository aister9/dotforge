//! Local joint transforms. Angles are XYZ Euler degrees, applied X first.
use super::V;
use serde::Deserialize;
use std::collections::BTreeMap;

#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Joint {
    parent: Option<String>,
    #[serde(default)]
    offset: V,
    #[serde(default)]
    rotation: V,
    #[serde(default)]
    pub keys: Vec<Key>,
}
#[derive(Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Key {
    phase: f32,
    #[serde(default)]
    rotation: V,
    #[serde(default)]
    offset: V,
}
#[derive(Clone, Copy)]
pub(super) struct Pose {
    pub origin: V,
    axes: [V; 3],
}
impl Pose {
    pub fn identity() -> Self {
        Self {
            origin: V::default(),
            axes: [V(1., 0., 0.), V(0., 1., 0.), V(0., 0., 1.)],
        }
    }
    pub fn vector(self, V(x, y, z): V) -> V {
        self.axes[0] * x + self.axes[1] * y + self.axes[2] * z
    }
    pub fn local_vector(self, v: V) -> V {
        V(
            v.dot(self.axes[0]),
            v.dot(self.axes[1]),
            v.dot(self.axes[2]),
        )
    }
    pub fn local(self, p: V) -> V {
        self.local_vector(p - self.origin)
    }
    pub fn child(self, offset: V, rotation: V) -> Self {
        let (a, b) = rotation.0.to_radians().sin_cos();
        let (c, d) = rotation.1.to_radians().sin_cos();
        let (e, f) = rotation.2.to_radians().sin_cos();
        Self {
            origin: self.origin + self.vector(offset),
            axes: [
                self.vector(V(f * d, e * d, -c)),
                self.vector(V(f * c * a - e * b, e * c * a + f * b, d * a)),
                self.vector(V(f * c * b + e * a, e * c * b - f * a, d * b)),
            ],
        }
    }
}
impl Joint {
    fn sample(&self, phase: f32) -> Result<(V, V), String> {
        let keys = &self.keys;
        if keys.is_empty() {
            return Ok((self.offset, self.rotation));
        }
        if keys.iter().any(|k| !(0. ..1.).contains(&k.phase))
            || keys.windows(2).any(|k| k[0].phase >= k[1].phase)
        {
            return Err("key phases must increase within [0,1)".into());
        }
        let t = phase.rem_euclid(1.);
        let i = keys.partition_point(|k| k.phase <= t);
        let a = &keys[(i + keys.len() - 1) % keys.len()];
        let b = &keys[i % keys.len()];
        let span = if b.phase > a.phase {
            b.phase - a.phase
        } else {
            1. + b.phase - a.phase
        };
        let u = (t - a.phase).rem_euclid(1.) / span;
        let u = u * u * (3. - 2. * u);
        Ok((
            self.offset + a.offset + (b.offset - a.offset) * u,
            self.rotation + a.rotation + (b.rotation - a.rotation) * u,
        ))
    }
}
pub(super) fn resolve(
    joints: &BTreeMap<String, Joint>,
    phase: f32,
) -> Result<BTreeMap<String, Pose>, String> {
    let mut poses = BTreeMap::new();
    while poses.len() < joints.len() {
        let last = poses.len();
        for (name, j) in joints {
            if poses.contains_key(name) {
                continue;
            }
            let parent = match &j.parent {
                None => Pose::identity(),
                Some(id) => match poses.get(id) {
                    Some(p) => *p,
                    None if joints.contains_key(id) => continue,
                    None => return Err(format!("sdf3d: {name} has unknown parent {id}")),
                },
            };
            let (offset, rotation) = j.sample(phase).map_err(|e| format!("sdf3d: {name}: {e}"))?;
            poses.insert(name.clone(), parent.child(offset, rotation));
        }
        if poses.len() == last {
            return Err("sdf3d: joint hierarchy contains a cycle".into());
        }
    }
    Ok(poses)
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn chain_and_loop() {
        let joints=serde_json::from_str(r#"{"hand":{"parent":"shoulder","offset":[2,0,0]},"shoulder":{"offset":[1,0,0],"keys":[{"phase":0},{"phase":0.5,"rotation":[0,0,180]}]}}"#).unwrap();
        for t in [0.25, 0.75, 1.25] {
            let p = resolve(&joints, t).unwrap()["hand"];
            assert!((p.origin - V(1., 2., 0.)).length() < 0.0001);
            assert!((p.local(V(1., 3., 0.)) - V(1., 0., 0.)).length() < 0.0001);
        }
    }
    #[test]
    fn bad_rigs() {
        for input in [
            r#"{"a":{"parent":"a"}}"#,
            r#"{"a":{"parent":"b"}}"#,
            r#"{"a":{"keys":[{"phase":0},{"phase":0}]}}"#,
        ] {
            assert!(resolve(&serde_json::from_str(input).unwrap(), 0.).is_err())
        }
    }
}
