//! A track: a closed centreline, resampled one unit apart, and a lookup map
//! that tells every spot on the ground how far it is from the centreline
//! and which centreline sample is nearest (how far along the lap it is).
//!
//! World units are about half a metre. The map is MAP x MAP units.

use serde::{Deserialize, Serialize};

pub const MAP: usize = 1024;
/// Beyond this distance from the centreline the snowbanks start.
const BANK_FROM: f32 = 40.0;
/// How deep crevasses are, and how far past the road's edge they run.
pub const CREVASSE_DEPTH: f32 = 14.0;
const CREVASSE_REACH: f32 = 8.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Serialize, Deserialize)]
pub enum Surface {
    Road,
    Kerb,
    Powder,
    Bank,
    /// A slick patch on the road: hardly any grip.
    Ice,
    /// A creamy inlet across the road: jump it, or wade through slowly.
    Cream,
    /// Out on the frozen lake: clear, slippery ice, road and all.
    BlackIce,
    /// A conveyor belt in the workshop: it carries you along, faster.
    Conveyor,
}

/// A theme by the name course files use for it.
pub fn theme_named(name: &str) -> Option<Theme> {
    Some(match name.to_lowercase().as_str() {
        "frozen" => FROZEN,
        "eggnogg" => EGGNOGG,
        "morning" => MORNING,
        "candy" => CANDY,
        "ginger" => GINGER,
        "workshop" => WORKSHOP,
        "glacier" => GLACIER,
        "birch" => BIRCH,
        "fjord" => FJORD,
        "market" => MARKET,
        _ => return None,
    })
}

/// A course's colours.
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub road: (u8, u8, u8),
    pub kerb: [(u8, u8, u8); 2],
    pub powder: [(u8, u8, u8); 2],
    pub bank: [(u8, u8, u8); 2],
    /// The lake inside the loop: two tones and the colour of its specks.
    pub lake: [(u8, u8, u8); 3],
    /// Lake specks are cracks (thin lines) or flecks (dots).
    pub flecks: bool,
    pub ice: (u8, u8, u8),
    pub sky: [(u8, u8, u8); 2],
    pub haze: (u8, u8, u8),
    /// Far and near mountains.
    pub hills: [(u8, u8, u8); 2],
    pub aurora: bool,
    /// The flock against this sky.
    pub birds: (u8, u8, u8),
    /// Giant candy canes stand where pines would.
    pub canes: bool,
    /// Gingerbread houses stand among the pines.
    pub houses: bool,
    /// Indoors: a ceiling of rafters and lamps instead of sky, toys
    /// instead of pines, no birds.
    pub indoors: bool,
    /// Seracs (jagged spires of blue glacier ice) instead of pines.
    pub seracs: bool,
    /// Bare winter birches instead of pines.
    pub birches: bool,
    /// Christmas market stalls among the pines (and the huts in the road
    /// are stalls too).
    pub stalls: bool,
}

pub const FROZEN: Theme = Theme {
    road: (168, 174, 200),
    kerb: [(206, 36, 52), (244, 242, 246)],
    powder: [(206, 218, 244), (238, 244, 255)],
    bank: [(176, 188, 222), (250, 252, 255)],
    lake: [(128, 186, 214), (170, 214, 232), (226, 240, 250)],
    flecks: false,
    ice: (176, 226, 246),
    sky: [(12, 16, 46), (150, 160, 214)],
    haze: (196, 206, 234),
    hills: [(124, 132, 190), (70, 80, 132)],
    aurora: true,
    birds: (226, 232, 248),
    canes: false,
    houses: false,
    indoors: false,
    seracs: false,
    birches: false,
    stalls: false,
};

/// Eggnogg: a creamy lake flecked with nutmeg under a sunset.
pub const EGGNOGG: Theme = Theme {
    road: (186, 176, 188),
    kerb: [(226, 170, 52), (252, 242, 214)],
    powder: [(236, 226, 212), (252, 246, 234)],
    bank: [(214, 196, 178), (255, 250, 240)],
    lake: [(236, 208, 140), (248, 228, 176), (150, 92, 48)],
    flecks: true,
    ice: (200, 230, 240),
    sky: [(52, 34, 88), (252, 168, 120)],
    haze: (246, 212, 188),
    hills: [(196, 128, 150), (120, 70, 110)],
    aurora: false,
    birds: (52, 30, 52),
    canes: false,
    houses: false,
    indoors: false,
    seracs: false,
    birches: false,
    stalls: false,
};

#[derive(Clone, Copy)]
struct Cell {
    dist: f32,
    idx: u32,
}

pub struct Tree {
    pub x: f32,
    pub y: f32,
    /// Size factor, about 0.8 to 1.3.
    pub size: f32,
}

