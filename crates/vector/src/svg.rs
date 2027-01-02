//! SVG `d` path string parser, canonical serializer, and standalone SVG markup emitter.

use std::fmt::Write as _;

use crate::path::{Anchor, FillRule, HandleMode, Subpath, VectorError, VectorPath};

/// Parse an SVG `d` path string into a [`VectorPath`].
///
/// Supports `M/m`, `L/l`, `H/h`, `V/v`, `C/c`, `S/s`, `Q/q`, `T/t`, and `Z/z`.
/// Quadratic curves (`Q/q/T/t`) are degree-elevated losslessly into cubic handles.
/// Malformed input returns `Err(VectorError::InvalidSvgPath)` and never panics.
pub fn parse_svg_d(d: &str) -> Result<VectorPath, VectorError> {
    let mut parser = SvgParser::new(d);
    parser.parse()
}

/// Emit a clean compact canonical SVG `d` string using `M`, `L`, `C`, and `Z`.
pub fn to_svg_d(path: &VectorPath) -> String {
    let mut out = String::new();
    for sp in &path.subpaths {
        let n = sp.anchors.len();
        if n == 0 {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        let first = &sp.anchors[0];
        out.push('M');
        push_num(&mut out, first.pos[0]);
        out.push(' ');
        push_num(&mut out, first.pos[1]);

        for i in 0..n.saturating_sub(1) {
            emit_segment(&mut out, &sp.anchors[i], &sp.anchors[i + 1]);
        }

        if sp.closed {
            if n >= 2 {
                let last = &sp.anchors[n - 1];
                if last.handle_out.is_some() || first.handle_in.is_some() {
                    emit_segment(&mut out, last, first);
                }
            }
            out.push('Z');
        }
    }
    out
}

/// Emit a self-contained `<svg>` document containing this path with optional stroke.
pub fn to_svg_markup(path: &VectorPath, fill: &str, stroke: Option<(&str, f32)>) -> String {
    let pad = stroke.map_or(0.0, |(_, w)| w.max(0.0) * 0.5);
    let [bx, by, bw, bh] = path.bounds().unwrap_or([0.0, 0.0, 100.0, 100.0]);
    let vx = bx - pad;
    let vy = by - pad;
    let vw = (bw + pad * 2.0).max(1.0);
    let vh = (bh + pad * 2.0).max(1.0);

    let d = to_svg_d(path);
    let fill_rule = match path.fill_rule {
        FillRule::NonZero => "nonzero",
        FillRule::EvenOdd => "evenodd",
    };

    let mut svg = String::new();
    let _ = write!(
        svg,
        r#"<svg xmlns="http://www.w3.org/2000/svg" viewBox="{} {} {} {}">"#,
        fmt_num(vx),
        fmt_num(vy),
        fmt_num(vw),
        fmt_num(vh),
    );
    let _ = write!(
        svg,
        r#"<path d="{}" fill="{}" fill-rule="{}""#,
        escape_attr(&d),
        escape_attr(fill),
        fill_rule,
    );
    if let Some((stroke_color, stroke_width)) = stroke {
        let _ = write!(
            svg,
            r#" stroke="{}" stroke-width="{}""#,
            escape_attr(stroke_color),
            fmt_num(stroke_width.max(0.0)),
        );
    }
    svg.push_str(" /></svg>");
    svg
}

fn emit_segment(out: &mut String, a: &Anchor, b: &Anchor) {
    if a.handle_out.is_none() && b.handle_in.is_none() {
        out.push('L');
        push_num(out, b.pos[0]);
        out.push(' ');
        push_num(out, b.pos[1]);
    } else {
        let c1 = a.abs_handle_out().unwrap_or(a.pos);
        let c2 = b.abs_handle_in().unwrap_or(b.pos);
        out.push('C');
        push_num(out, c1[0]);
        out.push(' ');
        push_num(out, c1[1]);
        out.push(' ');
        push_num(out, c2[0]);
        out.push(' ');
        push_num(out, c2[1]);
        out.push(' ');
        push_num(out, b.pos[0]);
        out.push(' ');
        push_num(out, b.pos[1]);
    }
}

fn push_num(out: &mut String, v: f32) {
    out.push_str(&fmt_num(v));
}

fn fmt_num(v: f32) -> String {
    if !v.is_finite() || v.abs() < 5e-5 {
        return "0".to_string();
    }
    let rounded = (v * 10_000.0).round() / 10_000.0;
    if rounded.abs() < 5e-5 {
        return "0".to_string();
    }
    let mut s = format!("{rounded:.4}");
    if s.contains('.') {
        while s.ends_with('0') {
            s.pop();
        }
        if s.ends_with('.') {
            s.pop();
        }
    }
    if s == "-0" {
        return "0".to_string();
    }
    s
}

fn escape_attr(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '"' => out.push_str("&quot;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            _ => out.push(ch),
        }
    }
    out
}

