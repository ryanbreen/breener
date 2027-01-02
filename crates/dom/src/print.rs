//! A document in the format of html5lib's tests, which is also good to look at.

use crate::{AttrNs, Document, Kind, NodeId, Ns};
use std::fmt::Write;

/// The nodes below TOP, each on a line of its own.
pub fn tree(d: &Document, top: NodeId) -> String {
    let mut out = String::new();
    // A document can be deep, so this keeps its own list of what is to do.
    let mut left: Vec<(NodeId, usize, bool)> = vec![(top, 0, false)];
    while let Some((id, depth, shown)) = left.pop() {
        let mut below = depth;
        if shown {
            below += 1;
            let margin = " ".repeat(2 * depth);
            let _ = match d.kind(id) {
                Kind::Document => Ok(()),
                Kind::Fragment => writeln!(out, "| {margin}content"),
                Kind::Doctype { name, public, system } if public.is_empty() && system.is_empty() => writeln!(out, "| {margin}<!DOCTYPE {name}>"),
                Kind::Doctype { name, public, system } => writeln!(out, "| {margin}<!DOCTYPE {name} \"{public}\" \"{system}\">"),
                Kind::Text(t) => writeln!(out, "| {margin}\"{t}\""),
                Kind::Comment(t) => writeln!(out, "| {margin}<!-- {t} -->"),
                Kind::Instruction { target, data } => writeln!(out, "| {margin}<?{target} {data}?>"),
                Kind::Element(e) => {
                    let space = match e.ns {
                        Ns::Html | Ns::Other(_) => "",
                        Ns::Svg => "svg ",
                        Ns::MathMl => "math ",
                    };
                    let _ = writeln!(out, "| {margin}<{space}{}>", e.name);
                    let mut lines: Vec<String> = e.attrs.iter().map(|at| {
                        let space = match at.ns {
                            AttrNs::None | AttrNs::Other(_) => "",
                            AttrNs::Xlink => "xlink ",
                            AttrNs::Xml => "xml ",
                            AttrNs::Xmlns => "xmlns ",
                        };
                        format!("{space}{}=\"{}\"", at.name, at.value)
                    }).collect();
                    lines.sort_by(|x, y| x.encode_utf16().cmp(y.encode_utf16()));
                    lines.iter().try_for_each(|line| writeln!(out, "| {margin}  {line}"))
                }
            };
        }
        let mut next: Vec<(NodeId, usize, bool)> = d.children(id).map(|n| (n, below, true)).collect();
        if let Some(contents) = d.el(id).and_then(|e| e.contents) {
            next.insert(0, (contents, below, true));
        }
        left.extend(next.into_iter().rev());
    }
    out
}
