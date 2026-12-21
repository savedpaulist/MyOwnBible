//! A4 export. Use the same embedded Unicode font on mobile and desktop.
use anyhow::Result;
use flate2::{Compression, write::ZlibEncoder};
use pulldown_cmark::{Event, Parser, Tag, TagEnd};
use std::{collections::BTreeMap, io::Write, path::Path};

const FONT: &[u8] =
    include_bytes!("../../../android/app/src/main/assets/fonts/GentiumPlus-Regular.ttf");
const FRAME: &str = "0.68 0.65 0.59 RG 0.6 w 36 36 523 770 re S 0.12 g\n";

#[derive(Default)]
struct Pdf(Vec<Vec<u8>>);
impl Pdf {
    fn object(&mut self, data: impl Into<Vec<u8>>) -> usize {
        self.0.push(data.into());
        self.0.len()
    }
    fn stream(&mut self, attributes: &str, data: &[u8]) -> Result<usize> {
        let mut encoder = ZlibEncoder::new(Vec::new(), Compression::fast());
        encoder.write_all(data)?;
        let bytes = encoder.finish()?;
        let mut stream = format!(
            "<< {attributes} /Length {} /Filter /FlateDecode >>\nstream\n",
            bytes.len()
        )
        .into_bytes();
        stream.extend(bytes);
        stream.extend(b"\nendstream");
        Ok(self.object(stream))
    }
    fn finish(self) -> Result<Vec<u8>> {
        let mut out = b"%PDF-1.7\n%\xff\xff\xff\xff\n".to_vec();
        let count = self.0.len() + 1;
        let mut table = format!("xref\n0 {count}\n0000000000 65535 f \n");
        for (i, obj) in self.0.into_iter().enumerate() {
            table.push_str(&format!("{:010} 00000 n \n", out.len()));
            writeln!(out, "{} 0 obj", i + 1)?;
            out.extend(obj);
            out.extend(b"\nendobj\n");
        }
        let offset = out.len();
        write!(
            out,
            "{table}trailer\n<< /Size {count} /Root 1 0 R >>\nstartxref\n{offset}\n%%EOF\n"
        )?;
        Ok(out)
    }
}