pub struct Track {
    pub name: &'static str,
    /// Centreline samples, one unit apart, closed (the last joins the first).
    pub pts: Vec<(f32, f32)>,
    /// Unit direction of travel at each sample.
    tangents: Vec<(f32, f32)>,
    /// Road half-width.
    pub half: f32,
    cells: Vec<Cell>,
    /// Ground height, MAP x MAP, one per unit cell.
    ground: Vec<f32>,
    pub lake: f32,
    pub trees: Vec<Tree>,
    pub theme: Theme,
    /// Ice patches on the road: centre and radius.
    pub ice: Vec<(f32, f32, f32)>,
    /// Inlets across the road: (first sample, length).
    pub inlets: Vec<(usize, usize)>,
    /// Kicker ramps on the road: (first sample, run).
    pub kicks: Vec<(usize, usize)>,
    /// Marker poles with pennants, either side of an inlet and along the
    /// road out on the lake.
    pub poles: Vec<(f32, f32)>,
    /// Stretches out on the frozen lake: (first sample, last sample).
    pub lake_spans: Vec<(usize, usize)>,
    /// Holes in the ice: centre and radius.
    pub holes: Vec<(f32, f32, f32)>,
    /// Cottages in the road: centre, size, and which way they face.
    pub cottages: Vec<(f32, f32, f32, f32)>,
    /// Conveyor belts along the road: (first sample, length).
    pub belts: Vec<(usize, usize)>,
    /// Stands of spectators beside the road, as fractions of the lap.
    pub stands: Vec<f32>,
    /// Crevasses across the road: (first sample, length).
    pub crevasses: Vec<(usize, usize)>,
    /// Weather: whether blizzards blow here, and how many snow tornadoes.
    pub blizzards: bool,
    pub twisters: usize,
    /// Where on the lap penguins cross the road (a polar bear lives there).
    pub penguins: Option<f32>,
    /// Where the Yule Cat sits, and whether Yule Lads lurk by the boxes.
    pub yule_cat: Option<f32>,
    pub yule_lads: bool,
    /// Where Ded Moroz stands, and Snegurochka, as fractions of the lap.
    pub ded_moroz: Option<f32>,
    pub snegurochka: Option<f32>,
    /// Ice Ded Moroz has laid on the road just now: centre and radius.
    pub frost: Option<(f32, f32, f32)>,
    /// The relief it was built from (read by the tests).
    #[cfg_attr(not(test), allow(dead_code))]
    pub relief: &'static Relief,
}

/// A cottage's height and half-width per unit of size (a gingerbread
/// house is drawn ten units tall and nine wide at size 1).
pub const COTTAGE_TALL: f32 = 10.0;
pub const COTTAGE_HALF: f32 = 4.5;

/// The lie of the land: heights along the lap as (fraction of the lap,
/// height) keys eased between, kickers that throw you into the air, and the
/// level of the lake inside the loop. Heights are in world units.
pub struct Relief {
    pub keys: &'static [(f32, f32)],
    /// (fraction of the lap at the lip, rise, run-up in samples): the road
    /// ramps up by `rise` over the run-up and drops back at the lip.
    pub kickers: &'static [(f32, f32, usize)],
    /// (fraction of the lap where it starts, length in samples): inlets of
    /// the lake that cross the road, a little below it.
    pub inlets: &'static [(f32, usize)],
    /// (from, to) fractions of the lap where the course runs out on the
    /// frozen lake: flat at the lake's level, no kerbs, open ice around.
    pub on_lake: &'static [(f32, f32)],
    /// Holes in the ice: (fraction of the lap, offset right, radius).
    pub holes: &'static [(f32, f32, f32)],
    /// Little houses standing in the road, to jump over (or go round):
    /// (fraction of the lap, size).
    pub cottages: &'static [(f32, f32)],
    /// Conveyor belts along the road: (fraction of the lap, length).
    pub belts: &'static [(f32, usize)],
    /// Tall walls instead of slopes down to a lake (indoors).
    pub walls: bool,
    /// Crevasses right across the road: (fraction of the lap, length).
    pub crevasses: &'static [(f32, usize)],
    pub lake: f32,
}

#[cfg(test)]
const FLAT: Relief = Relief { keys: &[], kickers: &[], inlets: &[], on_lake: &[], holes: &[], cottages: &[], belts: &[], walls: false, crevasses: &[], lake: 0.0 };

/// Candy Cane Forest: lilac dusk, mint kerbs, pink-tinged snow and a
/// frozen strawberry-milk lake with sprinkles.
pub const CANDY: Theme = Theme {
    road: (184, 176, 198),
    kerb: [(52, 186, 120), (246, 246, 250)],
    powder: [(232, 214, 234), (252, 244, 252)],
    bank: [(214, 190, 220), (255, 250, 255)],
    lake: [(232, 150, 184), (246, 192, 212), (255, 255, 255)],
    flecks: true,
    ice: (206, 236, 250),
    sky: [(74, 50, 120), (250, 190, 222)],
    haze: (246, 216, 234),
    hills: [(206, 156, 206), (150, 100, 162)],
    aurora: false,
    birds: (72, 40, 84),
    canes: true,
    houses: false,
    indoors: false,
    seracs: false,
    birches: false,
    stalls: false,
};

/// Gingerbread Village: an amber evening, icing kerbs, a frozen syrup pond.
pub const GINGER: Theme = Theme {
    road: (182, 168, 166),
    kerb: [(250, 250, 252), (232, 120, 152)],
    powder: [(232, 226, 236), (250, 246, 250)],
    bank: [(214, 204, 216), (255, 252, 255)],
    lake: [(196, 120, 50), (226, 162, 82), (255, 232, 182)],
    flecks: false,
    ice: (214, 234, 246),
    sky: [(30, 30, 82), (255, 170, 92)],
    haze: (250, 212, 176),
    hills: [(156, 112, 140), (94, 62, 92)],
    aurora: false,
    birds: (52, 34, 46),
    canes: false,
    houses: true,
    indoors: false,
    seracs: false,
    birches: false,
    stalls: false,
};

