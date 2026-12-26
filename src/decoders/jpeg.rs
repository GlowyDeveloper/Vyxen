use crate::{
    Vector2,
    decoders::{bitreader::MSBBitReader, huffman::HuffmanTable, read_u16_be},
    error::{CoreError, Error},
};

const MAX_PIXELS: usize = 1 << 27;

const ZIGZAG: [usize; 64] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63,
];

const FAST_BITS: u32 = 9;
const FAST_SIZE: usize = 1 << FAST_BITS;

struct HuffTable {
    codes: HuffmanTable<u8>,
    fast_ac: [i32; FAST_SIZE],
}

struct Component {
    id: u8,
    h: usize,
    v: usize,
    tq: usize,
    width: usize,
    height: usize,
    stride: usize,
    coeffs: Vec<[i16; 64]>,
    samples: Vec<u8>,
    scale: Option<[f32; 64]>,
}

struct Frame {
    width: usize,
    height: usize,
    progressive: bool,
    h_max: usize,
    v_max: usize,
    mcus_x: usize,
    mcus_y: usize,
    comps: Vec<Component>,
}

struct ScanComponent<'a> {
    index: usize,
    dc: Option<&'a HuffTable>,
    ac: Option<&'a HuffTable>,
}

struct ScanParams {
    ss: usize,
    se: usize,
    ah: u8,
    al: u8,
}

fn byte_at(data: &[u8], pos: usize) -> Result<u8, CoreError> {
    data.get(pos)
        .copied()
        .ok_or(CoreError::UnexpectedEof(pos, data.len()))
}

fn next_marker(data: &[u8], pos: &mut usize) -> Option<u8> {
    while *pos + 1 < data.len() {
        let (a, b) = (data[*pos], data[*pos + 1]);
        *pos += 1;
        if a == 0xFF && b != 0xFF && b != 0x00 {
            *pos += 1;
            return Some(b);
        }
    }
    None
}

fn entropy_segments(data: &[u8], pos: &mut usize) -> Vec<Vec<u8>> {
    let mut segments = Vec::new();
    let mut current = Vec::new();
    while let Some(rest) = data.get(*pos..).filter(|r| !r.is_empty()) {
        let run = rest.iter().position(|&b| b == 0xFF).unwrap_or(rest.len());
        current.extend_from_slice(&rest[..run]);
        *pos += run;
        if run == rest.len() {
            break;
        }
        match data.get(*pos + 1) {
            Some(0x00) => {
                current.push(0xFF);
                *pos += 2;
            }
            Some(0xFF) => *pos += 1,
            Some(0xD0..=0xD7) => {
                segments.push(std::mem::take(&mut current));
                *pos += 2;
            }
            _ => break,
        }
    }
    segments.push(current);
    segments
}

fn build_huffman_table(counts: &[u8], symbols: &[u8]) -> Result<HuffTable, CoreError> {
    let mut entries = Vec::with_capacity(symbols.len());
    let mut fast_ac = [0; FAST_SIZE];
    let mut symbols = symbols.iter();
    let mut code = 0u32;
    for (i, &count) in counts.iter().enumerate() {
        let len = i as u32 + 1;
        for &symbol in symbols.by_ref().take(count as usize) {
            if code >= 1 << len {
                return Err(CoreError::InvalidData("Oversubscribed Huffman table"));
            }
            entries.push((code, len as u8, symbol));

            let (run, size) = ((symbol >> 4) as i32, (symbol & 0x0F) as u32);
            if size != 0 && len + size <= FAST_BITS {
                let spare = FAST_BITS - len - size;
                for bits in 0..1u32 << size {
                    let base = ((code << size | bits) << spare) as usize;
                    let packed = extend(bits as i32, size) << 16 | run << 8 | (len + size) as i32;
                    fast_ac[base..base + (1 << spare)].fill(packed);
                }
            }
            code += 1;
        }
        code <<= 1;
    }
    Ok(HuffTable {
        codes: HuffmanTable::from_codes(&entries)?,
        fast_ac,
    })
}

