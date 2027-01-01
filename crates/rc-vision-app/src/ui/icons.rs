use egui::{Color32, Painter, Rect, Stroke, pos2, vec2};
use rc_vision_core::LayoutPreset;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    BrandMark,
    Live,
    Devices,
    Settings,
    SidebarToggle,
    Discover,
    Plus,
    Camera,
    Close,
    StarOutline,
    StarFilled,
    Play,
    Record,
    Stop,
    Snapshot,
    AudioOn,
    AudioOff,
    Maximize,
    Restore,
    Fullscreen,
    ExitFullscreen,
    Refresh,
    Trash,
    Edit,
    Shield,
    Sun,
    Moon,
    Monitor,
    Folder,
    Upload,
    Download,
    ZoomIn,
    ZoomOut,
    Lock,
}

/// Draw a razor-sharp procedural vector icon centered inside `rect`.
pub fn draw_icon(painter: &Painter, rect: Rect, icon: Icon, color: Color32) {
    let c = rect.center();
    let s = rect.width().min(rect.height()) * 0.42;
    let stroke = Stroke::new(
        (rect.width().min(rect.height()) * 0.085).clamp(1.25, 2.0),
        color,
    );

    match icon {
        Icon::BrandMark => {
            painter.circle_stroke(c, s * 0.92, Stroke::new(2.0, color));
            painter.circle_stroke(c, s * 0.48, Stroke::new(1.4, color));
            painter.circle_filled(c, s * 0.22, color);
            let dot = pos2(c.x + s * 0.78, c.y - s * 0.78);
            painter.circle_filled(dot, s * 0.20, Color32::from_rgb(239, 68, 68));
        }
        Icon::Live => {
            let box_r = Rect::from_center_size(c, vec2(s * 1.85, s * 1.45));
            painter.rect_stroke(box_r, 2.5, stroke, egui::StrokeKind::Middle);
            let gap = s * 0.08;
            let q = s * 0.34;
            painter.line_segment(
                [pos2(c.x, box_r.min.y + gap), pos2(c.x, box_r.max.y - gap)],
                stroke,
            );
            painter.line_segment(
                [pos2(box_r.min.x + gap, c.y), pos2(box_r.max.x - gap, c.y)],
                stroke,
            );
            painter.circle_filled(
                pos2(box_r.min.x + q + 1.0, box_r.min.y + q + 0.5),
                s * 0.14,
                color,
            );
        }
        Icon::Devices => {
            // Stacked rack / NVR bars
            for dy in [-0.52f32, 0.0, 0.52] {
                let row = Rect::from_center_size(pos2(c.x, c.y + s * dy), vec2(s * 1.75, s * 0.36));
                painter.rect_stroke(row, 1.5, stroke, egui::StrokeKind::Middle);
                painter.circle_filled(pos2(row.min.x + s * 0.24, row.center().y), s * 0.08, color);
            }
        }
        Icon::Settings => {
            painter.circle_stroke(c, s * 0.42, stroke);
            painter.circle_stroke(c, s * 0.80, Stroke::new(stroke.width * 0.9, color));
            for i in 0..8 {
                let a = (i as f32) * std::f32::consts::FRAC_PI_4;
                let p0 = pos2(c.x + a.cos() * s * 0.72, c.y + a.sin() * s * 0.72);
                let p1 = pos2(c.x + a.cos() * s * 1.02, c.y + a.sin() * s * 1.02);
                painter.line_segment([p0, p1], stroke);
            }
        }
        Icon::SidebarToggle => {
            let box_r = Rect::from_center_size(c, vec2(s * 1.8, s * 1.45));
            painter.rect_stroke(box_r, 2.0, stroke, egui::StrokeKind::Middle);
            let split_x = box_r.min.x + box_r.width() * 0.36;
            painter.line_segment(
                [pos2(split_x, box_r.min.y), pos2(split_x, box_r.max.y)],
                stroke,
            );
        }
        Icon::Discover => {
            painter.circle_stroke(c, s * 0.92, stroke);
            painter.circle_stroke(c, s * 0.48, Stroke::new(stroke.width * 0.8, color));
            painter.circle_filled(c, s * 0.16, color);
            painter.line_segment([c, pos2(c.x + s * 0.65, c.y - s * 0.65)], stroke);
        }
        Icon::Plus => {
            painter.line_segment(
                [pos2(c.x - s * 0.78, c.y), pos2(c.x + s * 0.78, c.y)],
                stroke,
            );
            painter.line_segment(
                [pos2(c.x, c.y - s * 0.78), pos2(c.x, c.y + s * 0.78)],
                stroke,
            );
        }
        Icon::Camera => {
            let body = Rect::from_center_size(pos2(c.x - s * 0.22, c.y), vec2(s * 1.25, s * 0.95));
            painter.rect_stroke(body, 2.0, stroke, egui::StrokeKind::Middle);
            let lens = vec![
                pos2(body.max.x, c.y - s * 0.22),
                pos2(c.x + s * 0.92, c.y - s * 0.48),
                pos2(c.x + s * 0.92, c.y + s * 0.48),
                pos2(body.max.x, c.y + s * 0.22),
            ];
            painter.add(egui::Shape::closed_line(lens, stroke));
        }
        Icon::Close => {
            let d = s * 0.62;
            painter.line_segment([pos2(c.x - d, c.y - d), pos2(c.x + d, c.y + d)], stroke);
            painter.line_segment([pos2(c.x + d, c.y - d), pos2(c.x - d, c.y + d)], stroke);
        }
        Icon::StarOutline | Icon::StarFilled => {
            let mut pts = Vec::with_capacity(10);
            for i in 0..10 {
                let a = -std::f32::consts::FRAC_PI_2 + (i as f32) * std::f32::consts::PI / 5.0;
                let r = if i % 2 == 0 { s * 0.96 } else { s * 0.42 };
                pts.push(pos2(c.x + a.cos() * r, c.y + a.sin() * r));
            }
            if icon == Icon::StarFilled {
                painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
            } else {
                painter.add(egui::Shape::closed_line(pts, stroke));
            }
        }
        Icon::Play => {
            let pts = vec![
                pos2(c.x - s * 0.50, c.y - s * 0.72),
                pos2(c.x + s * 0.74, c.y),
                pos2(c.x - s * 0.50, c.y + s * 0.72),
            ];
            painter.add(egui::Shape::convex_polygon(pts, color, Stroke::NONE));
        }
        Icon::Record => {
            painter.circle_stroke(c, s * 0.82, stroke);
            painter.circle_filled(c, s * 0.44, color);
        }
        Icon::Stop => {
            let sq = Rect::from_center_size(c, vec2(s * 1.15, s * 1.15));
            painter.rect_filled(sq, 2.0, color);
        }
        Icon::Snapshot => {
            let body = Rect::from_center_size(pos2(c.x, c.y + s * 0.12), vec2(s * 1.85, s * 1.25));
            painter.rect_stroke(body, 2.0, stroke, egui::StrokeKind::Middle);
            let hump =
                Rect::from_center_size(pos2(c.x, body.min.y - s * 0.12), vec2(s * 0.7, s * 0.25));
            painter.rect_stroke(hump, 1.0, stroke, egui::StrokeKind::Middle);
            painter.circle_stroke(body.center(), s * 0.34, stroke);
        }
        Icon::AudioOn => {
            let cone = vec![
                pos2(c.x - s * 0.8, c.y - s * 0.3),
                pos2(c.x - s * 0.4, c.y - s * 0.3),
                pos2(c.x + s * 0.05, c.y - s * 0.72),
                pos2(c.x + s * 0.05, c.y + s * 0.72),
                pos2(c.x - s * 0.4, c.y + s * 0.3),
                pos2(c.x - s * 0.8, c.y + s * 0.3),
            ];
            painter.add(egui::Shape::convex_polygon(cone, color, Stroke::NONE));
            painter.line_segment(
                [
                    pos2(c.x + s * 0.40, c.y - s * 0.34),
                    pos2(c.x + s * 0.40, c.y + s * 0.34),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x + s * 0.76, c.y - s * 0.56),
                    pos2(c.x + s * 0.76, c.y + s * 0.56),
                ],
                stroke,
            );
        }
        Icon::AudioOff => {
            let cone = vec![
                pos2(c.x - s * 0.8, c.y - s * 0.3),
                pos2(c.x - s * 0.4, c.y - s * 0.3),
                pos2(c.x + s * 0.05, c.y - s * 0.72),
                pos2(c.x + s * 0.05, c.y + s * 0.72),
                pos2(c.x - s * 0.4, c.y + s * 0.3),
                pos2(c.x - s * 0.8, c.y + s * 0.3),
            ];
            painter.add(egui::Shape::convex_polygon(cone, color, Stroke::NONE));
            painter.line_segment(
                [
                    pos2(c.x + s * 0.34, c.y - s * 0.34),
                    pos2(c.x + s * 0.88, c.y + s * 0.34),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x + s * 0.88, c.y - s * 0.34),
                    pos2(c.x + s * 0.34, c.y + s * 0.34),
                ],
                stroke,
            );
        }
        Icon::Maximize | Icon::Fullscreen => {
            let d = s * 0.78;
            let k = s * 0.36;
            // 4 corners
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let corner = pos2(c.x + sx * d, c.y + sy * d);
                painter.line_segment([corner, pos2(corner.x - sx * k, corner.y)], stroke);
                painter.line_segment([corner, pos2(corner.x, corner.y - sy * k)], stroke);
            }
        }
        Icon::Restore | Icon::ExitFullscreen => {
            let d = s * 0.30;
            let k = s * 0.46;
            for (sx, sy) in [(-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)] {
                let corner = pos2(c.x + sx * d, c.y + sy * d);
                painter.line_segment([corner, pos2(corner.x + sx * k, corner.y)], stroke);
                painter.line_segment([corner, pos2(corner.x, corner.y + sy * k)], stroke);
            }
        }
        Icon::Refresh => {
            let steps = 14;
            let r = s * 0.76;
            let pts: Vec<_> = (0..steps)
                .map(|i| {
                    let a =
                        -0.35 + (i as f32 / (steps - 1) as f32) * (std::f32::consts::TAU * 0.78);
                    pos2(c.x + a.cos() * r, c.y + a.sin() * r)
                })
                .collect();
            painter.add(egui::Shape::line(pts, stroke));
            let tip = pos2(c.x + (-0.35f32).cos() * r, c.y + (-0.35f32).sin() * r);
            painter.line_segment([tip, pos2(tip.x - s * 0.42, tip.y - s * 0.12)], stroke);
            painter.line_segment([tip, pos2(tip.x + s * 0.05, tip.y - s * 0.44)], stroke);
        }
        Icon::Trash => {
            let body = Rect::from_center_size(pos2(c.x, c.y + s * 0.18), vec2(s * 1.15, s * 1.22));
            painter.rect_stroke(body, 1.5, stroke, egui::StrokeKind::Middle);
            painter.line_segment(
                [
                    pos2(c.x - s * 0.78, body.min.y - s * 0.12),
                    pos2(c.x + s * 0.78, body.min.y - s * 0.12),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x - s * 0.25, body.min.y - s * 0.34),
                    pos2(c.x + s * 0.25, body.min.y - s * 0.34),
                ],
                stroke,
            );
        }
        Icon::Edit => {
            painter.line_segment(
                [
                    pos2(c.x - s * 0.68, c.y + s * 0.68),
                    pos2(c.x + s * 0.68, c.y - s * 0.68),
                ],
                Stroke::new(stroke.width * 1.25, color),
            );
            painter.line_segment(
                [
                    pos2(c.x - s * 0.78, c.y + s * 0.80),
                    pos2(c.x - s * 0.36, c.y + s * 0.70),
                ],
                stroke,
            );
        }
        Icon::Shield => {
            let pts = vec![
                pos2(c.x, c.y - s * 0.92),
                pos2(c.x + s * 0.74, c.y - s * 0.56),
                pos2(c.x + s * 0.64, c.y + s * 0.22),
                pos2(c.x, c.y + s * 0.92),
                pos2(c.x - s * 0.64, c.y + s * 0.22),
                pos2(c.x - s * 0.74, c.y - s * 0.56),
            ];
            painter.add(egui::Shape::closed_line(pts, stroke));
            painter.line_segment(
                [
                    pos2(c.x - s * 0.26, c.y + s * 0.04),
                    pos2(c.x - s * 0.04, c.y + s * 0.26),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x - s * 0.04, c.y + s * 0.26),
                    pos2(c.x + s * 0.34, c.y - s * 0.22),
                ],
                stroke,
            );
        }
        Icon::Sun => {
            painter.circle_stroke(c, s * 0.42, stroke);
            for i in 0..8 {
                let a = (i as f32) * std::f32::consts::FRAC_PI_4;
                painter.line_segment(
                    [
                        pos2(c.x + a.cos() * s * 0.66, c.y + a.sin() * s * 0.66),
                        pos2(c.x + a.cos() * s * 0.94, c.y + a.sin() * s * 0.94),
                    ],
                    stroke,
                );
            }
        }
        Icon::Moon => {
            // Pure vector crescent outline so it renders cleanly on any background.
            let r_outer = s * 0.78;
            let outer_pts: Vec<_> = (0..=14)
                .map(|i| {
                    let a = 0.65 + (i as f32 / 14.0) * (std::f32::consts::TAU * 0.66);
                    pos2(c.x + a.cos() * r_outer, c.y + a.sin() * r_outer)
                })
                .collect();
            let inner_c = pos2(c.x + s * 0.34, c.y - s * 0.24);
            let r_inner = s * 0.60;
            let inner_pts: Vec<_> = (0..=10)
                .map(|i| {
                    let a = 3.62 - (i as f32 / 10.0) * 2.58;
                    pos2(inner_c.x + a.cos() * r_inner, inner_c.y + a.sin() * r_inner)
                })
                .collect();
            painter.add(egui::Shape::line(outer_pts, stroke));
            painter.add(egui::Shape::line(inner_pts, stroke));
        }
        Icon::Monitor => {
            let scr = Rect::from_center_size(pos2(c.x, c.y - s * 0.14), vec2(s * 1.82, s * 1.22));
            painter.rect_stroke(scr, 2.0, stroke, egui::StrokeKind::Middle);
            painter.line_segment([pos2(c.x, scr.max.y), pos2(c.x, c.y + s * 0.78)], stroke);
            painter.line_segment(
                [
                    pos2(c.x - s * 0.46, c.y + s * 0.78),
                    pos2(c.x + s * 0.46, c.y + s * 0.78),
                ],
                stroke,
            );
        }
        Icon::Folder => {
            // Crisp closed rounded folder silhouette with integrated top-left tab.
            let x0 = c.x - s * 0.88;
            let x1 = c.x + s * 0.88;
            let y0 = c.y - s * 0.60;
            let y_bar = c.y - s * 0.30;
            let y1 = c.y + s * 0.62;
            let pts = vec![
                pos2(x0, y1),
                pos2(x0, y0),
                pos2(c.x - s * 0.16, y0),
                pos2(c.x + s * 0.04, y_bar),
                pos2(x1, y_bar),
                pos2(x1, y1),
            ];
            painter.add(egui::Shape::closed_line(pts, stroke));
        }
        Icon::Upload => {
            painter.line_segment(
                [pos2(c.x, c.y + s * 0.36), pos2(c.x, c.y - s * 0.74)],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x, c.y - s * 0.74),
                    pos2(c.x - s * 0.42, c.y - s * 0.30),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x, c.y - s * 0.74),
                    pos2(c.x + s * 0.42, c.y - s * 0.30),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x - s * 0.74, c.y + s * 0.68),
                    pos2(c.x + s * 0.74, c.y + s * 0.68),
                ],
                stroke,
            );
        }
        Icon::Download => {
            painter.line_segment(
                [pos2(c.x, c.y - s * 0.74), pos2(c.x, c.y + s * 0.36)],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x, c.y + s * 0.36),
                    pos2(c.x - s * 0.42, c.y - s * 0.08),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x, c.y + s * 0.36),
                    pos2(c.x + s * 0.42, c.y - s * 0.08),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x - s * 0.74, c.y + s * 0.68),
                    pos2(c.x + s * 0.74, c.y + s * 0.68),
                ],
                stroke,
            );
        }
        Icon::ZoomIn => {
            painter.circle_stroke(pos2(c.x - s * 0.14, c.y - s * 0.14), s * 0.56, stroke);
            painter.line_segment(
                [
                    pos2(c.x + s * 0.28, c.y + s * 0.28),
                    pos2(c.x + s * 0.80, c.y + s * 0.80),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x - s * 0.36, c.y - s * 0.14),
                    pos2(c.x + s * 0.08, c.y - s * 0.14),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x - s * 0.14, c.y - s * 0.36),
                    pos2(c.x - s * 0.14, c.y + s * 0.08),
                ],
                stroke,
            );
        }
        Icon::ZoomOut => {
            painter.circle_stroke(pos2(c.x - s * 0.14, c.y - s * 0.14), s * 0.56, stroke);
            painter.line_segment(
                [
                    pos2(c.x + s * 0.28, c.y + s * 0.28),
                    pos2(c.x + s * 0.80, c.y + s * 0.80),
                ],
                stroke,
            );
            painter.line_segment(
                [
                    pos2(c.x - s * 0.36, c.y - s * 0.14),
                    pos2(c.x + s * 0.08, c.y - s * 0.14),
                ],
                stroke,
            );
        }
        Icon::Lock => {
            let body = Rect::from_center_size(pos2(c.x, c.y + s * 0.24), vec2(s * 1.32, s * 1.02));
            painter.rect_stroke(body, 2.0, stroke, egui::StrokeKind::Middle);
            painter.circle_stroke(pos2(c.x, body.min.y - s * 0.16), s * 0.38, stroke);
        }
    }
}

