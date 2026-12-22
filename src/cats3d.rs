//! The cats, in 3D: each cat is a shape made of smooth, rounded solids (body,
//! head, snout, ears, legs, paws, tail), lit from one side and drawn with
//! characters from light to dense, ray marched once per cell. Poses come from
//! the mood, the beat and the clock.

use crate::cats::Mood;
use ratatui::{
    buffer::Buffer,
    layout::Rect,
    style::{Color, Style},
};

type V = [f32; 3];

fn add(a: V, b: V) -> V {
    [a[0] + b[0], a[1] + b[1], a[2] + b[2]]
}
fn sub(a: V, b: V) -> V {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn mul(a: V, k: f32) -> V {
    [a[0] * k, a[1] * k, a[2] * k]
}
fn dot(a: V, b: V) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}
fn len(a: V) -> f32 {
    dot(a, a).sqrt()
}
fn norm(a: V) -> V {
    mul(a, 1.0 / len(a).max(1e-6))
}
fn mirror(a: V) -> V {
    [-a[0], a[1], a[2]]
}
/// Tilt sideways, about the axis pointing at the viewer.
fn roll(p: V, a: f32) -> V {
    let (s, c) = a.sin_cos();
    [c * p[0] - s * p[1], s * p[0] + c * p[1], p[2]]
}

/// An angle's sine and cosine, worked out once.
#[derive(Clone, Copy)]
struct Turn(f32, f32);

impl Turn {
    fn of(a: f32) -> Self {
        let (s, c) = a.sin_cos();
        Self(s, c)
    }
    fn yaw(self, p: V) -> V {
        let Turn(s, c) = self;
        [c * p[0] + s * p[2], p[1], -s * p[0] + c * p[2]]
    }
    fn roll(self, p: V) -> V {
        let Turn(s, c) = self;
        [c * p[0] - s * p[1], s * p[0] + c * p[1], p[2]]
    }
    fn pitch(self, p: V) -> V {
        let Turn(s, c) = self;
        [p[0], c * p[1] - s * p[2], s * p[1] + c * p[2]]
    }
}

