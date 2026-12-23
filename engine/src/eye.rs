//! 사진에서 글자를 읽고 아이콘을 알아본다. 요소를 알려 주지 않는 화면에 쓴다. 글자 인식은 윈도우에 든 것이고, 사진은 메모리에만 둔다.
use windows::Globalization::Language;
use windows::Graphics::Imaging::*;
use windows::Media::Ocr::{OcrEngine, OcrLine};
use windows::Storage::Streams::{DataWriter, InMemoryRandomAccessStream};
use windows::core::HSTRING;

type R<T> = Result<T, String>;

/// `unit`은 글자 크기의 기준이다. 폰은 화면 너비, PC는 배율에 맞춘 값. 보통 글자가 이것의 서른째쯤이다.
pub struct Pic { pub w: usize, pub h: usize, unit: usize, px: Vec<u8> }

fn gray(bgra: &[u8]) -> Vec<u8> { bgra.as_chunks::<4>().0.iter().map(|c| ((c[2] as u32 * 77 + c[1] as u32 * 150 + c[0] as u32 * 29) >> 8) as u8).collect() }

/// 사진에서 찾은 글이나 아이콘.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Thing {
    /// 읽은 글. 아이콘이면 비어 있다
    pub text: String,
    /// 다시 읽었을 때 다르게 읽힌 것
    pub also: Vec<String>,
    pub at: [i32; 4],
}

type Box4 = [usize; 4];

fn no(e: windows::core::Error) -> String { format!("사진을 읽지 못함: {}", e.message()) }

