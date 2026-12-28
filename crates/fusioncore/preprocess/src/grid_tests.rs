use super::*;

/// Tables as text: columns are where the words stand.
fn words(page: &str) -> Vec<(Rect, usize)> {
    let mut out = Vec::new();
    for (y, line) in page.trim_matches('\n').lines().enumerate() {
        let letters: Vec<char> = line.chars().collect();
        let mut x = 0;
        while x < letters.len() {
            if letters[x] == ' ' {
                x += 1;
                continue;
            }
            let from = x;
            while x < letters.len() && letters[x] != ' ' {
                x += 1;
            }
            let at = Rect::new(
                from as f32 * 10.0,
                y as f32 * 26.0,
                (x - from) as f32 * 10.0,
                20.0,
            );
            out.push((at, 1));
        }
    }
    out
}

/// Row, column, how many rows and columns, for all cells that are more than one.
fn spans(t: &TableGrid) -> Vec<(usize, usize, usize, usize)> {
    let more = |c: &&GridCell| c.row_span * c.col_span > 1;
    let one = |c: &GridCell| (c.row, c.col, c.row_span, c.col_span);
    t.cells.iter().filter(more).map(one).collect()
}

fn size(t: &TableGrid) -> (usize, usize) {
    (t.rows(), t.cols())
}

#[test]
fn headers_over_several_columns() {
    let t = detect_open_tables(&words(
        "
                  2025            2026
City         Cars   Buses    Cars   Buses
Berlin       120     14      131     15
Paris         98     22       99     24
Rome         101      9      100     11
",
    ));
    assert_eq!(t.len(), 1);
    assert_eq!(size(&t[0]), (5, 5));
    assert_eq!(spans(&t[0]), [(0, 1, 1, 2), (0, 3, 1, 2)]);
}

#[test]
fn cells_with_two_lines() {
    let t = detect_open_tables(&words(
        "
Part         What it is for          Price

Pump         Moves water from the    12.50
             tank to the pipes

Valve        Opens and closes         3.10

Filter       Keeps sand and leaves    7.00
             out of the pump
",
    ));
    assert_eq!(t.len(), 1);
    assert_eq!(size(&t[0]), (4, 3));
}

#[test]
fn a_label_for_several_rows() {
    let t = detect_open_tables(&words(
        "
Group     Name      Age    Points
Red       Anna      12     40
          Ben       13     38
          Cleo      12     41
Blue      Dan       14     35
          Eva       13     44
",
    ));
    assert_eq!(size(&t[0]), (6, 4));
    assert_eq!(spans(&t[0]), [(1, 0, 3, 1), (4, 0, 2, 1)]);
}

#[test]
fn empty_cells_and_sections() {
    let t = detect_open_tables(&words(
        "
Item          Mass     Price    Note
Fruit
Apple         120 g    0.40
Pear                   0.55     ripe
Vegetables
Leek          200 g             new
Potato         90 g    0.10
",
    ));
    assert_eq!(t.len(), 1);
    assert_eq!(size(&t[0]), (7, 4));
}

#[test]
fn text_is_no_table() {
    let two = "
This is the left column of a      while the right column goes on with
page that somebody wrote with     another thought that needs a few
two columns of running text on    more lines to be told, until it is
it and nothing but that, so no    done as well and the page ends here
";
    assert!(detect_open_tables(&words(two)).is_empty());
    let list = "
1.   Take the pump out of its box and clean it
2.   Put the pipes on both ends and close them
3.   Fill the tank with water and wait a while
";
    assert!(detect_open_tables(&words(list)).is_empty());
    assert!(detect_open_tables(&[]).is_empty());
    assert!(open_grid(&[(Rect::new(0.0, 0.0, 5.0, 5.0), 1)]).is_none());
}

#[test]
fn text_around_a_table_stays_out() {
    let t = detect_open_tables(&words(
        "
The prices of last year are in this table, which was made in May.

Name       Mass     Price
Potato     12 g     3
Leek       9 g      11
Onion      8 g      2

All prices are for one piece and in euros, and with the usual tax.
",
    ));
    assert_eq!(t.len(), 1);
    assert_eq!(size(&t[0]), (4, 3));
}

