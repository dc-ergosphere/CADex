//! Orthographic line drawing on a tessellated B-rep. Split each candidate edge
//! at triangle boundaries and depth crossings before classifying visibility.
use crate::kernel::{ProjectedLine, Shape, triangle_faces};
use cadrum::{DVec2, DVec3};
use std::collections::BTreeMap;

type Key = [i64; 3];
struct Edge {
    ends: [usize; 2],
    first_face: usize,
    direction: i8,
    silhouette: bool,
    boundary: bool,
}
struct Triangle {
    p: [DVec3; 3],
    area: f64,
    bounds: [DVec2; 2],
}

enum SpatialNode {
    Leaf(Vec<usize>),
    Split(Box<TriangleIndex>, Box<TriangleIndex>),
}

struct TriangleIndex {
    bounds: [DVec2; 2],
    node: SpatialNode,
}

impl TriangleIndex {
    fn build(tris: &[Triangle], ids: &mut [usize]) -> Self {
        let mut low = DVec2::splat(f64::INFINITY);
        let mut high = -low;
        for &i in ids.iter() {
            low = low.min(tris[i].bounds[0]);
            high = high.max(tris[i].bounds[1]);
        }
        let node = if ids.len() <= 12 {
            SpatialNode::Leaf(ids.to_vec())
        } else {
            let axis = usize::from(high.y - low.y > high.x - low.x);
            let mid = ids.len() / 2;
            ids.select_nth_unstable_by(mid, |a, b| {
                let center = |i: usize| tris[i].bounds[0][axis] + tris[i].bounds[1][axis];
                center(*a).total_cmp(&center(*b))
            });
            let (left, right) = ids.split_at_mut(mid);
            SpatialNode::Split(
                Box::new(Self::build(tris, left)),
                Box::new(Self::build(tris, right)),
            )
        };
        Self {
            bounds: [low, high],
            node,
        }
    }

    fn candidates(&self, low: DVec2, high: DVec2, out: &mut Vec<usize>) {
        if low.cmpgt(self.bounds[1]).any() || high.cmplt(self.bounds[0]).any() {
            return;
        }
        match &self.node {
            SpatialNode::Leaf(ids) => out.extend_from_slice(ids),
            SpatialNode::Split(left, right) => {
                left.candidates(low, high, out);
                right.candidates(low, high, out);
            }
        }
    }
}

/// Intersect [lo,hi] with the linear inequality f(t) >= threshold.
fn clip(lo: &mut f64, hi: &mut f64, f0: f64, f1: f64, threshold: f64) -> bool {
    let a = f0 - threshold;
    let b = f1 - threshold;
    if a < 0. && b < 0. {
        return false;
    }
    if a < 0. {
        *lo = lo.max(a / (a - b));
    } else if b < 0. {
        *hi = hi.min(a / (a - b));
    }
    *hi > *lo
}

impl Triangle {
    fn hides(&self, a: DVec3, b: DVec3, eps: f64) -> Option<(f64, f64)> {
        let [min, max] = self.bounds;
        if a.truncate().min(b.truncate()).cmpgt(max).any()
            || a.truncate().max(b.truncate()).cmplt(min).any()
        {
            return None;
        }
        let mut lo = 0.;
        let mut hi = 1.;
        let mut z = [0.; 2];
        for i in 0..3 {
            let u = self.p[i].truncate();
            let v = self.p[(i + 1) % 3].truncate();
            let side = |x: DVec3| (v - u).perp_dot(x.truncate() - u) / self.area;
            let s = side(a);
            let t = side(b);
            if !clip(&mut lo, &mut hi, s, t, -1e-10) {
                return None;
            }
            // Barycentric weight belongs to the vertex opposite this edge.
            let depth = self.p[(i + 2) % 3].z;
            z[0] += s * depth;
            z[1] += t * depth;
        }
        clip(&mut lo, &mut hi, z[0] - a.z, z[1] - b.z, eps).then_some((lo, hi))
    }
}

