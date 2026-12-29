//! The uniform grid of the pFFT operator and the projection of filaments
//! onto it.
//!
//! # Interpolation stencil
//!
//! A point `r` is represented on the grid by tensor-product Lagrange
//! interpolation over the `m = order + 1` grid planes nearest to it along
//! each axis: for a smooth `f`,
//!
//! ```text
//! f(r) ≈ Σ_g ℓ_g(r) f(r_g),     ℓ_g(r) = ℓ_{g_x}(x) ℓ_{g_y}(y) ℓ_{g_z}(z)
//! ```
//!
//! over the `m³` stencil points `g`. The stencil is centred on `r` (the
//! first plane is `⌊u − m/2⌋ + 1` for `u` the coordinate in grid units), so
//! `r` always lies within the central cell and the interpolation error is
//! `O((h/d)^m)` for a function whose nearest singularity is `d` away.
//!
//! # Projection
//!
//! The volume integral of a smooth function over a filament, divided by the
//! filament's cross-section area, is approximated by a tensor
//! Gauss–Legendre rule over the filament's length, width and height (each
//! split into pieces no longer than one grid spacing), and every quadrature
//! node is then interpolated onto its stencil:
//!
//! ```text
//! (1/A) ∫_V f dV ≈ Σ_q w_q f(r_q) ≈ Σ_g W_g f(r_g),    W_g = Σ_q w_q ℓ_g(r_q)
//! ```
//!
//! The weights `W_g` are the filament's projection. They sum to the
//! filament's length, and reproduce polynomials up to the interpolation
//! order exactly.

use nalgebra::Vector3;
use rayon::prelude::*;

use crate::filament::Filament;
use crate::inductance::gauss::{self, OrderTable};

/// Relative accuracy asked of the projection quadrature for an interaction
/// at the near-field radius. Well below the interpolation error, so the
/// quadrature never limits the operator's accuracy.
const QUADRATURE_TOLERANCE: f64 = 1e-10;
/// Largest Gauss–Legendre order per dimension of a projection piece.
const QUADRATURE_MAX_ORDER: usize = 12;

/// A uniform rectilinear grid.
#[derive(Clone, Debug)]
pub(crate) struct Grid {
    /// Position of grid point `(0, 0, 0)`.
    pub(crate) origin: Vector3<f64>,
    /// Spacing `h`, equal along all three axes.
    pub(crate) spacing: f64,
    /// Number of grid points along each axis.
    pub(crate) dims: [usize; 3],
    /// Interpolation points per axis, `order + 1`.
    pub(crate) stencil: usize,
}

impl Grid {
    /// A grid of spacing `spacing` that holds the full interpolation stencil
    /// of every point inside the box `[lo, hi]`.
    pub(crate) fn new(lo: Vector3<f64>, hi: Vector3<f64>, spacing: f64, stencil: usize) -> Self {
        let pad = stencil.div_ceil(2) as f64;
        let origin = lo - Vector3::repeat(pad * spacing);
        let mut dims = [0; 3];
        for (axis, dim) in dims.iter_mut().enumerate() {
            let span = (hi[axis] - origin[axis]) / spacing;
            // The last stencil plane of a point at `span` is at most
            // `⌊span + m/2⌋`; one more plane absorbs rounding.
            *dim = (span + 0.5 * stencil as f64).floor() as usize + 2;
        }
        Self {
            origin,
            spacing,
            dims,
            stencil,
        }
    }

    /// Total number of grid points.
    pub(crate) fn len(&self) -> usize {
        self.dims.iter().product()
    }

    /// Linear index of grid point `(i, j, k)`; `k` varies fastest.
    pub(crate) fn index(&self, point: [usize; 3]) -> usize {
        (point[0] * self.dims[1] + point[1]) * self.dims[2] + point[2]
    }

    /// First stencil plane along `axis` for coordinate `x`.
    fn axis_first(&self, axis: usize, x: f64) -> usize {
        let u = (x - self.origin[axis]) / self.spacing;
        let first = ((u - 0.5 * self.stencil as f64).floor() + 1.0).max(0.0) as usize;
        // Rounding can only push a point on the boundary one plane out; an
        // off-centre stencil is still an exact interpolant, just a slightly
        // less accurate one.
        first.min(self.dims[axis] - self.stencil)
    }

