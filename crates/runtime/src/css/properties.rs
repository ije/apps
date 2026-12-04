use rustc_hash::FxHashMap;
use std::{cell::RefCell, marker::PhantomData, rc::Rc};

#[derive(Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub(crate) struct Prop(u32, PhantomData<*const ()>);

const CUSTOM: u32 = 1 << 31;

macro_rules! props {
    ($($id:ident $name:literal $($inherited:ident)? $($grammar:literal)?,)*) => {
        #[allow(dead_code, non_camel_case_types, clippy::upper_case_acronyms)]
        enum Known { $($id,)* Count }
        #[allow(dead_code)]
        impl Prop {
            $(pub(crate) const $id: Prop = Prop(Known::$id as u32, PhantomData);)*
        }
        const NAMES: [&str; Known::Count as usize] = [$($name,)*];
        const INHERITED: [bool; Known::Count as usize] = [$(props!(@inherited $($inherited)?),)*];
        const GRAMMARS: [Option<&str>; Known::Count as usize] = [$(props!(@grammar $($grammar)?),)*];
    };
    (@inherited inherited) => { true };
    (@inherited) => { false };
    (@grammar $grammar:literal) => { Some($grammar) };
    (@grammar) => { None };
}

fn known(name: &str) -> Option<Prop> {
  static INDEX: std::sync::LazyLock<FxHashMap<&str, u32>> = std::sync::LazyLock::new(|| {
    (0..)
      .zip(NAMES)
      .map(|(index, name)| (name, index))
      .collect()
  });
  if name.starts_with("--") {
    return None;
  }
  INDEX.get(name).map(|&index| Prop(index, PhantomData))
}