fn sphere(p: V, c: V, r: f32) -> f32 {
    len(sub(p, c)) - r
}
/// Close enough to a true ellipsoid for shading.
fn ellipsoid(p: V, c: V, r: V) -> f32 {
    let q = sub(p, c);
    let k0 = len([q[0] / r[0], q[1] / r[1], q[2] / r[2]]);
    let k1 = len([
        q[0] / (r[0] * r[0]),
        q[1] / (r[1] * r[1]),
        q[2] / (r[2] * r[2]),
    ]);
    k0 * (k0 - 1.0) / k1.max(1e-6)
}
/// A rod from `a` to `b` whose radius goes from `ra` to `rb`.
fn rod(p: V, a: V, b: V, ra: f32, rb: f32) -> f32 {
    let pa = sub(p, a);
    let ba = sub(b, a);
    let h = (dot(pa, ba) / dot(ba, ba).max(1e-6)).clamp(0.0, 1.0);
    len(sub(pa, mul(ba, h))) - (ra + (rb - ra) * h)
}
fn cuboid(p: V, c: V, half: V) -> f32 {
    let q = sub(p, c);
    let d = [
        q[0].abs() - half[0],
        q[1].abs() - half[1],
        q[2].abs() - half[2],
    ];
    let outside = len([d[0].max(0.0), d[1].max(0.0), d[2].max(0.0)]);
    outside + d[0].max(d[1]).max(d[2]).min(0.0)
}
/// Union that blends the two shapes into each other, like fur over joints.
fn smin(a: f32, b: f32, k: f32) -> f32 {
    let h = (0.5 + 0.5 * (b - a) / k).clamp(0.0, 1.0);
    b + (a - b) * h - k * h * (1.0 - h)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Part {
    Fur,
    Eye,
    Nose,
    Prop,
}

/// Everything that moves, for one cat.
#[derive(Clone, Copy)]
struct Pose {
    x: f32,
    lift: f32,
    /// 1 is normal height; less is squashed.
    squash: f32,
    turn: f32,
    lean: f32,
    nod: f32,
    tilt: f32,
    /// The right paw, from the shoulder; the left one mirrors `left_paw`.
    right_paw: V,
    left_paw: V,
    tail: f32,
    eyes_shut: bool,
    /// The angles above, ready to use; see `Pose::ready`.
    turns: [Turn; 4],
    headphones: bool,
    book: bool,
    asleep: bool,
}

const SHOULDER: V = [0.24, 1.0, 0.2];
/// A paw resting on the ground in front.
const PAW_DOWN: V = [0.2, 0.1, 0.34];

fn pose(mood: Mood, i: usize, t: f32, pulse: f32, beats: u64) -> Pose {
    let side = if (beats + i as u64).is_multiple_of(2) {
        1.0
    } else {
        -1.0
    };
    let wave = (t * 1.3 + i as f32 * 1.7).sin();
    let mut p = Pose {
        x: 0.0,
        lift: 0.0,
        squash: 1.0,
        turn: 0.35 * (t * 0.4 + i as f32).sin(),
        lean: 0.0,
        nod: 0.0,
        tilt: 0.0,
        right_paw: PAW_DOWN,
        left_paw: PAW_DOWN,
        tail: t * 2.0 + i as f32,
        eyes_shut: false,
        turns: [Turn(0.0, 1.0); 4],
        headphones: false,
        book: false,
        asleep: false,
    };
    // A paw raised `a` radians out from hanging straight down.
    let raised = |a: f32| -> V {
        let d = roll([0.0, -0.82, 0.12], a);
        add(SHOULDER, d)
    };
    let hit = pulse * pulse;
    match mood {
        Mood::Party => {
            p.lift = 0.35 * hit;
            p.squash = 1.0 - 0.14 * hit + 0.06 * (1.0 - pulse);
            // A full turn every few seconds.
            p.turn = t * 1.4 + i as f32 * 2.1;
            p.tilt = 0.25 * side;
            p.right_paw = raised(2.6 + 0.3 * (t * 6.0).sin());
            p.left_paw = raised(2.6 + 0.3 * (t * 6.0 + 1.5).sin());
            p.tail = t * 6.0;
        }
        Mood::Groove => {
            p.lift = 0.15 * hit;
            p.squash = 1.0 - 0.08 * hit;
            p.lean = 0.16 * side;
            p.turn = 0.4 * side;
            p.tilt = 0.18 * side;
            p.right_paw = if side > 0.0 { raised(2.4) } else { raised(0.5) };
            p.left_paw = if side > 0.0 { raised(0.5) } else { raised(2.4) };
            p.tail = t * 4.0;
        }
        Mood::Sway => {
            p.lean = 0.14 * wave;
            p.tilt = 0.12 * wave;
            p.turn = 0.3 * (t * 0.5 + i as f32).sin();
            p.eyes_shut = true;
            p.tail = t * 1.2;
        }
        Mood::Listen => {
            p.headphones = true;
            p.nod = 0.12 * (t * 4.0 + i as f32).sin().max(0.0);
            p.turn = 0.25 * (t * 0.3 + i as f32).sin();
        }
        Mood::Read => {
            p.book = true;
            p.nod = 0.3;
            p.turn = 0.15 * (t * 0.2 + i as f32).sin();
            p.right_paw = [0.26, 0.86, 0.5];
            p.left_paw = [0.26, 0.86, 0.5];
            // A blink every few seconds.
            p.eyes_shut = (t + i as f32 * 1.3) % 4.0 < 0.15;
            p.tail = t * 0.8;
        }
        Mood::Sleep => {
            p.asleep = true;
            p.eyes_shut = true;
            p.turn = 0.5 + 0.1 * i as f32;
            // Breathing.
            p.squash = 1.0 + 0.04 * (t * 1.6 + i as f32).sin();
            p.tail = t * 0.3;
        }
    }
    p.ready()
}

impl Pose {
    /// Work out the sines and cosines once, not for every point.
    fn ready(mut self) -> Self {
        self.turns = [
            Turn::of(-self.lean),
            Turn::of(-self.turn),
            Turn::of(-self.tilt),
            Turn::of(-self.nod),
        ];
        self
    }
}

/// Distance from `p` (in the cat's own space) to the cat, and which part is
/// closest.
fn cat(p: V, c: &Pose) -> (f32, Part) {
    if c.asleep {
        return loaf(p, c);
    }
    // Body and paws.
    let mut d = ellipsoid(p, [0.0, 0.66, 0.0], [0.47, 0.6, 0.42]);
    for x in [1.0, -1.0] {
        let foot = [0.27 * x, 0.1, 0.2];
        d = smin(d, ellipsoid(p, foot, [0.17, 0.1, 0.24]), 0.08);
    }
    let right = c.right_paw;
    let left = mirror(c.left_paw);
    d = smin(d, rod(p, SHOULDER, right, 0.12, 0.1), 0.1);
    d = smin(d, rod(p, mirror(SHOULDER), left, 0.12, 0.1), 0.1);
    d = smin(d, sphere(p, right, 0.11), 0.05);
    d = smin(d, sphere(p, left, 0.11), 0.05);
    // The tail sweeps up behind in four pieces. Away from it, a sphere
    // around it is close enough, and much cheaper.
    let near_tail = len(sub(p, [0.0, 0.75, -0.55])) - 0.8;
    let tail = if near_tail > 0.15 {
        near_tail
    } else {
        let mut t = f32::MAX;
        let mut prev = [0.0, 0.25, -0.38];
        for k in 1..=4 {
            let s = k as f32 / 4.0;
            let next = [
                0.4 * s * (c.tail + s * 2.5).sin(),
                0.25 + 1.0 * s,
                -0.45 - 0.25 * (s * std::f32::consts::PI).sin(),
            ];
            t = t.min(rod(p, prev, next, 0.085, 0.07));
            prev = next;
        }
        t
    };
    d = smin(d, tail, 0.05);
    // The head turns and nods about the neck.
    let neck = [0.0, 1.15, 0.05];
    let [_, _, tilt, nod] = c.turns;
    let h = add(nod.pitch(tilt.roll(sub(p, neck))), neck);
    // The same for the head.
    let near_head = len(sub(h, [0.0, 1.68, 0.06])) - 0.75;
    let (hd, part) = if near_head > 0.2 {
        (near_head, Part::Fur)
    } else {
        head(h, c)
    };
    d = smin(d, hd, 0.1);
    let mut best = (d, Part::Fur);
    if part != Part::Fur && hd < d + 0.02 {
        best = (hd, part);
    }
    if c.book {
        const BOOK: Turn = Turn(0.522_687_2, 0.852_524_5);
        let b = BOOK.pitch(sub(p, [0.0, 0.95, 0.52]));
        let book = cuboid(b, [0.0, 0.0, 0.0], [0.34, 0.24, 0.03]);
        if book < best.0 {
            best = (book, Part::Prop);
        }
    }
    best
}

fn head(p: V, c: &Pose) -> (f32, Part) {
    let mut d = ellipsoid(p, [0.0, 1.5, 0.06], [0.42, 0.38, 0.38]);
    d = smin(d, ellipsoid(p, [0.0, 1.41, 0.36], [0.17, 0.11, 0.11]), 0.06);
    for x in [1.0, -1.0] {
        let ear = rod(
            p,
            [0.21 * x, 1.78, 0.02],
            [0.33 * x, 2.14, 0.0],
            0.14,
            0.025,
        );
        d = smin(d, ear, 0.04);
    }
    let mut best = (d, Part::Fur);
    let eye = |x: f32| {
        let at = [0.16 * x, 1.58, 0.39];
        if c.eyes_shut {
            ellipsoid(p, at, [0.09, 0.018, 0.04])
        } else {
            sphere(p, at, 0.09)
        }
    };
    let eyes = eye(1.0).min(eye(-1.0));
    if eyes < best.0 + 0.01 {
        best = (eyes.min(best.0), Part::Eye);
    }
    let nose = sphere(p, [0.0, 1.47, 0.47], 0.045);
    if nose < best.0 + 0.01 {
        best = (nose.min(best.0), Part::Nose);
    }
    if c.headphones {
        // A band over the top, and a cup on each side.
        let q = sub(p, [0.0, 1.52, 0.06]);
        let ring = (len([q[0], q[1].max(0.0), 0.0]) - 0.47)
            .abs()
            .max(q[2].abs() - 0.05)
            - 0.03;
        let ring = if q[1] < -0.05 { 1.0 } else { ring };
        let cups = ellipsoid(p, [0.43, 1.48, 0.06], [0.08, 0.15, 0.15]).min(ellipsoid(
            p,
            [-0.43, 1.48, 0.06],
            [0.08, 0.15, 0.15],
        ));
        let phones = ring.min(cups);
        if phones < best.0 {
            best = (phones, Part::Prop);
        }
    }
    best
}

/// Curled up asleep, head down on the paws.
fn loaf(p: V, c: &Pose) -> (f32, Part) {
    let mut d = ellipsoid(p, [0.0, 0.36, 0.0], [0.72, 0.36 * c.squash, 0.48]);
    d = smin(d, ellipsoid(p, [0.5, 0.42, 0.22], [0.3, 0.24, 0.28]), 0.12);
    for x in [0.0, 0.2] {
        d = smin(
            d,
            ellipsoid(p, [0.55 + x, 0.1, 0.42], [0.14, 0.08, 0.16]),
            0.06,
        );
    }
    for k in 0..3 {
        let a = k as f32 * 0.9;
        let from = [-0.6 + 0.4 * a.cos(), 0.12, 0.2 + 0.25 * a.sin()];
        let a2 = a + 0.9;
        let to = [-0.6 + 0.4 * a2.cos(), 0.12, 0.2 + 0.25 * a2.sin()];
        d = smin(d, rod(p, from, to, 0.08, 0.075), 0.04);
    }
    let _ = c.tail;
    for x in [1.0, -1.0] {
        let ear = rod(
            p,
            [0.5 + 0.14 * x, 0.6, 0.18],
            [0.52 + 0.22 * x, 0.85, 0.14],
            0.1,
            0.02,
        );
        d = smin(d, ear, 0.04);
    }
    let mut best = (d, Part::Fur);
    for x in [1.0, -1.0] {
        let eye = ellipsoid(p, [0.5 + 0.11 * x, 0.5, 0.48], [0.07, 0.015, 0.04]);
        if eye < best.0 + 0.01 {
            best = (eye.min(best.0), Part::Eye);
        }
    }
    best
}

/// Room each cat takes, side to side.
const SPACING: f32 = 2.5;
/// How much of the scene shows, top to bottom.
const VIEW_H: f32 = 3.0;
/// The camera looks down a little, to see the floor.
const TILT: f32 = 0.36;

struct Scene {
    poses: Vec<Pose>,
}

impl Scene {
    fn nearest(&self, x: f32) -> usize {
        let first = self.poses[0].x;
        (((x - first) / SPACING).round().max(0.0) as usize).min(self.poses.len() - 1)
    }

    /// Distance to the nearest cat, from a point in the world.
    fn dist(&self, p: V) -> (f32, Part) {
        #[cfg(test)]
        EVALS.with(|e| e.set(e.get() + 1));
        let c = &self.poses[self.nearest(p[0])];
        let mut q = sub(p, [c.x, c.lift, 0.0]);
        q = c.turns[0].roll(q);
        q = c.turns[1].yaw(q);
        q[1] /= c.squash;
        // Far away, a sphere around the cat is close enough, and much cheaper.
        let bound = len(sub(q, [0.0, 1.05, 0.0])) - 1.45;
        if bound > 0.25 {
            return (bound * c.squash.min(1.0), Part::Fur);
        }
        let (d, part) = cat(q, c);
        (d * c.squash.min(1.0), part)
    }

    fn normal(&self, p: V) -> V {
        let e = 0.004;
        let k = [
            [1.0, -1.0, -1.0],
            [-1.0, -1.0, 1.0],
            [-1.0, 1.0, -1.0],
            [1.0, 1.0, 1.0],
        ];
        let mut n = [0.0; 3];
        for d in k {
            let s = self.dist(add(p, mul(d, e))).0;
            n = add(n, mul(d, s));
        }
        norm(n)
    }
}

/// Light to dense, in small steps, so curved surfaces shade smoothly.
const RAMP: &[u8] = b".:-=+*#%@";

pub struct Look<'a> {
    pub colors: &'a [Color],
    pub bg: Color,
    pub eye: Color,
    pub nose: Color,
    pub prop: Color,
}

