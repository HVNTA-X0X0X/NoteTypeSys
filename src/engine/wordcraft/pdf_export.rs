//! Text documents as PDF.

use super::*;

/// Generates a standards-compliant multi-page PDF 1.4 with WinAnsiEncoding (DE/FR/EN),
/// real mid-line mixed per-run styling (Bold/Italic/Underline/Color), page-bottom footnotes,
/// embedded RGB image XObjects, rasterized LaTeX equations, vector charts, tables & columns.
pub fn export_text_document_pdf(
    title: &str,
    text: &str,
    meta: &FlowMeta,
    setup: &PageSetup,
    word_data: &WordDocumentData,
    assets: &NotebookAssets,
) -> Vec<u8> {
    let (w_mm, h_mm) = setup.paper_mm();
    let pt = |mm: f32| mm * 72.0 / 25.4;
    let pw = pt(w_mm);
    let ph = pt(h_mm);
    let mg = setup.safe_margins_mm();
    let (m_top, m_right, m_bot, m_left) = (pt(mg[0]), pt(mg[1]), pt(mg[2]), pt(mg[3]));
    let col_cnt = setup.columns() as usize;
    let col_gap = 18.0_f32;
    let body_w = (pw - m_left - m_right).max(120.0);
    let col_w =
        ((body_w - col_gap * (col_cnt.saturating_sub(1) as f32)) / col_cnt as f32).max(90.0);
    let font_pt = f32::from(meta.default_size_pt.clamp(8, 24));
    let lead_pt = (font_pt * 1.28 * meta.line_spacing.clamp(1.0, 2.4)).max(11.0);

    let fn_defs = collect_footnote_defs(&word_data.blocks);
    let mut images: Vec<PdfImageXObj> = Vec::new();
    let mut pages_ops: Vec<String> = vec![String::with_capacity(2048)];
    let mut page_fns: Vec<Vec<(String, String)>> = vec![Vec::new()];
    let mut cur_col = 0usize;
    let mut y = ph - m_top - font_pt;

    let advance_slot = |pages: &mut Vec<String>,
                        pfns: &mut Vec<Vec<(String, String)>>,
                        cur_col: &mut usize,
                        y: &mut f32,
                        need_h: f32| {
        let fn_reserve = pfns.last().map_or(0.0, |v| {
            if v.is_empty() {
                0.0
            } else {
                18.0 + v.len() as f32 * 12.0
            }
        });
        if *y - need_h < m_bot + 10.0 + fn_reserve {
            if *cur_col + 1 < col_cnt {
                *cur_col += 1;
                *y = ph - m_top - font_pt;
            } else {
                pages.push(String::with_capacity(2048));
                pfns.push(Vec::new());
                *cur_col = 0;
                *y = ph - m_top - font_pt;
            }
        }
    };

    let emit_para = |pages: &mut Vec<String>,
                     pfns: &mut Vec<Vec<(String, String)>>,
                     cur_col: &mut usize,
                     y: &mut f32,
                     raw: &str,
                     runs: &[(u32, CharStyle)],
                     pp: &ParaProps| {
        if pp.page_break_before && pages.last().is_some_and(|p| !p.is_empty()) {
            pages.push(String::with_capacity(2048));
            pfns.push(Vec::new());
            *cur_col = 0;
            *y = ph - m_top - font_pt;
        }
        // Track footnote references on the current page
        if !fn_defs.is_empty() && !raw.trim_start().starts_with("[^") {
            let mut rest = raw;
            while let Some(pos) = rest.find("[^") {
                let after = &rest[pos + 2..];
                if let Some(end) = after.find(']') {
                    let fid = after[..end].trim();
                    if let Some(fbody) = fn_defs.get(fid)
                        && let Some(slot) = pfns.last_mut()
                        && !slot.iter().any(|(id, _)| id == fid)
                    {
                        slot.push((fid.to_owned(), fbody.clone()));
                    }
                    rest = &after[end + 1..];
                } else {
                    break;
                }
            }
        }

        *y -= pp.space_before_pt.clamp(0.0, 48.0);
        let indent_l = pt(pp.indent_left_mm.clamp(0.0, 50.0));
        let indent_r = pt(pp.indent_right_mm.clamp(0.0, 50.0));
        let eff_w = (col_w - indent_l - indent_r).max(60.0);

        let trimmed = raw.trim_start();
        let (content, strip_chars, sz, force_bold) =
            if pp.heading_level == 1 || trimmed.starts_with("# ") {
                let c = trimmed.strip_prefix("# ").unwrap_or(trimmed);
                (
                    c,
                    char_len(raw).saturating_sub(char_len(c)),
                    (font_pt + 7.0).min(24.0),
                    true,
                )
            } else if pp.heading_level == 2 || trimmed.starts_with("## ") {
                let c = trimmed.strip_prefix("## ").unwrap_or(trimmed);
                (
                    c,
                    char_len(raw).saturating_sub(char_len(c)),
                    (font_pt + 4.0).min(20.0),
                    true,
                )
            } else if pp.heading_level == 3 || trimmed.starts_with("### ") {
                let c = trimmed.strip_prefix("### ").unwrap_or(trimmed);
                (
                    c,
                    char_len(raw).saturating_sub(char_len(c)),
                    (font_pt + 2.0).min(17.0),
                    true,
                )
            } else if pp.heading_level == 4 {
                (
                    trimmed,
                    char_len(raw).saturating_sub(char_len(trimmed)),
                    (font_pt + 11.0).min(28.0),
                    true,
                )
            } else {
                (raw, 0, font_pt, false)
            };

        let leader = pp
            .tab_stops
            .first()
            .map(|t| t.leader.glyph())
            .unwrap_or("    ");
        let full_attrs = decode_runs(runs, char_len(raw));
        let step_h = (sz * 1.28 * meta.line_spacing.clamp(1.0, 2.4)).max(lead_pt);
        if content.trim().is_empty() {
            advance_slot(pages, pfns, cur_col, y, step_h);
            *y -= step_h;
            return;
        }

        // Build styled words so bold/italic/color/underline switch cleanly mid-line!
        let mut styled_words: Vec<(String, CharStyle)> = Vec::new();
        let mut cur_word = String::new();
        let mut cur_style = CharStyle::default();
        for (ci, ch) in content.chars().enumerate() {
            let st = full_attrs
                .get(strip_chars + ci)
                .copied()
                .unwrap_or_default();
            if ch == '\t' {
                if !cur_word.is_empty() {
                    styled_words.push((std::mem::take(&mut cur_word), cur_style));
                }
                styled_words.push((leader.to_owned(), st));
            } else if ch.is_whitespace() {
                if !cur_word.is_empty() {
                    styled_words.push((std::mem::take(&mut cur_word), cur_style));
                }
            } else {
                if cur_word.is_empty() {
                    cur_style = st;
                }
                cur_word.push(ch);
            }
        }
        if !cur_word.is_empty() {
            styled_words.push((cur_word, cur_style));
        }

        let align = pp.align.unwrap_or(meta.align);
        let cpl = ((eff_w / (sz * 0.52)).floor() as usize).clamp(16, 160);
        let mut lines: Vec<Vec<(String, CharStyle)>> = vec![Vec::new()];
        let mut line_chars = 0usize;
        for (w, st) in styled_words {
            let wl = w.chars().count();
            if line_chars > 0 && line_chars + 1 + wl > cpl {
                lines.push(Vec::new());
                line_chars = 0;
            }
            if line_chars > 0 {
                line_chars += 1;
            }
            line_chars += wl;
            if let Some(cur_line) = lines.last_mut() {
                cur_line.push((w, st));
            }
        }

        let line_total = lines.len();
        for (line_idx, line_words) in lines.into_iter().enumerate() {
            advance_slot(pages, pfns, cur_col, y, step_h);
            let x_col = m_left + (*cur_col as f32) * (col_w + col_gap) + indent_l;
            let total_chars: usize = line_words
                .iter()
                .map(|(w, _)| w.chars().count())
                .sum::<usize>()
                + line_words.len().saturating_sub(1);
            let est_w = (total_chars as f32) * sz * 0.50;
            let mut x = match align {
                1 => x_col + ((eff_w - est_w) * 0.5).max(0.0),
                2 => x_col + (eff_w - est_w).max(0.0),
                _ => x_col,
            };
            let Some(st_ops) = pages.last_mut() else {
                return;
            };
            if pp.shade != 0 {
                let [r, g, b] = crate::engine::richtext::u32_rgb(pp.shade);
                let _ = writeln!(
                    st_ops,
                    "q {:.3} {:.3} {:.3} rg {:.2} {:.2} {:.2} {:.2} re f Q",
                    f32::from(r) / 255.0,
                    f32::from(g) / 255.0,
                    f32::from(b) / 255.0,
                    x_col - 3.0,
                    *y - sz * 0.3,
                    eff_w + 6.0,
                    step_h
                );
            }
            if pp.borders != 0 {
                let (l, r) = (x_col - 3.0, x_col + eff_w + 3.0);
                let (b, t) = (*y - sz * 0.3, *y - sz * 0.3 + step_h);
                let sides = [
                    (pp.borders & 1 != 0 && line_idx == 0, l, t, r, t),
                    (
                        pp.borders & 2 != 0 && line_idx + 1 == line_total,
                        l,
                        b,
                        r,
                        b,
                    ),
                    (pp.borders & 4 != 0, l, b, l, t),
                    (pp.borders & 8 != 0, r, b, r, t),
                ];
                for (_, x0, y0, x1, y1) in sides.into_iter().filter(|s| s.0) {
                    let _ = writeln!(
                        st_ops,
                        "q 0.35 G 0.75 w {x0:.2} {y0:.2} m {x1:.2} {y1:.2} l S Q"
                    );
                }
            }
            if pp.quote_bar {
                let _ = writeln!(
                    st_ops,
                    "q 0.35 0.50 0.78 RG 2 w {:.2} {:.2} m {:.2} {:.2} l S Q",
                    x_col - 6.0,
                    *y - 2.0,
                    x_col - 6.0,
                    *y + sz
                );
            }
            // Merge adjacent words with identical style into one PDF BT..ET segment
            let mut wi = 0usize;
            while wi < line_words.len() {
                let run_st = line_words[wi].1;
                let mut seg = String::new();
                while wi < line_words.len() && line_words[wi].1 == run_st {
                    if !seg.is_empty() {
                        seg.push(' ');
                    }
                    seg.push_str(&line_words[wi].0);
                    wi += 1;
                }
                if wi < line_words.len() {
                    seg.push(' ');
                }
                let run_sz = if run_st.size_pt > 0 {
                    f32::from(run_st.size_pt.clamp(7, 36))
                } else {
                    sz
                };
                let fkey = match (force_bold || run_st.has(BOLD), run_st.has(ITALIC)) {
                    (true, true) => "/F4",
                    (true, false) => "/F2",
                    (false, true) => "/F3",
                    (false, false) => "/F1",
                };
                let (cr, cg, cb) = if run_st.color != 0 {
                    let c = u32_rgb(word_data.theme.tint(run_st.color));
                    (
                        c[0] as f32 / 255.0,
                        c[1] as f32 / 255.0,
                        c[2] as f32 / 255.0,
                    )
                } else {
                    (0.1, 0.1, 0.12)
                };
                let seg_w = (seg.chars().count() as f32) * run_sz * 0.50;
                if run_st.bg != 0 {
                    let bg = u32_rgb(run_st.bg);
                    let _ = writeln!(
                        st_ops,
                        "q {:.3} {:.3} {:.3} rg {:.2} {:.2} {:.2} {:.2} re f Q",
                        bg[0] as f32 / 255.0,
                        bg[1] as f32 / 255.0,
                        bg[2] as f32 / 255.0,
                        x,
                        *y - 2.0,
                        seg_w,
                        run_sz + 3.0
                    );
                }
                let _ = writeln!(
                    st_ops,
                    "q {cr:.3} {cg:.3} {cb:.3} rg BT {fkey} {run_sz:.1} Tf {:.2} {:.2} Td ({}) Tj ET Q",
                    x,
                    *y,
                    pdf_escape(&seg)
                );
                if run_st.has(UNDERLINE) {
                    let _ = writeln!(
                        st_ops,
                        "q {cr:.3} {cg:.3} {cb:.3} RG 0.7 w {:.2} {:.2} m {:.2} {:.2} l S Q",
                        x,
                        *y - 1.5,
                        x + seg_w,
                        *y - 1.5
                    );
                }
                if run_st.has(STRIKE) {
                    let _ = writeln!(
                        st_ops,
                        "q {cr:.3} {cg:.3} {cb:.3} RG 0.7 w {:.2} {:.2} m {:.2} {:.2} l S Q",
                        x,
                        *y + run_sz * 0.32,
                        x + seg_w,
                        *y + run_sz * 0.32
                    );
                }
                x += seg_w;
            }
            *y -= step_h;
        }
        *y -= pp
            .space_after_pt
            .unwrap_or(setup.para_after_pt)
            .clamp(0.0, 36.0)
            * 0.5;
    };

    let emit_table = |pages: &mut Vec<String>,
                      pfns: &mut Vec<Vec<(String, String)>>,
                      cur_col: &mut usize,
                      y: &mut f32,
                      tbl: &DocTable| {
        let row_h = (font_pt + 8.0).max(18.0);
        let cols = tbl.col_count().max(1);
        let w_sum: f32 = if tbl.col_weights.len() == cols {
            tbl.col_weights.iter().sum::<f32>().max(0.1)
        } else {
            cols as f32
        };
        if !tbl.caption.trim().is_empty() {
            emit_para(
                pages,
                pfns,
                cur_col,
                y,
                &tbl.caption,
                &[],
                &ParaProps {
                    heading_level: 3,
                    ..Default::default()
                },
            );
        }
        for (ri, _row) in tbl.rows.iter().enumerate() {
            advance_slot(pages, pfns, cur_col, y, row_h);
            let x0 = m_left + (*cur_col as f32) * (col_w + col_gap);
            let Some(st) = pages.last_mut() else { return };
            if ri == 0 && tbl.header_row {
                let _ = writeln!(
                    st,
                    "q 0.93 0.94 0.96 rg {:.2} {:.2} {:.2} {:.2} re f Q",
                    x0,
                    *y - 4.0,
                    col_w,
                    row_h
                );
            }
            let _ = writeln!(
                st,
                "q 0.75 0.75 0.78 RG 0.6 w {:.2} {:.2} {:.2} {:.2} re S Q",
                x0,
                *y - 4.0,
                col_w,
                row_h
            );
            let mut cx = x0;
            for ci in 0..cols {
                let span = tbl.span_at(ri, ci);
                let rspan = tbl.row_span_at(ri, ci);
                let cw = col_w * (tbl.col_weights.get(ci).copied().unwrap_or(1.0) / w_sum);
                if span == 0 || rspan == 0 {
                    cx += cw;
                    continue;
                }
                let val = tbl.display_cell(ri, ci);
                let fkey = if ri == 0 && tbl.header_row {
                    "/F2"
                } else {
                    "/F1"
                };
                let _ = writeln!(
                    st,
                    "BT {fkey} {:.1} Tf {:.2} {:.2} Td ({}) Tj ET",
                    (font_pt - 1.0).max(8.5),
                    cx + 4.0,
                    *y + 1.0,
                    pdf_escape(&val)
                );
                cx += cw;
            }
            *y -= row_h;
        }
        *y -= 8.0;
    };

    let emit_chart = |pages: &mut Vec<String>,
                      pfns: &mut Vec<Vec<(String, String)>>,
                      cur_col: &mut usize,
                      y: &mut f32,
                      ch: &DocChart| {
        let ch_h = 128.0_f32;
        advance_slot(pages, pfns, cur_col, y, ch_h + 24.0);
        let x0 = m_left + (*cur_col as f32) * (col_w + col_gap);
        let top_y = *y;
        let Some(st) = pages.last_mut() else { return };
        let _ = writeln!(
            st,
            "q 0.1 0.1 0.12 rg BT /F2 11 Tf {:.2} {:.2} Td ({}) Tj ET Q",
            x0,
            top_y,
            pdf_escape(&ch.title)
        );
        let box_bot = top_y - ch_h;
        let _ = writeln!(
            st,
            "q 0.97 0.97 0.98 rg {:.2} {:.2} {:.2} {:.2} re f 0.82 0.82 0.85 RG 0.6 w {:.2} {:.2} {:.2} {:.2} re S Q",
            x0,
            box_bot,
            col_w,
            ch_h - 16.0,
            x0,
            box_bot,
            col_w,
            ch_h - 16.0
        );
        let max_v = ch.values.iter().copied().fold(1.0_f64, f64::max).max(1e-6);
        let n = ch.values.len().max(1);
        let slot_w = (col_w - 24.0) / n as f32;
        for (i, &val) in ch.values.iter().enumerate() {
            let frac = (val.max(0.0) / max_v) as f32;
            let bh = frac * (ch_h - 46.0);
            let bx = x0 + 12.0 + i as f32 * slot_w + slot_w * 0.18;
            let bw = (slot_w * 0.64).max(6.0);
            let _ = writeln!(
                st,
                "q 0.18 0.44 0.82 rg {:.2} {:.2} {:.2} {:.2} re f Q",
                bx,
                box_bot + 16.0,
                bw,
                bh
            );
            if let Some(cat) = ch.categories.get(i) {
                let _ = writeln!(
                    st,
                    "q 0.35 0.35 0.4 rg BT /F1 8 Tf {:.2} {:.2} Td ({}) Tj ET Q",
                    bx,
                    box_bot + 5.0,
                    pdf_escape(cat)
                );
            }
        }
        *y = box_bot - 14.0;
    };

    let mut place_image_bytes = |pages: &mut Vec<String>,
                                 pfns: &mut Vec<Vec<(String, String)>>,
                                 cur_col: &mut usize,
                                 y: &mut f32,
                                 bytes: &[u8],
                                 max_w: f32,
                                 max_h: f32,
                                 caption: &str| {
        if let Some((iw, ih, comp)) = decode_rgb_for_pdf(bytes) {
            let idx = images.len() + 1;
            let name = format!("Im{idx}");
            let scale = (max_w / iw as f32).min(max_h / ih as f32).min(1.0);
            let dw = (iw as f32 * scale).max(24.0);
            let dh = (ih as f32 * scale).max(16.0);
            advance_slot(pages, pfns, cur_col, y, dh + 24.0);
            let x0 = m_left + (*cur_col as f32) * (col_w + col_gap) + ((col_w - dw) * 0.5).max(0.0);
            let by = *y - dh;
            let Some(st) = pages.last_mut() else { return };
            let _ = writeln!(st, "q {dw:.2} 0 0 {dh:.2} {x0:.2} {by:.2} cm /{name} Do Q");
            images.push(PdfImageXObj {
                name,
                width: iw,
                height: ih,
                compressed_rgb: comp,
            });
            *y = by - 12.0;
            if !caption.trim().is_empty() {
                emit_para(
                    pages,
                    pfns,
                    cur_col,
                    y,
                    caption,
                    &[],
                    &ParaProps {
                        align: Some(1),
                        ..Default::default()
                    },
                );
            }
        }
    };

    if !word_data.blocks.is_empty() {
        for blk in &word_data.blocks {
            match blk {
                DocBlock::Paragraph {
                    text: pt_str,
                    runs,
                    props,
                    ..
                } => {
                    emit_para(
                        &mut pages_ops,
                        &mut page_fns,
                        &mut cur_col,
                        &mut y,
                        pt_str,
                        runs,
                        props,
                    );
                }
                DocBlock::Table(tbl) => {
                    emit_table(&mut pages_ops, &mut page_fns, &mut cur_col, &mut y, tbl)
                }
                DocBlock::Image {
                    asset_key,
                    width_pct,
                    caption,
                    ..
                } => {
                    if let Some(arc_bytes) = assets.files.get(asset_key) {
                        place_image_bytes(
                            &mut pages_ops,
                            &mut page_fns,
                            &mut cur_col,
                            &mut y,
                            arc_bytes,
                            col_w * width_pct.clamp(0.25, 1.0),
                            320.0,
                            caption,
                        );
                    } else if !caption.trim().is_empty() {
                        emit_para(
                            &mut pages_ops,
                            &mut page_fns,
                            &mut cur_col,
                            &mut y,
                            caption,
                            &[],
                            &ParaProps {
                                align: Some(1),
                                ..Default::default()
                            },
                        );
                    }
                }
                DocBlock::Equation { latex, caption, .. } => {
                    let ink_col = crate::model::ink::RgbaColor::rgb(26, 28, 34);
                    if let Ok((png, _, _)) =
                        crate::engine::latex_svg::rasterize_latex_to_png(latex, ink_col, 1.4)
                    {
                        place_image_bytes(
                            &mut pages_ops,
                            &mut page_fns,
                            &mut cur_col,
                            &mut y,
                            &png,
                            col_w * 0.78,
                            96.0,
                            caption,
                        );
                    } else {
                        emit_para(
                            &mut pages_ops,
                            &mut page_fns,
                            &mut cur_col,
                            &mut y,
                            &format!("Equation: {latex}"),
                            &[],
                            &ParaProps {
                                align: Some(1),
                                quote_bar: true,
                                ..Default::default()
                            },
                        );
                    }
                }
                DocBlock::Chart(ch) => {
                    emit_chart(&mut pages_ops, &mut page_fns, &mut cur_col, &mut y, ch)
                }
                DocBlock::SmartArt(sa) => {
                    let line = format!("{}: {}", sa.title, sa.nodes.join(" -> "));
                    emit_para(
                        &mut pages_ops,
                        &mut page_fns,
                        &mut cur_col,
                        &mut y,
                        &line,
                        &[],
                        &ParaProps {
                            align: Some(1),
                            quote_bar: true,
                            ..Default::default()
                        },
                    );
                }
                DocBlock::WordArt(wa) => {
                    emit_para(
                        &mut pages_ops,
                        &mut page_fns,
                        &mut cur_col,
                        &mut y,
                        &wa.text,
                        &[],
                        &ParaProps {
                            align: Some(1),
                            heading_level: 4,
                            ..Default::default()
                        },
                    );
                }
                DocBlock::FormControl(fc) => {
                    let line = match &fc.kind {
                        FormControlKind::Checkbox { checked } => {
                            format!("[{}] {}", if *checked { "x" } else { " " }, fc.label)
                        }
                        FormControlKind::Dropdown { options, selected } => format!(
                            "{}: {}",
                            fc.label,
                            options.get(*selected).map(String::as_str).unwrap_or("")
                        ),
                        FormControlKind::DatePicker { iso_date } => {
                            format!("{}: {iso_date}", fc.label)
                        }
                        FormControlKind::TextField { value, placeholder } => format!(
                            "{}: {}",
                            fc.label,
                            if value.is_empty() { placeholder } else { value }
                        ),
                    };
                    emit_para(
                        &mut pages_ops,
                        &mut page_fns,
                        &mut cur_col,
                        &mut y,
                        &line,
                        &[],
                        &ParaProps::default(),
                    );
                }
                DocBlock::PageBreak { .. }
                | DocBlock::SectionBreak {
                    next_page: true, ..
                } => {
                    pages_ops.push(String::with_capacity(2048));
                    page_fns.push(Vec::new());
                    cur_col = 0;
                    y = ph - m_top - font_pt;
                }
                DocBlock::SectionBreak {
                    next_page: false, ..
                } => {}
            }
        }
    } else {
        for (pi, raw_line) in text.split('\n').enumerate() {
            if raw_line.contains('\x0C')
                || raw_line.trim() == "────────────────────────────────────────"
            {
                pages_ops.push(String::with_capacity(2048));
                page_fns.push(Vec::new());
                cur_col = 0;
                y = ph - m_top - font_pt;
                continue;
            }
            let pp = word_data.para_props.get(&pi).cloned().unwrap_or_default();
            emit_para(
                &mut pages_ops,
                &mut page_fns,
                &mut cur_col,
                &mut y,
                raw_line,
                &[],
                &pp,
            );
        }
        for tbl in &word_data.tables {
            emit_table(&mut pages_ops, &mut page_fns, &mut cur_col, &mut y, tbl);
        }
    }

    let total_pages = pages_ops.len().max(1);
    let today = chrono::Local::now().format("%-d %B %Y").to_string();
    let first_img_obj = 7usize;
    let first_page_obj = first_img_obj + images.len();

    let mut xobj_res = String::new();
    for (idx, im) in images.iter().enumerate() {
        let _ = write!(xobj_res, "/{} {} 0 R ", im.name, first_img_obj + idx);
    }
    let xobj_dict = if xobj_res.is_empty() {
        String::new()
    } else {
        format!(" /XObject << {xobj_res}>>")
    };

    let mut pdf = Vec::with_capacity(16384);
    pdf.extend_from_slice(b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n");
    let mut offsets: Vec<usize> = vec![0];

    let push_text_obj = |pdf: &mut Vec<u8>, offsets: &mut Vec<usize>, num: usize, body: &str| {
        offsets.push(pdf.len());
        let _ = write!(&mut VecWriter(pdf), "{num} 0 obj\n{body}\nendobj\n");
    };

    push_text_obj(
        &mut pdf,
        &mut offsets,
        1,
        "<< /Type /Catalog /Pages 2 0 R >>",
    );
    let kid_refs: Vec<String> = (0..total_pages)
        .map(|pi| format!("{} 0 R", first_page_obj + pi * 2))
        .collect();
    push_text_obj(
        &mut pdf,
        &mut offsets,
        2,
        &format!(
            "<< /Type /Pages /Count {total_pages} /Kids [{}] >>",
            kid_refs.join(" ")
        ),
    );
    push_text_obj(
        &mut pdf,
        &mut offsets,
        3,
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica /Encoding /WinAnsiEncoding >>",
    );
    push_text_obj(
        &mut pdf,
        &mut offsets,
        4,
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Bold /Encoding /WinAnsiEncoding >>",
    );
    push_text_obj(
        &mut pdf,
        &mut offsets,
        5,
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-Oblique /Encoding /WinAnsiEncoding >>",
    );
    push_text_obj(
        &mut pdf,
        &mut offsets,
        6,
        "<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica-BoldOblique /Encoding /WinAnsiEncoding >>",
    );

    for (idx, im) in images.iter().enumerate() {
        let num = first_img_obj + idx;
        offsets.push(pdf.len());
        let hdr = format!(
            "{num} 0 obj\n<< /Type /XObject /Subtype /Image /Width {} /Height {} /ColorSpace /DeviceRGB /BitsPerComponent 8 /Filter /FlateDecode /Length {} >>\nstream\n",
            im.width,
            im.height,
            im.compressed_rgb.len()
        );
        pdf.extend_from_slice(hdr.as_bytes());
        pdf.extend_from_slice(&im.compressed_rgb);
        pdf.extend_from_slice(b"\nendstream\nendobj\n");
    }

    for (pi, body_ops) in pages_ops.iter().enumerate() {
        let page_num = first_page_obj + pi * 2;
        let cont_num = page_num + 1;
        push_text_obj(
            &mut pdf,
            &mut offsets,
            page_num,
            &format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {pw:.2} {ph:.2}] /Resources << /Font << /F1 3 0 R /F2 4 0 R /F3 5 0 R /F4 6 0 R >>{xobj_dict} >> /Contents {cont_num} 0 R >>"
            ),
        );
        let mut st = String::with_capacity(body_ops.len() + 512);
        if setup.page_border > 0 {
            let lw = if setup.page_border == 2 { 1.8 } else { 0.8 };
            let _ = writeln!(
                st,
                "q 0.45 0.45 0.45 RG {lw} w 24 24 {:.2} {:.2} re S Q",
                pw - 48.0,
                ph - 48.0
            );
        }
        if !setup.watermark.trim().is_empty() {
            let _ = writeln!(
                st,
                "q 0.88 0.88 0.88 rg BT /F2 48 Tf {:.2} {:.2} Td ({}) Tj ET Q",
                pw * 0.22,
                ph * 0.48,
                pdf_escape(setup.watermark.trim())
            );
        }
        let hdr_tmpl = setup.header_for_page(pi + 1);
        if !hdr_tmpl.trim().is_empty() {
            let hdr = PageSetup::expand(hdr_tmpl, pi + 1, total_pages, title, &today);
            let _ = writeln!(
                st,
                "q 0.45 0.45 0.45 rg BT /F1 9 Tf {:.2} {:.2} Td ({}) Tj ET Q",
                m_left,
                ph - m_top * 0.55,
                pdf_escape(&hdr)
            );
        }
        let ftr_tmpl = setup.footer_for_page(pi + 1);
        if !ftr_tmpl.trim().is_empty() {
            let ftr = PageSetup::expand(ftr_tmpl, pi + 1, total_pages, title, &today);
            let _ = writeln!(
                st,
                "q 0.45 0.45 0.45 rg BT /F1 9 Tf {:.2} {:.2} Td ({}) Tj ET Q",
                m_left,
                m_bot * 0.45,
                pdf_escape(&ftr)
            );
        }
        // Page-bottom footnotes rendered above the footer margin
        if let Some(fns) = page_fns.get(pi)
            && !fns.is_empty()
        {
            let mut fy = m_bot + (fns.len() as f32) * 11.5 + 8.0;
            let _ = writeln!(
                st,
                "q 0.55 0.55 0.58 RG 0.6 w {:.2} {:.2} m {:.2} {:.2} l S Q",
                m_left,
                fy + 6.0,
                m_left + body_w * 0.35,
                fy + 6.0
            );
            for (fid, fbody) in fns {
                let _ = writeln!(
                    st,
                    "q 0.25 0.25 0.28 rg BT /F1 8.5 Tf {:.2} {:.2} Td ({}. {}) Tj ET Q",
                    m_left,
                    fy - 4.0,
                    pdf_escape(fid),
                    pdf_escape(fbody)
                );
                fy -= 11.5;
            }
        }
        st.push_str(body_ops);
        push_text_obj(
            &mut pdf,
            &mut offsets,
            cont_num,
            &format!("<< /Length {} >>\nstream\n{}endstream", st.len(), st),
        );
    }

    let xref_pos = pdf.len();
    let total_objs = offsets.len();
    let mut tail = format!("xref\n0 {total_objs}\n0000000000 65535 f \n");
    for &off in &offsets[1..] {
        let _ = writeln!(tail, "{off:010} 00000 n ");
    }
    let _ = write!(
        tail,
        "trailer\n<< /Size {total_objs} /Root 1 0 R >>\nstartxref\n{xref_pos}\n%%EOF\n"
    );
    pdf.extend_from_slice(tail.as_bytes());
    pdf
}

pub(super) struct VecWriter<'a>(&'a mut Vec<u8>);
impl std::fmt::Write for VecWriter<'_> {
    fn write_str(&mut self, s: &str) -> std::fmt::Result {
        self.0.extend_from_slice(s.as_bytes());
        Ok(())
    }
}

// ============================================================================
// 12. OpenDocument Text (`.odt`) Exporter (ODF 1.2 Pure Rust)
// ============================================================================