// Keep sorted. Only properties that apply have a grammar, which `@supports` and the
// parser check values against.
props! {
    CANVAS_CONTENT "-canvas-content" inherited "fallback|drawable",
    // The `writing-mode` of a box that starts vertical lines. The boxes in it lay out in its turned frame.
    INTERNAL_LINES "-internal-lines",
    // Set by blockification on an out-of-flow box that was inline-level, whose static place is then in its line.
    INTERNAL_STATIC_INLINE "-internal-static-inline",
    MACOS_GLASS "-macos-glass" "none|regular|clear",
    MACOS_GLASS_INTERACTIVE "-macos-glass-interactive" "false|true",
    MACOS_GLASS_TINT_COLOR "-macos-glass-tint-color" "<color>",
    MOZ_OSX_FONT_SMOOTHING "-moz-osx-font-smoothing" inherited "auto|grayscale",
    TERMINAL_BLACK "-terminal-black" inherited "auto|<color>",
    TERMINAL_BLUE "-terminal-blue" inherited "auto|<color>",
    TERMINAL_BRIGHT_BLACK "-terminal-bright-black" inherited "auto|<color>",
    TERMINAL_BRIGHT_BLUE "-terminal-bright-blue" inherited "auto|<color>",
    TERMINAL_BRIGHT_CYAN "-terminal-bright-cyan" inherited "auto|<color>",
    TERMINAL_BRIGHT_GREEN "-terminal-bright-green" inherited "auto|<color>",
    TERMINAL_BRIGHT_MAGENTA "-terminal-bright-magenta" inherited "auto|<color>",
    TERMINAL_BRIGHT_RED "-terminal-bright-red" inherited "auto|<color>",
    TERMINAL_BRIGHT_WHITE "-terminal-bright-white" inherited "auto|<color>",
    TERMINAL_BRIGHT_YELLOW "-terminal-bright-yellow" inherited "auto|<color>",
    TERMINAL_CYAN "-terminal-cyan" inherited "auto|<color>",
    TERMINAL_GREEN "-terminal-green" inherited "auto|<color>",
    TERMINAL_MAGENTA "-terminal-magenta" inherited "auto|<color>",
    TERMINAL_RED "-terminal-red" inherited "auto|<color>",
    TERMINAL_WHITE "-terminal-white" inherited "auto|<color>",
    TERMINAL_YELLOW "-terminal-yellow" inherited "auto|<color>",
    WEBKIT_APP_REGION "-webkit-app-region" inherited "none|drag|no-drag",
    WEBKIT_APPEARANCE "-webkit-appearance",
    WEBKIT_BACKDROP_FILTER "-webkit-backdrop-filter" "none|[blur(|brightness(|contrast(|drop-shadow(|grayscale(|hue-rotate(|invert(|opacity(|saturate(|sepia(|url(]+",
    WEBKIT_BACKGROUND_CLIP "-webkit-background-clip" "[border-box|padding-box|content-box|text]#",
    WEBKIT_BOX_ORIENT "-webkit-box-orient" "horizontal|vertical|inline-axis|block-axis",
    WEBKIT_CLIP_PATH "-webkit-clip-path" "*",
    WEBKIT_FILTER "-webkit-filter" "none|[blur(|brightness(|contrast(|drop-shadow(|grayscale(|hue-rotate(|invert(|opacity(|saturate(|sepia(|url(]+",
    WEBKIT_FONT_SMOOTHING "-webkit-font-smoothing" inherited "auto|none|antialiased|subpixel-antialiased",
    WEBKIT_LINE_CLAMP "-webkit-line-clamp" "none|<integer>",
    WEBKIT_MASK "-webkit-mask" "*",
    WEBKIT_MASK_CLIP "-webkit-mask-clip" "[border-box|padding-box|content-box|border|padding|content]#",
    WEBKIT_MASK_COMPOSITE "-webkit-mask-composite" "[clear|copy|source-over|source-in|source-out|source-atop|destination-over|destination-in|destination-out|destination-atop|xor]#",
    WEBKIT_MASK_IMAGE "-webkit-mask-image" "[none|<image>]#",
    WEBKIT_MASK_POSITION "-webkit-mask-position" "*",
    WEBKIT_MASK_REPEAT "-webkit-mask-repeat" "[repeat|repeat-x|repeat-y|no-repeat|space|round]#",
    WEBKIT_MASK_SIZE "-webkit-mask-size" "*",
    WEBKIT_TAP_HIGHLIGHT_COLOR "-webkit-tap-highlight-color" inherited "<color>",
    WEBKIT_TEXT_FILL_COLOR "-webkit-text-fill-color" inherited "<color>",
    WEBKIT_TEXT_STROKE "-webkit-text-stroke" inherited "[thin|medium|thick|<non-negative-length>|<color>]{1,2}",
    WEBKIT_TEXT_STROKE_COLOR "-webkit-text-stroke-color" inherited "<color>",
    WEBKIT_TEXT_STROKE_WIDTH "-webkit-text-stroke-width" inherited "thin|medium|thick|<non-negative-length>",
    WEBKIT_USER_SELECT "-webkit-user-select" "auto|none|text|all|contain",
    ACCENT_COLOR "accent-color" inherited "auto|<color>",
    ALIGN_CONTENT "align-content" "normal|stretch|baseline|first baseline|space-between|space-around|space-evenly|<place>",
    ALIGN_ITEMS "align-items" "normal|stretch|baseline|first baseline|last baseline|<place>|<place-self>",
    ALIGN_SELF "align-self" "auto|normal|stretch|baseline|first baseline|last baseline|<place>|<place-self>|<place-anchor>",
    ALL "all" "*",
    ANCHOR_NAME "anchor-name" "*",
    ANCHOR_SCOPE "anchor-scope" "*",
    ANIMATION "animation" "*",
    ANIMATION_COMPOSITION "animation-composition" "[replace|add|accumulate]#",
    ANIMATION_DELAY "animation-delay" "[<time>]#",
    ANIMATION_DIRECTION "animation-direction" "[normal|reverse|alternate|alternate-reverse]#",
    ANIMATION_DURATION "animation-duration" "[auto|<time>]#",
    ANIMATION_FILL_MODE "animation-fill-mode" "[none|forwards|backwards|both]#",
    ANIMATION_ITERATION_COUNT "animation-iteration-count" "[infinite|<number>]#",
    ANIMATION_NAME "animation-name" "[none|<custom-ident>|<string>]#",
    ANIMATION_PLAY_STATE "animation-play-state" "[running|paused]#",
    ANIMATION_RANGE "animation-range" "*",
    ANIMATION_RANGE_END "animation-range-end" "*",
    ANIMATION_RANGE_START "animation-range-start" "*",
    ANIMATION_TIMELINE "animation-timeline" "*",
    ANIMATION_TIMING_FUNCTION "animation-timing-function" "[<easing-function>]#",
    APP_REGION "app-region" inherited "none|drag|no-drag",
    APPEARANCE "appearance" "none|auto|system|menulist-button|textfield|button|checkbox|radio|searchfield|textarea|menulist|listbox|meter|progress-bar|push-button|square-button|slider-horizontal|base-select",
    ASPECT_RATIO "aspect-ratio" "*",
    BACKDROP_FILTER "backdrop-filter" "none|[blur(|brightness(|contrast(|drop-shadow(|grayscale(|hue-rotate(|invert(|opacity(|saturate(|sepia(|url(]+",
    BACKFACE_VISIBILITY "backface-visibility" "visible|hidden",
    BACKGROUND "background" "*",
    BACKGROUND_ATTACHMENT "background-attachment" "[scroll|fixed|local]#",
    BACKGROUND_BLEND_MODE "background-blend-mode" "[normal|multiply|screen|overlay|darken|lighten|color-dodge|color-burn|hard-light|soft-light|difference|exclusion|hue|saturation|color|luminosity|plus-lighter]#",
    BACKGROUND_CLIP "background-clip" "[border-box|padding-box|content-box|text]#",
    BACKGROUND_COLOR "background-color" "<color>",
    BACKGROUND_IMAGE "background-image" "[none|<image>]#",
    BACKGROUND_ORIGIN "background-origin" "[border-box|padding-box|content-box]#",
    BACKGROUND_POSITION "background-position" "*",
    BACKGROUND_POSITION_X "background-position-x",
    BACKGROUND_POSITION_Y "background-position-y",
    BACKGROUND_REPEAT "background-repeat" "*",
    BACKGROUND_SIZE "background-size" "*",
    BLOCK_SIZE "block-size" "auto|<non-negative-length-percentage>|<size>",
    BORDER "border" "[thin|medium|thick|<non-negative-length>|none|hidden|dotted|dashed|solid|double|groove|ridge|inset|outset|<color>]{1,3}",
    BORDER_BLOCK "border-block" "[thin|medium|thick|<non-negative-length>|none|hidden|dotted|dashed|solid|double|groove|ridge|inset|outset|<color>]{1,3}",
    BORDER_BLOCK_COLOR "border-block-color" "[<color>]{1,2}",
    BORDER_BLOCK_END "border-block-end" "[thin|medium|thick|<non-negative-length>|none|hidden|dotted|dashed|solid|double|groove|ridge|inset|outset|<color>]{1,3}",
    BORDER_BLOCK_END_COLOR "border-block-end-color" "<color>",
    BORDER_BLOCK_END_STYLE "border-block-end-style" "none|hidden|dotted|dashed|solid|double|groove|ridge|inset|outset",
    BORDER_BLOCK_END_WIDTH "border-block-end-width" "thin|medium|thick|<non-negative-length>",
    BORDER_BLOCK_START "border-block-start" "[thin|medium|thick|<non-negative-length>|none|hidden|dotted|dashed|solid|double|groove|ridge|inset|outset|<color>]{1,3}",
    BORDER_BLOCK_START_COLOR "border-block-start-color" "<color>",
    BORDER_BLOCK_START_STYLE "border-block-start-style" "none|hidden|dotted|dashed|solid|double|groove|ridge|inset|outset",
    BORDER_BLOCK_START_WIDTH "border-block-start-width" "thin|medium|thick|<non-negative-length>",
    BORDER_BLOCK_STYLE "border-block-style" "[none|hidden|dotted|dashed|solid|double|groove|ridge|inset|outset]{1,2}",
    BORDER_BLOCK_WIDTH "border-block-width" "[thin|medium|thick|<non-negative-length>]{1,2}",
    BORDER_BOTTOM "border-bottom" "[thin|medium|thick|<non-negative-length>|none|hidden|dotted|dashed|solid|double|groove|ridge|inset|outset|<color>]{1,3}",
    BORDER_BOTTOM_COLOR "border-bottom-color" "<color>",
    BORDER_BOTTOM_LEFT_RADIUS "border-bottom-left-radius" "[<non-negative-length-percentage>]{1,2}",
    BORDER_BOTTOM_RIGHT_RADIUS "border-bottom-right-radius" "[<non-negative-length-percentage>]{1,2}",
    BORDER_BOTTOM_STYLE "border-bottom-style" "none|hidden|dotted|dashed|solid|double|groove|ridge|inset|outset",
    BORDER_BOTTOM_WIDTH "border-bottom-width" "thin|medium|thick|<non-negative-length>",
    BORDER_COLLAPSE "border-collapse" inherited "separate|collapse",
    BORDER_COLOR "border-color" "[<color>]{1,4}",
    BORDER_END_END_RADIUS "border-end-end-radius" "[<non-negative-length-percentage>]{1,2}",
    BORDER_END_START_RADIUS "border-end-start-radius" "[<non-negative-length-percentage>]{1,2}",
    BORDER_IMAGE "border-image",
    BORDER_IMAGE_OUTSET "border-image-outset",
    BORDER_IMAGE_REPEAT "border-image-repeat",
    BORDER_IMAGE_SLICE "border-image-slice",
    BORDER_IMAGE_SOURCE "border-image-source",
    BORDER_IMAGE_WIDTH "border-image-width",
    BORDER_INLINE "border-inline" "[thin|medium|thick|<non-negative-length>|none|hidden|dotted|dashed|solid|double|groove|ridge|inset|outset|<color>]{1,3}",
    BORDER_INLINE_COLOR "border-inline-color" "[<color>]{1,2}",
    BORDER_INLINE_END "border-inline-end" "[thin|medium|thick|<non-negative-length>|none|hidden|dotted|dashed|solid|double|groove|ridge|inset|outset|<color>]{1,3}",
    BORDER_INLINE_END_COLOR "border-inline-end-color" "<color>",
    BORDER_INLINE_END_STYLE "border-inline-end-style" "none|hidden|dotted|dashed|solid|double|groove|ridge|inset|outset",
    BORDER_INLINE_END_WIDTH "border-inline-end-width" "thin|medium|thick|<non-negative-length>",
    BORDER_INLINE_START "border-inline-start" "[thin|medium|thick|<non-negative-length>|none|hidden|dotted|dashed|solid|double|groove|ridge|inset|outset|<color>]{1,3}",
    BORDER_INLINE_START_COLOR "border-inline-start-color" "<color>",
    BORDER_INLINE_START_STYLE "border-inline-start-style" "none|hidden|dotted|dashed|solid|double|groove|ridge|inset|outset",
    BORDER_INLINE_START_WIDTH "border-inline-start-width" "thin|medium|thick|<non-negative-length>",
    BORDER_INLINE_STYLE "border-inline-style" "[none|hidden|dotted|dashed|solid|double|groove|ridge|inset|outset]{1,2}",
    BORDER_INLINE_WIDTH "border-inline-width" "[thin|medium|thick|<non-negative-length>]{1,2}",
    BORDER_LEFT "border-left" "[thin|medium|thick|<non-negative-length>|none|hidden|dotted|dashed|solid|double|groove|ridge|inset|outset|<color>]{1,3}",
    BORDER_LEFT_COLOR "border-left-color" "<color>",
    BORDER_LEFT_STYLE "border-left-style" "none|hidden|dotted|dashed|solid|double|groove|ridge|inset|outset",
    BORDER_LEFT_WIDTH "border-left-width" "thin|medium|thick|<non-negative-length>",
    BORDER_RADIUS "border-radius" "*",
    BORDER_RIGHT "border-right" "[thin|medium|thick|<non-negative-length>|none|hidden|dotted|dashed|solid|double|groove|ridge|inset|outset|<color>]{1,3}",
    BORDER_RIGHT_COLOR "border-right-color" "<color>",
    BORDER_RIGHT_STYLE "border-right-style" "none|hidden|dotted|dashed|solid|double|groove|ridge|inset|outset",
    BORDER_RIGHT_WIDTH "border-right-width" "thin|medium|thick|<non-negative-length>",
    BORDER_SPACING "border-spacing" inherited "[<non-negative-length>]{1,2}",
    BORDER_START_END_RADIUS "border-start-end-radius" "[<non-negative-length-percentage>]{1,2}",
    BORDER_START_START_RADIUS "border-start-start-radius" "[<non-negative-length-percentage>]{1,2}",
    BORDER_STYLE "border-style" "[none|hidden|dotted|dashed|solid|double|groove|ridge|inset|outset]{1,4}",
    BORDER_TOP "border-top" "[thin|medium|thick|<non-negative-length>|none|hidden|dotted|dashed|solid|double|groove|ridge|inset|outset|<color>]{1,3}",
    BORDER_TOP_COLOR "border-top-color" "<color>",
    BORDER_TOP_LEFT_RADIUS "border-top-left-radius" "[<non-negative-length-percentage>]{1,2}",
    BORDER_TOP_RIGHT_RADIUS "border-top-right-radius" "[<non-negative-length-percentage>]{1,2}",
    BORDER_TOP_STYLE "border-top-style" "none|hidden|dotted|dashed|solid|double|groove|ridge|inset|outset",
    BORDER_TOP_WIDTH "border-top-width" "thin|medium|thick|<non-negative-length>",
    BORDER_WIDTH "border-width" "[thin|medium|thick|<non-negative-length>]{1,4}",
    BOTTOM "bottom" "auto|<length-percentage>",
    BOX_DECORATION_BREAK "box-decoration-break" "slice|clone",
    BOX_SHADOW "box-shadow" "*",
    BOX_SIZING "box-sizing" "content-box|border-box",
    BREAK_AFTER "break-after" "auto|avoid|avoid-page|page|left|right|recto|verso|avoid-column|column",
    BREAK_BEFORE "break-before" "auto|avoid|avoid-page|page|left|right|recto|verso|avoid-column|column",
    BREAK_INSIDE "break-inside" "auto|avoid|avoid-page|avoid-column",
    CAPTION_SIDE "caption-side" inherited "top|bottom",
    CARET_ANIMATION "caret-animation" inherited "auto|manual",
    CARET_COLOR "caret-color" inherited "auto|<color>",
    CARET_SHAPE "caret-shape" inherited "auto|bar|block|underscore",
    CLEAR "clear" "none|left|right|both|inline-start|inline-end",
    CLIP "clip",
    CLIP_PATH "clip-path" "*",
    CLIP_RULE "clip-rule" inherited "nonzero|evenodd",
    COLOR "color" inherited "<color>",
    COLOR_SCHEME "color-scheme" inherited "normal|[light|dark|only]+",
    COLUMN_COUNT "column-count" "auto|<integer>",
    COLUMN_FILL "column-fill" "auto|balance|balance-all",
    COLUMN_GAP "column-gap" "normal|<non-negative-length-percentage>",
    COLUMN_RULE "column-rule" "*",
    COLUMN_RULE_COLOR "column-rule-color" "<color>",
    COLUMN_RULE_STYLE "column-rule-style" "none|hidden|dotted|dashed|solid|double|groove|ridge|inset|outset",
    COLUMN_RULE_WIDTH "column-rule-width" "thin|medium|thick|<non-negative-length>",
    COLUMN_SPAN "column-span" "none|all",
    COLUMN_WIDTH "column-width" "auto|<non-negative-length>",
    COLUMNS "columns" "*",
    CONTAIN "contain" "none|strict|content|[size|inline-size|layout|style|paint]+",
    CONTAIN_INTRINSIC_BLOCK_SIZE "contain-intrinsic-block-size" "*",
    CONTAIN_INTRINSIC_HEIGHT "contain-intrinsic-height" "*",
    CONTAIN_INTRINSIC_INLINE_SIZE "contain-intrinsic-inline-size" "*",
    CONTAIN_INTRINSIC_SIZE "contain-intrinsic-size" "*",
    CONTAIN_INTRINSIC_WIDTH "contain-intrinsic-width" "*",
    CONTAINER "container" "*",
    CONTAINER_NAME "container-name" "none|[<custom-ident>]+",
    CONTAINER_TYPE "container-type" "normal|size|inline-size",
    CONTENT "content" "*",
    CONTENT_VISIBILITY "content-visibility" "visible|auto|hidden",
    CORNER_BOTTOM_LEFT_SHAPE "corner-bottom-left-shape" "<corner-shape>",
    CORNER_BOTTOM_RIGHT_SHAPE "corner-bottom-right-shape" "<corner-shape>",
    CORNER_BOTTOM_SHAPE "corner-bottom-shape" "[<corner-shape>]{1,2}",
    CORNER_END_END_SHAPE "corner-end-end-shape" "<corner-shape>",
    CORNER_END_START_SHAPE "corner-end-start-shape" "<corner-shape>",
    CORNER_LEFT_SHAPE "corner-left-shape" "[<corner-shape>]{1,2}",
    CORNER_RIGHT_SHAPE "corner-right-shape" "[<corner-shape>]{1,2}",
    CORNER_SHAPE "corner-shape" "[<corner-shape>]{1,4}",
    CORNER_START_END_SHAPE "corner-start-end-shape" "<corner-shape>",
    CORNER_START_START_SHAPE "corner-start-start-shape" "<corner-shape>",
    CORNER_TOP_LEFT_SHAPE "corner-top-left-shape" "<corner-shape>",
    CORNER_TOP_RIGHT_SHAPE "corner-top-right-shape" "<corner-shape>",
    CORNER_TOP_SHAPE "corner-top-shape" "[<corner-shape>]{1,2}",
    COUNTER_INCREMENT "counter-increment" "*",
    COUNTER_RESET "counter-reset" "*",
    COUNTER_SET "counter-set" "*",
    CURSOR "cursor" inherited "*",
    CX "cx" "<length-percentage>|<number>",
    CY "cy" "<length-percentage>|<number>",
    DIRECTION "direction" inherited "ltr|rtl",
    DISPLAY "display" "none|block|inline|inline-block|flex|inline-flex|grid|inline-grid|contents|list-item|flow-root|table|inline-table|table-row-group|table-header-group|table-footer-group|table-row|table-cell|table-column-group|table-column|table-caption|ruby|ruby-text|-webkit-box|-webkit-inline-box",
    EMPTY_CELLS "empty-cells" inherited "show|hide",
    FIELD_SIZING "field-sizing" "fixed|content",
    FILL "fill" inherited "*",
    FILL_OPACITY "fill-opacity" inherited "<number>|<percentage>",
    FILL_RULE "fill-rule" inherited "nonzero|evenodd",
    FILTER "filter" "none|[blur(|brightness(|contrast(|drop-shadow(|grayscale(|hue-rotate(|invert(|opacity(|saturate(|sepia(|url(]+",
    FLEX "flex" "none|[<non-negative-number>|content|auto|<length-percentage>|min-content|max-content|fit-content|stretch]{1,3}",
    FLEX_BASIS "flex-basis" "content|auto|<non-negative-length-percentage>|min-content|max-content|fit-content|stretch",
    FLEX_DIRECTION "flex-direction" "row|row-reverse|column|column-reverse",
    FLEX_FLOW "flex-flow" "[row|row-reverse|column|column-reverse|nowrap|wrap|wrap-reverse]+",
    FLEX_GROW "flex-grow" "<non-negative-number>",
    FLEX_SHRINK "flex-shrink" "<non-negative-number>",
    FLEX_WRAP "flex-wrap" "nowrap|wrap|wrap-reverse",
    FLOAT "float" "none|left|right|inline-start|inline-end",
    FLOOD_COLOR "flood-color" "<color>",
    FLOOD_OPACITY "flood-opacity" "<number>|<percentage>",
    FONT "font" "*",
    FONT_DISPLAY "font-display",
    FONT_FAMILY "font-family" inherited "*",
    FONT_FEATURE_SETTINGS "font-feature-settings" inherited "*",
    FONT_KERNING "font-kerning" inherited "auto|normal|none",
    FONT_OPTICAL_SIZING "font-optical-sizing" inherited "auto|none",
    FONT_SIZE "font-size" inherited "xx-small|x-small|small|medium|large|x-large|xx-large|xxx-large|larger|smaller|<non-negative-length-percentage>",
    FONT_SIZE_ADJUST "font-size-adjust" inherited "*",
    FONT_STRETCH "font-stretch" inherited "normal|ultra-condensed|extra-condensed|condensed|semi-condensed|semi-expanded|expanded|extra-expanded|ultra-expanded|<percentage>",
    FONT_STYLE "font-style" inherited "normal|italic|oblique|*",
    FONT_SYNTHESIS "font-synthesis" inherited "*",
    FONT_VARIANT "font-variant" "*",
    FONT_VARIANT_ALTERNATES "font-variant-alternates" inherited "*",
    FONT_VARIANT_CAPS "font-variant-caps" inherited "*",
    FONT_VARIANT_EAST_ASIAN "font-variant-east-asian" inherited "*",
    FONT_VARIANT_LIGATURES "font-variant-ligatures" inherited "*",
    FONT_VARIANT_NUMERIC "font-variant-numeric" inherited "*",
    FONT_VARIANT_POSITION "font-variant-position" inherited "*",
    FONT_VARIATION_SETTINGS "font-variation-settings" inherited "*",
    FONT_WEIGHT "font-weight" inherited "normal|bold|bolder|lighter|<number>",
    FORCED_COLOR_ADJUST "forced-color-adjust" inherited,
    GAP "gap" "[normal|<non-negative-length-percentage>]{1,2}",
    GRID "grid" "*",
    GRID_AREA "grid-area" "*",
    GRID_AUTO_COLUMNS "grid-auto-columns" "*",
    GRID_AUTO_FLOW "grid-auto-flow" "[row|column|dense]+",
    GRID_AUTO_ROWS "grid-auto-rows" "*",
    GRID_COLUMN "grid-column" "*",
    GRID_COLUMN_END "grid-column-end" "*",
    GRID_COLUMN_GAP "grid-column-gap" "normal|<non-negative-length-percentage>",
    GRID_COLUMN_START "grid-column-start" "*",
    GRID_GAP "grid-gap" "[normal|<non-negative-length-percentage>]{1,2}",
    GRID_ROW "grid-row" "*",
    GRID_ROW_END "grid-row-end" "*",
    GRID_ROW_GAP "grid-row-gap" "normal|<non-negative-length-percentage>",
    GRID_ROW_START "grid-row-start" "*",
    GRID_TEMPLATE "grid-template" "*",
    GRID_TEMPLATE_AREAS "grid-template-areas" "*",
    GRID_TEMPLATE_COLUMNS "grid-template-columns" "*",
    GRID_TEMPLATE_ROWS "grid-template-rows" "*",
    HEIGHT "height" "auto|<non-negative-length-percentage>|<size>",
    HYPHENATE_CHARACTER "hyphenate-character" inherited "auto|<string>",
    HYPHENS "hyphens" inherited "none|manual|auto",
    IMAGE_RENDERING "image-rendering" inherited "auto|smooth|high-quality|pixelated|crisp-edges|optimizespeed|optimizequality|-webkit-optimize-contrast",
    INLINE_SIZE "inline-size" "auto|<non-negative-length-percentage>|<size>",
    INSET "inset" "[auto|<length-percentage>]{1,4}",
    INSET_BLOCK "inset-block" "[auto|<length-percentage>]{1,2}",
    INSET_BLOCK_END "inset-block-end" "auto|<length-percentage>",
    INSET_BLOCK_START "inset-block-start" "auto|<length-percentage>",
    INSET_INLINE "inset-inline" "[auto|<length-percentage>]{1,2}",
    INSET_INLINE_END "inset-inline-end" "auto|<length-percentage>",
    INSET_INLINE_START "inset-inline-start" "auto|<length-percentage>",
    INTERPOLATE_SIZE "interpolate-size" inherited "numeric-only|allow-keywords",
    ISOLATION "isolation" "auto|isolate",
    JUSTIFY_CONTENT "justify-content" "normal|stretch|space-between|space-around|space-evenly|<place>|<place-side>",
    JUSTIFY_ITEMS "justify-items" "normal|stretch|baseline|first baseline|last baseline|<place>|<place-self>|<place-side>|legacy|legacy left|legacy right|legacy center|left legacy|right legacy|center legacy",
    JUSTIFY_SELF "justify-self" "auto|normal|stretch|baseline|first baseline|last baseline|<place>|<place-self>|<place-side>|<place-anchor>",
    LEFT "left" "auto|<length-percentage>",
    LETTER_SPACING "letter-spacing" inherited "normal|<length-percentage>",
    LIGHTING_COLOR "lighting-color" "<color>",
    LINE_BREAK "line-break" inherited,
    LINE_CLAMP "line-clamp" "none|<integer>|*",
    LINE_HEIGHT "line-height" inherited "normal|<non-negative-number>|<non-negative-length-percentage>",
    LIST_STYLE "list-style" "*",
    LIST_STYLE_IMAGE "list-style-image" inherited "none",
    LIST_STYLE_POSITION "list-style-position" inherited "inside|outside",
    LIST_STYLE_TYPE "list-style-type" inherited "*",
    MARGIN "margin" "[auto|<length-percentage>]{1,4}",
    MARGIN_BLOCK "margin-block" "[auto|<length-percentage>]{1,2}",
    MARGIN_BLOCK_END "margin-block-end" "auto|<length-percentage>",
    MARGIN_BLOCK_START "margin-block-start" "auto|<length-percentage>",
    MARGIN_BOTTOM "margin-bottom" "auto|<length-percentage>",
    MARGIN_INLINE "margin-inline" "[auto|<length-percentage>]{1,2}",
    MARGIN_INLINE_END "margin-inline-end" "auto|<length-percentage>",
    MARGIN_INLINE_START "margin-inline-start" "auto|<length-percentage>",
    MARGIN_LEFT "margin-left" "auto|<length-percentage>",
    MARGIN_RIGHT "margin-right" "auto|<length-percentage>",
    MARGIN_TOP "margin-top" "auto|<length-percentage>",
    MARGIN_TRIM "margin-trim" "none|block|block-start|block-end",
    MARKER "marker" inherited,
    MASK "mask" "*",
    MASK_CLIP "mask-clip" "[border-box|padding-box|content-box|fill-box|stroke-box|view-box|no-clip]#",
    MASK_COMPOSITE "mask-composite" "[add|subtract|intersect|exclude]#",
    MASK_IMAGE "mask-image" "[none|<image>]#",
    MASK_MODE "mask-mode" "[alpha|luminance|match-source]#",
    MASK_ORIGIN "mask-origin" "[border-box|padding-box|content-box|fill-box|stroke-box|view-box]#",
    MASK_POSITION "mask-position" "*",
    MASK_REPEAT "mask-repeat" "*",
    MASK_SIZE "mask-size" "*",
    MASK_TYPE "mask-type" "luminance|alpha",
    MAX_BLOCK_SIZE "max-block-size" "none|<non-negative-length-percentage>|<size>",
    MAX_HEIGHT "max-height" "none|<non-negative-length-percentage>|<size>",
    MAX_INLINE_SIZE "max-inline-size" "none|<non-negative-length-percentage>|<size>",
    MAX_WIDTH "max-width" "none|<non-negative-length-percentage>|<size>",
    MIN_BLOCK_SIZE "min-block-size" "auto|<non-negative-length-percentage>|<size>",
    MIN_HEIGHT "min-height" "auto|<non-negative-length-percentage>|<size>",
    MIN_INLINE_SIZE "min-inline-size" "auto|<non-negative-length-percentage>|<size>",
    MIN_WIDTH "min-width" "auto|<non-negative-length-percentage>|<size>",
    MIX_BLEND_MODE "mix-blend-mode" "[normal|multiply|screen|overlay|darken|lighten|color-dodge|color-burn|hard-light|soft-light|difference|exclusion|hue|saturation|color|luminosity|plus-lighter]#",
    OBJECT_FIT "object-fit" "fill|contain|cover|none|scale-down",
    OBJECT_POSITION "object-position" "*",
    OFFSET "offset" "*",
    OFFSET_ANCHOR "offset-anchor" "*",
    OFFSET_DISTANCE "offset-distance" "<length-percentage>",
    OFFSET_PATH "offset-path" "*",
    OFFSET_POSITION "offset-position" "*",
    OFFSET_ROTATE "offset-rotate" "*",
    OPACITY "opacity" "<number>|<percentage>",
    ORDER "order" "<integer>",
    ORPHANS "orphans" inherited "<integer>",
    OUTLINE "outline" "[thin|medium|thick|<non-negative-length>|auto|none|hidden|dotted|dashed|solid|double|groove|ridge|inset|outset|<color>]{1,3}",
    OUTLINE_COLOR "outline-color" "auto|<color>",
    OUTLINE_OFFSET "outline-offset" "<length>",
    OUTLINE_STYLE "outline-style" "auto|none|hidden|dotted|dashed|solid|double|groove|ridge|inset|outset",
    OUTLINE_WIDTH "outline-width" "thin|medium|thick|<non-negative-length>",
    OVERFLOW "overflow" "[visible|hidden|clip|scroll|auto|overlay]{1,2}",
    OVERFLOW_ANCHOR "overflow-anchor" "auto|none",
    OVERFLOW_CLIP_MARGIN "overflow-clip-margin" "[content-box|padding-box|border-box|<length>]{1,2}",
    OVERFLOW_WRAP "overflow-wrap" inherited "normal|break-word|anywhere",
    OVERFLOW_X "overflow-x" "visible|hidden|clip|scroll|auto|overlay",
    OVERFLOW_Y "overflow-y" "visible|hidden|clip|scroll|auto|overlay",
    OVERLAY "overlay" "none|auto",
    OVERSCROLL_BEHAVIOR "overscroll-behavior" "[auto|contain|none]{1,2}",
    OVERSCROLL_BEHAVIOR_BLOCK "overscroll-behavior-block" "auto|contain|none",
    OVERSCROLL_BEHAVIOR_INLINE "overscroll-behavior-inline" "auto|contain|none",
    OVERSCROLL_BEHAVIOR_X "overscroll-behavior-x" "auto|contain|none",
    OVERSCROLL_BEHAVIOR_Y "overscroll-behavior-y" "auto|contain|none",
    PADDING "padding" "[<non-negative-length-percentage>]{1,4}",
    PADDING_BLOCK "padding-block" "[<non-negative-length-percentage>]{1,2}",
    PADDING_BLOCK_END "padding-block-end" "<non-negative-length-percentage>",
    PADDING_BLOCK_START "padding-block-start" "<non-negative-length-percentage>",
    PADDING_BOTTOM "padding-bottom" "<non-negative-length-percentage>",
    PADDING_INLINE "padding-inline" "[<non-negative-length-percentage>]{1,2}",
    PADDING_INLINE_END "padding-inline-end" "<non-negative-length-percentage>",
    PADDING_INLINE_START "padding-inline-start" "<non-negative-length-percentage>",
    PADDING_LEFT "padding-left" "<non-negative-length-percentage>",
    PADDING_RIGHT "padding-right" "<non-negative-length-percentage>",
    PADDING_TOP "padding-top" "<non-negative-length-percentage>",
    PAGE_BREAK_AFTER "page-break-after" "auto|always|avoid|left|right",
    PAGE_BREAK_BEFORE "page-break-before" "auto|always|avoid|left|right",
    PAGE_BREAK_INSIDE "page-break-inside" "auto|avoid",
    PAINT_ORDER "paint-order" inherited "normal|[fill|stroke|markers]+",
    PERSPECTIVE "perspective" "none|<non-negative-length>",
    PERSPECTIVE_ORIGIN "perspective-origin" "*",
    PLACE_CONTENT "place-content" "[normal|stretch|baseline|first|last|center|start|end|self-start|self-end|flex-start|flex-end|left|right|safe|unsafe|space-between|space-around|space-evenly|legacy|auto]+",
    PLACE_ITEMS "place-items" "[normal|stretch|baseline|first|last|center|start|end|self-start|self-end|flex-start|flex-end|left|right|safe|unsafe|space-between|space-around|space-evenly|legacy|auto]+",
    PLACE_SELF "place-self" "[normal|stretch|baseline|first|last|center|start|end|self-start|self-end|flex-start|flex-end|left|right|safe|unsafe|space-between|space-around|space-evenly|legacy|auto|anchor-center]+",
    POINTER_EVENTS "pointer-events" inherited "auto|none|visiblepainted|visiblefill|visiblestroke|visible|painted|fill|stroke|all",
    POSITION "position" "static|relative|absolute|fixed|sticky",
    POSITION_ANCHOR "position-anchor" "*",
    POSITION_AREA "position-area" "*",
    POSITION_TRY "position-try" "*",
    POSITION_TRY_FALLBACKS "position-try-fallbacks" "*",
    POSITION_TRY_ORDER "position-try-order" "*",
    POSITION_VISIBILITY "position-visibility" "*",
    PRINT_COLOR_ADJUST "print-color-adjust" inherited,
    QUOTES "quotes" inherited "*",
    R "r" "<length-percentage>|<number>",
    RESIZE "resize" "none|both|horizontal|vertical|block|inline",
    RIGHT "right" "auto|<length-percentage>",
    ROTATE "rotate" "*",
    ROW_GAP "row-gap" "normal|<non-negative-length-percentage>",
    RX "rx" "auto|<length-percentage>|<number>",
    RY "ry" "auto|<length-percentage>|<number>",
    SCALE "scale" "*",
    SCROLL_BEHAVIOR "scroll-behavior" "auto|smooth",
    SCROLL_MARGIN "scroll-margin" "[<length>]{1,4}",
    SCROLL_MARGIN_BLOCK "scroll-margin-block" "[<length>]{1,2}",
    SCROLL_MARGIN_BLOCK_END "scroll-margin-block-end" "<length>",
    SCROLL_MARGIN_BLOCK_START "scroll-margin-block-start" "<length>",
    SCROLL_MARGIN_BOTTOM "scroll-margin-bottom" "<length>",
    SCROLL_MARGIN_INLINE "scroll-margin-inline" "[<length>]{1,2}",
    SCROLL_MARGIN_INLINE_END "scroll-margin-inline-end" "<length>",
    SCROLL_MARGIN_INLINE_START "scroll-margin-inline-start" "<length>",
    SCROLL_MARGIN_LEFT "scroll-margin-left" "<length>",
    SCROLL_MARGIN_RIGHT "scroll-margin-right" "<length>",
    SCROLL_MARGIN_TOP "scroll-margin-top" "<length>",
    SCROLL_PADDING "scroll-padding" "[auto|<non-negative-length-percentage>]{1,4}",
    SCROLL_PADDING_BLOCK "scroll-padding-block" "[auto|<non-negative-length-percentage>]{1,2}",
    SCROLL_PADDING_BLOCK_END "scroll-padding-block-end" "auto|<non-negative-length-percentage>",
    SCROLL_PADDING_BLOCK_START "scroll-padding-block-start" "auto|<non-negative-length-percentage>",
    SCROLL_PADDING_BOTTOM "scroll-padding-bottom" "auto|<non-negative-length-percentage>",
    SCROLL_PADDING_INLINE "scroll-padding-inline" "[auto|<non-negative-length-percentage>]{1,2}",
    SCROLL_PADDING_INLINE_END "scroll-padding-inline-end" "auto|<non-negative-length-percentage>",
    SCROLL_PADDING_INLINE_START "scroll-padding-inline-start" "auto|<non-negative-length-percentage>",
    SCROLL_PADDING_LEFT "scroll-padding-left" "auto|<non-negative-length-percentage>",
    SCROLL_PADDING_RIGHT "scroll-padding-right" "auto|<non-negative-length-percentage>",
    SCROLL_PADDING_TOP "scroll-padding-top" "auto|<non-negative-length-percentage>",
    SCROLL_SNAP_ALIGN "scroll-snap-align" "[none|start|center|end]{1,2}",
    SCROLL_SNAP_STOP "scroll-snap-stop" "normal|always",
    SCROLL_SNAP_TYPE "scroll-snap-type" "none|[x|y|block|inline|both|mandatory|proximity]{1,2}",
    SCROLL_TIMELINE "scroll-timeline" "*",
    SCROLL_TIMELINE_AXIS "scroll-timeline-axis" "*",
    SCROLL_TIMELINE_NAME "scroll-timeline-name" "*",
    SCROLLBAR_COLOR "scrollbar-color" inherited "auto|[<color>]+",
    SCROLLBAR_GUTTER "scrollbar-gutter" "auto|stable|[stable|both-edges]+",
    SCROLLBAR_WIDTH "scrollbar-width" "auto|thin|none",
    SHAPE_MARGIN "shape-margin" "<non-negative-length-percentage>",
    SHAPE_OUTSIDE "shape-outside" "none|<shape-outside>",
    SHAPE_RENDERING "shape-rendering" inherited "auto|optimizespeed|crispedges|geometricprecision",
    SPEAK "speak" inherited,
    STOP_COLOR "stop-color" "<color>",
    STOP_OPACITY "stop-opacity" "<number>|<percentage>",
    STROKE "stroke" inherited "*",
    STROKE_DASHARRAY "stroke-dasharray" inherited "*",
    STROKE_DASHOFFSET "stroke-dashoffset" inherited "<length-percentage>|<number>",
    STROKE_LINECAP "stroke-linecap" inherited "butt|round|square",
    STROKE_LINEJOIN "stroke-linejoin" inherited "miter|round|bevel|miter-clip|arcs",
    STROKE_MITERLIMIT "stroke-miterlimit" inherited "<number>",
    STROKE_OPACITY "stroke-opacity" inherited "<number>|<percentage>",
    STROKE_WIDTH "stroke-width" inherited "<length-percentage>|<number>",
    TAB_SIZE "tab-size" inherited "<non-negative-number>|<non-negative-length-percentage>",
    TABLE_LAYOUT "table-layout" "auto|fixed",
    TEXT_ALIGN "text-align" inherited "start|end|left|right|center|justify|match-parent|-webkit-left|-webkit-right|-webkit-center",
    TEXT_ALIGN_LAST "text-align-last" inherited "auto|start|end|left|right|center|justify",
    TEXT_ANCHOR "text-anchor" inherited "start|middle|end",
    TEXT_BOX "text-box" "*",
    TEXT_BOX_EDGE "text-box-edge" inherited "*",
    TEXT_BOX_TRIM "text-box-trim" "none|trim-start|trim-end|trim-both",
    TEXT_DECORATION "text-decoration" "*",
    TEXT_DECORATION_COLOR "text-decoration-color" inherited "<color>",
    TEXT_DECORATION_LINE "text-decoration-line" inherited "none|[underline|overline|line-through|blink]+",
    TEXT_DECORATION_SKIP_INK "text-decoration-skip-ink" inherited "auto|none",
    TEXT_DECORATION_STYLE "text-decoration-style" inherited "solid|double|dotted|dashed|wavy",
    TEXT_DECORATION_THICKNESS "text-decoration-thickness" inherited "auto|from-font|<length-percentage>",
    TEXT_EMPHASIS "text-emphasis" "*",
    TEXT_EMPHASIS_COLOR "text-emphasis-color" inherited "<color>",
    TEXT_EMPHASIS_POSITION "text-emphasis-position" inherited "*",
    TEXT_EMPHASIS_STYLE "text-emphasis-style" inherited "*",
    TEXT_INDENT "text-indent" inherited "*",
    TEXT_ORIENTATION "text-orientation" inherited,
    TEXT_OVERFLOW "text-overflow" "clip|ellipsis",
    TEXT_RENDERING "text-rendering" inherited "auto|optimizespeed|optimizelegibility|geometricprecision",
    TEXT_SHADOW "text-shadow" inherited "*",
    TEXT_SIZE_ADJUST "text-size-adjust" inherited,
    TEXT_TRANSFORM "text-transform" inherited "none|capitalize|uppercase|lowercase|full-width|full-size-kana",
    TEXT_UNDERLINE_OFFSET "text-underline-offset" inherited "auto|<length-percentage>",
    TEXT_UNDERLINE_POSITION "text-underline-position" inherited "*",
    TEXT_WRAP "text-wrap" inherited "[wrap|nowrap|balance|pretty|stable|auto]+",
    TEXT_WRAP_MODE "text-wrap-mode" inherited,
    TEXT_WRAP_STYLE "text-wrap-style" inherited,
    TIMELINE_SCOPE "timeline-scope" "*",
    TOP "top" "auto|<length-percentage>",
    TOUCH_ACTION "touch-action",
    TRANSFORM "transform" "none|[matrix(|matrix3d(|translate(|translate3d(|translatex(|translatey(|translatez(|scale(|scale3d(|scalex(|scaley(|scalez(|rotate(|rotate3d(|rotatex(|rotatey(|rotatez(|skew(|skewx(|skewy(|perspective(]+",
    TRANSFORM_BOX "transform-box" "content-box|border-box|fill-box|stroke-box|view-box",
    TRANSFORM_ORIGIN "transform-origin" "*",
    TRANSFORM_STYLE "transform-style" "flat|preserve-3d",
    TRANSITION "transition" "*",
    TRANSITION_BEHAVIOR "transition-behavior" "[normal|allow-discrete]#",
    TRANSITION_DELAY "transition-delay" "[<time>]#",
    TRANSITION_DURATION "transition-duration" "[<time>]#",
    TRANSITION_PROPERTY "transition-property" "*",
    TRANSITION_TIMING_FUNCTION "transition-timing-function" "[<easing-function>]#",
    TRANSLATE "translate" "*",
    UNICODE_BIDI "unicode-bidi" "normal|embed|isolate|bidi-override|isolate-override|plaintext",
    USER_SELECT "user-select" "auto|none|text|all|contain",
    VECTOR_EFFECT "vector-effect" "none|non-scaling-stroke",
    VERTICAL_ALIGN "vertical-align" "baseline|sub|super|text-top|text-bottom|middle|top|bottom|-webkit-baseline-middle|<length-percentage>",
    VIEW_TIMELINE "view-timeline" "*",
    VIEW_TIMELINE_AXIS "view-timeline-axis" "*",
    VIEW_TIMELINE_INSET "view-timeline-inset" "*",
    VIEW_TIMELINE_NAME "view-timeline-name" "*",
    VIEW_TRANSITION_CLASS "view-transition-class" "none|<custom-ident>+",
    VIEW_TRANSITION_NAME "view-transition-name" "none|match-element|<custom-ident>",
    VISIBILITY "visibility" inherited "visible|hidden|collapse",
    WHITE_SPACE "white-space" inherited "normal|pre|nowrap|pre-wrap|pre-line|break-spaces",
    WHITE_SPACE_COLLAPSE "white-space-collapse" inherited,
    WIDOWS "widows" inherited "<integer>",
    WIDTH "width" "auto|<non-negative-length-percentage>|<size>",
    WILL_CHANGE "will-change" "*",
    WORD_BREAK "word-break" inherited "normal|break-all|break-word|keep-all",
    WORD_SPACING "word-spacing" inherited "normal|<length>",
    WORD_WRAP "word-wrap" inherited "normal|break-word|anywhere",
    WRITING_MODE "writing-mode" inherited "horizontal-tb|vertical-rl|vertical-lr|sideways-rl|sideways-lr",
    X "x" "<length-percentage>|<number>",
    Y "y" "<length-percentage>|<number>",
    Z_INDEX "z-index" "auto|<integer>",
    ZOOM "zoom" "normal|<non-negative-number>|<non-negative-percentage>",
}