/// Santa's workshop, indoors: polished floorboards, painted kerbs, wood
/// shavings off the track, wooden walls, rafters and warm lamps above.
pub const WORKSHOP: Theme = Theme {
    road: (196, 152, 104),
    kerb: [(196, 36, 48), (40, 140, 70)],
    powder: [(206, 176, 128), (226, 200, 150)],
    bank: [(104, 66, 40), (140, 92, 56)],
    lake: [(70, 44, 28), (84, 54, 34), (60, 38, 24)],
    flecks: false,
    ice: (214, 234, 246),
    sky: [(40, 26, 18), (120, 80, 48)],
    haze: (150, 108, 70),
    hills: [(80, 52, 32), (60, 38, 24)],
    aurora: false,
    birds: (0, 0, 0),
    canes: false,
    houses: false,
    indoors: true,
    seracs: false,
    birches: false,
    stalls: false,
};

/// The Glacier: night under the northern lights, packed snow on blue
/// glacier ice, seracs standing about like broken teeth.
pub const GLACIER: Theme = Theme {
    road: (176, 196, 222),
    kerb: [(40, 110, 200), (236, 244, 255)],
    powder: [(196, 220, 246), (232, 242, 255)],
    bank: [(120, 170, 220), (200, 228, 250)],
    lake: [(60, 120, 180), (96, 160, 210), (190, 228, 248)],
    flecks: false,
    ice: (150, 214, 244),
    sky: [(6, 20, 40), (60, 120, 150)],
    haze: (150, 190, 220),
    hills: [(150, 176, 214), (90, 110, 160)],
    aurora: true,
    birds: (220, 236, 250),
    canes: false,
    houses: false,
    indoors: false,
    seracs: true,
    birches: false,
    stalls: false,
};

/// A bright, overcast winter morning.
/// The Birch Wood: a pink and gold winter dusk among bare birches, on a
/// troika road with red-and-gold kerbs.
pub const BIRCH: Theme = Theme {
    road: (190, 176, 186),
    kerb: [(190, 34, 44), (236, 190, 70)],
    powder: [(236, 222, 236), (250, 242, 248)],
    bank: [(214, 196, 220), (252, 246, 250)],
    lake: [(150, 160, 200), (186, 192, 224), (236, 236, 250)],
    flecks: false,
    ice: (196, 226, 248),
    sky: [(70, 60, 120), (250, 190, 150)],
    haze: (236, 206, 210),
    hills: [(170, 150, 190), (120, 104, 150)],
    aurora: false,
    birds: (60, 50, 70),
    canes: false,
    houses: false,
    indoors: false,
    seracs: false,
    birches: true,
    stalls: false,
};

/// The Fjord: a clear, cold morning between dark mountains, the fjord
/// frozen deep green-blue, red-and-white kerbs.
pub const FJORD: Theme = Theme {
    road: (164, 172, 190),
    kerb: [(200, 30, 44), (244, 246, 250)],
    powder: [(210, 222, 238), (242, 248, 255)],
    bank: [(170, 186, 214), (246, 250, 255)],
    lake: [(70, 128, 150), (104, 160, 178), (200, 232, 240)],
    flecks: false,
    ice: (170, 222, 240),
    sky: [(60, 100, 160), (236, 214, 200)],
    haze: (206, 216, 232),
    hills: [(70, 82, 110), (40, 48, 72)],
    aurora: false,
    birds: (40, 40, 56),
    canes: false,
    houses: false,
    indoors: false,
    seracs: false,
    birches: false,
    stalls: false,
};

/// The Night Market: deep blue night, warm lamplight, wooden stalls with
/// striped awnings and strings of lights, green-and-gold kerbs.
pub const MARKET: Theme = Theme {
    road: (150, 150, 176),
    kerb: [(30, 120, 70), (236, 190, 70)],
    powder: [(186, 194, 226), (226, 230, 248)],
    bank: [(150, 160, 200), (220, 226, 246)],
    lake: [(60, 70, 120), (80, 92, 150), (180, 190, 230)],
    flecks: false,
    ice: (170, 210, 240),
    sky: [(8, 12, 40), (70, 60, 110)],
    haze: (90, 90, 140),
    hills: [(60, 64, 110), (36, 40, 76)],
    aurora: false,
    birds: (200, 200, 230),
    canes: false,
    houses: false,
    indoors: false,
    seracs: false,
    birches: false,
    stalls: true,
};

pub const MORNING: Theme = Theme {
    road: (172, 178, 198),
    kerb: [(44, 96, 206), (240, 244, 250)],
    powder: [(214, 224, 240), (244, 248, 255)],
    bank: [(186, 198, 224), (252, 252, 255)],
    lake: [(118, 168, 204), (156, 198, 224), (226, 240, 250)],
    flecks: false,
    ice: (176, 226, 246),
    sky: [(112, 150, 200), (226, 236, 246)],
    haze: (220, 230, 242),
    hills: [(150, 166, 200), (96, 112, 150)],
    aurora: false,
    birds: (44, 44, 64),
    canes: false,
    houses: false,
    indoors: false,
    seracs: false,
    birches: false,
    stalls: false,
};

/// The courses in order, by name, each with a way to build its track
/// (from its file in `courses/`, see `course.rs`).
pub fn courses() -> Vec<(&'static str, Box<dyn Fn() -> Track>)> {
    crate::course::all().iter().map(|c| (c.name, Box::new(move || c.build()) as Box<dyn Fn() -> Track>)).collect()
}

fn catmull(p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), p3: (f32, f32), t: f32) -> (f32, f32) {
    let t2 = t * t;
    let t3 = t2 * t;
    let f = |a: f32, b: f32, c: f32, d: f32| 0.5 * (2.0 * b + (-a + c) * t + (2.0 * a - 5.0 * b + 4.0 * c - d) * t2 + (-a + 3.0 * b - 3.0 * c + d) * t3);
    (f(p0.0, p1.0, p2.0, p3.0), f(p0.1, p1.1, p2.1, p3.1))
}