struct SvgParser<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl<'a> SvgParser<'a> {
    fn new(input: &'a str) -> Self {
        Self {
            bytes: input.as_bytes(),
            pos: 0,
        }
    }

    fn parse(&mut self) -> Result<VectorPath, VectorError> {
        let mut subpaths: Vec<Subpath> = Vec::new();
        let mut current: Option<Subpath> = None;
        let mut cur = [0.0_f32, 0.0];
        let mut start = [0.0_f32, 0.0];
        let mut last_cmd: Option<u8> = None;
        let mut last_cubic_ctrl: Option<[f32; 2]> = None;
        let mut last_quad_ctrl: Option<[f32; 2]> = None;

        self.skip_ws_and_commas(false);
        while self.pos < self.bytes.len() {
            let b = self.bytes[self.pos];
            let cmd = if b.is_ascii_alphabetic() {
                self.pos += 1;
                b
            } else if let Some(prev) = last_cmd {
                match prev {
                    b'M' => b'L',
                    b'm' => b'l',
                    b'Z' | b'z' => {
                        return Err(VectorError::InvalidSvgPath(format!(
                            "unexpected token after closepath at byte {}",
                            self.pos
                        )));
                    }
                    other => other,
                }
            } else {
                return Err(VectorError::InvalidSvgPath(format!(
                    "expected path command at byte {}",
                    self.pos
                )));
            };

            match cmd {
                b'M' | b'm' => {
                    if let Some(sp) = current.take()
                        && !sp.anchors.is_empty()
                    {
                        subpaths.push(finalize_subpath(sp));
                    }
                    let x = self.read_number()?;
                    let y = self.read_number()?;
                    let pt = if cmd == b'm' && (!subpaths.is_empty() || last_cmd.is_some()) {
                        [cur[0] + x, cur[1] + y]
                    } else {
                        [x, y]
                    };
                    cur = pt;
                    start = pt;
                    current = Some(Subpath::new(vec![Anchor::corner(pt)], false));
                    last_cubic_ctrl = None;
                    last_quad_ctrl = None;
                }
                b'L' | b'l' => {
                    let sp = require_subpath(&mut current, self.pos)?;
                    let x = self.read_number()?;
                    let y = self.read_number()?;
                    let pt = if cmd == b'l' {
                        [cur[0] + x, cur[1] + y]
                    } else {
                        [x, y]
                    };
                    sp.anchors.push(Anchor::corner(pt));
                    cur = pt;
                    last_cubic_ctrl = None;
                    last_quad_ctrl = None;
                }
                b'H' | b'h' => {
                    let sp = require_subpath(&mut current, self.pos)?;
                    let x = self.read_number()?;
                    let pt = if cmd == b'h' {
                        [cur[0] + x, cur[1]]
                    } else {
                        [x, cur[1]]
                    };
                    sp.anchors.push(Anchor::corner(pt));
                    cur = pt;
                    last_cubic_ctrl = None;
                    last_quad_ctrl = None;
                }
                b'V' | b'v' => {
                    let sp = require_subpath(&mut current, self.pos)?;
                    let y = self.read_number()?;
                    let pt = if cmd == b'v' {
                        [cur[0], cur[1] + y]
                    } else {
                        [cur[0], y]
                    };
                    sp.anchors.push(Anchor::corner(pt));
                    cur = pt;
                    last_cubic_ctrl = None;
                    last_quad_ctrl = None;
                }
                b'C' | b'c' => {
                    let sp = require_subpath(&mut current, self.pos)?;
                    let x1 = self.read_number()?;
                    let y1 = self.read_number()?;
                    let x2 = self.read_number()?;
                    let y2 = self.read_number()?;
                    let x = self.read_number()?;
                    let y = self.read_number()?;
                    let (c1, c2, end) = if cmd == b'c' {
                        (
                            [cur[0] + x1, cur[1] + y1],
                            [cur[0] + x2, cur[1] + y2],
                            [cur[0] + x, cur[1] + y],
                        )
                    } else {
                        ([x1, y1], [x2, y2], [x, y])
                    };
                    push_cubic(sp, cur, c1, c2, end);
                    cur = end;
                    last_cubic_ctrl = Some(c2);
                    last_quad_ctrl = None;
                }
                b'S' | b's' => {
                    let sp = require_subpath(&mut current, self.pos)?;
                    let x2 = self.read_number()?;
                    let y2 = self.read_number()?;
                    let x = self.read_number()?;
                    let y = self.read_number()?;
                    let c1 = match last_cubic_ctrl {
                        Some(prev_c2) => [2.0 * cur[0] - prev_c2[0], 2.0 * cur[1] - prev_c2[1]],
                        None => cur,
                    };
                    let (c2, end) = if cmd == b's' {
                        ([cur[0] + x2, cur[1] + y2], [cur[0] + x, cur[1] + y])
                    } else {
                        ([x2, y2], [x, y])
                    };
                    push_cubic(sp, cur, c1, c2, end);
                    cur = end;
                    last_cubic_ctrl = Some(c2);
                    last_quad_ctrl = None;
                }
                b'Q' | b'q' => {
                    let sp = require_subpath(&mut current, self.pos)?;
                    let qx = self.read_number()?;
                    let qy = self.read_number()?;
                    let x = self.read_number()?;
                    let y = self.read_number()?;
                    let (ctrl, end) = if cmd == b'q' {
                        ([cur[0] + qx, cur[1] + qy], [cur[0] + x, cur[1] + y])
                    } else {
                        ([qx, qy], [x, y])
                    };
                    let (c1, c2) = quad_to_cubic(cur, ctrl, end);
                    push_cubic(sp, cur, c1, c2, end);
                    cur = end;
                    last_quad_ctrl = Some(ctrl);
                    last_cubic_ctrl = None;
                }
                b'T' | b't' => {
                    let sp = require_subpath(&mut current, self.pos)?;
                    let x = self.read_number()?;
                    let y = self.read_number()?;
                    let ctrl = match last_quad_ctrl {
                        Some(prev_q) => [2.0 * cur[0] - prev_q[0], 2.0 * cur[1] - prev_q[1]],
                        None => cur,
                    };
                    let end = if cmd == b't' {
                        [cur[0] + x, cur[1] + y]
                    } else {
                        [x, y]
                    };
                    let (c1, c2) = quad_to_cubic(cur, ctrl, end);
                    push_cubic(sp, cur, c1, c2, end);
                    cur = end;
                    last_quad_ctrl = Some(ctrl);
                    last_cubic_ctrl = None;
                }
                b'Z' | b'z' => {
                    let mut sp = current.take().ok_or_else(|| {
                        VectorError::InvalidSvgPath(format!(
                            "closepath without open subpath at byte {}",
                            self.pos
                        ))
                    })?;
                    sp.closed = true;
                    if sp.anchors.len() >= 2 {
                        let first_pos = sp.anchors[0].pos;
                        let last_pos = sp.anchors[sp.anchors.len() - 1].pos;
                        if (first_pos[0] - last_pos[0]).hypot(first_pos[1] - last_pos[1]) < 1e-4 {
                            let popped = sp.anchors.pop().unwrap();
                            if popped.handle_in.is_some() {
                                sp.anchors[0].handle_in = popped.handle_in;
                            }
                        }
                    }
                    subpaths.push(finalize_subpath(sp));
                    cur = start;
                    last_cubic_ctrl = None;
                    last_quad_ctrl = None;
                }
                other => {
                    return Err(VectorError::InvalidSvgPath(format!(
                        "unsupported path command '{}' at byte {}",
                        other as char,
                        self.pos.saturating_sub(1)
                    )));
                }
            }

            last_cmd = Some(cmd);
            self.skip_ws_and_commas(true);
        }

        if let Some(sp) = current
            && !sp.anchors.is_empty()
        {
            subpaths.push(finalize_subpath(sp));
        }

        Ok(VectorPath {
            subpaths,
            fill_rule: FillRule::NonZero,
        })
    }

