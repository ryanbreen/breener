//! The fonts that a page can have from the system: which file has which family, and how the bytes of one plain font come
//! out of it. A file can hold several fonts, and one font can hold all of its weights and sizes.

use crate::kerning::tables_at;
use crate::vary::{letters, vary, Want};

/// One font of a family: its file, which one it is in there, how bold it is, and whether it leans.
pub type Member = (&'static str, u32, u16, bool);

#[cfg(target_os = "macos")]
mod own {
    use super::{Like, Member};
    use breener_css::style::Script;
    pub const FOLDERS: &[&str] = &["/System/Library/Fonts/", "/System/Library/Fonts/Supplemental/"];
    #[rustfmt::skip]
    pub const FAMILIES: &[(&str, &[Member])] = &[
        ("helvetica", &[("Helvetica.ttc", 4, 300, false), ("Helvetica.ttc", 0, 400, false), ("Helvetica.ttc", 1, 700, false), ("Helvetica.ttc", 5, 300, true), ("Helvetica.ttc", 2, 400, true), ("Helvetica.ttc", 3, 700, true)]),
        ("helvetica neue", &[("HelveticaNeue.ttc", 5, 100, false), ("HelveticaNeue.ttc", 12, 200, false), ("HelveticaNeue.ttc", 7, 300, false), ("HelveticaNeue.ttc", 0, 400, false), ("HelveticaNeue.ttc", 10, 500, false), ("HelveticaNeue.ttc", 1, 700, false), ("HelveticaNeue.ttc", 6, 100, true), ("HelveticaNeue.ttc", 13, 200, true), ("HelveticaNeue.ttc", 8, 300, true), ("HelveticaNeue.ttc", 2, 400, true), ("HelveticaNeue.ttc", 11, 500, true), ("HelveticaNeue.ttc", 3, 700, true)]),
        ("times", &[("Times.ttc", 0, 400, false), ("Times.ttc", 1, 700, false), ("Times.ttc", 2, 400, true), ("Times.ttc", 3, 700, true)]),
        ("times new roman", &[("Times New Roman.ttf", 0, 400, false), ("Times New Roman Bold.ttf", 0, 700, false), ("Times New Roman Italic.ttf", 0, 400, true), ("Times New Roman Bold Italic.ttf", 0, 700, true)]),
        ("courier", &[("Courier.ttc", 0, 400, false), ("Courier.ttc", 1, 700, false), ("Courier.ttc", 2, 400, true), ("Courier.ttc", 3, 700, true)]),
        ("courier new", &[("Courier New.ttf", 0, 400, false), ("Courier New Bold.ttf", 0, 700, false), ("Courier New Italic.ttf", 0, 400, true), ("Courier New Bold Italic.ttf", 0, 700, true)]),
        ("menlo", &[("Menlo.ttc", 0, 400, false), ("Menlo.ttc", 1, 700, false), ("Menlo.ttc", 2, 400, true), ("Menlo.ttc", 3, 700, true)]),
        ("monaco", &[("Monaco.ttf", 0, 400, false)]),
        ("arial", &[("Arial.ttf", 0, 400, false), ("Arial Bold.ttf", 0, 700, false), ("Arial Italic.ttf", 0, 400, true), ("Arial Bold Italic.ttf", 0, 700, true)]),
        ("arial narrow", &[("Arial Narrow.ttf", 0, 400, false), ("Arial Narrow Bold.ttf", 0, 700, false), ("Arial Narrow Italic.ttf", 0, 400, true), ("Arial Narrow Bold Italic.ttf", 0, 700, true)]),
        ("arial black", &[("Arial Black.ttf", 0, 400, false)]),
        ("arial unicode ms", &[("Arial Unicode.ttf", 0, 400, false)]),
        ("arial hebrew", &[("ArialHB.ttc", 2, 300, false), ("ArialHB.ttc", 0, 400, false), ("ArialHB.ttc", 1, 700, false)]),
        ("arial rounded mt bold", &[("Arial Rounded Bold.ttf", 0, 400, false)]),
        ("georgia", &[("Georgia.ttf", 0, 400, false), ("Georgia Bold.ttf", 0, 700, false), ("Georgia Italic.ttf", 0, 400, true), ("Georgia Bold Italic.ttf", 0, 700, true)]),
        ("verdana", &[("Verdana.ttf", 0, 400, false), ("Verdana Bold.ttf", 0, 700, false), ("Verdana Italic.ttf", 0, 400, true), ("Verdana Bold Italic.ttf", 0, 700, true)]),
        ("trebuchet ms", &[("Trebuchet MS.ttf", 0, 400, false), ("Trebuchet MS Bold.ttf", 0, 700, false), ("Trebuchet MS Italic.ttf", 0, 400, true), ("Trebuchet MS Bold Italic.ttf", 0, 700, true)]),
        ("tahoma", &[("Tahoma.ttf", 0, 400, false), ("Tahoma Bold.ttf", 0, 700, false)]),
        ("palatino", &[("Palatino.ttc", 0, 400, false), ("Palatino.ttc", 2, 700, false), ("Palatino.ttc", 1, 400, true), ("Palatino.ttc", 3, 700, true)]),
        ("optima", &[("Optima.ttc", 0, 400, false), ("Optima.ttc", 1, 700, false), ("Optima.ttc", 4, 900, false), ("Optima.ttc", 2, 400, true), ("Optima.ttc", 3, 700, true)]),
        ("gill sans", &[("GillSans.ttc", 7, 300, false), ("GillSans.ttc", 0, 400, false), ("GillSans.ttc", 4, 600, false), ("GillSans.ttc", 1, 700, false), ("GillSans.ttc", 6, 1000, false), ("GillSans.ttc", 8, 300, true), ("GillSans.ttc", 2, 400, true), ("GillSans.ttc", 5, 600, true), ("GillSans.ttc", 3, 700, true)]),
        ("avenir", &[("Avenir.ttc", 6, 300, false), ("Avenir.ttc", 11, 400, false), ("Avenir.ttc", 8, 500, false), ("Avenir.ttc", 2, 800, false), ("Avenir.ttc", 4, 900, false), ("Avenir.ttc", 7, 300, true), ("Avenir.ttc", 10, 400, true), ("Avenir.ttc", 9, 500, true), ("Avenir.ttc", 3, 800, true), ("Avenir.ttc", 5, 900, true)]),
        ("avenir next", &[("Avenir Next.ttc", 10, 275, false), ("Avenir Next.ttc", 7, 400, false), ("Avenir Next.ttc", 5, 500, false), ("Avenir Next.ttc", 2, 600, false), ("Avenir Next.ttc", 0, 700, false), ("Avenir Next.ttc", 8, 900, false), ("Avenir Next.ttc", 11, 275, true), ("Avenir Next.ttc", 4, 400, true), ("Avenir Next.ttc", 6, 500, true), ("Avenir Next.ttc", 3, 600, true), ("Avenir Next.ttc", 1, 700, true), ("Avenir Next.ttc", 9, 900, true)]),
        ("avenir next condensed", &[("Avenir Next Condensed.ttc", 10, 275, false), ("Avenir Next Condensed.ttc", 7, 400, false), ("Avenir Next Condensed.ttc", 5, 500, false), ("Avenir Next Condensed.ttc", 2, 600, false), ("Avenir Next Condensed.ttc", 0, 700, false), ("Avenir Next Condensed.ttc", 8, 900, false), ("Avenir Next Condensed.ttc", 11, 275, true), ("Avenir Next Condensed.ttc", 4, 400, true), ("Avenir Next Condensed.ttc", 6, 500, true), ("Avenir Next Condensed.ttc", 3, 600, true), ("Avenir Next Condensed.ttc", 1, 700, true), ("Avenir Next Condensed.ttc", 9, 900, true)]),
        ("futura", &[("Futura.ttc", 0, 500, false), ("Futura.ttc", 2, 700, false), ("Futura.ttc", 1, 500, true)]),
        ("baskerville", &[("Baskerville.ttc", 0, 400, false), ("Baskerville.ttc", 4, 600, false), ("Baskerville.ttc", 1, 700, false), ("Baskerville.ttc", 2, 400, true), ("Baskerville.ttc", 5, 600, true), ("Baskerville.ttc", 3, 700, true)]),
        ("didot", &[("Didot.ttc", 0, 400, false), ("Didot.ttc", 2, 700, false), ("Didot.ttc", 1, 400, true)]),
        ("hoefler text", &[("Hoefler Text.ttc", 0, 400, false), ("Hoefler Text.ttc", 1, 700, false), ("Hoefler Text.ttc", 2, 400, true), ("Hoefler Text.ttc", 3, 700, true)]),
        ("charter", &[("Charter.ttc", 0, 400, false), ("Charter.ttc", 3, 700, false), ("Charter.ttc", 5, 900, false), ("Charter.ttc", 1, 400, true), ("Charter.ttc", 2, 700, true), ("Charter.ttc", 4, 900, true)]),
        ("iowan old style", &[("Iowan Old Style.ttc", 0, 400, false), ("Iowan Old Style.ttc", 1, 700, false), ("Iowan Old Style.ttc", 4, 900, false), ("Iowan Old Style.ttc", 2, 400, true), ("Iowan Old Style.ttc", 3, 700, true), ("Iowan Old Style.ttc", 5, 900, true)]),
        ("seravek", &[("Seravek.ttc", 7, 250, false), ("Seravek.ttc", 5, 300, false), ("Seravek.ttc", 0, 400, false), ("Seravek.ttc", 3, 500, false), ("Seravek.ttc", 9, 700, false), ("Seravek.ttc", 6, 250, true), ("Seravek.ttc", 4, 300, true), ("Seravek.ttc", 1, 400, true), ("Seravek.ttc", 2, 500, true), ("Seravek.ttc", 8, 700, true)]),
        ("rockwell", &[("Rockwell.ttc", 0, 400, false), ("Rockwell.ttc", 2, 700, false), ("Rockwell.ttc", 1, 400, true), ("Rockwell.ttc", 3, 700, true)]),
        ("american typewriter", &[("AmericanTypewriter.ttc", 1, 300, false), ("AmericanTypewriter.ttc", 0, 400, false), ("AmericanTypewriter.ttc", 3, 600, false), ("AmericanTypewriter.ttc", 2, 700, false)]),
        ("copperplate", &[("Copperplate.ttc", 1, 300, false), ("Copperplate.ttc", 0, 400, false), ("Copperplate.ttc", 2, 700, false)]),
        ("papyrus", &[("Papyrus.ttc", 1, 400, false)]),
        ("apple chancery", &[("Apple Chancery.ttf", 0, 400, false)]),
        ("comic sans ms", &[("Comic Sans MS.ttf", 0, 400, false), ("Comic Sans MS Bold.ttf", 0, 700, false)]),
        ("andale mono", &[("Andale Mono.ttf", 0, 400, false)]),
        ("geneva", &[("Geneva.ttf", 0, 400, false)]),
        ("lucida grande", &[("LucidaGrande.ttc", 0, 400, false), ("LucidaGrande.ttc", 1, 700, false)]),
        ("cochin", &[("Cochin.ttc", 0, 400, false), ("Cochin.ttc", 1, 700, false), ("Cochin.ttc", 2, 400, true), ("Cochin.ttc", 3, 700, true)]),
        ("marker felt", &[("MarkerFelt.ttc", 0, 400, false), ("MarkerFelt.ttc", 1, 700, false)]),
        ("noteworthy", &[("Noteworthy.ttc", 0, 300, false), ("Noteworthy.ttc", 1, 700, false)]),
        ("bradley hand", &[("Bradley Hand Bold.ttf", 0, 700, false)]),
        ("brush script mt", &[("Brush Script.ttf", 0, 400, true)]),
        ("chalkboard", &[("Chalkboard.ttc", 0, 400, false), ("Chalkboard.ttc", 1, 700, false)]),
        ("chalkboard se", &[("ChalkboardSE.ttc", 1, 400, false), ("ChalkboardSE.ttc", 2, 700, false)]),
        ("chalkduster", &[("Chalkduster.ttf", 0, 400, false)]),
        ("snell roundhand", &[("SnellRoundhand.ttc", 0, 400, false), ("SnellRoundhand.ttc", 1, 700, false), ("SnellRoundhand.ttc", 2, 900, false)]),
        ("zapfino", &[("Zapfino.ttf", 0, 400, false)]),
        ("pt sans", &[("PTSans.ttc", 0, 400, false), ("PTSans.ttc", 7, 700, false), ("PTSans.ttc", 1, 400, true), ("PTSans.ttc", 6, 700, true)]),
        ("pt serif", &[("PTSerif.ttc", 0, 400, false), ("PTSerif.ttc", 3, 700, false), ("PTSerif.ttc", 1, 400, true), ("PTSerif.ttc", 2, 700, true)]),
        ("pt mono", &[("PTMono.ttc", 1, 400, false), ("PTMono.ttc", 0, 700, false)]),
        ("symbol", &[("Symbol.ttf", 0, 400, false)]),
        ("apple symbols", &[("Apple Symbols.ttf", 0, 400, false)]),
        ("stix two math", &[("STIXTwoMath.otf", 0, 400, false)]),
        ("zapf dingbats", &[("ZapfDingbats.ttf", 0, 400, false)]),
        ("webdings", &[("Webdings.ttf", 0, 400, false)]),
        ("wingdings", &[("Wingdings.ttf", 0, 400, false)]),
        ("wingdings 2", &[("Wingdings 2.ttf", 0, 400, false)]),
        ("wingdings 3", &[("Wingdings 3.ttf", 0, 400, false)]),
        ("big caslon", &[("BigCaslon.ttf", 0, 500, false)]),
        ("bodoni 72", &[("Bodoni 72.ttc", 0, 400, false), ("Bodoni 72.ttc", 2, 700, false), ("Bodoni 72.ttc", 1, 400, true)]),
        ("galvji", &[("Galvji.ttc", 0, 400, false), ("Galvji.ttc", 1, 700, false), ("Galvji.ttc", 2, 400, true), ("Galvji.ttc", 3, 700, true)]),
        ("athelas", &[("Athelas.ttc", 0, 400, false), ("Athelas.ttc", 3, 700, false), ("Athelas.ttc", 1, 400, true), ("Athelas.ttc", 2, 700, true)]),
        ("marion", &[("Marion.ttc", 0, 400, false), ("Marion.ttc", 2, 700, false), ("Marion.ttc", 1, 400, true)]),
        ("microsoft sans serif", &[("Microsoft Sans Serif.ttf", 0, 400, false)]),
        ("din alternate", &[("DIN Alternate Bold.ttf", 0, 700, false)]),
        ("din condensed", &[("DIN Condensed Bold.ttf", 0, 700, false)]),
        ("luminari", &[("Luminari.ttf", 0, 400, false)]),
        ("trattatello", &[("Trattatello.ttf", 0, 400, false)]),
        ("phosphate", &[("Phosphate.ttc", 0, 400, false)]),
        ("signpainter", &[("SignPainter.ttc", 0, 400, false)]),
        ("herculanum", &[("Herculanum.ttf", 0, 400, false)]),
        ("savoye let", &[("Savoye LET.ttc", 0, 400, false)]),
        ("applegothic", &[("AppleGothic.ttf", 0, 400, false)]),
        ("applemyungjo", &[("AppleMyungjo.ttf", 0, 400, false)]),
        ("geeza pro", &[("GeezaPro.ttc", 0, 400, false), ("GeezaPro.ttc", 1, 700, false)]),
        ("al nile", &[("Al Nile.ttc", 0, 400, false), ("Al Nile.ttc", 2, 700, false)]),
        ("damascus", &[("Damascus.ttc", 0, 400, false), ("Damascus.ttc", 2, 500, false), ("Damascus.ttc", 8, 600, false), ("Damascus.ttc", 6, 700, false)]),
        ("baghdad", &[("Baghdad.ttc", 0, 400, false)]),
        ("new peninim mt", &[("NewPeninimMT.ttc", 0, 400, false), ("NewPeninimMT.ttc", 3, 700, false)]),
        ("raanana", &[("Raanana.ttc", 0, 400, false), ("Raanana.ttc", 1, 700, false)]),
        ("heiti sc", &[("STHeiti Light.ttc", 1, 300, false), ("STHeiti Medium.ttc", 1, 400, false)]),
        ("heiti tc", &[("STHeiti Light.ttc", 0, 300, false), ("STHeiti Medium.ttc", 0, 400, false)]),
        ("thonburi", &[("Thonburi.ttc", 2, 300, false), ("Thonburi.ttc", 0, 400, false), ("Thonburi.ttc", 1, 700, false)]),
        ("kohinoor devanagari", &[("Kohinoor.ttc", 4, 300, false), ("Kohinoor.ttc", 0, 400, false), ("Kohinoor.ttc", 1, 500, false), ("Kohinoor.ttc", 2, 600, false), ("Kohinoor.ttc", 3, 700, false)]),
        ("kohinoor bangla", &[("KohinoorBangla.ttc", 4, 300, false), ("KohinoorBangla.ttc", 0, 400, false), ("KohinoorBangla.ttc", 2, 500, false), ("KohinoorBangla.ttc", 1, 600, false), ("KohinoorBangla.ttc", 3, 700, false)]),
        ("kohinoor gujarati", &[("KohinoorGujarati.ttc", 1, 300, false), ("KohinoorGujarati.ttc", 3, 400, false), ("KohinoorGujarati.ttc", 2, 500, false), ("KohinoorGujarati.ttc", 4, 600, false), ("KohinoorGujarati.ttc", 0, 700, false)]),
        ("kohinoor telugu", &[("KohinoorTelugu.ttc", 4, 300, false), ("KohinoorTelugu.ttc", 0, 400, false), ("KohinoorTelugu.ttc", 2, 500, false), ("KohinoorTelugu.ttc", 1, 600, false), ("KohinoorTelugu.ttc", 3, 700, false)]),
        ("mukta mahee", &[("MuktaMahee.ttc", 4, 200, false), ("MuktaMahee.ttc", 3, 300, false), ("MuktaMahee.ttc", 0, 400, false), ("MuktaMahee.ttc", 2, 500, false), ("MuktaMahee.ttc", 1, 600, false), ("MuktaMahee.ttc", 6, 700, false), ("MuktaMahee.ttc", 5, 800, false)]),
        ("devanagari mt", &[("DevanagariMT.ttc", 0, 400, false), ("DevanagariMT.ttc", 1, 700, false)]),
        ("tamil sangam mn", &[("Tamil Sangam MN.ttc", 0, 400, false), ("Tamil Sangam MN.ttc", 2, 700, false)]),
        ("kannada sangam mn", &[("Kannada Sangam MN.ttc", 0, 400, false), ("Kannada Sangam MN.ttc", 1, 700, false)]),
        ("malayalam sangam mn", &[("Malayalam Sangam MN.ttc", 0, 400, false), ("Malayalam Sangam MN.ttc", 1, 700, false)]),
        ("sinhala sangam mn", &[("Sinhala Sangam MN.ttc", 0, 400, false), ("Sinhala Sangam MN.ttc", 1, 700, false)]),
        ("oriya sangam mn", &[("Oriya Sangam MN.ttc", 0, 400, false), ("Oriya Sangam MN.ttc", 1, 700, false)]),
        ("myanmar sangam mn", &[("Myanmar Sangam MN.ttc", 0, 400, false), ("Myanmar Sangam MN.ttc", 1, 700, false)]),
        ("khmer sangam mn", &[("Khmer Sangam MN.ttf", 0, 400, false)]),
        ("lao sangam mn", &[("Lao Sangam MN.ttf", 0, 400, false)]),
        ("kailasa", &[("Kailasa.ttc", 0, 400, false), ("Kailasa.ttc", 1, 700, false)]),
        ("kokonor", &[("Kokonor.ttf", 0, 400, false)]),
        ("gurmukhi mt", &[("Gurmukhi.ttf", 0, 400, false)]),
        ("mshtakan", &[("Mshtakan.ttc", 0, 400, false), ("Mshtakan.ttc", 2, 700, false), ("Mshtakan.ttc", 1, 400, true), ("Mshtakan.ttc", 3, 700, true)]),
        ("plantagenet cherokee", &[("PlantagenetCherokee.ttf", 0, 400, false)]),
        ("euphemia ucas", &[("EuphemiaCAS.ttc", 0, 400, false), ("EuphemiaCAS.ttc", 1, 700, false), ("EuphemiaCAS.ttc", 2, 400, true)]),
        ("hiragino sans", &[("ヒラギノ角ゴシック W0.ttc", 0, 100, false), ("ヒラギノ角ゴシック W1.ttc", 0, 200, false), ("ヒラギノ角ゴシック W2.ttc", 0, 250, false), ("ヒラギノ角ゴシック W3.ttc", 0, 300, false), ("ヒラギノ角ゴシック W4.ttc", 0, 400, false), ("ヒラギノ角ゴシック W5.ttc", 0, 500, false), ("ヒラギノ角ゴシック W6.ttc", 0, 600, false), ("ヒラギノ角ゴシック W7.ttc", 0, 700, false), ("ヒラギノ角ゴシック W8.ttc", 0, 800, false), ("ヒラギノ角ゴシック W9.ttc", 0, 900, false)]),
        ("hiragino mincho pron", &[("ヒラギノ明朝 ProN.ttc", 0, 300, false), ("ヒラギノ明朝 ProN.ttc", 2, 600, false)]),
        ("hiragino maru gothic pron", &[("ヒラギノ丸ゴ ProN W4.ttc", 1, 400, false)]),
        ("hiragino sans gb", &[("Hiragino Sans GB.ttc", 0, 300, false), ("Hiragino Sans GB.ttc", 2, 600, false)]),
        ("songti sc", &[("Songti.ttc", 3, 300, false), ("Songti.ttc", 6, 400, false), ("Songti.ttc", 1, 700, false), ("Songti.ttc", 0, 900, false)]),
        ("apple sd gothic neo", &[("AppleSDGothicNeo.ttc", 10, 100, false), ("AppleSDGothicNeo.ttc", 12, 200, false), ("AppleSDGothicNeo.ttc", 8, 300, false), ("AppleSDGothicNeo.ttc", 0, 400, false), ("AppleSDGothicNeo.ttc", 2, 500, false), ("AppleSDGothicNeo.ttc", 4, 600, false), ("AppleSDGothicNeo.ttc", 6, 700, false), ("AppleSDGothicNeo.ttc", 14, 800, false), ("AppleSDGothicNeo.ttc", 16, 900, false)]),
        ("noto sans armenian", &[("NotoSansArmenian.ttc", 8, 100, false), ("NotoSansArmenian.ttc", 3, 200, false), ("NotoSansArmenian.ttc", 4, 300, false), ("NotoSansArmenian.ttc", 6, 400, false), ("NotoSansArmenian.ttc", 5, 500, false), ("NotoSansArmenian.ttc", 7, 600, false), ("NotoSansArmenian.ttc", 1, 700, false), ("NotoSansArmenian.ttc", 2, 800, false), ("NotoSansArmenian.ttc", 0, 900, false)]),
        ("noto sans syriac", &[("NotoSansSyriac-Regular.ttf", 0, 400, false)]),
        ("noto sans thaana", &[("NotoSansThaana-Regular.ttf", 0, 400, false)]),
        ("noto sans mongolian", &[("NotoSansMongolian-Regular.ttf", 0, 400, false)]),
        ("noto sans gothic", &[("NotoSansGothic-Regular.ttf", 0, 400, false)]),
        ("noto sans coptic", &[("NotoSansCoptic-Regular.ttf", 0, 400, false)]),
        ("noto sans egyptian hieroglyphs", &[("NotoSansEgyptianHieroglyphs-Regular.ttf", 0, 400, false)]),
        ("noto sans cuneiform", &[("NotoSansCuneiform-Regular.ttf", 0, 400, false)]),
        ("impact", &[("Impact.ttf", 0, 400, false)]),
        ("noto sans kannada", &[("NotoSansKannada.ttc", 3, 400, false), ("NotoSansKannada.ttc", 6, 700, false)]),
        ("noto sans oriya", &[("NotoSansOriya.ttc", 0, 400, false), ("NotoSansOriya.ttc", 1, 700, false)]),
        ("noto sans myanmar", &[("NotoSansMyanmar.ttc", 6, 400, false), ("NotoSansMyanmar.ttc", 1, 700, false)]),
        ("kannada mn", &[("Kannada MN.ttc", 0, 400, false), ("Kannada MN.ttc", 1, 700, false)]),
        ("khmer mn", &[("Khmer MN.ttc", 0, 400, false), ("Khmer MN.ttc", 1, 700, false)]),
        ("lao mn", &[("Lao MN.ttc", 0, 400, false), ("Lao MN.ttc", 1, 700, false)]),
        ("malayalam mn", &[("Malayalam MN.ttc", 0, 400, false), ("Malayalam MN.ttc", 1, 700, false)]),
        ("oriya mn", &[("Oriya MN.ttc", 0, 400, false), ("Oriya MN.ttc", 1, 700, false)]),
        ("sinhala mn", &[("Sinhala MN.ttc", 0, 400, false), ("Sinhala MN.ttc", 1, 700, false)]),
        (".han", &[("Hiragino Sans GB.ttc", 0, 400, false), ("Hiragino Sans GB.ttc", 2, 700, false)]),
        ("hiragino kaku gothic pron", &[("ヒラギノ角ゴシック W3.ttc", 2, 400, false), ("ヒラギノ角ゴシック W6.ttc", 2, 700, false)]),
        ("kefa", &[("KefaIII.ttf", 0, 400, false)]),
        ("noto sans samaritan", &[("NotoSansSamaritan-Regular.ttf", 0, 400, false)]),
        ("noto sans mandaic", &[("NotoSansMandaic-Regular.ttf", 0, 400, false)]), ("noto sans nko", &[("NotoSansNKo-Regular.ttf", 0, 400, false)]),
        ("noto sans tagalog", &[("NotoSansTagalog-Regular.ttf", 0, 400, false)]),
        ("noto sans hanunoo", &[("NotoSansHanunoo-Regular.ttf", 0, 400, false)]),
        ("noto sans buhid", &[("NotoSansBuhid-Regular.ttf", 0, 400, false)]),
        ("noto sans tagbanwa", &[("NotoSansTagbanwa-Regular.ttf", 0, 400, false)]),
        ("noto sans limbu", &[("NotoSansLimbu-Regular.ttf", 0, 400, false)]), ("noto sans tai le", &[("NotoSansTaiLe-Regular.ttf", 0, 400, false)]),
        ("noto sans new tai lue", &[("NotoSansNewTaiLue-Regular.ttf", 0, 400, false)]),
        ("noto sans buginese", &[("NotoSansBuginese-Regular.ttf", 0, 400, false)]),
        ("noto sans tai tham", &[("NotoSansTaiTham-Regular.ttf", 0, 400, false)]),
        ("noto serif balinese", &[("NotoSerifBalinese-Regular.ttf", 0, 400, false)]),
        ("noto sans sundanese", &[("NotoSansSundanese-Regular.ttf", 0, 400, false)]),
        ("noto sans batak", &[("NotoSansBatak-Regular.ttf", 0, 400, false)]), ("noto sans lepcha", &[("NotoSansLepcha-Regular.ttf", 0, 400, false)]),
        ("noto sans ol chiki", &[("NotoSansOlChiki-Regular.ttf", 0, 400, false)]),
        ("noto sans glagolitic", &[("NotoSansGlagolitic-Regular.ttf", 0, 400, false)]),
        ("noto sans tifinagh", &[("NotoSansTifinagh-Regular.otf", 0, 400, false)]), ("noto sans yi", &[("NotoSansYi-Regular.ttf", 0, 400, false)]),
        ("noto sans lisu", &[("NotoSansLisu-Regular.ttf", 0, 400, false)]), ("noto sans vai", &[("NotoSansVai-Regular.ttf", 0, 400, false)]),
        ("noto sans bamum", &[("NotoSansBamum-Regular.ttf", 0, 400, false)]),
        ("noto sans syloti nagri", &[("NotoSansSylotiNagri-Regular.ttf", 0, 400, false)]),
        ("noto sans phags pa", &[("NotoSansPhagsPa-Regular.ttf", 0, 400, false)]),
        ("noto sans saurashtra", &[("NotoSansSaurashtra-Regular.ttf", 0, 400, false)]),
        ("noto sans kayah li", &[("NotoSansKayahLi-Regular.ttf", 0, 400, false)]),
        ("noto sans rejang", &[("NotoSansRejang-Regular.ttf", 0, 400, false)]),
        ("noto sans javanese", &[("NotoSansJavanese-Regular.otf", 0, 400, false)]),
        ("noto sans cham", &[("NotoSansCham-Regular.ttf", 0, 400, false)]), ("noto sans tai viet", &[("NotoSansTaiViet-Regular.ttf", 0, 400, false)]),
        ("noto sans meetei mayek", &[("NotoSansMeeteiMayek-Regular.ttf", 0, 400, false)]),
        ("noto sans linear b", &[("NotoSansLinearB-Regular.ttf", 0, 400, false)]),
        ("noto sans lycian", &[("NotoSansLycian-Regular.ttf", 0, 400, false)]),
        ("noto sans carian", &[("NotoSansCarian-Regular.ttf", 0, 400, false)]),
        ("noto sans old italic", &[("NotoSansOldItalic-Regular.ttf", 0, 400, false)]),
        ("noto sans old permic", &[("NotoSansOldPermic-Regular.ttf", 0, 400, false)]),
        ("noto sans ugaritic", &[("NotoSansUgaritic-Regular.ttf", 0, 400, false)]),
        ("noto sans old persian", &[("NotoSansOldPersian-Regular.ttf", 0, 400, false)]),
        ("noto sans osmanya", &[("NotoSansOsmanya-Regular.ttf", 0, 400, false)]),
        ("noto sans osage", &[("NotoSansOsage-Regular.ttf", 0, 400, false)]),
        ("noto sans elbasan", &[("NotoSansElbasan-Regular.ttf", 0, 400, false)]),
        ("noto sans caucasian albanian", &[("NotoSansCaucasianAlbanian-Regular.ttf", 0, 400, false)]),
        ("noto sans linear a", &[("NotoSansLinearA-Regular.ttf", 0, 400, false)]),
        ("noto sans cypriot", &[("NotoSansCypriot-Regular.ttf", 0, 400, false)]),
        ("noto sans imperial aramaic", &[("NotoSansImperialAramaic-Regular.ttf", 0, 400, false)]),
        ("noto sans palmyrene", &[("NotoSansPalmyrene-Regular.ttf", 0, 400, false)]),
        ("noto sans nabataean", &[("NotoSansNabataean-Regular.ttf", 0, 400, false)]),
        ("noto sans hatran", &[("NotoSansHatran-Regular.ttf", 0, 400, false)]),
        ("noto sans phoenician", &[("NotoSansPhoenician-Regular.ttf", 0, 400, false)]),
        ("noto sans lydian", &[("NotoSansLydian-Regular.ttf", 0, 400, false)]),
        ("noto sans meroitic", &[("NotoSansMeroitic-Regular.ttf", 0, 400, false)]),
        ("noto sans kharoshthi", &[("NotoSansKharoshthi-Regular.ttf", 0, 400, false)]),
        ("noto sans old south arabian", &[("NotoSansOldSouthArabian-Regular.ttf", 0, 400, false)]),
        ("noto sans old north arabian", &[("NotoSansOldNorthArabian-Regular.ttf", 0, 400, false)]),
        ("noto sans manichaean", &[("NotoSansManichaean-Regular.ttf", 0, 400, false)]),
        ("noto sans avestan", &[("NotoSansAvestan-Regular.ttf", 0, 400, false)]),
        ("noto sans inscriptional parthian", &[("NotoSansInscriptionalParthian-Regular.ttf", 0, 400, false)]),
        ("noto sans inscriptional pahlavi", &[("NotoSansInscriptionalPahlavi-Regular.ttf", 0, 400, false)]),
        ("noto sans psalter pahlavi", &[("NotoSansPsalterPahlavi-Regular.ttf", 0, 400, false)]),
        ("noto sans old turkic", &[("NotoSansOldTurkic-Regular.ttf", 0, 400, false)]),
        ("noto sans old hungarian", &[("NotoSansOldHungarian-Regular.ttf", 0, 400, false)]),
        ("noto sans hanifi rohingya", &[("NotoSansHanifiRohingya-Regular.ttf", 0, 400, false)]),
        ("noto serif yezidi", &[("NotoSerifYezidi-Regular.otf", 0, 400, false)]),
        ("noto sans kaithi", &[("NotoSansKaithi-Regular.ttf", 0, 400, false)]),
        ("noto sans sora sompeng", &[("NotoSansSoraSompeng-Regular.ttf", 0, 400, false)]),
        ("noto sans chakma", &[("NotoSansChakma-Regular.ttf", 0, 400, false)]),
        ("noto sans mahajani", &[("NotoSansMahajani-Regular.ttf", 0, 400, false)]),
        ("noto sans sharada", &[("NotoSansSharada-Regular.ttf", 0, 400, false)]),
        ("noto sans khojki", &[("NotoSansKhojki-Regular.ttf", 0, 400, false)]),
        ("noto sans multani", &[("NotoSansMultani-Regular.ttf", 0, 400, false)]),
        ("noto sans khudawadi", &[("NotoSansKhudawadi-Regular.ttf", 0, 400, false)]),
        ("noto sans newa", &[("NotoSansNewa-Regular.ttf", 0, 400, false)]), ("noto sans tirhuta", &[("NotoSansTirhuta-Regular.ttf", 0, 400, false)]),
        ("noto sans siddham", &[("NotoSansSiddham-Regular.otf", 0, 400, false)]), ("noto sans modi", &[("NotoSansModi-Regular.ttf", 0, 400, false)]),
        ("noto sans takri", &[("NotoSansTakri-Regular.ttf", 0, 400, false)]), ("noto serif ahom", &[("NotoSerifAhom-Regular.ttf", 0, 400, false)]),
        ("noto sans warang citi", &[("NotoSansWarangCiti-Regular.ttf", 0, 400, false)]),
        ("noto sans pau cin hau", &[("NotoSansPauCinHau-Regular.ttf", 0, 400, false)]),
        ("noto sans sunuwar", &[("NotoSansSunuwar-Regular.otf", 0, 400, false)]),
        ("noto sans bhaiksuki", &[("NotoSansBhaiksuki-Regular.ttf", 0, 400, false)]),
        ("noto sans marchen", &[("NotoSansMarchen-Regular.ttf", 0, 400, false)]),
        ("noto sans masaram gondi", &[("NotoSansMasaramGondi-Regular.otf", 0, 400, false)]),
        ("noto sans gunjala gondi", &[("NotoSansGunjalaGondi-Regular.otf", 0, 400, false)]),
        ("noto sans mro", &[("NotoSansMro-Regular.ttf", 0, 400, false)]), ("noto sans bassa vah", &[("NotoSansBassaVah-Regular.ttf", 0, 400, false)]),
        ("noto sans pahawh hmong", &[("NotoSansPahawhHmong-Regular.ttf", 0, 400, false)]),
        ("noto sans miao", &[("NotoSansMiao-Regular.ttf", 0, 400, false)]),
        ("noto sans duployan", &[("NotoSansDuployan-Regular.ttf", 0, 400, false)]),
        ("noto serif nyiakeng puachue hmong", &[("NotoSerifNyiakengPuachueHmong-Regular.ttf", 0, 400, false)]),
        ("noto sans wancho", &[("NotoSansWancho-Regular.ttf", 0, 400, false)]),
        ("noto sans nag mundari", &[("NotoSansNagMundari-Regular.ttf", 0, 400, false)]),
        ("noto sans mende kikakui", &[("NotoSansMendeKikakui-Regular.ttf", 0, 400, false)]),
        ("noto sans adlam", &[("NotoSansAdlam-Regular.ttf", 0, 400, false)]),
    ];
    /// Fonts that hold all weights, and some all sizes. A name with a dot is for the system, and no page can say it.
    pub const VARIABLE: &[(&str, &str, bool)] = &[
        (".system", "SFNS.ttf", false),
        (".system", "SFNSItalic.ttf", true),
        (".rounded", "SFNSRounded.ttf", false),
        (".serif", "NewYork.ttf", false),
        (".serif", "NewYorkItalic.ttf", true),
        (".code", "SFNSMono.ttf", false),
        (".code", "SFNSMonoItalic.ttf", true),
        ("stix two text", "STIXTwoText.ttf", false),
        ("stix two text", "STIXTwoText-Italic.ttf", true),
        (".hebrew", "SFHebrew.ttf", false),
        (".armenian", "SFArmenian.ttf", false),
        (".georgian", "SFGeorgian.ttf", false),
    ];
    pub const MONO: &str = "menlo";
    pub const CURSIVE: &str = "apple chancery";
    pub const FANTASY: &str = "papyrus";
    pub const MATH: &str = "stix two math";
    pub const SYSTEM: &str = ".system";
    pub const ROUNDED: &str = ".rounded";
    pub const SYSTEM_SERIF: &str = ".serif";
    pub const CODE: &str = ".code";
    pub const PICTURES: &str = "/System/Library/Fonts/Apple Color Emoji.ttc";
    /// What `serif` and `sans-serif` are where the text is in one of these languages.
    pub fn plain(script: Script) -> [&'static str; 2] {
        match script {
            Script::Japanese => ["hiragino mincho pron", "hiragino kaku gothic pron"],
            Script::Chinese => ["songti sc", ".han"],
            Script::Korean => ["applemyungjo", "apple sd gothic neo"],
            Script::Hindi => ["kohinoor devanagari", "kohinoor devanagari"],
            Script::Other => ["times", "helvetica"],
        }
    }
    /// Writing that one font alone is for.
    const RARE: &[(u32, u32, &str)] = &[
        (0x7c0, 0x7ff, "noto sans nko"), (0x800, 0x83f, "noto sans samaritan"), (0x840, 0x85f, "noto sans mandaic"),
        (0x1700, 0x171f, "noto sans tagalog"), (0x1720, 0x173f, "noto sans hanunoo"), (0x1740, 0x175f, "noto sans buhid"),
        (0x1760, 0x177f, "noto sans tagbanwa"), (0x1900, 0x194f, "noto sans limbu"), (0x1950, 0x197f, "noto sans tai le"),
        (0x1980, 0x19df, "noto sans new tai lue"), (0x1a00, 0x1a1f, "noto sans buginese"), (0x1a20, 0x1aaf, "noto sans tai tham"),
        (0x1b00, 0x1b7f, "noto serif balinese"), (0x1b80, 0x1bbf, "noto sans sundanese"), (0x1bc0, 0x1bff, "noto sans batak"),
        (0x1c00, 0x1c4f, "noto sans lepcha"), (0x1c50, 0x1c7f, "noto sans ol chiki"), (0x1cc0, 0x1ccf, "noto sans sundanese"),
        (0x2c00, 0x2c5f, "noto sans glagolitic"), (0x2d30, 0x2d7f, "noto sans tifinagh"), (0xa000, 0xa4cf, "noto sans yi"),
        (0xa4d0, 0xa4ff, "noto sans lisu"), (0xa500, 0xa63f, "noto sans vai"), (0xa6a0, 0xa6ff, "noto sans bamum"),
        (0xa800, 0xa82f, "noto sans syloti nagri"), (0xa840, 0xa87f, "noto sans phags pa"), (0xa880, 0xa8df, "noto sans saurashtra"),
        (0xa900, 0xa92f, "noto sans kayah li"), (0xa930, 0xa95f, "noto sans rejang"), (0xa980, 0xa9df, "noto sans javanese"),
        (0xaa00, 0xaa5f, "noto sans cham"), (0xaa80, 0xaadf, "noto sans tai viet"), (0xaae0, 0xaaff, "noto sans meetei mayek"),
        (0xabc0, 0xabff, "noto sans meetei mayek"), (0x10000, 0x100ff, "noto sans linear b"), (0x10280, 0x1029f, "noto sans lycian"),
        (0x102a0, 0x102df, "noto sans carian"), (0x10300, 0x1032f, "noto sans old italic"), (0x10350, 0x1037f, "noto sans old permic"),
        (0x10380, 0x1039f, "noto sans ugaritic"), (0x103a0, 0x103df, "noto sans old persian"), (0x10480, 0x104af, "noto sans osmanya"),
        (0x104b0, 0x104ff, "noto sans osage"), (0x10500, 0x1052f, "noto sans elbasan"), (0x10530, 0x1056f, "noto sans caucasian albanian"),
        (0x10600, 0x1077f, "noto sans linear a"), (0x10800, 0x1083f, "noto sans cypriot"), (0x10840, 0x1085f, "noto sans imperial aramaic"),
        (0x10860, 0x1087f, "noto sans palmyrene"), (0x10880, 0x108af, "noto sans nabataean"), (0x108e0, 0x108ff, "noto sans hatran"),
        (0x10900, 0x1091f, "noto sans phoenician"), (0x10920, 0x1093f, "noto sans lydian"), (0x10980, 0x109ff, "noto sans meroitic"),
        (0x10a00, 0x10a5f, "noto sans kharoshthi"), (0x10a60, 0x10a7f, "noto sans old south arabian"),
        (0x10a80, 0x10a9f, "noto sans old north arabian"), (0x10ac0, 0x10aff, "noto sans manichaean"), (0x10b00, 0x10b3f, "noto sans avestan"),
        (0x10b40, 0x10b5f, "noto sans inscriptional parthian"), (0x10b60, 0x10b7f, "noto sans inscriptional pahlavi"),
        (0x10b80, 0x10baf, "noto sans psalter pahlavi"), (0x10c00, 0x10c4f, "noto sans old turkic"), (0x10c80, 0x10cff, "noto sans old hungarian"),
        (0x10d00, 0x10d3f, "noto sans hanifi rohingya"), (0x10e80, 0x10ebf, "noto serif yezidi"), (0x11080, 0x110cf, "noto sans kaithi"),
        (0x110d0, 0x110ff, "noto sans sora sompeng"), (0x11100, 0x1114f, "noto sans chakma"), (0x11150, 0x1117f, "noto sans mahajani"),
        (0x11180, 0x111df, "noto sans sharada"), (0x11200, 0x1124f, "noto sans khojki"), (0x11280, 0x112af, "noto sans multani"),
        (0x112b0, 0x112ff, "noto sans khudawadi"), (0x11400, 0x1147f, "noto sans newa"), (0x11480, 0x114df, "noto sans tirhuta"),
        (0x11580, 0x115ff, "noto sans siddham"), (0x11600, 0x1165f, "noto sans modi"), (0x11680, 0x116cf, "noto sans takri"),
        (0x11700, 0x1174f, "noto serif ahom"), (0x118a0, 0x118ff, "noto sans warang citi"), (0x11ac0, 0x11aff, "noto sans pau cin hau"),
        (0x11bc0, 0x11bff, "noto sans sunuwar"), (0x11c00, 0x11c6f, "noto sans bhaiksuki"), (0x11c70, 0x11cbf, "noto sans marchen"),
        (0x11d00, 0x11d5f, "noto sans masaram gondi"), (0x11d60, 0x11daf, "noto sans gunjala gondi"), (0x16800, 0x16a3f, "noto sans bamum"),
        (0x16a40, 0x16a6f, "noto sans mro"), (0x16ad0, 0x16aff, "noto sans bassa vah"), (0x16b00, 0x16b8f, "noto sans pahawh hmong"),
        (0x16f00, 0x16f9f, "noto sans miao"), (0x1bc00, 0x1bc9f, "noto sans duployan"), (0x1e000, 0x1e02f, "noto sans glagolitic"),
        (0x1e100, 0x1e14f, "noto serif nyiakeng puachue hmong"), (0x1e2c0, 0x1e2ff, "noto sans wancho"), (0x1e4d0, 0x1e4ff, "noto sans nag mundari"),
        (0x1e800, 0x1e8df, "noto sans mende kikakui"), (0x1e900, 0x1e95f, "noto sans adlam"),
    ];
    /// Who is asked for a character of this kind that no font of the page has, before all others.
    pub fn first_for(c: char, like: Like) -> &'static [&'static str] {
        let n = RARE.partition_point(|r| r.1 < c as u32);
        if let Some(r) = RARE.get(n).filter(|r| r.0 <= c as u32) {
            return std::slice::from_ref(&r.2);
        }
        match (c, like) {
            ('\u{590}'..='\u{5ff}', Like::System) => return &[".hebrew"],
            ('\u{530}'..='\u{58f}', Like::System) => return &[".armenian"],
            ('\u{10a0}'..='\u{10ff}' | '\u{1c90}'..='\u{1cbf}', Like::System) => return &[".georgian"],
            ('\u{590}'..='\u{5ff}', Like::Mono) => return &["courier new"],
            _ => {}
        }
        match (c, like == Like::Serif) {
            ('\u{2e80}'..='\u{303f}' | '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{fe30}'..='\u{fe4f}' | '\u{ff00}'..='\u{ff60}', false) => &[".han"],
            ('\u{2e80}'..='\u{30ff}' | '\u{3400}'..='\u{9fff}' | '\u{f900}'..='\u{faff}' | '\u{fe30}'..='\u{fe4f}' | '\u{ff00}'..='\u{ff60}', true) => &["songti sc"],
            ('\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}' | '\u{ac00}'..='\u{d7af}', false) => &["apple sd gothic neo"],
            ('\u{1100}'..='\u{11ff}' | '\u{3130}'..='\u{318f}' | '\u{ac00}'..='\u{d7af}', true) => &["applemyungjo"],
            ('\u{2200}'..='\u{22ff}', false) => &["helvetica", "apple symbols"],
            ('\u{2200}'..='\u{22ff}', true) => &["times new roman", "apple symbols"],
            (_, true) => &["times", "times new roman", "kannada mn", "malayalam mn", "oriya mn", "sinhala mn", "khmer mn", "lao mn"],
            _ => &[],
        }
    }
    pub const FALLBACK: &[&str] = &[
        "helvetica", "lucida grande", "geeza pro", "thonburi", "hiragino kaku gothic pron", "zapf dingbats", "apple symbols", "stix two text", "stix two math",
        "kohinoor devanagari", "kohinoor bangla", "tamil sangam mn", "kohinoor telugu", "noto sans kannada", "malayalam sangam mn", "kohinoor gujarati",
        "mukta mahee", "noto sans oriya", "sinhala sangam mn", "noto sans myanmar", "khmer sangam mn", "lao sangam mn", "kailasa", "noto sans armenian", "kefa",
        "galvji", "noto sans syriac", "noto sans thaana", "noto sans mongolian", "noto sans gothic", "noto sans coptic", "noto sans egyptian hieroglyphs",
        "noto sans cuneiform", "arial unicode ms",
    ];
    /// Libfont does not know the kind of outlines that PingFang has.
    pub const SAME: &[(&str, &str)] = &[
        ("liberation sans", "arial"), ("liberation serif", "times new roman"), ("pingfang sc", ".han"), ("pingfang tc", ".han"), ("pingfang hk", ".han"),
    ];
    /// Fonts that stand for one with other lines: how far those go up and down, as parts of the size.
    pub const LINES: &[(&str, f32, f32)] = &[(".han", 1.06, 0.34)];
    /// Families whose lines are a bit higher than the font says.
    pub const HIGHER: &[&str] = &["times", "helvetica", "courier"];
}
#[cfg(not(target_os = "macos"))]
mod own {
    use super::{Like, Member};
    use breener_css::style::Script;
    pub const FOLDERS: &[&str] = &["/usr/share/fonts/"];
    pub const FAMILIES: &[(&str, &[Member])] = &[
        ("noto serif", &[("NotoSerif-Regular.ttf", 0, 400, false), ("NotoSerif-Bold.ttf", 0, 700, false), ("NotoSerif-Italic.ttf", 0, 400, true), ("NotoSerif-BoldItalic.ttf", 0, 700, true)]),
        ("noto sans", &[("NotoSans-Regular.ttf", 0, 400, false), ("NotoSans-Bold.ttf", 0, 700, false), ("NotoSans-Italic.ttf", 0, 400, true), ("NotoSans-BoldItalic.ttf", 0, 700, true)]),
        ("dejavu sans mono", &[("DejaVuSansMono.ttf", 0, 400, false), ("DejaVuSansMono-Bold.ttf", 0, 700, false)]),
        ("dejavu sans", &[("DejaVuSans.ttf", 0, 400, false), ("DejaVuSans-Bold.ttf", 0, 700, false)]),
        ("roboto", &[("Roboto-Regular.ttf", 0, 400, false), ("Roboto-Bold.ttf", 0, 700, false), ("Roboto-Italic.ttf", 0, 400, true)]),
        ("merriweather", &[("Merriweather-Regular.ttf", 0, 400, false)]),
        ("hack", &[("Hack-Regular.ttf", 0, 400, false)]),
    ];
    pub const VARIABLE: &[(&str, &str, bool)] = &[];
    pub fn plain(_: Script) -> [&'static str; 2] {
        ["noto serif", "noto sans"]
    }
    pub fn first_for(_: char, _: Like) -> &'static [&'static str] {
        &[]
    }
    pub const MONO: &str = "dejavu sans mono";
    pub const CURSIVE: &str = "noto serif";
    pub const FANTASY: &str = "noto serif";
    pub const MATH: &str = "dejavu sans";
    pub const SYSTEM: &str = "noto sans";
    pub const ROUNDED: &str = "noto sans";
    pub const SYSTEM_SERIF: &str = "noto serif";
    pub const CODE: &str = "dejavu sans mono";
    pub const PICTURES: &str = "";
    pub const FALLBACK: &[&str] = &["noto sans", "dejavu sans", "noto serif", "dejavu sans mono", "roboto", "hack"];
    pub const SAME: &[(&str, &str)] = &[
        ("arial", "noto sans"), ("helvetica", "noto sans"), ("helvetica neue", "noto sans"), ("verdana", "dejavu sans"), ("times", "noto serif"),
        ("times new roman", "noto serif"), ("georgia", "merriweather"), ("courier", "dejavu sans mono"), ("courier new", "dejavu sans mono"),
        ("liberation sans", "noto sans"), ("liberation serif", "noto serif"),
    ];
    pub const LINES: &[(&str, f32, f32)] = &[];
    pub const HIGHER: &[&str] = &[];
}
pub use own::*;

