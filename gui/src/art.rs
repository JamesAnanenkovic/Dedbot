//! Small drawing helpers shared by the characters and scenery.

use eframe::egui::{self, Color32, Mesh, Painter, Pos2, Shape, Stroke, Vec2};

fn cross(a: Pos2, b: Pos2, c: Pos2) -> f32 {
    (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x)
}

/// Ear-clipping triangulation of a simple polygon.
fn triangulate(points: &[Pos2]) -> Vec<[u32; 3]> {
    let area: f32 = (0..points.len())
        .map(|i| {
            let a = points[i];
            let b = points[(i + 1) % points.len()];
            a.x * b.y - b.x * a.y
        })
        .sum();
    let sign = if area >= 0.0 { 1.0 } else { -1.0 };
    let mut left: Vec<usize> = (0..points.len()).collect();
    let mut out = Vec::new();
    while left.len() > 3 {
        let n = left.len();
        let ear = (0..n).find(|&i| {
            let (a, b, c) = (left[(i + n - 1) % n], left[i], left[(i + 1) % n]);
            let (pa, pb, pc) = (points[a], points[b], points[c]);
            cross(pa, pb, pc) * sign > 0.0
                && !left.iter().any(|&j| {
                    let p = points[j];
                    j != a
                        && j != b
                        && j != c
                        && cross(pa, pb, p) * sign >= 0.0
                        && cross(pb, pc, p) * sign >= 0.0
                        && cross(pc, pa, p) * sign >= 0.0
                })
        });
        // Degenerate input: clip anything rather than loop forever.
        let i = ear.unwrap_or(0);
        out.push([
            left[(i + n - 1) % n] as u32,
            left[i] as u32,
            left[(i + 1) % n] as u32,
        ]);
        left.remove(i);
    }
    if left.len() == 3 {
        out.push([left[0] as u32, left[1] as u32, left[2] as u32]);
    }
    out
}

/// Filled polygon that may be concave, with an antialiased outline.
pub fn polygon(painter: &Painter, points: &[Pos2], fill: Color32, edge: Stroke) {
    let mut mesh = Mesh::default();
    for &p in points {
        mesh.colored_vertex(p, fill);
    }
    for [a, b, c] in triangulate(points) {
        mesh.add_triangle(a, b, c);
    }
    painter.add(Shape::mesh(mesh));
    if edge != Stroke::NONE {
        painter.add(Shape::closed_line(points.to_vec(), edge));
    }
}

/// A limb: one continuous tapered band along a curve from `a` to `c`, bending
/// towards `b`.
pub fn limb(painter: &Painter, a: Pos2, b: Pos2, c: Pos2, wa: f32, wc: f32, fill: Color32, edge: Stroke) {
    const STEPS: usize = 14;
    let at = |t: f32| {
        let ab = a + (b - a) * t;
        let bc = b + (c - b) * t;
        ab + (bc - ab) * t
    };
    let mut left = Vec::with_capacity(STEPS + 1);
    let mut right = Vec::with_capacity(STEPS + 1);
    for i in 0..=STEPS {
        let t = i as f32 / STEPS as f32;
        let dir = (at((t + 0.04).min(1.0)) - at((t - 0.04).max(0.0))).normalized();
        let n = Vec2::new(-dir.y, dir.x) * (wa + (wc - wa) * t);
        left.push(at(t) + n);
        right.push(at(t) - n);
    }
    let mut mesh = Mesh::default();
    for i in 0..=STEPS {
        mesh.colored_vertex(left[i], fill);
        mesh.colored_vertex(right[i], fill);
    }
    for i in 0..STEPS as u32 {
        let v = i * 2;
        mesh.add_triangle(v, v + 1, v + 2);
        mesh.add_triangle(v + 1, v + 2, v + 3);
    }
    painter.add(Shape::mesh(mesh));
    painter.circle_filled(a, wa * 0.98, fill);
    painter.add(Shape::line(left, edge));
    painter.add(Shape::line(right, edge));
}