/// How far the camera is from the cats.
const CAMERA: f32 = 7.0;
/// Where the back wall is.
const WALL: f32 = -2.8;
/// Floor tiles and planks.
const TILE: f32 = 0.7;
/// Background shading, kept darker than the cats so they stand out.
const BG_RAMP: &[u8] = b" .:-=+*#";

fn hash(a: i32, b: i32, c: u64) -> u32 {
    let mut h = (a as u32).wrapping_mul(0x27d4_eb2d)
        ^ (b as u32).wrapping_mul(0x1656_67b1)
        ^ (c as u32).wrapping_mul(0x9e37_79b9);
    h ^= h >> 15;
    h = h.wrapping_mul(0x2c1b_3c6d);
    h ^ (h >> 12)
}

fn fract(x: f32) -> f32 {
    x - x.floor()
}

/// The room behind the cats.
struct Room {
    mood: Mood,
    t: f32,
    beats: u64,
    /// The disco ball, when there's dancing.
    ball: Option<V>,
}

const BALL_R: f32 = 0.34;

impl Room {
    fn dancing(&self) -> bool {
        matches!(self.mood, Mood::Party | Mood::Groove)
    }

    /// Light from the disco ball, swept across the room: a spot, or nothing.
    fn spot(&self, p: V) -> Option<u32> {
        let b = self.ball?;
        let d = sub(p, b);
        let lon = d[0].atan2(d[2]) + self.t * 0.9;
        let lat = d[1].atan2((d[0] * d[0] + d[2] * d[2]).sqrt());
        let k = 7.0 / std::f32::consts::PI;
        let (a, c) = (fract(lon * k), fract(lat * k));
        (a < 0.06 && c < 0.1).then(|| hash((lon * k) as i32, (lat * k) as i32, 0))
    }

