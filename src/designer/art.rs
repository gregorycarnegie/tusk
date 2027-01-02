//! Static card artwork shared by the preview and the Net2 PNG renderer.
use std::cell::RefCell;

use wasm_bindgen::JsCast;
use web_sys::{
    CanvasRenderingContext2d as Context, CanvasWindingRule, HtmlCanvasElement, HtmlImageElement,
    Path2d,
};

use crate::designer::corners::Corners;
use crate::designer::design::{Kind, Layer};
use crate::designer::lsystem::{self, Command};

pub const ANGLE: &str = "TuskRotation";
pub const CLIP: &str = "TuskClip";
pub const INSET: &str = "TuskClipInset";
pub const FILL: &str = "TuskFill";
pub const SECONDARY: &str = "TuskSecondaryColour";
pub const DIRECTION: &str = "TuskGradientAngle";
pub const TILE: &str = "TuskPatternSize";
pub const FILL_RULE: &str = "TuskFillRule";
pub const ATTRIBUTES: [&str; 8] = [
    ANGLE, CLIP, INSET, FILL, SECONDARY, DIRECTION, TILE, FILL_RULE,
];
pub const FRACTAL_FIELDS: [&str; 6] = [
    "TuskAxiom",
    "TuskRules",
    "TuskDrawSymbols",
    "TuskTurnAngle",
    "TuskIterations",
    "TuskStrokeWidth",
];
pub const FRACTAL_DEFAULTS: [&str; 6] = ["F--F--F", "F=F+F--F+F", "F", "60", "3", "0.25"];

const DRAW_ERROR: &str = "Could not render the card artwork.";
/// Long side of exported images: a whole card at 300 dpi, which keeps LZW TIFFs well under 32 MB.
pub const MAX_EXPORT_PIXELS: f64 = 1200.0;

struct FractalPath {
    source: [String; 6],
    path: Path2d,
    min: [f64; 2],
    max: [f64; 2],
    width: f64,
    closed: bool,
}

thread_local! {
    // Adjacent copies in a repeat share the same compiled path.
    static FRACTAL_PATH: RefCell<Option<FractalPath>> = const { RefCell::new(None) };
}

fn with_fractal<T>(
    source: [String; 6],
    use_path: impl FnOnce(&FractalPath) -> T,
) -> Result<T, String> {
    FRACTAL_PATH.with_borrow_mut(|cache| {
        if let Some(fractal) = cache.as_ref().filter(|fractal| fractal.source == source) {
            return Ok(use_path(fractal));
        }
        let [axiom, rules, draw, angle, depth, stroke] = &source;
        let angle = angle.parse().map_err(|_| "Enter a turn angle.")?;
        let iterations = depth
            .parse()
            .map_err(|_| "Enter a whole number of iterations.")?;
        let width = stroke
            .parse::<f64>()
            .ok()
            .filter(|width| (0.05..=5.0).contains(width))
            .ok_or("Enter a stroke width between 0.05 and 5 mm.")?;
        let drawing = lsystem::draw(axiom, rules, draw.trim(), angle, iterations)?;
        let path = Path2d::new().map_err(|_| DRAW_ERROR)?;
        for command in drawing.commands {
            match command {
                Command::Move([x, y]) => path.move_to(x, y),
                Command::Line([x, y]) => path.line_to(x, y),
            }
        }
        let fractal = cache.insert(FractalPath {
            source,
            path,
            min: drawing.min,
            max: drawing.max,
            width,
            closed: drawing.closed,
        });
        Ok(use_path(fractal))
    })
}

pub fn validate_fractal(source: [String; 6]) -> Result<(), String> {
    with_fractal(source, |_| ())
}

/// Whether this fractal's path is closed, so it can take a fill.
pub fn fractal_encloses(layer: &Layer) -> bool {
    with_fractal(FRACTAL_FIELDS.map(|name| layer.art(name)), |fractal| {
        fractal.closed
    })
    .unwrap_or(false)
}

fn fill_rule(layer: &Layer) -> Option<CanvasWindingRule> {
    match layer.art(FILL_RULE).as_str() {
        "evenodd" => Some(CanvasWindingRule::Evenodd),
        "nonzero" => Some(CanvasWindingRule::Nonzero),
        _ => None,
    }
}