impl Pic {
    /// jpg나 png를 푼다.
    pub fn open(file: &[u8]) -> R<Pic> {
        (|| {
            let s = InMemoryRandomAccessStream::new()?;
            let w = DataWriter::CreateDataWriter(&s)?;
            w.WriteBytes(file)?;
            w.StoreAsync()?.join()?;
            w.DetachStream()?;
            s.Seek(0)?;
            let d = BitmapDecoder::CreateAsync(&s)?.join()?;
            let px = d.GetPixelDataTransformedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Ignore, &BitmapTransform::new()?, ExifOrientationMode::IgnoreExifOrientation, ColorManagementMode::DoNotColorManage)?.join()?;
            Ok(Pic { w: d.PixelWidth()? as usize, h: d.PixelHeight()? as usize, unit: d.PixelWidth()? as usize, px: gray(&px.DetachPixelData()?) })
        })().map_err(no)
    }

    /// PC의 창에서 찍은 것(BGRA). `dpi`는 배율 (100%가 1).
    pub fn window(bgra: &[u8], w: usize, h: usize, dpi: f64) -> Pic { Pic { w, h, unit: (480.0 * dpi) as usize, px: gray(bgra) } }

    /// 찍는 것을 막은 창은 한 가지 색으로만 나온다.
    pub fn blank(&self) -> bool { self.px.iter().all(|p| p.abs_diff(self.px[0]) < 3) }

    /// 크기를 바꾼다. 줄일 때는 겹치는 칸의 평균, 늘릴 때는 사이를 이어 채운다.
    pub fn sized(&self, nw: usize, nh: usize) -> Pic {
        let (nw, nh) = (nw.max(1), nh.max(1));
        let mut px = Vec::with_capacity(nw * nh);
        let (kx, ky) = (self.w as f32 / nw as f32, self.h as f32 / nh as f32);
        for y in 0..nh {
            if ky > 1.0 || kx > 1.0 {
                let (y0, y1) = (y * self.h / nh, ((y + 1) * self.h / nh).max(y * self.h / nh + 1));
                for x in 0..nw {
                    let (x0, x1) = (x * self.w / nw, ((x + 1) * self.w / nw).max(x * self.w / nw + 1));
                    let sum: u32 = (y0..y1).map(|r| self.px[r * self.w + x0..r * self.w + x1].iter().map(|p| *p as u32).sum::<u32>()).sum();
                    px.push((sum / ((y1 - y0) * (x1 - x0)) as u32) as u8);
                }
                continue;
            }
            let fy = ((y as f32 + 0.5) * ky - 0.5).max(0.0);
            let (a, ty) = (fy as usize, fy.fract());
            let b = (a + 1).min(self.h - 1);
            for x in 0..nw {
                let fx = ((x as f32 + 0.5) * kx - 0.5).max(0.0);
                let (l, tx) = (fx as usize, fx.fract());
                let r = (l + 1).min(self.w - 1);
                let p = |y: usize, x: usize| self.px[y * self.w + x] as f32;
                px.push(((p(a, l) * (1.0 - tx) + p(a, r) * tx) * (1.0 - ty) + (p(b, l) * (1.0 - tx) + p(b, r) * tx) * ty) as u8);
            }
        }
        Pic { w: nw, h: nh, unit: (self.unit * nw / self.w.max(1)).max(1), px }
    }

    fn at(&self, x: usize, y: usize) -> u8 { self.px[y * self.w + x] }

    /// 글자나 아이콘으로 보이는 덩이들. 밝기가 갑자기 바뀌는 곳을 가로로 이어 붙여 찾는다.
    fn blobs(&self) -> Vec<Box4> {
        let (w, h, u) = (self.w, self.h, self.unit);
        let (join, high, drop) = ((u / 77).max(2), u / 7, (u / 360).max(1));
        let mut on = vec![false; w * h];
        for y in 0..h - 1 {
            let mut last = usize::MAX;
            for x in 0..w - 1 {
                let p = self.at(x, y);
                if p.abs_diff(self.at(x + 1, y)).max(p.abs_diff(self.at(x, y + 1))) < 28 { continue; }
                // 글자 사이의 틈을 메운다
                let from = if last != usize::MAX && x - last <= join { last } else { x };
                on[y * w + from..=y * w + x].fill(true);
                last = x;
            }
        }
        let (mut out, mut todo) = (vec![], vec![]);
        for i in 0..w * h {
            if !on[i] { continue; }
            on[i] = false;
            todo.push(i);
            let (mut b, mut n) = ([i % w, i / w, i % w, i / w], 0);
            while let Some(j) = todo.pop() {
                let (x, y) = (j % w, j / w);
                n += 1;
                b = [b[0].min(x), b[1].min(y), b[2].max(x), b[3].max(y)];
                // 받침처럼 위아래로 떨어진 조각도 한 덩이다
                for yy in y.saturating_sub(drop)..=(y + drop).min(h - 1) { for xx in x.saturating_sub(1)..=(x + 1).min(w - 1) {
                    let k = yy * w + xx;
                    if on[k] { on[k] = false; todo.push(k); }
                } }
            }
            // 속이 빈 것은 단추나 칸의 테두리다
            let hollow = n * 10 < (b[2] - b[0] + 1) * (b[3] - b[1] + 1) * 3;
            if b[3] - b[1] <= high && b[2] - b[0] >= 2 { out.push(([b[0], b[1], (b[2] + 2).min(w), (b[3] + 2).min(h)], hollow)); }
        }
        // 테두리 안에 다른 것이 있으면 안의 것만 남긴다. 안이 비었으면 아이콘일 수 있다
        let inside = |a: &Box4, b: &Box4| b[0] > a[0] + 1 && b[1] > a[1] + 1 && b[2] + 1 < a[2] && b[3] + 1 < a[3] && b[3] - b[1] >= u / 90;
        let frames: Vec<bool> = out.iter().map(|(a, hollow)| *hollow && a[2] - a[0] > u / 24 && out.iter().any(|(b, _)| inside(a, b))).collect();
        let out = out.into_iter().zip(frames).filter(|(_, f)| !f).map(|((b, _), _)| b).collect();
        let mut out = gather(out, u);
        out.retain(|b| { let (bw, bh) = (b[2] - b[0], b[3] - b[1]); bh >= u / 90 && bh <= high && bw >= u / 180 && bw.max(bh) >= u / 60 });
        out.sort_by_key(|b| (b[1], b[0]));
        out
    }

    /// `ink`가 1보다 작으면 흐린 획을 진하게 한다.
    /// 덩이마다 같은 크기로 한 줄씩 옮겨 적은 종이를 읽는다. 짧은 글은 외따로 있으면 못 읽어서 세 번 되풀이해 적는다.
    fn read_blobs(&self, blobs: &[Box4], tall: usize, wide: f32, ink: f32) -> R<Vec<([i32; 4], Vec<String>)>> {
        const WIDE: usize = 1500;
        let line = tall * 18 / 10;
        // 글자 인식이 받는 가장 큰 크기를 넘지 않게 나눈다
        let most = 9000 / line;
        if blobs.len() > most { return blobs.chunks(most).map(|b| self.read_blobs(b, tall, wide, ink)).collect::<R<Vec<_>>>().map(|v| v.concat()); }
        if blobs.is_empty() { return Ok(vec![]); }
        let mut sheet = Pic { w: WIDE, h: line * blobs.len() + 40, unit: WIDE, px: vec![255; WIDE * (line * blobs.len() + 40)] };
        let mut copies = vec![];
        for (n, b) in blobs.iter().enumerate() {
            let (bw, bh) = (b[2].min(self.w) - b[0], b[3].min(self.h) - b[1]);
            let cut = Pic { w: bw, h: bh, unit: bw, px: (0..bh).flat_map(|y| self.px[(b[1] + y) * self.w + b[0]..(b[1] + y) * self.w + b[0] + bw].iter().copied()).collect() };
            let k = (tall as f32 / bh as f32).min((WIDE - 60) as f32 / bw as f32).min(5.0);
            let c = cut.sized((bw as f32 * k * wide) as usize, (bh as f32 * k) as usize);
            // 흰 바탕에 검은 글로 맞춘다. 바탕은 테두리에서 가장 흔한 밝기
            let mut seen = [0u32; 32];
            for x in 0..c.w { seen[c.at(x, 0) as usize / 8] += 1; seen[c.at(x, c.h - 1) as usize / 8] += 1; }
            for y in 0..c.h { seen[c.at(0, y) as usize / 8] += 1; seen[c.at(c.w - 1, y) as usize / 8] += 1; }
            let back = seen.iter().enumerate().max_by_key(|(_, n)| **n).map_or(255, |(i, _)| i as i32 * 8 + 4);
            let most = c.px.iter().map(|p| (*p as i32 - back).abs()).max().unwrap_or(1).max(1);
            let times = if c.w < c.h * 5 { 3 } else { 1 };
            let step = c.w + tall;
            for t in 0..times {
                for y in 0..c.h { for x in 0..c.w {
                    let d = ((c.at(x, y) as i32 - back).abs() * 255 / most - 20).clamp(0, 255);
                    let d = if ink == 1.0 { d } else { ((d as f32 / 255.0).powf(ink) * 255.0) as i32 };
                    let at = (20 + n * line + (line - c.h) / 2 + y) * WIDE + 30 + t * step + x;
                    if x + 30 + t * step < WIDE { sheet.px[at] = (255 - d) as u8; }
                } }
            }
            copies.push((times, step));
        }
        let mut out: Vec<([i32; 4], Vec<String>)> = blobs.iter().map(|b| ([b[0] as i32, b[1] as i32, b[2] as i32, b[3] as i32], vec![])).collect();
        let mut got: Vec<Vec<Vec<(f32, String)>>> = copies.iter().map(|(t, _)| vec![vec![]; *t]).collect();
        for (t, r) in sheet.words()? {
            let n = (((r[1] + r[3]) / 2.0 - 20.0) / line as f32) as usize;
            if n >= blobs.len() { continue; }
            let i = ((((r[0] + r[2]) / 2.0 - 30.0).max(0.0) / copies[n].1 as f32) as usize).min(copies[n].0 - 1);
            got[n][i].push((r[0], t));
        }
        for (n, g) in got.into_iter().enumerate() {
            for mut one in g { one.sort_by(|a, b| a.0.total_cmp(&b.0)); let t = one.into_iter().map(|w| w.1).collect::<Vec<_>>().join(" "); if !t.is_empty() { out[n].1.push(t); } }
        }
        Ok(out)
    }

    fn words(&self) -> R<Vec<(String, [f32; 4])>> {
        (|| {
            let mut out = vec![];
            for l in ocr(self)? { for w in l.Words()? { let r = w.BoundingRect()?; out.push((w.Text()?.to_string_lossy(), [r.X, r.Y, r.X + r.Width, r.Y + r.Height])); } }
            Ok(out)
        })().map_err(no)
    }

    /// 화면을 통째로 읽는다. 글자가 작으면 키워서 읽는다.
    fn read(&self) -> R<Vec<(String, [i32; 4])>> {
        let most = 9000 / self.w.max(self.h).max(1);
        if self.unit < 800 && most >= 2 { return self.sized(self.w * 2, self.h * 2).read().map(|v| v.into_iter().map(|(t, r)| (t, r.map(|x| x / 2))).collect()); }
        let lines = (|| {
            let mut out = vec![];
            for l in ocr(self)? { out.extend(phrases(&l)?); }
            Ok(out)
        })().map_err(no)?;
        Ok(lines.into_iter().map(|(text, r)| (text, r.map(|v| v as i32))).collect())
    }

    /// 글과 아이콘을 모두 찾는다. 통째로 읽은 것과 덩이로 읽은 것을 맞대어 더 그럴듯한 쪽을 쓴다.
    pub fn scan(&self) -> R<Vec<Thing>> {
        // 크기마다 틀리는 글자가 다르다. 셋을 함께 읽어 모은다. 어느 셋이 나은지는 글자 크기에 따라 달라 재어서 정했다
        let ways = if self.unit < 800 { [(26, 1.0, 0.5), (26, 0.85, 1.0), (22, 1.25, 0.75)] } else { [(24, 1.25, 1.0), (46, 0.85, 1.0), (64, 1.0, 1.0)] };
        let blobs = self.blobs();
        let (whole, sheets) = std::thread::scope(|s| {
            // 글이 많은 창은 나눠 읽는다. 60개씩이면 480개도 0.3초 안에 읽는다
            let part = 60.max(blobs.len().div_ceil(8));
            let v: Vec<Vec<_>> = ways.into_iter().map(|(tall, wide, ink)| blobs.chunks(part).map(|b| s.spawn(move || self.read_blobs(b, tall, wide, ink))).collect()).collect();
            let join = |v: Vec<std::thread::ScopedJoinHandle<_>>| v.into_iter().map(|h| h.join().unwrap_or_else(|_| Err("사진을 읽지 못함".into()))).collect::<R<Vec<_>>>().map(|v| v.concat());
            (self.read(), v.into_iter().map(join).collect::<R<Vec<_>>>())
        });
        let (whole, mut sheets) = (whole?, sheets?);
        let mut used = vec![false; whole.len()];
        let mut out: Vec<Thing> = vec![];
        for (n, b) in blobs.iter().enumerate() {
            let at = b.map(|v| v as i32);
            let mut votes: Vec<(String, usize)> = vec![];
            // 쉼표만 다른 것은 같은 글이다. 쉼표는 놓치기 쉬우니 본 쪽을 믿는다
            let same = |a: &str, b: &str| squash(a).replace(',', "") == squash(b).replace(',', "");
            let mut vote = |t: String, n: usize| { let t = won(t); match votes.iter_mut().find(|v| same(&v.0, &t)) { Some(v) => { v.1 += n; if t.matches(',').count() > v.0.matches(',').count() { v.0 = t; } } None => votes.push((t, n)) } };
            for s in &mut sheets { let read = std::mem::take(&mut s[n].1); let n = read.len(); for t in read { vote(t, if n == 1 { 3 } else { 1 }); } }
            for (i, (t, w)) in whole.iter().enumerate() { if shared(&at, w) > 0.6 && shared(w, &at) > 0.6 { used[i] = true; vote(t.clone(), 3); } }
            // 글자 수에 견줘 너무 좁으면 글이 아니라 점이나 선이다
            votes.retain(|(t, _)| sense(t) > 0.5 && (at[2] - at[0]) as f32 > (at[3] - at[1]) as f32 * 0.25 * squash(t).chars().count() as f32);
            votes.sort_by(|a, b| (b.1 as f32 * sense(&b.0)).total_cmp(&(a.1 as f32 * sense(&a.0))));
            let mut votes = votes.into_iter().map(|v| v.0);
            let (text, also) = (votes.next().unwrap_or_default(), votes.collect());
            let (w, h) = (at[2] - at[0], at[3] - at[1]);
            // 글이 아니면서 가늘고 긴 것은 선이다
            if text.is_empty() && (w.min(h) < self.unit as i32 / 70 || w.max(h) > w.min(h) * 4) { continue; }
            out.push(Thing { text, also, at });
        }
        for (i, (t, at)) in whole.into_iter().enumerate() {
            if !used[i] && sense(&t) > 0.7 && t.chars().count() > 1 && !out.iter().any(|o| !o.text.is_empty() && (shared(&at, &o.at) > 0.5 || shared(&o.at, &at) > 0.5)) { out.push(Thing { text: t, also: vec![], at }); }
        }
        Ok(rows(out))
    }

    /// 누를 자리를 품은 단추의 테두리. 그 자리의 바탕과 같은 밝기로 이어진 곳을 따라간다. 화면 바탕이면 없다.
    pub fn button(&self, x: i32, y: i32) -> Option<[i32; 4]> {
        let k = (self.unit / 360).max(1);
        let p = self.sized(self.w / k, self.h / k);
        let (x, y) = ((x.max(0) as usize / k).min(p.w - 1), (y.max(0) as usize / k).min(p.h - 1));
        let near = || (y.saturating_sub(8)..(y + 9).min(p.h)).flat_map(|yy| (x.saturating_sub(8)..(x + 9).min(p.w)).map(move |xx| (xx, yy)));
        let mut seen = [0u32; 64];
        for (xx, yy) in near() { seen[p.at(xx, yy) as usize / 4] += 1; }
        let back = seen.iter().enumerate().max_by_key(|(_, n)| **n)?.0 as i32 * 4 + 2;
        let same = |xx: usize, yy: usize| (p.at(xx, yy) as i32 - back).abs() <= 5;
        let from = near().filter(|(xx, yy)| same(*xx, *yy)).min_by_key(|(xx, yy)| xx.abs_diff(x) + yy.abs_diff(y))?;
        let mut been = vec![false; p.w * p.h];
        let (mut todo, mut b, mut n) = (vec![from], [from.0, from.1, from.0, from.1], 0);
        been[from.1 * p.w + from.0] = true;
        while let Some((xx, yy)) = todo.pop() {
            n += 1;
            b = [b[0].min(xx), b[1].min(yy), b[2].max(xx), b[3].max(yy)];
            for (nx, ny) in [(xx.wrapping_sub(1), yy), (xx + 1, yy), (xx, yy.wrapping_sub(1)), (xx, yy + 1)] {
                if nx < p.w && ny < p.h && !been[ny * p.w + nx] && same(nx, ny) { been[ny * p.w + nx] = true; todo.push((nx, ny)); }
            }
        }
        (n * 4 < p.w * p.h && b[3] - b[1] < p.h / 3).then(|| [b[0], b[1], b[2] + 1, b[3] + 1].map(|v| (v * k) as i32))
    }

    /// 모양을 견줄 도장. 밝기의 차이는 빼고 모양만 남긴다. 밋밋한 곳은 도장이 없다.
    pub fn stamp(&self, at: [i32; 4]) -> Option<Stamp> {
        let c = |v: i32, m: usize| (v.max(0) as usize).min(m);
        let b = [c(at[0], self.w), c(at[1], self.h), c(at[2], self.w), c(at[3], self.h)];
        if b[2] < b[0] + 4 || b[3] < b[1] + 4 { return None; }
        let (w, h) = (b[2] - b[0], b[3] - b[1]);
        let s = Pic { w, h, unit: w, px: (b[1]..b[3]).flat_map(|y| self.px[y * self.w + b[0]..y * self.w + b[2]].iter().copied()).collect() }.sized(SIDE, SIDE);
        let mean = s.px.iter().map(|p| *p as f32).sum::<f32>() / s.px.len() as f32;
        let dev = (s.px.iter().map(|p| (*p as f32 - mean).powi(2)).sum::<f32>() / s.px.len() as f32).sqrt();
        if dev < 4.0 { return None; }
        Some(Stamp { size: [w as f32 / self.unit as f32, h as f32 / self.unit as f32], px: s.px.iter().map(|p| ((*p as f32 - mean) / dev * 24.0).clamp(-127.0, 127.0) as i8).collect() })
    }

    pub fn same(&self, o: &Pic) -> bool { (self.w, self.h) == (o.w, o.h) && self.px == o.px }

    /// 두 사진이 거의 같은지. 움직임이 끝났는지 볼 때 쓴다.
    pub fn still(&self, o: &Pic) -> bool { self.moving(o).is_some_and(|m| m.0 < STILL) }

    /// 달라진 칸 수와 그 칸들을 두른 네모. 사진을 가로 90, 세로 180칸으로 본다. 크기가 다르면 None
    fn moving(&self, o: &Pic) -> Option<(usize, [usize; 4])> {
        if (self.w, self.h) != (o.w, o.h) { return None; }
        let (a, b) = (self.sized(90, 180), o.sized(90, 180));
        let mut out = (0, [90, 180, 0, 0]);
        for (i, _) in a.px.iter().zip(&b.px).enumerate().filter(|(_, (a, b))| a.abs_diff(**b) > 12) {
            let ((x, y), r) = ((i % 90, i / 90), &mut out.1);
            *r = [r[0].min(x), r[1].min(y), r[2].max(x + 1), r[3].max(y + 1)];
            out.0 += 1;
        }
        Some(out)
    }

    /// 그 자리가 다른 사진에서도 그대로인지. 둘레까지 조금 넓혀 본다.
    pub fn calm(&self, o: &Pic, at: [i32; 4]) -> bool {
        if (self.w, self.h) != (o.w, o.h) { return false; }
        let by = self.unit as i32 / 60;
        let c = |v: i32, m: usize| (v.max(0) as usize).min(m);
        let b = [c(at[0] - by, self.w), c(at[1] - by, self.h), c(at[2] + by, self.w), c(at[3] + by, self.h)];
        if b[0] >= b[2] || b[1] >= b[3] { return false; }
        let off: usize = (b[1]..b[3]).map(|y| (y * self.w + b[0]..y * self.w + b[2]).filter(|i| self.px[*i].abs_diff(o.px[*i]) > 40).count()).sum();
        off * 100 <= (b[2] - b[0]) * (b[3] - b[1])
    }
}