#[inline(always)]
fn decode_symbol(reader: &mut MSBBitReader, table: &HuffTable) -> Result<u8, CoreError> {
    let fast = table.codes.fast();
    if fast.max_len() == 0 {
        return Err(CoreError::InvalidData("Empty Huffman table"));
    }

    let peeked = reader.peek_bits(fast.max_len());
    let (symbol, len) = fast
        .lookup(peeked)
        .ok_or(CoreError::InvalidData("Invalid Huffman code"))?;

    reader.read_bits(len)?;
    Ok(symbol)
}

fn required(table: Option<&HuffTable>) -> Result<&HuffTable, CoreError> {
    table.ok_or(CoreError::InvalidData("Missing Huffman table"))
}

#[inline(always)]
fn extend(v: i32, s: u32) -> i32 {
    if v < 1 << (s - 1) {
        v - (1 << s) + 1
    } else {
        v
    }
}

fn receive_extend(reader: &mut MSBBitReader, s: u8) -> Result<i32, CoreError> {
    if s == 0 {
        return Ok(0);
    }
    if s > 16 {
        return Err(CoreError::InvalidData("Invalid coefficient size"));
    }
    Ok(extend(reader.read_bits(s)? as i32, s as u32))
}

fn decode_sequential(
    reader: &mut MSBBitReader,
    comp: &ScanComponent,
    block: &mut [i16; 64],
    pred: &mut i32,
) -> Result<bool, CoreError> {
    let size = decode_symbol(reader, required(comp.dc)?)?;
    *pred = pred.wrapping_add(receive_extend(reader, size)?);
    block[0] = *pred as i16;

    let table = required(comp.ac)?;
    let mut has_ac = false;
    let mut k = 1;
    while k < 64 {
        let fast = table.fast_ac[reader.peek_bits(FAST_BITS as u8) as usize];
        if fast != 0 {
            k += (fast >> 8) as usize & 0x0F;
            if k >= 64 {
                return Err(CoreError::InvalidData("AC coefficient out of range"));
            }
            reader.read_bits(fast as u8)?;
            block[ZIGZAG[k]] = (fast >> 16) as i16;
        } else {
            let rs = decode_symbol(reader, table)?;
            let (run, size) = ((rs >> 4) as usize, rs & 0x0F);
            if size == 0 {
                if run != 15 {
                    break;
                }
                k += 16;
                continue;
            }
            k += run;
            if k >= 64 {
                return Err(CoreError::InvalidData("AC coefficient out of range"));
            }
            block[ZIGZAG[k]] = receive_extend(reader, size)? as i16;
        }
        has_ac = true;
        k += 1;
    }
    Ok(has_ac)
}

fn decode_dc_progressive(
    reader: &mut MSBBitReader,
    comp: &ScanComponent,
    block: &mut [i16; 64],
    pred: &mut i32,
    scan: &ScanParams,
) -> Result<(), CoreError> {
    if scan.ah == 0 {
        let size = decode_symbol(reader, required(comp.dc)?)?;
        *pred = pred.wrapping_add(receive_extend(reader, size)?);
        block[0] = (*pred << scan.al) as i16;
    } else if reader.read_bits(1)? != 0 {
        block[0] |= 1 << scan.al;
    }
    Ok(())
}

fn decode_ac_first(
    reader: &mut MSBBitReader,
    comp: &ScanComponent,
    block: &mut [i16; 64],
    eob_run: &mut u32,
    scan: &ScanParams,
) -> Result<(), CoreError> {
    if *eob_run > 0 {
        *eob_run -= 1;
        return Ok(());
    }

    let table = required(comp.ac)?;
    let mut k = scan.ss;
    while k <= scan.se {
        let fast = table.fast_ac[reader.peek_bits(FAST_BITS as u8) as usize];
        if fast != 0 {
            k += (fast >> 8) as usize & 0x0F;
            if k > scan.se {
                return Err(CoreError::InvalidData("AC coefficient out of range"));
            }
            reader.read_bits(fast as u8)?;
            block[ZIGZAG[k]] = ((fast >> 16) << scan.al) as i16;
            k += 1;
            continue;
        }

        let rs = decode_symbol(reader, table)?;
        let (run, size) = (rs >> 4, rs & 0x0F);
        if size != 0 {
            k += run as usize;
            if k > scan.se {
                return Err(CoreError::InvalidData("AC coefficient out of range"));
            }
            block[ZIGZAG[k]] = (receive_extend(reader, size)? << scan.al) as i16;
            k += 1;
        } else if run == 15 {
            k += 16;
        } else {
            *eob_run = (1 << run) - 1 + reader.read_bits(run)? as u32;
            break;
        }
    }

    Ok(())
}