thread_local! {
    // Interned names never free. Accept only app CSS names and inline custom properties. Reject other unknown
    // inline names.
    static INTERNED: RefCell<(Vec<&'static str>, FxHashMap<&'static str, Prop>)> = Default::default();
}

impl Prop {
  pub(crate) fn new(name: &str) -> Self {
    known(name).unwrap_or_else(|| {
      INTERNED.with(|interned| {
        let (names, ids) = &mut *interned.borrow_mut();
        if let Some(&prop) = ids.get(name) {
          return prop;
        }
        // Share leaked names across threads even though property IDs are thread-local.
        static LEAKED: std::sync::Mutex<rustc_hash::FxHashSet<&'static str>> =
          std::sync::Mutex::new(rustc_hash::FxHashSet::with_hasher(
            rustc_hash::FxBuildHasher,
          ));
        let name: &'static str = {
          let mut leaked = LEAKED
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
          match leaked.get(name) {
            Some(&name) => name,
            None => {
              let name: &'static str = Box::leak(name.into());
              leaked.insert(name);
              name
            }
          }
        };
        let index = names.len() as u32;
        let prop = Prop(
          if name.starts_with("--") {
            CUSTOM | index
          } else {
            NAMES.len() as u32 + index
          },
          PhantomData,
        );
        names.push(name);
        ids.insert(name, prop);
        prop
      })
    })
  }

  pub(crate) fn find(name: &str) -> Option<Self> {
    known(name).or_else(|| INTERNED.with(|interned| interned.borrow().1.get(name).copied()))
  }

  pub(crate) fn name(self) -> &'static str {
    match NAMES.get(self.0 as usize) {
      Some(name) => name,
      None => INTERNED.with(|interned| {
        interned.borrow().0[(if self.is_custom() {
          self.0 & !CUSTOM
        } else {
          self.0 - NAMES.len() as u32
        }) as usize]
      }),
    }
  }

  pub(crate) fn is_custom(self) -> bool {
    self.0 & CUSTOM != 0
  }

  pub(crate) fn is_known(self) -> bool {
    (self.0 as usize) < NAMES.len()
  }

  pub(crate) fn index(self) -> Option<usize> {
    self.is_known().then_some(self.0 as usize)
  }

  // The standard property that Chrome also takes under this `-webkit-` name.
  pub(crate) fn unprefixed(name: &str) -> Option<&str> {
    const ALIASES: &str = "hyphenate-character align-content align-items align-self background-origin background-size animation animation-delay animation-direction animation-duration animation-fill-mode animation-iteration-count animation-name animation-play-state animation-timing-function appearance backface-visibility border-bottom-left-radius border-bottom-right-radius border-radius border-top-left-radius border-top-right-radius box-shadow box-sizing clip-path column-count column-gap column-rule column-rule-color column-rule-style column-rule-width column-span column-width columns filter flex flex-basis flex-direction flex-flow flex-grow flex-shrink flex-wrap justify-content mask mask-image mask-origin mask-position mask-repeat mask-size order perspective perspective-origin text-emphasis text-emphasis-color text-emphasis-position text-emphasis-style transform transform-origin transform-style transition transition-delay transition-duration transition-property transition-timing-function user-select";
    let base = name.strip_prefix("-webkit-")?;
    ALIASES
      .split(' ')
      .any(|alias| alias == base)
      .then_some(base)
      .filter(|base| Self::find(base).is_some_and(Self::is_known))
  }

  pub(crate) fn names() -> &'static [&'static str] {
    &NAMES
  }

  pub(crate) fn inherited(self) -> bool {
    INHERITED.get(self.0 as usize).copied().unwrap_or(false)
  }

  pub(crate) fn grammar(self) -> Option<&'static str> {
    GRAMMARS.get(self.0 as usize).copied().flatten()
  }
}