    /// First stencil plane along `axis` for coordinate `x`, and the
    /// Lagrange weights of the `stencil` planes from there on, written to
    /// `weights`.
    fn axis_stencil(&self, axis: usize, x: f64, weights: &mut [f64]) -> usize {
        let m = self.stencil;
        let u = (x - self.origin[axis]) / self.spacing;
        let first = self.axis_first(axis, x);
        let t = u - first as f64;
        for (k, weight) in weights.iter_mut().enumerate().take(m) {
            let mut value = 1.0;
            for l in 0..m {
                if l != k {
                    value *= (t - l as f64) / (k as f64 - l as f64);
                }
            }
            *weight = value;
        }
        first
    }
}

/// A filament's projection onto the grid: `(grid point, weight)` pairs,
/// sorted by point and without duplicates, and the inclusive bounding box
/// of the points in grid coordinates.
#[derive(Clone, Debug, Default)]
pub(crate) struct Projection {
    pub(crate) entries: Vec<([u32; 3], f64)>,
    pub(crate) lo: [usize; 3],
    pub(crate) hi: [usize; 3],
}

/// Projects every filament onto `grid`. `far_distance` is the smallest
/// separation at which the projection is used for an interaction (the
/// near-field radius); it sets the quadrature order.
pub(crate) fn project_all(
    grid: &Grid,
    filaments: &[Filament],
    far_distance: f64,
) -> Vec<Projection> {
    let table = OrderTable::new(QUADRATURE_TOLERANCE, QUADRATURE_MAX_ORDER);
    filaments
        .par_iter()
        .map_init(Scratch::default, |scratch, f| {
            project(grid, f, far_distance, &table, scratch)
        })
        .collect()
}

/// Working storage of [`project`], reused from one filament to the next by
/// each worker. Every projection overwrites what it reads, so the result
/// does not depend on which filaments the worker saw before.
#[derive(Default)]
struct Scratch {
    /// Per local dimension (length, width, height): the (offset, weight)
    /// nodes of the quadrature rule.
    rules: [Vec<(f64, f64)>; 3],
    /// Interpolation weights at the current quadrature node.
    stencils: [Vec<f64>; 3],
    /// Separable path: covered planes and their summed weights, in order.
    axis_weights: [Vec<(usize, f64)>; 3],
    /// General path: per `x` plane, the span of `y` rows touched, and the
    /// position of the plane's first row in `rows`.
    planes: Vec<(Span, usize)>,
    /// General path: per `(x, y)` row, the span of `z` points touched, and
    /// the position of the row's first point in `values`.
    rows: Vec<(Span, usize)>,
    /// General path: accumulated weights, row by row.
    values: Vec<f64>,
    /// General path: which of `values` some stencil covers. A covered point
    /// is an entry even if its weight is zero.
    touched: Vec<bool>,
}

/// A half-open range of grid planes, grown to cover what is added to it.
#[derive(Clone, Copy)]
struct Span {
    start: usize,
    end: usize,
}

impl Span {
    const EMPTY: Self = Self {
        start: usize::MAX,
        end: 0,
    };

    fn cover(&mut self, first: usize, count: usize) {
        self.start = self.start.min(first);
        self.end = self.end.max(first + count);
    }

    fn len(self) -> usize {
        self.end.saturating_sub(self.start)
    }
}

/// A filament as the projection sees it.
struct Bar {
    /// The corner the local coordinates are measured from.
    corner: Vector3<f64>,
    /// Unit vectors along length, width and height.
    axes: [Vector3<f64>; 3],
    /// One over the cross-section area: cross-section weights sum to the
    /// area, so this gives the 1/A of a uniform current density and the
    /// projection weights sum to the length.
    inverse_area: f64,
}

impl Bar {
    /// Calls `visit` with the position and weight of every node of the
    /// tensor-product rule.
    fn for_each_node(
        &self,
        rules: &[Vec<(f64, f64)>; 3],
        mut visit: impl FnMut(Vector3<f64>, f64),
    ) {
        for &(s, ws) in &rules[0] {
            for &(a, wa) in &rules[1] {
                for &(b, wb) in &rules[2] {
                    let r = self.corner + s * self.axes[0] + a * self.axes[1] + b * self.axes[2];
                    visit(r, ws * wa * wb * self.inverse_area);
                }
            }
        }
    }
}

