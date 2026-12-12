//! Small monochrome line icons for the sidebar navigation.
//!
//! Every icon is drawn from simple geometry at runtime, so the application
//! ships no third-party icon assets and the glyphs always match the current
//! text colour.

use eframe::egui::{self, Color32, Pos2, Rect, Shape, Stroke, StrokeKind, Vec2};

use crate::app::Page;

const ICON_STROKE: f32 = 1.4;

struct Icon<'a> {
    painter: &'a egui::Painter,
    rect: Rect,
    stroke: Stroke,
}

impl<'a> Icon<'a> {
    fn new(painter: &'a egui::Painter, rect: Rect, color: Color32) -> Self {
        Self {
            painter,
            rect,
            stroke: Stroke::new(ICON_STROKE, color),
        }
    }

    /// Map a coordinate in the range -1..=1 to the icon box.
    fn point(&self, x: f32, y: f32) -> Pos2 {
        let half = self.rect.width() * 0.5;
        self.rect.center() + Vec2::new(x * half, y * half)
    }

    fn line(&self, x1: f32, y1: f32, x2: f32, y2: f32) {
        self.painter
            .line_segment([self.point(x1, y1), self.point(x2, y2)], self.stroke);
    }

    fn polyline(&self, points: &[(f32, f32)], closed: bool) {
        let mut shape: Vec<Pos2> = points.iter().map(|(x, y)| self.point(*x, *y)).collect();
        if closed && !shape.is_empty() {
            shape.push(shape[0]);
        }
        self.painter.add(Shape::line(shape, self.stroke));
    }

    fn circle(&self, x: f32, y: f32, radius: f32) {
        self.painter.circle_stroke(
            self.point(x, y),
            radius * self.rect.width() * 0.5,
            self.stroke,
        );
    }

    fn rounded_box(&self, min_x: f32, min_y: f32, max_x: f32, max_y: f32, radius: f32) {
        let min = self.point(min_x, min_y);
        let max = self.point(max_x, max_y);
        self.painter.rect_stroke(
            Rect::from_min_max(min, max),
            egui::CornerRadius::same((radius * self.rect.width()).round() as u8),
            self.stroke,
            StrokeKind::Middle,
        );
    }

    fn arc(&self, x: f32, y: f32, radius: f32, start: f32, end: f32) {
        let steps = 22;
        let mut points = Vec::with_capacity(steps + 1);
        for index in 0..=steps {
            let angle = start + (end - start) * index as f32 / steps as f32;
            points.push(self.point(x + radius * angle.cos(), y + radius * angle.sin()));
        }
        self.painter.add(Shape::line(points, self.stroke));
    }

    fn arrow_head(&self, tip: Pos2, direction: Vec2, size: f32) {
        let direction = direction.normalized();
        let length = size * self.rect.width() * 0.5;
        let base = tip - direction * length;
        let side = Vec2::new(-direction.y, direction.x) * (length * 0.62);
        self.painter.line_segment([tip, base + side], self.stroke);
        self.painter.line_segment([tip, base - side], self.stroke);
    }

    fn sparkle(&self, x: f32, y: f32, radius: f32) {
        let inner = radius * 0.24;
        let mut points = Vec::with_capacity(8);
        for index in 0..8 {
            let angle = index as f32 * std::f32::consts::TAU / 8.0;
            let length = if index % 2 == 0 { radius } else { inner };
            points.push((x + length * angle.cos(), y + length * angle.sin()));
        }
        self.polyline(&points, true);
    }
}

/// Paint the icon for one sidebar entry inside `rect`.
pub fn paint(painter: &egui::Painter, page: Page, rect: Rect, color: Color32) {
    let icon = Icon::new(painter, rect, color);
    match page {
        Page::Applications => {
            for (x, y) in [(-0.4, -0.4), (0.4, -0.4), (-0.4, 0.4), (0.4, 0.4)] {
                icon.rounded_box(x - 0.27, y - 0.27, x + 0.27, y + 0.27, 0.09);
            }
        }
        Page::Startup => {
            let start = (-53.0f32).to_radians();
            let end = 233.0f32.to_radians();
            icon.arc(0.0, 0.08, 0.56, start, end);
            icon.line(0.0, -0.88, 0.0, -0.08);
        }
        Page::Extensions => {
            // A plug: two pins, a small body and a cable.
            icon.line(-0.28, -0.85, -0.28, -0.48);
            icon.line(0.28, -0.85, 0.28, -0.48);
            icon.rounded_box(-0.52, -0.48, 0.52, 0.25, 0.13);
            icon.line(0.0, 0.25, 0.0, 0.82);
        }
        Page::Leftovers => {
            // A closed archive box.
            icon.rounded_box(-0.75, -0.7, 0.75, -0.36, 0.08);
            icon.rounded_box(-0.62, -0.36, 0.62, 0.72, 0.09);
            icon.line(-0.2, 0.02, 0.2, 0.02);
        }
        Page::Cleanup => {
            icon.sparkle(-0.16, 0.14, 0.74);
            icon.sparkle(0.56, -0.55, 0.3);
            icon.sparkle(0.58, 0.55, 0.17);
        }
        Page::Updates => {
            let start = (-78.0f32).to_radians();
            let end = 218.0f32.to_radians();
            icon.arc(0.0, 0.0, 0.62, start, end);
            let tip = icon.point(0.62 * end.cos(), 0.62 * end.sin());
            let direction = Vec2::new(-end.sin(), end.cos());
            icon.arrow_head(tip, direction, 0.42);
        }
        Page::History => {
            icon.circle(0.0, 0.0, 0.64);
            icon.line(0.0, 0.0, 0.0, -0.38);
            icon.line(0.0, 0.0, 0.31, 0.12);
        }
        Page::Settings => {
            for (y, knob) in [(-0.52f32, -0.25f32), (0.0, 0.33), (0.52, -0.06)] {
                icon.line(-0.75, y, knob - 0.17, y);
                icon.line(knob + 0.17, y, 0.75, y);
                icon.circle(knob, y, 0.15);
            }
        }
    }
}