fn refine(reader: &mut MSBBitReader, coeff: &mut i16, bit: i16) -> Result<(), CoreError> {
    if reader.read_bits(1)? != 0 && *coeff & bit == 0 {
        *coeff = coeff.saturating_add(if *coeff >= 0 { bit } else { -bit });
    }
    Ok(())
}

fn decode_ac_refine(
    reader: &mut MSBBitReader,
    comp: &ScanComponent,
    block: &mut [i16; 64],
    eob_run: &mut u32,
    scan: &ScanParams,
) -> Result<(), CoreError> {
    let bit = 1i16 << scan.al;
    let mut k = scan.ss;

    if *eob_run == 0 {
        while k <= scan.se {
            let rs = decode_symbol(reader, required(comp.ac)?)?;
            let (mut run, size) = (rs >> 4, rs & 0x0F);
            let mut new_value = 0;
            match size {
                0 if run < 15 => {
                    *eob_run = (1 << run) + reader.read_bits(run)? as u32;
                    break;
                }
                0 => {}
                1 => new_value = if reader.read_bits(1)? != 0 { bit } else { -bit },
                _ => return Err(CoreError::InvalidData("Invalid refinement code")),
            }

            while k <= scan.se {
                let coeff = &mut block[ZIGZAG[k]];
                if *coeff != 0 {
                    refine(reader, coeff, bit)?;
                } else if run == 0 {
                    break;
                } else {
                    run -= 1;
                }
                k += 1;
            }

            if new_value != 0 && k <= scan.se {
                block[ZIGZAG[k]] = new_value;
            }

            k += 1;
        }
    }

    if *eob_run > 0 {
        while k <= scan.se {
            let coeff = &mut block[ZIGZAG[k]];
            if *coeff != 0 {
                refine(reader, coeff, bit)?;
            }
            k += 1;
        }
        *eob_run -= 1;
    }
    Ok(())
}

fn parse_frame(seg: &[u8], progressive: bool) -> Result<Frame, CoreError> {
    if byte_at(seg, 0)? != 8 {
        return Err(CoreError::InvalidData("Only 8-bit JPEGs supported"));
    }

    let height = read_u16_be(seg, 1)? as usize;
    let width = read_u16_be(seg, 3)? as usize;
    let count = byte_at(seg, 5)? as usize;

    if width == 0 || height == 0 {
        return Err(CoreError::InvalidData("Zero image dimension"));
    }
    if width * height > MAX_PIXELS {
        return Err(CoreError::InvalidData("Image too large"));
    }
    if count != 1 && count != 3 {
        return Err(CoreError::InvalidData(
            "Only 1 or 3 component JPEGs supported",
        ));
    }

    let mut comps = Vec::with_capacity(count);
    for i in 0..count {
        let id = byte_at(seg, 6 + i * 3)?;
        let hv = byte_at(seg, 7 + i * 3)?;
        let tq = byte_at(seg, 8 + i * 3)? as usize;
        let (h, v) = ((hv >> 4) as usize, (hv & 0x0F) as usize);

        if !(1..=4).contains(&h) || !(1..=4).contains(&v) || tq > 3 {
            return Err(CoreError::InvalidData("Invalid component parameters"));
        }

        comps.push(Component {
            id,
            h,
            v,
            tq,
            width: 0,
            height: 0,
            stride: 0,
            coeffs: Vec::new(),
            samples: Vec::new(),
            scale: None,
        });
    }

    let h_max = comps.iter().map(|c| c.h).max().unwrap_or(1);
    let v_max = comps.iter().map(|c| c.v).max().unwrap_or(1);
    let mcus_x = width.div_ceil(8 * h_max);
    let mcus_y = height.div_ceil(8 * v_max);

    for c in &mut comps {
        c.width = (width * c.h).div_ceil(h_max);
        c.height = (height * c.v).div_ceil(v_max);
        c.stride = mcus_x * c.h;
        let blocks = c.stride * mcus_y * c.v;
        if progressive {
            c.coeffs = vec![[0; 64]; blocks];
        }
        c.samples = vec![128; blocks * 64];
    }

    Ok(Frame {
        width,
        height,
        progressive,
        h_max,
        v_max,
        mcus_x,
        mcus_y,
        comps,
    })
}