impl std::fmt::Debug for Prop {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.write_str(self.name())
  }
}

pub(crate) type Vars = Rc<Vec<(Prop, Rc<str>)>>;

const WORDS: usize = (Known::Count as usize).div_ceil(64);

// A set of known properties, as bits.
pub(crate) struct PropSet([u64; WORDS]);

impl PropSet {
  pub(crate) const fn new(props: &[Prop]) -> Self {
    let mut bits = [0; WORDS];
    let mut at = 0;
    while at < props.len() {
      let id = props[at].0 as usize;
      bits[id / 64] |= 1 << (id % 64);
      at += 1;
    }
    Self(bits)
  }

  pub(crate) fn contains(&self, prop: Prop) -> bool {
    let id = prop.0 as usize;
    self
      .0
      .get(id / 64)
      .is_some_and(|word| word >> (id % 64) & 1 == 1)
  }
}

macro_rules! keywords {
  ($name:ident { $($variant:ident => $text:literal),+ $(,)? }) => {
    #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
    pub(crate) enum $name {
      $($variant,)+
      Other,
    }

    impl $name {
      fn parse(text: &str) -> Self {
        match text {
          $($text => Self::$variant,)+
          _ => Self::Other,
        }
      }

      pub(crate) fn as_str(self) -> &'static str {
        match self {
          $(Self::$variant => $text,)+
          Self::Other => "",
        }
      }
    }
  };
}

