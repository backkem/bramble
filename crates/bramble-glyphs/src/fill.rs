//! Shapes to coverage: each edge adds, to the pixels it passes, how much it changes from there to the right. The sums along a
//! row are then how much of each pixel is covered.

/// The edges of a shape, gathered.
#[derive(Debug)]
pub(crate) struct Fill {
    width: usize,
    height: usize,
    /// A cell more than a row is wide, for what an edge at its end adds.
    sums: Vec<f32>,
}

impl Fill {
    pub(crate) fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            sums: vec![0.0; (width + 2) * height],
        }
    }

    pub(crate) fn line(&mut self, from: (f32, f32), to: (f32, f32)) {
        if from.1 == to.1 {
            return;
        }
        let (way, (x, top), (end, foot)) = if from.1 < to.1 {
            (1.0, from, to)
        } else {
            (-1.0, to, from)
        };
        let slope = (end - x) / (foot - top);
        let high = self.height as f32;
        let (first, last) = (top.max(0.0), foot.min(high));
        let mut at = x + (first - top) * slope;
        let mut y = first;
        while y < last {
            let row = y as usize;
            let next = (row as f32 + 1.0).min(last);
            let there = at + (next - y) * slope;
            self.pass(row, at, there, way * (next - y));
            (at, y) = (there, next);
        }
    }

    /// An edge within one row, from `a` to `b`, that covers `part` of the row's height.
    fn pass(&mut self, row: usize, a: f32, b: f32, part: f32) {
        let wide = self.width as f32;
        let (left, right) = (a.min(b).clamp(0.0, wide), a.max(b).clamp(0.0, wide));
        let sums = &mut self.sums[row * (self.width + 2)..][..self.width + 2];
        let (first, last) = (left as usize, right.ceil() as usize);
        if last <= first + 1 {
            let right_of = (left + right) / 2.0 - first as f32;
            sums[first] += part * (1.0 - right_of);
            sums[first + 1] += part * right_of;
            return;
        }
        // Over several pixels: what lies to its right grows from one to the next as the edge goes.
        let step = part / (right - left);
        let mut before = 0.0;
        for (pixel, sum) in sums.iter_mut().enumerate().take(last).skip(first) {
            let (from, to) = (left.max(pixel as f32), right.min(pixel as f32 + 1.0));
            let share = (to - from) * step;
            let covered = share * (pixel as f32 + 1.0 - (from + to) / 2.0);
            *sum += before + covered;
            before = share - covered;
        }
        sums[last] += before;
    }

    /// A curve of the second degree.
    pub(crate) fn curve(&mut self, from: (f32, f32), over: (f32, f32), to: (f32, f32)) {
        let bend = (from.0 - 2.0 * over.0 + to.0).abs() + (from.1 - 2.0 * over.1 + to.1).abs();
        // Never further off than a twentieth of a pixel.
        let steps = (bend * 5.0).sqrt().ceil().clamp(1.0, 64.0);
        let mut last = from;
        for step in 1..=steps as u32 {
            let t = step as f32 / steps;
            let (a, b, c) = ((1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t), t * t);
            let next = (
                a * from.0 + b * over.0 + c * to.0,
                a * from.1 + b * over.1 + c * to.1,
            );
            self.line(last, next);
            last = next;
        }
    }

    pub(crate) fn rectangle(&mut self, left: f32, top: f32, right: f32, foot: f32) {
        self.line((left, foot), (left, top));
        self.line((right, top), (right, foot));
    }

    /// Writes what is covered, rows of `width`, and begins anew.
    pub(crate) fn cover(&mut self, width: usize, coverage: &mut [u8]) {
        for (row, sums) in coverage
            .chunks_mut(width)
            .zip(self.sums.chunks_mut(self.width + 2))
        {
            let mut sum = 0.0;
            for (pixel, more) in row.iter_mut().zip(&*sums) {
                sum += more;
                *pixel = (sum.abs().min(1.0) * 255.0 + 0.5) as u8;
            }
            sums.fill(0.0);
        }
    }
}
