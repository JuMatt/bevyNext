//! Rivers, waterfalls and lakes of the `tahiti` layout, found in the elevation model.
//!
//! Water runs where the model says it does: closed depressions are filled (a priority flood,
//! which also finds the lakes), every cell drains to its steepest neighbour, and the area
//! draining through each cell is summed. Cells draining more than [`RIVER_AREA`] become river
//! courses, traced down to the sea and smoothed; the water level along each follows the filled
//! model, never rising downstream. A river's width and depth grow with its catchment.
//!
//! The ground is carved under them ([`Rivers::carve`]), the forest keeps out of their beds,
//! and each river is a ribbon mesh drawn by `assets/shaders/trade_wind_river.wesl`, where the
//! steep stretches are white water: cascades and waterfalls. Lakes are flat water at their
//! filled level.

use bevy::platform::collections::HashMap;
use bevy::prelude::*;
use std::cmp::Ordering;
use std::collections::BinaryHeap;

/// Smallest catchment, in square kilometres, that makes a river.
pub const RIVER_AREA: f32 = 1.0;
/// Side of the spatial hash's cells, in metres.
const BUCKET: f32 = 64.0;
/// Slope of the water (drop over run) above which a river is white water, and above which a
/// stretch counts as a waterfall.
pub const RAPIDS_SLOPE: f32 = 0.12;
pub const FALL_SLOPE: f32 = 0.45;

/// One stretch of a river between two points of its course.
#[derive(Clone, Copy)]
struct Segment {
    a: Vec2,
    b: Vec2,
    level_a: f32,
    level_b: f32,
    half_width: f32,
    depth: f32,
    /// Depth of the gorge a waterfall has cut here (its walls rise that far), or 0.
    wall: f32,
}

/// Slope of a plunge gorge's walls (rise over run).
const WALL_SLOPE: f32 = 1.3;
/// The tallest single plunge a steep run is cut into, metres.
const PLUNGE: f32 = 40.0;

/// A point of a river's course.
#[derive(Clone, Copy)]
pub struct Point {
    pub xz: Vec2,
    /// Water level, metres.
    pub level: f32,
    pub half_width: f32,
    /// Drop over run of the water here.
    pub slope: f32,
    /// Catchment, square kilometres.
    pub area: f32,
    /// In a plunge pool's gorge (see [`terrace`]): how deep it is cut here, metres. 0 elsewhere.
    pub plunge: f32,
}

/// A river's course, from its source (or the confluence it starts below) to the sea or the
/// river it joins.
pub struct River {
    pub points: Vec<Point>,
}

/// A waterfall: a stretch where the water drops steeply.
pub struct Fall {
    pub top: Vec3,
    pub bottom: Vec3,
    pub drop: f32,
    pub area: f32,
}

/// A lake: the cells a depression fills, at its level.
pub struct Lake {
    pub level: f32,
    pub cells: Vec<(usize, usize)>,
}

/// A lake placed by hand on a river course: an elliptical basin (with a ragged shore) along
/// the river, its water at `level`, held back by a rise at its outlet.
pub struct KnownLake {
    pub centre: Vec2,
    /// Unit direction of the river through it (the ellipse's long axis).
    pub axis: Vec2,
    /// Semi-axes along and across, metres.
    pub radii: Vec2,
    pub level: f32,
    /// A point on the river upstream of the lake, for a view looking down the lake (as the
    /// photographs are taken from above its inlet).
    pub upstream: Vec2,
}

impl KnownLake {
    /// Position in the lake's frame, in units of its semi-axes: x downstream, y across.
    pub fn local(&self, p: Vec2) -> Vec2 {
        let d = p - self.centre;
        Vec2::new(d.dot(self.axis), d.dot(Vec2::new(-self.axis.y, self.axis.x))) / self.radii
    }

    /// The grassy flat at the lake's outlet, downstream, where it is held back (0 to 1).
    pub fn meadow(&self, p: Vec2) -> f32 {
        let l = self.local(p);
        let along = ((l.x - 0.85) / 0.25).clamp(0.0, 1.0) * ((2.1 - l.x) / 0.4).clamp(0.0, 1.0);
        let across = ((1.25 - l.y.abs()) / 0.35).clamp(0.0, 1.0);
        along * across
    }

    /// Distance from the centre as a share of the (ragged) shore's: 1 at the shore.
    pub fn radius_at(&self, p: Vec2) -> f32 {
        let d = p - self.centre;
        let mut local = Vec2::new(d.dot(self.axis), d.dot(Vec2::new(-self.axis.y, self.axis.x)));
        // Broader towards the outlet, narrow where the river comes in (as the photographs
        // show it from the inlet)
        local.y /= 1.0 + 0.35 * (local.x / self.radii.x).clamp(-1.0, 1.0);
        let r = (local / self.radii).length();
        let angle = local.y.atan2(local.x);
        let ragged = 1.0 + 0.12 * (angle * 3.0 + 1.3).sin() + 0.07 * (angle * 7.0 + 0.4).sin() + 0.04 * (angle * 13.0).sin();
        r / ragged
    }
}