    /// Brightness from 0 to 1, a color index (`None` for the room's own
    /// color), and a character to force, for where the ray meets the room.
    fn shade(&self, o: V, d: V, scene: &Scene) -> (f32, Option<usize>, Option<char>) {
        let tf = if d[1] < 0.0 { -o[1] / d[1] } else { f32::MAX };
        let tw = if d[2] < 0.0 {
            (WALL - o[2]) / d[2]
        } else {
            f32::MAX
        };
        if let Some(b) = self.ball {
            // Ray against sphere.
            let oc = sub(o, b);
            let bb = dot(oc, d);
            let disc = bb * bb - (dot(oc, oc) - BALL_R * BALL_R);
            if disc > 0.0 {
                let t = -bb - disc.sqrt();
                if t > 0.0 && t < tf.min(tw) {
                    return self.ball_at(norm(sub(add(o, mul(d, t)), b)));
                }
            }
        }
        if tf < tw {
            let f = add(o, mul(d, tf));
            return self.floor(f, tf, scene);
        }
        if tw < f32::MAX {
            let w = add(o, mul(d, tw));
            return self.wall(w);
        }
        (0.0, None, None)
    }

    fn ball_at(&self, n: V) -> (f32, Option<usize>, Option<char>) {
        let lon = n[0].atan2(n[2]) + self.t * 1.5;
        let lat = n[1].asin();
        let k = 8.0 / std::f32::consts::PI;
        let (i, j) = ((lon * k).floor() as i32, (lat * k).floor() as i32);
        if hash(i, j, self.beats).is_multiple_of(6) {
            return (1.0, Some(hash(i, j, 1) as usize), Some('*'));
        }
        let edge = fract(lon * k) < 0.18 || fract(lat * k) < 0.18;
        let light = norm([-0.55, 0.75, 0.65]);
        let b = 0.25 + 0.55 * dot(n, light).max(0.0);
        (if edge { b * 0.5 } else { b }, None, None)
    }

