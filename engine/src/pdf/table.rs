//! Tablas de un PDF: las que tienen líneas y las que solo están alineadas.

use super::extract::{Bbox, Rule, Word};
use super::layout::{Seg, join_words};

pub struct Found {
    pub bbox: Bbox,
    pub rows: Vec<Vec<String>>,
}

const TOL: f32 = 3.0;

/// Une valores casi iguales y devuelve sus centros ordenados.
fn cluster(mut v: Vec<f32>) -> Vec<f32> {
    v.sort_by(f32::total_cmp);
    let mut out: Vec<(f32, f32, u32)> = Vec::new();
    for x in v {
        match out.last_mut() {
            Some((last, sum, n)) if x - *last < TOL => {
                *last = x;
                *sum += x;
                *n += 1;
            }
            _ => out.push((x, x, 1)),
        }
    }
    out.into_iter().map(|(_, s, n)| s / n as f32).collect()
}

struct Sets(Vec<usize>);

impl Sets {
    fn new(n: usize) -> Self {
        Sets((0..n).collect())
    }
    fn root(&mut self, mut i: usize) -> usize {
        while self.0[i] != i {
            self.0[i] = self.0[self.0[i]];
            i = self.0[i];
        }
        i
    }
    fn join(&mut self, a: usize, b: usize) {
        let (a, b) = (self.root(a), self.root(b));
        self.0[a.max(b)] = a.min(b);
    }
}

/// Extrae las tablas con rejilla; sus palabras se retiran de `words`.
pub fn ruled(rules: &[Rule], words: &mut Vec<Word>) -> Vec<Found> {
    // Dibujos vectoriales con miles de trazos no son tablas.
    if rules.len() > 6000 {
        return Vec::new();
    }
    let mut sets = Sets::new(rules.len());
    for (i, h) in rules.iter().enumerate().filter(|(_, r)| r.horizontal) {
        for (j, v) in rules.iter().enumerate().filter(|(_, r)| !r.horizontal) {
            if v.at > h.from - TOL && v.at < h.to + TOL && h.at > v.from - TOL && h.at < v.to + TOL {
                sets.join(i, j);
            }
        }
    }
    let mut groups: std::collections::BTreeMap<usize, Vec<Rule>> = Default::default();
    for (i, r) in rules.iter().enumerate() {
        groups.entry(sets.root(i)).or_default().push(*r);
    }
    let mut out = Vec::new();
    for g in groups.into_values() {
        if let Some(t) = grid(&g, words) {
            out.push(t);
        }
    }
    out
}

fn grid(rules: &[Rule], words: &mut Vec<Word>) -> Option<Found> {
    let ys = cluster(rules.iter().filter(|r| r.horizontal).map(|r| r.at).collect());
    let xs = cluster(rules.iter().filter(|r| !r.horizontal).map(|r| r.at).collect());
    if ys.len() < 2 || xs.len() < 3 || ys.len() > 500 || xs.len() > 100 {
        return None;
    }
    let (nr, nc) = (ys.len() - 1, xs.len() - 1);
    let bbox = Bbox { x0: xs[0], y0: ys[0], x1: xs[nc], y1: ys[nr] };
    let cut = |horizontal: bool, at: f32, mid: f32| {
        rules.iter().any(|r| r.horizontal == horizontal && (r.at - at).abs() < TOL + 0.5 && r.from - 1.0 < mid && r.to + 1.0 > mid)
    };
    let mut cells = Sets::new(nr * nc);
    for r in 0..nr {
        for c in 0..nc {
            if c + 1 < nc && !cut(false, xs[c + 1], (ys[r] + ys[r + 1]) / 2.0) {
                cells.join(r * nc + c, r * nc + c + 1);
            }
            if r + 1 < nr && !cut(true, ys[r + 1], (xs[c] + xs[c + 1]) / 2.0) {
                cells.join(r * nc + c, (r + 1) * nc + c);
            }
        }
    }
    let mut content: Vec<Vec<usize>> = vec![Vec::new(); nr * nc];
    for (i, w) in words.iter().enumerate() {
        let (x, y) = (w.bbox.cx(), w.bbox.cy());
        if bbox.holds(x, y) {
            let c = xs[1..].iter().position(|e| x <= *e).unwrap_or(nc - 1);
            let r = ys[1..].iter().position(|e| y <= *e).unwrap_or(nr - 1);
            content[cells.root(r * nc + c)].push(i);
        }
    }
    let filled: Vec<usize> = (0..nr * nc).filter(|i| !content[*i].is_empty()).collect();
    let columns: std::collections::BTreeSet<usize> = filled.iter().map(|i| i % nc).collect();
    if filled.len() < 2 || columns.len() < 2 {
        return None;
    }
    let text = |ids: &[usize]| join_words(ids.iter().map(|i| &words[*i]).collect());
    let mut rows: Vec<Vec<String>> = Vec::new();
    for r in 0..nr {
        let ids: Vec<usize> = (0..nc).map(|c| cells.root(r * nc + c)).collect();
        let own = ids.iter().all(|i| i / nc == r) && (r + 1 == nr || (0..nc).all(|c| cells.root((r + 1) * nc + c) / nc != r));
        // Sin líneas entre filas, las filas se deducen de las líneas de texto.
        if let Some(split) = own.then(|| split_rows(&ids, &content, words)).flatten() {
            rows.extend(split);
        } else {
            rows.push(ids.iter().map(|i| text(&content[*i])).collect());
        }
    }
    rows.retain(|r| r.iter().any(|c| !c.is_empty()));
    // Columnas vacías por líneas dobles o márgenes.
    let keep: Vec<bool> = (0..nc).map(|c| rows.iter().any(|r| !r[c].is_empty())).collect();
    for r in &mut rows {
        let mut k = keep.iter();
        r.retain(|_| *k.next().unwrap());
    }
    if rows.len() < 2 {
        return None;
    }
    let mut used: Vec<usize> = content.into_iter().flatten().collect();
    used.sort_unstable();
    let mut i = 0;
    words.retain(|_| {
        i += 1;
        used.binary_search(&(i - 1)).is_err()
    });
    Some(Found { bbox, rows })
}