/// 이보다 적은 칸이 달라지면 멎은 것으로 본다
const STILL: usize = 60;

/// 화면이 멎었는지 잇달아 찍은 사진으로 본다. 한자리에서 계속 움직이는 것(넘어가는 광고, 그림)은 기다려도 멎지 않는다.
#[derive(Default)]
pub struct Rest { at: Option<[usize; 4]>, times: u32 }

impl Rest {
    pub fn see(&mut self, was: &Pic, now: &Pic) -> bool {
        let Some((n, r)) = now.moving(was) else { *self = Rest::default(); return false };
        if n < STILL { return true; }
        let small = (r[2] - r[0]) * (r[3] - r[1]) * 5 < 90 * 180 * 2;
        let same = self.at.is_some_and(|a| r[0] + 4 >= a[0] && r[1] + 4 >= a[1] && r[2] <= a[2] + 4 && r[3] <= a[3] + 4);
        self.times = match (small, same) { (true, true) => self.times + 1, (true, false) => 1, _ => 0 };
        self.at = small.then_some(r);
        self.times >= 3
    }
}

const SIDE: usize = 24;

/// 아이콘의 모양. 크기는 글자 크기의 기준에 견준 것이라 사진 크기가 달라도 맞는다.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Stamp { size: [f32; 2], px: Vec<i8> }

