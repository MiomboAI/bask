//! Built-in shapes that nature makes. Each part of a plant differs by `seed`,
//! which a definition draws at random: `seed 0..99999`.

use crate::prims::D::*;
use crate::prims::{Args, Prim};
use em_geo::bloom::Bloom;
use em_geo::dew::Dew;
use em_geo::florets::Florets;
use em_geo::plants::{Bristles, Clump, Fallen, Fronds, Leaf};
use em_geo::profile::spline3;
use em_geo::rocks::Rock;
use em_geo::runnels::{Runnels, BIG};
use em_geo::tree::{Foliage, Tree, WHOLE};

fn clump(a: &Args) -> Result<Clump, String> {
    Ok(Clump {
        count: a.count("count", 100_000)?,
        radius: a.num("radius"),
        height: a.num("height"),
        width: a.num("width"),
        lean: a.num("lean"),
        curl: a.num("curl"),
        fold: a.num("fold"),
        seg: a.num("seg").clamp(1.0, 64.0) as usize,
        seed: a.num("seed") as u32,
    })
}

pub const PLANTS: &[Prim] = &[
    Prim {
        name: "blades",
        params: &[
            ("count", Req),
            ("height", Req),
            ("width", Much(0.4)),
            ("radius", Num(2.0)),
            ("lean", Num(14.0)),
            ("curl", Num(45.0)),
            ("fold", Num(0.0)),
            ("seg", Num(5.0)),
            ("seed", Num(0.0)),
        ],
        points: false,
        make: |a| {
            Ok(clump(a)?.mesh())
        },
    },
    Prim {
        // Dew on `blades` with the same settings and the same seed: beads of
        // radius `size` along the edges, `every` so many cm where it is dry and
        // side by side where it is wet, `fine` ones for every cm² of a face
        // that is covered, and `drops` large ones on every blade, on average.
        name: "dew",
        params: &[
            ("count", Req),
            ("height", Req),
            ("width", Much(0.4)),
            ("radius", Num(2.0)),
            ("lean", Num(14.0)),
            ("curl", Num(45.0)),
            ("fold", Num(0.0)),
            ("seg", Num(5.0)),
            ("seed", Num(0.0)),
            ("size", Much(0.018)),
            ("every", Much(0.12)),
            ("fine", Much(220.0)),
            ("drops", Much(0.4)),
        ],
        points: false,
        make: |a| {
            let d = Dew { on: clump(a)?, size: a.num("size").max(1e-3), every: a.num("every").max(0.01), fine: a.num("fine"), drops: a.num("drops") };
            Ok(d.mesh())
        },
    },
    Prim {
        // Hairs all over a tube along the same points.
        name: "bristles",
        params: &[
            ("radius", Much(1.0)),
            ("count", Req),
            ("long", Much(0.25)),
            ("width", Much(0.02)),
            ("seed", Num(0.0)),
        ],
        points: true,
        make: |a| {
            let p = a.path(a.num("radius"))?;
            if p.len() < 2 {
                return Err("bristles need at least two x,y,z points".into());
            }
            let p = if a.traced || p.len() == 2 { p } else { spline3(&p, 12) };
            let b = Bristles { count: a.count("count", 100_000)?, long: a.num("long"), width: a.num("width"), seed: a.num("seed") as u32 };
            Ok(b.mesh(&p))
        },
    },
    Prim {
        name: "leaf",
        params: &[
            ("length", Req),
            ("width", Req),
            ("widest", Num(0.4)),
            ("tip", Num(0.6)),
            ("lobes", Much(0.0)),
            ("depth", Num(0.4)),
            ("teeth", Much(0.0)),
            ("fold", Num(0.15)),
            ("droop", Num(20.0)),
            ("wave", Num(0.06)),
            ("heart", Num(0.0)),
            ("stalk", Much(0.0)),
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
                heart: a.num("heart").clamp(0.0, 1.0),
                stalk: a.num("stalk"),
                seg: a.num("seg").clamp(2.0, 256.0) as usize,
                seed: a.num("seed") as u32,
            };
            Ok(l.mesh())
        },
    },
    Prim {
        name: "fronds",
        params: &[
            ("count", Req),
            ("length", Req),
            ("width", Much(20.0)),
            ("widest", Num(0.35)),
            ("pairs", Much(20.0)),
            ("slim", Much(0.15)),
            ("lobes", Much(0.0)),
            ("lean", Num(40.0)),
            ("vary", Num(15.0)),
            ("curl", Num(50.0)),
            ("droop", Num(15.0)),
            ("bare", Much(0.15)),
            ("seed", Num(0.0)),
        ],
        points: false,
        make: |a| {
            let f = Fronds {
                count: a.count("count", 400)?,
                length: a.num("length"),
                width: a.num("width"),
                widest: a.num("widest"),
                pairs: a.count("pairs", 400)?,
                slim: a.num("slim"),
                lobes: a.count("lobes", 64)?,
                lean: a.num("lean"),
                vary: a.num("vary"),
                curl: a.num("curl"),
                droop: a.num("droop"),
                bare: a.num("bare"),
                seed: a.num("seed") as u32,
            };
            Ok(f.mesh())
        },
    },
    Prim {
        name: "bloom",
        params: &[
            ("count", Req),
            ("length", Req),
            ("inner", Num(1.0)),
            ("width", Req),
            ("widest", Num(0.6)),
            ("foot", Num(0.3)),
            ("tip", Num(0.0)),
            ("notch", Num(0.0)),
            ("core", Num(0.3)),
            ("open", Num(70.0)),
            ("closed", Num(5.0)),
            ("seat", Num(0.0)),
            ("curl", Num(0.0)),
            ("lip", Num(0.0)),
            ("cup", Num(0.0)),
            ("wave", Num(0.0)),
            ("crumple", Num(0.0)),
            ("fold", Num(0.0)),
            ("twist", Num(0.0)),
            ("loose", Num(0.0)),
            ("furrow", Num(0.0)),
            ("sweep", Num(0.0)),
            ("torn", Num(0.0)),
            ("ring", Much(0.0)),
            ("seg", Num(10.0)),
            ("seed", Num(0.0)),
        ],
        points: false,
        make: |a| {
            let b = Bloom {
                count: a.count("count", 2_000)?,
                length: a.num("length"),
                inner: a.num("inner"),
                width: a.num("width"),
                widest: a.num("widest"),
                foot: a.num("foot"),
                tip: a.num("tip"),
                notch: a.num("notch"),
                core: a.num("core"),
                open: a.num("open"),
                closed: a.num("closed"),
                seat: a.num("seat"),
                curl: a.num("curl"),
                lip: a.num("lip"),
                cup: a.num("cup"),
                wave: a.num("wave"),
                crumple: a.num("crumple"),
                fold: a.num("fold"),
                twist: a.num("twist"),
                loose: a.num("loose"),
                furrow: a.num("furrow").clamp(0.0, 0.5),
                sweep: a.num("sweep").clamp(0.0, 60.0),
                torn: a.num("torn").clamp(0.0, 1.0),
                ring: a.count("ring", 2_000)?,
                seg: a.num("seg").clamp(2.0, 64.0) as usize,
                seed: a.num("seed") as u32,
            };
            Ok(b.mesh())
        },
    },
    Prim {
        // Florets or scales packed in a plant's golden spiral on a domed disc.
        name: "florets",
        params: &[
            ("count", Req),
            ("r", Req),
            ("dome", Num(0.0)),
            ("dent", Num(0.0)),
            ("tall", Much(0.3)),
            ("open", Num(0.0)),
            ("flare", Num(0.55)),
            ("lean", Num(22.0)),
            ("coarse", Num(1.0)),
            ("seed", Num(0.0)),
        ],
        points: false,
        make: |a| {
            let f = Florets {
                count: a.count("count", 16_000)?,
                radius: a.num("r"),
                dome: a.num("dome"),
                dent: a.num("dent"),
                tall: a.num("tall"),
                open: a.num("open").clamp(0.0, 1.0),
                flare: a.num("flare").clamp(0.0, 2.0),
                lean: a.num("lean").clamp(-60.0, 85.0),
                coarse: a.num("coarse").clamp(1.0, 64.0),
                seed: a.num("seed") as u32,
            };
            Ok(f.mesh())
        },
    },
    Prim {
        name: "fallen",
        params: &[
            ("count", Req),
            ("radius", Req),
            ("deep", Much(1.0)),
            ("length", Much(7.0)),
            ("slim", Much(0.6)),
            ("coarse", Num(1.0)),
            ("seed", Num(0.0)),
        ],
        points: false,
        make: |a| {
            let base = a.num("coarse");
            let length = a.num("length").max(1.0);
            let factor = if a.leeway > 0.0 {
                if a.check {
                    3.0
                } else if a.coarse {
                    (a.leeway / (0.04 * length)).clamp(1.0, 3.0)
                } else {
                    1.0
                }
            } else {
                1.0
            };
            let coarse = if factor > 1.0 {
                let c = (base.max(1.0) * factor).clamp(base, 12.0);
                if c > base {
                    a.fewer.set(true);
                }
                c
            } else {
                base
            };
            let f = Fallen {
                count: a.count("count", 100_000)?,
                radius: a.num("radius"),
                deep: a.num("deep"),
                length: a.num("length"),
                slim: a.num("slim"),
                coarse,
                seed: a.num("seed") as u32,
            };
            Ok(f.mesh())
        },
    },
    Prim {
        name: "growth",
        params: &[
            ("height", Req),
            ("radius", Req),
            ("leaves", Mat),
            ("tufts", Off),
            ("combs", Off),
            ("bare", Much(0.25)),
            ("spread", Much(0.7)),
            ("widest", Num(0.45)),
            ("forks", Much(1.0)),
            ("stubs", Much(0.0)),
            ("whole", Num(WHOLE)),
            ("stout", Much(1.0)),
            ("roots", Much(0.0)),
            ("limbs", Much(30.0)),
            ("twigs", Much(12.0)),
            ("sprigs", Much(6.0)),
            ("each", Much(14.0)),
            ("angle", Num(60.0)),
            ("lift", Num(0.4)),
            ("hang", Num(0.1)),
            ("gnarl", Num(0.5)),
            ("leaf", Much(9.0)),
            ("slim", Much(0.6)),
            ("coarse", Num(1.0)),
            ("seed", Num(0.0)),
        ],
        points: false,
        make: |a| {
            let t = Tree {
                height: a.num("height").max(1.0),
                radius: a.num("radius"),
                bare: a.num("bare").clamp(0.0, 0.95),
                spread: a.num("spread"),
                widest: a.num("widest"),
                forks: a.count("forks", 12)?,
                stubs: a.count("stubs", 200)?,
                whole: a.num("whole"),
                stout: a.num("stout"),
                roots: a.count("roots", 40)?,
                limbs: a.count("limbs", 400)?,
                twigs: a.count("twigs", 100)?,
                sprigs: a.count("sprigs", 100)?,
                leaves: a.count("each", 200)?,
                angle: a.num("angle"),
                lift: a.num("lift"),
                hang: a.num("hang"),
                gnarl: a.num("gnarl"),
                leaf: a.num("leaf"),
                slim: a.num("slim"),
                foliage: match (a.on("tufts"), a.on("combs")) {
                    (true, _) => Foliage::Tufts,
                    (_, true) => Foliage::Combs,
                    _ => Foliage::Leaves,
                },
                coarse: {
                    let base = a.num("coarse").clamp(1.0, 64.0);
                    let leaf = a.num("leaf").max(1.0);
                    let factor = if a.leeway > 0.0 {
                        if a.check {
                            3.0
                        } else if a.coarse {
                            (a.leeway / (0.04 * leaf)).clamp(1.0, 3.0)
                        } else {
                            1.0
                        }
                    } else {
                        1.0
                    };
                    if factor > 1.0 {
                        let c = (base * factor).clamp(base, 12.0);
                        if c > base {
                            a.fewer.set(true);
                        }
                        c
                    } else {
                        base
                    }
                },
                seed: a.num("seed") as u32,
            };
            Ok(t.mesh())
        },
    },
    Prim {
        name: "boulder",
        params: &[
            ("r", Req),
            ("flat", Much(0.7)),
            ("deep", Much(0.85)),
            ("cuts", Much(14.0)),
            ("worn", Num(0.5)),
            ("sunk", Num(0.0)),
            ("seg", Num(32.0)),
            ("seed", Num(0.0)),
        ],
        points: false,
        make: |a| {
            let r = Rock {
                radius: a.num("r"),
                tall: a.num("flat"),
                deep: a.num("deep"),
                cuts: a.count("cuts", 200)?,
                worn: a.num("worn"),
                sunk: a.num("sunk"),
                seg: a.count("seg", 256)?,
                seed: a.num("seed") as u32,
            };
            Ok(r.mesh())
        },
    },
    Prim {
        name: "runnels",
        params: &[("across", Req), ("up", Req), ("thick", Much(1.0)), ("big", Much(BIG)), ("runs", Much(1.0)), ("wind", Num(0.0)), ("greasy", Much(0.0)), ("drawn", Much(0.0)), ("detail", Much(1.0)), ("time", Num(0.0)), ("seed", Num(0.0))],
        points: false,
        make: |a| {
            let (wide, high) = (a.num("across").clamp(1.0, 400.0), a.num("up").clamp(1.0, 400.0));
            let r = Runnels {
                wide,
                high,
                thick: a.num("thick").clamp(0.0, 4.0),
                big: a.num("big").clamp(0.03, 0.4),
                runs: a.num("runs").clamp(0.0, 4.0),
                wind: a.num("wind").clamp(-60.0, 60.0),
                greasy: a.num("greasy").clamp(0.0, 1.0),
                drawn: a.num("drawn").clamp(0.0, 1.0),
                // With 1 the drops are about a ten-thousandth of the side of their pane off.
                detail: a.enough(a.num("detail").clamp(0.1, 20.0), (1e-4 * (wide * high).sqrt() / a.leeway).max(0.1)),
                time: a.num("time"),
                seed: a.num("seed") as u32,
            };
            Ok(r.mesh())
        },
    },
];