pub fn render(title: &str, body: &str, directory: &Path) -> Result<Vec<u8>> {
    let face = ttf_parser::Face::parse(FONT, 0).map_err(|_| anyhow::anyhow!("Gentium Plus"))?;
    let scale = 1000. / face.units_per_em() as f32;
    let mut pdf = Pdf::default();
    pdf.object("<< /Type /Catalog /Pages 2 0 R >>");
    pdf.object("");
    let mut resources = String::new();
    let mut glyphs = BTreeMap::new();
    let mut pages = Vec::new();
    let mut page = FRAME.to_owned();
    let mut y = 770.;
    let mut line = String::new();
    let mut size = 19.;
    let mut image = false;
    let events = [Event::Text(title.into()), Event::HardBreak]
        .into_iter()
        .chain(Parser::new_ext(
            body,
            pulldown_cmark::Options::ENABLE_STRIKETHROUGH,
        ))
        .chain([Event::HardBreak]);
    for event in events {
        match event {
            Event::Start(Tag::Heading { .. }) => {
                size = 16.;
                continue;
            }
            Event::Start(Tag::Item) => {
                line.push_str("• ");
                continue;
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                image = true;
                if let Some((path, width)) = super::note_media::resolve(directory, &dest_url)
                    && let Ok(bitmap) = image::open(path)
                {
                    let bitmap = bitmap.thumbnail(1400, 1400).to_rgb8();
                    let (w, h) = bitmap.dimensions();
                    let factor = ((width as f32 * 0.75).min(464.) / w as f32)
                        .min(620. / h as f32)
                        .min(1.);
                    let height = h as f32 * factor;
                    if y - height < 60. {
                        pages.push(std::mem::replace(&mut page, FRAME.to_owned()));
                        y = 770.;
                    }
                    y -= height;
                    let id=pdf.stream(&format!("/Type /XObject /Subtype /Image /ColorSpace /DeviceRGB /BitsPerComponent 8 /Width {w} /Height {h}"),bitmap.as_raw())?;
                    resources.push_str(&format!("/I{id} {id} 0 R "));
                    page.push_str(&format!(
                        "q {} 0 0 {height} 65 {y} cm /I{id} Do Q\n",
                        w as f32 * factor
                    ));
                    y -= 24.;
                }
                continue;
            }
            Event::End(TagEnd::Image) => {
                image = false;
                continue;
            }
            Event::Text(text) | Event::Code(text) if !image => {
                line.push_str(&text);
                continue;
            }
            Event::HardBreak
            | Event::SoftBreak
            | Event::End(
                TagEnd::Heading(_) | TagEnd::Paragraph | TagEnd::Item | TagEnd::CodeBlock,
            ) => {}
            _ => continue,
        }
        for paragraph in line.lines() {
            let mut width = 0.;
            let mut hex = String::new();
            for word in paragraph.split_inclusive(char::is_whitespace) {
                let chars = word
                    .chars()
                    .map(|ch| {
                        let id = face.glyph_index(ch).unwrap_or_default();
                        let advance =
                            (face.glyph_hor_advance(id).unwrap_or(0) as f32 * scale).round() as u16;
                        glyphs.insert(id.0, (ch, advance));
                        (id.0, advance as f32 * size / 1000.)
                    })
                    .collect::<Vec<_>>();
                let word_width = chars.iter().map(|p| p.1).sum::<f32>();
                for (i, (id, advance)) in chars.into_iter().enumerate() {
                    if width > 0. && (width + advance > 464. || i == 0 && width + word_width > 464.)
                    {
                        page.push_str(&format!("BT /F {size} Tf 65 {y} Td <{hex}> Tj ET\n"));
                        hex.clear();
                        width = 0.;
                        y -= size * 1.45;
                    }
                    if y < 60. {
                        pages.push(std::mem::replace(&mut page, FRAME.to_owned()));
                        y = 770.;
                    }
                    hex.push_str(&format!("{id:04X}"));
                    width += advance;
                }
            }
            page.push_str(&format!("BT /F {size} Tf 65 {y} Td <{hex}> Tj ET\n"));
            y -= size * 1.45;
        }
        line.clear();
        size = 12.;
    }
    pages.push(page);
    let mut cmap = String::from(
        "/CIDInit /ProcSet findresource begin 12 dict begin begincmap /CIDSystemInfo << /Registry (Adobe) /Ordering (UCS) /Supplement 0 >> def /CMapName /Gentium def /CMapType 2 def 1 begincodespacerange <0000> <FFFF> endcodespacerange\n",
    );
    let mut widths = String::new();
    for (&id, &(ch, width)) in &glyphs {
        let unicode = ch
            .encode_utf16(&mut [0; 2])
            .iter()
            .map(|c| format!("{c:04X}"))
            .collect::<String>();
        cmap.push_str(&format!("1 beginbfchar <{id:04X}> <{unicode}> endbfchar\n"));
        widths.push_str(&format!("{id} [{width}] "));
    }
    cmap.push_str("endcmap CMapName currentdict /CMap defineresource pop end end");
    let map = pdf.stream("", cmap.as_bytes())?;
    let file = pdf.stream(&format!("/Length1 {}", FONT.len()), FONT)?;
    let desc=pdf.object(format!("<< /Type /FontDescriptor /FontName /GentiumPlus /Flags 4 /FontBBox [-800 -600 2000 1600] /ItalicAngle 0 /Ascent 1000 /Descent -300 /CapHeight 680 /StemV 80 /FontFile2 {file} 0 R >>"));
    let cid=pdf.object(format!("<< /Type /Font /Subtype /CIDFontType2 /BaseFont /GentiumPlus /CIDSystemInfo << /Registry (Adobe) /Ordering (Identity) /Supplement 0 >> /CIDToGIDMap /Identity /FontDescriptor {desc} 0 R /W [{widths}] >>"));
    let font=pdf.object(format!("<< /Type /Font /Subtype /Type0 /BaseFont /GentiumPlus /Encoding /Identity-H /DescendantFonts [{cid} 0 R] /ToUnicode {map} 0 R >>"));
    let mut kids = String::new();
    let count = pages.len();
    for content in pages {
        let stream = pdf.stream("", content.as_bytes())?;
        let id=pdf.object(format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 595 842] /Resources << /Font << /F {font} 0 R >> /XObject << {resources} >> >> /Contents {stream} 0 R >>"));
        kids.push_str(&format!("{id} 0 R "));
    }
    pdf.0[1] = format!("<< /Type /Pages /Kids [{kids}] /Count {count} >>").into_bytes();
    pdf.finish()
}

#[test]
fn export_unicode() {
    let data = render(
        "Начало мудрости",
        &"## Деяния 4:25\n\nСлово и **текст** · Ἐν ἀρχῇ ἦν ὁ λόγος.\n\n".repeat(45),
        Path::new("."),
    )
    .unwrap();
    assert!(data.starts_with(b"%PDF-"));
    assert!(data.windows(8).any(|s| s == b"/Count 3"));
}