/// The global axis each local axis runs along, if the frame is a signed
/// permutation of the Cartesian basis. The off-axis components must be
/// exactly zero (as [`Segment::basis`](crate::Segment::basis) produces for an
/// axis-parallel segment): each global coordinate then depends on one local
/// coordinate only, and the quadrature sum factorizes. Anything tilted,
/// however slightly, takes the general path.
fn separable_axes(axes: &[Vector3<f64>; 3]) -> Option<[usize; 3]> {
    let mut global = [0; 3];
    for (axis, global) in axes.iter().zip(&mut global) {
        let mut nonzero = (0..3).filter(|&g| axis[g] != 0.0);
        *global = nonzero.next()?;
        if nonzero.next().is_some() {
            return None;
        }
    }
    let [i, j, k] = global;
    (i != j && j != k && i != k).then_some(global)
}

fn project(
    grid: &Grid,
    f: &Filament,
    far_distance: f64,
    table: &OrderTable,
    scratch: &mut Scratch,
) -> Projection {
    let axes = [f.direction(), f.width_dir(), f.height_dir()];
    let extents = [f.length(), f.width(), f.height()];
    let bar = Bar {
        corner: f.start() - 0.5 * f.width() * axes[1] - 0.5 * f.height() * axes[2],
        axes,
        inverse_area: 1.0 / f.area(),
    };
    // Per dimension: a composite Gauss–Legendre rule over [0, extent],
    // pieces no longer than h.
    for (nodes, extent) in scratch.rules.iter_mut().zip(extents) {
        let pieces = (extent / grid.spacing).ceil().max(1.0) as usize;
        let piece = extent / pieces as f64;
        let order = table
            .order_for(0.5 * piece, far_distance)
            .unwrap_or(QUADRATURE_MAX_ORDER);
        let rule = gauss::rule(order);
        nodes.clear();
        nodes.extend((0..pieces).flat_map(|p| rule.on(p as f64 * piece, (p + 1) as f64 * piece)));
    }
    match separable_axes(&bar.axes) {
        Some(global) => project_separable(grid, &bar, global, scratch),
        None => project_general(grid, &bar, scratch),
    }
}

/// The projection of a filament whose local axis `d` runs along global axis
/// `global[d]`: `W_g` is then a product of three one-dimensional sums, which
/// costs one pass over each rule instead of one over their tensor product.
/// The points are the Cartesian product of the covered planes on each axis.
fn project_separable(
    grid: &Grid,
    bar: &Bar,
    global: [usize; 3],
    scratch: &mut Scratch,
) -> Projection {
    let m = grid.stencil;
    let stencil = &mut scratch.stencils[0];
    stencil.resize(m, 0.0);
    for (d, &axis) in global.iter().enumerate() {
        let direction = bar.axes[d][axis];
        let nodes = &scratch.rules[d];
        let line = &mut scratch.axis_weights[axis];
        line.clear();
        let add_node = |&(t, weight): &(f64, f64)| {
            let first = grid.axis_stencil(axis, bar.corner[axis] + t * direction, stencil);
            // Visit stencils in increasing plane order. Append only newly
            // covered planes, skipping any gap left by coordinate rounding.
            // The stencil then occupies exactly the last m entries.
            let next = line.last().map_or(first, |&(plane, _)| plane + 1);
            line.extend((first.max(next)..first + m).map(|plane| (plane, 0.0)));
            let start = line.len() - m;
            for ((_, sum), &l) in line[start..].iter_mut().zip(stencil.iter()) {
                *sum += weight * l;
            }
        };
        if direction > 0.0 {
            nodes.iter().for_each(add_node);
        } else {
            nodes.iter().rev().for_each(add_node);
        }
    }

    let lines = scratch.axis_weights.each_ref();
    let [xs, ys, zs] = lines;
    let mut entries = Vec::with_capacity(xs.len() * ys.len() * zs.len());
    for &(x, wx) in xs {
        for &(y, wy) in ys {
            let wxy = bar.inverse_area * wx * wy;
            for &(z, wz) in zs {
                entries.push(([x as u32, y as u32, z as u32], wxy * wz));
            }
        }
    }
    Projection {
        entries,
        lo: lines.map(|line| line[0].0),
        hi: lines.map(|line| line.last().unwrap().0),
    }
}