/// Soft radial glow: opaque colour in the middle fading to nothing.
pub fn glow(painter: &Painter, center: Pos2, radius: Vec2, color: Color32) {
    const N: u32 = 40;
    let mut mesh = Mesh::default();
    mesh.colored_vertex(center, color);
    for i in 0..=N {
        let a = i as f32 / N as f32 * std::f32::consts::TAU;
        mesh.colored_vertex(
            center + Vec2::new(a.cos() * radius.x, a.sin() * radius.y),
            Color32::TRANSPARENT,
        );
    }
    for i in 1..=N {
        mesh.add_triangle(0, i, i + 1);
    }
    painter.add(Shape::mesh(mesh));
}

pub fn gradient(painter: &Painter, rect: egui::Rect, top: Color32, bottom: Color32) {
    let mut mesh = Mesh::default();
    mesh.colored_vertex(rect.left_top(), top);
    mesh.colored_vertex(rect.right_top(), top);
    mesh.colored_vertex(rect.left_bottom(), bottom);
    mesh.colored_vertex(rect.right_bottom(), bottom);
    mesh.add_triangle(0, 1, 2);
    mesh.add_triangle(1, 2, 3);
    painter.add(Shape::mesh(mesh));
}

/// A hand growing out of `wrist`, reaching for `target`. `grip` 0 is relaxed
/// and open; 1 has fingers and thumb closed around `target`.
pub fn hand(painter: &Painter, wrist: Pos2, target: Pos2, grip: f32, size: f32, thumb_side: f32, skin: Color32, edge: Color32) {
    let axis = if (target - wrist).length() > 0.1 {
        (target - wrist).normalized()
    } else {
        Vec2::new(0.0, 1.0)
    };
    let n = Vec2::new(-axis.y, axis.x);
    let at = |along: f32, across: f32| wrist + axis * (along * size) + n * (across * size);
    let mix = |a: Pos2, b: Pos2| a + (b - a) * grip;
    let finger = |pts: [Pos2; 3], width: f32| {
        for (w, color) in [(width + 0.05, edge), (width, skin)] {
            let stroke = Stroke::new(w * size, color);
            painter.line_segment([pts[0], pts[1]], stroke);
            painter.line_segment([pts[1], pts[2]], stroke);
            painter.circle_filled(pts[1], w * size * 0.5, color);
            painter.circle_filled(pts[2], w * size * 0.42, color);
        }
    };

    // Thumb first: the palm overlaps its root.
    finger(
        [
            at(0.14, 0.12 * thumb_side),
            mix(at(0.36, 0.36 * thumb_side), at(0.52, 0.42 * thumb_side)),
            mix(at(0.54, 0.40 * thumb_side), at(0.90, 0.24 * thumb_side)),
        ],
        0.12,
    );
    for i in 0..4 {
        let k = i as f32 - 1.5;
        // Two fingers pass each side of the piece so it stays visible.
        let side = if k * thumb_side > 0.0 { -0.5 } else { -1.0 } * thumb_side;
        let len = if i == 0 || i == 3 { 0.88 } else { 1.0 };
        finger(
            [
                at(0.40, k * 0.105),
                mix(at(0.70 * len, k * 0.150), at(0.62, side * 0.36)),
                mix(at(0.98 * len, k * 0.175), at(0.94, side * 0.23)),
            ],
            0.092,
        );
    }
    let palm = [
        at(-0.02, -0.13),
        at(0.22, -0.22),
        at(0.44, -0.20),
        at(0.48, 0.0),
        at(0.44, 0.20),
        at(0.20, 0.21),
        at(-0.02, 0.13),
    ];
    polygon(painter, &palm, skin, Stroke::new(size * 0.025, edge));
}

pub fn ease(p: f32) -> f32 {
    let p = p.clamp(0.0, 1.0);
    p * p * (3.0 - 2.0 * p)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn concave_polygons_are_fully_triangulated() {
        let l = [(0.0, 0.0), (2.0, 0.0), (2.0, 1.0), (1.0, 1.0), (1.0, 2.0), (0.0, 2.0)]
            .map(|(x, y)| Pos2::new(x, y));
        let area: f32 = triangulate(&l)
            .iter()
            .map(|t| cross(l[t[0] as usize], l[t[1] as usize], l[t[2] as usize]).abs() / 2.0)
            .sum();
        assert!((area - 3.0).abs() < 1e-5);
    }
}