/// What the letters of a font are like, for the choice of others beside it.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Like {
    Serif,
    Sans,
    Mono,
    /// The system's own.
    System,
}
/// None if the system does not have this family.
pub fn like(family: &str) -> Option<Like> {
    const FEET: &[&str] = &["times", "times new roman", "georgia", "palatino", "baskerville", "didot", "hoefler text", "charter", "cochin", "american typewriter", "rockwell", "big caslon", "bodoni 72", "iowan old style", "courier", "courier new"];
    let there = FAMILIES.iter().any(|f| f.0 == family) || SAME.iter().any(|f| f.0 == family);
    there.then(|| match family {
        "menlo" | "monaco" | "courier" | "courier new" => Like::Mono,
        _ if FEET.contains(&family) => Like::Serif,
        _ => Like::Sans,
    })
}

const WEIGHTS: usize = 10;
/// The sizes that a font with an axis for them is made for, in quarters of a pixel. The first place is the font as it is.
const QUARTERS: usize = 89;
const LARGE: [u16; 27] = [29, 30, 31, 32, 33, 34, 35, 36, 37, 38, 39, 40, 42, 44, 46, 48, 50, 52, 54, 56, 58, 60, 64, 72, 80, 96, 138];
const SIZES: usize = 1 + QUARTERS + LARGE.len();