fn paint_fractal(ctx: &Context, layer: &Layer, w: f64, h: f64) -> Result<(), &'static str> {
    with_fractal(FRACTAL_FIELDS.map(|name| layer.art(name)), |fractal| {
        let [x, y] = fractal.min;
        let [right, bottom] = fractal.max;
        let (span_x, span_y) = (right - x, bottom - y);
        let stroke = fractal.width.min(w.min(h) / 2.0);
        let scale = ((w - stroke) / span_x).min((h - stroke) / span_y);
        let (dx, dy) = (
            (w - scale * span_x) / 2.0 - x * scale,
            (h - scale * span_y) / 2.0 - y * scale,
        );
        if let Some(rule) = fill_rule(layer).filter(|_| fractal.closed) {
            ctx.save();
            ctx.translate(dx, dy).map_err(|_| DRAW_ERROR)?;
            ctx.scale(scale, scale).map_err(|_| DRAW_ERROR)?;
            ctx.clip_with_path_2d_and_winding(&fractal.path, rule);
            // The clip stays put while the fill goes back to layer millimetres.
            ctx.scale(1.0 / scale, 1.0 / scale)
                .map_err(|_| DRAW_ERROR)?;
            ctx.translate(-dx, -dy).map_err(|_| DRAW_ERROR)?;
            match Fill::of(layer) {
                Fill::Solid => {
                    ctx.set_fill_style_str(&colour(argb(&layer.art(SECONDARY), 0xff2070b0)));
                    ctx.fill_rect(0.0, 0.0, w, h);
                }
                fill => fill.paint(ctx, layer, w, h)?,
            }
            ctx.restore();
        }
        ctx.translate(dx, dy).map_err(|_| DRAW_ERROR)?;
        ctx.scale(scale, scale).map_err(|_| DRAW_ERROR)?;
        ctx.set_line_width(stroke / scale);
        ctx.set_line_cap("round");
        ctx.set_line_join("round");
        ctx.set_stroke_style_str(&colour(argb(&layer.get("ForeColour"), 0xff000000)));
        ctx.stroke_with_path(&fractal.path);
        Ok(())
    })
    .map_err(|_| "Could not draw this L-system.")?
}

pub fn argb(value: &str, default: u32) -> u32 {
    value.parse::<i32>().map_or(default, |value| value as u32)
}

pub fn colour(value: u32) -> String {
    format!("#{:08x}", value.rotate_left(8))
}

pub fn font_size(layer: &Layer) -> f64 {
    layer
        .get("FontSize")
        .parse::<f64>()
        .ok()
        .filter(|size| (0.01..=300.0).contains(size))
        .unwrap_or(10.0)
}

pub fn font_family(layer: &Layer) -> String {
    let font = layer.get("FontName").replace(['"', '\\', '\n', '\r'], " ");
    format!("\"{font}\", Arial, sans-serif")
}