fn decode_scan(
    frame: &mut Frame,
    scan_comps: &[ScanComponent],
    params: &ScanParams,
    segments: &[Vec<u8>],
    restart_interval: usize,
) -> Result<(), CoreError> {
    let interleaved = scan_comps.len() > 1;
    let (cols, rows) = if interleaved {
        (frame.mcus_x, frame.mcus_y)
    } else {
        let c = &frame.comps[scan_comps[0].index];
        (c.width.div_ceil(8), c.height.div_ceil(8))
    };

    let total = cols * rows;
    let per_segment = if restart_interval == 0 {
        total
    } else {
        restart_interval
    };

    let mut segments = segments.iter();
    for start in (0..total).step_by(per_segment) {
        let data = segments
            .next()
            .ok_or(CoreError::InvalidData("Missing restart interval"))?;
        let mut reader = MSBBitReader::new(data);
        let mut preds = [0i32; 3];
        let mut eob_run = 0;

        for mcu in start..total.min(start + per_segment) {
            let (mx, my) = (mcu % cols, mcu / cols);
            for (sc, pred) in scan_comps.iter().zip(&mut preds) {
                let comp = &mut frame.comps[sc.index];
                let (h, v) = if interleaved {
                    (comp.h, comp.v)
                } else {
                    (1, 1)
                };
                for by in 0..v {
                    for bx in 0..h {
                        let index = (my * v + by) * comp.stride + mx * h + bx;
                        if !frame.progressive {
                            let mut block = [0; 64];
                            let has_ac = decode_sequential(&mut reader, sc, &mut block, pred)?;
                            if let Some(scale) = &comp.scale {
                                let stride = comp.stride * 8;
                                let offset = block_offset(index, comp.stride);
                                idct(&block, has_ac, scale, &mut comp.samples[offset..], stride);
                            }
                            continue;
                        }
                        let block = &mut comp.coeffs[index];
                        if params.ss == 0 {
                            decode_dc_progressive(&mut reader, sc, block, pred, params)?;
                        } else if params.ah == 0 {
                            decode_ac_first(&mut reader, sc, block, &mut eob_run, params)?;
                        } else {
                            decode_ac_refine(&mut reader, sc, block, &mut eob_run, params)?;
                        }
                    }
                }
            }
        }
    }
    Ok(())
}

fn scaled_quant(quant: &[u16; 64]) -> [f32; 64] {
    const AAN: [f32; 8] = [
        1.0,
        1.387_039_8,
        1.306_563,
        1.175_875_6,
        1.0,
        0.785_694_96,
        0.541_196_1,
        0.275_899_38,
    ];
    std::array::from_fn(|i| quant[i] as f32 * AAN[i / 8] * AAN[i % 8] / 8.0)
}

#[derive(Clone, Copy)]
struct Lanes([f32; 8]);

impl std::ops::Add for Lanes {
    type Output = Lanes;

    #[inline(always)]
    fn add(self, o: Lanes) -> Lanes {
        Lanes(std::array::from_fn(|i| self.0[i] + o.0[i]))
    }
}

impl std::ops::Sub for Lanes {
    type Output = Lanes;

    #[inline(always)]
    fn sub(self, o: Lanes) -> Lanes {
        Lanes(std::array::from_fn(|i| self.0[i] - o.0[i]))
    }
}

impl std::ops::Mul<f32> for Lanes {
    type Output = Lanes;

    #[inline(always)]
    fn mul(self, k: f32) -> Lanes {
        Lanes(std::array::from_fn(|i| self.0[i] * k))
    }
}

#[inline(always)]
fn idct_1d([i0, i1, i2, i3, i4, i5, i6, i7]: [Lanes; 8]) -> [Lanes; 8] {
    let (a, b) = (i0 + i4, i0 - i4);
    let c = i2 + i6;
    let d = (i2 - i6) * std::f32::consts::SQRT_2 - c;
    let (e0, e1, e2, e3) = (a + c, b + d, b - d, a - c);

    let (z13, z10) = (i5 + i3, i5 - i3);
    let (z11, z12) = (i1 + i7, i1 - i7);
    let o7 = z11 + z13;
    let z5 = (z10 + z12) * 1.847_759;
    let o6 = z5 - z10 * 2.613_126 - o7;
    let o5 = (z11 - z13) * std::f32::consts::SQRT_2 - o6;
    let o4 = z5 - z12 * 1.082_392_2 - o5;

    [
        e0 + o7,
        e1 + o6,
        e2 + o5,
        e3 + o4,
        e3 - o4,
        e2 - o5,
        e1 - o6,
        e0 - o7,
    ]
}

