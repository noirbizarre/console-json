use console::Style;
use console_colors::{ColorChoice, Stream, detect_stream, detect_stream_with_choice};

/// Whether stdout gets colors, once the caller knows that it is a terminal.
pub(crate) fn stdout_colors(mode: ColorMode) -> bool {
    match mode {
        // Passing `ColorChoice::Auto` instead would discard the choice that the
        // application recorded, such as its `--color` option.
        ColorMode::Auto => detect_stream(Stream::Stdout),
        // Detection also makes a Windows console interpret ANSI sequences, so
        // forced colors would display as raw escape codes without this call.
        ColorMode::Always => detect_stream_with_choice(Stream::Stdout, ColorChoice::Always),
        ColorMode::Never => detect_stream_with_choice(Stream::Stdout, ColorChoice::Never),
    }
    .has_color()
}

/// Whether JSON presentation styles should be emitted.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ColorMode {
    /// Detect stdout capabilities in stdout helpers; use plain JSON for generic writers.
    /// Detection follows the [`console_colors`] precedence, including the choice recorded
    /// with [`console_colors::set_color_choice`].
    #[default]
    Auto,
    /// Force styles whatever the environment or the recorded choice says. Stdout helpers
    /// still keep pipes and redirected output uncolored; generic writers always emit styles.
    Always,
    /// Disable every style, including styles individually forced by a custom theme.
    Never,
}

/// Token styles used while serializing JSON.
///
/// Styles never change the serialized data. The selected [`ColorMode`] overrides
/// any individual style's `force_styling` setting.
#[derive(Clone, Debug)]
pub struct Theme {
    /// Object keys, including their quotes. Cyan by default.
    pub keys: Style,
    /// String values, including quotes and escapes. Green by default.
    pub strings: Style,
    /// Integer and floating-point values. Yellow by default.
    pub numbers: Style,
    /// Boolean values. Magenta by default.
    pub booleans: Style,
    /// Null values. Dim by default.
    pub null: Style,
    /// Container delimiters, separators, and indentation. Unstyled by default.
    pub punctuation: Style,
}

impl Default for Theme {
    fn default() -> Self {
        Self {
            keys: Style::new().cyan(),
            strings: Style::new().green(),
            numbers: Style::new().yellow(),
            booleans: Style::new().magenta(),
            null: Style::new().dim(),
            punctuation: Style::new(),
        }
    }
}

/// Options for rendering JSON, defaulting to automatic colors and [`Theme::default`].
#[derive(Clone, Debug, Default)]
pub struct JsonOptions {
    pub(crate) color: ColorMode,
    pub(crate) theme: Theme,
}

impl JsonOptions {
    /// Choose how color support is resolved.
    #[must_use]
    pub fn color(mut self, color: ColorMode) -> Self {
        self.color = color;
        self
    }

    /// Replace the token styles.
    #[must_use]
    pub fn theme(mut self, theme: Theme) -> Self {
        self.theme = theme;
        self
    }
}
