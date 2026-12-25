//! Built-in shapes that grow. Each part of a plant differs by `seed`, which
//! a definition draws at random: `seed 0..99999`.

use crate::prims::D::*;
use crate::prims::Prim;
use em_geo::plants::{Clump, Leaf};

pub const PLANTS: &[Prim] = &[
    Prim {
        name: "blades",
        params: &[
            ("count", Req),
            ("height", Req),
            ("width", Num(0.4)),
            ("radius", Num(2.0)),
            ("lean", Num(14.0)),
            ("curl", Num(45.0)),
            ("fold", Num(0.0)),
            ("seg", Num(5.0)),
            ("seed", Num(0.0)),
        ],
        points: false,
        make: |a| {
            let c = Clump {
                count: (a.num("count") + 0.5).clamp(0.0, 1e5) as usize,
                radius: a.num("radius"),
                height: a.num("height"),
                width: a.num("width"),
                lean: a.num("lean"),
                curl: a.num("curl"),
                fold: a.num("fold"),
                seg: a.num("seg").clamp(1.0, 64.0) as usize,
                seed: a.num("seed") as u32,
            };
            Ok(c.mesh())
        },
    },
    Prim {
        name: "leaf",
        params: &[
            ("length", Req),
            ("width", Req),
            ("widest", Num(0.4)),
            ("tip", Num(0.6)),
            ("lobes", Num(0.0)),
            ("depth", Num(0.4)),
            ("teeth", Num(0.0)),
            ("fold", Num(0.15)),
            ("droop", Num(20.0)),
            ("wave", Num(0.06)),
            ("stalk", Num(0.0)),
            ("seg", Num(12.0)),
            ("seed", Num(0.0)),
        ],
        points: false,
        make: |a| {
            let l = Leaf {
                length: a.num("length"),
                width: a.num("width"),
                widest: a.num("widest"),
                tip: a.num("tip"),
                lobes: a.num("lobes"),
                depth: a.num("depth"),
                teeth: a.num("teeth"),
                fold: a.num("fold"),
                droop: a.num("droop"),
                wave: a.num("wave"),
                stalk: a.num("stalk"),
                seg: a.num("seg").clamp(2.0, 256.0) as usize,
                seed: a.num("seed") as u32,
            };
            Ok(l.mesh())
        },
    },
];