/// Divide una banda de celdas altas si sus textos comparten líneas base.
fn split_rows(ids: &[usize], content: &[Vec<usize>], words: &[Word]) -> Option<Vec<Vec<String>>> {
    let mut lines: Vec<f32> = Vec::new();
    let base = |id: usize| cluster(content[id].iter().map(|i| words[*i].baseline).collect());
    for id in ids {
        lines.extend(base(*id));
    }
    let lines = cluster(lines);
    let mut distinct = ids.to_vec();
    distinct.dedup();
    let filled: Vec<usize> = distinct.into_iter().filter(|i| !content[*i].is_empty()).collect();
    let aligned = filled.iter().filter(|i| base(**i).len() == lines.len()).count();
    if lines.len() < 3 || filled.len() < 2 || aligned * 3 < filled.len() * 2 {
        return None;
    }
    Some(
        lines
            .iter()
            .map(|y| {
                ids.iter()
                    .map(|id| join_words(content[*id].iter().map(|i| &words[*i]).filter(|w| (w.baseline - y).abs() < TOL + 1.0).collect()))
                    .collect()
            })
            .collect(),
    )
}

struct Row {
    y: f32,
    size: f32,
    segs: Vec<Seg>,
}

/// Extrae tablas sin líneas: filas consecutivas con columnas alineadas.
pub fn aligned(segs: &mut Vec<Seg>) -> Vec<Found> {
    let mut all = std::mem::take(segs);
    all.sort_by(|a, b| a.baseline.total_cmp(&b.baseline));
    let mut rows: Vec<Row> = Vec::new();
    for s in all {
        match rows.last_mut() {
            Some(r) if (s.baseline - r.y).abs() < 0.45 * s.size.min(r.size) => r.segs.push(s),
            _ => rows.push(Row { y: s.baseline, size: s.size, segs: vec![s] }),
        }
    }
    for r in &mut rows {
        r.segs.sort_by(|a, b| a.bbox.x0.total_cmp(&b.bbox.x0));
    }
    let mut out = Vec::new();
    let mut i = 0;
    let mut free: Vec<Row> = Vec::new();
    let mut rest = rows.into_iter().map(Some).collect::<Vec<_>>();
    while i < rest.len() {
        let n = run_length(&rest[i..]);
        let taken = (3..=n).rev().find_map(|n| {
            let run: Vec<&Row> = rest[i..i + n].iter().flatten().collect();
            Some((n, build(&run)?))
        });
        match taken {
            Some((n, t)) => {
                out.push(t);
                i += n;
            }
            None => {
                free.extend(rest[i].take());
                i += 1;
            }
        }
    }
    segs.extend(free.into_iter().flat_map(|r| r.segs));
    out
}

