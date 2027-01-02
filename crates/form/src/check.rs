//! What is wrong with what a field says (HTML, sections 4.10.5.3 and 4.10.21), and how a person is told.

use crate::number::{loose, number, steps, text, whole};
use crate::{chosen, has, is_disabled, is_multiple, names, option_value, options, raw, value, Index, Kind};
use breener_dom::{a, Document, Element, NodeId};

/// The names are those of a script's `ValidityState`.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub enum Wrong {
    Missing,
    Type,
    Pattern,
    TooLong,
    TooShort,
    Under,
    Over,
    Step,
    BadInput,
}
impl Wrong {
    pub fn name(self) -> &'static str {
        match self {
            Self::Missing => "valueMissing",
            Self::Type => "typeMismatch",
            Self::Pattern => "patternMismatch",
            Self::TooLong => "tooLong",
            Self::TooShort => "tooShort",
            Self::Under => "rangeUnderflow",
            Self::Over => "rangeOverflow",
            Self::Step => "stepMismatch",
            Self::BadInput => "badInput",
        }
    }
}

/// The values that a field takes, on the scale of its kind.
#[derive(Clone, Copy, Debug)]
pub struct Range {
    pub kind: Kind,
    pub min: Option<f64>,
    pub max: Option<f64>,
    /// None for any value between them.
    pub step: Option<f64>,
    /// Where the steps are counted from.
    pub base: f64,
}
pub fn range(e: &Element, kind: Kind) -> Range {
    let read = |name| e.attr(name).and_then(|t| number(kind, t.trim_matches(breener_dom::is_space)));
    let (mut min, mut max) = (read(names::min()), read(names::max()));
    let (usual, scale) = steps(kind);
    let step = match e.attr(names::step()) {
        Some(t) if t.trim().eq_ignore_ascii_case("any") => None,
        Some(t) => {
            let own = loose(t).filter(|n| *n > 0.0).unwrap_or(usual);
            // Days, weeks, and months have no halves.
            Some(if matches!(kind, Kind::Date | Kind::Week | Kind::Month) { own.round().max(1.0) * scale } else { own * scale })
        }
        None => Some(usual * scale),
    };
    let first = || e.attr(a::VALUE).and_then(|t| number(kind, t));
    // A week of 1970 began in 1969.
    let base = min.or_else(first).unwrap_or(if kind == Kind::Week { -259_200_000.0 } else { 0.0 });
    if kind == Kind::Range {
        min = min.or(Some(0.0));
        max = max.or(Some(100.0));
    }
    Range { kind, min, max, step, base }
}
impl Range {
    /// Whether time runs over midnight between its ends.
    fn turns(&self) -> bool {
        self.kind == Kind::Time && matches!((self.min, self.max), (Some(a), Some(b)) if b < a)
    }
    /// Whether a time has to say its seconds.
    pub fn has_seconds(&self) -> bool {
        self.step.is_some_and(|s| s % 60_000.0 != 0.0)
    }
    pub fn is_under(&self, n: f64) -> bool {
        if self.turns() { self.min.is_some_and(|m| n < m) && self.max.is_some_and(|m| n > m) } else { self.min.is_some_and(|m| n < m) }
    }
    pub fn is_over(&self, n: f64) -> bool {
        if self.turns() { self.is_under(n) } else { self.max.is_some_and(|m| n > m) }
    }
    pub fn is_off_step(&self, n: f64) -> bool {
        let Some(step) = self.step else { return false };
        let off = (n - self.base) / step;
        // Numbers of ten digits are not exact in those of two, and nobody is told so for the last of them.
        (off - off.round()).abs() > (off.abs() * f64::EPSILON * 4.0).clamp(1e-9, 1e-3)
    }
    /// The nearest value that is on a step and between the ends. None if there is none.
    pub fn nearest(&self, n: f64) -> Option<f64> {
        let Some(step) = self.step else { return Some(n) };
        let mut k = ((n - self.base) / step + 0.5).floor();
        if self.max.is_some_and(|m| self.base + k * step > m + step * 1e-9) {
            k = ((self.max? - self.base) / step + 1e-9).floor();
        }
        if self.min.is_some_and(|m| self.base + k * step < m - step * 1e-9) {
            k = ((self.min? - self.base) / step - 1e-9).ceil();
        }
        let out = tidy(self.base + k * step, step);
        (!self.is_over(out) || self.turns()).then_some(out)
    }
    /// The value so many steps further, which is on a step again and not beyond an end.
    pub fn stepped(&self, now: Option<f64>, by: f64) -> Option<f64> {
        let step = self.step.unwrap_or(steps(self.kind).0 * steps(self.kind).1);
        let now = now.unwrap_or_else(|| if self.min.is_some_and(|m| m > 0.0) { self.min.unwrap_or(0.0) - step * by.signum() } else { 0.0 });
        let at = (now - self.base) / step;
        let off = (at - at.round()).abs() > 1e-7;
        // From between two steps the first one goes to the nearest in that direction.
        let k = if off { if by > 0.0 { at.ceil() + by - 1.0 } else { at.floor() + by + 1.0 } } else { at.round() + by };
        let mut n = tidy(self.base + k * step, step);
        if self.kind == Kind::Time {
            return Some(n.rem_euclid(crate::number::DAY as f64));
        }
        if let Some(m) = self.max.filter(|m| n > *m) {
            n = self.nearest(m).filter(|_| by > 0.0)?;
        }
        if let Some(m) = self.min.filter(|m| n < *m) {
            n = self.nearest(m).filter(|_| by < 0.0 || n < m)?;
        }
        Some(n)
    }
}
/// Take off what adding tenths leaves behind.
fn tidy(n: f64, step: f64) -> f64 {
    let places = crate::number::shown(step).split_once('.').map_or(0, |p| p.1.len());
    if places == 0 || places > 12 { n } else { format!("{n:.*}", places + 2).parse::<f64>().map_or(n, |t| if (t - n).abs() <= step * 1e-6 { t } else { n }) }
}