/// Where a river slows down (entering a lake or the sea) it drops its load: a fan of mud and
/// gravel spreading downstream from `apex` along `dir`, `length` metres, its surface graded to
/// `level` (the lake's or the sea's).
pub struct Fan {
    pub apex: Vec2,
    pub dir: Vec2,
    pub length: f32,
    pub level: f32,
}

impl Fan {
    /// (share of the fan's sediment at `p`, 0 to 1; distance along the fan from its apex).
    pub fn at(&self, p: Vec2) -> (f32, f32) {
        let d = p - self.apex;
        let along = d.dot(self.dir);
        let l = self.length;
        if along < -0.35 * l || along > 1.3 * l || d.length_squared() > (1.6 * l) * (1.6 * l) {
            return (0.0, along);
        }
        let across = d.dot(Vec2::new(-self.dir.y, self.dir.x)).abs();
        // Organic outline: lobes and fingers, from noise in world space
        let n = super::fbm(p.x / (l * 0.35) + 11.0, p.y / (l * 0.35) - 5.0, 3);
        let fingers = super::fbm(p.x / 9.0 - 3.0, p.y / 9.0 + 8.0, 2);
        let width = 0.22 * l + 0.55 * along.max(0.0);
        let side = ((width * (1.0 + 0.5 * n) + 0.08 * l * fingers - across) / (0.12 * l)).clamp(0.0, 1.0);
        let start = ((along + 0.35 * l) / (0.2 * l)).clamp(0.0, 1.0);
        let end = ((l * (1.0 + 0.3 * n) - along) / (0.15 * l)).clamp(0.0, 1.0);
        let m = side * start * end;
        (m * m * (3.0 - 2.0 * m), along)
    }
}

pub struct Rivers {
    pub known_lakes: Vec<KnownLake>,
    /// Sediment fans at river mouths and lake inlets.
    pub fans: Vec<Fan>,
    pub rivers: Vec<River>,
    pub falls: Vec<Fall>,
    pub lakes: Vec<Lake>,
    segments: Vec<Segment>,
    buckets: HashMap<(i32, i32), Vec<u32>>,
    /// Per model cell: lake level, or NaN.
    lake_level: Vec<f32>,
    /// The model's grid: cells across and down, metres per cell, half extent.
    width: usize,
    height: usize,
    cell: Vec2,
    half: Vec2,
}

#[derive(PartialEq)]
struct Lowest(f32, u32);
impl Eq for Lowest {}
impl PartialOrd for Lowest {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}
impl Ord for Lowest {
    // A min-heap on height, ties by index for determinism
    fn cmp(&self, other: &Self) -> Ordering {
        other.0.total_cmp(&self.0).then(other.1.cmp(&self.1))
    }
}

