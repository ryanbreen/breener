//! What a run found: a page that needs nothing from outside, the same as JSON, and a few lines for the terminal.

use crate::browsers::NAMES;
use crate::figures::{spread, Figures};
use crate::looks::Looked;
use crate::{procs, Failed};
use libjson::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::path::Path;

pub struct Report {
    pub looked: Vec<Looked>,
    pub figures: Figures,
    pub versions: [String; 3],
    /// Before and after.
    pub load: [f64; 2],
    pub size: (u32, u32),
    pub views: u32,
    pub delay: u64,
    /// What a browser asked for and nobody had saved.
    pub missing: BTreeSet<(String, String)>,
    pub took: f64,
    pub last: Option<Value>,
}

/// The figures of an earlier run.
pub fn last(path: &Path) -> Option<Value> {
    libjson::from_slice(&std::fs::read(path).ok()?).ok()
}

fn esc(text: &str) -> String {
    text.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}
/// A number with as many digits as somebody looks at.
fn num(v: f64) -> String {
    if v.abs() >= 100.0 || v == v.round() { format!("{v:.0}") } else if v.abs() >= 10.0 { format!("{v:.1}") } else { format!("{v:.2}") }
}
fn round(v: f64) -> f64 {
    (v * 100.0).round() / 100.0
}

/// A line of the list of what to do next.
#[derive(Default)]
struct Line {
    pages: BTreeSet<String>,
    causes: usize,
    /// The sum over the pages of the part of each that follows from it, in percent.
    share: f64,
    /// The heaviest ones: how heavy, and what is told of them.
    told: Vec<(f64, String)>,
}

impl Report {
    fn lines(&self) -> Vec<(String, Line)> {
        let mut all: BTreeMap<String, Line> = BTreeMap::new();
        for l in &self.looked {
            let things = l.off[l.near - 1].all.max(1) as f64;
            for c in &l.causes {
                let line = all.entry(c.group.clone()).or_default();
                let share = c.weight as f64 * 100.0 / things;
                line.pages.insert(l.page.name.clone());
                line.causes += 1;
                line.share += share;
                let text = if c.text.is_empty() { String::new() } else { format!(" “{}”", c.text) };
                line.told.push((share, format!("{}: {}{text}: {} is {}, {} in Safari and {} in Chrome", l.page.name, c.name, c.kind, num(c.is), num(c.should[0]), num(c.should[1]))));
            }
        }
        let mut all: Vec<(String, Line)> = all.into_iter().collect();
        all.iter_mut().for_each(|l| l.1.told.sort_by(|a, b| b.0.total_cmp(&a.0)));
        all.sort_by(|a, b| b.1.share.total_cmp(&a.1.share).then(b.1.pages.len().cmp(&a.1.pages.len())));
        all
    }
    /// How many pages are done, and the means of how far Breener is and of the yardstick.
    fn looks(&self) -> Option<(usize, f64, f64)> {
        let n = self.looked.len() as f64;
        let sum = self.looked.iter().map(Looked::far).fold((0.0, 0.0), |s, f| (s.0 + f.0, s.1 + f.1));
        (n > 0.0).then(|| (self.looked.iter().filter(|l| l.done()).count(), sum.0 / n, sum.1 / n))
    }
    /// The figures that are shown first: a name, a unit, and for each browser the mean of the pages' middles.
    fn first(&self) -> Vec<(&'static str, &'static str, [Option<f64>; 3])> {
        let of = |prefix: &str| {
            let mut out = [None; 3];
            for (which, slot) in out.iter_mut().enumerate() {
                let all: Vec<f64> = self.figures.0.iter().filter(|(n, _)| n.starts_with(prefix)).filter(|(_, v)| !v[which].is_empty()).map(|(_, v)| spread(&v[which])[0]).collect();
                if !all.is_empty() {
                    *slot = Some(all.iter().sum::<f64>() / all.len() as f64);
                }
            }
            out
        };
        [
            ("Start, warm, to the first text", "ms", "start|warm"),
            ("A new page, to its first text", "ms", "open|first text"),
            ("A new page, to the whole of it", "ms", "open|whole page"),
            ("The same page again, to its first text", "ms", "again|first text"),
            ("Late frames while scrolling", "percent", "scrolling|late frames"),
            ("Memory with one page", "MB", "memory|one page|MB"),
            ("Memory with ten tabs", "MB", "memory|ten tabs|MB"),
        ].into_iter().map(|(name, unit, prefix)| (name, unit, of(prefix))).filter(|f| f.2.iter().any(Option::is_some)).collect()
    }