impl Stamp {
    /// 얼마나 닮았는지. 1이면 같다. 크기가 다르면 0
    pub fn like(&self, o: &Stamp) -> f32 {
        if self.px.len() != o.px.len() || (0..2).any(|i| (self.size[i] - o.size[i]).abs() > 0.012 + 0.15 * self.size[i].max(o.size[i])) { return 0.0; }
        let dot = |a: &[i8], b: &[i8]| a.iter().zip(b).map(|(a, b)| *a as f32 * *b as f32).sum::<f32>();
        // 골랐을 때 색이 뒤집히는 아이콘도 같은 것이다
        dot(&self.px, &o.px).abs() / (dot(&self.px, &self.px) * dot(&o.px, &o.px)).sqrt().max(1.0)
    }
}

/// 모양에 붙인 이름. 앱마다 파일 하나에 두고, 그 앱을 볼 때 읽는다.
#[derive(Default)]
pub struct Names { file: std::path::PathBuf, list: Vec<(String, Stamp)> }

impl Names {
    pub fn of(app: &str) -> Names {
        let safe: String = app.chars().map(|c| if c.is_alphanumeric() || c == '.' || c == '_' || c == '-' { c } else { '_' }).collect();
        let file = crate::saved::dir().with_file_name("icons").join(format!("{safe}.json"));
        let list = std::fs::read(&file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default();
        Names { file, list }
    }

    fn like(&self, s: &Stamp) -> Option<usize> {
        self.list.iter().enumerate().map(|(i, (_, o))| (i, o.like(s))).filter(|(_, k)| *k > 0.88).max_by(|a, b| a.1.total_cmp(&b.1)).map(|(i, _)| i)
    }

    pub fn find(&self, s: &Stamp) -> Option<&str> { self.like(s).map(|i| self.list[i].0.as_str()) }

    /// 이름을 붙인다. 이미 아는 모양이면 이름을 바꾸고, 이름이 비면 잊는다.
    pub fn put(&mut self, name: &str, s: Stamp) -> R<()> {
        if let Some(i) = self.like(&s) { self.list.remove(i); }
        if !name.is_empty() { self.list.push((name.into(), s)); }
        // 앱이 바뀌면 옛 모양은 쓰이지 않는다. 오래된 것부터 버린다
        if self.list.len() > 300 { self.list.remove(0); }
        let bad = |e: std::io::Error| format!("이름을 저장하지 못함: {e}");
        std::fs::create_dir_all(self.file.parent().ok_or("폴더가 없음")?).map_err(bad)?;
        std::fs::write(&self.file, serde_json::to_vec(&self.list).map_err(|e| e.to_string())?).map_err(bad)
    }
}

/// 잘못 읽은 것까지 같은 말로 친다. 낱자(첫소리 · 가운뎃소리 · 받침)가 두 글자 말은 하나, 더 긴 말은 둘까지 달라도 된다. 숫자는 달라지면 안 된다.
pub fn alike(a: &str, b: &str) -> bool {
    let (a, b): (Vec<char>, Vec<char>) = (squash(a).to_lowercase().chars().collect(), squash(b).to_lowercase().chars().collect());
    if a == b { return !a.is_empty(); }
    let is = |c: &char| ('가'..='힣').contains(c);
    if a.len() != b.len() || a.len() < 2 { return false; }
    let mut off = 0;
    for (x, y) in a.iter().zip(&b).filter(|(x, y)| x != y) {
        if !is(x) || !is(y) { return false; }
        let (x, y) = (*x as u32 - 0xac00, *y as u32 - 0xac00);
        off += (x / 588 != y / 588) as usize + (x % 588 / 28 != y % 588 / 28) as usize + (x % 28 != y % 28) as usize;
    }
    off <= if a.len() == 2 { 1 } else { 2 }
}

/// 끝이 그 말인지. 단추 이름은 "84,300원 결제하기"처럼 앞에 다른 글이 붙는다.
pub fn ends_like(t: &str, word: &str) -> bool {
    let (t, n) = (squash(t), squash(word).chars().count());
    let all = t.chars().count();
    all >= n && alike(&t.chars().skip(all - n).collect::<String>(), word)
}

/// 원에는 소수가 없으니 `50.000원`의 점은 쉼표다.
fn won(t: String) -> String {
    if !t.ends_with('원') || !t.contains('.') { return t; }
    let c: Vec<char> = t.chars().collect();
    let digit = |i: usize| c.get(i).is_some_and(char::is_ascii_digit);
    (0..c.len()).map(|i| if c[i] == '.' && i > 0 && digit(i - 1) && (1..4).all(|k| digit(i + k)) && !digit(i + 4) { ',' } else { c[i] }).collect()
}

pub fn squash(t: &str) -> String { t.chars().filter(|c| !c.is_whitespace()).collect() }

/// `a`에서 `b`와 겹치는 몫
fn shared(a: &[i32; 4], b: &[i32; 4]) -> f32 {
    let (w, h) = (a[2].min(b[2]) - a[0].max(b[0]), a[3].min(b[3]) - a[1].max(b[1]));
    if w <= 0 || h <= 0 { 0.0 } else { (w * h) as f32 / ((a[2] - a[0]) * (a[3] - a[1])).max(1) as f32 }
}

/// 말이 되는 글자의 몫. 한국어 화면에서 한자나 홑낱자는 아이콘이나 뭉개진 글을 잘못 읽은 것이다.
fn sense(t: &str) -> f32 {
    let all: Vec<char> = t.chars().filter(|c| !c.is_whitespace()).collect();
    if all.is_empty() { return 0.0; }
    let hangul = all.iter().any(|c| ('가'..='힣').contains(c));
    let good = all.iter().map(|c| match c {
        '가'..='힣' | '0'..='9' => 1.0,
        'A'..='Z' | 'a'..='z' => if hangul { 0.6 } else { 0.9 },
        '.' | ',' | '-' | '+' | '%' | '/' | ':' | '(' | ')' | '!' | '?' | '·' | '•' | '₩' | '$' | '@' | '&' | '~' | '#' | '*' | '\'' | '"' | '[' | ']' | '_' | '=' | '…' | '>' | '<' => if all.len() > 1 { 0.8 } else { 0.0 },
        _ => -0.5,
    }).sum::<f32>() / all.len() as f32;
    // 글자 하나는 한글이나 숫자일 때만 믿는다
    if all.len() == 1 && !matches!(all[0], '가'..='힣' | '0'..='9') { 0.0 } else { good }
}

/// 조각을 구절로 묶는다: 품긴 것, 위아래로 붙은 받침, 옆으로 이어지는 낱말.
fn gather(mut v: Vec<Box4>, w: usize) -> Vec<Box4> {
    let over = |a: usize, b: usize, c: usize, d: usize| b.min(d).saturating_sub(a.max(c));
    let join = |a: &Box4, b: &Box4| -> bool {
        let (aw, ah, bw, bh) = (a[2] - a[0], a[3] - a[1], b[2] - b[0], b[3] - b[1]);
        let (ox, oy) = (over(a[0], a[2], b[0], b[2]), over(a[1], a[3], b[1], b[3]));
        let (tall, all) = (ah.max(bh), a[3].max(b[3]) - a[1].min(b[1]));
        if ox == aw.min(bw) && oy == ah.min(bh) { return tall <= w / 12; }
        let (gx, gy) = (a[0].max(b[0]).saturating_sub(a[2].min(b[2])), a[1].max(b[1]).saturating_sub(a[3].min(b[3])));
        if ox * 10 >= aw.min(bw) * 6 && gy <= w / 150 && all <= w / 16 { return true; }
        // 세로로 늘어선 점 세 개
        if ox * 10 >= aw.min(bw) * 6 && aw.max(bw) <= w / 45 && ah.min(bh) <= w / 45 && gy <= w / 40 && all <= w / 14 { return true; }
        oy * 2 >= ah.min(bh) && gx * 10 <= tall * 8 && all * 10 <= tall * 14 && tall <= w / 12
    };
    loop {
        let n = v.len();
        let mut i = 0;
        while i < v.len() {
            let mut j = i + 1;
            while j < v.len() {
                if join(&v[i], &v[j]) {
                    let b = v.swap_remove(j);
                    v[i] = [v[i][0].min(b[0]), v[i][1].min(b[1]), v[i][2].max(b[2]), v[i][3].max(b[3])];
                    j = i + 1;
                } else { j += 1; }
            }
            i += 1;
        }
        if v.len() == n { return v; }
    }
}

/// 사람이 읽는 차례로: 같은 높이의 것을 왼쪽부터.
fn rows(mut v: Vec<Thing>) -> Vec<Thing> {
    v.sort_by_key(|t| t.at[1] + t.at[3]);
    let mut out: Vec<Vec<Thing>> = vec![];
    for t in v {
        let mid = (t.at[1] + t.at[3]) / 2;
        match out.last_mut() { Some(r) if r.iter().any(|o| mid > o.at[1] && mid < o.at[3]) => r.push(t), _ => out.push(vec![t]) }
    }
    out.into_iter().flat_map(|mut r| { r.sort_by_key(|t| t.at[0]); r }).collect()
}

fn ocr(p: &Pic) -> windows::core::Result<Vec<OcrLine>> {
    let w = DataWriter::new()?;
    w.WriteBytes(&p.px)?;
    let b = SoftwareBitmap::CreateCopyFromBuffer(&w.DetachBuffer()?, BitmapPixelFormat::Gray8, p.w as i32, p.h as i32)?;
    let e = OcrEngine::TryCreateFromLanguage(&Language::CreateLanguage(&HSTRING::from("ko"))?).or_else(|_| OcrEngine::TryCreateFromUserProfileLanguages())?;
    Ok(e.RecognizeAsync(&b)?.join()?.Lines()?.into_iter().collect())
}

/// 한 줄로 읽힌 것을 넓게 벌어진 데서 나눈다. 「상품명 … 12,000원」은 두 덩이다.
fn phrases(l: &OcrLine) -> windows::core::Result<Vec<(String, [f32; 4])>> {
    let mut out: Vec<(String, [f32; 4])> = vec![];
    for w in l.Words()? {
        let (r, t) = (w.BoundingRect()?, w.Text()?.to_string_lossy());
        let at = [r.X, r.Y, r.X + r.Width, r.Y + r.Height];
        if let Some((s, b)) = out.last_mut() {
            let (gap, tall) = (at[0] - b[2], (b[3] - b[1]).max(at[3] - at[1]));
            if gap < tall * 1.2 {
                if gap > tall * 0.12 { s.push(' '); }
                s.push_str(&t);
                *b = [b[0].min(at[0]), b[1].min(at[1]), b[2].max(at[2]), b[3].max(at[3])];
                continue;
            }
        }
        out.push((t, at));
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn pic(name: &str) -> Pic { Pic::open(&std::fs::read(format!("{}/../tools/pics/{name}.jpg", env!("CARGO_MANIFEST_DIR"))).unwrap()).unwrap() }
    fn has(v: &[Thing], t: &str) -> bool { v.iter().any(|x| std::iter::once(&x.text).chain(&x.also).any(|r| alike(r, t))) }

    #[test]
    fn reads_a_screen() {
        for (name, want) in [("home", "모으기 이자|1,204원 받기|512,340원|가져오기|이체하기|98,700원|혜택|전체"), ("send", "이체|받는 분|김철수|입금계좌|50,000원|수수료|500원|이체하기"),
            ("pin", "비밀번호 입력|4|9|0|7|1|5|8|3|6|2"), ("all", "입출금 내역|최근 3개월|고객센터|전체")] {
            let v = pic(name).scan().unwrap();
            for w in want.split('|') { assert!(has(&v, w), "{name}: {w} 없음\n{v:#?}"); }
        }
    }

    #[test]
    fn icons_are_told_apart() {
        let (a, b) = (pic("home"), pic("all"));
        let of = |p: &Pic, x: i32, y: i32| p.scan().unwrap().iter().filter(|t| t.text.is_empty()).find(|t| x >= t.at[0] && x < t.at[2] && y >= t.at[1] && y < t.at[3]).and_then(|t| p.stamp(t.at)).unwrap();
        let (bell, bell2, gift) = (of(&a, 984, 109), of(&b, 984, 109), of(&a, 675, 2195));
        assert!(bell.like(&bell2) > 0.95 && bell.like(&gift) < 0.7, "{} {}", bell.like(&bell2), bell.like(&gift));
    }

    #[test]
    fn a_moving_ad_does_not_hold_us_up() {
        let base = pic("home");
        // (x, y)부터 가로 w 세로 h를 그 밝기로 칠한 사진
        let with = |[x, y, w, h]: [usize; 4], v: u8| { let mut p = pic("home"); for r in y..y + h { p.px[r * p.w + x..r * p.w + x + w].fill(v); } p };
        let ad = [54, 1300, 960, 500];
        let shots: Vec<Pic> = (0..6).map(|i| with(ad, 40 * i as u8)).collect();
        let mut rest = Rest::default();
        assert_eq!((0..4).map(|i| rest.see(&shots[i], &shots[i + 1])).collect::<Vec<_>>(), [false, false, true, true]);
        assert!(Rest::default().see(&base, &base));
        // 화면이 통째로 바뀌는 중이면 기다린다
        let (a, b) = (with([0, 0, 1080, 2316], 10), with([0, 0, 1080, 2316], 200));
        let mut rest = Rest::default();
        assert!((0..6).all(|i| if i % 2 == 0 { !rest.see(&a, &b) } else { !rest.see(&b, &a) }));
        // 움직이는 자리가 옮겨 다녀도 기다린다
        let mut rest = Rest::default();
        assert!((0..4).all(|i| !rest.see(&with([54, 100 + i * 500, 900, 300], 0), &with([54, 100 + i * 500, 900, 300], 200))));
        // 누를 자리만 그대로면 된다
        assert!(shots[0].calm(&shots[3], [330, 700, 500, 780]) && !shots[0].calm(&shots[3], [200, 1350, 400, 1420]) && !shots[0].still(&shots[3]));
    }

    #[test]
    fn a_button_has_edges() {
        let p = pic("home");
        let b = p.button(600, 728).unwrap();
        assert!((540..600).contains(&b[0]) && b[2] > 950 && b[3] - b[1] < 140, "{b:?}");
        assert_eq!(p.button(540, 1600), None, "화면 바탕");
        assert!(p.still(&pic("home")) && !p.still(&pic("send")));
    }

    #[test]
    fn won_has_no_fractions() {
        for (a, b) in [("50.000원", "50,000원"), ("1.284.900원", "1,284,900원"), ("3.5%", "3.5%"), ("0.0001원", "0.0001원"), ("2026.12.24", "2026.12.24")] { assert_eq!(won(a.into()), b); }
    }

    #[test]
    fn misread_words_are_the_same_word() {
        for (a, b) in [("이세하기", "이체하기"), ("이제 하기", "이체하기"), ("비일번호", "비밀번호"), ("결세", "결제"), ("승이", "승인")] { assert!(alike(a, b), "{a} {b}"); }
        for (a, b) in [("가져오기", "이체하기"), ("결과", "결제"), ("이자", "이체"), ("주문내역", "주문하기"), ("500원", "50원"), ("", "승인")] { assert!(!alike(a, b), "{a} {b}"); }
    }

    /// PC의 9pt 글자. 셋에 하나는 색이 칠해진 단추 위에 있다.
    #[test]
    fn reads_small_letters() {
        let p = Pic { unit: 480, ..Pic::open(&std::fs::read(concat!(env!("CARGO_MANIFEST_DIR"), "/../tools/pics/pc.png")).unwrap()).unwrap() };
        let want: Vec<&str> = "받는 분|김철수|이체금액|50,000원|수수료|500원|이체하기|뒤로|보내는 분|이영희|입금계좌|111-22-333333|잔액|최근 거래 내역이 없습니다|가져오기|저장|취소|확인|설정|파일 열기|다음 단계로|주문하기|결제수단|신용카드|배송지 변경|총 결제금액|1,284,900원|2026-12-24|도움말|로그아웃|박지민|최유진|환경 설정|새로 만들기|삭제|인쇄".split('|').collect();
        assert_eq!(p.blobs().len(), want.len());
        let v = p.scan().unwrap();
        let miss: Vec<_> = want.into_iter().filter(|w| !has(&v, w)).collect();
        assert!(miss.len() <= 2, "못 읽음: {miss:?}");
    }

    /// 어떻게 읽는지 본다. PC 화면이면 PC_UNIT=480도 준다: PC_EYE=파일;파일 cargo test --release bench -- --ignored --nocapture
    #[test]
    #[ignore]
    fn bench() {
        for f in std::env::var("PC_EYE").unwrap().split(';') {
            let mut p = Pic::open(&std::fs::read(f).unwrap()).unwrap();
            if let Ok(u) = std::env::var("PC_UNIT") { p.unit = u.parse().unwrap(); }
            let t = std::time::Instant::now();
            for t in p.scan().unwrap() { println!("   {:?} {:?} {:?}", t.at, t.text, t.also); }
            println!("-- {f} {}ms", t.elapsed().as_millis());
        }
    }
}
