//! Draw the designer's corner preview and supply the masks for Net2 export.
use wasm_bindgen::JsCast;
use web_sys::{CanvasRenderingContext2d, CanvasWindingRule, HtmlCanvasElement};

#[derive(Clone, Copy, PartialEq)]
pub enum CornerStyle {
    Rounded,
    Chamfered,
}

impl CornerStyle {
    pub fn value(self) -> &'static str {
        match self {
            Self::Rounded => "rounded",
            Self::Chamfered => "chamfered",
        }
    }

    pub fn parse(value: &str) -> Option<Self> {
        match value {
            "rounded" => Some(Self::Rounded),
            "chamfered" => Some(Self::Chamfered),
            _ => None,
        }
    }
}

const MARKER: &str = "Tusk corners ";
pub const DEFAULT_SIZE: f64 = 2.5;
pub const PATCH_NAMES: [&str; 4] = ["TL", "TR", "BL", "BR"];

#[derive(Clone, Copy, PartialEq)]
pub struct Corners {
    pub style: CornerStyle,
    pub size: f64,
    pub rgb: u32,
}

impl Corners {
    // Keep the settings in a regular Net2 image name so Tusk can reopen them.
    pub fn name(self) -> String {
        format!(
            "{MARKER}{} {} #{:06x}",
            self.style.value(),
            self.size,
            self.rgb
        )
    }

    pub fn from_name(name: &str) -> Option<Self> {
        let mut parts = name.strip_prefix(MARKER)?.split_ascii_whitespace();
        let style = CornerStyle::parse(parts.next()?)?;
        let size: f64 = parts.next()?.parse().ok()?;
        let rgb = parts.next()?.strip_prefix('#')?;
        if !(0.01..=500.0).contains(&size) || rgb.len() != 6 || parts.next().is_some() {
            return None;
        }
        Some(Self {
            style,
            size,
            rgb: u32::from_str_radix(rgb, 16).ok()?,
        })
    }

    fn radius(self, width: f64, height: f64) -> f64 {
        self.size.min(width.min(height) / 2.0)
    }

    pub fn patches(self, width: f64, height: f64) -> [[f64; 4]; 4] {
        let size = self.radius(width, height);
        [
            [0.0, 0.0, size, size],
            [width - size, 0.0, size, size],
            [0.0, height - size, size, size],
            [width - size, height - size, size, size],
        ]
    }

    pub fn gif(self, corner: usize) -> Vec<u8> {
        // These 256px masks were saved by GDI+ and survive its GIF re-encode byte for byte.
        let masks: [&[u8]; 4] = match self.style {
            CornerStyle::Rounded => [
                include_bytes!("net2_corners/rounded-tl.gif"),
                include_bytes!("net2_corners/rounded-tr.gif"),
                include_bytes!("net2_corners/rounded-bl.gif"),
                include_bytes!("net2_corners/rounded-br.gif"),
            ],
            CornerStyle::Chamfered => [
                include_bytes!("net2_corners/chamfered-tl.gif"),
                include_bytes!("net2_corners/chamfered-tr.gif"),
                include_bytes!("net2_corners/chamfered-bl.gif"),
                include_bytes!("net2_corners/chamfered-br.gif"),
            ],
        };
        let mut gif = masks[corner].to_vec();
        // The first palette entry is transparent. Recolour the second entry only.
        gif[16..19].copy_from_slice(&self.rgb.to_be_bytes()[1..]);
        gif
    }

    pub fn image(self, width: f64, height: f64) -> Result<String, String> {
        let failure = || "Could not draw the corner image.".to_owned();
        let doc = web_sys::window().unwrap().document().unwrap();
        let canvas: HtmlCanvasElement = doc
            .create_element("canvas")
            .map_err(|_| failure())?
            .unchecked_into();
        let scale = (600.0_f64 / 25.4).min(2048.0 / width.max(height));
        canvas.set_width((width * scale).round().max(1.0) as u32);
        canvas.set_height((height * scale).round().max(1.0) as u32);
        let ctx: CanvasRenderingContext2d = canvas
            .get_context("2d")
            .ok()
            .flatten()
            .ok_or_else(failure)?
            .unchecked_into();
        ctx.set_transform(
            f64::from(canvas.width()) / width,
            0.0,
            0.0,
            f64::from(canvas.height()) / height,
            0.0,
            0.0,
        )
        .map_err(|_| failure())?;
        self.paint(&ctx, width, height)?;
        canvas
            .to_data_url_with_type("image/png")
            .map_err(|_| failure())
    }

    pub fn paint(
        self,
        ctx: &CanvasRenderingContext2d,
        width: f64,
        height: f64,
    ) -> Result<(), &'static str> {
        ctx.set_fill_style_str(&format!("#{:06x}", self.rgb));
        ctx.begin_path();
        ctx.rect(0.0, 0.0, width, height);
        let r = self.radius(width, height);
        match self.style {
            CornerStyle::Rounded => ctx
                .round_rect_with_f64(0.0, 0.0, width, height, r)
                .map_err(|_| "Could not draw the corner image.")?,
            CornerStyle::Chamfered => {
                ctx.move_to(r, 0.0);
                for (x, y) in [
                    (width - r, 0.0),
                    (width, r),
                    (width, height - r),
                    (width - r, height),
                    (r, height),
                    (0.0, height - r),
                    (0.0, r),
                ] {
                    ctx.line_to(x, y);
                }
                ctx.close_path();
            }
        }
        ctx.fill_with_canvas_winding_rule(CanvasWindingRule::Evenodd);
        Ok(())
    }
}
