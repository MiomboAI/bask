//! White-furnace tests: under light from everywhere a surface that absorbs
//! nothing must return exactly what arrives, whatever its layers.

use em_base::hash::Rng;
use em_base::sampler::{self, Sampler8};
use em_base::{v3, Fx8, Ix8, Mx8, V3x8, V3};
use em_shade::{Bsdf, Surface};
use std::array::from_fn;
use std::f32::consts::PI;

fn k(v: f32) -> Fx8 {
    Fx8::splat(v)
}

fn white() -> Surface {
    Surface {
        color: V3x8::one(),
        rough: k(0.5),
        body_rough: k(0.5),
        haze: k(0.0),
        metal: k(0.0),
        rim: V3x8::one(),
        spec: k(1.0),
        aniso: k(0.0),
        coat: k(0.0),
        coat_rough: k(0.1),
        blur: k(0.0),
        sheen: k(0.0),
        clear: k(0.0),
        through: k(0.0),
        film: k(0.0),
        thin: Mx8::splat(false),
    }
}

/// `s` seen at cosine `mu`.
fn seen(s: &Surface, mu: f32, eta: f32) -> Bsdf {
    let wo = V3x8::splat(v3((1.0 - mu * mu).sqrt(), 0.0, mu));
    Bsdf::new(s, V3x8::splat(V3::Z), V3x8::splat(V3::X), wo, k(eta))
}

/// Light returned per light arriving from all around: once as the mean weight
/// of sampled directions and once by integrating `eval` over directions.
fn returned(b: &Bsdf) -> (f32, f32) {
    let (mut a, mut e) = (0.0, 0.0);
    const G: i32 = 4096;
    for g in 0..G {
        let q = Sampler8 { seed: Ix8::splat(9), index: Ix8::from_array(from_fn(|i| g * 8 + i as i32)) };
        let (u, _) = q.get2(0);
        let (v, w) = q.get2(1);
        let r = b.sample(u, v, w);
        a += r.valid.select(r.weight.x, Fx8::zero()).sum();
        let (x, y) = q.get2(2);
        let f = b.eval(sampler::cone(x, y, k(-1.0)));
        e += (f.diffuse.x + f.glossy.x).sum() * 4.0 * PI;
    }
    (a / (G * 8) as f32, e / (G * 8) as f32)
}

fn albedo(s: &Surface, mu: f32, eta: f32) -> (f32, f32) {
    returned(&seen(s, mu, eta))
}

const VIEWS: [f32; 4] = [0.12, 0.35, 0.7, 0.97];

#[test]
fn white_surfaces_return_what_arrives() {
    let cases: [(&str, f32, fn(&mut Surface)); 9] = [
        ("body", 1.5, |_| {}),
        ("varnish", 1.5, |s| s.coat = k(1.0)),
        ("wet", 1.5, |s| s.coat = k(0.5)),
        ("fuzz", 1.5, |s| s.sheen = k(1.0)),
        ("metal", 1.5, |s| s.metal = k(1.0)),
        ("brushed", 1.5, |s| (s.metal, s.aniso) = (k(1.0), k(0.8))),
        ("into glass", 1.5, |s| s.clear = k(1.0)),
        ("out of glass", 1.0 / 1.5, |s| s.clear = k(1.0)),
        ("sheet", 1.5, |s| (s.clear, s.thin) = (k(1.0), Mx8::splat(true))),
    ];
    for (name, eta, edit) in cases {
        for mu in VIEWS {
            for rough in [0.0, 0.2, 0.5, 0.8, 1.0] {
                let mut s = Surface { rough: k(rough), body_rough: k(rough), ..white() };
                edit(&mut s);
                let (a, _) = albedo(&s, mu, eta);
                // Layers are matched for the way out only and stretched facets
                // use the table of round ones, so these may keep some light;
                // nothing may give more than it gets.
                let least = match name {
                    "metal" | "into glass" | "out of glass" | "sheet" => 0.94,
                    "brushed" if rough >= 0.5 => 0.7,
                    _ => 0.88,
                };
                assert!(a > least && a < 1.04, "{name} mu {mu} rough {rough}: albedo {a}");
            }
        }
    }
}