#[inline(always)]
fn transpose(m: &[Lanes; 8]) -> [Lanes; 8] {
    std::array::from_fn(|y| Lanes(std::array::from_fn(|x| m[x].0[y])))
}

#[inline(always)]
fn block_offset(index: usize, blocks_per_row: usize) -> usize {
    index / blocks_per_row * blocks_per_row * 64 + index % blocks_per_row * 8
}

fn idct(coeffs: &[i16; 64], has_ac: bool, scale: &[f32; 64], out: &mut [u8], stride: usize) {
    let to_sample = |v: f32| (v + 128.5) as u8;

    if !has_ac {
        let value = to_sample(coeffs[0] as f32 * scale[0]);
        for row in out.chunks_mut(stride).take(8) {
            row[..8].fill(value);
        }
        return;
    }

    let input: [Lanes; 8] = std::array::from_fn(|v| {
        Lanes(std::array::from_fn(|x| {
            coeffs[v * 8 + x] as f32 * scale[v * 8 + x]
        }))
    });

    let rows = transpose(&idct_1d(transpose(&idct_1d(input))));
    for (row, out_row) in rows.iter().zip(out.chunks_mut(stride)) {
        for (o, &v) in out_row[..8].iter_mut().zip(&row.0) {
            *o = to_sample(v);
        }
    }
}

fn upsample_map(
    out_len: usize,
    src_len: usize,
    factor: usize,
    max: usize,
) -> Vec<(usize, usize, u32)> {
    (0..out_len)
        .map(|i| {
            let pos = ((i as f32 + 0.5) * factor as f32 / max as f32 - 0.5)
                .clamp(0.0, (src_len - 1) as f32);
            let first = pos as usize;
            let weight = ((pos - first as f32) * 256.0 + 0.5) as u32;
            (first, (first + 1).min(src_len - 1), weight)
        })
        .collect()
}

struct Plane {
    samples: Vec<u8>,
    stride: usize,
    xs: Vec<(usize, usize, u32)>,
    ys: Vec<(usize, usize, u32)>,
    blended: Vec<u32>,
    full_width: bool,
    half_width: bool,
}

impl Plane {
    fn row(&mut self, y: usize, out: &mut [u8]) {
        let (y0, y1, fy) = self.ys[y];
        let width = self.blended.len();
        let top = &self.samples[y0 * self.stride..][..width];
        let bottom = &self.samples[y1 * self.stride..][..width];

        if self.full_width && fy == 0 {
            out.copy_from_slice(top);
            return;
        }

        for ((b, &t), &u) in self.blended.iter_mut().zip(top).zip(bottom) {
            *b = t as u32 * (256 - fy) + u as u32 * fy;
        }

        let blended = &self.blended;
        let sample = |&(x0, x1, fx): &(usize, usize, u32)| {
            ((blended[x0] * (256 - fx) + blended[x1] * fx + 32768) >> 16) as u8
        };

        let mut done = 0;
        if self.half_width && width > 1 {
            out[0] = sample(&self.xs[0]);
            for (pair, w) in out[1..].chunks_exact_mut(2).zip(blended.windows(2)) {
                pair[0] = ((w[0] * 192 + w[1] * 64 + 32768) >> 16) as u8;
                pair[1] = ((w[0] * 64 + w[1] * 192 + 32768) >> 16) as u8;
            }
            done = 2 * width - 1;
        }

        let start = done.min(out.len());
        for (o, x) in out[start..].iter_mut().zip(&self.xs[start..]) {
            *o = sample(x);
        }
    }
}