/// The address of a letter as the standard asks for it, which is less than the mail has.
pub fn email(t: &str) -> bool {
    let Some((who, host)) = t.split_once('@') else { return false };
    let label = |l: &str| !l.is_empty() && l.len() <= 63 && l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') && !l.starts_with('-') && !l.ends_with('-');
    !who.is_empty() && who.bytes().all(|b| b.is_ascii_alphanumeric() || b".!#$%&'*+/=?^_`{|}~-".contains(&b)) && host.split('.').all(label)
}

/// Whether nobody asks if it is right.
pub fn is_barred(doc: &Document, n: NodeId) -> bool {
    let Some(e) = doc.el(n) else { return true };
    let Some(kind) = Kind::of(e) else { return true };
    matches!(kind, Kind::Hidden | Kind::Reset | Kind::Button | Kind::Output | Kind::Fieldset | Kind::Object)
        || (kind.is_typed() || kind.is_dated()) && has(e, names::readonly())
        || is_disabled(doc, n)
        || doc.ancestors(n).any(|p| doc.is(p, a::DATALIST))
}

/// All that is wrong with a field, if anybody asks.
pub fn wrong(doc: &Document, index: &Index, n: NodeId) -> Vec<Wrong> {
    let mut out = Vec::new();
    let Some((e, kind)) = doc.el(n).and_then(|e| Some((e, Kind::of(e)?))) else { return out };
    if is_barred(doc, n) || kind.is_button() {
        return out;
    }
    let required = has(e, names::required());
    let missing = |out: &mut Vec<Wrong>, is: bool| if is { out.push(Wrong::Missing) };
    match kind {
        Kind::Checkbox => missing(&mut out, required && !e.is_checked()),
        Kind::Radio => {
            let all = index.group(doc, &n);
            let asked = all.iter().any(|o| doc.el(*o).is_some_and(|e| has(e, names::required())));
            // One without a name is in no group, and nobody can answer for it.
            let named = e.attr(a::NAME).is_some_and(|n| !n.is_empty());
            missing(&mut out, named && asked && !all.iter().any(|o| doc.el(*o).is_some_and(Element::is_checked)));
        }
        Kind::File => missing(&mut out, required && e.state.as_ref().is_none_or(|s| s.files.is_empty())),
        Kind::Select => {
            // The first option of a list that has to have an answer can say that there is none yet.
            let hint = options(doc, n).first().copied().filter(|o| {
                crate::rows(doc, n) == 1 && !is_multiple(doc, n) && doc.parent(*o) == Some(n) && option_value(doc, *o).is_empty()
            });
            missing(&mut out, required && chosen(doc, n).iter().all(|o| Some(*o) == hint));
        }
        _ => {
            let v = value(doc, n);
            if v.is_empty() {
                let half = !matches!(kind, Kind::Area) && !raw(doc, n).is_empty() && (kind == Kind::Number || kind.is_dated() && crate::parts::is_begun(&raw(doc, n)));
                if half {
                    out.push(Wrong::BadInput);
                }
                let can = !matches!(kind, Kind::Range | Kind::Color);
                missing(&mut out, required && can);
                return out;
            }
            words(e, kind, &v, &mut out);
            if let Some(own) = number(kind, &v) {
                let r = range(e, kind);
                if r.is_under(own) {
                    out.push(Wrong::Under);
                }
                if r.is_over(own) {
                    out.push(Wrong::Over);
                }
                if r.is_off_step(own) {
                    out.push(Wrong::Step);
                }
            }
        }
    }
    out
}
/// What can be wrong with letters.
fn words(e: &Element, kind: Kind, v: &str, out: &mut Vec<Wrong>) {
    let several = kind == Kind::Email && has(e, names::multiple());
    let good = match kind {
        Kind::Email if several => v.split(',').all(email),
        Kind::Email => email(v),
        Kind::Url => breener_url::Url::parse(v).is_some_and(|u| !u.scheme.is_empty()),
        _ => true,
    };
    if !good {
        out.push(Wrong::Type);
    }
    if !matches!(kind, Kind::Text | Kind::Search | Kind::Tel | Kind::Url | Kind::Email | Kind::Password | Kind::Area) {
        return;
    }
    if kind != Kind::Area {
        if let Some(p) = e.attr(names::pattern()) {
            let bad = if several { v.split(',').any(|v| !crate::fits(p, v)) } else { !crate::fits(p, v) };
            if bad {
                out.push(Wrong::Pattern);
            }
        }
    }
    // What the page itself wrote may be of any length, and what its scripts wrote.
    if e.state.as_ref().is_none_or(|s| s.value.is_none() || !s.written) {
        return;
    }
    let count = v.encode_utf16().count() as i64;
    let limit = |name| e.attr(name).and_then(whole).filter(|n| *n >= 0);
    if limit(names::maxlength()).is_some_and(|m| count > m) {
        out.push(Wrong::TooLong);
    }
    if limit(names::minlength()).is_some_and(|m| count < m) {
        out.push(Wrong::TooShort);
    }
}