#[test]
fn any_mixture_conserves_energy_and_sampling_matches_evaluation() {
    let mut r = Rng::new(5);
    for i in 0..160 {
        // Half of the settings at their ends, where layers interact most.
        let mut f = || if r.f() < 0.5 { r.f().round() } else { r.f() };
        let rough = k(0.4 + 0.6 * f());
        let s = Surface {
            rough,
            body_rough: rough,
            haze: k(0.0),
            metal: k(f()),
            rim: V3x8::one() * (0.7 + 0.3 * f()),
            spec: k(f()),
            aniso: k(0.5 * f()),
            coat: k(f()),
            coat_rough: k(0.4 + 0.6 * f()),
            sheen: k(f()),
            clear: k(f()),
            through: k(f()),
            film: k(600.0 * f()),
            thin: Mx8::splat(f() > 0.5),
            ..white()
        };
        let mu = VIEWS[i % VIEWS.len()];
        // Sheets are always entered from outside.
        let eta = if s.thin.any() { 1.5 } else { [1.5, 1.0 / 1.5, 1.33][i % 3] };
        let (a, e) = albedo(&s, mu, eta);
        assert!(a < 1.07, "mixture {i}: albedo {a} at mu {mu}, eta {eta}\n{s:?}");
        assert!((a - e).abs() < 0.06, "mixture {i}: sampled {a}, evaluated {e} at mu {mu}, eta {eta}\n{s:?}");
    }
}

/// A path goes through the body or is left with the rest. Nothing is lost by
/// that, and none of the paths left weighs much more than others: those would
/// be sparks in the picture.
#[test]
fn a_choice_to_go_through_the_body_leaves_no_heavy_paths() {
    for share in [0.3, 0.9, 1.0] {
        let whole = seen(&Surface { rough: k(0.3), ..white() }, 0.7, 1.5);
        let through = whole.p_body().to_array()[0] * share;
        let mut rest = whole;
        rest.split_body(k(share));
        let body = whole.albedo().0.x.to_array()[0] * share;
        let (all, left) = (returned(&whole).0, returned(&rest).0);
        assert!((body + left - all).abs() < 0.02, "share {share}: {body} through the body and {left} left of {all}");
        let mut r = Rng::new(3);
        let mut draw = || Fx8::from_array(from_fn(|_| r.f()));
        let heaviest = (0..4096).fold(0.0f32, |m, _| {
            let s = rest.sample(draw(), draw(), draw());
            s.valid.select(s.weight.x, Fx8::zero()).to_array().into_iter().fold(m, f32::max)
        });
        assert!(heaviest / (1.0 - through) < 3.0, "share {share}: a path weighs {}", heaviest / (1.0 - through));
    }
}

#[test]
fn smooth_glass_splits_by_fresnel() {
    let s = Surface { rough: k(0.0), clear: k(1.0), ..white() };
    let (a, _) = albedo(&s, 0.8, 1.5);
    assert!((a - 1.0).abs() < 0.01, "{a}");
    // Beyond the critical angle everything reflects.
    let (a, _) = albedo(&s, 0.3, 1.0 / 1.5);
    assert!((a - 1.0).abs() < 0.01, "{a}");
}

/// A matte sheet without any highlight passes on exactly its colour.
#[test]
fn translucent_sheets_conserve_energy() {
    for through in [0.0, 0.5, 1.0] {
        let s = Surface { spec: k(0.0), through: k(through), ..white() };
        let (a, e) = albedo(&s, 0.95, 1.5);
        assert!((a - 1.0).abs() < 0.01 && (e - 1.0).abs() < 0.01, "through {through}: sampled {a} evaluated {e}");
    }
}