/// The projection of an arbitrarily oriented filament, accumulated in place.
///
/// The accumulator holds, for every `x` plane, a span of `y` rows, and for
/// every row a span of `z` points. A dense brick over the bounding box would
/// grow as the cube of a long diagonal filament's length; these spans grow
/// with the filament (at worst, one short row per grid column it crosses).
/// Three passes over the quadrature nodes size the rows of each plane, then
/// the points of each row, then accumulate.
fn project_general(grid: &Grid, bar: &Bar, scratch: &mut Scratch) -> Projection {
    let m = grid.stencil;
    let Scratch {
        rules,
        stencils: [wx, wy, wz],
        planes,
        rows,
        values,
        touched,
        ..
    } = scratch;
    let firsts = |r: Vector3<f64>| [0, 1, 2].map(|axis| grid.axis_first(axis, r[axis]));

    // Offset by the first covered x plane to keep the buffer local to the filament.
    let mut x_span = Span::EMPTY;
    bar.for_each_node(rules, |r, _| x_span.cover(grid.axis_first(0, r.x), m));
    let x0 = x_span.start;

    planes.clear();
    planes.resize(x_span.len(), (Span::EMPTY, 0));
    bar.for_each_node(rules, |r, _| {
        let [fx, fy, _] = firsts(r);
        for (span, _) in &mut planes[fx - x0..fx - x0 + m] {
            span.cover(fy, m);
        }
    });
    let mut row_count = 0;
    for (span, offset) in planes.iter_mut() {
        *offset = row_count;
        row_count += span.len();
    }

    rows.clear();
    rows.resize(row_count, (Span::EMPTY, 0));
    bar.for_each_node(rules, |r, _| {
        let [fx, fy, fz] = firsts(r);
        for &(span, offset) in &planes[fx - x0..fx - x0 + m] {
            let at = offset + (fy - span.start);
            for (z, _) in &mut rows[at..at + m] {
                z.cover(fz, m);
            }
        }
    });
    let mut value_count = 0;
    for (span, offset) in rows.iter_mut() {
        *offset = value_count;
        value_count += span.len();
    }

    values.clear();
    values.resize(value_count, 0.0);
    touched.clear();
    touched.resize(value_count, false);
    for line in [&mut *wx, &mut *wy, &mut *wz] {
        line.resize(m, 0.0);
    }
    bar.for_each_node(rules, |r, weight| {
        let fx = grid.axis_stencil(0, r.x, wx);
        let fy = grid.axis_stencil(1, r.y, wy);
        let fz = grid.axis_stencil(2, r.z, wz);
        for (&lx, &(span, offset)) in wx.iter().zip(&planes[fx - x0..fx - x0 + m]) {
            let at = offset + (fy - span.start);
            for (&ly, &(z, start)) in wy.iter().zip(&rows[at..at + m]) {
                let lxy = weight * lx * ly;
                let at = start + (fz - z.start);
                for (value, &lz) in values[at..at + m].iter_mut().zip(wz.iter()) {
                    *value += lxy * lz;
                }
                touched[at..at + m].fill(true);
            }
        }
    });

    // Planes, rows and points in order: the entries come out sorted.
    let count = touched.iter().filter(|&&t| t).count();
    let mut entries = Vec::with_capacity(count);
    let mut lo = [usize::MAX; 3];
    let mut hi = [0; 3];
    for (x, &(y_span, row)) in (x0..x_span.end).zip(planes.iter()) {
        let plane_rows = &rows[row..row + y_span.len()];
        for (y, &(z_span, start)) in (y_span.start..y_span.end).zip(plane_rows) {
            if z_span.len() == 0 {
                continue;
            }
            // A row's first and last points are always covered.
            for (axis, (first, last)) in [(x, x), (y, y), (z_span.start, z_span.end - 1)]
                .into_iter()
                .enumerate()
            {
                lo[axis] = lo[axis].min(first);
                hi[axis] = hi[axis].max(last);
            }
            let points = start..start + z_span.len();
            for (z, (&weight, &covered)) in
                (z_span.start..z_span.end).zip(values[points.clone()].iter().zip(&touched[points]))
            {
                if covered {
                    entries.push(([x as u32, y as u32, z as u32], weight));
                }
            }
        }
    }
    Projection { entries, lo, hi }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::geometry::{Node, Segment};

    fn grid(order: usize) -> Grid {
        Grid::new(
            Vector3::new(-1.0, -0.5, 0.0),
            Vector3::new(2.0, 1.0, 0.3),
            0.25,
            order + 1,
        )
    }

    #[test]
    fn stencils_reproduce_polynomials_up_to_the_order() {
        for order in 1..=6 {
            let g = grid(order);
            let m = order + 1;
            let mut weights = vec![0.0; m];
            for &x in &[-1.0, -0.37, 0.0, 0.1234, 0.99, 2.0] {
                let first = g.axis_stencil(0, x, &mut weights);
                assert!(first + m <= g.dims[0]);
                for degree in 0..=order as i32 {
                    let sum: f64 = weights
                        .iter()
                        .enumerate()
                        .map(|(k, w)| {
                            w * (g.origin.x + (first + k) as f64 * g.spacing).powi(degree)
                        })
                        .sum();
                    assert!((sum - x.powi(degree)).abs() < 1e-11, "{order} {x} {degree}");
                }
                // Centred: the point lies within the central cell(s).
                let u = (x - g.origin.x) / g.spacing - first as f64;
                assert!(u >= 0.5 * m as f64 - 1.0 - 1e-9 && u <= 0.5 * m as f64 + 1e-9);
            }
        }
    }

    #[test]
    fn projection_weights_sum_to_the_length_and_reproduce_linear_functions() {
        let g = grid(3);
        let segment = Segment::new(
            Node::new(-0.8, -0.3, 0.1),
            Node::new(1.7, 0.8, 0.2),
            0.05,
            0.02,
            1.0,
        );
        let f = Filament::new(&segment).unwrap();
        let p = project(
            &g,
            &f,
            1.0,
            &OrderTable::new(1e-10, 12),
            &mut Scratch::default(),
        );
        let total: f64 = p.entries.iter().map(|&(_, w)| w).sum();
        assert!((total - f.length()).abs() < 1e-12 * f.length());
        // ∫ x dV / A over the bar = length · centroid.x.
        let first_moment: f64 = p
            .entries
            .iter()
            .map(|&(point, w)| w * (g.origin.x + point[0] as f64 * g.spacing))
            .sum();
        assert!((first_moment - f.length() * f.center().x).abs() < 1e-12);
        for axis in 0..3 {
            assert!(p.lo[axis] <= p.hi[axis] && p.hi[axis] < g.dims[axis]);
        }
        // Sorted by point, without duplicates, inside the stored box.
        for (a, b) in p.entries.iter().zip(&p.entries[1..]) {
            assert!(a.0 < b.0);
        }
        for &(point, _) in &p.entries {
            for (axis, &coord) in point.iter().enumerate() {
                let coordinate = coord as usize;
                assert!(p.lo[axis] <= coordinate && coordinate <= p.hi[axis]);
            }
        }
    }

    #[test]
    fn index_increases_with_lexicographic_point_order() {
        let g = grid(2);
        let mut expected = 0;
        for x in 0..g.dims[0] {
            for y in 0..g.dims[1] {
                for z in 0..g.dims[2] {
                    assert_eq!(g.index([x, y, z]), expected);
                    expected += 1;
                }
            }
        }
        assert_eq!(expected, g.len());
    }

    /// The direct sum `W_g = Σ_q w_q ℓ_g(r_q)` over the whole tensor rule,
    /// collected as tuples, sorted and merged: the reference both paths of
    /// [`project`] are held to. `rules` are the ones `project` built.
    fn direct_sum(g: &Grid, f: &Filament, rules: &[Vec<(f64, f64)>; 3]) -> Projection {
        let axes = [f.direction(), f.width_dir(), f.height_dir()];
        let corner = f.start() - 0.5 * f.width() * axes[1] - 0.5 * f.height() * axes[2];
        let m = g.stencil;
        let mut raw = Vec::new();
        let [mut wx, mut wy, mut wz] = [vec![0.0; m], vec![0.0; m], vec![0.0; m]];
        for &(s, ws) in &rules[0] {
            for &(a, wa) in &rules[1] {
                for &(b, wb) in &rules[2] {
                    let r = corner + s * axes[0] + a * axes[1] + b * axes[2];
                    let weight = ws * wa * wb * (1.0 / f.area());
                    let fx = g.axis_stencil(0, r.x, &mut wx);
                    let fy = g.axis_stencil(1, r.y, &mut wy);
                    let fz = g.axis_stencil(2, r.z, &mut wz);
                    for (i, &lx) in wx.iter().enumerate() {
                        for (j, &ly) in wy.iter().enumerate() {
                            for (k, &lz) in wz.iter().enumerate() {
                                let point = [fx + i, fy + j, fz + k].map(|c| c as u32);
                                raw.push((point, weight * lx * ly * lz));
                            }
                        }
                    }
                }
            }
        }
        raw.sort_by_key(|&(point, _)| point);
        let mut entries: Vec<([u32; 3], f64)> = Vec::new();
        for (point, weight) in raw {
            match entries.last_mut() {
                Some(last) if last.0 == point => last.1 += weight,
                _ => entries.push((point, weight)),
            }
        }
        let along = |axis: usize| entries.iter().map(move |e| e.0[axis] as usize);
        Projection {
            lo: [0, 1, 2].map(|axis| along(axis).min().unwrap()),
            hi: [0, 1, 2].map(|axis| along(axis).max().unwrap()),
            entries,
        }
    }

    fn filament(a: [f64; 3], b: [f64; 3], width: f64, height: f64) -> Segment {
        Segment::new(Node::from(a), Node::from(b), width, height, 1.0)
    }

    fn assert_projection_matches_direct_sum(
        g: &Grid,
        f: &Filament,
        far_distance: f64,
        scratch: &mut Scratch,
    ) {
        let table = OrderTable::new(QUADRATURE_TOLERANCE, QUADRATURE_MAX_ORDER);
        let p = project(g, f, far_distance, &table, scratch);
        let reference = direct_sum(g, f, &scratch.rules);
        assert_eq!(p.entries.len(), reference.entries.len(), "{f:?} {g:?}");
        assert!(p.entries.windows(2).all(|w| w[0].0 < w[1].0), "{f:?} {g:?}");
        assert_eq!((p.lo, p.hi), (reference.lo, reference.hi), "{f:?} {g:?}");
        for ((point, w), (reference_point, reference_w)) in p.entries.iter().zip(&reference.entries)
        {
            assert_eq!(point, reference_point, "{f:?} {g:?}");
            assert!(
                (w - reference_w).abs() <= 1e-14 * f.length(),
                "{f:?} {g:?} {point:?}: {w} vs {reference_w}"
            );
        }
    }

    fn check_translated_filament(end_y: f64) {
        // At 1e16 adjacent x coordinates are 16 grid planes apart. Rounded
        // quadrature nodes therefore leave gaps between six-plane stencils.
        let a = [1e16, 0.0, 0.0];
        let b = [1e16 + 8.0, end_y, 0.0];
        let mut scratch = Scratch::default();
        for (start, end) in [(a, b), (b, a)] {
            let f = Filament::new(&filament(start, end, 0.0625, 0.0625)).unwrap();
            let (lo, hi) = crate::pfft::bounding_box(std::slice::from_ref(&f));
            let g = Grid::new(lo, hi, 0.125, 6);
            assert_projection_matches_direct_sum(&g, &f, 8.0 * g.spacing, &mut scratch);
        }
    }

    #[test]
    fn translated_aligned_filament_preserves_stencil_gaps() {
        check_translated_filament(0.0);
    }

    #[test]
    fn translated_tilted_filament_preserves_stencil_gaps() {
        check_translated_filament(0.5);
    }

    /// Projects `segment` on grids of several stencil sizes, reusing one
    /// scratch, and compares with [`direct_sum`]. Returns whether the
    /// separable path was taken.
    fn check_against_direct_sum(segment: &Segment, scratch: &mut Scratch) -> bool {
        let f = Filament::new(segment).unwrap();
        for stencil in [2, 3, 4, 6] {
            let g = Grid::new(Vector3::repeat(-3.0), Vector3::repeat(3.0), 0.25, stencil);
            assert_projection_matches_direct_sum(&g, &f, 0.75, scratch);
        }
        separable_axes(&[f.direction(), f.width_dir(), f.height_dir()]).is_some()
    }

    /// Short, and several grid cells long, wide or high (`h = 0.25`).
    const SHAPES: [(f64, f64, f64); 4] = [
        (0.2, 0.05, 0.02),
        (1.9, 0.05, 0.02),
        (0.4, 0.7, 0.03),
        (0.9, 0.04, 0.6),
    ];

    #[test]
    fn aligned_filaments_take_the_separable_path_and_match_the_direct_sum() {
        let mut scratch = Scratch::default();
        let unit = |axis: usize, sign: f64| {
            let mut v = [0.0; 3];
            v[axis] = sign;
            v
        };
        // All 6 permutations of the frame, with every sense of its axes.
        for along in 0..3 {
            for across in (0..3).filter(|&across| across != along) {
                for (sense, side) in [(1.0, 1.0), (1.0, -1.0), (-1.0, 1.0), (-1.0, -1.0)] {
                    for (length, width, height) in SHAPES {
                        // Partly on grid planes, partly off them.
                        let a = [0.25, -0.13, 0.5];
                        let b: [f64; 3] =
                            std::array::from_fn(|k| a[k] + length * unit(along, sense)[k]);
                        let segment =
                            filament(a, b, width, height).with_width_dir(unit(across, side));
                        assert!(check_against_direct_sum(&segment, &mut scratch));
                    }
                }
            }
        }
        // The default width direction, including the vertical case.
        for axis in 0..3 {
            for sense in [1.0, -1.0] {
                let b = unit(axis, sense);
                let segment = filament([0.0; 3], b, 0.3, 0.1);
                assert!(check_against_direct_sum(&segment, &mut scratch));
            }
        }
    }

    #[test]
    fn tilted_filaments_take_the_general_path_and_match_the_direct_sum() {
        let mut scratch = Scratch::default();
        let mut segments = vec![
            // Slightly off an axis, and off in the cross-section only.
            filament([0.0; 3], [1.0, 1e-9, 0.0], 0.05, 0.02),
            filament([0.0; 3], [1.0, 0.0, 0.0], 0.05, 0.02).with_width_dir([0.0, 1.0, 1e-9]),
            // Diagonals of each coordinate plane and of space.
            filament([-1.0, -1.0, 0.1], [1.0, 1.0, 0.1], 0.1, 0.05),
            filament([0.1, -1.0, 1.0], [0.1, 1.0, -1.0], 0.1, 0.05),
            filament([1.0, 0.1, -1.0], [-1.0, 0.1, 1.0], 0.6, 0.05),
            filament([-2.0, -2.0, -2.0], [2.0, 2.0, 2.0], 0.05, 0.02),
            filament([2.0, -2.0, 0.0], [-2.0, 2.0, 0.01], 0.05, 0.5),
        ];
        // Uniform deviates from a fixed xorshift sequence.
        let mut state = 0x2545_f491_4f6c_dd1d_u64;
        let mut r = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            (state >> 11) as f64 / (1u64 << 53) as f64
        };
        for i in 0..40 {
            let (length, width, height) = SHAPES[i % SHAPES.len()];
            let a = [r() - 0.5, r() - 0.5, r() - 0.5];
            let d = Vector3::new(r() - 0.5, r() - 0.5, r() - 0.5).normalize();
            let b = [0, 1, 2].map(|k| a[k] + length * d[k]);
            segments.push(filament(a, b, width, height));
        }
        for segment in &segments {
            assert!(!check_against_direct_sum(segment, &mut scratch));
        }
    }

    #[test]
    fn a_long_diagonal_filament_does_not_hold_its_bounding_box() {
        let g = Grid::new(Vector3::repeat(0.0), Vector3::repeat(20.0), 0.25, 6);
        let segment = filament([0.5; 3], [19.5; 3], 0.05, 0.02);
        let f = Filament::new(&segment).unwrap();
        let mut scratch = Scratch::default();
        let p = project(&g, &f, 0.75, &OrderTable::new(1e-10, 12), &mut scratch);
        let volume: usize = (0..3).map(|a| p.hi[a] - p.lo[a] + 1).product();
        assert!(scratch.values.len() < 2 * p.entries.len());
        assert!(20 * scratch.values.len() < volume);
    }
}
