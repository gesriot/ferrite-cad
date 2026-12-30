// SPDX-License-Identifier: MIT
//! Both writers consume the same paper geometry, including the lettering.
use super::{Label, Page, lettering::glyph};
use crate::publish::{Existing, check_export_paths, publish_bytes};
use ferritecad_kernel::OperationContext;
use ferritecad_types::{CadError, Result};
use std::{
    collections::{BTreeMap, BTreeSet},
    fmt::Write,
    path::Path,
};

const SAME: &str = "The drawing cannot replace the native document.";
const PT: f64 = 72. / 25.4;

impl Label {
    fn origin(&self) -> [f64; 2] {
        let (s, c) = self.angle.sin_cos();
        [
            self.at[0] - 0.5 * (self.width() * c + self.height * s),
            self.at[1] + 0.5 * (self.height * c - self.width() * s),
        ]
    }
}

impl Page {
    pub fn publish(
        &self,
        source: &Path,
        destination: &Path,
        existing: Existing<'_>,
        context: &OperationContext,
    ) -> Result<usize> {
        check_export_paths(source, destination, existing, SAME)?;
        let bytes = match destination
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase()
            .as_str()
        {
            "svg" => self.svg(context)?.into_bytes(),
            "pdf" => self.pdf(context)?,
            _ => return Err(CadError::input("Use a .pdf or .svg drawing file.")),
        };
        publish_bytes(source, destination, existing, SAME, &bytes, context)?;
        Ok(bytes.len())
    }