keywords!(Display {
  None => "none", Contents => "contents", Block => "block", Inline => "inline",
  InlineBlock => "inline-block", Flex => "flex", InlineFlex => "inline-flex",
  Grid => "grid", InlineGrid => "inline-grid", ListItem => "list-item", FlowRoot => "flow-root",
  Table => "table", InlineTable => "inline-table", TableRowGroup => "table-row-group",
  TableHeaderGroup => "table-header-group", TableFooterGroup => "table-footer-group",
  TableRow => "table-row", TableCell => "table-cell", TableColumnGroup => "table-column-group",
  TableColumn => "table-column", TableCaption => "table-caption", Ruby => "ruby", RubyText => "ruby-text",
  WebkitBox => "-webkit-box", WebkitInlineBox => "-webkit-inline-box",
});

impl Display {
  pub(crate) fn is_inline(self) -> bool {
    self == Self::Inline || self.is_inline_box()
  }

  pub(crate) fn is_inline_box(self) -> bool {
    matches!(
      self,
      Self::InlineBlock | Self::InlineFlex | Self::InlineGrid | Self::InlineTable
    )
  }

  pub(crate) fn is_flex(self) -> bool {
    matches!(self, Self::Flex | Self::InlineFlex)
  }

  pub(crate) fn is_grid(self) -> bool {
    matches!(self, Self::Grid | Self::InlineGrid)
  }