impl Rivers {
    /// Finds the rivers, falls and lakes of a `width` x `height` grid of heights (`data`, rows
    /// north to south), `east` x `south` metres per cell, its north-west corner at `corner`.
    pub fn find(data: &[f32], width: usize, height: usize, east: f32, south: f32, corner: Vec2) -> Self {
        let started = std::time::Instant::now();
        let n = width * height;
        let half = -corner;
        let centre = |i: usize, j: usize| Vec2::new((i as f32 + 0.5) * east - half.x, (j as f32 + 0.5) * south - half.y);
        let land = |k: usize| data[k] > 0.5;
        // Priority flood from the sea: every land cell is reached from its lowest neighbour
        // already reached, so `filled` never has a closed depression, and `downstream` points
        // each cell to where it drains (a small rise per step keeps flats draining)
        let mut filled = vec![f32::NAN; n];
        let mut downstream = vec![u32::MAX; n];
        let mut heap = BinaryHeap::new();
        for k in 0..n {
            if !land(k) {
                filled[k] = data[k].min(0.0);
                let (i, j) = (k % width, k / width);
                // Seed with the sea cells that touch land
                let touches = [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)].iter().any(|&(di, dj)| {
                    let (a, b) = (i as i32 + di, j as i32 + dj);
                    a >= 0 && b >= 0 && a < width as i32 && b < height as i32 && land(b as usize * width + a as usize)
                });
                if touches {
                    heap.push(Lowest(filled[k], k as u32));
                }
            }
        }
        const NEIGHBOURS: [(i32, i32); 8] = [(-1, -1), (0, -1), (1, -1), (-1, 0), (1, 0), (-1, 1), (0, 1), (1, 1)];
        while let Some(Lowest(h, k)) = heap.pop() {
            let k = k as usize;
            let (i, j) = ((k % width) as i32, (k / width) as i32);
            for (di, dj) in NEIGHBOURS {
                let (a, b) = (i + di, j + dj);
                if a < 0 || b < 0 || a >= width as i32 || b >= height as i32 {
                    continue;
                }
                let m = b as usize * width + a as usize;
                if !filled[m].is_nan() {
                    continue;
                }
                filled[m] = data[m].max(h + 1e-3);
                downstream[m] = k as u32;
                heap.push(Lowest(filled[m], m as u32));
            }
        }
        // Lakes: the elevation model (Copernicus) flattens water bodies to one height, so a
        // lake is a group of at least 50 land cells at exactly the same height, above the sea
        let mut lake_level = vec![f32::NAN; n];
        let mut lakes = Vec::new();
        let mut seen = vec![false; n];
        let flat_with = |a: usize, b: usize| (data[a] - data[b]).abs() < 0.02;
        for k in 0..n {
            if seen[k] || !land(k) || data[k] < 3.0 {
                continue;
            }
            let mut stack = vec![k];
            let mut cells = Vec::new();
            seen[k] = true;
            while let Some(c) = stack.pop() {
                cells.push((c % width, c / width));
                let (i, j) = ((c % width) as i32, (c / width) as i32);
                for (di, dj) in [(-1i32, 0i32), (1, 0), (0, -1), (0, 1)] {
                    let (a, b) = (i + di, j + dj);
                    if a < 0 || b < 0 || a >= width as i32 || b >= height as i32 {
                        continue;
                    }
                    let m = b as usize * width + a as usize;
                    if !seen[m] && flat_with(m, k) {
                        seen[m] = true;
                        stack.push(m);
                    }
                }
            }
            // Not the flat ground of the coast (Faa'a airport's runway is the one that shows)
            if cells.len() >= 50 && data[k] > 20.0 {
                let level = data[k];
                for &(i, j) in &cells {
                    lake_level[j * width + i] = level;
                }
                lakes.push(Lake { level, cells });
            }
        }
        // Catchments: highest cells first, each passing what drains through it downstream
        let cell_km2 = east * south / 1.0e6;
        let mut order: Vec<u32> = (0..n as u32).filter(|&k| land(k as usize)).collect();
        order.sort_unstable_by(|&a, &b| filled[b as usize].total_cmp(&filled[a as usize]));
        let mut area = vec![0.0f32; n];
        for &k in &order {
            let k = k as usize;
            area[k] += cell_km2;
            let d = downstream[k];
            if d != u32::MAX {
                area[d as usize] += area[k];
            }
        }
        // Courses: from each river cell no river cell drains into, down to the sea or the
        // first cell already on a course (where it joins that river)
        let is_river = |k: usize| land(k) && area[k] >= RIVER_AREA;
        let mut fed = vec![false; n];
        for k in 0..n {
            if is_river(k) && downstream[k] != u32::MAX {
                fed[downstream[k] as usize] = true;
            }
        }
        let mut on_course = vec![false; n];
        let mut sources: Vec<usize> = (0..n).filter(|&k| is_river(k) && !fed[k]).collect();
        // Biggest rivers first, so tributaries end where they join them
        sources.sort_by(|&a, &b| {
            let mouth_area = |mut k: usize| {
                while downstream[k] != u32::MAX && land(downstream[k] as usize) {
                    k = downstream[k] as usize;
                }
                area[k]
            };
            mouth_area(b).total_cmp(&mouth_area(a))
        });
        let mut rivers = Vec::new();
        for source in sources {
            let mut cells = Vec::new();
            let mut k = source;
            loop {
                cells.push(k);
                if on_course[k] {
                    break;
                }
                on_course[k] = true;
                let d = downstream[k];
                if d == u32::MAX {
                    break;
                }
                k = d as usize;
                if !land(k) {
                    cells.push(k);
                    break;
                }
            }
            if cells.len() < 3 {
                continue;
            }
            let raw: Vec<(Vec2, f32, f32)> = cells
                .iter()
                .map(|&k| (centre(k % width, k / width), filled[k].max(0.0), area[k].max(area[cells[0]])))
                .collect();
            rivers.push(smooth_course(&raw));
        }
        // Waterfalls: runs of steep water dropping at least 15 m
        let mut falls = Vec::new();
        for river in &rivers {
            let p = &river.points;
            let mut k = 0;
            while k < p.len() {
                if p[k].slope < FALL_SLOPE {
                    k += 1;
                    continue;
                }
                let start = k;
                while k < p.len() && p[k].slope >= FALL_SLOPE * 0.7 {
                    k += 1;
                }
                let end = (k).min(p.len() - 1);
                let drop = p[start].level - p[end].level;
                if drop >= 15.0 && p[end].area >= 1.5 {
                    falls.push(Fall {
                        top: p[start].xz.extend(p[start].level).xzy(),
                        bottom: p[end].xz.extend(p[end].level).xzy(),
                        drop,
                        area: p[end].area,
                    });
                }
            }
        }
        // Segments in a spatial hash, for carving
        let mut segments = Vec::new();
        let mut buckets: HashMap<(i32, i32), Vec<u32>> = HashMap::default();
        for river in &rivers {
            for w in river.points.windows(2) {
                let s = Segment {
                    a: w[0].xz,
                    b: w[1].xz,
                    level_a: w[0].level,
                    level_b: w[1].level,
                    half_width: w[0].half_width.max(w[1].half_width),
                    depth: depth_for(w[1].area),
                    wall: w[0].plunge.max(w[1].plunge),
                };
                let reach = s.half_width + bank_width(s.half_width).max(s.wall / WALL_SLOPE) + 2.0;
                let lo = (s.a.min(s.b) - reach) / BUCKET;
                let hi = (s.a.max(s.b) + reach) / BUCKET;
                let id = segments.len() as u32;
                for bj in lo.y.floor() as i32..=hi.y.floor() as i32 {
                    for bi in lo.x.floor() as i32..=hi.x.floor() as i32 {
                        buckets.entry((bi, bj)).or_default().push(id);
                    }
                }
                segments.push(s);
            }
        }
        // Runs before Bevy's logger starts
        println!(
            "Tahiti: {} rivers ({:.0} km), {} waterfalls, {} lakes found in {:.1} s.",
            rivers.len(),
            segments.iter().map(|s| s.a.distance(s.b)).sum::<f32>() / 1000.0,
            falls.len(),
            lakes.len(),
            started.elapsed().as_secs_f32()
        );
        // Fans where the rivers reach the sea: the larger the catchment, the larger the fan
        let mut fans = Vec::new();
        for river in &rivers {
            let p = &river.points;
            let mouth = p[p.len() - 1];
            // (at sea they made brown plates across the lagoon: river mouths on Tahiti end in a
            // short sandy channel, not a delta; fans only where rivers enter lakes)
            if mouth.level > 1.0 || mouth.area < 3.0 || p.len() < 4 || std::env::var("SEA_FANS").is_err() {
                continue;
            }
            // The apex: where the course is still a few metres up, about 100 m inland
            let k = p.len().saturating_sub(11);
            let dir = (mouth.xz - p[k].xz).normalize_or(Vec2::X);
            let length = (70.0 + 30.0 * mouth.area.sqrt()).min(380.0);
            fans.push(Fan { apex: p[k].xz, dir, length, level: 0.0 });
        }
        Self {
            known_lakes: Vec::new(),
            fans,
            rivers,
            falls,
            lakes,
            segments,
            buckets,
            lake_level,
            width,
            height,
            cell: Vec2::new(east, south),
            half,
        }
    }

    /// Places a lake of `radii` on the river reaching the sea nearest `mouth`, where that
    /// river's level comes closest to `level`; the river's ribbon stops at its shores.
    #[allow(dead_code, reason = "kept for lakes known only by their river")]
    pub fn add_lake_up_river(&mut self, mouth: Vec2, level: f32, radii: Vec2) {
        let Some(river) = self
            .rivers
            .iter()
            .filter(|r| r.points.last().is_some_and(|p| p.level < 1.0))
            .min_by(|a, b| {
                let da = a.points.last().unwrap().xz.distance(mouth);
                let db = b.points.last().unwrap().xz.distance(mouth);
                da.total_cmp(&db)
            })
        else {
            return;
        };
        let Some(k) = (0..river.points.len())
            .min_by(|&a, &b| (river.points[a].level - level).abs().total_cmp(&(river.points[b].level - level).abs()))
        else {
            return;
        };
        let p = &river.points;
        let axis = (p[(k + 3).min(p.len() - 1)].xz - p[k.saturating_sub(3)].xz).normalize_or(Vec2::X);
        // Up the river's own course (it bends: a straight line back from the lake runs into
        // the valley wall)
        let mut j = k;
        let mut walked = 0.0;
        while j > 0 && walked < radii.x * 1.75 {
            walked += p[j].xz.distance(p[j - 1].xz);
            j -= 1;
        }
        // (this course may start just above the lake, where tributaries join: then along the
        // lake's axis instead)
        let upstream = if walked >= radii.x * 1.2 { p[j].xz } else { p[k].xz - axis * radii.x * 1.75 };
        println!("  lake: walked {walked:.0} m up its river for the inlet view");
        let lake = KnownLake { centre: p[k].xz, axis, radii, level: p[k].level, upstream };
        println!(
            "  lake: placed on the river at x {:.0}, z {:.0}, level {:.0} m, axis {:.2} {:.2}, {:.0} x {:.0} m",
            lake.centre.x,
            lake.centre.y,
            lake.level,
            lake.axis.x,
            lake.axis.y,
            radii.x * 2.0,
            radii.y * 2.0
        );
        // The rivers' ribbons stop at its shore
        for river in &mut self.rivers {
            for point in &mut river.points {
                if lake.radius_at(point.xz) < 1.05 {
                    point.half_width = 0.0;
                }
            }
        }
        self.known_lakes.push(lake);
    }

    /// Places a lake at `centre`, its long axis along `axis` (towards its outlet end),
    /// `radii` along and across, water at `level`; the camera view looks down it from
    /// `radii.x * 1.8` beyond its inlet end. River ribbons stop at its shore.
    pub fn add_lake(&mut self, centre: Vec2, axis: Vec2, radii: Vec2, level: f32) {
        let axis = axis.normalize();
        let lake = KnownLake { centre, axis, radii, level, upstream: centre - axis * radii.x * 1.8 };
        println!(
            "  lake: placed at x {:.0}, z {:.0}, level {:.0} m, {:.0} x {:.0} m",
            centre.x,
            centre.y,
            level,
            radii.x * 2.0,
            radii.y * 2.0
        );
        // Fans where rivers come in: every course that crosses the shore inwards
        let mut inlets = 0;
        for river in &self.rivers {
            let p = &river.points;
            for k in 1..p.len() {
                if lake.radius_at(p[k].xz) < 1.0 && lake.radius_at(p[k - 1].xz) >= 1.0 {
                    let back = k.saturating_sub(6);
                    let dir = (p[k].xz - p[back].xz).normalize_or(lake.axis);
                    let length = (lake.radii.y * 1.1).max(50.0 + 25.0 * p[k].area.sqrt());
                    self.fans.push(Fan { apex: p[k].xz - dir * length * 0.4, dir, length, level: lake.level });
                    inlets += 1;
                    break;
                }
            }
        }
        if inlets == 0 {
            // None found (the model's course runs elsewhere): one at the upstream end
            let length = lake.radii.y * 1.3;
            self.fans.push(Fan {
                apex: lake.centre - lake.axis * (lake.radii.x * 1.05 + length * 0.4),
                dir: lake.axis,
                length,
                level: lake.level,
            });
        }
        println!("  lake: {} inlet fan(s)", inlets.max(1));
        for river in &mut self.rivers {
            for point in &mut river.points {
                if lake.radius_at(point.xz) < 1.05 {
                    point.half_width = 0.0;
                }
            }
        }
        self.known_lakes.push(lake);
    }

    /// Share of the fans' sediment at `p` (0 to 1), and the fan.
    pub fn fan_at(&self, p: Vec2) -> (f32, Option<(&Fan, f32)>) {
        let mut best = (0.0f32, None);
        for fan in &self.fans {
            let (m, along) = fan.at(p);
            if m > best.0 {
                best = (m, Some((fan, along)));
            }
        }
        best
    }

    /// Bare sediment on the ground at `x`, `z` (0 to 1): the fans, and gravel bars along the
    /// larger rivers where they run slow and wide, banked on alternate sides as they meander.
    pub fn sediment(&self, x: f32, z: f32) -> f32 {
        let p = Vec2::new(x, z);
        let mut m = self.fan_at(p).0;
        if let Some((d, _, half_width, _, slope)) = self.nearest_with_slope(x, z)
            && half_width >= half_width_for(4.0)
            && d < half_width + bank_width(half_width)
        {
            let calm = 1.0 - ((slope - 0.02) / 0.06).clamp(0.0, 1.0);
            let bars = super::fbm(x / (half_width * 2.5) + 3.0, z / (half_width * 2.5) - 1.0, 2);
            let band = ((d - half_width * 0.35) / 2.0).clamp(0.0, 1.0)
                * ((half_width + bank_width(half_width) * 0.8 - d) / 3.0).clamp(0.0, 1.0);
            m = m.max(calm * band * ((bars - 0.0) / 0.25).clamp(0.0, 1.0));
        }
        // The big rivers' beds: boulders and gravel two to three times the water's width, swept
        // bare by the floods (as the Papenoo's or the Punaruu's from the air), the water in a
        // channel inside; the edge wanders with noise
        if let Some((d, _, half_width, _, _)) = self.nearest_with_slope(x, z)
            && half_width >= half_width_for(8.0)
        {
            let wander = super::fbm(x / 60.0 + 4.0, z / 60.0 - 9.0, 2) * half_width * 0.8;
            let bed = half_width * 1.7 + wander * 0.6;
            m = m.max(((bed - d) / 4.0).clamp(0.0, 1.0));
        }
        m
    }

    /// [`Rivers::nearest`], with the water's slope there.
    fn nearest_with_slope(&self, x: f32, z: f32) -> Option<(f32, f32, f32, f32, f32)> {
        let p = Vec2::new(x, z);
        let ids = self.buckets.get(&((x / BUCKET).floor() as i32, (z / BUCKET).floor() as i32))?;
        let mut best: Option<(f32, f32, f32, f32, f32)> = None;
        for &id in ids {
            let s = &self.segments[id as usize];
            let ab = s.b - s.a;
            let t = ((p - s.a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
            let d = p.distance(s.a + ab * t);
            let rel = d - s.half_width;
            if best.is_none_or(|b| rel < b.0 - b.2) {
                let slope = (s.level_a - s.level_b) / ab.length().max(1.0);
                best = Some((d, s.level_a + (s.level_b - s.level_a) * t, s.half_width, s.depth, slope));
            }
        }
        best
    }

    /// The nearest river at `x`, `z` within its banks: (distance from its centre line, water
    /// level there, half width, depth).
    pub fn nearest(&self, x: f32, z: f32) -> Option<(f32, f32, f32, f32)> {
        self.nearest_wall(x, z).map(|(d, level, half, depth, _)| (d, level, half, depth))
    }

    /// [`Rivers::nearest`], and the depth of the waterfall gorge there (0 outside one).
    fn nearest_wall(&self, x: f32, z: f32) -> Option<(f32, f32, f32, f32, f32)> {
        let p = Vec2::new(x, z);
        let ids = self.buckets.get(&((x / BUCKET).floor() as i32, (z / BUCKET).floor() as i32))?;
        let mut best: Option<(f32, f32, f32, f32, f32)> = None;
        for &id in ids {
            let s = &self.segments[id as usize];
            let ab = s.b - s.a;
            let t = ((p - s.a).dot(ab) / ab.length_squared().max(1e-6)).clamp(0.0, 1.0);
            let d = p.distance(s.a + ab * t);
            // Compare by distance relative to the river's width, so a big river's bank wins
            // over a small tributary's centre
            let rel = d - s.half_width;
            if best.is_none_or(|b| rel < b.0 - b.2) {
                best = Some((d, s.level_a + (s.level_b - s.level_a) * t, s.half_width, s.depth, s.wall));
            }
        }
        best
    }

    /// The ground at `x`, `z` with river beds cut into it: a rounded channel below the water
    /// level, banks rising from it, and nothing raised above the ground it was given.
    pub fn carve(&self, x: f32, z: f32, ground: f32) -> f32 {
        let mut g = ground;
        if let Some((d, level, half_width, depth, wall)) = self.nearest_wall(x, z) {
            let bank = bank_width(half_width).max(wall / WALL_SLOPE);
            if d < half_width + bank {
                let target = if d < half_width {
                    let u = d / half_width;
                    level - depth * (1.0 - u * u) - 0.15
                } else if wall > 0.0 {
                    // A waterfall's gorge: rock walls rising steeply from the pool, ledged
                    // and uneven
                    let out = d - half_width;
                    let ragged = 1.0 + 0.35 * (x * 0.21 + z * 0.17).sin() * (x * 0.13 - z * 0.29).cos();
                    level - 0.15 + out * 0.45 + (out - 1.5).max(0.0) * (WALL_SLOPE - 0.45) * ragged
                } else {
                    // Banks: up from the water's edge at a steady slope
                    level - 0.15 + (d - half_width) * 0.45
                };
                g = g.min(target);
            }
        }
        if let Some(level) = self.lake_level_at(x, z) {
            g = g.min(level - 1.5);
        }
        for lake in &self.known_lakes {
            let r = lake.radius_at(Vec2::new(x, z));
            let flat = lake.meadow(Vec2::new(x, z));
            if r < 1.0 {
                // A basin, steep-sided like the valley it fills, shoaling over the delta at
                // its inlet
                let deep = 14.0 * (1.0 - r * r).sqrt() * (1.0 - 0.92 * self.fan_at(Vec2::new(x, z)).0);
                g = g.min(lake.level - 0.4 - deep);
            } else if r < 4.0 {
                // The valley widens around it: walls rising at about 45 degrees from the
                // shore (where the model has a gorge narrower than the lake, a plain cut
                // left sheer walls), and the shore never below the water (the outlet dammed,
                // as the real lake is by an old landslide)
                let reach = (r - 1.0) * (lake.radii.x + lake.radii.y) * 0.5;
                // (steep: the real basin is in the model now, its walls must stay as steep as
                // the photographs show; this only clears a narrow shore)
                let wall = lake.level + 0.4 + reach * 1.8 + reach * reach * 0.01;
                g = g.min(wall);
                // (only a narrow rim all round)
                if r < 1.12 {
                    g = g.max(lake.level + 0.3);
                }
                // The meadow upstream: a flat of river silt a metre or two above the water
                if flat > 0.0 {
                    let silt = lake.level + 1.2 + (r - 1.0) * 2.0;
                    // Only where the ground is near that height: not up the valley walls
                    let low = 1.0 - ((g - silt) / 25.0).clamp(0.0, 1.0);
                    g = g + (silt.min(g) - g) * flat * low;
                }
            }
        }
        // The landslide that dams Lake Vaihiria: below its outlet the valley is filled, a flat
        // held near the water for a few hundred metres, then sloping gently down the gorge
        for lake in &self.known_lakes {
            let l = lake.local(Vec2::new(x, z));
            if l.x > 0.8 && l.x < 6.0 && l.y.abs() < 2.2 {
                let past = (l.x - 1.9).max(0.0) * lake.radii.x;
                let fill = lake.level + 0.6 + (l.x - 0.8).max(0.0) * 1.5 - past * 0.22;
                let across = 1.0 - ((l.y.abs() - 1.3) / 0.9).clamp(0.0, 1.0);
                let start = ((l.x - 0.8) / 0.15).clamp(0.0, 1.0);
                g = g + (g.max(fill) - g) * across * start;
            }
        }
        // Fans: the river has spread its load into a flat graded to the water it enters, a
        // few centimetres per metre above it upstream, shoaling gently under it downstream
        let (m, fan) = self.fan_at(Vec2::new(x, z));
        if let Some((fan, along)) = fan {
            let target = if along < 0.0 {
                fan.level + 0.25 - along * 0.03
            } else {
                fan.level + 0.25 - along * 0.035
            };
            g += (target - g) * m;
        }
        g
    }

    /// How far `x`, `z` is from water's edge as a share of the bank (0 in the water, 1 well
    /// clear of it): the forest and the ground's detail fade towards rivers.
    pub fn clearance(&self, x: f32, z: f32) -> f32 {
        let mut c = 1.0f32;
        if let Some((d, _, half_width, _, wall)) = self.nearest_wall(x, z) {
            // Streams run under the closed canopy, only their beds kept clear of trunks;
            // big rivers (from about 6 km2 of catchment) open a gap in it; a waterfall's
            // gorge is bare rock from wall to wall
            let big = half_width >= half_width_for(6.0);
            let open = if wall > 0.0 { wall / WALL_SLOPE } else if big { bank_width(half_width) + 12.0 } else { 1.5 };
            c = ((d - half_width) / open).clamp(0.0, 1.0);
        }
        if self.lake_level_at(x, z).is_some() {
            c = 0.0;
        }
        for lake in &self.known_lakes {
            let p = Vec2::new(x, z);
            // (the outlet flat is grass with clumps of trees, not a lawn)
            let clumps = super::fbm(x / 35.0 + 7.0, z / 35.0, 2);
            let open = lake.meadow(p) * (1.0 - ((clumps - 0.1) / 0.2).clamp(0.0, 1.0));
            c = c.min(((lake.radius_at(p) - 1.02) / 0.15).clamp(0.0, 1.0)).min(1.0 - open);
        }
        // Bare sediment: no trees
        c.min(1.0 - self.sediment(x, z) * 0.85)
    }

    fn lake_level_at(&self, x: f32, z: f32) -> Option<f32> {
        let g = (Vec2::new(x, z) + self.half) / self.cell;
        let (i, j) = (g.x.floor() as i32, g.y.floor() as i32);
        if i < 0 || j < 0 || i >= self.width as i32 || j >= self.height as i32 {
            return None;
        }
        self.lake_cell(i as usize, j as usize, self.width)
    }

    /// The lake level of model cell (`i`, `j`), if a lake covers it.
    pub fn lake_cell(&self, i: usize, j: usize, width: usize) -> Option<f32> {
        let l = self.lake_level[j * width + i];
        (!l.is_nan()).then_some(l)
    }
}

/// Width of a river's banks, beyond its half width.
fn bank_width(half_width: f32) -> f32 {
    2.5 + half_width * 0.5
}

/// Half width in metres of a river with a catchment of `area` square kilometres.
pub fn half_width_for(area: f32) -> f32 {
    // (Tahiti's rivers are narrow for their catchments: steep, flashy, most of the year a
    // few metres of water in a wide boulder bed; the Papenoo near its mouth about 15 m)
    (0.8 + 0.9 * area.sqrt()).min(9.0)
}

/// Depth in metres of a river with a catchment of `area` square kilometres.
pub fn depth_for(area: f32) -> f32 {
    (0.4 + 0.22 * area.sqrt()).min(2.5)
}

/// A course through cell centres made smooth (Chaikin's corner cutting), resampled every
/// 10 m, its level smoothed and kept from rising downstream.
fn smooth_course(raw: &[(Vec2, f32, f32)]) -> River {
    let mut pts: Vec<(Vec2, f32, f32)> = raw.to_vec();
    for _ in 0..3 {
        let mut next = vec![pts[0]];
        for w in pts.windows(2) {
            let (a, b) = (w[0], w[1]);
            let lerp = |t: f32| (a.0.lerp(b.0, t), a.1 + (b.1 - a.1) * t, a.2 + (b.2 - a.2) * t);
            next.push(lerp(0.25));
            next.push(lerp(0.75));
        }
        next.push(*pts.last().unwrap());
        pts = next;
    }
    // Resample by distance
    let mut out: Vec<(Vec2, f32, f32)> = vec![pts[0]];
    let mut carry = 0.0;
    for w in pts.windows(2) {
        let (a, b) = (w[0], w[1]);
        let len = a.0.distance(b.0);
        let mut t = 10.0 - carry;
        while t < len {
            let f = t / len;
            out.push((a.0.lerp(b.0, f), a.1 + (b.1 - a.1) * f, a.2 + (b.2 - a.2) * f));
            t += 10.0;
        }
        carry = (carry + len) % 10.0;
    }
    out.push(*pts.last().unwrap());
    // The course through cell centres zigzags in steps of 45 degrees: a moving average over
    // about 80 m (ends kept) turns it into bends
    let positions: Vec<Vec2> = (0..out.len())
        .map(|k| {
            let reach = 4.min(k).min(out.len() - 1 - k);
            let (lo, hi) = (k - reach, k + reach + 1);
            out[lo..hi].iter().map(|p| p.0).sum::<Vec2>() / (hi - lo) as f32
        })
        .collect();
    for (p, xz) in out.iter_mut().zip(positions) {
        p.0 = xz;
    }
    // Levels: a short moving average, then never rising downstream
    let levels: Vec<f32> = (0..out.len())
        .map(|k| {
            let lo = k.saturating_sub(2);
            let hi = (k + 3).min(out.len());
            out[lo..hi].iter().map(|p| p.1).sum::<f32>() / (hi - lo) as f32
        })
        .collect();
    let mut points = Vec::with_capacity(out.len());
    let mut level = f32::INFINITY;
    for (k, p) in out.iter().enumerate() {
        level = level.min(levels[k]);
        points.push(Point { xz: p.0, level, half_width: half_width_for(p.2), slope: 0.0, area: p.2, plunge: 0.0 });
    }
    set_slopes(&mut points);
    let mut points = terrace(points);
    set_slopes(&mut points);
    River { points }
}

/// Sets each point's slope: that of the water over about 30 m.
fn set_slopes(points: &mut [Point]) {
    // Slope of the water over about 30 m
    for k in 0..points.len() {
        let (a, b) = (k.saturating_sub(1), (k + 2).min(points.len() - 1));
        let run = points[a].xz.distance(points[b].xz).max(1.0);
        points[k].slope = (points[a].level - points[b].level) / run;
    }
}

/// Waterfalls. The elevation model's 30 m cells turn every cliff a river goes over into a
/// ramp, and the water slid down it as a white ribbon lying on a slope. Each steep run that
/// drops 15 m or more becomes falls instead: plunges of at most [`PLUNGE`] metres, one after
/// the other, each straight down from a lip into a pool cut back into the slope (the ground
/// is carved to the water: `Rivers::carve`), widest under the fall, its gorge shallowing to
/// the next lip. Only rivers large enough to be drawn (3 km2).
fn terrace(points: Vec<Point>) -> Vec<Point> {
    let n = points.len();
    let drawn = points.last().is_some_and(|p| p.area >= 3.0);
    let mut out = Vec::with_capacity(n + 8);
    let mut k = 0;
    while k < n {
        if points[k].slope < FALL_SLOPE * 0.7 || !drawn || k + 2 >= n {
            out.push(points[k]);
            k += 1;
            continue;
        }
        let start = k;
        while k < n - 1 && points[k].slope >= FALL_SLOPE * 0.7 {
            k += 1;
        }
        let end = k;
        let drop = points[start].level - points[end].level;
        let count = end - start;
        if drop < 15.0 || count < 2 {
            out.extend_from_slice(&points[start..end]);
            continue;
        }
        let steps = ((drop / PLUNGE).ceil() as usize).min(count / 2).max(1);
        let height = drop / steps as f32;
        for j in 0..steps {
            let (i0, i1) = (start + j * count / steps, start + (j + 1) * count / steps);
            let upper = points[start].level - height * j as f32;
            let lower = upper - height;
            // The lip, and the foot of the fall just out from it
            // (the stream spreads over the lip: a fall is wider than the brook that feeds it)
            let lip = Point { level: upper, plunge: 0.0, half_width: points[i0].half_width.max(2.6), ..points[i0] };
            out.push(lip);
            let dir = (points[i0 + 1].xz - points[i0].xz).normalize_or(Vec2::X);
            out.push(Point {
                // (thrown clear of the rock)
                xz: lip.xz + dir * 3.5,
                level: lower + 0.3,
                half_width: lip.half_width * 1.9,
                plunge: height,
                ..lip
            });
            // The pool and its outflow to the next lip
            for i in i0 + 1..i1 {
                let t = (i - i0) as f32 / (i1 - i0) as f32;
                out.push(Point {
                    level: lower + 0.3 * (1.0 - t),
                    half_width: points[i].half_width * (1.0 + 0.9 * (1.0 - t) * (1.0 - t)),
                    plunge: height * (1.0 - t),
                    ..points[i]
                });
            }
        }
        // (the run's last point follows as any other, at the lowest pool's level)
    }
    out
}