    fn floor(&self, f: V, dist: f32, scene: &Scene) -> (f32, Option<usize>, Option<char>) {
        // Farther is darker.
        let fog = (1.0 - (dist - CAMERA) / 8.0).clamp(0.2, 1.0);
        // Dance floor tiles are smaller, and deeper than wide, so they look
        // square from up here.
        let (tw, td) = (TILE * 0.55, TILE * 0.8);
        let (ix, iz) = ((f[0] / tw).floor() as i32, (f[2] / td).floor() as i32);
        let (fx, fz) = (fract(f[0] / tw), fract(f[2] / td));
        let mut color = None;
        let mut b = if self.dancing() {
            // A dance floor: tiles light up with the beat.
            let h = hash(ix, iz, self.beats);
            let edge = fx < 0.12 || fz < 0.1;
            if h.is_multiple_of(4) && !edge {
                color = Some(h as usize / 4);
                0.75
            } else if edge {
                0.1
            } else if (ix + iz) % 2 == 0 {
                0.3
            } else {
                0.2
            }
        } else {
            // Wooden planks, running away from us, ends staggered.
            let plank = (f[0] / (TILE * 0.6)).floor() as i32;
            let along = fract(f[2] / (TILE * 2.0) + hash(plank, 0, 0) as f32 / 977.0);
            let edge = fract(f[0] / (TILE * 0.6)) < 0.08 || along < 0.03;
            let grain = 0.03 * (f[2] * 9.0 + plank as f32).sin();
            if edge { 0.08 } else { 0.24 + grain }
        };
        let mut force = None;
        if let Some(h) = self.spot(f) {
            b = 0.9;
            color = Some(h as usize);
            force = Some('*');
        }
        // A soft shadow under each cat, smaller when it jumps.
        let c = &scene.poses[scene.nearest(f[0])];
        let r = 1.0 + c.lift;
        let q = c.turns[1].yaw(sub(f, [c.x, 0.0, 0.0]));
        let (cx, w, dpt) = if c.asleep {
            (0.1, 0.95, 0.65)
        } else {
            (0.0, 0.62, 0.62)
        };
        let e = ((q[0] - cx) / (w / r)).powi(2) + (q[2] / (dpt / r)).powi(2);
        if e < 1.0 {
            b *= 0.15 + 0.6 * e;
        }
        if self.mood == Mood::Sleep {
            b *= 0.6;
        }
        (b * fog, color, force)
    }

