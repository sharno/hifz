//! Decodes every page of an archive and checks its tokens against the page JSON.
//! cargo run --release -p book --example glyphs -- ARCHIVE BOOK
use book::{Line, glyphs};
use std::{env, fs};

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let args: Vec<String> = env::args().skip(1).collect();
    let bytes = fs::read(&args[0])?;
    let (shared, pages) = glyphs::split(&bytes)?;
    let opening = std::time::Instant::now();
    let g = glyphs::Glyphs::open(shared)?;
    println!(
        "shared {} bytes opened in {:?}",
        shared.len(),
        opening.elapsed()
    );
    let started = std::time::Instant::now();
    for (i, stream) in pages.iter().enumerate() {
        let n = i + 1;
        let page = g.page(stream)?;
        let lines: Vec<Line> =
            serde_json::from_slice(&fs::read(format!("{}/pages/{n}.json", args[1]))?)?;
        let rows: Vec<usize> = lines
            .iter()
            .filter_map(|l| match l {
                Line::Text(t) => Some(t.len()),
                _ => None,
            })
            .collect();
        let got: Vec<usize> = page.rows.iter().map(Vec::len).collect();
        assert_eq!(rows, got, "page {n}");
        let outlines = page.outlines(n as u16);
        assert!(
            outlines.iter().flatten().all(|(_, c)| !c.is_empty()),
            "page {n} empty token"
        );
    }
    println!("{} pages ok in {:?}", pages.len(), started.elapsed());
    // DUMP=N prints page N's numbers in path order, for the web port's check.
    if let Some(n) = env::var("DUMP").ok().and_then(|n| n.parse::<usize>().ok()) {
        let page = g.page(pages[n - 1])?;
        let rows: Vec<Vec<(u32, Vec<f32>)>> = page
            .outlines(n as u16)
            .into_iter()
            .map(|row| {
                row.into_iter()
                    .map(|(advance, contours)| {
                        let numbers = contours
                            .iter()
                            .flat_map(|c| {
                                [c.start.0, c.start.1].into_iter().chain(
                                    c.segments.iter().flat_map(|s| match *s {
                                        glyphs::Segment::Line((x, y)) => vec![x, y],
                                        glyphs::Segment::Quad((a, b), (x, y)) => vec![a, b, x, y],
                                    }),
                                )
                            })
                            .collect();
                        (advance, numbers)
                    })
                    .collect()
            })
            .collect();
        fs::write(
            format!("{}/dump-{n}.json", env::var("OUT")?),
            serde_json::to_vec(&rows)?,
        )?;
    }
    Ok(())
}