    fn skip_ws_and_commas(&mut self, allow_comma: bool) {
        let mut seen_comma = false;
        while self.pos < self.bytes.len() {
            match self.bytes[self.pos] {
                b' ' | b'\t' | b'\n' | b'\r' => self.pos += 1,
                b',' if allow_comma && !seen_comma => {
                    seen_comma = true;
                    self.pos += 1;
                }
                _ => break,
            }
        }
    }

    fn read_number(&mut self) -> Result<f32, VectorError> {
        self.skip_ws_and_commas(true);
        let start = self.pos;
        if start >= self.bytes.len() {
            return Err(VectorError::InvalidSvgPath(
                "unexpected end of path while reading number".to_string(),
            ));
        }

        if matches!(self.bytes[self.pos], b'+' | b'-') {
            self.pos += 1;
        }
        let mut has_digits = false;
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
            has_digits = true;
            self.pos += 1;
        }
        if self.pos < self.bytes.len() && self.bytes[self.pos] == b'.' {
            self.pos += 1;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                has_digits = true;
                self.pos += 1;
            }
        }
        if !has_digits {
            return Err(VectorError::InvalidSvgPath(format!(
                "expected number at byte {start}"
            )));
        }
        if self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'e' | b'E') {
            let exp_start = self.pos;
            self.pos += 1;
            if self.pos < self.bytes.len() && matches!(self.bytes[self.pos], b'+' | b'-') {
                self.pos += 1;
            }
            let mut has_exp_digits = false;
            while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_digit() {
                has_exp_digits = true;
                self.pos += 1;
            }
            if !has_exp_digits {
                return Err(VectorError::InvalidSvgPath(format!(
                    "malformed exponent at byte {exp_start}"
                )));
            }
        }

        let slice = std::str::from_utf8(&self.bytes[start..self.pos])
            .map_err(|_| VectorError::InvalidSvgPath(format!("non-utf8 at byte {start}")))?;
        let val: f32 = slice.parse().map_err(|_| {
            VectorError::InvalidSvgPath(format!("invalid float '{slice}' at byte {start}"))
        })?;
        if !val.is_finite() {
            return Err(VectorError::InvalidSvgPath(format!(
                "non-finite float '{slice}' at byte {start}"
            )));
        }
        Ok(val)
    }
}