pub fn flag(layer: &Layer, name: &str, on: &'static str) -> &'static str {
    if layer.get(name).eq_ignore_ascii_case("true") {
        on
    } else {
        "normal"
    }
}

pub fn number(
    layer: &Layer,
    name: &str,
    range: std::ops::RangeInclusive<f64>,
    default: f64,
) -> f64 {
    layer
        .art(name)
        .parse()
        .ok()
        .filter(|n| range.contains(n))
        .unwrap_or(default)
}

pub fn rotation(layer: &Layer) -> f64 {
    number(layer, ANGLE, -360.0..=360.0, 0.0) % 360.0
}

pub fn rotate([x, y]: [f64; 2], angle: f64) -> [f64; 2] {
    let (sin, cos) = angle.to_radians().sin_cos();
    [x * cos - y * sin, x * sin + y * cos]
}

pub fn rotated_bounds([x, y, w, h]: [f64; 4], angle: f64) -> [f64; 4] {
    let [a, b] = rotate([1.0, 0.0], angle).map(f64::abs);
    let (width, height) = (w * a + h * b, w * b + h * a);
    [x + (w - width) / 2.0, y + (h - height) / 2.0, width, height]
}

#[derive(Clone, Copy)]
pub enum Shape {
    Rectangle,
    Ellipse,
    Polygon(&'static [(f64, f64)]),
}

impl Shape {
    pub fn parse(name: &str) -> Option<Self> {
        Some(match name {
            "Rectangle" => Self::Rectangle,
            "Ellipse" => Self::Ellipse,
            "Triangle" => Self::Polygon(&[(0.5, 0.0), (1.0, 1.0), (0.0, 1.0)]),
            "Diamond" => Self::Polygon(&[(0.5, 0.0), (1.0, 0.5), (0.5, 1.0), (0.0, 0.5)]),
            "Hexagon" => Self::Polygon(&[
                (0.25, 0.0),
                (0.75, 0.0),
                (1.0, 0.5),
                (0.75, 1.0),
                (0.25, 1.0),
                (0.0, 0.5),
            ]),
            "Star" => Self::Polygon(&[
                (0.5, 0.0),
                (0.62, 0.35),
                (1.0, 0.38),
                (0.71, 0.61),
                (0.81, 1.0),
                (0.5, 0.77),
                (0.19, 1.0),
                (0.29, 0.61),
                (0.0, 0.38),
                (0.38, 0.35),
            ]),
            _ => return None,
        })
    }

    pub fn path(self, ctx: &Context, w: f64, h: f64, inset: f64) -> Result<(), &'static str> {
        let (x, y) = (w * inset, h * inset);
        let (w, h) = (w * (1.0 - 2.0 * inset), h * (1.0 - 2.0 * inset));
        ctx.begin_path();
        match self {
            Self::Rectangle => ctx.rect(x, y, w, h),
            Self::Ellipse => ctx
                .ellipse(
                    x + w / 2.0,
                    y + h / 2.0,
                    w / 2.0,
                    h / 2.0,
                    0.0,
                    0.0,
                    std::f64::consts::TAU,
                )
                .map_err(|_| DRAW_ERROR)?,
            Self::Polygon(points) => {
                ctx.move_to(x + points[0].0 * w, y + points[0].1 * h);
                for &(px, py) in &points[1..] {
                    ctx.line_to(x + px * w, y + py * h);
                }
                ctx.close_path();
            }
        }
        Ok(())
    }

    pub fn css(self, inset: f64) -> String {
        let gap = inset * 100.0;
        match self {
            Self::Rectangle => format!("inset({gap}%)"),
            Self::Ellipse => {
                let radius = 50.0 - gap;
                format!("ellipse({radius}% {radius}%)")
            }
            Self::Polygon(points) => {
                let span = 100.0 - 2.0 * gap;
                let points: Vec<_> = points
                    .iter()
                    .map(|(x, y)| format!("{}% {}%", gap + x * span, gap + y * span))
                    .collect();
                format!("polygon({})", points.join(", "))
            }
        }
    }
}

pub fn clip(layer: &Layer) -> Option<(Shape, f64)> {
    Some((
        Shape::parse(&layer.art(CLIP))?,
        number(layer, INSET, 0.0..=49.0, 0.0) / 100.0,
    ))
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Fill {
    Solid,
    Linear,
    Radial,
    Stripes,
    Dots,
    Checker,
}

impl Fill {
    pub fn of(layer: &Layer) -> Self {
        match layer.art(FILL).as_str() {
            "linear" => Self::Linear,
            "radial" => Self::Radial,
            "stripes" => Self::Stripes,
            "dots" => Self::Dots,
            "checker" => Self::Checker,
            _ => Self::Solid,
        }
    }

    pub fn is_pattern(self) -> bool {
        matches!(self, Self::Stripes | Self::Dots | Self::Checker)
    }

    fn paint(self, ctx: &Context, layer: &Layer, w: f64, h: f64) -> Result<(), &'static str> {
        let background = layer.kind() == Kind::Card;
        let first = colour(argb(
            &layer.get("ForeColour"),
            if background { u32::MAX } else { 0 },
        ));
        let second = colour(argb(&layer.art(SECONDARY), 0xff2070b0));
        match self {
            Self::Solid => ctx.set_fill_style_str(&first),
            Self::Linear | Self::Radial => {
                let gradient = if self == Self::Linear {
                    let [dx, dy] =
                        rotate([1.0, 0.0], number(layer, DIRECTION, -360.0..=360.0, 0.0));
                    let span = (w * dx.abs() + h * dy.abs()) / 2.0;
                    ctx.create_linear_gradient(
                        w / 2.0 - dx * span,
                        h / 2.0 - dy * span,
                        w / 2.0 + dx * span,
                        h / 2.0 + dy * span,
                    )
                } else {
                    ctx.create_radial_gradient(
                        w / 2.0,
                        h / 2.0,
                        0.0,
                        w / 2.0,
                        h / 2.0,
                        w.hypot(h) / 2.0,
                    )
                    .map_err(|_| DRAW_ERROR)?
                };
                gradient
                    .add_color_stop(0.0, &first)
                    .map_err(|_| DRAW_ERROR)?;
                gradient
                    .add_color_stop(1.0, &second)
                    .map_err(|_| DRAW_ERROR)?;
                ctx.set_fill_style_canvas_gradient(&gradient);
            }
            Self::Stripes | Self::Dots | Self::Checker => {
                let (tile, brush) = canvas(32, 32)?;
                brush.set_fill_style_str(&first);
                brush.fill_rect(0.0, 0.0, 32.0, 32.0);
                brush.set_fill_style_str(&second);
                match self {
                    Self::Stripes => brush.fill_rect(0.0, 0.0, 16.0, 32.0),
                    Self::Dots => {
                        brush
                            .arc(16.0, 16.0, 8.0, 0.0, std::f64::consts::TAU)
                            .map_err(|_| DRAW_ERROR)?;
                        brush.fill();
                    }
                    Self::Checker => {
                        brush.fill_rect(0.0, 0.0, 16.0, 16.0);
                        brush.fill_rect(16.0, 16.0, 16.0, 16.0);
                    }
                    _ => unreachable!(),
                }
                let pattern = ctx
                    .create_pattern_with_html_canvas_element(&tile, "repeat")
                    .map_err(|_| DRAW_ERROR)?
                    .ok_or(DRAW_ERROR)?;
                let scale = number(layer, TILE, 0.5..=50.0, 4.0) / 32.0;
                ctx.save();
                ctx.scale(scale, scale).map_err(|_| DRAW_ERROR)?;
                ctx.set_fill_style_canvas_pattern(&pattern);
                ctx.fill_rect(0.0, 0.0, w / scale, h / scale);
                ctx.restore();
                return Ok(());
            }
        }
        ctx.fill_rect(0.0, 0.0, w, h);
        Ok(())
    }
}

pub fn can_transform(layer: &Layer) -> bool {
    matches!(layer.kind(), Kind::Image | Kind::Text) && layer.bounds().is_some()
}

/// Net2's own gradient for a linear fill at 0° or 90°: `ForeColour` runs to `BackColour`
/// left to right or top to bottom.
pub fn native_gradient(layer: &Layer) -> Option<&'static str> {
    if Fill::of(layer) != Fill::Linear {
        return None;
    }
    match number(layer, DIRECTION, -360.0..=360.0, 0.0).rem_euclid(360.0) {
        0.0 => Some("Left_Right"),
        90.0 => Some("Top_Bottom"),
        _ => None,
    }
}

