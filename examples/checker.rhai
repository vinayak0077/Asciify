// Scrolling two-tone checkerboard.
fn cell(x, y, cols, rows, t) {
    let size = 4;
    let shift = (t * 4.0).to_int();
    if ((x + shift) / size + y / size) % 2 == 0 {
        #{ ch: "#", rgb: [240, 240, 240] }
    } else {
        #{ ch: ".", rgb: [40, 40, 70] }
    }
}