    pub fn svg(&self, ctx: &OperationContext) -> Result<String> {
        let [w, h] = self.size;
        let mut out = format!(
            r#"<svg xmlns="http://www.w3.org/2000/svg" width="{w}mm" height="{h}mm" viewBox="0 0 {w} {h}" fill="none" stroke="black" stroke-linecap="round" stroke-linejoin="round">
"#
        );
        for line in self.lines() {
            ctx.check_cancelled()?;
            write!(out, r#"<path stroke-width="{}" "#, line.width).expect("String");
            if line.fill {
                out.push_str("fill=\"black\" ")
            }
            if !line.dash.is_empty() {
                out.push_str("stroke-dasharray=\"");
                for d in line.dash {
                    write!(out, "{d} ").expect("String")
                }
                out.push_str("\" ");
            }
            out.push_str("d=\"");
            for (i, [x, y]) in line.points.iter().enumerate() {
                let op = if i == 0 { 'M' } else { 'L' };
                write!(out, "{op}{x:.6} {y:.6}").expect("String");
            }
            out.push_str(if line.fill { "Z\"/>\n" } else { "\"/>\n" });
        }
        for label in self.labels() {
            let [x, y] = label.origin();
            let scale = label.height / 1000.;
            let color = if label.missing { "red" } else { "black" };
            let text = label
                .text
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            writeln!(out,r#"<g transform="translate({x:.6} {y:.6}) rotate({}) scale({scale} -{scale})" stroke="{color}" stroke-width="82"><title>{text}</title>"#,label.angle.to_degrees()).expect("String");
            for (i, c) in label.text.chars().enumerate() {
                write!(out, r#"<path transform="translate({} 0)" d=""#, i * 800).expect("String");
                for path in glyph(c) {
                    for (j, [x, y]) in path.into_iter().enumerate() {
                        let op = if j == 0 { 'M' } else { 'L' };
                        write!(out, "{op}{x} {y}").expect("String");
                    }
                }
                out.push_str("\"/>\n");
            }
            out.push_str("</g>\n");
        }
        out.push_str("</svg>\n");
        Ok(out)
    }

    pub fn pdf(&self, ctx: &OperationContext) -> Result<Vec<u8>> {
        let [w, h] = self.size;
        let mut objects = vec![
            "<< /Type /Catalog /Pages 2 0 R >>".to_owned(),
            "<< /Type /Pages /Kids [3 0 R] /Count 1 >>".to_owned(),
            format!(
                "<< /Type /Page /Parent 2 0 R /MediaBox [0 0 {:.8} {:.8}] /Resources << /Font << /F 5 0 R >> >> /Contents 4 0 R >>",
                w * PT,
                h * PT
            ),
            String::new(),
            String::new(),
            String::new(),
        ];
        let chars: BTreeSet<_> = self.labels().flat_map(|l| l.text.chars()).collect();
        if chars.len() > 255 {
            return Err(CadError::input(
                "Use at most 255 distinct characters on a sheet.",
            ));
        }
        let mut codes = BTreeMap::new();
        let mut procs = String::new();
        let mut names = String::new();
        let mut cmap = String::from(
            "/CIDInit /ProcSet findresource begin 12 dict begin begincmap\n/CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def\n/CMapName /SheetUnicode def /CMapType 2 def\n1 begincodespacerange\n<00> <FF>\nendcodespacerange\n",
        );
        for (i, c) in chars.iter().enumerate() {
            let code = i + 1;
            codes.insert(*c, code);
            let mut glyph_stream = String::from("800 0 d0\n82 w 1 J 1 j\n");
            for path in glyph(*c) {
                for (j, [x, y]) in path.into_iter().enumerate() {
                    let op = if j == 0 { 'm' } else { 'l' };
                    writeln!(glyph_stream, "{x} {y} {op}").expect("String");
                }
                glyph_stream.push_str("S\n");
            }
            objects.push(stream(&glyph_stream));
            write!(procs, "/g{code} {} 0 R ", objects.len()).expect("String");
            write!(names, "/g{code} ").expect("String");
            if i % 100 == 0 {
                writeln!(cmap, "{} beginbfchar", (chars.len() - i).min(100)).expect("String")
            }
            write!(cmap, "<{code:02X}> <").expect("String");
            for word in c.encode_utf16(&mut [0; 2]) {
                write!(cmap, "{word:04X}").expect("String")
            }
            cmap.push_str(">\n");
            if code % 100 == 0 || code == chars.len() {
                cmap.push_str("endbfchar\n")
            }
        }
        cmap.push_str("endcmap CMapName currentdict /CMap defineresource pop end end\n");
        objects[5] = stream(&cmap);
        objects[4] = format!(
            "<< /Type /Font /Subtype /Type3 /Name /F /FontBBox [0 -200 800 1100] /FontMatrix [0.001 0 0 0.001 0 0] /Resources << >> /CharProcs << {procs}>> /Encoding << /Type /Encoding /Differences [1 {names}] >> /FirstChar 1 /LastChar {} /Widths [{}] /ToUnicode 6 0 R >>",
            chars.len(),
            "800 ".repeat(chars.len())
        );
        let mut content = format!("{PT:.10} 0 0 -{PT:.10} 0 {:.10} cm\n1 J 1 j\n", h * PT);
        for line in self.lines() {
            ctx.check_cancelled()?;
            write!(content, "{} w [", line.width).expect("String");
            for d in line.dash {
                write!(content, "{d} ").expect("String")
            }
            content.push_str("] 0 d\n");
            for (i, [x, y]) in line.points.iter().enumerate() {
                let op = if i == 0 { 'm' } else { 'l' };
                writeln!(content, "{x:.6} {y:.6} {op}").expect("String");
            }
            content.push_str(if line.fill { "b\n" } else { "S\n" });
        }
        content.push_str("[] 0 d\n");
        for label in self.labels() {
            let [x, y] = label.origin();
            let (s, c) = label.angle.sin_cos();
            let color = if label.missing {
                "1 0 0 RG 1 0 0 rg"
            } else {
                "0 G 0 g"
            };
            write!(
                content,
                "{color} BT /F {:.8} Tf {c:.9} {s:.9} {s:.9} {:.9} {x:.6} {y:.6} Tm <",
                label.height, -c
            )
            .expect("String");
            for c in label.text.chars() {
                write!(content, "{:02X}", codes[&c]).expect("String")
            }
            content.push_str("> Tj ET\n");
        }
        objects[3] = stream(&content);
        let mut file = "%PDF-1.4\n".to_owned();
        let mut xref = format!("xref\n0 {}\n0000000000 65535 f \n", objects.len() + 1);
        for (i, object) in objects.iter().enumerate() {
            writeln!(xref, "{:010} 00000 n ", file.len()).expect("String");
            writeln!(file, "{} 0 obj\n{object}\nendobj", i + 1).expect("String");
        }
        let offset = file.len();
        writeln!(
            file,
            "{xref}trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{offset}\n%%EOF",
            objects.len() + 1
        )
        .expect("String");
        Ok(file.into_bytes())
    }
}
fn stream(s: &str) -> String {
    format!("<< /Length {} >>\nstream\n{s}endstream", s.len())
}