/// What a person is told about a field.
pub fn message(doc: &Document, n: NodeId, what: Wrong) -> String {
    let Some((e, kind)) = doc.el(n).and_then(|e| Some((e, Kind::of(e)?))) else { return String::new() };
    let r = range(e, kind);
    let show = |v: Option<f64>| v.and_then(|v| crate::parts::spoken(kind, &text(kind, v)?)).unwrap_or_default();
    let count = crate::value(doc, n).encode_utf16().count();
    let limit = |name| e.attr(name).and_then(whole).unwrap_or(0);
    match (what, kind) {
        (Wrong::Missing, Kind::Checkbox) => "Check this box to go on.".into(),
        (Wrong::Missing, Kind::Radio) => "Choose one of these.".into(),
        (Wrong::Missing, Kind::Select) => "Choose something from the list.".into(),
        (Wrong::Missing, Kind::File) => "Choose a file.".into(),
        (Wrong::Missing, _) => "Fill in this field.".into(),
        (Wrong::BadInput, Kind::Number) => "Enter a number.".into(),
        (Wrong::BadInput, _) => "This is not complete yet, or there is no such day.".into(),
        (Wrong::Type, Kind::Email) => {
            let v = crate::value(doc, n);
            let bad = v.split(',').find(|t| !email(t)).unwrap_or("").chars().take(60).collect::<String>();
            if bad.contains('@') { format!("\u{201c}{bad}\u{201d} is not an email address.") } else { format!("An email address has an @, which \u{201c}{bad}\u{201d} does not have.") }
        }
        (Wrong::Type, _) => "Enter a whole address, such as https://example.com".into(),
        (Wrong::Pattern, _) => {
            let hint: String = e.attr(a::TITLE).unwrap_or("").chars().take(200).collect();
            if hint.is_empty() { "This does not have the form that the page asks for.".into() } else { format!("This does not have the form that the page asks for: {hint}") }
        }
        (Wrong::TooLong, _) => format!("This has {count} characters, and at most {} are allowed.", limit(names::maxlength())),
        (Wrong::TooShort, _) => format!("This has {count} {}, and at least {} are needed.", if count == 1 { "character" } else { "characters" }, limit(names::minlength())),
        (Wrong::Under, _) if kind.is_dated() => format!("It has to be {} or later.", show(r.min)),
        (Wrong::Over, _) if kind.is_dated() => format!("It has to be {} or earlier.", show(r.max)),
        (Wrong::Under, _) => format!("It has to be {} or more.", show(r.min)),
        (Wrong::Over, _) => format!("It has to be {} or less.", show(r.max)),
        (Wrong::Step, _) => {
            let (Some(own), Some(step)) = (number(kind, &crate::value(doc, n)), r.step) else { return String::new() };
            let low = tidy(r.base + ((own - r.base) / step).floor() * step, step);
            let high = tidy(low + step, step);
            match (r.is_under(low), r.is_over(high)) {
                (false, true) => format!("The nearest value that is allowed is {}.", show(Some(low))),
                (true, false) => format!("The nearest value that is allowed is {}.", show(Some(high))),
                _ => format!("The nearest values that are allowed are {} and {}.", show(Some(low)), show(Some(high))),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::*;

    fn all(text: &str, typed: Option<&str>) -> Vec<&'static str> {
        let mut doc = page(text);
        let n = by_id(&doc, "x");
        if let Some(t) = typed {
            crate::write(&mut doc, n, t);
        }
        let out = wrong(&doc, &Index::new(&doc), n);
        for w in &out {
            assert!(message(&doc, n, *w).ends_with(['.', 'm', ')', 'z']), "{text} {w:?}: {}", message(&doc, n, *w));
        }
        out.into_iter().map(Wrong::name).collect()
    }

    #[test]
    fn what_can_be_wrong() {
        let cases: &[(&str, Option<&str>, &[&str])] = &[
            ("<input id=x required>", None, &["valueMissing"]),
            ("<input id=x required value=' '>", None, &[]),
            ("<input id=x required readonly>", None, &[]),
            ("<input id=x required disabled>", None, &[]),
            ("<input id=x type=checkbox required>", None, &["valueMissing"]),
            ("<input id=x type=checkbox required checked>", None, &[]),
            ("<input type=radio name=r required><input id=x type=radio name=r>", None, &["valueMissing"]),
            ("<input type=radio name=r required checked><input id=x type=radio name=r>", None, &[]),
            ("<select id=x required><option value=''>-<option>a</select>", None, &["valueMissing"]),
            ("<select id=x required><option>-<option>a</select>", None, &[]),
            ("<select id=x required><optgroup><option value=''>-</optgroup></select>", None, &[]),
            ("<select id=x required multiple><option>a</select>", None, &["valueMissing"]),
            ("<input id=x type=file required>", None, &["valueMissing"]),
            ("<textarea id=x required></textarea>", None, &["valueMissing"]),
            ("<input id=x type=email>", Some("a@b"), &[]),
            ("<input id=x type=email>", Some("a@b..c"), &["typeMismatch"]),
            ("<input id=x type=email>", Some("a b@c"), &["typeMismatch"]),
            ("<input id=x type=email multiple>", Some("a@b, c"), &["typeMismatch"]),
            ("<input id=x type=url>", Some("example.com"), &["typeMismatch"]),
            ("<input id=x type=url>", Some("mailto:a@b"), &[]),
            ("<input id=x pattern='[0-9]{3}'>", Some("12"), &["patternMismatch"]),
            ("<input id=x pattern='[0-9]{3}'>", Some("123"), &[]),
            ("<input id=x pattern='a|b'>", Some("ab"), &["patternMismatch"]),
            ("<input id=x pattern='('>", Some("ab"), &[]),
            ("<input id=x pattern='[0-9]{3}' value=12>", None, &["patternMismatch"]),
            ("<input id=x maxlength=2 value=abc>", None, &[]),
            ("<input id=x maxlength=2>", Some("abc"), &["tooLong"]),
            ("<input id=x minlength=2>", Some("a"), &["tooShort"]),
            ("<input id=x minlength=2>", Some("\u{1f600}"), &[]),
            ("<input id=x minlength=2>", Some(""), &[]),
            ("<input id=x type=number min=1 max=5>", Some("0"), &["rangeUnderflow"]),
            ("<input id=x type=number min=1 max=5>", Some("6"), &["rangeOverflow"]),
            ("<input id=x type=number>", Some("1.5"), &["stepMismatch"]),
            ("<input id=x type=number step=0.1>", Some("0.3"), &[]),
            ("<input id=x type=number step=0.1>", Some("1000000.7"), &[]),
            ("<input id=x type=number step=any>", Some("1.55"), &[]),
            ("<input id=x type=number min=1 step=3>", Some("5"), &["stepMismatch"]),
            ("<input id=x type=number>", Some("1e"), &["badInput"]),
            ("<input id=x type=number required>", Some("-"), &["badInput", "valueMissing"]),
            ("<input id=x type=date min=2024-01-10>", Some("2024-01-09"), &["rangeUnderflow"]),
            ("<input id=x type=date step=2 min=2024-01-01>", Some("2024-01-02"), &["stepMismatch"]),
            ("<input id=x type=date>", Some("2024-02-__"), &["badInput"]),
            ("<input id=x type=date>", Some("____-__-__"), &[]),
            ("<input id=x type=week>", Some("2024-W05"), &[]),
            ("<input id=x type=month max=2024-01>", Some("2024-02"), &["rangeOverflow"]),
            ("<input id=x type=time>", Some("10:00:30"), &["stepMismatch"]),
            ("<input id=x type=time min=22:00 max=06:00>", Some("23:00"), &[]),
            ("<input id=x type=time min=22:00 max=06:00>", Some("12:00"), &["rangeUnderflow", "rangeOverflow"]),
            ("<datalist><input id=x required></datalist>", None, &[]),
            ("<input id=x type=hidden required>", None, &[]),
        ];
        for (text, typed, want) in cases {
            assert_eq!(all(text, *typed), *want, "{text} {typed:?}");
        }
    }

    #[test]
    fn steps_go_to_what_is_allowed() {
        let cases = [
            ("<input id=x type=number>", "", 1.0, "1"),
            ("<input id=x type=number>", "1.5", 1.0, "2"),
            ("<input id=x type=number>", "1.5", -1.0, "1"),
            ("<input id=x type=number step=0.1>", "0.2", 1.0, "0.3"),
            ("<input id=x type=number max=5>", "5", 1.0, "5"),
            ("<input id=x type=number min=3>", "", 1.0, "3"),
            ("<input id=x type=number min=0 max=10 step=4>", "8", 1.0, "8"),
            ("<input id=x type=range>", "99", 10.0, "100"),
            ("<input id=x type=date>", "2024-02-28", 1.0, "2024-02-29"),
            ("<input id=x type=time>", "23:59", 1.0, "00:00"),
            ("<input id=x type=month>", "2024-12", 1.0, "2025-01"),
            ("<input id=x type=week>", "2020-W53", 1.0, "2021-W01"),
        ];
        for (text, from, by, want) in cases {
            let mut doc = page(text);
            let n = by_id(&doc, "x");
            crate::set_value(&mut doc, n, from);
            crate::step(&mut doc, n, by);
            assert_eq!(value(&doc, n), want, "{text} {from}");
        }
    }
}