/// A plain shape's solid outline: width in millimetres and ARGB colour, drawn inside its edge.
pub fn outline(layer: &Layer) -> Option<(f64, u32)> {
    let width = layer.get("BorderSize").parse::<f64>().ok()?;
    (layer.is_shape()
        && !layer.is_fractal()
        && width > 0.0
        && matches!(layer.get("BorderStyle").as_str(), "" | "Solid"))
    .then(|| (width, argb(&layer.get("BorderColour"), 0xff000000)))
}

/// Net2 draws an outline only on its own shapes, opaque, and narrower than half the shape.
fn native_outline(layer: &Layer) -> bool {
    let Some((width, _)) = outline(layer) else {
        return true;
    };
    matches!(layer.get("Transparency").as_str(), "" | "100")
        && matches!(
            Shape::parse(&layer.get("ShapeType")),
            Some(Shape::Rectangle | Shape::Ellipse)
        )
        && layer
            .bounds()
            .is_some_and(|[_, _, w, h]| 2.0 * width < w.min(h))
}

pub fn has_effects(layer: &Layer) -> bool {
    let shape = layer.get("ShapeType");
    layer.is_fractal()
        || (layer.kind().has_image()
            && layer.get("ImageFill") == "Cover"
            && !layer.get("ImageId").trim().is_empty())
        || (can_transform(layer)
            && (rotation(layer) != 0.0
                || clip(layer).is_some()
                || matches!(Shape::parse(&shape), Some(Shape::Polygon(_)))))
        || (layer.is_shape() && Fill::of(layer) != Fill::Solid && native_gradient(layer).is_none())
        || (layer.kind() == Kind::Card && Fill::of(layer) != Fill::Solid)
        || !native_outline(layer)
}

