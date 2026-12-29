//! The same aspect-preserving transform drives native video and the transparent desktop layer.
use nsh_core::prelude::*;
use ricochet_platform::Mark;

pub fn paint(marks: &[Mark], source: (u32, u32), area: (f32, f32)) -> Painter {
    let mut painter = Painter::new();
    let (w, h) = (source.0 as f32, source.1 as f32);
    if w <= 0. || h <= 0. || area.0 <= 0. || area.1 <= 0. || marks.is_empty() {
        return painter;
    }
    let scale = (area.0 / w).min(area.1 / h);
    let (left, top) = ((area.0 - w * scale) * 0.5, (area.1 - h * scale) * 0.5);
    let x = |v: f64| left + v as f32 * scale;
    let y = |v: f64| top + v as f32 * scale;
    // Batch only adjacent strokes. move_to starts an independent subpath,
    // preserving dash gaps and the drawing order at crossings.
    let mut ink = None;
    for &mark in marks {
        match mark {
            Mark::Line(a, b, color, width) => {
                if ink != Some((color, width)) {
                    if ink.is_some() {
                        painter = painter.stroke();
                    }
                    painter = painter
                        .stroke_color(rgb(color))
                        .line_width((width * scale).max(0.7))
                        .begin_path();
                    ink = Some((color, width));
                }
                painter = painter.move_to(x(a.0), y(a.1)).line_to(x(b.0), y(b.1));
            }
            Mark::Dot(p, r, color) => {
                if ink.take().is_some() {
                    painter = painter.stroke();
                }
                painter = painter
                    .fill_color(rgb(color))
                    .begin_path()
                    .arc(
                        x(p.0),
                        y(p.1),
                        (r * scale).max(0.6),
                        0.,
                        std::f32::consts::TAU,
                    )
                    .fill();
            }
        }
    }
    if ink.is_some() {
        painter = painter.stroke();
    }
    painter
}

#[cfg(test)]
mod tests {
    use super::*;
    use geometry::V;
    use nsh_core::canvas::{CanvasOp, Num::Const, PathOp};
    #[test]
    fn same_ink_segments_share_a_stroke_without_joining_disjoint_lines() {
        let lines = [
            Mark::Line(V(0., 0.), V(3., 1.), 0x123456, 1.),
            Mark::Line(V(7., 2.), V(10., 4.), 0x123456, 1.),
        ];
        // 10 x 4 in a square viewport: scale by two and center vertically.
        let ops = paint(&lines, (10, 4), (20., 20.)).finish().ops;
        let mut paths = vec![];
        let mut current = vec![];
        for op in ops.iter() {
            match op {
                CanvasOp::BeginPath => current.clear(),
                CanvasOp::Path(path) => current.push(path.clone()),
                CanvasOp::Stroke(None) => paths.push(current.clone()),
                _ => {}
            }
        }
        assert_eq!(
            paths,
            [vec![
                PathOp::MoveTo(Const(0.), Const(6.)),
                PathOp::LineTo(Const(6.), Const(8.)),
                PathOp::MoveTo(Const(14.), Const(10.)),
                PathOp::LineTo(Const(20.), Const(14.)),
            ]]
        );
    }
}
