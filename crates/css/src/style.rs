//! What an element looks like when the cascade is done, and the properties by name.

use crate::syntax::Token;
use crate::values::{Color, Len, Rgba};
use breener_dom::Atom;
use std::rc::Rc;

/// An enum whose variants are words of CSS.
macro_rules! words {
    ($($(#[$note:meta])* $name:ident { $first:ident $first_word:literal $($v:ident $word:literal)* })*) => {$(
        $(#[$note])*
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
        pub enum $name { #[default] $first, $($v),* }
        impl $name {
            #[allow(dead_code)]
            pub(crate) fn read(t: &[Token]) -> Option<Self> {
                let [Token::Ident(word)] = t else { return None };
                if word.eq_ignore_ascii_case($first_word) {
                    return Some(Self::$first);
                }
                $(if word.eq_ignore_ascii_case($word) {
                    return Some(Self::$v);
                })*
                None
            }
        }
    )*};
}

words! {
    Display {
        Inline "inline" Block "block" None "none" Contents "contents" InlineBlock "inline-block" FlowRoot "flow-root" ListItem "list-item"
        Flex "flex" InlineFlex "inline-flex" Grid "grid" InlineGrid "inline-grid" Table "table" InlineTable "inline-table"
        RowGroup "table-row-group" HeaderGroup "table-header-group" FooterGroup "table-footer-group" Row "table-row" Cell "table-cell"
        Column "table-column" ColumnGroup "table-column-group" Caption "table-caption" Ruby "ruby" RubyText "ruby-text"
        Math "block math" InlineMath "math"
    }
    Position { Static "static" Relative "relative" Absolute "absolute" Fixed "fixed" Sticky "sticky" }
    Float { None "none" Left "left" Right "right" }
    Clear { None "none" Left "left" Right "right" Both "both" }
    Overflow { Visible "visible" Hidden "hidden" Scroll "scroll" Auto "auto" Clip "clip" }
    BoxSizing { Content "content-box" Border "border-box" Padding "padding-box" }
    BorderStyle {
        None "none" Hidden "hidden" Solid "solid" Dashed "dashed" Dotted "dotted" Double "double" Groove "groove" Ridge "ridge"
        Inset "inset" Outset "outset"
    }
    TextAlign {
        Start "start" End "end" Left "left" Right "right" Center "center" Justify "justify" JustifyAll "justify-all" BlockLeft "-webkit-left" BlockRight "-webkit-right"
        BlockCenter "-webkit-center"
    }
    TextAlignLast { Auto "auto" Start "start" End "end" Left "left" Right "right" Center "center" Justify "justify" }
    TextTransform { None "none" Uppercase "uppercase" Lowercase "lowercase" Capitalize "capitalize" FullWidth "full-width" }
    Collapse {
        Collapse "collapse" Preserve "preserve" PreserveBreaks "preserve-breaks" PreserveSpaces "preserve-spaces" BreakSpaces "break-spaces"
    }
    Wrap { Wrap "wrap" NoWrap "nowrap" Balance "balance" Pretty "pretty" Stable "stable" }
    OverflowWrap { Normal "normal" BreakWord "break-word" Anywhere "anywhere" }
    WordBreak { Normal "normal" BreakAll "break-all" KeepAll "keep-all" BreakWord "break-word" }
    LineBreak { Auto "auto" Loose "loose" Normal "normal" Strict "strict" Anywhere "anywhere" }
    Hyphens { Manual "manual" None "none" Auto "auto" }
    Direction { Ltr "ltr" Rtl "rtl" }
    UnicodeBidi {
        Normal "normal" Embed "embed" Isolate "isolate" Override "bidi-override" IsolateOverride "isolate-override" Plaintext "plaintext"
    }
    Visibility { Visible "visible" Hidden "hidden" Collapse "collapse" }
    ListPosition { Outside "outside" Inside "inside" }
    BorderCollapse { Separate "separate" Collapse "collapse" }
    CaptionSide { Top "top" Bottom "bottom" }
    EmptyCells { Show "show" Hide "hide" }
    TableLayout { Auto "auto" Fixed "fixed" }
    FlexDirection { Row "row" RowReverse "row-reverse" Column "column" ColumnReverse "column-reverse" }
    FlexWrap { NoWrap "nowrap" Wrap "wrap" WrapReverse "wrap-reverse" }
    /// How boxes stand in the room that is left, or in their own part of it.
    Place {
        Normal "normal" Auto "auto" Stretch "stretch" Start "start" End "end" Center "center" FlexStart "flex-start" FlexEnd "flex-end"
        SelfStart "self-start" SelfEnd "self-end" Left "left" Right "right" Baseline "baseline" LastBaseline "last baseline"
        Between "space-between" Around "space-around" Evenly "space-evenly"
        SafeCenter "safe center" SafeEnd "safe end" SafeFlexEnd "safe flex-end"
    }
    ObjectFit { Fill "fill" Contain "contain" Cover "cover" None "none" ScaleDown "scale-down" }
    BoxPart { Border "border-box" Padding "padding-box" Content "content-box" Text "text" }
    LineStyle { Solid "solid" Double "double" Dotted "dotted" Dashed "dashed" Wavy "wavy" }
    Cursor {
        Auto "auto" Default "default" Pointer "pointer" Text "text" None "none" Wait "wait" Progress "progress" Help "help" Crosshair "crosshair"
        Move "move" NotAllowed "not-allowed" Grab "grab" ColResize "col-resize" RowResize "row-resize" EwResize "ew-resize" NsResize "ns-resize"
        ZoomIn "zoom-in" ZoomOut "zoom-out"
    }
    PointerEvents { Auto "auto" None "none" }
    Variant { Normal "normal" SmallCaps "small-caps" AllSmallCaps "all-small-caps" }
    Isolation { Auto "auto" Isolate "isolate" }
}

impl Display {
    /// Whether the box stands in a line.
    pub fn is_inline(self) -> bool {
        matches!(self, Self::Inline | Self::InlineBlock | Self::InlineFlex | Self::InlineGrid | Self::InlineTable | Self::Ruby | Self::RubyText | Self::InlineMath)
    }
    pub fn is_table_part(self) -> bool {
        matches!(self, Self::RowGroup | Self::HeaderGroup | Self::FooterGroup | Self::Row | Self::Cell | Self::Column | Self::ColumnGroup | Self::Caption)
    }
    /// What it is when it has to be a block: floated, placed, or in a flex or grid box.
    pub fn blockified(self) -> Self {
        match self {
            Self::InlineFlex => Self::Flex,
            Self::InlineGrid => Self::Grid,
            Self::InlineTable => Self::Table,
            Self::InlineBlock => Self::FlowRoot,
            Self::InlineMath => Self::Math,
            d if d.is_inline() || d.is_table_part() => Self::Block,
            d => d,
        }
    }
}

impl Place {
    /// What it comes to with this much room left: a safe place never pushes anything out at the start.
    pub fn with(self, free: f32) -> Self {
        match self {
            Self::SafeCenter | Self::SafeEnd | Self::SafeFlexEnd | Self::Between | Self::Around | Self::Evenly if free < 0.0 => Self::Start,
            Self::SafeCenter => Self::Center,
            Self::SafeEnd => Self::End,
            Self::SafeFlexEnd => Self::FlexEnd,
            p => p,
        }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub enum Family {
    Name(Rc<str>),
    Serif,
    Sans,
    Mono,
    Cursive,
    Fantasy,
    Math,
    /// The one of the system's own windows, the same with round ends, its serif, and its font for code.
    System,
    Rounded,
    SystemSerif,
    Code,
}
/// The languages whose letters have fonts of their own for the plain names of CSS.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug, Default)]
pub enum Script {
    #[default]
    Other,
    Japanese,
    Chinese,
    Korean,
    Hindi,
}
impl Script {
    /// By the value of `lang`.
    pub fn of(lang: &str) -> Self {
        match &*lang.split(['-', '_']).next().unwrap_or("").to_ascii_lowercase() {
            "ja" => Self::Japanese,
            "zh" | "yue" | "wuu" => Self::Chinese,
            "ko" => Self::Korean,
            "hi" | "mr" | "ne" => Self::Hindi,
            _ => Self::Other,
        }
    }
}
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum LineHeight {
    Normal,
    Times(f32),
    Px(f32),
}
#[derive(Clone, PartialEq, Debug)]
pub enum ListStyle {
    None,
    Text(Rc<str>),
    Name(Rc<str>),
}
#[derive(Clone, PartialEq, Debug)]
pub enum Quotes {
    Auto,
    None,
    Pairs(Rc<[(Rc<str>, Rc<str>)]>),
}
#[derive(Clone, PartialEq, Debug)]
pub enum Content {
    Normal,
    None,
    Parts(Rc<[ContentPart]>),
}
#[derive(Clone, PartialEq, Debug)]
pub enum ContentPart {
    Text(Rc<str>),
    Attr(Atom),
    /// A counter, the text between its levels if all are shown, and its style.
    Counter(Rc<str>, Option<Rc<str>>, Rc<str>),
    Image(Rc<str>),
    OpenQuote,
    CloseQuote,
    NoOpenQuote,
    NoCloseQuote,
}
#[derive(Clone, PartialEq, Debug)]
pub enum VerticalAlign {
    Baseline,
    Sub,
    Super,
    Top,
    Bottom,
    Middle,
    TextTop,
    TextBottom,
    /// How far up, where a part is of the height of the line.
    Up(Len),
}
#[derive(Clone, PartialEq, Debug)]
pub enum Image {
    None,
    Url(Rc<str>),
    Gradient(Rc<Gradient>),
}
/// How the colors of a gradient go.
#[derive(Clone, PartialEq, Debug)]
pub enum Spread {
    Straight,
    /// From a place outwards, as a circle or in the shape of the box.
    Round { circle: bool, reach: Reach, at: (Len, Len) },
    /// Around a place. Parts of its stops are parts of the way around.
    Around { at: (Len, Len) },
}
/// How far a round gradient goes: to a side or a corner, or as far as it says.
#[derive(Clone, PartialEq, Debug)]
pub enum Reach {
    To { far: bool, corner: bool },
    Is(Len, Len),
}
#[derive(PartialEq, Debug)]
pub struct Gradient {
    pub shape: Spread,
    /// The direction of a straight one in degrees, where 0 is up, or where one that goes around begins. Or a corner:
    /// right, and down.
    pub angle: f32,
    pub corner: Option<(f32, f32)>,
    pub repeats: bool,
    pub stops: Vec<(Color, Option<Len>)>,
}
#[derive(Clone, PartialEq, Debug)]
pub enum BgSize {
    Cover,
    Contain,
    Is(Len, Len),
}
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Repeat {
    Repeat,
    No,
    Space,
    Round,
}
#[derive(Clone, PartialEq, Debug)]
pub struct Shadow {
    pub inset: bool,
    pub x: f32,
    pub y: f32,
    pub blur: f32,
    pub spread: f32,
    pub color: Color,
}
/// A step of `filter`. What is soft or casts a shadow is drawn without it.
#[derive(Clone, PartialEq, Debug)]
pub enum Filter {
    /// Three rows for red, green, and blue, each with what is added at its end.
    Colors([f32; 12]),
    Opacity(f32),
    Nothing,
}
impl Filter {
    /// What becomes of a color that is not transparent.
    pub fn of(all: &[Self], c: [u8; 4]) -> [u8; 4] {
        let mut own = [f32::from(c[0]), f32::from(c[1]), f32::from(c[2])].map(|n| n / 255.0);
        for f in all {
            if let Self::Colors(m) = f {
                own = [0, 4, 8].map(|r| (own[0] * m[r] + own[1] * m[r + 1] + own[2] * m[r + 2] + m[r + 3]).clamp(0.0, 1.0));
            }
        }
        let [r, g, b] = own.map(|n| (n * 255.0 + 0.5) as u8);
        [r, g, b, c[3]]
    }
}

/// A step of `transform`.
#[derive(Clone, PartialEq, Debug)]
pub enum Transform {
    Move(Len, Len),
    Scale(f32, f32),
    Turn(f32),
    Matrix([f32; 6]),
}

/// How large a track of a grid is.
#[derive(Clone, PartialEq, Debug)]
pub enum Track {
    /// At least, and at most.
    Size(TrackSize, TrackSize),
    Fit(Len),
}
#[derive(Clone, PartialEq, Debug)]
pub enum TrackSize {
    Len(Len),
    Fr(f32),
}
#[derive(Clone, PartialEq, Debug, Default)]
pub struct Tracks {
    pub tracks: Vec<Track>,
    /// The names of the line before each track, and of the one behind the last. Where tracks repeat by the room, those of
    /// the line before them and those of the line behind them.
    pub names: Vec<Vec<Rc<str>>>,
    /// Tracks that repeat as often as there is room: where they go, which they are, and whether empty ones close.
    pub repeat: Option<(usize, Box<Tracks>, bool)>,
}
#[derive(Clone, PartialEq, Debug)]
pub enum GridLine {
    Auto,
    /// A line by its number, or by a name and how often it has to come.
    At(i32, Option<Rc<str>>),
    Span(i32, Option<Rc<str>>),
}
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct GridFlow {
    pub columns: bool,
    pub dense: bool,
}

/// Whether rules can ask for the size of a box: for its width, or for both.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Container {
    #[default]
    No,
    Width,
    Both,
}

macro_rules! properties {
    ($($variant:ident $name:literal $inherited:ident [$($field:tt)*])*) => {
        /// A property that has a place of its own in a style.
        #[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
        #[repr(u8)]
        pub enum Prop { $($variant),* }
        impl Prop {
            pub const ALL: &[Prop] = &[$(Prop::$variant),*];
            pub fn name(self) -> &'static str {
                match self { $(Self::$variant => $name),* }
            }
            pub fn of(name: &str) -> Option<Self> {
                match name { $($name => Some(Self::$variant),)* _ => None }
            }
            pub fn inherited(self) -> bool {
                match self { $(Self::$variant => properties!(@ $inherited)),* }
            }
            /// Copy the value of this property alone.
            pub(crate) fn copy(self, from: &Style, to: &mut Style) {
                match self { $(Self::$variant => to.$($field)*.clone_from(&from.$($field)*)),* }
            }
        }
    };
    (@ yes) => { true };
    (@ no) => { false };
}

properties! {
    Color "color" yes [color]
    FontFamily "font-family" yes [font_family]
    FontSize "font-size" yes [font_size]
    FontWeight "font-weight" yes [font_weight]
    FontStyle "font-style" yes [italic]
    FontVariant "font-variant-caps" yes [variant]
    FontNumeric "font-variant-numeric" yes [numeric]
    FontAlternates "font-variant-alternates" yes [alternates]
    FontLigatures "font-variant-ligatures" yes [separate]
    FontFeatures "font-feature-settings" yes [features]
    FontVariations "font-variation-settings" yes [axis_weight]
    LineHeight "line-height" yes [line_height]
    LetterSpacing "letter-spacing" yes [letter_spacing]
    WordSpacing "word-spacing" yes [word_spacing]
    TextAlign "text-align" yes [text_align]
    TextAlignLast "text-align-last" yes [text_align_last]
    TextIndent "text-indent" yes [text_indent]
    TextTransform "text-transform" yes [text_transform]
    WhiteSpaceCollapse "white-space-collapse" yes [collapse]
    TextWrapMode "text-wrap-mode" yes [wrap]
    OverflowWrap "overflow-wrap" yes [overflow_wrap]
    WordBreak "word-break" yes [word_break]
    LineBreak "line-break" yes [line_break]
    Hyphens "hyphens" yes [hyphens]
    HyphenateCharacter "hyphenate-character" yes [hyphen]
    TabSize "tab-size" yes [tab_size]
    Direction "direction" yes [direction]
    Visibility "visibility" yes [visibility]
    Cursor "cursor" yes [cursor]
    PointerEvents "pointer-events" yes [pointer_events]
    Appearance "appearance" no [plain]
    ContainerType "container-type" no [container]
    ContainerName "container-name" no [container_name]
    ListStyleType "list-style-type" yes [list_style]
    ListStylePosition "list-style-position" yes [list_position]
    ListStyleImage "list-style-image" yes [list_image]
    BorderCollapse "border-collapse" yes [border_collapse]
    BorderSpacing "border-spacing" yes [border_spacing]
    CaptionSide "caption-side" yes [caption_side]
    EmptyCells "empty-cells" yes [empty_cells]
    Quotes "quotes" yes [quotes]
    ColorScheme "color-scheme" yes [dark_scheme]
    Display "display" no [display]
    Position "position" no [position]
    Float "float" no [float]
    Clear "clear" no [clear]
    Top "top" no [inset[0]]
    Right "right" no [inset[1]]
    Bottom "bottom" no [inset[2]]
    Left "left" no [inset[3]]
    ZIndex "z-index" no [z_index]
    Width "width" no [width]
    Height "height" no [height]
    MinWidth "min-width" no [min_width]
    MinHeight "min-height" no [min_height]
    MaxWidth "max-width" no [max_width]
    MaxHeight "max-height" no [max_height]
    BoxSizing "box-sizing" no [box_sizing]
    AspectRatio "aspect-ratio" no [aspect_ratio]
    MarginTop "margin-top" no [margin[0]]
    MarginRight "margin-right" no [margin[1]]
    MarginBottom "margin-bottom" no [margin[2]]
    MarginLeft "margin-left" no [margin[3]]
    PaddingTop "padding-top" no [padding[0]]
    PaddingRight "padding-right" no [padding[1]]
    PaddingBottom "padding-bottom" no [padding[2]]
    PaddingLeft "padding-left" no [padding[3]]
    BorderTopWidth "border-top-width" no [border_width[0]]
    BorderRightWidth "border-right-width" no [border_width[1]]
    BorderBottomWidth "border-bottom-width" no [border_width[2]]
    BorderLeftWidth "border-left-width" no [border_width[3]]
    BorderTopStyle "border-top-style" no [border_style[0]]
    BorderRightStyle "border-right-style" no [border_style[1]]
    BorderBottomStyle "border-bottom-style" no [border_style[2]]
    BorderLeftStyle "border-left-style" no [border_style[3]]
    BorderTopColor "border-top-color" no [border_color[0]]
    BorderRightColor "border-right-color" no [border_color[1]]
    BorderBottomColor "border-bottom-color" no [border_color[2]]
    BorderLeftColor "border-left-color" no [border_color[3]]
    BorderTopLeftRadius "border-top-left-radius" no [radius[0]]
    BorderTopRightRadius "border-top-right-radius" no [radius[1]]
    BorderBottomRightRadius "border-bottom-right-radius" no [radius[2]]
    BorderBottomLeftRadius "border-bottom-left-radius" no [radius[3]]
    OutlineWidth "outline-width" no [outline_width]
    OutlineStyle "outline-style" no [outline_style]
    OutlineColor "outline-color" no [outline_color]
    OutlineOffset "outline-offset" no [outline_offset]
    OverflowX "overflow-x" no [overflow[0]]
    OverflowY "overflow-y" no [overflow[1]]
    TextOverflow "text-overflow" no [ellipsis]
    VerticalAlign "vertical-align" no [vertical_align]
    UnicodeBidi "unicode-bidi" no [unicode_bidi]
    BackgroundColor "background-color" no [bg_color]
    BackgroundImage "background-image" no [bg_image]
    BackgroundPositionX "background-position-x" no [bg_x]
    BackgroundPositionY "background-position-y" no [bg_y]
    BackgroundSize "background-size" no [bg_size]
    BackgroundRepeat "background-repeat" no [bg_repeat]
    BackgroundOrigin "background-origin" no [bg_origin]
    BackgroundClip "background-clip" no [bg_clip]
    BackgroundAttachment "background-attachment" no [bg_fixed]
    MaskImage "mask-image" no [mask_image]
    MaskPositionX "mask-position-x" no [mask_x]
    MaskPositionY "mask-position-y" no [mask_y]
    MaskSize "mask-size" no [mask_size]
    MaskRepeat "mask-repeat" no [mask_repeat]
    Opacity "opacity" no [opacity]
    Transform "transform" no [transform]
    Translate "translate" no [translate]
    Rotate "rotate" no [rotate]
    Scale "scale" no [scale]
    Filter "filter" no [filter]
    BreakInside "break-inside" no [whole]
    TransformOrigin "transform-origin" no [transform_origin]
    BoxShadow "box-shadow" no [shadows]
    Isolation "isolation" no [isolation]
    Contain "contain" no [contain]
    Clip "clip" no [clip]
    ClipPath "clip-path" no [clip_path]
    Content "content" no [content]
    CounterReset "counter-reset" no [counter_reset]
    CounterIncrement "counter-increment" no [counter_increment]
    CounterSet "counter-set" no [counter_set]
    TextDecorationLine "text-decoration-line" no [decoration]
    TextDecorationStyle "text-decoration-style" no [decoration_style]
    TextDecorationColor "text-decoration-color" no [decoration_color]
    TextDecorationThickness "text-decoration-thickness" no [decoration_width]
    TextUnderlineOffset "text-underline-offset" yes [underline_offset]
    TableLayout "table-layout" no [table_layout]
    FlexDirection "flex-direction" no [flex_direction]
    FlexWrap "flex-wrap" no [flex_wrap]
    FlexGrow "flex-grow" no [flex_grow]
    FlexShrink "flex-shrink" no [flex_shrink]
    FlexBasis "flex-basis" no [flex_basis]
    Order "order" no [order]
    JustifyContent "justify-content" no [justify_content]
    JustifyItems "justify-items" no [justify_items]
    JustifySelf "justify-self" no [justify_self]
    AlignContent "align-content" no [align_content]
    AlignItems "align-items" no [align_items]
    AlignSelf "align-self" no [align_self]
    RowGap "row-gap" no [row_gap]
    ColumnGap "column-gap" no [column_gap]
    GridTemplateColumns "grid-template-columns" no [grid_columns]
    GridTemplateRows "grid-template-rows" no [grid_rows]
    GridTemplateAreas "grid-template-areas" no [grid_areas]
    GridAutoColumns "grid-auto-columns" no [grid_auto_columns]
    GridAutoRows "grid-auto-rows" no [grid_auto_rows]
    GridAutoFlow "grid-auto-flow" no [grid_flow]
    GridRowStart "grid-row-start" no [grid_lines[0]]
    GridColumnStart "grid-column-start" no [grid_lines[1]]
    GridRowEnd "grid-row-end" no [grid_lines[2]]
    GridColumnEnd "grid-column-end" no [grid_lines[3]]
    ObjectFit "object-fit" no [object_fit]
    ObjectPosition "object-position" no [object_position]
    ColumnCount "column-count" no [column_count]
    ColumnWidth "column-width" no [column_width]
    ColumnSpan "column-span" no [column_span]
    ScrollbarWidth "scrollbar-width" no [bar_width]
    ScrollbarColor "scrollbar-color" yes [bar_color]
    ColumnRuleWidth "column-rule-width" no [rule_width]
    ColumnRuleStyle "column-rule-style" no [rule_style]
    ColumnRuleColor "column-rule-color" no [rule_color]
    FieldWidth "-breener-field-width" no [field]
    FieldLines "-breener-field-lines" no [field_lines]
    Control "-breener-control" no [control]
    LineClamp "-webkit-line-clamp" no [line_clamp]
    Fill "fill" yes [fill]
    // These two stand for `left` or `right`, by the direction of the text.
    MarginInlineStart "margin-inline-start" no [margin[3]]
    MarginInlineEnd "margin-inline-end" no [margin[1]]
    PaddingInlineStart "padding-inline-start" no [padding[3]]
    PaddingInlineEnd "padding-inline-end" no [padding[1]]
    InsetInlineStart "inset-inline-start" no [inset[3]]
    InsetInlineEnd "inset-inline-end" no [inset[1]]
    BorderInlineStartWidth "border-inline-start-width" no [border_width[3]]
    BorderInlineEndWidth "border-inline-end-width" no [border_width[1]]
    BorderInlineStartStyle "border-inline-start-style" no [border_style[3]]
    BorderInlineEndStyle "border-inline-end-style" no [border_style[1]]
    BorderInlineStartColor "border-inline-start-color" no [border_color[3]]
    BorderInlineEndColor "border-inline-end-color" no [border_color[1]]

}

impl Prop {
    /// The side that a start or an end is, for text in this direction.
    pub(crate) fn physical(self, rtl: bool) -> Self {
        let (start, end, left, right) = match self {
            Self::MarginInlineStart | Self::MarginInlineEnd => (Self::MarginInlineStart, Self::MarginInlineEnd, Self::MarginLeft, Self::MarginRight),
            Self::PaddingInlineStart | Self::PaddingInlineEnd => {
                (Self::PaddingInlineStart, Self::PaddingInlineEnd, Self::PaddingLeft, Self::PaddingRight)
            }
            Self::InsetInlineStart | Self::InsetInlineEnd => (Self::InsetInlineStart, Self::InsetInlineEnd, Self::Left, Self::Right),
            Self::BorderInlineStartWidth | Self::BorderInlineEndWidth => {
                (Self::BorderInlineStartWidth, Self::BorderInlineEndWidth, Self::BorderLeftWidth, Self::BorderRightWidth)
            }
            Self::BorderInlineStartStyle | Self::BorderInlineEndStyle => {
                (Self::BorderInlineStartStyle, Self::BorderInlineEndStyle, Self::BorderLeftStyle, Self::BorderRightStyle)
            }
            Self::BorderInlineStartColor | Self::BorderInlineEndColor => {
                (Self::BorderInlineStartColor, Self::BorderInlineEndColor, Self::BorderLeftColor, Self::BorderRightColor)
            }
            own => return own,
        };
        debug_assert!(self == start || self == end);
        if (self == start) != rtl { left } else { right }
    }
}

#[derive(Clone, PartialEq, Debug)]
pub struct Style {
    pub color: Rgba,
    pub font_family: Rc<[Family]>,
    pub font_size: f32,
    pub font_weight: u16,
    pub italic: bool,
    /// The size was said as a length, or comes from one that was. It is the same for fixed fonts then.
    pub exact_size: bool,
    /// Not a property: what the nearest `lang` says.
    pub script: Script,
    pub variant: Variant,
    /// Features of fonts that are on or off: those for digits, and those that are named as the font does.
    pub numeric: Rc<[([u8; 4], u16)]>,
    /// Other forms of letters, by the names that a sheet gave them.
    pub alternates: Rc<[(crate::FormKind, Rc<str>)]>,
    pub features: Rc<[([u8; 4], u16)]>,
    /// What `font-variation-settings` says of the weight, the one axis that it can set here.
    pub axis_weight: Option<u16>,
    /// Whether letters are not joined into one sign.
    pub separate: bool,
    pub line_height: LineHeight,
    pub letter_spacing: f32,
    pub word_spacing: f32,
    pub text_align: TextAlign,
    pub text_align_last: TextAlignLast,
    pub text_indent: Len,
    pub text_transform: TextTransform,
    pub collapse: Collapse,
    pub wrap: Wrap,
    pub overflow_wrap: OverflowWrap,
    pub word_break: WordBreak,
    pub line_break: LineBreak,
    pub hyphens: Hyphens,
    /// What stands at the end of a line that cuts a word in two, if it is not the usual sign.
    pub hyphen: Option<Rc<str>>,
    /// So many blanks, or so many pixels.
    pub tab_size: (f32, bool),
    pub direction: Direction,
    pub visibility: Visibility,
    pub cursor: Cursor,
    pub pointer_events: PointerEvents,
    /// Whether a control of a form does without the look that it has by itself.
    pub plain: bool,
    pub container: Container,
    pub container_name: Rc<[Rc<str>]>,
    pub list_style: ListStyle,
    pub list_position: ListPosition,
    pub list_image: Image,
    pub border_collapse: BorderCollapse,
    pub border_spacing: (f32, f32),
    pub caption_side: CaptionSide,
    pub empty_cells: EmptyCells,
    pub quotes: Quotes,
    /// Whether the page says that it can be dark, and nothing else.
    pub dark_scheme: (bool, bool),
    pub underline_offset: Option<Len>,
    pub fill: Color,

    pub display: Display,
    /// Whether it would stand in a line, if it were not placed or floating.
    pub in_line: bool,
    /// Whether it is a box of the kind that was there before flex boxes. Pages still use it to show a few lines only.
    pub old_box: bool,
    pub position: Position,
    pub float: Float,
    pub clear: Clear,
    /// Top, right, bottom, and left, as in all that has four sides.
    pub inset: [Len; 4],
    pub z_index: Option<i32>,
    pub width: Len,
    pub height: Len,
    pub min_width: Len,
    pub min_height: Len,
    pub max_width: Len,
    pub max_height: Len,
    pub box_sizing: BoxSizing,
    /// The width of a height of 1, and whether a picture's own goes before it.
    pub aspect_ratio: Option<(f32, bool)>,
    pub margin: [Len; 4],
    pub padding: [Len; 4],
    pub border_width: [f32; 4],
    pub border_style: [BorderStyle; 4],
    pub border_color: [Color; 4],
    /// Of the corners from the upper left one on: across and down.
    pub radius: [(Len, Len); 4],
    pub outline_width: f32,
    pub outline_style: BorderStyle,
    pub outline_color: Color,
    pub outline_offset: f32,
    pub overflow: [Overflow; 2],
    pub ellipsis: bool,
    pub vertical_align: VerticalAlign,
    pub unicode_bidi: UnicodeBidi,
    pub bg_color: Color,
    pub bg_image: Rc<[Image]>,
    pub bg_x: Rc<[Len]>,
    pub bg_y: Rc<[Len]>,
    pub bg_size: Rc<[BgSize]>,
    pub bg_repeat: Rc<[(Repeat, Repeat)]>,
    pub bg_origin: Rc<[BoxPart]>,
    pub bg_clip: Rc<[BoxPart]>,
    pub bg_fixed: Rc<[bool]>,
    pub mask_image: Rc<[Image]>,
    pub mask_x: Rc<[Len]>,
    pub mask_y: Rc<[Len]>,
    pub mask_size: Rc<[BgSize]>,
    pub mask_repeat: Rc<[(Repeat, Repeat)]>,
    pub opacity: f32,
    pub rotate: f32,
    pub scale: (f32, f32),
    pub filter: Rc<[Filter]>,
    /// Whether it goes to the next column rather than being cut.
    pub whole: bool,
    pub transform: Rc<[Transform]>,
    pub translate: Option<(Len, Len)>,
    pub transform_origin: (Len, Len),
    pub shadows: Rc<[Shadow]>,
    pub isolation: Isolation,
    /// What `contain` keeps in the box: its layout, and what it paints.
    pub contain: (bool, bool),
    /// The old `clip: rect()`: top, right, bottom, and left.
    pub clip: Option<[Len; 4]>,
    /// `inset()` of `clip-path`, the one shape that is known.
    pub clip_path: Option<[Len; 4]>,
    pub content: Content,
    pub counter_reset: Rc<[(Rc<str>, i32)]>,
    pub counter_increment: Rc<[(Rc<str>, i32)]>,
    pub counter_set: Rc<[(Rc<str>, i32)]>,
    /// Under, over, and through the text.
    pub decoration: [bool; 3],
    pub decoration_style: LineStyle,
    pub decoration_color: Color,
    pub decoration_width: Len,
    pub table_layout: TableLayout,
    pub flex_direction: FlexDirection,
    pub flex_wrap: FlexWrap,
    pub flex_grow: f32,
    pub flex_shrink: f32,
    pub flex_basis: Len,
    pub order: i32,
    pub justify_content: Place,
    pub justify_items: Place,
    pub justify_self: Place,
    pub align_content: Place,
    pub align_items: Place,
    pub align_self: Place,
    pub row_gap: Len,
    pub column_gap: Len,
    pub grid_columns: Rc<Tracks>,
    pub grid_rows: Rc<Tracks>,
    pub grid_areas: Rc<[Vec<Rc<str>>]>,
    pub grid_auto_columns: Rc<[Track]>,
    pub grid_auto_rows: Rc<[Track]>,
    pub grid_flow: GridFlow,
    /// The start of the row, the start of the column, and their ends.
    pub grid_lines: [GridLine; 4],
    pub object_fit: ObjectFit,
    pub object_position: (Len, Len),
    pub column_count: Option<u32>,
    pub column_width: Option<f32>,
    pub column_span: bool,
    /// A control of a form, which is only as wide as it has to be.
    pub control: bool,
    pub rule_width: f32,
    pub rule_style: BorderStyle,
    pub rule_color: Color,
    /// How wide a field for text is when nothing says how wide it shall be.
    pub field: Option<f32>,
    /// How many lines one has room for when nothing says how high it shall be.
    pub field_lines: Option<f32>,
    /// How wide and how high its bars for scrolling are, if the page says so. They take their room from what is in it.
    pub bars: [f32; 2],
    /// Whether the standard's own properties say something of its bars. Then `::-webkit-scrollbar` has no say.
    pub bar_width: bool,
    pub bar_color: bool,
    pub line_clamp: Option<u32>,
    /// The custom properties, which all are inherited.
    pub custom: Rc<Custom>,
}
type Words = Rc<[Token]>;
/// The custom properties of an element: those that are its own, and all that it has from above. A page can have a
/// thousand of them at its root, so nobody copies them.
#[derive(PartialEq, Default, Debug)]
pub struct Custom {
    /// None for one that has no value here, whatever it is above.
    own: std::collections::BTreeMap<Rc<str>, Option<Words>>,
    up: Option<Rc<Custom>>,
    depth: u32,
}
/// No number in a sheet is unlike itself. With this, one that is shared is compared by its place alone.
impl Eq for Custom {}
impl Custom {
    pub fn new(mut own: std::collections::BTreeMap<Rc<str>, Option<Words>>, up: &Rc<Custom>) -> Self {
        if up.depth < 12 {
            let (up, depth) = (if up.own.is_empty() { up.up.clone() } else { Some(up.clone()) }, up.depth + 1);
            return Self { own, up, depth };
        }
        let mut at = Some(up);
        while let Some(c) = at {
            // What is set at the root of a page stays where it is.
            if c.own.len() > 64 && c.depth < 64 {
                return Self { own, up: Some(c.clone()), depth: c.depth + 1 };
            }
            for (name, v) in &c.own {
                if !own.contains_key(name) {
                    own.insert(name.clone(), v.clone());
                }
            }
            at = c.up.as_ref();
        }
        own.retain(|_, v| v.is_some());
        Self { own, up: None, depth: 0 }
    }
    pub fn get(&self, name: &str) -> Option<&Words> {
        let mut at = Some(self);
        while let Some(c) = at {
            if let Some(v) = c.own.get(name) {
                return v.as_ref();
            }
            at = c.up.as_deref();
        }
        None
    }
}

impl Default for Style {
    fn default() -> Self {
        Self::initial(false)
    }
}

/// Lists of one that nearly every element has.
struct Shared {
    families: Rc<[Family]>,
    images: Rc<[Image]>,
    part: Rc<[Len]>,
    sizes: Rc<[BgSize]>,
    repeats: Rc<[(Repeat, Repeat)]>,
    origin: Rc<[BoxPart]>,
    clip: Rc<[BoxPart]>,
    fixed: Rc<[bool]>,
    tracks: Rc<Tracks>,
    auto: Rc<[Track]>,
}
thread_local!(static SHARED: Shared = Shared {
    families: Rc::new([Family::Serif]),
    images: Rc::new([Image::None]),
    part: Rc::new([Len::Part(0.0)]),
    sizes: Rc::new([BgSize::Is(Len::Auto, Len::Auto)]),
    repeats: Rc::new([(Repeat::Repeat, Repeat::Repeat)]),
    origin: Rc::new([BoxPart::Padding]),
    clip: Rc::new([BoxPart::Border]),
    fixed: Rc::new([false]),
    tracks: Rc::default(),
    auto: Rc::new([Track::Size(TrackSize::Len(Len::Auto), TrackSize::Len(Len::Auto))]),
});

impl Style {
    pub fn initial(dark: bool) -> Self {
        SHARED.with(|s| Self {
            color: if dark { Rgba::WHITE } else { Rgba::BLACK },
            font_family: s.families.clone(),
            font_size: 16.0,
            font_weight: 400,
            italic: false,
            exact_size: false,
            script: Script::Other,
            variant: Variant::Normal,
            numeric: Rc::new([]),
            alternates: Rc::new([]),
            features: Rc::new([]),
            axis_weight: None,
            separate: false,
            line_height: LineHeight::Normal,
            letter_spacing: 0.0,
            word_spacing: 0.0,
            text_align: TextAlign::Start,
            text_align_last: TextAlignLast::Auto,
            text_indent: Len::ZERO,
            text_transform: TextTransform::None,
            collapse: Collapse::Collapse,
            wrap: Wrap::Wrap,
            overflow_wrap: OverflowWrap::Normal,
            word_break: WordBreak::Normal,
            line_break: LineBreak::Auto,
            hyphens: Hyphens::Manual,
            hyphen: None,
            tab_size: (8.0, false),
            direction: Direction::Ltr,
            visibility: Visibility::Visible,
            cursor: Cursor::Auto,
            pointer_events: PointerEvents::Auto,
            plain: false,
            container: Container::No,
            container_name: Rc::new([]),
            list_style: ListStyle::Name("disc".into()),
            list_position: ListPosition::Outside,
            list_image: Image::None,
            border_collapse: BorderCollapse::Separate,
            border_spacing: (0.0, 0.0),
            caption_side: CaptionSide::Top,
            empty_cells: EmptyCells::Show,
            quotes: Quotes::Auto,
            dark_scheme: (false, false),
            underline_offset: None,
            fill: Color::Is(Rgba::BLACK),
            in_line: false,
            old_box: false,
            display: Display::Inline,
            position: Position::Static,
            float: Float::None,
            clear: Clear::None,
            inset: [Len::Auto, Len::Auto, Len::Auto, Len::Auto],
            z_index: None,
            width: Len::Auto,
            height: Len::Auto,
            min_width: Len::Auto,
            min_height: Len::Auto,
            max_width: Len::None,
            max_height: Len::None,
            box_sizing: BoxSizing::Content,
            aspect_ratio: None,
            margin: [Len::ZERO; 4],
            padding: [Len::ZERO; 4],
            border_width: [3.0; 4],
            border_style: [BorderStyle::None; 4],
            border_color: [Color::Current; 4],
            radius: [(Len::ZERO, Len::ZERO), (Len::ZERO, Len::ZERO), (Len::ZERO, Len::ZERO), (Len::ZERO, Len::ZERO)],
            outline_width: 3.0,
            outline_style: BorderStyle::None,
            outline_color: Color::Current,
            outline_offset: 0.0,
            overflow: [Overflow::Visible; 2],
            ellipsis: false,
            vertical_align: VerticalAlign::Baseline,
            unicode_bidi: UnicodeBidi::Normal,
            bg_color: Color::Is(Rgba::CLEAR),
            bg_image: s.images.clone(),
            bg_x: s.part.clone(),
            bg_y: s.part.clone(),
            bg_size: s.sizes.clone(),
            bg_repeat: s.repeats.clone(),
            bg_origin: s.origin.clone(),
            bg_clip: s.clip.clone(),
            bg_fixed: s.fixed.clone(),
            mask_image: s.images.clone(),
            mask_x: s.part.clone(),
            mask_y: s.part.clone(),
            mask_size: s.sizes.clone(),
            mask_repeat: s.repeats.clone(),
            opacity: 1.0,
            rotate: 0.0,
            scale: (1.0, 1.0),
            filter: Rc::new([]),
            whole: false,
            transform: Rc::new([]),
            translate: None,
            transform_origin: (Len::Part(0.5), Len::Part(0.5)),
            shadows: Rc::new([]),
            isolation: Isolation::Auto,
            contain: (false, false),
            clip: None,
            clip_path: None,
            content: Content::Normal,
            counter_reset: Rc::new([]),
            counter_increment: Rc::new([]),
            counter_set: Rc::new([]),
            decoration: [false; 3],
            decoration_style: LineStyle::Solid,
            decoration_color: Color::Current,
            decoration_width: Len::Auto,
            table_layout: TableLayout::Auto,
            flex_direction: FlexDirection::Row,
            flex_wrap: FlexWrap::NoWrap,
            flex_grow: 0.0,
            flex_shrink: 1.0,
            flex_basis: Len::Auto,
            order: 0,
            justify_content: Place::Normal,
            justify_items: Place::Normal,
            justify_self: Place::Auto,
            align_content: Place::Normal,
            align_items: Place::Normal,
            align_self: Place::Auto,
            row_gap: Len::Content,
            column_gap: Len::Content,
            grid_columns: s.tracks.clone(),
            grid_rows: s.tracks.clone(),
            grid_areas: Rc::new([]),
            grid_auto_columns: s.auto.clone(),
            grid_auto_rows: s.auto.clone(),
            grid_flow: GridFlow::default(),
            grid_lines: [GridLine::Auto, GridLine::Auto, GridLine::Auto, GridLine::Auto],
            object_fit: ObjectFit::Fill,
            object_position: (Len::Part(0.5), Len::Part(0.5)),
            column_count: None,
            column_width: None,
            column_span: false,
            control: false,
            rule_width: 3.0,
            rule_style: BorderStyle::None,
            rule_color: Color::Current,
            field: None,
            field_lines: None,
            bars: [0.0; 2],
            bar_width: false,
            bar_color: false,
            line_clamp: None,
            custom: Rc::default(),
        })
    }

    /// The style of a box that no element stands for, inside this one.
    pub fn anonymous(&self, display: Display) -> Self {
        let mut own = Self::initial(false);
        for prop in Prop::ALL.iter().filter(|p| p.inherited()) {
            prop.copy(self, &mut own);
        }
        own.custom = self.custom.clone();
        // A line that is not drawn has no width, and `medium` is only what one would have.
        (own.border_width, own.outline_width) = ([0.0; 4], 0.0);
        own.display = display;
        own
    }

    pub fn is_rtl(&self) -> bool {
        self.direction == Direction::Rtl
    }
    /// Whether the box is taken out of the flow.
    pub fn is_placed(&self) -> bool {
        matches!(self.position, Position::Absolute | Position::Fixed)
    }
    pub fn clips(&self) -> bool {
        self.overflow.iter().any(|o| *o != Overflow::Visible)
    }
}