/// Closed Catmull-Rom spline through `ctrl`, resampled every `step` units.
pub fn resample(ctrl: &[(f32, f32)], step: f32) -> Vec<(f32, f32)> {
    let n = ctrl.len();
    let mut dense = Vec::new();
    for i in 0..n {
        let (p0, p1, p2, p3) = (ctrl[(i + n - 1) % n], ctrl[i], ctrl[(i + 1) % n], ctrl[(i + 2) % n]);
        for k in 0..200 {
            dense.push(catmull(p0, p1, p2, p3, k as f32 / 200.0));
        }
    }
    let mut out = vec![dense[0]];
    // distance still to go before the next sample
    let mut need = step;
    for i in 0..dense.len() {
        let a = dense[i];
        let b = dense[(i + 1) % dense.len()];
        let seg = (b.0 - a.0).hypot(b.1 - a.1);
        let mut pos = 0.0;
        while seg - pos >= need {
            pos += need;
            let t = pos / seg;
            out.push((a.0 + (b.0 - a.0) * t, a.1 + (b.1 - a.1) * t));
            need = step;
        }
        need -= seg - pos;
    }
    // the walk ends where it began; drop a last sample that sits on the first
    if let (Some(l), Some(f)) = (out.last(), out.first()) {
        if (l.0 - f.0).hypot(l.1 - f.1) < step * 0.5 {
            out.pop();
        }
    }
    out
}