  pub(crate) fn is_table(self) -> bool {
    matches!(
      self,
      Self::Table
        | Self::TableRowGroup
        | Self::TableHeaderGroup
        | Self::TableFooterGroup
        | Self::TableRow
        | Self::TableCell
        | Self::TableColumnGroup
        | Self::TableColumn
        | Self::TableCaption
    )
  }
}

keywords!(Position {
  Static => "static", Relative => "relative", Absolute => "absolute", Fixed => "fixed", Sticky => "sticky",
});

impl Position {
  pub(crate) fn is_absolute(self) -> bool {
    matches!(self, Self::Absolute | Self::Fixed)
  }
}

keywords!(Overflow {
  Visible => "visible", Hidden => "hidden", Clip => "clip", Scroll => "scroll", Auto => "auto", Overlay => "overlay",
});

#[derive(Clone, Copy, Default, PartialEq, Eq, Hash)]
struct Keywords {
  display: Option<Display>,
  position: Option<Position>,
  overflow: [Option<Overflow>; 2],
}

impl Keywords {
  fn set(&mut self, prop: Prop, value: Option<&str>) {
    match prop {
      Prop::DISPLAY => self.display = value.map(Display::parse),
      Prop::POSITION => self.position = value.map(Position::parse),
      Prop::OVERFLOW_X => self.overflow[0] = value.map(Overflow::parse),
      Prop::OVERFLOW_Y => self.overflow[1] = value.map(Overflow::parse),
      _ => {}
    }
  }
}

#[derive(Clone, Default, PartialEq, Eq, Hash)]
pub struct Style {
  keywords: Keywords,
  entries: Vec<(Prop, Rc<str>)>,
  vars: Vars,
  known: [u64; WORDS],
  before: [u16; WORDS],
  // The properties of `CURRENT` whose value is `currentcolor`, stored as the color.
  current: u16,
}

// Color properties that store `currentcolor` as the color, so `inherit` must know the keyword.
const CURRENT: [Prop; 11] = [
  Prop::BORDER_TOP_COLOR,
  Prop::BORDER_RIGHT_COLOR,
  Prop::BORDER_BOTTOM_COLOR,
  Prop::BORDER_LEFT_COLOR,
  Prop::OUTLINE_COLOR,
  Prop::TEXT_DECORATION_COLOR,
  Prop::COLUMN_RULE_COLOR,
  Prop::BACKGROUND_COLOR,
  Prop::FLOOD_COLOR,
  Prop::LIGHTING_COLOR,
  Prop::STOP_COLOR,
];

fn current_bit(prop: Prop) -> u16 {
  CURRENT
    .iter()
    .position(|&known| known == prop)
    .map_or(0, |index| 1 << index)
}

impl Style {
  pub(crate) fn new() -> Self {
    Self::default()
  }

  pub(crate) fn display(&self) -> Option<Display> {
    self.keywords.display
  }

  pub(crate) fn position(&self) -> Option<Position> {
    self.keywords.position
  }

  pub(crate) fn overflow_x(&self) -> Option<Overflow> {
    self.keywords.overflow[0]
  }

  pub(crate) fn overflow_y(&self) -> Option<Overflow> {
    self.keywords.overflow[1]
  }

  pub(crate) fn overflow(&self) -> [Option<Overflow>; 2] {
    self.keywords.overflow
  }

  fn entry_index(&self, prop: Prop) -> Result<usize, usize> {
    let id = prop.0 as usize;
    if prop.is_custom() {
      return self.vars.binary_search_by_key(&prop, |entry| entry.0);
    }
    if id >= NAMES.len() {
      return self.entries.binary_search_by_key(&prop, |entry| entry.0);
    }
    let (word, bit) = (id / 64, id % 64);
    let index =
      self.before[word] as usize + (self.known[word] & ((1 << bit) - 1)).count_ones() as usize;
    if self.known[word] >> bit & 1 == 1 {
      Ok(index)
    } else {
      Err(index)
    }
  }

  fn count(&mut self, prop: Prop, delta: i16) {
    let id = prop.0 as usize;
    if id < NAMES.len() {
      self.known[id / 64] ^= 1 << (id % 64);
      for before in &mut self.before[id / 64 + 1..] {
        *before = before.wrapping_add_signed(delta);
      }
    }
  }

  fn index(&mut self) {
    self.known = [0; WORDS];
    for (prop, _) in &self.entries {
      if let Some(word) = self.known.get_mut(prop.0 as usize / 64)
        && (prop.0 as usize) < NAMES.len()
      {
        *word |= 1 << (prop.0 % 64);
      }
    }
    let mut count = 0;
    for (before, word) in self.before.iter_mut().zip(self.known) {
      *before = count;
      count += word.count_ones() as u16;
    }
  }

  pub(crate) fn get(&self, prop: Prop) -> Option<&str> {
    self.value(prop).map(|value| &**value)
  }

  pub(crate) fn value(&self, prop: Prop) -> Option<&Rc<str>> {
    let index = self.entry_index(prop).ok()?;
    Some(if prop.is_custom() {
      &self.vars[index].1
    } else {
      &self.entries[index].1
    })
  }

  // Whether a property of `set` has another value, or is set in one style only.
  pub(crate) fn differs_in(&self, other: &Self, set: &PropSet) -> bool {
    for word in 0..WORDS {
      let mine = self.known[word] & set.0[word];
      if mine != other.known[word] & set.0[word] {
        return true;
      }
      let mut bits = mine;
      while bits != 0 {
        let below = (1u64 << bits.trailing_zeros()) - 1;
        bits &= bits - 1;
        let at = |style: &Self| {
          style.before[word] as usize + (style.known[word] & below).count_ones() as usize
        };
        if self.entries[at(self)].1 != other.entries[at(other)].1 {
          return true;
        }
      }
    }
    false
  }