    fn wall(&self, w: V) -> (f32, Option<usize>, Option<char>) {
        if self.mood == Mood::Sleep {
            // Night: a moon and twinkling stars.
            let moon = [-1.6, 1.3];
            let (dx, dy) = (w[0] - moon[0], w[1] - moon[1]);
            let r = (dx * dx + dy * dy).sqrt() / 0.38;
            if r < 1.0 {
                // Lit from the upper left, with a few craters.
                let crater = ((dx * 9.0).sin() * (dy * 11.0).cos()).max(0.0) * 0.25;
                let b = 1.0 - 0.45 * r * r - crater + 0.15 * (-dx - dy);
                return (b.clamp(0.4, 1.0), Some(1), None);
            }
            let (sx, sy) = ((w[0] * 11.0).floor() as i32, (w[1] * 5.5).floor() as i32);
            let h = hash(sx, sy, 7);
            if h.is_multiple_of(41) {
                let twinkle = (self.t * 1.5 + (h % 100) as f32).sin() > 0.3;
                let ch = if twinkle { '*' } else { '.' };
                return (0.8, Some(1), Some(ch));
            }
            return (0.05, None, None);
        }
        if let Some(h) = self.spot(w) {
            return (0.9, Some(h as usize), Some('*'));
        }
        // Curtains, folds swaying a little, lit from above.
        let sway = 0.35 * (self.t * 0.6 + w[0] * 0.7).sin();
        let fold = 0.5 + 0.5 * (w[0] * 4.0 + sway).cos();
        let low = (w[1] / 2.0).clamp(0.35, 1.0);
        let b = (0.15 + 0.6 * fold * fold) * low;
        let ch = match b {
            b if b > 0.5 => '|',
            b if b > 0.32 => '!',
            b if b > 0.18 => ':',
            b if b > 0.1 => '.',
            _ => ' ',
        };
        (b, Some(usize::MAX), Some(ch))
    }
}

