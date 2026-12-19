//! Rhai script -> ASCII grid. Script must define `fn cell(x, y, cols, rows, t)`.

use crate::convert::{AsciiGrid, Cell};
use rhai::module_resolvers::DummyModuleResolver;
use rhai::{Dynamic, Engine, EvalAltResult, Map, Scope, INT};
use std::time::{Duration, Instant};

const MAX_OPS: u64 = 2_000_000; // per cell() call
const TOTAL_BUDGET: Duration = Duration::from_secs(10); // whole grid

fn sandboxed_engine() -> Engine {
    let mut e = Engine::new();
    e.set_max_operations(MAX_OPS);
    e.set_max_call_levels(32);
    e.set_max_expr_depths(64, 32);
    e.set_max_string_size(256);
    e.set_max_array_size(64);
    e.set_max_map_size(16);
    e.set_module_resolver(DummyModuleResolver::new()); // `import` can't load anything
    e.disable_symbol("eval");
    // Rhai has no file/network API of its own; none is registered here.
    let deadline = Instant::now() + TOTAL_BUDGET;
    e.on_progress(move |_| (Instant::now() > deadline).then(|| "script took too long".into()));
    e
}

fn flatten(mut e: &EvalAltResult) -> &EvalAltResult {
    while let EvalAltResult::ErrorInFunctionCall(_, _, inner, _) = e {
        e = inner;
    }
    e
}

/// Display of Rhai errors already includes "(line N, position M)".
fn err_str(e: &EvalAltResult) -> String {
    flatten(e).to_string()
}

fn to_char(v: &Dynamic) -> Result<char, String> {
    if let Ok(c) = v.as_char() {
        return Ok(c);
    }
    if let Ok(s) = v.clone().into_string() {
        let mut it = s.chars();
        if let (Some(c), None) = (it.next(), it.next()) {
            return Ok(c);
        }
    }
    Err("cell() must return a one-char string or #{ch: \"#\", rgb: [r,g,b]}".into())
}

fn to_cell(v: Dynamic) -> Result<Cell, String> {
    if let Some(m) = v.clone().try_cast::<Map>() {
        let ch = m.get("ch").ok_or("map is missing key `ch`")?;
        let rgb = match m.get("rgb") {
            None => None,
            Some(a) => {
                let arr = a
                    .clone()
                    .into_array()
                    .map_err(|_| "`rgb` must be an array [r,g,b]")?;
                if arr.len() != 3 {
                    return Err("`rgb` must have 3 numbers".into());
                }
                let mut o = [0u8; 3];
                for (i, c) in arr.iter().enumerate() {
                    o[i] = c.as_int().map_err(|_| "`rgb` values must be integers")?.clamp(0, 255) as u8;
                }
                Some(o)
            }
        };
        return Ok(Cell { ch: to_char(ch)?, rgb });
    }
    Ok(Cell { ch: to_char(&v)?, rgb: None })
}

pub fn run_script(src: &str, cols: u32, rows: u32, t: f64) -> Result<AsciiGrid, String> {
    if cols == 0 || rows == 0 {
        return Err("cols and rows must be > 0".into());
    }
    let engine = sandboxed_engine();
    let ast = engine.compile(src).map_err(|e| e.to_string())?;
    if !ast.iter_functions().any(|f| f.name == "cell" && f.params.len() == 5) {
        return Err("script must define `fn cell(x, y, cols, rows, t)`".into());
    }

    let mut scope = Scope::new();
    let mut cells = Vec::with_capacity((cols * rows) as usize);
    for y in 0..rows {
        for x in 0..cols {
            let v: Dynamic = engine
                .call_fn(&mut scope, &ast, "cell", (x as INT, y as INT, cols as INT, rows as INT, t))
                .map_err(|e| err_str(&e))?;
            cells.push(to_cell(v).map_err(|m| format!("cell({x},{y}): {m}"))?);
        }
    }
    Ok(AsciiGrid { cols: cols as usize, rows: rows as usize, cells })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn valid_script() {
        let src = r##"
            fn cell(x, y, cols, rows, t) {
                if x == 0 { #{ch: "#", rgb: [255, 0, 10]} } else { "." }
            }"##;
        let g = run_script(src, 3, 2, 0.0).unwrap();
        assert_eq!((g.cols, g.rows, g.cells.len()), (3, 2, 6));
        assert_eq!(g.cells[0].ch, '#');
        assert_eq!(g.cells[0].rgb, Some([255, 0, 10]));
        assert_eq!(g.cells[1].ch, '.');
        assert_eq!(g.cells[1].rgb, None);
    }

    #[test]
    fn syntax_error_has_line() {
        let e = run_script("fn cell(x, y, cols, rows, t) {\n  let a = ;\n}", 2, 2, 0.0).err().unwrap();
        assert!(e.contains("line 2"), "{e}");
    }

    #[test]
    fn missing_cell_fn() {
        let e = run_script("fn other() { 1 }", 2, 2, 0.0).err().unwrap();
        assert!(e.contains("cell"), "{e}");
    }

    #[test]
    fn infinite_loop_stopped() {
        let e = run_script("fn cell(x, y, cols, rows, t) {\n  loop {}\n}", 2, 2, 0.0).err().unwrap();
        assert!(e.to_lowercase().contains("operations"), "{e}");
    }
}