  pub(crate) fn values_in<'a>(&'a self, set: &'a PropSet) -> impl Iterator<Item = &'a str> + 'a {
    (0..WORDS).flat_map(move |word| {
      let mut bits = self.known[word] & set.0[word];
      std::iter::from_fn(move || {
        let below = (1u64 << (bits != 0).then(|| bits.trailing_zeros())?) - 1;
        bits &= bits - 1;
        let at = self.before[word] as usize + (self.known[word] & below).count_ones() as usize;
        Some(&*self.entries[at].1)
      })
    })
  }

  pub(crate) fn contains(&self, prop: Prop) -> bool {
    self.entry_index(prop).is_ok()
  }

  pub(crate) fn current(&self, prop: Prop) -> bool {
    self.current & current_bit(prop) != 0
  }

  // `currentcolor` that `value` stands for, or else another value.
  pub(crate) fn insert_current(&mut self, prop: Prop, value: Rc<str>) {
    self.insert(prop, value);
    self.current |= current_bit(prop);
  }

  pub(crate) fn insert(&mut self, prop: Prop, value: impl Into<Rc<str>>) {
    if self.current != 0 {
      self.current &= !current_bit(prop);
    }
    let value = value.into();
    self.keywords.set(prop, Some(&value));
    match (self.entry_index(prop), prop.is_custom()) {
      (Ok(index), true) => Rc::make_mut(&mut self.vars)[index].1 = value,
      (Err(index), true) => Rc::make_mut(&mut self.vars).insert(index, (prop, value)),
      (Ok(index), false) => self.entries[index].1 = value,
      (Err(index), false) => {
        self.entries.insert(index, (prop, value));
        self.count(prop, 1);
      }
    }
  }

  pub(crate) fn remove(&mut self, prop: Prop) -> Option<Rc<str>> {
    if self.current != 0 {
      self.current &= !current_bit(prop);
    }
    let index = self.entry_index(prop).ok()?;
    if prop.is_custom() {
      return Some(Rc::make_mut(&mut self.vars).remove(index).1);
    }
    self.keywords.set(prop, None);
    self.count(prop, -1);
    Some(self.entries.remove(index).1)
  }

  // `keep` returns whether the value stands for `currentcolor` among the properties of `CURRENT`.
  pub(crate) fn retain_current(
    &mut self,
    mut keep: impl FnMut(Prop, &mut Rc<str>) -> (bool, bool),
  ) {
    let mut current = 0;
    self.retain(|prop, value| {
      let (kept, keyword) = keep(prop, value);
      if keyword {
        current |= current_bit(prop);
      }
      kept
    });
    self.current = current;
  }

  pub(crate) fn retain(&mut self, mut keep: impl FnMut(Prop, &mut Rc<str>) -> bool) {
    let len = self.entries.len();
    self.entries.retain_mut(|(prop, value)| {
      let kept = keep(*prop, value);
      self.keywords.set(*prop, kept.then_some(value));
      kept
    });
    if self.entries.len() != len {
      self.index();
    }
  }

  pub(crate) fn iter(&self) -> impl Iterator<Item = (Prop, &Rc<str>)> {
    self
      .entries
      .iter()
      .chain(self.vars.iter())
      .map(|(prop, value)| (*prop, value))
  }

  pub(crate) fn own(&self) -> impl Iterator<Item = (Prop, &Rc<str>)> {
    self.entries.iter().map(|(prop, value)| (*prop, value))
  }

  pub(crate) fn vars(&self) -> &Vars {
    &self.vars
  }

  pub(crate) fn set_vars(&mut self, vars: Vars) {
    self.vars = vars;
  }

  pub(crate) fn is_empty(&self) -> bool {
    self.entries.is_empty() && self.vars.is_empty()
  }
}

impl FromIterator<(Prop, Rc<str>)> for Style {
  fn from_iter<I: IntoIterator<Item = (Prop, Rc<str>)>>(entries: I) -> Self {
    let mut style = Self::default();
    style.extend(entries);
    style
  }
}

impl Extend<(Prop, Rc<str>)> for Style {
  fn extend<I: IntoIterator<Item = (Prop, Rc<str>)>>(&mut self, entries: I) {
    let start = self.entries.len();
    let mut custom = Vec::new();
    for entry in entries {
      if entry.0.is_custom() {
        custom.push(entry);
      } else {
        self.keywords.set(entry.0, Some(&entry.1));
        self.entries.push(entry);
      }
    }
    if self.entries.len() != start {
      merge(&mut self.entries, start);
      self.index();
    }
    if !custom.is_empty() {
      let list = Rc::make_mut(&mut self.vars);
      let start = list.len();
      list.extend(custom);
      merge(list, start);
    }
  }
}

fn merge(list: &mut Vec<(Prop, Rc<str>)>, start: usize) {
  if list[start..].is_sorted_by(|a, b| a.0 < b.0)
    && list[..start]
      .last()
      .zip(list.get(start))
      .is_none_or(|(a, b)| a.0 < b.0)
  {
    return;
  }
  // Preserve stable order and retain the last value for each property.
  list.sort_by_key(|entry| entry.0);
  list.reverse();
  list.dedup_by_key(|entry| entry.0);
  list.reverse();
}

impl std::fmt::Debug for Style {
  fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
    f.debug_map().entries(self.iter()).finish()
  }
}

impl serde::Serialize for Style {
  fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
    let mut entries: Vec<_> = self
      .iter()
      .map(|(prop, value)| (prop.name(), &**value))
      .collect();
    entries.sort_unstable_by_key(|entry| entry.0);
    serializer.collect_map(entries)
  }
}

#[cfg(test)]
impl std::ops::Index<&str> for Style {
  type Output = str;

  fn index(&self, name: &str) -> &str {
    Prop::find(name)
      .and_then(|prop| self.get(prop))
      .unwrap_or_else(|| panic!("no {name}"))
  }
}

// A style holds longhands only: the cascade expands every shorthand.
pub(crate) const PADDING: [Prop; 4] = [
  Prop::PADDING_TOP,
  Prop::PADDING_RIGHT,
  Prop::PADDING_BOTTOM,
  Prop::PADDING_LEFT,
];
pub(crate) const INSETS: [Prop; 4] = [Prop::TOP, Prop::RIGHT, Prop::BOTTOM, Prop::LEFT];
pub(crate) const MARGIN: [Prop; 4] = [
  Prop::MARGIN_TOP,
  Prop::MARGIN_RIGHT,
  Prop::MARGIN_BOTTOM,
  Prop::MARGIN_LEFT,
];

pub(crate) const BORDERS: [[Prop; 3]; 4] = [
  [
    Prop::BORDER_TOP_WIDTH,
    Prop::BORDER_TOP_STYLE,
    Prop::BORDER_TOP_COLOR,
  ],
  [
    Prop::BORDER_RIGHT_WIDTH,
    Prop::BORDER_RIGHT_STYLE,
    Prop::BORDER_RIGHT_COLOR,
  ],
  [
    Prop::BORDER_BOTTOM_WIDTH,
    Prop::BORDER_BOTTOM_STYLE,
    Prop::BORDER_BOTTOM_COLOR,
  ],
  [
    Prop::BORDER_LEFT_WIDTH,
    Prop::BORDER_LEFT_STYLE,
    Prop::BORDER_LEFT_COLOR,
  ],
];

#[test]
fn names_are_sorted() {
  assert!(NAMES.is_sorted());
}

pub(crate) type Registry = FxHashMap<Prop, (Rc<str>, bool, Option<Rc<str>>)>;

/// The physical property of a logical one in the box of a style, and other properties as they are.
pub(crate) fn physical(prop: Prop, style: &Style) -> Prop {
  if !prop.is_logical() {
    return prop;
  }
  let rtl = style.get(Prop::DIRECTION) == Some("rtl");
  side(prop, rtl, style.get(Prop::INTERNAL_LINES))
}

pub(crate) fn side(prop: Prop, rtl: bool, lines: Option<&str>) -> Prop {
  let prop = match LOGICAL.iter().find(|(logical, ..)| *logical == prop) {
    Some(&(_, _, right)) if rtl => right,
    Some(&(_, left, _)) => left,
    None => return prop,
  };
  let Some(mode) = lines else { return prop };
  // The sides where vertical lines put the top, bottom, left and right of horizontal ones.
  let sides = match mode {
    "vertical-lr" => ["left", "right", "top", "bottom"],
    "sideways-lr" => ["left", "right", "bottom", "top"],
    _ => ["right", "left", "top", "bottom"],
  };
  let name = prop.name();
  let names = ["top", "bottom", "left", "right"];
  let at = |side: usize| name.contains(names[side]);
  let found = (0..4).find(|&side| at(side));
  let corner;
  let (old, new) = match found {
    // Corners have two sides.
    Some(block @ (0 | 1)) if at(2) || at(3) => {
      let line = if at(2) { 2 } else { 3 };
      corner = [
        format!("{}-{}", names[block], names[line]),
        format!("{}-{}", sides[line], sides[block]),
      ];
      (&*corner[0], &*corner[1])
    }
    Some(side) => (names[side], sides[side]),
    None if name.ends_with("height") => ("height", "width"),
    None if name.ends_with("width") => ("width", "height"),
    None => return prop,
  };
  let name = name.replacen(old, new, 1);
  Prop::find(&name).unwrap_or(prop)
}

const LOGICAL_SET: PropSet = {
  let mut props = [LOGICAL[0].0; LOGICAL.len()];
  let mut at = 0;
  while at < LOGICAL.len() {
    props[at] = LOGICAL[at].0;
    at += 1;
  }
  PropSet::new(&props)
};

impl Prop {
  pub(crate) fn is_logical(self) -> bool {
    LOGICAL_SET.contains(self)
  }
}