/// Draw the cats into `area`. Returns where each cat's head is, for
/// anything drawn on top (the sleepers' z's).
pub fn render(
    area: Rect,
    buf: &mut Buffer,
    mood: Mood,
    t: f32,
    pulse: f32,
    beats: u64,
    look: &Look,
) -> Vec<(u16, u16)> {
    // Terminal cells are about twice as tall as they are wide.
    let unit = VIEW_H / area.height as f32;
    let view_w = area.width as f32 * unit * 0.5;
    let count = ((view_w / SPACING) as usize).clamp(1, 3);
    let poses = (0..count)
        .map(|i| {
            let mut p = pose(mood, i, t, pulse, beats);
            p.x = (i as f32 - (count - 1) as f32 / 2.0) * SPACING;
            p
        })
        .collect();
    let ball = matches!(mood, Mood::Party | Mood::Groove).then(|| {
        // Between cats, not behind one.
        let x = if count.is_multiple_of(2) {
            0.0
        } else {
            SPACING / 2.0
        };
        [x.min(view_w / 2.0 - 0.5), 1.55, -1.9]
    });
    let room = Room {
        mood,
        t,
        beats,
        ball,
    };
    let scene = Scene { poses };
    let forward = [0.0, -TILT.sin(), -TILT.cos()];
    let up = [0.0, TILT.cos(), -TILT.sin()];
    // Sleeping cats are low; look lower, and closer.
    let center = if mood == Mood::Sleep {
        [0.0, 0.55, 0.0]
    } else {
        [0.0, 1.05, 0.0]
    };
    let light = norm([-0.55, 0.75, 0.65]);
    let shade = |c: Color, k: f32| -> Color {
        // Themes that keep the terminal's background are dark ones.
        let bg = match look.bg {
            Color::Rgb(..) => look.bg,
            _ => Color::Rgb(22, 23, 26),
        };
        match (c, bg) {
            (Color::Rgb(r, g, b), Color::Rgb(br, bgc, bb)) => {
                // A few steps only: fewer colors to send each frame.
                let k = (k * 6.0).round() / 6.0;
                let m = |x: u8, y: u8| (y as f32 + (x as f32 - y as f32) * k) as u8;
                Color::Rgb(m(r, br), m(g, bgc), m(b, bb))
            }
            _ => c,
        }
    };
    // A camera in perspective, so the room goes back into the distance.
    // Things where the cats stand come out the same size as without it.
    let origin = sub(center, mul(forward, CAMERA));
    let mut cat_cells = vec![false; area.width as usize * area.height as usize];
    for row in 0..area.height {
        for col in 0..area.width {
            let u = (col as f32 + 0.5 - area.width as f32 / 2.0) * unit * 0.5;
            let v = (area.height as f32 / 2.0 - row as f32 - 0.5) * unit;
            let ray = norm(add(mul(forward, CAMERA), add([u, 0.0, 0.0], mul(up, v))));
            // Only rays through the sphere around the nearest cat can hit
            // it; the rest only need the room.
            let near = &scene.poses[scene.nearest(u)];
            let mut hit = None;
            let bound = if near.asleep {
                [near.x, 0.4, 0.0]
            } else {
                [near.x, 1.05 + near.lift, 0.0]
            };
            let radius = if near.asleep {
                1.35
            } else {
                1.5 * near.squash.max(1.0)
            };
            let oc = sub(origin, bound);
            let b = dot(oc, ray);
            let disc = b * b - (dot(oc, oc) - radius * radius);
            if disc > 0.0 {
                let mut dist = (-b - disc.sqrt()).max(0.0);
                let end = -b + disc.sqrt();
                for _ in 0..48 {
                    let p = add(origin, mul(ray, dist));
                    let (d, part) = scene.dist(p);
                    if d < 0.012 {
                        hit = Some((p, part));
                        break;
                    }
                    dist += d * 0.9;
                    if dist > end {
                        break;
                    }
                }
            }
            let cell = &mut buf[(area.x + col, area.y + row)];
            match hit {
                Some((p, part)) => {
                    cat_cells[row as usize * area.width as usize + col as usize] = true;
                    let n = scene.normal(p);
                    let diffuse = dot(n, light).max(0.0);
                    // A rim of light around the edges makes the shape read.
                    let facing = dot(n, mul(ray, -1.0)).max(0.0);
                    let rim = (1.0 - facing).powi(3) * 0.3;
                    // A soft highlight where the light glances off.
                    let half = norm(sub(light, ray));
                    let spec = dot(n, half).max(0.0).powi(24) * 0.35;
                    let k = (0.1 + 0.8 * diffuse.powf(0.8) + rim + spec).clamp(0.0, 1.0);
                    // Most of a lit body should look solid, not speckled.
                    let dense = k.powf(0.6);
                    let ch = RAMP
                        [((dense * (RAMP.len() - 1) as f32).round() as usize).min(RAMP.len() - 1)];
                    let i = scene.nearest(p[0]);
                    let (ch, color) = match part {
                        Part::Fur => (
                            ch as char,
                            shade(look.colors[i % look.colors.len()], 0.22 + 0.78 * k),
                        ),
                        Part::Eye if scene.poses[i].eyes_shut => ('-', look.eye),
                        Part::Eye => ('@', look.eye),
                        Part::Nose => (ch as char, look.nose),
                        Part::Prop => (ch as char, shade(look.prop, 0.4 + 0.6 * k)),
                    };
                    cell.set_char(ch)
                        .set_style(Style::new().fg(color).bg(look.bg));
                }
                None => {
                    let (b, which, force) = room.shade(origin, ray, &scene);
                    let color = match which {
                        // The curtains.
                        Some(usize::MAX) => look.colors[2 % look.colors.len()],
                        Some(n) => look.colors[n % look.colors.len()],
                        None => look.prop,
                    };
                    let b = b.clamp(0.0, 1.0);
                    let ch = force.unwrap_or_else(|| {
                        let i = (b * (BG_RAMP.len() - 1) as f32).round() as usize;
                        BG_RAMP[i.min(BG_RAMP.len() - 1)] as char
                    });
                    let k = if which == Some(usize::MAX) {
                        0.15 + 0.55 * b
                    } else if force.is_some() || which.is_some() {
                        0.35 + 0.65 * b
                    } else {
                        0.2 + 0.5 * b
                    };
                    cell.set_char(ch)
                        .set_style(Style::new().fg(shade(color, k)).bg(look.bg));
                }
            }
        }
    }
    // The disco ball hangs on a string.
    if let Some(b) = room.ball {
        let rel = sub(add(b, [0.0, BALL_R, 0.0]), origin);
        let depth = dot(rel, forward);
        let u = rel[0] * CAMERA / depth;
        let v = dot(rel, up) * CAMERA / depth;
        let col = (u / (unit * 0.5) + area.width as f32 / 2.0) as i32;
        let bottom = (area.height as f32 / 2.0 - v / unit) as i32;
        if col >= 0 && col < area.width as i32 {
            for row in 0..bottom.clamp(0, area.height as i32) {
                if !cat_cells[row as usize * area.width as usize + col as usize] {
                    buf[(area.x + col as u16, area.y + row as u16)]
                        .set_char('|')
                        .set_style(Style::new().fg(shade(look.prop, 0.5)).bg(look.bg));
                }
            }
        }
    }
    // Where each head is on screen.
    scene
        .poses
        .iter()
        .map(|c| {
            let top = if c.asleep {
                [c.x + 0.5, 0.9, 0.2]
            } else {
                [c.x, 2.1 + c.lift, 0.0]
            };
            let rel = sub(top, origin);
            let depth = dot(rel, forward);
            let u = rel[0] * CAMERA / depth;
            let v = dot(rel, up) * CAMERA / depth;
            let col = (u / (unit * 0.5) + area.width as f32 / 2.0) as i32;
            let row = (area.height as f32 / 2.0 - v / unit) as i32;
            (
                (area.x as i32 + col).clamp(area.x as i32, area.right() as i32 - 1) as u16,
                (area.y as i32 + row).clamp(area.y as i32, area.bottom() as i32 - 1) as u16,
            )
        })
        .collect()
}