fn smooth(t: f32) -> f32 {
    let t = t.clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

/// Height of the road at each of `n` samples round the lap, kickers
/// included.
#[cfg(test)]
fn road_profile(r: &Relief, n: usize) -> Vec<f32> {
    let (base, kick) = lie_of_land(r, n);
    base.iter().zip(&kick).map(|(a, b)| a + b).collect()
}

/// The land's height along the lap, and the kicker ramps built on the road
/// on top of it (the snow beside a ramp stays at the land's height).
fn lie_of_land(r: &Relief, n: usize) -> (Vec<f32>, Vec<f32>) {
    let mut p = vec![0.0; n];
    if !r.keys.is_empty() {
        for (i, h) in p.iter_mut().enumerate() {
            let f = i as f32 / n as f32;
            // the keys before and after, wrapping round the lap
            let k = r.keys.iter().rposition(|k| k.0 <= f).unwrap_or(r.keys.len() - 1);
            let (a, b) = (r.keys[k], r.keys.get(k + 1).copied().unwrap_or((1.0 + r.keys[0].0, r.keys[0].1)));
            let span = (b.0 - a.0).max(1e-6);
            *h = a.1 + (b.1 - a.1) * smooth((f - a.0) / span);
        }
    }
    for &(f, len) in r.inlets {
        let s0 = (f * n as f32) as usize;
        for j in 0..len {
            // cream to the brim: just a touch below the land, so it shows
            // from far off as a flat strip rather than hiding in a hollow
            let k = (j as f32 + 0.5) / len as f32;
            p[(s0 + j) % n] -= 0.5 * (k * std::f32::consts::PI).sin();
        }
    }
    let mut kick = vec![0.0; n];
    for &(lip, rise, run) in r.kickers {
        let l = (lip * n as f32) as usize;
        for j in 0..run {
            let i = (l + n - run + j) % n;
            kick[i] += rise * (j + 1) as f32 / run as f32;
        }
    }
    (p, kick)
}

fn value_noise(x: f32, y: f32) -> f32 {
    let (xi, yi) = (x.floor() as i32, y.floor() as i32);
    let (fx, fy) = (smooth(x - xi as f32), smooth(y - yi as f32));
    let v = |a: i32, b: i32| (hash(a, b) & 0xffff) as f32 / 65535.0;
    let top = v(xi, yi) + (v(xi + 1, yi) - v(xi, yi)) * fx;
    let bot = v(xi, yi + 1) + (v(xi + 1, yi + 1) - v(xi, yi + 1)) * fx;
    top + (bot - top) * fy
}

/// Ground height for every cell: the road flat across at its profile
/// height, shoulders of powder rising gently to the snowbanks with soft
/// drifts, then down to the lake. Off the road it is smoothed so that where
/// two stretches of course meet at different heights the land between rolls
/// rather than steps.
fn ground_heights(cells: &[Cell], profile: &[f32], kick: &[f32], lake: f32, half: f32, on_lake: &[bool]) -> Vec<f32> {
    let bank = BANK_FROM.max(half + 4.0);
    let shoulder = |d: f32| (d - half - 2.5).max(0.0) * 0.1;
    let mut g = vec![lake; MAP * MAP];
    for y in 0..MAP {
        for x in 0..MAP {
            let c = cells[y * MAP + x];
            if !c.dist.is_finite() {
                continue;
            }
            let (d, base) = (c.dist, profile[c.idx as usize]);
            let edge = base + shoulder(bank);
            g[y * MAP + x] = if on_lake[c.idx as usize] {
                // out on the ice: flat all round
                base
            } else if d <= half + 2.5 {
                base + kick[c.idx as usize]
            } else if d <= bank {
                let drift = value_noise(x as f32 / 11.0, y as f32 / 11.0) - 0.5;
                base + shoulder(d) + drift * 2.4 * ((d - half - 2.5) / 10.0).min(1.0) * ((bank - d) / 6.0).min(1.0)
            } else if d <= bank + 6.0 {
                edge + 1.5 * (1.0 - ((d - bank - 3.0) / 3.0).abs())
            } else {
                edge + (lake - edge) * smooth((d - bank - 6.0) / 45.0)
            };
        }
    }
    // smooth off the road, twice
    for _ in 0..2 {
        let src = g.clone();
        for y in 2..MAP - 2 {
            for x in 2..MAP - 2 {
                if cells[y * MAP + x].dist <= half + 5.0 {
                    continue;
                }
                let mut sum = 0.0;
                for dy in 0..5 {
                    for dx in 0..5 {
                        sum += src[(y + dy - 2) * MAP + x + dx - 2];
                    }
                }
                g[y * MAP + x] = sum / 25.0;
            }
        }
    }
    g
}

fn hash(x: i32, y: i32) -> u32 {
    let mut h = (x as u32).wrapping_mul(0x9E37_79B1) ^ (y as u32).wrapping_mul(0x85EB_CA77);
    h ^= h >> 15;
    h = h.wrapping_mul(0xC2B2_AE3D);
    h ^ (h >> 13)
}

impl Track {
    #[cfg(test)]
    pub fn frozen_lake() -> Track {
        crate::course::named("Frozen Lake").build()
    }

    #[cfg(test)]
    pub fn eggnogg() -> Track {
        crate::course::named("Eggnogg").build()
    }

    #[cfg(test)]
    pub fn gingerbread_village() -> Track {
        crate::course::named("Gingerbread Village").build()
    }

    #[cfg(test)]
    pub fn workshop() -> Track {
        crate::course::named("The Workshop").build()
    }

    #[cfg(test)]
    pub fn birch_wood() -> Track {
        crate::course::named("The Birch Wood").build()
    }

    #[cfg(test)]
    pub fn glacier() -> Track {
        crate::course::named("The Glacier").build()
    }

    #[cfg(test)]
    pub fn thin_ice() -> Track {
        crate::course::named("Thin Ice").build()
    }

    /// Ice patches at (fraction of the lap, offset right, radius).
    pub(crate) fn add_ice(&mut self, at: &[(f32, f32, f32)]) {
        for &(f, side, r) in at {
            let i = (self.len() as f32 * f) as usize;
            let (px, py) = self.pts[i];
            let (tx, ty) = self.tangents[i];
            self.ice.push((px - ty * side, py + tx * side, r));
        }
    }

    pub fn on_ice(&self, x: f32, y: f32) -> bool {
        if let Some((fx, fy, r)) = self.frost {
            if (x - fx).hypot(y - fy) < r {
                return true;
            }
        }
        self.ice.iter().any(|&(ix, iy, r)| (x - ix).abs() < r && (y - iy).abs() < r && (x - ix).hypot(y - iy) < r)
    }

    /// A plain ring of road for tests.
    #[cfg(test)]
    pub fn ring(half: f32) -> Track {
        let ctrl: Vec<(f32, f32)> = (0..24).map(|i| {
            let a = i as f32 / 24.0 * std::f32::consts::TAU;
            (512.0 + 380.0 * a.cos(), 512.0 + 380.0 * a.sin())
        }).collect();
        Track::build("Ring", &ctrl, half, FROZEN, &FLAT)
    }

    pub(crate) fn build(name: &'static str, ctrl: &[(f32, f32)], half: f32, theme: Theme, relief: &'static Relief) -> Track {
        let pts = resample(ctrl, 1.0);
        // how far around each sample the map is filled in
        let reach = BANK_FROM.max(half + 4.0) as i32 + 16;
        let mut cells = vec![Cell { dist: f32::INFINITY, idx: 0 }; MAP * MAP];
        for (i, &(px, py)) in pts.iter().enumerate() {
            let (cx, cy) = (px as i32, py as i32);
            for y in (cy - reach).max(0)..(cy + reach).min(MAP as i32) {
                for x in (cx - reach).max(0)..(cx + reach).min(MAP as i32) {
                    let d = (x as f32 + 0.5 - px).hypot(y as f32 + 0.5 - py);
                    let c = &mut cells[y as usize * MAP + x as usize];
                    if d < c.dist {
                        c.dist = d;
                        c.idx = i as u32;
                    }
                }
            }
        }
        let n = pts.len();
        let tangents = (0..n)
            .map(|i| {
                let (a, b) = (pts[(i + n - 2) % n], pts[(i + 2) % n]);
                let (dx, dy) = (b.0 - a.0, b.1 - a.1);
                let l = dx.hypot(dy).max(1e-6);
                (dx / l, dy / l)
            })
            .collect();
        let (land, kick) = lie_of_land(relief, n);
        let lake_spans: Vec<(usize, usize)> = relief.on_lake.iter().map(|&(a, b)| ((a * n as f32) as usize, (b * n as f32) as usize)).collect();
        let out_on_lake: Vec<bool> = (0..n).map(|i| lake_spans.iter().any(|&(a, b)| (i + n - a) % n <= (b + n - a) % n)).collect();
        let mut ground = ground_heights(&cells, &land, &kick, relief.lake, half, &out_on_lake);
        if !relief.crevasses.is_empty() {
            // a chasm right across the road and out past the banks
            let spans: Vec<(usize, usize)> = relief.crevasses.iter().map(|&(f, len)| ((f * n as f32) as usize, len)).collect();
            for (k, c) in cells.iter().enumerate() {
                let i = c.idx as usize;
                if c.dist <= half + CREVASSE_REACH && spans.iter().any(|&(s0, len)| (i + n - s0) % n < len) {
                    ground[k] -= CREVASSE_DEPTH;
                }
            }
        }
        if relief.walls {
            // indoors: the floor stays level out to the walls, which rise
            // sheer beyond the bank
            let bank = BANK_FROM.max(half + 4.0);
            for (k, c) in cells.iter().enumerate() {
                let base = if c.dist.is_finite() { land[c.idx as usize] } else { 0.0 };
                ground[k] = if c.dist <= half + 2.5 {
                    ground[k]
                } else if c.dist <= bank {
                    base
                } else {
                    base + 16.0 * ((c.dist - bank) / 3.0).min(1.0)
                };
            }
        }
        let inlets = relief.inlets.iter().map(|&(f, len)| ((f * n as f32) as usize, len)).collect();
        let kicks = relief.kickers.iter().map(|&(lip, _, run)| (((lip * n as f32) as usize + n - run) % n, run)).collect();
        let mut t = Track { name, pts, tangents, half, cells, ground, lake: relief.lake, trees: Vec::new(), theme, ice: Vec::new(), inlets, kicks, poles: Vec::new(), lake_spans, holes: Vec::new(), cottages: Vec::new(), belts: relief.belts.iter().map(|&(f, len)| ((f * n as f32) as usize, len)).collect(), stands: Vec::new(), crevasses: relief.crevasses.iter().map(|&(f, len)| ((f * n as f32) as usize, len)).collect(), blizzards: false, twisters: 0, penguins: None, yule_cat: None, yule_lads: false, ded_moroz: None, snegurochka: None, frost: None, relief };
        for &(f, size) in relief.cottages {
            let i = (f * n as f32) as usize;
            let (px, py) = t.pts[i];
            t.cottages.push((px, py, size, t.heading_at(i)));
        }
        for &(f, side, r) in relief.holes {
            let i = (f * n as f32) as usize;
            let (px, py) = t.pts[i];
            let (tx, ty) = t.tangents[i];
            t.holes.push((px - ty * side, py + tx * side, r));
        }
        // marker poles along the road out on the lake
        let spans = t.lake_spans.clone();
        for (a, b) in spans {
            let mut i = a;
            while (i + n - a) % n <= (b + n - a) % n {
                let (px, py) = t.pts[i % n];
                let (tx, ty) = t.tangents[i % n];
                for side in [-(half + 3.0), half + 3.0] {
                    t.poles.push((px - ty * side, py + tx * side));
                }
                i = (i + 45) % n;
                if i < a && b > a {
                    break;
                }
            }
        }
        // marker poles either side of each inlet and crevasse
        let gaps: Vec<(usize, usize)> = t.inlets.iter().chain(t.crevasses.iter()).copied().collect();
        for (s0, len) in gaps {
            for i in [(s0 + n - 3) % n, (s0 + len + 2) % n] {
                let (px, py) = t.pts[i];
                let (tx, ty) = t.tangents[i];
                for side in [-(half + 4.0), half + 4.0] {
                    t.poles.push((px - ty * side, py + tx * side));
                }
            }
        }
        // pines on a jittered grid, in the powder between kerb and bank
        let grid = 9;
        for gy in 0..(MAP as i32 / grid) {
            for gx in 0..(MAP as i32 / grid) {
                let h = hash(gx, gy);
                if h % 100 >= 55 {
                    continue;
                }
                let x = (gx * grid) as f32 + (h >> 8 & 0xff) as f32 / 255.0 * grid as f32;
                let y = (gy * grid) as f32 + (h >> 16 & 0xff) as f32 / 255.0 * grid as f32;
                let d = t.dist(x, y);
                let on_ice = t.idx(x, y).is_some_and(|i| t.out_on_lake(i));
                if d > half + 9.0 && d < BANK_FROM - 3.0 && !on_ice {
                    t.trees.push(Tree { x, y, size: 0.8 + (h >> 24) as f32 / 255.0 * 0.5 });
                }
            }
        }
        t
    }

    pub fn len(&self) -> usize {
        self.pts.len()
    }

    /// Ground height at a point, smoothly between cells.
    pub fn height(&self, x: f32, y: f32) -> f32 {
        let (fx, fy) = (x - 0.5, y - 0.5);
        let (x0, y0) = (fx.floor(), fy.floor());
        let (tx, ty) = (fx - x0, fy - y0);
        let at = |cx: f32, cy: f32| -> f32 {
            if cx < 0.0 || cy < 0.0 || cx >= MAP as f32 || cy >= MAP as f32 {
                self.lake
            } else {
                self.ground[cy as usize * MAP + cx as usize]
            }
        };
        let top = at(x0, y0) + (at(x0 + 1.0, y0) - at(x0, y0)) * tx;
        let bot = at(x0, y0 + 1.0) + (at(x0 + 1.0, y0 + 1.0) - at(x0, y0 + 1.0)) * tx;
        top + (bot - top) * ty
    }

    /// The slope of the ground along a heading: rise per unit run.
    pub fn slope(&self, x: f32, y: f32, heading: f32) -> f32 {
        let (c, s) = (heading.cos(), heading.sin());
        (self.height(x + c, y + s) - self.height(x - c, y - s)) / 2.0
    }

    fn cell(&self, x: f32, y: f32) -> Option<Cell> {
        if x < 0.0 || y < 0.0 || x >= MAP as f32 || y >= MAP as f32 {
            return None;
        }
        Some(self.cells[y as usize * MAP + x as usize])
    }

    pub fn dist(&self, x: f32, y: f32) -> f32 {
        self.cell(x, y).map_or(f32::INFINITY, |c| c.dist)
    }

    /// Nearest centreline sample, if the spot is anywhere near the course.
    pub fn idx(&self, x: f32, y: f32) -> Option<usize> {
        self.cell(x, y).filter(|c| c.dist.is_finite()).map(|c| c.idx as usize)
    }

    /// Whether sample `i` is on a kicker ramp, and how far up it (0..1).
    pub fn on_kick(&self, i: usize) -> Option<f32> {
        let n = self.len();
        self.kicks.iter().find_map(|&(s, run)| {
            let k = (i + n - s) % n;
            (k < run).then(|| k as f32 / run as f32)
        })
    }

    /// Whether sample `i` is out on the frozen lake.
    pub fn out_on_lake(&self, i: usize) -> bool {
        let n = self.len();
        self.lake_spans.iter().any(|&(a, b)| (i + n - a) % n <= (b + n - a) % n)
    }

    /// A cottage in the road whose walls take in (x, y) at height `z`:
    /// its centre, if so.
    pub fn cottage_at(&self, x: f32, y: f32, z: f32, reach: f32) -> Option<(f32, f32)> {
        self.cottages.iter().find_map(|&(cx, cy, size, _)| {
            let tall = COTTAGE_TALL * size;
            let r = COTTAGE_HALF * size + reach;
            ((x - cx).hypot(y - cy) < r && z < self.height(cx, cy) + tall).then_some((cx, cy))
        })
    }

    /// Where (x, y) would be pushed to, just outside the walls of a
    /// cottage it is inside at height `z`, if any.
    pub fn out_of_cottage(&self, x: f32, y: f32, z: f32, reach: f32) -> Option<(f32, f32)> {
        self.cottages.iter().find_map(|&(cx, cy, size, _)| {
            let r = COTTAGE_HALF * size + reach;
            let (dx, dy) = (x - cx, y - cy);
            let d = dx.hypot(dy);
            (d < r && z < self.height(cx, cy) + COTTAGE_TALL * size).then(|| {
                let (ux, uy) = if d > 1e-3 { (dx / d, dy / d) } else { (1.0, 0.0) };
                (cx + ux * (r + 0.1), cy + uy * (r + 0.1))
            })
        })
    }

    /// Whether a point is in a hole in the ice.
    pub fn in_hole(&self, x: f32, y: f32) -> bool {
        self.holes.iter().any(|&(hx, hy, r)| (x - hx).abs() < r && (y - hy).abs() < r && (x - hx).hypot(y - hy) < r)
    }

    /// Over a crevasse: on the road (or its banks) where one crosses.
    pub fn in_crevasse(&self, x: f32, y: f32) -> bool {
        if self.crevasses.is_empty() {
            return false;
        }
        let n = self.len();
        self.idx(x, y).is_some_and(|i| self.dist(x, y) <= self.half + CREVASSE_REACH && self.crevasses.iter().any(|&(s0, len)| (i + n - s0) % n < len))
    }

    /// Whether sample `i` is on a conveyor belt.
    pub fn on_belt(&self, i: usize) -> bool {
        let n = self.len();
        self.belts.iter().any(|&(s, len)| (i + n - s) % n < len)
    }

    /// Whether sample `i` is where an inlet crosses the road.
    pub fn in_inlet(&self, i: usize) -> bool {
        let n = self.len();
        self.inlets.iter().any(|&(s, len)| (i + n - s) % n < len)
    }

    pub fn surface(&self, x: f32, y: f32) -> Surface {
        let d = self.dist(x, y);
        if d <= BANK_FROM && !self.inlets.is_empty() && self.idx(x, y).is_some_and(|i| self.in_inlet(i)) {
            Surface::Cream
        } else if d <= BANK_FROM && !self.lake_spans.is_empty() && self.idx(x, y).is_some_and(|i| self.out_on_lake(i)) {
            Surface::BlackIce
        } else if d <= self.half && !self.belts.is_empty() && self.idx(x, y).is_some_and(|i| self.on_belt(i)) {
            Surface::Conveyor
        } else if d <= self.half {
            if self.on_ice(x, y) {
                Surface::Ice
            } else {
                Surface::Road
            }
        } else if d <= self.half + 2.5 {
            Surface::Kerb
        } else if d <= BANK_FROM.max(self.half + 4.0) {
            Surface::Powder
        } else {
            Surface::Bank
        }
    }

    /// Unit direction of travel at sample `i`.
    pub fn tangent(&self, i: usize) -> (f32, f32) {
        self.tangents[i]
    }

    /// For drawing: nearest sample, distance from the centreline and the
    /// signed sideways offset (positive to the right of travel).
    pub fn probe(&self, x: f32, y: f32) -> Option<(usize, f32, f32)> {
        let c = self.cell(x, y).filter(|c| c.dist.is_finite())?;
        let i = c.idx as usize;
        let (px, py) = self.pts[i];
        let (tx, ty) = self.tangents[i];
        Some((i, c.dist, (x - px) * -ty + (y - py) * tx))
    }

    pub fn bank_from(&self) -> f32 {
        BANK_FROM.max(self.half + 4.0)
    }

    pub fn heading_at(&self, i: usize) -> f32 {
        let (dx, dy) = self.tangent(i);
        dy.atan2(dx)
    }

    /// Sample `i` moved `k` samples along the lap (wrapping).
    pub fn ahead(&self, i: usize, k: isize) -> usize {
        let n = self.len() as isize;
        (((i as isize + k) % n + n) % n) as usize
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn samples_are_one_unit_apart_and_closed() {
        for (_, make) in courses() {
        let t = make();
        assert!(t.len() > 2000, "lap is {} units", t.len());
        for i in 0..t.len() {
            let a = t.pts[i];
            let b = t.pts[(i + 1) % t.len()];
            let d = (b.0 - a.0).hypot(b.1 - a.1);
            assert!((0.5..1.5).contains(&d), "gap {d} at {i}");
        }
        }
    }

    #[test]
    fn centreline_is_road_and_stays_on_the_map() {
        for (name, make) in courses() {
        let t = make();
        for (i, &(x, y)) in t.pts.iter().enumerate() {
            assert!(matches!(t.surface(x, y), Surface::Road | Surface::Ice | Surface::Cream | Surface::BlackIce | Surface::Conveyor), "{name} sample {i}");
            // the course never runs close to itself (nearest sample is local)
            let near = t.idx(x, y).unwrap();
            let gap = (near as isize - i as isize).rem_euclid(t.len() as isize).min((i as isize - near as isize).rem_euclid(t.len() as isize));
            assert!(gap < 3, "{name}: sample {i} is nearer {near}");
            assert!(x > t.half + 3.0 && y > t.half + 3.0 && x < MAP as f32 - t.half - 3.0 && y < MAP as f32 - t.half - 3.0);
        }
        }
    }

    #[test]
    fn the_road_climbs_smoothly_except_at_the_kicker_lips() {
        for (name, make) in courses() {
        let t = make();
        let n = t.len();
        let profile = road_profile(t.relief, n);
        let lips: Vec<usize> = t.relief.kickers.iter().map(|k| (k.0 * n as f32) as usize).collect();
        let (lo, hi) = profile.iter().fold((f32::MAX, f32::MIN), |(a, b), &h| (a.min(h), b.max(h)));
        assert!(hi - lo > 15.0, "{name} hills: {lo}..{hi}");
        for i in 0..n {
            let step = profile[(i + 1) % n] - profile[i];
            let at_lip = lips.iter().any(|&l| (i + 1) % n == l || i == l);
            // the inlet is a channel cut into the road on purpose
            let at_inlet = t.inlets.iter().any(|&(s0, len)| ((i + n + 2 - s0) % n) < len + 4);
            if !at_lip && !at_inlet {
                assert!(step.abs() < 0.3, "{name}: step {step} at {i}");
            }
            // the ground under the centreline is the road height (beside a
            // lip the lookup blends the top of the ramp with the drop)
            let (x, y) = t.pts[i];
            let near_lip = lips.iter().any(|&l| (i as isize - l as isize).abs() <= 2);
            // a crevasse is a chasm cut across the road on purpose
            let in_crevasse = t.crevasses.iter().any(|&(s0, len)| (i + n + 3 - s0) % n < len + 6);
            assert!(near_lip || in_crevasse || (t.height(x, y) - profile[i]).abs() < 0.6, "{name} at {i}: {} vs {}", t.height(x, y), profile[i]);
        }
        for &l in &lips {
            assert!(profile[l - 1] - profile[l] > 2.5, "{name}: a drop at the lip {l}");
        }
        }
    }

    #[test]
    fn thin_ice_runs_out_on_the_lake_with_holes_that_leave_a_way_through() {
        let t = Track::thin_ice();
        let n = t.len();
        let (a, b) = t.lake_spans[0];
        let mid = (a + b) / 2;
        let (x, y) = t.pts[mid];
        assert_eq!(t.surface(x, y), Surface::BlackIce);
        assert!((t.height(x, y) - t.lake).abs() < 0.5, "flat at the lake's level");
        assert_eq!(t.holes.len(), 8);
        // at every sample on the lake some lane across the road is clear
        for i in a..=b {
            let (px, py) = t.pts[i % n];
            let (tx, ty) = t.tangents[i % n];
            let clear = (-10..=10).any(|k| {
                let side = k as f32;
                let (qx, qy) = (px - ty * side, py + tx * side);
                (-2..=2).all(|w| !t.in_hole(qx - ty * w as f32, qy + tx * w as f32))
            });
            assert!(clear, "a way through at {i}");
        }
        // no trees out on the ice
        assert!(t.trees.iter().all(|tr| !t.idx(tr.x, tr.y).is_some_and(|i| t.out_on_lake(i))));
    }

    #[test]
    fn eggnoggs_inlet_crosses_the_road_just_past_a_kicker() {
        let t = Track::eggnogg();
        let n = t.len();
        let (s0, len) = t.inlets[0];
        let lip = (0.775 * n as f32) as usize;
        assert!(s0 > lip && s0 - lip < 6, "the cream starts just past the lip");
        let (x, y) = t.pts[(s0 + len / 2) % n];
        assert_eq!(t.surface(x, y), Surface::Cream);
        let (x, y) = t.pts[(s0 + len + 5) % n];
        assert_eq!(t.surface(x, y), Surface::Road);
    }

    #[test]
    fn trees_stay_off_the_road() {
        let t = Track::frozen_lake();
        assert!(t.trees.len() > 200, "{} trees", t.trees.len());
        for tr in &t.trees {
            assert!(t.dist(tr.x, tr.y) > t.half + 8.0);
        }
        let e = Track::eggnogg();
        assert_eq!(e.poles.len(), 4, "a pole each side, before and after the inlet");
        assert_eq!(e.kicks.len(), 2);
    }
}