fn render_component(frame: &Frame, comp: &mut Component) -> Result<Plane, CoreError> {
    let scale = comp
        .scale
        .ok_or(CoreError::InvalidData("Component has no scan data"))?;

    let stride = comp.stride * 8;
    let mut samples = std::mem::take(&mut comp.samples);
    for (i, block) in std::mem::take(&mut comp.coeffs).iter().enumerate() {
        let has_ac = block[1..].iter().any(|&c| c != 0);
        idct(
            block,
            has_ac,
            &scale,
            &mut samples[block_offset(i, comp.stride)..],
            stride,
        );
    }

    Ok(Plane {
        samples,
        stride,
        xs: upsample_map(frame.width, comp.width, comp.h, frame.h_max),
        ys: upsample_map(frame.height, comp.height, comp.v, frame.v_max),
        blended: vec![0; comp.width],
        full_width: comp.h == frame.h_max,
        half_width: comp.h * 2 == frame.h_max,
    })
}

#[inline(always)]
fn ycbcr_to_rgba(y: u8, cb: u8, cr: u8) -> [u8; 4] {
    let y = ((y as i32) << 16) + 32768;
    let cb = cb as i32 - 128;
    let cr = cr as i32 - 128;
    let clamp = |v: i32| (v >> 16).clamp(0, 255) as u8;

    [
        clamp(y + 91881 * cr),
        clamp(y - 22554 * cb - 46802 * cr),
        clamp(y + 116130 * cb),
        255,
    ]
}