fn canvas(width: u32, height: u32) -> Result<(HtmlCanvasElement, Context), &'static str> {
    let canvas: HtmlCanvasElement = web_sys::window()
        .unwrap()
        .document()
        .unwrap()
        .create_element("canvas")
        .map_err(|_| DRAW_ERROR)?
        .unchecked_into();
    canvas.set_width(width);
    canvas.set_height(height);
    let context = canvas
        .get_context("2d")
        .map_err(|_| DRAW_ERROR)?
        .ok_or(DRAW_ERROR)?
        .unchecked_into();
    Ok((canvas, context))
}

fn draw_text(ctx: &Context, layer: &Layer, w: f64, h: f64) -> Result<(), &'static str> {
    ctx.set_fill_style_str(&colour(argb(&layer.get("BackColour"), 0)));
    ctx.fill_rect(0.0, 0.0, w, h);
    ctx.set_fill_style_str(&colour(argb(&layer.get("ForeColour"), 0xff000000)));
    let size = font_size(layer) * 25.4 / 72.0;
    ctx.set_font(&format!(
        "{} {} {size}px {}",
        flag(layer, "FontItalic", "italic"),
        flag(layer, "FontBold", "bold"),
        font_family(layer)
    ));
    ctx.set_text_baseline("middle");
    let align = layer.get("TextAlignment");
    let underline = layer.get("FontUnderline").eq_ignore_ascii_case("true");
    let measure = |s| {
        ctx.measure_text(s)
            .map(|m| m.width())
            .map_err(|_| DRAW_ERROR)
    };
    let text = layer.get("Text");
    let mut y = size / 2.0;
    for paragraph in text.split('\n') {
        let mut rest = paragraph;
        loop {
            if y - size / 2.0 >= h {
                return Ok(());
            }
            let mut end = rest.len();
            if measure(rest)? > w {
                let mut fit = 0;
                let mut word_break = 0;
                for (i, c) in rest.char_indices() {
                    let next = i + c.len_utf8();
                    if fit > 0 && measure(&rest[..next])? > w {
                        break;
                    }
                    fit = next;
                    if c.is_whitespace() {
                        word_break = next;
                    }
                }
                end = if word_break == 0 { fit } else { word_break };
            }
            let line = &rest[..end];
            let width = measure(line)?;
            let x = match align.as_str() {
                "Centre" => (w - width) / 2.0,
                "Right" => w - width,
                _ => 0.0,
            };
            ctx.fill_text(line, x, y).map_err(|_| DRAW_ERROR)?;
            if underline {
                ctx.fill_rect(x, y + size * 0.42, width, size * 0.06);
            }
            y += size;
            rest = &rest[end..];
            if rest.is_empty() {
                break;
            }
        }
    }
    Ok(())
}

fn paint(
    ctx: &Context,
    layer: &Layer,
    w: f64,
    h: f64,
    image: Option<&HtmlImageElement>,
    corners: Option<Corners>,
) -> Result<(), &'static str> {
    let shape = Shape::parse(&layer.get("ShapeType")).unwrap_or(Shape::Rectangle);
    ctx.save();
    shape.path(ctx, w, h, 0.0)?;
    ctx.clip();
    if let Some((shape, inset)) = clip(layer) {
        shape.path(ctx, w, h, inset)?;
        ctx.clip();
    }
    if layer.kind() == Kind::Text {
        draw_text(ctx, layer, w, h)?;
    } else if layer.is_fractal() {
        paint_fractal(ctx, layer, w, h)?;
    } else {
        if layer.is_shape() || layer.kind() == Kind::Card {
            Fill::of(layer).paint(ctx, layer, w, h)?;
        }
        if let Some(image) = image {
            let (iw, ih) = (
                f64::from(image.natural_width()),
                f64::from(image.natural_height()),
            );
            let fit = layer.get("ImageFill");
            let (width, height) = match fit.as_str() {
                "Fit" | "Cover" => {
                    let scale = if fit == "Fit" {
                        (w / iw).min(h / ih)
                    } else {
                        (w / iw).max(h / ih)
                    };
                    (iw * scale, ih * scale)
                }
                _ => (w, h),
            };
            ctx.draw_image_with_html_image_element_and_dw_and_dh(
                image,
                (w - width) / 2.0,
                (h - height) / 2.0,
                width,
                height,
            )
            .map_err(|_| DRAW_ERROR)?;
        }
        if let Some((width, colour_argb)) = outline(layer) {
            // Twice the width, clipped to the shape, leaves the outline inside the edge as in Net2.
            shape.path(ctx, w, h, 0.0)?;
            ctx.set_line_width(2.0 * width);
            ctx.set_stroke_style_str(&colour(colour_argb));
            ctx.stroke();
        }
    }
    ctx.restore();
    if let Some(corners) = corners {
        if let Some((shape, inset)) = clip(layer) {
            shape.path(ctx, w, h, inset)?;
            ctx.clip();
        }
        corners.paint(ctx, w, h)?;
    }
    Ok(())
}