/// Numbers that look random but are always the same.
struct Dice(u64);
impl Dice {
    fn roll(&mut self, to: usize) -> usize {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 % to as u64) as usize
    }
}

type Truth = Vec<(usize, usize, usize, usize)>;

/// A made-up scan: columns to the left, right or middle, empty cells, headers over two or three
/// columns, labels for several rows, long cells, and words that stand a little askew.
fn made_up(d: &mut Dice) -> (Vec<(Rect, usize)>, (usize, usize), Truth) {
    let (columns, body) = (3 + d.roll(5), 4 + d.roll(12));
    let head = d.roll(2) == 1 && columns > 3;
    let labels = d.roll(3) == 0;
    let widths: Vec<f32> = (0..columns).map(|_| 60.0 + d.roll(120) as f32).collect();
    let gap = 14.0 + d.roll(40) as f32;
    let left: Vec<f32> = (0..columns)
        .map(|c| 50.0 + widths[..c].iter().sum::<f32>() + gap * c as f32)
        .collect();
    let align: Vec<usize> = (0..columns).map(|_| d.roll(3)).collect();
    let step = 24.0 + d.roll(16) as f32;
    let (mut out, mut truth) = (Vec::new(), Vec::new());
    let mut put = |d: &mut Dice, x: f32, wide: f32, y: f32| {
        // Words of a cell, with ordinary spaces.
        let mut at = x;
        while at < x + wide - 4.0 {
            let w = (18.0 + d.roll(50) as f32).min(x + wide - at);
            let askew = d.roll(5) as f32 - 2.0;
            out.push((Rect::new(at, y + askew, w, 15.0 + d.roll(4) as f32), 1));
            at += w + 5.0;
        }
    };
    let mut y = 40.0;
    let mut row = 0;
    if head {
        let mut c = 1;
        while c < columns {
            let n = (2 + d.roll(2)).min(columns - c);
            let wide = left[c + n - 1] + widths[c + n - 1] - left[c];
            let text = (30.0 + d.roll(60) as f32).min(wide);
            put(d, left[c] + (wide - text) / 2.0, text, y);
            if n > 1 {
                truth.push((0, c, 1, n));
            }
            c += n;
        }
        y += step;
        row = 1;
    }
    let mut group = 0;
    for r in 0..=body {
        for c in 0..columns {
            if labels && c == 0 && r > 0 {
                if group > 0 {
                    group -= 1;
                    continue;
                }
                let n = (1 + d.roll(3)).min(body - r + 1);
                group = n - 1;
                if n > 1 {
                    truth.push((row + r, 0, n, 1));
                }
            } else if r > 0 && c > 0 && !labels && d.roll(12) == 0 {
                continue;
            }
            let wide = widths[c] * (0.35 + d.roll(65) as f32 / 100.0);
            let x = left[c] + (widths[c] - wide) * align[c] as f32 / 2.0;
            put(d, x, wide, y + r as f32 * step);
        }
    }
    (out, (row + body + 1, columns), truth)
}

#[test]
fn made_up_scans_are_read() {
    let mut d = Dice(0x9E37_79B9_7F4A_7C15);
    let (mut grids, mut merged, mut all_merged, mut wrong) = (0, 0, 0, 0);
    const MANY: usize = 1000;
    let mut time = std::time::Duration::ZERO;
    for _ in 0..MANY {
        let (boxes, want, truth) = made_up(&mut d);
        let start = std::time::Instant::now();
        let t = detect_open_tables(&boxes);
        time += start.elapsed();
        all_merged += truth.len();
        if t.len() == 1 && size(&t[0]) == want {
            grids += 1;
            let found = spans(&t[0]);
            merged += truth.iter().filter(|s| found.contains(s)).count();
            wrong += found.iter().filter(|s| !truth.contains(s)).count();
        }
    }
    let said = format!(
        "{grids}/{MANY} grids, {merged}/{all_merged} merged cells, {wrong} wrong, {:?} each",
        time / MANY as u32
    );
    println!("{said}");
    assert!(grids * 100 >= MANY * 97, "{said}");
    assert!(
        merged * 100 >= all_merged * 97 && wrong * 50 <= all_merged,
        "{said}"
    );
}