/// How many fonts are in files by themselves. Those that are made follow, for each weight and size.
const PLAIN: usize = {
    let (mut n, mut sum) = (0, 0);
    while n < FAMILIES.len() {
        sum += FAMILIES[n].1.len();
        n += 1;
    }
    sum
};
/// How many fonts there are. Each has a number below this.
pub const COUNT: usize = PLAIN + VARIABLE.len() * WEIGHTS * SIZES;

/// The fonts of a family: number, weight, and whether it leans. Those that have every weight say 0.
pub fn members(family: &str) -> Vec<(u16, u16, bool)> {
    let mut first = 0;
    for (name, all) in FAMILIES {
        if *name == family {
            return all.iter().enumerate().map(|(n, m)| ((first + n) as u16, m.2, m.3)).collect();
        }
        first += all.len();
    }
    VARIABLE.iter().enumerate().filter(|v| v.1.0 == family).map(|(n, v)| ((PLAIN + n * WEIGHTS * SIZES) as u16, 0, v.2)).collect()
}
/// One that has every weight, with this weight.
pub fn weighted(number: u16, weight: u16) -> u16 {
    number + ((weight.clamp(50, 1000) + 50) / 100 - 1) as u16 * SIZES as u16
}
/// A font for letters of this size. Most are the same for all sizes.
pub fn sized(number: u16, size: f32) -> u16 {
    let Some(n) = usize::from(number).checked_sub(PLAIN).filter(|n| *n < COUNT - PLAIN) else { return number };
    let quarter = (size * 4.0).round() as i32 - 24;
    let step = if quarter < QUARTERS as i32 { quarter.max(0) as usize } else { QUARTERS + LARGE.iter().position(|l| f32::from(*l) >= size - 0.5).unwrap_or(LARGE.len() - 1) };
    (PLAIN + n / SIZES * SIZES + 1 + step) as u16
}
/// Whether a font belongs to a family whose lines are higher.
pub fn is_higher(number: u16) -> bool {
    HIGHER.iter().any(|f| members(f).iter().any(|m| m.0 == number))
}