fn require_subpath(current: &mut Option<Subpath>, pos: usize) -> Result<&mut Subpath, VectorError> {
    current.as_mut().ok_or_else(|| {
        VectorError::InvalidSvgPath(format!("drawing command before moveto at byte {pos}"))
    })
}

fn quad_to_cubic(p0: [f32; 2], q: [f32; 2], p2: [f32; 2]) -> ([f32; 2], [f32; 2]) {
    let c1 = [
        p0[0] + (2.0 / 3.0) * (q[0] - p0[0]),
        p0[1] + (2.0 / 3.0) * (q[1] - p0[1]),
    ];
    let c2 = [
        p2[0] + (2.0 / 3.0) * (q[0] - p2[0]),
        p2[1] + (2.0 / 3.0) * (q[1] - p2[1]),
    ];
    (c1, c2)
}

fn push_cubic(sp: &mut Subpath, p0: [f32; 2], c1: [f32; 2], c2: [f32; 2], end: [f32; 2]) {
    let h_out = [c1[0] - p0[0], c1[1] - p0[1]];
    let h_in = [c2[0] - end[0], c2[1] - end[1]];
    if let Some(prev) = sp.anchors.last_mut() {
        prev.handle_out = if h_out[0].hypot(h_out[1]) > 1e-6 {
            Some(h_out)
        } else {
            None
        };
    }
    let anchor_in = if h_in[0].hypot(h_in[1]) > 1e-6 {
        Some(h_in)
    } else {
        None
    };
    sp.anchors.push(Anchor::cubic(
        end,
        anchor_in,
        None,
        HandleMode::Disconnected,
    ));
}

fn finalize_subpath(mut sp: Subpath) -> Subpath {
    for a in &mut sp.anchors {
        a.mode = infer_handle_mode(a.handle_in, a.handle_out);
    }
    sp
}

fn infer_handle_mode(handle_in: Option<[f32; 2]>, handle_out: Option<[f32; 2]>) -> HandleMode {
    match (handle_in, handle_out) {
        (None, None) => HandleMode::Corner,
        (Some(hi), Some(ho)) => {
            let li = hi[0].hypot(hi[1]);
            let lo = ho[0].hypot(ho[1]);
            if li <= 1e-6 || lo <= 1e-6 {
                return HandleMode::Disconnected;
            }
            let sum = (hi[0] + ho[0]).hypot(hi[1] + ho[1]);
            let scale = li.max(lo).max(1.0);
            if sum <= 1e-3 * scale {
                return HandleMode::Mirrored;
            }
            let dot = (hi[0] * ho[0] + hi[1] * ho[1]) / (li * lo);
            if dot <= -0.999 {
                HandleMode::Asymmetric
            } else {
                HandleMode::Disconnected
            }
        }
        _ => HandleMode::Disconnected,
    }
}