/// Draw a miniature schematic icon representing a Live View split layout preset.
pub fn draw_layout_glyph(painter: &Painter, rect: Rect, preset: LayoutPreset, color: Color32) {
    let inner = rect.shrink(2.0);
    let g = 1.6;
    let stroke = Stroke::new(1.1, color);
    let cell = |r: Rect| {
        painter.rect_stroke(r, 1.0, stroke, egui::StrokeKind::Inside);
    };

    match preset {
        LayoutPreset::Single1x1 => cell(inner),
        LayoutPreset::Grid2x2 => {
            let w = (inner.width() - g) / 2.0;
            let h = (inner.height() - g) / 2.0;
            for r in 0..2 {
                for c in 0..2 {
                    cell(Rect::from_min_size(
                        pos2(
                            inner.min.x + c as f32 * (w + g),
                            inner.min.y + r as f32 * (h + g),
                        ),
                        vec2(w, h),
                    ));
                }
            }
        }
        LayoutPreset::Grid3x3 => {
            let w = (inner.width() - g * 2.0) / 3.0;
            let h = (inner.height() - g * 2.0) / 3.0;
            for r in 0..3 {
                for c in 0..3 {
                    cell(Rect::from_min_size(
                        pos2(
                            inner.min.x + c as f32 * (w + g),
                            inner.min.y + r as f32 * (h + g),
                        ),
                        vec2(w, h),
                    ));
                }
            }
        }
        LayoutPreset::Grid4x4 => {
            let w = (inner.width() - g * 3.0) / 4.0;
            let h = (inner.height() - g * 3.0) / 4.0;
            for r in 0..4 {
                for c in 0..4 {
                    painter.rect_filled(
                        Rect::from_min_size(
                            pos2(
                                inner.min.x + c as f32 * (w + g),
                                inner.min.y + r as f32 * (h + g),
                            ),
                            vec2(w, h),
                        ),
                        0.5,
                        color,
                    );
                }
            }
        }
        LayoutPreset::Focus1Plus5 => {
            let w = (inner.width() - g * 2.0) / 3.0;
            let h = (inner.height() - g * 2.0) / 3.0;
            cell(Rect::from_min_size(
                inner.min,
                vec2(w * 2.0 + g, h * 2.0 + g),
            ));
            cell(Rect::from_min_size(
                pos2(inner.min.x + (w + g) * 2.0, inner.min.y),
                vec2(w, h),
            ));
            cell(Rect::from_min_size(
                pos2(inner.min.x + (w + g) * 2.0, inner.min.y + h + g),
                vec2(w, h),
            ));
            for c in 0..3 {
                cell(Rect::from_min_size(
                    pos2(
                        inner.min.x + c as f32 * (w + g),
                        inner.min.y + (h + g) * 2.0,
                    ),
                    vec2(w, h),
                ));
            }
        }
        LayoutPreset::Focus1Plus7 | LayoutPreset::Custom { .. } => {
            let w = (inner.width() - g * 3.0) / 4.0;
            let h = (inner.height() - g * 3.0) / 4.0;
            cell(Rect::from_min_size(
                inner.min,
                vec2(w * 3.0 + g * 2.0, h * 3.0 + g * 2.0),
            ));
            for r in 0..3 {
                cell(Rect::from_min_size(
                    pos2(
                        inner.min.x + (w + g) * 3.0,
                        inner.min.y + r as f32 * (h + g),
                    ),
                    vec2(w, h),
                ));
            }
            for c in 0..4 {
                cell(Rect::from_min_size(
                    pos2(
                        inner.min.x + c as f32 * (w + g),
                        inner.min.y + (h + g) * 3.0,
                    ),
                    vec2(w, h),
                ));
            }
        }
    }
}
