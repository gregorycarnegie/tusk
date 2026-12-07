//! The Card Designer's tools and icons, shared by the page Topcoat renders
//! and the browser code that drives them. Icons are stroked 24-unit paths.

pub struct Tool {
    /// "move", or the kind of layer the tool draws.
    pub key: &'static str,
    pub id: &'static str,
    pub title: &'static str,
    /// The key that picks the tool, lower case, as `KeyboardEvent.key` has it.
    pub shortcut: &'static str,
    pub icon: &'static str,
}

const fn tool(
    key: &'static str,
    id: &'static str,
    title: &'static str,
    shortcut: &'static str,
    icon: &'static str,
) -> Tool {
    Tool {
        key,
        id,
        title,
        shortcut,
        icon,
    }
}

pub const TOOLS: [Tool; 9] = [
    tool("move", "designer-tool-move", "Move (V)", "v", MOVE),
    tool("text", "designer-tool-text", "Text (T)", "t", TEXT),
    tool(
        "name",
        "designer-tool-name",
        "Live text (N)",
        "n",
        LIVE_TEXT,
    ),
    tool(
        "photo",
        "designer-tool-photo",
        "Photo field (P)",
        "p",
        PHOTO,
    ),
    tool("image", "designer-tool-image", "Image (I)", "i", IMAGE),
    tool(
        "rectangle",
        "designer-tool-rectangle",
        "Rectangle (R)",
        "r",
        RECTANGLE,
    ),
    tool(
        "ellipse",
        "designer-tool-ellipse",
        "Ellipse (E)",
        "e",
        ELLIPSE,
    ),
    tool(
        "fractal",
        "designer-tool-fractal",
        "Fractal (F)",
        "f",
        FRACTAL,
    ),
    tool("blank", "designer-tool-blank", "Blank area (B)", "b", BLANK),
];

/// Sizes used by the Net2 7.00 Card Designer ribbon and SizeFieldConverter.
pub const FONT_SIZES: [u8; 17] = [
    6, 7, 8, 9, 10, 11, 12, 14, 16, 18, 20, 22, 24, 28, 36, 48, 72,
];

pub const SHAPES: [(&str, &str); 6] = [
    ("Rectangle", "Rectangle"),
    ("Ellipse", "Ellipse"),
    ("Triangle", "Triangle"),
    ("Diamond", "Diamond"),
    ("Hexagon", "Hexagon"),
    ("Star", "Star"),
];

/// L-system recipes: (name, [axiom, rules, drawing letters, turn angle, iterations]).
pub const FRACTAL_RECIPES: [(&str, [&str; 5]); 10] = [
    ("Koch snowflake", ["F--F--F", "F=F+F--F+F", "F", "60", "3"]),
    (
        "Quadratic Koch island",
        ["F+F+F+F", "F=F+F-F-FF+F+F-F", "F", "90", "2"],
    ),
    (
        "Sierpinski triangle",
        ["F-G-G", "F=F-G+F+G-F\nG=GG", "FG", "120", "4"],
    ),
    (
        "Sierpinski arrowhead",
        ["A", "A=B-A-B\nB=A+B+A", "AB", "60", "6"],
    ),
    ("Dragon curve", ["FX", "X=X+YF+\nY=-FX-Y", "F", "90", "10"]),
    ("Lévy C curve", ["F", "F=+F--F+", "F", "45", "10"]),
    (
        "Hilbert curve",
        ["A", "A=+BF-AFA-FB+\nB=-AF+BFB+FA-", "F", "90", "5"],
    ),
    (
        "Gosper curve",
        ["A", "A=A-B--B+A++AA+B-\nB=+A-BB--B-A++A+B", "AB", "60", "3"],
    ),
    (
        "Fractal plant",
        ["++++X", "X=F+[[X]-X]-F[-FX]+X\nF=FF", "F", "22.5", "5"],
    ),
    (
        "Bush",
        ["++++F", "F=FF+[+F-F-F]-[-F+F+F]", "F", "22.5", "4"],
    ),
];

/// How a closed L-system fills: Tusk value and label.
pub const FILL_RULES: [(&str, &str); 3] = [
    ("", "None"),
    ("evenodd", "Even-odd (leaves holes)"),
    ("nonzero", "Non-zero (solid)"),
];

pub const ART_FILLS: [(&str, &str); 6] = [
    ("", "Solid"),
    ("linear", "Linear gradient"),
    ("radial", "Radial gradient"),
    ("stripes", "Stripes"),
    ("dots", "Dots"),
    ("checker", "Checkerboard"),
];