#[test]
fn rough_bodies_return_light_to_where_it_came_from() {
    let at = |rough: f32, wi: V3| {
        let wo = V3x8::splat(v3(0.8, 0.0, 0.6));
        let s = Surface { body_rough: k(rough), spec: k(0.0), color: V3x8::gray(k(0.5)), ..white() };
        let b = Bsdf::new(&s, V3x8::splat(V3::Z), V3x8::splat(V3::X), wo, k(1.5));
        b.eval(V3x8::splat(wi)).diffuse.x.lane(0)
    };
    let (back, ahead) = (v3(0.8, 0.0, 0.6), v3(-0.8, 0.0, 0.6));
    assert!((at(0.0, back) - at(0.0, ahead)).abs() < 1e-4);
    assert!(at(1.0, back) > 1.5 * at(1.0, ahead));
}

#[test]
fn scratches_spread_light_across_themselves() {
    // Seen from straight above, the scratches running along x.
    let s = Surface { metal: k(1.0), rough: k(0.4), aniso: k(0.8), ..white() };
    let b = Bsdf::new(&s, V3x8::splat(V3::Z), V3x8::splat(V3::X), V3x8::splat(V3::Z), k(1.5));
    let from = |d: V3| b.eval(V3x8::splat(d.norm())).glossy.x.to_array()[0];
    let (along, across) = (from(v3(0.8, 0.0, 1.0)), from(v3(0.0, 0.8, 1.0)));
    assert!(across > 5.0 * along, "across {across} along {along}");
}

/// A blurred highlight sends back what a sharp one does, from low angles too,
/// where a rougher surface would lose light.
#[test]
fn blurred_highlights_stay_as_bright() {
    let black = Surface { color: V3x8::zero(), rough: k(0.3), ..white() };
    let metal = Surface { metal: k(1.0), color: V3x8::gray(k(0.5)), ..black };
    // The tables know Schlick's curve, which bodies without a coat and films
    // do not quite follow.
    let cases = [
        ("gloss", 0.09, black),
        ("varnish", 0.01, Surface { coat: k(1.0), coat_rough: k(0.2), rough: k(0.8), ..black }),
        ("metal", 0.01, metal),
        ("film", 0.09, Surface { film: k(300.0), ..metal }),
        ("mirror", 0.01, Surface { rough: k(0.0), ..metal }),
    ];
    for (name, off, s) in cases {
        for mu in VIEWS {
            let (sharp, _) = albedo(&s, mu, 1.5);
            let (sampled, evaluated) = albedo(&Surface { blur: k(0.25), ..s }, mu, 1.5);
            assert!((sampled / sharp - 1.0).abs() < off, "{name} mu {mu}: {sharp} became {sampled}");
            assert!(name == "mirror" || (evaluated / sharp - 1.0).abs() < off, "{name} mu {mu}: {sharp} became {evaluated}");
        }
    }
    let rougher = Surface { rough: k(0.56), ..black };
    assert!(albedo(&rougher, VIEWS[0], 1.5).0 < 0.8 * albedo(&black, VIEWS[0], 1.5).0);
}

/// Softened lobes send back as much light, less of it one way; mirrors are
/// left to those who follow them.
#[test]
fn softening_spreads_light_and_keeps_it() {
    let polished = |rough: f32| Surface { metal: k(1.0), rough: k(rough), ..white() };
    for mu in [0.35, 0.7, 0.97] {
        let b = seen(&polished(0.12), mu, 1.5);
        let soft = b.softened(k(0.1));
        let (sampled, evaluated) = returned(&soft);
        // The gain stays that of the narrow lobe, which costs a little light.
        assert!(sampled > 0.94 && sampled < 1.01 && (sampled - evaluated).abs() < 0.01, "{mu}: {sampled} {evaluated}");
        let straight = V3x8::splat(v3(-(1.0 - mu * mu).sqrt(), 0.0, mu));
        let peak = |b: &Bsdf| b.eval(straight).glossy.x.lane(0);
        assert!(peak(&soft) < 0.05 * peak(&b), "{mu}: {} {}", peak(&soft), peak(&b));
        assert_eq!(peak(&seen(&polished(0.01), mu, 1.5).softened(k(0.1))), 0.0);
    }
}
