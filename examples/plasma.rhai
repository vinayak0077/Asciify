// Colorful plasma: sin/cos of x, y and t -> character ramp + RGB.
fn cell(x, y, cols, rows, t) {
    let fx = x.to_float() / cols.to_float() * 10.0;
    let fy = y.to_float() / rows.to_float() * 10.0;
    let v = sin(fx + t) + sin(fy * 1.3 - t) + cos((fx + fy) * 0.7 + t * 0.5) + sin(sqrt(fx * fx + fy * fy) - t);
    let n = (v + 4.0) / 8.0; // 0..1
    let i = (n * 9.0).to_int();
    if i < 0 { i = 0; }
    if i > 9 { i = 9; }
    let r = ((sin(n * 6.283) * 0.5 + 0.5) * 255.0).to_int();
    let g = ((sin(n * 6.283 + 2.094) * 0.5 + 0.5) * 255.0).to_int();
    let b = ((sin(n * 6.283 + 4.188) * 0.5 + 0.5) * 255.0).to_int();
    #{ ch: " .:-=+*#%@".sub_string(i, 1), rgb: [r, g, b] }
}