/// Filas seguidas que podrían ser una tabla (empieza y acaba en varias columnas).
fn run_length(rows: &[Option<Row>]) -> usize {
    let rows: Vec<&Row> = rows.iter().map_while(Option::as_ref).collect();
    if rows.first().is_none_or(|r| r.segs.len() < 2) {
        return 0;
    }
    let mut end = 1;
    for i in 1..rows.len().min(400) {
        let gap = rows[i].y - rows[i - 1].y;
        if gap > 3.2 * rows[i].size.max(rows[i - 1].size) || (rows[i].segs.len() < 2 && rows[i - 1].segs.len() < 2) {
            break;
        }
        if rows[i].segs.len() >= 2 {
            end = i + 1;
        }
    }
    end
}

fn build(run: &[&Row]) -> Option<Found> {
    let k = {
        let mut counts: std::collections::BTreeMap<usize, usize> = Default::default();
        for r in run.iter().filter(|r| r.segs.len() >= 2) {
            *counts.entry(r.segs.len()).or_default() += 1;
        }
        // El número de columnas es el mayor que se repite de verdad.
        let most = counts.values().copied().max()?;
        *counts.iter().rev().find(|(_, n)| **n * 2 >= most)?.0
    };
    let full: Vec<&&Row> = run.iter().filter(|r| r.segs.len() == k).collect();
    if full.len() < if k >= 3 { 2 } else { 3 } || full.len() * 5 < run.len() * 2 {
        return None;
    }
    let cols: Vec<(f32, f32)> =
        (0..k).map(|c| full.iter().fold((f32::MAX, f32::MIN), |m, r| (m.0.min(r.segs[c].bbox.x0), m.1.max(r.segs[c].bbox.x1)))).collect();
    if cols.windows(2).any(|w| w[0].1 > w[1].0) {
        return None;
    }
    let texts = |c: usize| full.iter().map(move |r| r.segs[c].text());
    let mean = |c: usize| texts(c).map(|t| t.chars().count()).sum::<usize>() / full.len();
    let long = (0..k).filter(|c| mean(*c) > if k == 2 { 32 } else { 45 }).count();
    // Texto corrido en columnas, no una tabla.
    if long >= 2 || (k == 2 && mean(0) > 32 && mean(1) > 20) {
        return None;
    }
    if texts(0).all(|t| super::layout::marker(&format!("{t} x")).is_some() && t.chars().count() <= 4) && k == 2 {
        return None;
    }
    let mut rows: Vec<(f32, Vec<String>)> = Vec::new();
    let mut gaps: Vec<f32> = full.windows(2).map(|w| w[1].y - w[0].y).collect();
    gaps.sort_by(f32::total_cmp);
    let gap = gaps[gaps.len() / 2];
    let mut last_y = run[0].y;
    let mut bbox = run[0].segs[0].bbox;
    for r in run {
        let mut cells = vec![String::new(); k];
        for s in &r.segs {
            // Una línea que atraviesa varias columnas no pertenece a la tabla.
            let crossed = cols.iter().filter(|c| s.bbox.x0 < c.1 && s.bbox.x1 > c.0).count();
            if r.segs.len() == 1 && crossed > 1 {
                return None;
            }
            let c = (0..k).min_by(|a, b| {
                let d = |i: usize| {
                    let (x0, x1) = cols[i];
                    (s.bbox.x0.max(x0) - s.bbox.x1.min(x1)).max(-s.bbox.width())
                };
                d(*a).total_cmp(&d(*b))
            })?;
            if !cells[c].is_empty() {
                cells[c].push(' ');
            }
            cells[c].push_str(&s.text());
            bbox = bbox.union(&s.bbox);
        }
        // Continuación de una celda partida en varias líneas.
        let wraps = r.segs.len() < k && r.y - last_y < if cells[0].is_empty() { 1.05 * gap.max(1.4 * r.size) } else { 0.8 * gap };
        last_y = r.y;
        match rows.last_mut() {
            Some((_, prev)) if wraps => {
                for (p, c) in prev.iter_mut().zip(cells).filter(|(_, c)| !c.is_empty()) {
                    if !p.is_empty() {
                        p.push(' ');
                    }
                    p.push_str(&c);
                }
            }
            _ => rows.push((r.y, cells)),
        }
    }
    (rows.len() >= 3 || (rows.len() == 2 && k >= 3)).then(|| Found { bbox, rows: rows.into_iter().map(|r| r.1).collect() })
}
