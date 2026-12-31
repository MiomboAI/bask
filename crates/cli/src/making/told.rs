//! What is wrong with a thing that is to be made, in one line: what, where, for whom, and
//! what mends it.

use crate::phrase::{length, size};
use em_body::making::{Craft, Fault, Found};
use em_lang::told;

pub fn word(craft: Craft) -> &'static str {
    match craft {
        Craft::Printed => "printed",
        Craft::Milled => "milled",
    }
}

/// `bracket is only 0.2 mm thick at 1.6,0.3,0: printed plastic needs 0.8 mm`
pub fn fault(name: &str, found: &Found) -> String {
    let limits = found.craft.limits();
    let at = place(found.at);
    let stuff = match found.craft {
        Craft::Printed => "printed plastic",
        Craft::Milled => "milled metal",
    };
    match &found.fault {
        Fault::Open(sides) => format!("{name} is not closed, {sides} sides of its faces are open: only what has an inside can be {}", word(found.craft)),
        Fault::Thin { thick, area } => {
            let wall = format!("{stuff} needs {}, or {} close to something thicker", sized(limits.wall), sized(limits.held));
            let much = area.filter(|a| *a >= 0.01).map_or(String::new(), |a| format!(", {} cm2 of it", told(a as f32)));
            if *thick == 0.0 { format!("{name} thins out to nothing at {at}: {wall}") } else { format!("{name} is only {} thick at {at}{much}: {wall}", sized(*thick)) }
        }
        Fault::Hole { wide, wall, least } => {
            let left = if *wall < 1e-4 { "nothing".into() } else { sized(*wall) };
            format!("{name} has {left} left beside a hole of {} at {at}: {stuff} needs {}, so move the hole or make it narrower", sized(*wide), sized(*least))
        }
        Fault::Slot { wide } => match found.craft {
            Craft::Printed => format!("{name}: a gap of {} at {at} closes up in printed plastic: make it {} or none", sized(*wide), sized(limits.gap)),
            Craft::Milled => format!("{name}: a slot of {} at {at} is too narrow for a cutter in metal: make it {}", sized(*wide), sized(limits.gap)),
        },
        Fault::Gap { wide } => format!("{name}: a gap of {} at {at} neither touches nor stands clear in {stuff}: make it {} or none", sized(*wide), sized(limits.fit)),
        Fault::Loose { pieces, size: sides, off } => {
            let off = off.map_or(String::new(), |o| format!(", {} off", sized(o)));
            format!("{name} is {} in {pieces} pieces that nothing holds together: one of {} at {at}{off}; let it run into the rest or make it a thing of its own", word(found.craft), size(&sides.map(|s| s as f32)))
        }
        Fault::Hangs { far, bridge, area, instead } => {
            let how = match far {
                Some(far) if *bridge => format!("spans {} over nothing", sized(*far)),
                Some(far) => format!("reaches {} out over nothing", sized(*far)),
                None => "begins over nothing".into(),
            };
            let other = instead.map_or("a slope of 45 degrees below it or a support".into(), |(axis, over)| format!("{} or slope it by 45 degrees", lay(axis, over)));
            format!("{name} {how} at {at}, {} cm2, in printed plastic as it stands: {other}", told(*area as f32))
        }
        Fault::Corners { count, long } => {
            let some = if *count == 1 { format!("a sharp inner corner {} long at {at}", sized(*long)) } else { format!("{count} sharp inner corners, one {} long at {at}", sized(*long)) };
            format!("{name} has {some}: a cutter in metal leaves them round, by {} at that depth", sized((0.2 * long).max(0.05)))
        }
    }
}

/// How something is to lie so that this axis of its own is up, or down.
fn lay(axis: usize, over: bool) -> &'static str {
    match (axis, over) {
        (0, false) => "lay it on its left side",
        (0, true) => "lay it on its right side",
        (1, false) => "stand it upright",
        (1, true) => "turn it upside down",
        (_, false) => "lay it on its back",
        (_, true) => "lay it on its front",
    }
}

/// `0.3 mm`, `4 cm`
fn sized(v: f64) -> String {
    length(&[v as f32])
}

/// As one writes it behind `at`.
fn place(at: [f64; 3]) -> String {
    at.map(|c| format!("{}", (c * 100.0).round() / 100.0 + 0.0)).join(",")
}
