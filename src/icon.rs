use crate::model::View;
use cairo::{
    Context, FillRule, FontSlant, FontWeight, Format, ImageSurface, LineJoin, LinearGradient,
};
use std::f64::consts::FRAC_PI_2;

fn rounded_rect(ctx: &Context, x: f64, y: f64, w: f64, h: f64, radius: f64) {
    ctx.new_sub_path();
    for (index, (cx, cy)) in [
        (x + w - radius, y + radius),
        (x + w - radius, y + h - radius),
        (x + radius, y + h - radius),
        (x + radius, y + radius),
    ]
    .into_iter()
    .enumerate()
    {
        let angle = index as f64 * FRAC_PI_2;
        ctx.arc(cx, cy, radius, angle - FRAC_PI_2, angle);
    }
    ctx.close_path();
}

// Build a single silhouette in a 24-unit square. Even-odd fill cuts the
// wheel, keys and buttons out of the same path as the body.
fn silhouette(ctx: &Context, kind: &str) {
    ctx.set_fill_rule(FillRule::EvenOdd);
    match kind {
        "mouse" => {
            rounded_rect(ctx, 4., 1., 16., 22., 8.);
            rounded_rect(ctx, 10.65, 4., 2.7, 6., 1.35);
        }
        "headset" => {
            ctx.move_to(1., 16.);
            ctx.line_to(1., 12.);
            ctx.curve_to(1., -2.67, 23., -2.67, 23., 12.);
            ctx.line_to(23., 16.);
            ctx.curve_to(23., 20., 20., 22., 17., 22.);
            ctx.line_to(16., 22.);
            ctx.curve_to(14.8, 22., 14.5, 21., 14.5, 20.);
            ctx.line_to(14.5, 13.);
            ctx.curve_to(14.5, 11.8, 15.2, 11., 16.5, 11.);
            ctx.line_to(19.8, 11.);
            ctx.curve_to(18.6, 1.8, 5.4, 1.8, 4.2, 11.);
            ctx.line_to(7.5, 11.);
            ctx.curve_to(8.8, 11., 9.5, 11.8, 9.5, 13.);
            ctx.line_to(9.5, 20.);
            ctx.curve_to(9.5, 21., 9.2, 22., 8., 22.);
            ctx.line_to(7., 22.);
            ctx.curve_to(4., 22., 1., 20., 1., 16.);
            ctx.close_path();
        }
        "keyboard" => {
            rounded_rect(ctx, 0.5, 4., 23., 16., 2.);
            for y in [7., 11.] {
                for i in 0..5 {
                    ctx.rectangle(3. + i as f64 * 4., y, 2., 2.);
                }
            }
            rounded_rect(ctx, 6., 15., 12., 2., 0.8);
        }
        "controller" => {
            ctx.move_to(7., 5.);
            ctx.line_to(17., 5.);
            ctx.curve_to(21., 5., 22., 10., 23., 17.);
            ctx.curve_to(23.5, 21., 20., 22., 16., 17.);
            ctx.line_to(8., 17.);
            ctx.curve_to(4., 22., 0.5, 21., 1., 17.);
            ctx.curve_to(2., 10., 3., 5., 7., 5.);
            ctx.close_path();
            ctx.move_to(6., 8.);
            for (x, y) in [
                (8., 8.),
                (8., 10.),
                (10., 10.),
                (10., 12.),
                (8., 12.),
                (8., 14.),
                (6., 14.),
                (6., 12.),
                (4., 12.),
                (4., 10.),
                (6., 10.),
            ] {
                ctx.line_to(x, y);
            }
            ctx.close_path();
            for (x, y) in [(15., 12.), (18., 9.5)] {
                rounded_rect(ctx, x - 1.3, y - 1.3, 2.6, 2.6, 1.3);
            }
        }
        _ => {
            rounded_rect(ctx, 5., 4., 14., 19., 2.);
            rounded_rect(ctx, 9., 1., 6., 2., 0.7);
        }
    }
}

fn overlay(ctx: &Context, size: f64, level: u8) {
    let text = level.to_string();
    ctx.identity_matrix();
    ctx.select_font_face("DejaVu Sans", FontSlant::Normal, FontWeight::Bold);
    ctx.set_font_size(100.);
    let bounds = ctx.text_extents(&text).unwrap();
    let height = (size * 0.41).round();
    let width = (bounds.width() * height / bounds.height()).min(size - 4.);
    ctx.translate(
        ((size - width) / 2.).round(),
        ((size - height) / 2.).round(),
    );
    ctx.scale(width / bounds.width(), height / bounds.height());
    ctx.move_to(-bounds.x_bearing(), -bounds.y_bearing());
    ctx.text_path(&text);
    // Stroke in output pixels. The white fill covers the inner half.
    ctx.identity_matrix();
    ctx.set_line_join(LineJoin::Round);
    ctx.set_line_width(4.);
    ctx.set_source_rgb(0.035, 0.045, 0.055);
    ctx.stroke_preserve().unwrap();
    ctx.set_source_rgb(1., 1., 1.);
    ctx.fill().unwrap();
}

pub fn render(view: &View, size: u32) -> Vec<u8> {
    let mut surface = ImageSurface::create(Format::ARgb32, size as i32, size as i32).unwrap();
    let ctx = Context::new(&surface).unwrap();
    let scale = size as f64 / 24.;
    ctx.scale(scale, scale);
    silhouette(&ctx, &view.kind);
    let (_, top, _, bottom) = ctx.path_extents().unwrap();
    let color = view.color;
    let r = (color >> 16) as f64 / 255.;
    let g = ((color >> 8) & 255) as f64 / 255.;
    let b = (color & 255) as f64 / 255.;
    if view.battery == Some(0) {
        // Keep the selected warning or charging hue visible even at zero.
        ctx.set_source_rgba(r, g, b, 0.5);
    } else if let Some(level) = view.battery {
        let fill = LinearGradient::new(0., bottom, 0., top);
        // Keep a nonzero reading visible on small panels.
        let edge = (level as f64 / 100.).max(1. / ((bottom - top) * scale));
        fill.add_color_stop_rgb(edge, r, g, b);
        fill.add_color_stop_rgb(edge, 0.50, 0.54, 0.59);
        ctx.set_source(&fill).unwrap();
    } else {
        ctx.set_source_rgb(r, g, b);
    }
    ctx.fill().unwrap();
    if view.digits
        && let Some(level) = view.battery
    {
        overlay(&ctx, size as f64, level);
    }
    drop(ctx);
    // Both GTK and the tray adapter consume premultiplied RGBA.
    let mut pixels = surface.data().unwrap().to_vec();
    for p in pixels.chunks_exact_mut(4) {
        let [a, r, g, b] = u32::from_ne_bytes(p.try_into().unwrap()).to_be_bytes();
        p.copy_from_slice(&[r, g, b, a]);
    }
    pixels
}
