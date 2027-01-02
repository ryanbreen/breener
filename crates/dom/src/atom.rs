//! Names as numbers. An element's name is compared many times for each tag and each selector, so each name
//! is one number in this process. The names that the code itself speaks of have fixed ones, in `a`.

use std::cell::RefCell;
use std::collections::HashMap;
use std::fmt;

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub struct Atom(u32);

struct Table {
    known: HashMap<&'static str, u32>,
    names: Vec<&'static str>,
}
impl Table {
    fn new() -> Self {
        let names = a::NAMES.to_vec();
        Self { known: names.iter().enumerate().map(|(n, name)| (*name, n as u32)).collect(), names }
    }
    fn put(&mut self, name: &str) -> u32 {
        if let Some(&n) = self.known.get(name) {
            return n;
        }
        // A name lives as long as the process, which is one page's.
        let name: &'static str = Box::leak(name.into());
        let n = self.names.len() as u32;
        self.names.push(name);
        self.known.insert(name, n);
        n
    }
}
thread_local!(static TABLE: RefCell<Table> = RefCell::new(Table::new()));

impl Atom {
    pub fn new(name: &str) -> Self {
        Self(TABLE.with(|t| t.borrow_mut().put(name)))
    }
    /// The atom of a name, if anything here has it: a selector for a name that no element has matches nothing.
    pub fn known(name: &str) -> Option<Self> {
        TABLE.with(|t| t.borrow().known.get(name).map(|&n| Self(n)))
    }
    pub fn as_str(self) -> &'static str {
        TABLE.with(|t| t.borrow().names[self.0 as usize])
    }
    /// A number below 2^32 for filters and tables.
    pub fn number(self) -> u32 {
        self.0
    }
}
impl fmt::Debug for Atom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
impl fmt::Display for Atom {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}
impl From<&str> for Atom {
    fn from(name: &str) -> Self {
        Self::new(name)
    }
}

macro_rules! atoms {
    ($($constant:ident $name:literal)*) => {
        #[allow(non_camel_case_types, clippy::upper_case_acronyms)]
        #[repr(u32)]
        enum Number { $($constant),* }
        /// The names that the code speaks of.
        pub mod a {
            use super::{Atom, Number};
            pub(super) const NAMES: &[&str] = &[$($name),*];
            $(pub const $constant: Atom = Atom(Number::$constant as u32);)*
        }
    };
}
atoms! {
    EMPTY "" A "a" ABBR "abbr" ACRONYM "acronym" ADDRESS "address" ALIGN "align" ALT "alt" ANNOTATION_XML "annotation-xml"
    APPLET "applet" AREA "area" ARTICLE "article" ASIDE "aside" AUDIO "audio" B "b" BACKGROUND "background" BASE "base" BASEFONT "basefont"
    BDI "bdi" BDO "bdo" BGCOLOR "bgcolor" BGSOUND "bgsound" BIG "big" BLOCKQUOTE "blockquote" BODY "body" BORDER "border"
    BR "br" BUTTON "button" CANVAS "canvas" CAPTION "caption" CELLPADDING "cellpadding" CELLSPACING "cellspacing" CENTER "center"
    CHARSET "charset" CHECKED "checked" CIRCLE "circle" CITE "cite" CLASS "class" CLEAR "clear" CLIPPATH "clipPath" CODE "code" COL "col"
    COLGROUP "colgroup" COLOR "color" COLS "cols" COLSPAN "colspan" CONTENT "content" D "d" DATA "data" DATALIST "datalist" DD "dd" DEFS "defs"
    DEL "del" DESC "desc" DETAILS "details" DFN "dfn" DIALOG "dialog" DIR "dir" DISABLED "disabled" DIV "div" DL "dl" DT "dt"
    ELLIPSE "ellipse" EM "em" EMBED "embed" ENCODING "encoding" FACE "face" FIELDSET "fieldset" FIGCAPTION "figcaption"
    FIGURE "figure" FONT "font" FOOTER "footer" FOREIGNOBJECT "foreignObject" FORM "form" FRAME "frame" FRAMESET "frameset"
    G "g" H1 "h1" H2 "h2" H3 "h3" H4 "h4" H5 "h5" H6 "h6" HEAD "head" HEADER "header" HEIGHT "height" HGROUP "hgroup" HIDDEN "hidden"
    HR "hr" HREF "href" HSPACE "hspace" HTML "html" HTTP_EQUIV "http-equiv" I "i" ID "id" IFRAME "iframe" IMAGE "image" IMG "img" INPUT "input"
    INS "ins" ISINDEX "isindex" KBD "kbd" KEYGEN "keygen" LABEL "label" LANG "lang" LEGEND "legend" LI "li" LINE "line" LINEARGRADIENT "linearGradient"
    LINK "link" LISTING "listing" MAIN "main" MALIGNMARK "malignmark" MAP "map" MARK "mark" MARQUEE "marquee" MATH "math" MEDIA "media" MENU "menu"
    MENUITEM "menuitem" META "meta" METER "meter" MGLYPH "mglyph" MI "mi" MN "mn" MO "mo" MS "ms" MTEXT "mtext" NAME "name" NAV "nav"
    NOBR "nobr" NOEMBED "noembed" NOFRAMES "noframes" NOSCRIPT "noscript" NOSHADE "noshade" NOWRAP "nowrap" OBJECT "object" OL "ol" OPEN "open" OPTGROUP "optgroup"
    OPTION "option" OUTPUT "output" P "p" PARAM "param" PATH "path" PICTURE "picture" PLAINTEXT "plaintext" POLYGON "polygon" POLYLINE "polyline"
    PRE "pre" PROGRESS "progress" Q "q" RADIALGRADIENT "radialGradient" RB "rb" RECT "rect" REL "rel" REVERSED "reversed" ROWS "rows" ROWSPAN "rowspan"
    RP "rp" RT "rt" RTC "rtc" RUBY "ruby" S "s" SAMP "samp" SCRIPT "script" SEARCH "search" SECTION "section" SELECT "select" SELECTED "selected"
    SIZE "size" SIZES "sizes" SLOT "slot" SMALL "small" SOURCE "source" SPAN "span" SRC "src" SRCSET "srcset" START "start" STOP "stop" STRIKE "strike"
    STRONG "strong" STYLE "style" SUB "sub" SUMMARY "summary" SUP "sup" SVG "svg" SYMBOL "symbol" TABLE "table" TBODY "tbody" TD "td"
    TEMPLATE "template" TEXT "text" TEXTAREA "textarea" TFOOT "tfoot" TH "th" THEAD "thead" TIME "time" TITLE "title" TR "tr" TRACK "track"
    TT "tt" TYPE "type" U "u" UL "ul" USE "use" VALIGN "valign" VALUE "value" VAR "var" VIDEO "video" VIEWBOX "viewBox" VSPACE "vspace"
    WBR "wbr" WIDTH "width" XMP "xmp"
}