    fn json(&self, whole: bool) -> Value {
        let pages: BTreeMap<String, Value> = self.looked.iter().map(|l| {
            let (own, yard) = l.far();
            let mut v = json!({
                "far": round(own), "yardstick": round(yard), "done": l.done(), "things": l.off[l.near - 1].all, "causes": l.causes.len(),
                "off": l.off.map(|o| round(o.share())).to_vec(), "wrong": l.off.map(|o| round(o.own_share())).to_vec(), "differs": l.differs.map(round).to_vec(), "high": l.high.map(round).to_vec(),
            });
            if whole {
                v["why"] = Value::Array(l.causes.iter().map(crate::looks::Told::json).collect());
            }
            (l.page.name.clone(), v)
        }).collect();
        let most = if whole { usize::MAX } else { 40 };
        let list: Vec<Value> = self.lines().iter().take(most).map(|(name, l)| json!({
            "what": name.clone(), "pages": l.pages.len(), "causes": l.causes, "share": round(l.share),
        })).collect();
        let looks = self.looks().map_or(Value::Null, |(done, own, yard)| json!({"done": done, "pages": self.looked.len(), "far": round(own), "yardstick": round(yard)}));
        let first: BTreeMap<String, Value> = self.first().into_iter().map(|(n, _, v)| (n.to_owned(), json!(v.map(|v| v.map(round)).to_vec()))).collect();
        json!({
            "versions": self.versions.to_vec(), "system": procs::system(), "machine": procs::machine(), "load": self.load.to_vec(), "window": vec![self.size.0, self.size.1],
            "windows": self.views, "delay": self.delay, "scripts": false, "seconds": self.took.round(), "looks": looks, "first": first,
            "pages": Value::Object(pages.into_iter().collect()), "figures": self.figures.json(), "list": Value::Array(list),
        })
    }

    pub fn words(&self) -> String {
        let mut out = String::new();
        if let Some((done, own, yard)) = self.looks() {
            let _ = writeln!(out, "looks: {done} of {} pages are done; on average {} percent off, and Safari and Chrome are {} from each other", self.looked.len(), num(own), num(yard));
        }
        for l in self.looked.iter().filter(|_| self.looked.len() <= 6) {
            let (own, yard) = l.far();
            let _ = writeln!(out, "{}: {} percent off, the yardstick is {}; places {} wrong and {} off, points {}", l.page.name, num(own), num(yard), num(l.off[l.near - 1].own_share()), num(l.off[l.near - 1].share()), num(l.differs[l.near - 1]));
            for c in l.causes.iter().take(12) {
                let _ = writeln!(out, "  {} {}: {} is {}, {} in Safari, {} in Chrome [{}] {}", c.weight, c.name, c.kind, num(c.is), num(c.should[0]), num(c.should[1]), c.group, c.text);
            }
        }
        for (name, unit, v) in self.first() {
            let _ = write!(out, "{name}, {unit}:");
            for (n, v) in NAMES.iter().zip(v) {
                let _ = write!(out, " {n} {}", v.map_or("-".into(), num));
            }
            out.push('\n');
        }
        out
    }

    pub fn write(&self, folder: &Path) -> Result<(), Failed> {
        // One line for each thing, so that two runs are easy to lay side by side.
        let mut text = String::from("{\n");
        let parts = self.json(false);
        let all: Vec<(&String, &Value)> = parts.as_object().into_iter().flatten().collect();
        for (n, (name, v)) in all.iter().enumerate() {
            let _ = write!(text, "{}:", Value::String((*name).clone()));
            match v {
                Value::Object(o) if o.len() > 3 => {
                    let lines: Vec<String> = o.iter().map(|(k, v)| format!("{}:{v}", Value::String(k.clone()))).collect();
                    let _ = write!(text, "{{\n{}\n}}", lines.join(",\n"));
                }
                Value::Array(a) if a.first().is_some_and(Value::is_object) => {
                    let lines: Vec<String> = a.iter().map(Value::to_string).collect();
                    let _ = write!(text, "[\n{}\n]", lines.join(",\n"));
                }
                v => {
                    let _ = write!(text, "{v}");
                }
            }
            text += if n + 1 < all.len() { ",\n" } else { "\n}\n" };
        }
        std::fs::write(folder.join("figures.json"), text)?;
        std::fs::write(folder.join("report.json"), libjson::to_string(&self.json(true)))?;
        Ok(std::fs::write(folder.join("report.html"), self.html())?)
    }