/// The bytes of a font by its number, as one plain font. READ gives those of a file.
pub fn font(number: usize, read: impl Fn(&str) -> Option<Vec<u8>>) -> Option<Vec<u8>> {
    Some(crate::kerned(&made(number, read)?).into_owned())
}
fn made(number: usize, read: impl Fn(&str) -> Option<Vec<u8>>) -> Option<Vec<u8>> {
    let open = |file: &str| FOLDERS.iter().find_map(|d| read(&format!("{d}{file}")));
    if let Some(n) = number.checked_sub(PLAIN) {
        let (_, file, _) = VARIABLE.get(n / WEIGHTS / SIZES)?;
        let bytes = open(file)?;
        let step = n % SIZES;
        let all = alone(&bytes, 0, |_| true)?;
        let all = match step {
            0 => all,
            _ => {
                let size = if step <= QUARTERS { 6.0 + (step - 1) as f32 / 4.0 } else { f32::from(LARGE[step - 1 - QUARTERS]) };
                // These fonts have thousands of signs beside their letters.
                let usual = (0x20..0x0700).chain(0x10a0..0x1100).chain(0x1c90..0x1cc0).chain(0x1e00..0x2c00).chain(0x2d00..0x2d30).chain(0xfb00..0xfb50);
                let letters = letters(&all, usual)?;
                vary(all, Want { weight: (n / SIZES % WEIGHTS + 1) as f32 * 100.0, size }, &letters)?
            }
        };
        return crate::woff::build(all.into_iter().filter(|t| kept(&t.0)).collect());
    }
    let mut first = 0;
    for (name, all) in FAMILIES {
        if let Some(m) = all.get(number - first) {
            let mut tables = alone(&open(m.0)?, m.1, kept)?;
            if let Some((_, up, down)) = LINES.iter().find(|l| l.0 == *name) {
                lines(&mut tables, [Some(*up), Some(*down), Some(0.0)])?;
            }
            if tables.iter().any(|t| &t.0 == b"MATH") {
                tables = with_signs(tables)?;
            }
            return crate::woff::build(tables);
        }
        first += all.len();
    }
    None
}
/// A font for formulas whose larger signs have characters of their own.
fn with_signs(mut tables: Vec<crate::woff::Table>) -> Option<Vec<crate::woff::Table>> {
    if tables.iter().any(|t| &t.0 == b"CFF ") {
        tables = crate::cff::convert(tables)?;
    }
    let signs = of_tables(&tables)?.signs();
    let mut all = letters(&tables, 0x20..0x3_0000)?;
    all.extend(signs);
    tables.iter_mut().filter(|t| &t.0 == b"cmap").for_each(|t| t.1 = crate::vary::cmap(&all));
    Some(tables)
}
/// What a font says of formulas.
pub(crate) fn formula(bytes: &[u8]) -> Option<crate::Formula> {
    of_tables(&alone(bytes, 0, |t| matches!(t, b"MATH" | b"head" | b"maxp"))?)
}
fn of_tables(tables: &[crate::woff::Table]) -> Option<crate::Formula> {
    let of = |name: &[u8; 4]| tables.iter().find(|t| &t.0 == name).map(|t| &t.1[..]);
    let number = |b: &[u8], at: usize| Some(u16::from_be_bytes(b.get(at..at + 2)?.try_into().ok()?));
    crate::Formula::read(of(b"MATH")?, number(of(b"head")?, 18)?, number(of(b"maxp")?, 4)?)
}
/// Put how far lines go up and down, and how far they are apart, into a font, as parts of its size.
pub(crate) fn lines(tables: &mut [([u8; 4], Vec<u8>)], parts: [Option<f32>; 3]) -> Option<()> {
    let em = tables.iter().find(|t| &t.0 == b"head").and_then(|t| Some(u16::from_be_bytes(t.1.get(18..20)?.try_into().ok()?)))?;
    let hhea = tables.iter_mut().find(|t| &t.0 == b"hhea")?;
    for (n, part) in parts.into_iter().enumerate() {
        if let Some(part) = part {
            let v = (part * f32::from(em)).round() as i16;
            hhea.1.get_mut(4 + 2 * n..6 + 2 * n)?.copy_from_slice(&(if n == 1 { -v } else { v }).to_be_bytes());
        }
    }
    Some(())
}
/// Whether anybody here reads a table of a font.
pub(crate) fn kept(t: &[u8; 4]) -> bool {
    matches!(t, b"head" | b"hhea" | b"maxp" | b"cmap" | b"hmtx" | b"loca" | b"glyf" | b"kern" | b"GPOS" | b"GDEF" | b"CFF " | b"MATH") || t == crate::vary::PLACE
}
pub(crate) fn alone(bytes: &[u8], which: u32, kept: impl Fn(&[u8; 4]) -> bool) -> Option<Vec<([u8; 4], Vec<u8>)>> {
    let word = |at: usize| Some(u32::from_be_bytes(bytes.get(at..at + 4)?.try_into().ok()?));
    let start = if bytes.starts_with(b"ttcf") { word(12 + 4 * which as usize)? as usize } else { 0 };
    tables_at(bytes, start)?.into_iter().filter(|t| kept(&t.0)).map(|(name, at, len)| Some((name, bytes.get(at..at.checked_add(len)?)?.to_vec()))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_are_found_again() {
        assert!(COUNT < 60_000);
        let Some(&(first, 0, false)) = members(SYSTEM).first() else { return };
        let n = sized(weighted(first, 700), 13.0);
        assert_eq!(usize::from(n) - PLAIN, 6 * SIZES + 1 + 28);
        assert_eq!((sized(n, 28.0), sized(n, 29.0)), (weighted(first, 700) + QUARTERS as u16, weighted(first, 700) + QUARTERS as u16 + 1));
        assert_eq!(sized(3, 20.0), 3);
    }
}