/// Draw a layer at `scale` device pixels per millimetre, its size on screen.
pub fn preview(
    layer: &Layer,
    w: f64,
    h: f64,
    scale: f64,
) -> Result<HtmlCanvasElement, &'static str> {
    // Browsers refuse much larger canvases.
    let (canvas, ctx) = scaled_canvas(w, h, scale.min(4096.0 / w.max(h)))?;
    paint(&ctx, layer, w, h, None, None)?;
    Ok(canvas)
}

fn scaled_canvas(w: f64, h: f64, scale: f64) -> Result<(HtmlCanvasElement, Context), &'static str> {
    let (canvas, ctx) = canvas(
        (w * scale).ceil().max(1.0) as u32,
        (h * scale).ceil().max(1.0) as u32,
    )?;
    ctx.scale(
        f64::from(canvas.width()) / w,
        f64::from(canvas.height()) / h,
    )
    .map_err(|_| DRAW_ERROR)?;
    Ok((canvas, ctx))
}

pub fn rasterize(
    layer: &Layer,
    bounds: [f64; 4],
    area: [f64; 4],
    image: Option<&HtmlImageElement>,
    corners: Option<Corners>,
) -> Result<Pixels, &'static str> {
    let [left, top, width, height] = area;
    let [x, y, w, h] = bounds;
    let (canvas, ctx) = scaled_canvas(
        width,
        height,
        (300.0 / 25.4_f64).min(MAX_EXPORT_PIXELS / width.max(height)),
    )?;
    ctx.translate(x + w / 2.0 - left, y + h / 2.0 - top)
        .map_err(|_| DRAW_ERROR)?;
    ctx.rotate(rotation(layer).to_radians())
        .map_err(|_| DRAW_ERROR)?;
    ctx.translate(-w / 2.0, -h / 2.0).map_err(|_| DRAW_ERROR)?;
    paint(&ctx, layer, w, h, image, corners)?;
    pixels(&canvas, &ctx)
}

/// An image's straight-alpha RGBA pixels, scaled down to at most `max` pixels on its long side.
pub fn image_pixels(image: &HtmlImageElement, max: f64) -> Result<Pixels, &'static str> {
    let (w, h) = (
        f64::from(image.natural_width()),
        f64::from(image.natural_height()),
    );
    let (canvas, ctx) = scaled_canvas(w, h, (max / w.max(h)).min(1.0))?;
    ctx.draw_image_with_html_image_element_and_dw_and_dh(image, 0.0, 0.0, w, h)
        .map_err(|_| DRAW_ERROR)?;
    pixels(&canvas, &ctx)
}

/// A PNG data URL showing straight-alpha RGBA pixels, for images the browser cannot open.
pub fn png_url(width: u32, height: u32, rgba: &[u8]) -> Result<String, &'static str> {
    let (canvas, ctx) = canvas(width, height)?;
    let data = web_sys::ImageData::new_with_u8_clamped_array_and_sh(
        wasm_bindgen::Clamped(rgba),
        width,
        height,
    )
    .map_err(|_| DRAW_ERROR)?;
    ctx.put_image_data(&data, 0, 0).map_err(|_| DRAW_ERROR)?;
    canvas
        .to_data_url_with_type("image/png")
        .map_err(|_| DRAW_ERROR)
}

/// Width, height and straight-alpha RGBA rows.
pub type Pixels = (u32, u32, Vec<u8>);

fn pixels(canvas: &HtmlCanvasElement, ctx: &Context) -> Result<Pixels, &'static str> {
    let (w, h) = (canvas.width(), canvas.height());
    let data = ctx
        .get_image_data(0, 0, w as i32, h as i32)
        .map_err(|_| DRAW_ERROR)?;
    Ok((w, h, data.data().0))
}
