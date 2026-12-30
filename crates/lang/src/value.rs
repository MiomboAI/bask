//! Runtime values. A scalar is either known now or a node of the field being
//! compiled, so the same expressions work for layout and for textures.

use crate::ast::Unit;
use em_base::{hash, v3, V3};
use em_field::N;

#[derive(Copy, Clone, Debug, PartialEq)]
pub enum S {
    K(f32),
    N(N),
}

impl S {
    pub fn known(self) -> Option<f32> {
        match self {
            S::K(v) => Some(v),
            S::N(_) => None,
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Val {
    Num(S, Unit),
    /// Point, direction, size or plain list of numbers.
    Vec(Vec<S>),
    Color([S; 3]),
    /// A name that stands for nothing; only some statements know what to do with it.
    Word(String),
    /// `"in quotes"`
    Text(String),
}

impl Val {
    pub fn k(v: f32) -> Val {
        Val::Num(S::K(v), Unit::None)
    }
    pub fn vec3(v: V3) -> Val {
        Val::Vec(vec![S::K(v.x), S::K(v.y), S::K(v.z)])
    }
    pub fn color(v: V3) -> Val {
        Val::Color([S::K(v.x), S::K(v.y), S::K(v.z)])
    }
    pub fn parts(&self) -> Vec<S> {
        match self {
            Val::Num(s, _) => vec![*s],
            Val::Vec(v) => v.clone(),
            Val::Color(c) => c.to_vec(),
            Val::Word(_) | Val::Text(_) => vec![],
        }
    }
    /// Constant scalar.
    pub fn num(&self) -> Option<f32> {
        match self {
            Val::Num(s, _) => s.known(),
            _ => None,
        }
    }
    /// Is every component a number that has an end, as far as it is known?
    pub fn is_finite(&self) -> bool {
        let all: &[S] = match self {
            Val::Num(s, _) => std::slice::from_ref(s),
            Val::Vec(v) => v,
            Val::Color(c) => c,
            Val::Word(_) | Val::Text(_) => &[],
        };
        all.iter().all(|s| s.known().is_none_or(f32::is_finite))
    }
    /// Constant components.
    pub fn nums(&self) -> Option<Vec<f32>> {
        let p = self.parts();
        (!p.is_empty()).then(|| p.into_iter().map(S::known).collect())?
    }
    /// Constant 3-vector; a scalar repeats.
    pub fn v3(&self) -> Option<V3> {
        match self.nums()?[..] {
            [a] => Some(V3::splat(a)),
            [a, b, c] => Some(v3(a, b, c)),
            _ => None,
        }
    }
    pub fn unit(&self) -> Unit {
        match self {
            Val::Num(_, u) => *u,
            _ => Unit::None,
        }
    }
    pub fn what(&self) -> &'static str {
        match self {
            Val::Num(..) => "a number",
            Val::Vec(v) if v.len() == 2 => "a pair",
            Val::Vec(_) => "a vector",
            Val::Color(_) => "a colour",
            Val::Word(_) => "a word",
            Val::Text(_) => "text",
        }
    }
    /// Content hash, for caching generated shapes and materials.
    pub fn key(&self) -> u64 {
        let tag = match self {
            Val::Num(..) => 1,
            Val::Vec(_) => 2,
            Val::Color(_) => 3,
            Val::Word(w) | Val::Text(w) => return hash::bytes64(w.as_bytes()),
        };
        self.parts().iter().fold(tag, |h, s| {
            let bits = match s {
                S::K(v) => v.to_bits() as u64,
                S::N(_) => unreachable!("fields are not cache keys"),
            };
            hash::combine64(h, bits)
        })
    }
}
