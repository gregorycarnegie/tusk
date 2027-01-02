//! Deterministic, single-symbol L-system rewriting and 2D turtle interpretation.
use std::collections::HashMap;

const MAX_SYMBOLS: usize = 50_000;
const MAX_SOURCE: usize = 4096;
pub const MAX_ITERATIONS: u8 = 12;

#[derive(Debug, PartialEq)]
pub enum Command {
    Move([f64; 2]),
    Line([f64; 2]),
}

#[derive(Debug)]
pub struct Drawing {
    pub commands: Vec<Command>,
    pub min: [f64; 2],
    pub max: [f64; 2],
    /// Every drawn stretch ends where it began and together they enclose some area.
    pub closed: bool,
}

/// Each drawn stretch must return to its start; the shoelace sum rules out paths that only retrace.
fn encloses(commands: &[Command], span: f64) -> bool {
    let tolerance = 1e-6 * span.max(1.0);
    let (mut start, mut last, mut area, mut total) = ([0.0; 2], [0.0; 2], 0.0, 0.0);
    let mut drawn = false;
    for command in commands.iter().chain([&Command::Move([f64::NAN; 2])]) {
        match *command {
            Command::Line(next) => {
                area += last[0] * next[1] - next[0] * last[1];
                (last, drawn) = (next, true);
            }
            Command::Move(next) => {
                if drawn {
                    if (last[0] - start[0]).hypot(last[1] - start[1]) > tolerance {
                        return false;
                    }
                    total += f64::abs(area) / 2.0;
                }
                (start, last, area, drawn) = (next, next, 0.0, false);
            }
        }
    }
    total > 1e-6
}

fn symbols(text: &str) -> Result<Vec<u8>, String> {
    text.chars()
        .filter(|symbol| !symbol.is_whitespace())
        .map(|symbol| {
            if symbol == '−' {
                Ok(b'-')
            } else if symbol.is_ascii_alphabetic() || "+-|[]".contains(symbol) {
                Ok(symbol as u8)
            } else {
                Err("Use letters and the symbols + - | [ ] in the axiom and replacements.".into())
            }
        })
        .collect()
}

fn expand(axiom: &str, rules: &str, iterations: u8) -> Result<Vec<u8>, String> {
    if axiom.len() > MAX_SOURCE || rules.len() > MAX_SOURCE {
        return Err("Keep the axiom and rules under 4,096 bytes each.".into());
    }
    if iterations > MAX_ITERATIONS {
        return Err(format!("Use at most {MAX_ITERATIONS} iterations."));
    }
    let mut word = symbols(axiom)?;
    if word.is_empty() {
        return Err("Enter a starting axiom.".into());
    }
    let mut replacements = HashMap::new();
    for (index, line) in rules.lines().enumerate() {
        let line = line.split('#').next().unwrap().trim();
        if line.is_empty() {
            continue;
        }
        let (key, replacement) = line
            .split_once('=')
            .or_else(|| line.split_once("->"))
            .or_else(|| line.split_once('→'))
            .ok_or_else(|| format!("Rule {} needs a letter followed by = or ->.", index + 1))?;
        let [key] = key.trim().as_bytes() else {
            return Err(format!("Rule {} must replace one letter.", index + 1));
        };
        if !key.is_ascii_alphabetic() {
            return Err(format!("Rule {} must replace one letter.", index + 1));
        }
        let replacement =
            symbols(replacement).map_err(|error| format!("Rule {}. {error}", index + 1))?;
        if replacements.insert(*key, replacement).is_some() {
            return Err(format!(
                "The letter {} has more than one rule.",
                char::from(*key)
            ));
        }
    }
    let mut next = Vec::new();
    for _ in 0..iterations {
        for symbol in &word {
            let replacement = replacements
                .get(symbol)
                .map_or(std::slice::from_ref(symbol), Vec::as_slice);
            if next.len() + replacement.len() > MAX_SYMBOLS {
                return Err(
                    "This L-system grows beyond 50,000 symbols. Reduce the iterations.".into(),
                );
            }
            next.extend_from_slice(replacement);
        }
        std::mem::swap(&mut next, &mut word);
        if next == word {
            break;
        }
        next.clear();
    }
    Ok(word)
}

