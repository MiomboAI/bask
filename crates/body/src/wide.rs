//! Vectors in double precision, for sums over many triangles and for circles
//! through points that lie close together.

use em_base::V3;

pub type W3 = [f64; 3];

pub fn wide(v: V3) -> W3 {
    [v.x as f64, v.y as f64, v.z as f64]
}

pub fn narrow(v: W3) -> V3 {
    V3::new(v[0] as f32, v[1] as f32, v[2] as f32)
}

pub fn sub(a: W3, b: W3) -> W3 {
    std::array::from_fn(|k| a[k] - b[k])
}

pub fn dot(a: W3, b: W3) -> f64 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

/// How far one place is from another.
pub fn far(a: W3, b: W3) -> f64 {
    let d = sub(a, b);
    dot(d, d).sqrt()
}

pub fn cross(a: W3, b: W3) -> W3 {
    [a[1] * b[2] - a[2] * b[1], a[2] * b[0] - a[0] * b[2], a[0] * b[1] - a[1] * b[0]]
}

/// Of length one; nothing stays nothing.
pub fn unit(v: W3) -> W3 {
    let long = dot(v, v).sqrt();
    if long > 0.0 { v.map(|c| c / long) } else { v }
}

/// The same direction without what may be only rounding: along an axis if it is
/// nearly so.
pub fn plain(v: W3) -> W3 {
    unit(unit(v).map(|c| if c.abs() < 1e-4 { 0.0 } else { c }))
}

/// Normal of a triangle, twice as long as its area.
pub fn normal([a, b, c]: [W3; 3]) -> W3 {
    cross(sub(b, a), sub(c, a))
}

/// Six times the volume between a triangle and the origin.
pub fn six_volumes([a, b, c]: [W3; 3]) -> f64 {
    dot(a, cross(b, c))
}