pub fn project(shape: &Shape, dir: DVec3, up: DVec3) -> Result<Vec<ProjectedLine>, String> {
    let mesh = shape.mesh()?;
    let right = up.cross(dir);
    let points: Vec<_> = mesh
        .vertices
        .iter()
        .map(|v| DVec3::new(v.dot(right), v.dot(up), v.dot(dir)))
        .collect();
    if points.is_empty() {
        return Ok(vec![]);
    }
    let origin = points[0];
    let span = points
        .iter()
        .map(|p| (*p - origin).abs().max_element())
        .fold(1., f64::max);
    let eps = (span * 1e-10).max(1e-8);
    let key = |p: DVec3| -> Key { ((p - origin) / eps).round().as_i64vec3().to_array() };
    // Cadrum meshes the full compound in one pass. Recover the solid owner of
    // each located face before comparing adjacent triangles. Coincident meshes
    // in a press fit can have identical vertices and opposite surface normals.
    let (owners, face_ids): (Vec<_>, Vec<_>) = shape
        .0
        .iter()
        .enumerate()
        .flat_map(|(owner, solid)| solid.iter_face().map(move |face| (owner, face.id())))
        .unzip();
    let face_indices = triangle_faces(&face_ids, &mesh.face_ids).map_err(|e| e.to_string())?;
    let mut edges: Vec<BTreeMap<(Key, Key), Edge>> =
        shape.0.iter().map(|_| BTreeMap::new()).collect();
    let mut triangles = vec![];
    for (i, idx) in mesh.indices.chunks_exact(3).enumerate() {
        let face = face_indices[i];
        let body_edges = &mut edges[owners[face]];
        let p = [points[idx[0]], points[idx[1]], points[idx[2]]];
        let n = (p[1] - p[0]).cross(p[2] - p[0]);
        let sign = if n.z.abs() <= 1e-11 * n.length() {
            0
        } else if n.z > 0. {
            1
        } else {
            -1
        };
        if sign == 1 {
            let min = p[0].min(p[1]).min(p[2]).truncate();
            let max = p[0].max(p[1]).max(p[2]).truncate();
            triangles.push(Triangle {
                p,
                area: n.z,
                bounds: [min, max],
            });
        }
        for j in 0..3 {
            let a = idx[j];
            let b = idx[(j + 1) % 3];
            let ka = key(points[a]);
            let kb = key(points[b]);
            if ka == kb {
                continue;
            }
            let k = if ka < kb { (ka, kb) } else { (kb, ka) };
            body_edges
                .entry(k)
                .and_modify(|e| {
                    e.boundary |= e.first_face != face;
                    e.silhouette |= sign != e.direction && (sign == 1 || e.direction == 1);
                })
                .or_insert(Edge {
                    ends: [a, b],
                    first_face: face,
                    direction: sign,
                    boundary: false,
                    silhouette: false,
                });
        }
    }
    let index = TriangleIndex::build(&triangles, &mut (0..triangles.len()).collect::<Vec<_>>());
    let mut candidates = Vec::new();
    let mut lines = vec![];
    // Visibility still uses the combined triangle index, so any body may
    // occlude a real edge from another body.
    for edge in edges
        .into_iter()
        .flat_map(BTreeMap::into_values)
        .filter(|e| e.boundary || e.silhouette)
    {
        let a = points[edge.ends[0]];
        let b = points[edge.ends[1]];
        if a.truncate().distance(b.truncate()) <= eps {
            continue;
        }
        candidates.clear();
        index.candidates(a.min(b).truncate(), a.max(b).truncate(), &mut candidates);
        let mut intervals: Vec<_> = candidates
            .iter()
            .filter_map(|&i| triangles[i].hides(a, b, eps))
            .collect();
        intervals.sort_unstable_by(|u, v| u.0.total_cmp(&v.0));
        let mut emit = |hidden: bool, t0: f64, t1: f64| {
            let p = a.lerp(b, t0).truncate();
            let q = a.lerp(b, t1).truncate();
            if p.distance(q) > eps {
                lines.push((hidden, vec![p.to_array(), q.to_array()]));
            }
        };
        let mut pos = 0.;
        let mut start = None;
        for (lo, hi) in intervals {
            if lo > pos + 1e-8 {
                if let Some(s) = start.take() {
                    emit(true, s, pos)
                }
                emit(false, pos, lo);
            }
            if start.is_none() {
                start = Some(lo)
            }
            pos = pos.max(hi);
        }
        if let Some(s) = start {
            emit(true, s, pos)
        }
        emit(false, pos, 1.);
    }
    Ok(stitch(lines, eps))
}

// Joining adjacent segments also preserves dash phase around a hidden circle.
fn stitch(lines: Vec<ProjectedLine>, eps: f64) -> Vec<ProjectedLine> {
    use std::collections::BTreeSet;
    type Node = [i64; 2];
    let key = |p: [f64; 2]| -> Node { p.map(|v| (v / eps).round() as i64) };
    let mut nodes = BTreeMap::new();
    let mut edges = BTreeMap::new();
    for (hidden, points) in lines {
        let (a, b) = (key(points[0]), key(points[1]));
        if a == b {
            continue;
        }
        nodes.insert(a, points[0]);
        nodes.insert(b, points[1]);
        edges
            .entry(if a < b { (a, b) } else { (b, a) })
            .and_modify(|v: &mut bool| *v &= hidden)
            .or_insert(hidden);
    }
    let mut result = Vec::new();
    for hidden in [true, false] {
        let mut adjacency: BTreeMap<Node, BTreeSet<Node>> = BTreeMap::new();
        for (&(a, b), _) in edges.iter().filter(|(_, h)| **h == hidden) {
            adjacency.entry(a).or_default().insert(b);
            adjacency.entry(b).or_default().insert(a);
        }
        let branches: BTreeSet<_> = adjacency
            .iter()
            .filter(|(_, v)| v.len() != 2)
            .map(|(k, _)| *k)
            .collect();
        let starts: Vec<_> = branches
            .iter()
            .copied()
            .chain(adjacency.keys().copied())
            .collect();
        for start in starts {
            while !adjacency[&start].is_empty() {
                let mut path = vec![nodes[&start]];
                let mut current = start;
                while let Some(next) = adjacency.get_mut(&current).unwrap().pop_first() {
                    adjacency.get_mut(&next).unwrap().remove(&current);
                    path.push(nodes[&next]);
                    current = next;
                    if current == start || branches.contains(&current) {
                        break;
                    }
                }
                result.push((hidden, path));
            }
        }
    }
    result
}