pub fn draw(
    axiom: &str,
    rules: &str,
    draw: &str,
    angle: f64,
    iterations: u8,
) -> Result<Drawing, String> {
    if !(0.0..=360.0).contains(&angle) {
        return Err("Use a turn angle between 0 and 360 degrees.".into());
    }
    if draw.is_empty()
        || draw.len() > 51
        || !draw.bytes().all(|c| c.is_ascii_alphabetic() && c != b'f')
    {
        return Err("Enter drawing letters such as FG. The letter f is reserved for moving without drawing.".into());
    }
    let word = expand(axiom, rules, iterations)?;
    let mut stack = Vec::new();
    let (mut point, mut heading) = ([0.0, 0.0], 0.0_f64);
    let mut commands = vec![Command::Move(point)];
    let (mut min, mut max) = ([f64::INFINITY; 2], [f64::NEG_INFINITY; 2]);
    for symbol in word {
        match symbol {
            b'+' => heading = (heading - angle).rem_euclid(360.0),
            b'-' => heading = (heading + angle).rem_euclid(360.0),
            b'|' => heading = (heading + 180.0).rem_euclid(360.0),
            b'[' => stack.push((point, heading)),
            b']' => {
                (point, heading) = stack
                    .pop()
                    .ok_or("A closing bracket has no opening bracket.")?;
                commands.push(Command::Move(point));
            }
            _ if symbol == b'f' || draw.as_bytes().contains(&symbol) => {
                let (sin, cos) = heading.to_radians().sin_cos();
                let next = [point[0] + cos, point[1] + sin];
                if symbol == b'f' {
                    commands.push(Command::Move(next));
                } else {
                    for axis in 0..2 {
                        min[axis] = min[axis].min(point[axis]).min(next[axis]);
                        max[axis] = max[axis].max(point[axis]).max(next[axis]);
                    }
                    commands.push(Command::Line(next));
                }
                point = next;
            }
            _ => {}
        }
    }
    if !stack.is_empty() {
        return Err("Add a closing bracket for each open branch.".into());
    }
    if !min[0].is_finite() {
        return Err("The expanded L-system has no strokes. Check its drawing letters.".into());
    }
    let closed = encloses(&commands, (max[0] - min[0]).max(max[1] - min[1]));
    Ok(Drawing {
        commands,
        min,
        max,
        closed,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rewrites_in_parallel_and_supports_rule_arrows() {
        assert_eq!(expand("A B", "A -> AB\nB → A # note", 2).unwrap(), b"ABAAB");
        assert_eq!(expand("FA", "A=", 1).unwrap(), b"F");
    }

    #[test]
    fn branch_restores_position_and_heading_without_drawing_a_connector() {
        let shape = draw("F[+G]fF", "", "FG", 90.0, 0).unwrap();
        let [start, stem, branch, restore, travel, end] = shape.commands.as_slice() else {
            panic!("expected six turtle commands");
        };
        assert_eq!(start, &Command::Move([0.0, 0.0]));
        assert_eq!(stem, &Command::Line([1.0, 0.0]));
        assert!(matches!(branch, Command::Line([x, y]) if (x - 1.0).abs() < 1e-12 && *y == -1.0));
        assert_eq!(restore, &Command::Move([1.0, 0.0]));
        assert_eq!(travel, &Command::Move([2.0, 0.0]));
        assert_eq!(end, &Command::Line([3.0, 0.0]));
        assert_eq!(shape.min, [0.0, -1.0]);
        assert_eq!(shape.max, [3.0, 0.0]);
    }

    #[test]
    fn detects_paths_that_enclose_an_area() {
        assert!(draw("F+F+F+F", "", "F", 90.0, 0).unwrap().closed);
        // Open, retraced, and broken by a move.
        assert!(!draw("F+F+F", "", "F", 90.0, 0).unwrap().closed);
        assert!(!draw("F|F", "", "F", 90.0, 0).unwrap().closed);
        assert!(!draw("F+F+fF+F", "", "F", 90.0, 0).unwrap().closed);
    }

    #[test]
    fn recipes_draw_within_limits_and_only_closed_ones_can_fill() {
        let closed: Vec<_> = crate::designer::tools::FRACTAL_RECIPES
            .iter()
            .filter(|(name, [axiom, rules, letters, angle, depth])| {
                draw(
                    axiom,
                    rules,
                    letters,
                    angle.parse().unwrap(),
                    depth.parse().unwrap(),
                )
                .unwrap_or_else(|error| panic!("{name}: {error}"))
                .closed
            })
            .map(|(name, _)| *name)
            .collect();
        assert_eq!(
            closed,
            [
                "Koch snowflake",
                "Quadratic Koch island",
                "Sierpinski triangle"
            ]
        );
    }

    #[test]
    fn rejects_runaway_growth_and_bad_branches() {
        assert!(
            draw("F", "F=FFFF", "F", 60.0, 12)
                .unwrap_err()
                .contains("50,000")
        );
        assert!(
            draw("F]", "", "F", 60.0, 0)
                .unwrap_err()
                .contains("opening bracket")
        );
        assert!(
            draw("[F", "", "F", 60.0, 0)
                .unwrap_err()
                .contains("closing bracket")
        );
        assert!(
            draw("X", "", "F", 60.0, 0)
                .unwrap_err()
                .contains("no strokes")
        );
        assert!(
            draw("F", "F=F\nF=FF", "F", 60.0, 0)
                .unwrap_err()
                .contains("more than one rule")
        );
    }
}