/// Alignment controls: (key, button id, title, icon).
pub const ALIGN: [(&str, &str, &str, &str); 6] = [
    (
        "left",
        "designer-align-left",
        "Align left edges",
        "M4 3v18M8 7h11v4H8ZM8 14h6v4H8Z",
    ),
    (
        "center",
        "designer-align-center",
        "Align horizontal centres",
        "M12 3v18M5 7h14v4H5ZM8 14h8v4H8Z",
    ),
    (
        "right",
        "designer-align-right",
        "Align right edges",
        "M20 3v18M5 7h11v4H5ZM10 14h6v4h-6Z",
    ),
    (
        "top",
        "designer-align-top",
        "Align top edges",
        "M3 4h18M7 8h4v11H7ZM14 8h4v6h-4Z",
    ),
    (
        "middle",
        "designer-align-middle",
        "Align vertical centres",
        "M3 12h18M7 5h4v14H7ZM14 8h4v8h-4Z",
    ),
    (
        "bottom",
        "designer-align-bottom",
        "Align bottom edges",
        "M3 20h18M7 5h4v11H7ZM14 10h4v6h-4Z",
    ),
];

pub const MOVE: &str = "M5 3l6.5 17 2.4-7.1L21 10.5Z";
pub const TEXT: &str = "M5 7V4h14v3M12 4v16M9 20h6";
pub const LIVE_TEXT: &str = "M8 4H7a2 2 0 0 0-2 2v4l-2 2 2 2v4a2 2 0 0 0 2 2h1M16 4h1a2 2 0 0 1 2 2v4l2 2-2 2v4a2 2 0 0 1-2 2h-1M9.5 12h5";
pub const PHOTO: &str =
    "M5 3h14v18H5ZM12 7a2.5 2.5 0 1 0 0 5 2.5 2.5 0 0 0 0-5ZM8 17.5c.7-2 2.1-3 4-3s3.3 1 4 3";
pub const IMAGE: &str = "M3 5h18v14H3ZM3 16l5-5 4.5 4.5L16 12l5 5M15.5 8.5h.01";
pub const RECTANGLE: &str = "M3 6h18v12H3Z";
pub const ELLIPSE: &str = "M12 5c5 0 9 3.1 9 7s-4 7-9 7-9-3.1-9-7 4-7 9-7Z";
pub const FRACTAL: &str =
    "M12 2v20M3.3 7l17.4 10m0-10L3.3 17M8.8 4.7 12 7l3.2-2.3m-6.4 14.6L12 17l3.2 2.3";
pub const BLANK: &str = "M4 4h16v16H4ZM4 12l8-8M4 20 20 4M12 20l8-8";
pub const CARD: &str = "M2 5h20v14H2ZM6 15h5";
pub const UNSUPPORTED: &str = "M12 3a9 9 0 1 0 0 18 9 9 0 0 0 0-18ZM9.5 9.5a2.5 2.5 0 0 1 4.9.7c0 1.7-2.4 2.3-2.4 3.8M12 17h.01";
pub const LOCKED: &str = "M6 11h12v10H6ZM8.5 11V8a3.5 3.5 0 0 1 7 0v3";
pub const UNLOCKED: &str = "M6 11h12v10H6ZM8.5 11V8a3.5 3.5 0 0 1 6.8-1.2";
pub const ADD: &str = "M12 5v14M5 12h14";
pub const DUPLICATE: &str = "M9 9h12v12H9ZM5 15H3V3h12v2";
pub const FORWARD: &str = "M12 19V5M6 11l6-6 6 6";
pub const BACKWARD: &str = "M12 5v14M6 13l6 6 6-6";
pub const DELETE: &str = "M4 7h16M10 11v6M14 11v6M6 7l1 13h10l1-13M9 7V4h6v3";
pub const ZOOM_IN: &str =
    "M10.5 4a6.5 6.5 0 1 0 0 13 6.5 6.5 0 0 0 0-13ZM15.5 15.5 20 20M8 10.5h5M10.5 8v5";
pub const ZOOM_OUT: &str =
    "M10.5 4a6.5 6.5 0 1 0 0 13 6.5 6.5 0 0 0 0-13ZM15.5 15.5 20 20M8 10.5h5";

/// An icon as markup, for elements the browser code builds.
pub fn svg(path: &str) -> String {
    format!(
        r#"<svg viewBox="0 0 24 24" aria-hidden="true" fill="none" stroke="currentColor" stroke-width="1.8" stroke-linecap="round" stroke-linejoin="round"><path d="{path}"></path></svg>"#
    )
}