    fn html(&self) -> String {
        let mut o = String::new();
        let was = |path: &[&str]| -> Option<f64> {
            let mut v = self.last.as_ref()?;
            for p in path {
                v = v.get(*p)?;
            }
            v.as_f64()
        };
        let [b, s, c] = &self.versions;
        let _ = write!(o, "<!doctype html><meta charset=utf-8><title>Breener beside Safari and Chrome</title><style>{}</style><h1>Breener beside Safari and Chrome</h1>", include_str!("report.css"));
        let _ = write!(o, "<p class=soft>Breener {} · Safari {} · Chrome {} · {} on {} · load {} before and {} after · windows of {}×{} · scripts off in all three{} · made in {} minutes</p>",
            esc(b), esc(s), esc(c), esc(&procs::system()), esc(&procs::machine()), num(self.load[0]), num(self.load[1]), self.size.0, self.size.1,
            if self.delay > 0 { format!(" · the server waits {} ms with each answer", self.delay) } else { String::new() }, num(self.took / 60.0));
        o += "<h2 id=first>At a glance</h2><table><tr><th>What<th class=n>Breener<th class=n>Safari<th class=n>Chrome<th class=n>Breener, last run</tr>";
        if let Some((done, own, yard)) = self.looks() {
            let _ = write!(o, "<tr><td>Pages that look right, which means no farther from the nearer one than the two are from each other<td class=n><b>{done} of {}</b><td class=n><td class=n><td class=n>{}</tr>",
                self.looked.len(), was(&["looks", "done"]).map_or("–".into(), |d| format!("{d} of {}", was(&["looks", "pages"]).unwrap_or(0.0))));
            let _ = write!(o, "<tr><td>How far a page is off on average, in percent. For the other two: how far they are from each other<td class=n><b>{}</b><td class=n colspan=2 style=text-align:center>{}<td class=n>{}</tr>", num(own), num(yard), was(&["looks", "far"]).map_or("–".into(), num));
        }
        for (name, unit, v) in self.first() {
            let old = self.last.as_ref().and_then(|l| l.get("first")?.get(name)?.get(0usize)?.as_f64());
            let _ = write!(o, "<tr><td>{name}, in {unit}<td class=n><b>{}</b><td class=n>{}<td class=n>{}<td class=n>{}</tr>", v[0].map_or("–".into(), num), v[1].map_or("–".into(), num), v[2].map_or("–".into(), num), old.map_or("–".into(), num));
        }
        o += "</table><p class=soft>The machine is a virtual one and shared. Its graphics are virtual too, so the times are good for a comparison, and are not those of a real Mac.</p>";
        o += "<p><a href=#list>The list of what to do next</a> · <a href=#pages>The pages</a> · <a href=#figures>All figures</a> · <a href=#how>How it is measured</a></p>";
        self.html_list(&mut o);
        self.html_pages(&mut o);
        self.html_figures(&mut o);
        o += include_str!("how.html");
        if !self.missing.is_empty() {
            let _ = write!(o, "<h3>Files that a browser asked for and that are not saved</h3><p class=small>");
            for (who, url) in self.missing.iter().take(40) {
                let _ = write!(o, "{who}: <code>{}</code><br>", esc(&url.chars().take(160).collect::<String>()));
            }
            let _ = write!(o, "{} in all.</p>", self.missing.len());
        }
        o
    }
    fn html_list(&self, o: &mut String) {
        if self.looked.is_empty() {
            return;
        }
        *o += "<h2 id=list>The list: what to do next</h2><p>Each line is what the first wrong elements have in common. <i>Share</i> is how much of the pages follows from it: 100 is one whole page.</p>\
            <table><tr><th>What<th class=n>Share<th class=n>Pages<th class=n>Causes<th>The heaviest ones</tr>";
        for (name, l) in self.lines().iter().take(120) {
            let told: String = l.told.iter().take(3).map(|t| format!("<div>{}</div>", esc(&t.1))).collect();
            let _ = write!(o, "<tr><td><b>{}</b><td class=n>{}<td class=n>{}<td class=n>{}<td class=small>{told}</tr>", esc(name), num(l.share), l.pages.len(), l.causes);
        }
        *o += "</table>";
    }
    fn html_pages(&self, o: &mut String) {
        if self.looked.is_empty() {
            return;
        }
        *o += "<h2 id=pages>The pages, the worst first</h2><p>In percent. <i>Off</i> is the mean of the places that are wrong by themselves and the points that differ, beside the nearer of the two. The <i>yardstick</i> is the same for Safari beside Chrome.</p>\
            <div class=head><span>Page</span><span>Off</span><span>Yardstick</span><span>Wrong places</span><span>Points that differ</span><span>Causes</span></div>";
        let mut all: Vec<&Looked> = self.looked.iter().collect();
        all.sort_by(|a, b| (b.far().0 - b.far().1).total_cmp(&(a.far().0 - a.far().1)));
        for l in all {
            let (own, yard) = l.far();
            let old = self.last.as_ref().and_then(|v| v.get("pages")?.get(&*l.page.name)?.get("far")?.as_f64()).map_or(String::new(), |v| format!(" <span class=soft>was {}</span>", num(v)));
            let _ = write!(o, "<details><summary><b>{}</b><span class={}>{}{old}</span><span>{}</span><span>{} of {}</span><span>{}</span><span>{}</span></summary>",
                esc(&l.page.name), if l.done() { "good" } else { "bad" }, num(own), num(yard), l.off[l.near - 1].own, l.off[l.near - 1].all, num(l.differs[l.near - 1]), l.causes.len());
            if !l.page.was.is_empty() {
                let _ = write!(o, "<p class=small>{}</p>", esc(&l.page.was));
            }
            let _ = write!(o, "<p class=small>Places that are not where they should be, with all that were only moved: beside Safari {}, beside Chrome {}, and those two {}. Points that differ, in the same order: {}, {}, and {}. Heights: {}, {}, and {}.</p><div class=four>",
                num(l.off[0].share()), num(l.off[1].share()), num(l.off[2].share()), num(l.differs[0]), num(l.differs[1]), num(l.differs[2]), num(l.high[0]), num(l.high[1]), num(l.high[2]));
            let marked = format!("What differs from {}", NAMES[l.near]);
            for (name, data) in NAMES.iter().copied().chain([&*marked]).zip(&l.pictures) {
                let _ = write!(o, "<figure><figcaption>{name}</figcaption><img loading=lazy src=\"{data}\" alt=\"\"></figure>");
            }
            *o += "</div>";
            if !l.causes.is_empty() {
                *o += "<table class=small><tr><th>Cause, in the order of the page<th>Wrong<th class=n>Breener<th class=n>Safari<th class=n>Chrome<th class=n>Things that follow<th>Group</tr>";
                for c in l.causes.iter().take(60) {
                    let _ = write!(o, "<tr><td><code>{}</code> {}<td>{}<td class=n>{}<td class=n>{}<td class=n>{}<td class=n>{}<td>{}</tr>", esc(&c.name), esc(&c.text), c.kind, num(c.is), num(c.should[0]), num(c.should[1]), c.weight, esc(&c.group));
                }
                *o += "</table>";
                if l.causes.len() > 60 {
                    let _ = write!(o, "<p class=small>And {} more, which the JSON has.</p>", l.causes.len() - 60);
                }
            }
            *o += "</details>";
        }
    }
    fn html_figures(&self, o: &mut String) {
        if self.figures.0.is_empty() {
            return;
        }
        *o += "<h2 id=figures>All figures</h2><p>The middle one of all times that it was measured, and below it where the middle half of them are.</p><table><tr><th>What<th>Of what<th class=n>Breener<th class=n>Safari<th class=n>Chrome<th class=n>Breener, last run<th class=n>Times</tr>";
        for (name, v) in &self.figures.0 {
            let mut parts = name.split('|');
            let (what, of, more) = (parts.next().unwrap_or(""), parts.next().unwrap_or(""), parts.next().unwrap_or(""));
            let _ = write!(o, "<tr><td>{}, {}<td>{}", esc(what), esc(of), esc(more));
            for all in v {
                if all.is_empty() {
                    *o += "<td class=n>–";
                } else {
                    let [m, low, high] = spread(all);
                    let _ = write!(o, "<td class=n>{}<div class=\"soft small\">{}–{}</div>", num(m), num(low), num(high));
                }
            }
            let old = self.last.as_ref().and_then(|l| l.get("figures")?.get(name)?.get(0usize)?.get(0usize)?.as_f64());
            let _ = write!(o, "<td class=n>{}<td class=n>{}</tr>", old.map_or("–".into(), num), v[0].len().max(v[1].len()));
        }
        *o += "</table>";
    }
}