pub(crate) const LOGICAL: [(Prop, Prop, Prop); 46] = [
  (Prop::MARGIN_BLOCK_START, Prop::MARGIN_TOP, Prop::MARGIN_TOP),
  (
    Prop::MARGIN_BLOCK_END,
    Prop::MARGIN_BOTTOM,
    Prop::MARGIN_BOTTOM,
  ),
  (
    Prop::PADDING_BLOCK_START,
    Prop::PADDING_TOP,
    Prop::PADDING_TOP,
  ),
  (
    Prop::PADDING_BLOCK_END,
    Prop::PADDING_BOTTOM,
    Prop::PADDING_BOTTOM,
  ),
  (
    Prop::SCROLL_MARGIN_BLOCK_START,
    Prop::SCROLL_MARGIN_TOP,
    Prop::SCROLL_MARGIN_TOP,
  ),
  (
    Prop::SCROLL_MARGIN_BLOCK_END,
    Prop::SCROLL_MARGIN_BOTTOM,
    Prop::SCROLL_MARGIN_BOTTOM,
  ),
  (
    Prop::SCROLL_PADDING_BLOCK_START,
    Prop::SCROLL_PADDING_TOP,
    Prop::SCROLL_PADDING_TOP,
  ),
  (
    Prop::SCROLL_PADDING_BLOCK_END,
    Prop::SCROLL_PADDING_BOTTOM,
    Prop::SCROLL_PADDING_BOTTOM,
  ),
  (Prop::INSET_BLOCK_START, Prop::TOP, Prop::TOP),
  (
    Prop::BORDER_BLOCK_START_WIDTH,
    Prop::BORDER_TOP_WIDTH,
    Prop::BORDER_TOP_WIDTH,
  ),
  (
    Prop::BORDER_BLOCK_START_STYLE,
    Prop::BORDER_TOP_STYLE,
    Prop::BORDER_TOP_STYLE,
  ),
  (
    Prop::BORDER_BLOCK_START_COLOR,
    Prop::BORDER_TOP_COLOR,
    Prop::BORDER_TOP_COLOR,
  ),
  (Prop::INSET_BLOCK_END, Prop::BOTTOM, Prop::BOTTOM),
  (
    Prop::BORDER_BLOCK_END_WIDTH,
    Prop::BORDER_BOTTOM_WIDTH,
    Prop::BORDER_BOTTOM_WIDTH,
  ),
  (
    Prop::BORDER_BLOCK_END_STYLE,
    Prop::BORDER_BOTTOM_STYLE,
    Prop::BORDER_BOTTOM_STYLE,
  ),
  (
    Prop::BORDER_BLOCK_END_COLOR,
    Prop::BORDER_BOTTOM_COLOR,
    Prop::BORDER_BOTTOM_COLOR,
  ),
  (Prop::INLINE_SIZE, Prop::WIDTH, Prop::WIDTH),
  (Prop::BLOCK_SIZE, Prop::HEIGHT, Prop::HEIGHT),
  (Prop::MIN_INLINE_SIZE, Prop::MIN_WIDTH, Prop::MIN_WIDTH),
  (Prop::MIN_BLOCK_SIZE, Prop::MIN_HEIGHT, Prop::MIN_HEIGHT),
  (Prop::MAX_INLINE_SIZE, Prop::MAX_WIDTH, Prop::MAX_WIDTH),
  (Prop::MAX_BLOCK_SIZE, Prop::MAX_HEIGHT, Prop::MAX_HEIGHT),
  (
    Prop::MARGIN_INLINE_START,
    Prop::MARGIN_LEFT,
    Prop::MARGIN_RIGHT,
  ),
  (
    Prop::MARGIN_INLINE_END,
    Prop::MARGIN_RIGHT,
    Prop::MARGIN_LEFT,
  ),
  (
    Prop::PADDING_INLINE_START,
    Prop::PADDING_LEFT,
    Prop::PADDING_RIGHT,
  ),
  (
    Prop::PADDING_INLINE_END,
    Prop::PADDING_RIGHT,
    Prop::PADDING_LEFT,
  ),
  (
    Prop::SCROLL_MARGIN_INLINE_START,
    Prop::SCROLL_MARGIN_LEFT,
    Prop::SCROLL_MARGIN_RIGHT,
  ),
  (
    Prop::SCROLL_MARGIN_INLINE_END,
    Prop::SCROLL_MARGIN_RIGHT,
    Prop::SCROLL_MARGIN_LEFT,
  ),
  (
    Prop::SCROLL_PADDING_INLINE_START,
    Prop::SCROLL_PADDING_LEFT,
    Prop::SCROLL_PADDING_RIGHT,
  ),
  (
    Prop::SCROLL_PADDING_INLINE_END,
    Prop::SCROLL_PADDING_RIGHT,
    Prop::SCROLL_PADDING_LEFT,
  ),
  (Prop::INSET_INLINE_START, Prop::LEFT, Prop::RIGHT),
  (Prop::INSET_INLINE_END, Prop::RIGHT, Prop::LEFT),
  (
    Prop::BORDER_INLINE_START_WIDTH,
    Prop::BORDER_LEFT_WIDTH,
    Prop::BORDER_RIGHT_WIDTH,
  ),
  (
    Prop::BORDER_INLINE_START_STYLE,
    Prop::BORDER_LEFT_STYLE,
    Prop::BORDER_RIGHT_STYLE,
  ),
  (
    Prop::BORDER_INLINE_START_COLOR,
    Prop::BORDER_LEFT_COLOR,
    Prop::BORDER_RIGHT_COLOR,
  ),
  (
    Prop::BORDER_INLINE_END_WIDTH,
    Prop::BORDER_RIGHT_WIDTH,
    Prop::BORDER_LEFT_WIDTH,
  ),
  (
    Prop::BORDER_INLINE_END_STYLE,
    Prop::BORDER_RIGHT_STYLE,
    Prop::BORDER_LEFT_STYLE,
  ),
  (
    Prop::BORDER_INLINE_END_COLOR,
    Prop::BORDER_RIGHT_COLOR,
    Prop::BORDER_LEFT_COLOR,
  ),
  (
    Prop::BORDER_START_START_RADIUS,
    Prop::BORDER_TOP_LEFT_RADIUS,
    Prop::BORDER_TOP_RIGHT_RADIUS,
  ),
  (
    Prop::CORNER_START_START_SHAPE,
    Prop::CORNER_TOP_LEFT_SHAPE,
    Prop::CORNER_TOP_RIGHT_SHAPE,
  ),
  (
    Prop::CORNER_START_END_SHAPE,
    Prop::CORNER_TOP_RIGHT_SHAPE,
    Prop::CORNER_TOP_LEFT_SHAPE,
  ),
  (
    Prop::CORNER_END_START_SHAPE,
    Prop::CORNER_BOTTOM_LEFT_SHAPE,
    Prop::CORNER_BOTTOM_RIGHT_SHAPE,
  ),
  (
    Prop::CORNER_END_END_SHAPE,
    Prop::CORNER_BOTTOM_RIGHT_SHAPE,
    Prop::CORNER_BOTTOM_LEFT_SHAPE,
  ),
  (
    Prop::BORDER_START_END_RADIUS,
    Prop::BORDER_TOP_RIGHT_RADIUS,
    Prop::BORDER_TOP_LEFT_RADIUS,
  ),
  (
    Prop::BORDER_END_START_RADIUS,
    Prop::BORDER_BOTTOM_LEFT_RADIUS,
    Prop::BORDER_BOTTOM_RIGHT_RADIUS,
  ),
  (
    Prop::BORDER_END_END_RADIUS,
    Prop::BORDER_BOTTOM_RIGHT_RADIUS,
    Prop::BORDER_BOTTOM_LEFT_RADIUS,
  ),
];

#[cfg(test)]
mod tests {
  use super::{Display, Overflow, Position, Prop, PropSet, Style};
  use std::rc::Rc;

  #[test]
  fn typed_keywords_follow_every_style_mutation() {
    let mut style = Style::new();
    assert_eq!(
      (style.display(), style.position(), style.overflow()),
      (None, None, [None; 2])
    );
    style.extend([
      (Prop::DISPLAY, Rc::from("grid")),
      (Prop::OVERFLOW_X, Rc::from("overlay")),
      (Prop::DISPLAY, Rc::from("inline-table")),
      (Prop::POSITION, Rc::from("var(--position)")),
    ]);
    assert_eq!(style.display(), Some(Display::InlineTable));
    assert_eq!(style.position(), Some(Position::Other));
    assert_eq!(style.get(Prop::POSITION), Some("var(--position)"));
    assert_eq!(style.overflow_x(), Some(Overflow::Overlay));
    let original = style.clone();
    style.insert(Prop::OVERFLOW_Y, "scroll");
    style.insert(Prop::POSITION, "absolute");
    assert_eq!(style.position(), Some(Position::Absolute));
    style.retain(|prop, value| {
      if prop == Prop::DISPLAY {
        *value = Rc::from("contents");
      }
      prop != Prop::OVERFLOW_X
    });
    assert_eq!(style.display(), Some(Display::Contents));
    assert_eq!(style.overflow(), [None, Some(Overflow::Scroll)]);
    assert_eq!(original.display(), Some(Display::InlineTable));
    style.remove(Prop::POSITION);
    assert_eq!(style.position(), None);
  }

  #[test]
  fn styles_differ_only_in_the_properties_of_a_set() {
    let set = PropSet::new(&[Prop::TOP, Prop::WIDTH, Prop::TRANSFORM]);
    let mut a = Style::default();
    a.insert(Prop::COLOR, "red");
    a.insert(Prop::WIDTH, "10px");
    let mut b = a.clone();
    b.insert(Prop::COLOR, "blue");
    assert!(!a.differs_in(&b, &set));
    b.insert(Prop::WIDTH, "11px");
    assert!(a.differs_in(&b, &set));
    b.insert(Prop::WIDTH, "10px");
    b.insert(Prop::TOP, "0px");
    assert!(a.differs_in(&b, &set) && b.differs_in(&a, &set));
    a.insert(Prop::TOP, "0px");
    a.insert(Prop::ZOOM, "1");
    assert!(!a.differs_in(&b, &set));
  }
}