pub fn decode_jpeg(bytes: &[u8]) -> Result<(Vec<u8>, Vector2), Error> {
    if !bytes.starts_with(&[0xFF, 0xD8]) {
        return Err(CoreError::InvalidData("Missing SOI marker").into());
    }

    let mut quant_tables: [Option<[u16; 64]>; 4] = [None; 4];
    let mut dc_tables: [Option<HuffTable>; 4] = [None, None, None, None];
    let mut ac_tables: [Option<HuffTable>; 4] = [None, None, None, None];
    let mut frame: Option<Frame> = None;
    let mut restart_interval = 0;
    let mut adobe_transform = None;
    let mut jfif = false;
    let mut pos = 2;

    while let Some(marker) = next_marker(bytes, &mut pos) {
        match marker {
            0xD9 => break,
            0x01 | 0xD0..=0xD8 => continue,
            _ => {}
        }

        let len = read_u16_be(bytes, pos)? as usize;
        if len < 2 {
            return Err(CoreError::InvalidData("Invalid segment length").into());
        }

        let seg = bytes
            .get(pos + 2..pos + len)
            .ok_or(CoreError::UnexpectedEof(pos + len, bytes.len()))?;

        pos += len;

        match marker {
            0xE0 => jfif |= seg.starts_with(b"JFIF\0"),
            0xEE if seg.starts_with(b"Adobe") => adobe_transform = seg.get(11).copied(),
            0xDB => {
                let mut p = 0;
                while p < seg.len() {
                    let (precision, id) = (seg[p] >> 4, (seg[p] & 0x0F) as usize);
                    p += 1;
                    if precision > 1 || id > 3 {
                        return Err(CoreError::InvalidData("Invalid quantization table").into());
                    }
                    let mut table = [0u16; 64];
                    for &z in &ZIGZAG {
                        table[z] = if precision == 0 {
                            p += 1;
                            byte_at(seg, p - 1)? as u16
                        } else {
                            p += 2;
                            read_u16_be(seg, p - 2)?
                        };
                    }
                    quant_tables[id] = Some(table);
                }
            }
            0xC4 => {
                let mut p = 0;
                while p < seg.len() {
                    let (class, id) = (seg[p] >> 4, (seg[p] & 0x0F) as usize);
                    if class > 1 || id > 3 {
                        return Err(CoreError::InvalidData("Invalid Huffman table id").into());
                    }
                    let counts = seg
                        .get(p + 1..p + 17)
                        .ok_or(CoreError::InvalidData("Truncated DHT"))?;
                    let total: usize = counts.iter().map(|&c| c as usize).sum();
                    let symbols = seg
                        .get(p + 17..p + 17 + total)
                        .ok_or(CoreError::InvalidData("Truncated DHT"))?;
                    let table = build_huffman_table(counts, symbols)?;
                    if class == 0 {
                        dc_tables[id] = Some(table);
                    } else {
                        ac_tables[id] = Some(table);
                    }
                    p += 17 + total;
                }
            }
            0xDD => restart_interval = read_u16_be(seg, 0)? as usize,
            0xC0..=0xC2 => {
                if frame.is_some() {
                    return Err(CoreError::InvalidData("Multiple frames").into());
                }
                frame = Some(parse_frame(seg, marker == 0xC2)?);
            }
            0xC3 | 0xC5..=0xC7 | 0xC9..=0xCB | 0xCD..=0xCF => {
                return Err(CoreError::InvalidData(
                    "Unsupported JPEG type (lossless, hierarchical or arithmetic)",
                )
                .into());
            }
            0xDA => {
                let frame = frame
                    .as_mut()
                    .ok_or(CoreError::InvalidData("SOS before SOF"))?;
                let count = byte_at(seg, 0)? as usize;
                if count == 0 || count > frame.comps.len() {
                    return Err(CoreError::InvalidData("Invalid scan component count").into());
                }
                let mut scan_comps = Vec::with_capacity(count);
                for i in 0..count {
                    let id = byte_at(seg, 1 + i * 2)?;
                    let tables = byte_at(seg, 2 + i * 2)?;
                    let index = frame
                        .comps
                        .iter()
                        .position(|c| c.id == id)
                        .ok_or(CoreError::InvalidData("Unknown component in scan"))?;
                    let comp = &mut frame.comps[index];
                    if comp.scale.is_none() {
                        let quant = quant_tables[comp.tq]
                            .ok_or(CoreError::InvalidData("Missing quantization table"))?;
                        comp.scale = Some(scaled_quant(&quant));
                    }
                    scan_comps.push(ScanComponent {
                        index,
                        dc: dc_tables
                            .get((tables >> 4) as usize)
                            .and_then(Option::as_ref),
                        ac: ac_tables
                            .get((tables & 0x0F) as usize)
                            .and_then(Option::as_ref),
                    });
                }

                let p = 1 + count * 2;
                let approx = byte_at(seg, p + 2)?;
                let params = ScanParams {
                    ss: byte_at(seg, p)? as usize,
                    se: byte_at(seg, p + 1)? as usize,
                    ah: approx >> 4,
                    al: approx & 0x0F,
                };
                if frame.progressive {
                    let bad_band = if params.ss == 0 {
                        params.se != 0
                    } else {
                        params.se < params.ss || params.se > 63 || count != 1
                    };
                    if bad_band || params.al > 13 {
                        return Err(
                            CoreError::InvalidData("Invalid progressive scan parameters").into(),
                        );
                    }
                }

                let segments = entropy_segments(bytes, &mut pos);
                decode_scan(frame, &scan_comps, &params, &segments, restart_interval)?;
            }
            _ => {}
        }
    }

    let mut frame = frame.ok_or(CoreError::InvalidData("Missing SOF"))?;
    let mut comps = std::mem::take(&mut frame.comps);
    let mut planes = comps
        .iter_mut()
        .map(|c| render_component(&frame, c))
        .collect::<Result<Vec<_>, _>>()?;

    let is_rgb = match adobe_transform {
        Some(t) => t == 0,
        None => !jfif && comps.iter().map(|c| c.id).eq(*b"RGB"),
    };

    let width = frame.width;
    let mut out = vec![0u8; width * frame.height * 4];
    let mut rows = vec![0u8; width * 3];
    for (y, out_row) in out.chunks_exact_mut(width * 4).enumerate() {
        for (plane, row) in planes.iter_mut().zip(rows.chunks_exact_mut(width)) {
            plane.row(y, row);
        }
        let (a, rest) = rows.split_at(width);
        let (b, c) = rest.split_at(width);
        let pixels = out_row.chunks_exact_mut(4);
        if planes.len() == 1 {
            for (p, &g) in pixels.zip(a) {
                p.copy_from_slice(&[g, g, g, 255]);
            }
        } else if is_rgb {
            for (((p, &r), &g), &b) in pixels.zip(a).zip(b).zip(c) {
                p.copy_from_slice(&[r, g, b, 255]);
            }
        } else {
            for (((p, &y), &cb), &cr) in pixels.zip(a).zip(b).zip(c) {
                p.copy_from_slice(&ycbcr_to_rgba(y, cb, cr));
            }
        }
    }

    Ok((
        out,
        Vector2 {
            x: frame.width as f32,
            y: frame.height as f32,
        },
    ))
}