#[cfg(test)]
thread_local!(static EVALS: std::cell::Cell<u64> = const { std::cell::Cell::new(0) });

#[cfg(test)]
mod bench {
    use super::*;
    #[test]
    #[ignore]
    fn cats3d_cost() {
        let area = Rect::new(0, 0, 128, 32);
        let look = Look {
            colors: &[Color::Rgb(0, 200, 100)],
            bg: Color::Rgb(20, 20, 20),
            eye: Color::Black,
            nose: Color::Red,
            prop: Color::Gray,
        };
        for mood in [Mood::Party, Mood::Groove, Mood::Listen, Mood::Sleep] {
            let mut buf = Buffer::empty(area);
            let n = 60;
            let start = std::time::Instant::now();
            for i in 0..n {
                render(area, &mut buf, mood, i as f32 * 0.033, 0.5, i / 15, &look);
            }
            let evals = EVALS.with(|e| e.replace(0)) / n;
            println!("  evals/frame {evals}");
            println!(
                "{:?} {:.2} ms",
                mood.label(),
                start.elapsed().as_secs_f64() * 1000.0 / n as f64
            );
            // The room alone.
            let room = Room {
                mood,
                t: 1.0,
                beats: 3,
                ball: Some([1.25, 1.55, -1.9]),
            };
            let mut p = pose(mood, 0, 1.0, 0.5, 3);
            p.x = 0.0;
            let scene = Scene { poses: vec![p] };
            let o = [0.0, 2.0, 7.0];
            let start = std::time::Instant::now();
            let mut acc = 0.0;
            for _ in 0..n {
                for r in 0..32 {
                    for c in 0..128 {
                        let d = norm([(c as f32 - 64.0) * 0.05, -0.3 - r as f32 * 0.05, -1.0]);
                        acc += room.shade(o, d, &scene).0;
                    }
                }
            }
            println!(
                "  room {:.2} ms {acc}",
                start.elapsed().as_secs_f64() * 1000.0 / n as f64
            );
        }
    }
}
